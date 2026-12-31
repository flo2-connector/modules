//! The steps of a calculation: read from JSON, checked, put in order, and written as JSON again.
//!
//! Each step is an object. An **input** has an `id` and a `value`, and may have a `source` and a `note`. A **step worked
//! out** has an `id`, an `op` and `args`, the ids of the steps it takes in order, and what its operator needs beside.
//! `result` names the step that answers, or several; left out, it is the last. This is the form the calculator flo2-calc
//! takes and keeps, so what is written here is read there.

use std::collections::{BTreeMap, HashMap};

use serde_json::{Map, Value, json};

use crate::number;
use crate::unit::{NotAUnit, Unit};
use crate::work::{Quantity, Said};
use crate::{NotRead, Source};

/// The most steps one calculation has.
pub(crate) const MAX_STEPS: usize = 500;
/// The most values one step takes.
pub(crate) const MAX_ARGS: usize = 100;
/// The longest note, and the longest source.
const MAX_NOTE: usize = 2000;
pub(crate) const MAX_PLACES: i64 = 1000;

/// The note of an input that is a number written in a formula. Such an input is shown as its number, not by its id.
pub(crate) const WRITTEN_IN_THE_FORMULA: &str = "a number written in the formula";

/// Every operator that is worked out here, with the fewest and the most values it takes.
const OPERATORS: &[(&str, usize, usize)] = &[
    ("add", 2, MAX_ARGS),
    ("sub", 2, 2),
    ("mul", 2, MAX_ARGS),
    ("div", 2, 2),
    ("neg", 1, 1),
    ("abs", 1, 1),
    ("pow", 2, 2),
    ("min", 2, MAX_ARGS),
    ("max", 2, MAX_ARGS),
    ("convert", 1, 1),
    ("ceil", 1, 1),
    ("floor", 1, 1),
    ("round", 1, 1),
    ("and", 2, MAX_ARGS),
    ("or", 2, MAX_ARGS),
    ("not", 1, 1),
    ("nand", 2, MAX_ARGS),
    ("nor", 2, MAX_ARGS),
    ("xor", 2, MAX_ARGS),
    ("eq", 2, 2),
    ("ne", 2, 2),
    ("lt", 2, 2),
    ("le", 2, 2),
    ("gt", 2, 2),
    ("ge", 2, 2),
    ("magnitude", 1, 1),
    ("with_unit", 1, 1),
    ("count_true", 1, MAX_ARGS),
    ("k_of_n", 2, MAX_ARGS),
    ("to_number", 1, 1),
    ("choose", 2, 2),
    ("factorial", 1, 1),
    ("mod", 2, 2),
    ("divides", 2, 2),
    ("gcd", 2, MAX_ARGS),
];

/// Operators flo2-calc has and this module does not have yet.
const NOT_HERE: &[&str] = &[
    "sqrt",
    "exp",
    "ln",
    "log10",
    "pi",
    "e",
    "sin",
    "cos",
    "tan",
    "asin",
    "acos",
    "atan",
    "atan2",
    "db_to_ratio",
    "ratio_to_db",
    "is_prime",
    "factorize",
    "integer_range",
    "normal_cdf",
    "normal_sf",
    "normal_quantile",
    "chi2_sf",
    "t_quantile",
    "binomial_pmf",
    "binomial_cdf",
    "binomial_sf",
    "lognormal_cdf",
    "lognormal_sf",
    "lognormal_quantile",
    "gamma_cdf",
    "gamma_sf",
    "gamma_quantile",
    "beta_cdf",
    "beta_sf",
    "beta_quantile",
    "posterior_normal_mean",
    "posterior_normal_variance",
    "posterior_normal_sd",
    "posterior_beta_a",
    "posterior_beta_b",
    "posterior_beta_mean",
    "posterior_beta_variance",
    "posterior_beta_sd",
    "posterior_beta_interval_lower",
    "posterior_beta_interval_upper",
    "randomization_test",
    "shapley_values",
    "sum",
    "product",
    "mean",
    "any",
    "all",
    "argmin",
    "argmax",
    "variance_sample",
    "variance_population",
    "sd_sample",
    "sd_population",
    "fit_slope",
    "fit_intercept",
    "fit_slope_se",
    "fit_intercept_se",
    "fit_residual_se",
    "fft",
    "ifft",
    "fft2",
    "ifft2",
    "phase",
    "real",
    "imag",
    "conj",
    "linspace",
    "column",
    "transpose",
    "element",
    "length",
    "z_test",
    "t_test_one_sample",
    "t_test_two_sample",
    "chi2_goodness_of_fit",
    "chi2_independence",
    "binomial_test",
    "fisher_exact",
];

/// Whether an operator is one that has not come here yet.
pub(crate) fn not_here(name: &str) -> bool {
    NOT_HERE.contains(&name) || name.ends_with("_power") || name.ends_with("_sample_size")
}

/// Which way `round` takes a half.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Even,
    AwayFromZero,
    TowardZero,
    Up,
    Down,
}

const MODES: &[(&str, Mode)] = &[
    ("half_even", Mode::Even),
    ("half_away_from_zero", Mode::AwayFromZero),
    ("half_toward_zero", Mode::TowardZero),
    ("half_up", Mode::Up),
    ("half_down", Mode::Down),
];

impl Mode {
    pub(crate) fn named(name: &str, place: &str) -> Result<Self, NotRead> {
        match MODES.iter().find(|(n, _)| *n == name) {
            Some((_, mode)) => Ok(*mode),
            None => {
                let names: Vec<&str> = MODES.iter().map(|(n, _)| *n).collect();
                wrong(
                    place,
                    format!("round's mode is one of {}", names.join(", ")),
                )
            }
        }
    }

    pub(crate) fn name(self) -> &'static str {
        MODES
            .iter()
            .find(|(_, m)| *m == self)
            .map_or("", |(n, _)| n)
    }
}

/// A step that is worked out: its operator, the steps it takes, and what it needs beside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Worker {
    pub(crate) op: &'static str,
    pub(crate) args: Vec<usize>,
    pub(crate) unit: Option<Unit>,
    pub(crate) unit_text: Option<String>,
    pub(crate) digits: Option<i64>,
    pub(crate) places: Option<i64>,
    pub(crate) mode: Option<Mode>,
    pub(crate) source: Option<Source>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum What {
    Given {
        raw: String,
        value: Said,
        source: Option<Source>,
    },
    Worked(Worker),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Step {
    pub(crate) id: String,
    pub(crate) what: What,
    pub(crate) note: Option<String>,
}

impl Step {
    /// The number itself, when this input is one written in a formula.
    pub(crate) fn literal(&self) -> Option<&str> {
        match &self.what {
            What::Given { raw, .. } if self.note.as_deref() == Some(WRITTEN_IN_THE_FORMULA) => {
                Some(raw)
            }
            _ => None,
        }
    }
}

/// Which steps answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Answers {
    /// Nobody said, so the last.
    Last,
    One(usize),
    Many(Vec<usize>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Steps {
    pub(crate) steps: Vec<Step>,
    pub(crate) answers: Answers,
    /// The steps in the order they are worked out.
    pub(crate) order: Vec<usize>,
}

fn wrong<T>(place: &str, problem: impl Into<String>) -> Result<T, NotRead> {
    Err(NotRead::wrong(place, problem))
}

fn below(place: &str, key: &str) -> String {
    if place.is_empty() {
        key.to_string()
    } else {
        format!("{place}.{key}")
    }
}

fn text_of<'a>(
    from: &'a Map<String, Value>,
    key: &str,
    place: &str,
) -> Result<Option<&'a str>, NotRead> {
    match from.get(key) {
        None => Ok(None),
        Some(Value::String(s)) if s.chars().count() <= MAX_NOTE => Ok(Some(s)),
        Some(_) => wrong(
            &below(place, key),
            format!("a {key} is text of at most {MAX_NOTE} characters"),
        ),
    }
}

/// Whether a name may be an id: a letter or `_`, then up to 63 letters, digits, `_`, `.` or `-`.
pub(crate) fn is_an_id(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.len() <= 64
        && chars.all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
}

pub(crate) fn read_unit(text: &str, place: &str) -> Result<Unit, NotRead> {
    Unit::read(text).map_err(|e| match e {
        NotAUnit::Wrong(problem) => NotRead::wrong(place, problem),
        NotAUnit::NotHere(unit) => NotRead::not_here(
            place,
            unit,
            format!("{unit} is a unit that is not worked with here yet"),
        ),
    })
}

/// Whether what follows a number is arithmetic and not a unit: an operator first, a `+` or `=`, a minus that is no
/// power, or a number that is neither a power nor the 1 of `1/s`.
fn is_arithmetic(rest: &str) -> bool {
    let t = rest.trim();
    if t.starts_with(['-', '+', '*', '/', '^', '×', '÷', '=']) || t.contains(['+', '=', '×', '÷'])
    {
        return true;
    }
    let chars: Vec<char> = t.chars().collect();
    chars.iter().enumerate().any(|(i, c)| {
        let before = i.checked_sub(1).map(|j| chars[j]);
        if *c == '-' {
            return before != Some('^');
        }
        let starts = c.is_ascii_digit()
            && before.is_none_or(|b| !(b.is_ascii_alphanumeric() || "_µμ°%.^".contains(b)))
            && !(before == Some('-') && i >= 2 && chars[i - 2] == '^');
        starts
            && !(i == 0 && t.starts_with("1/") && !t[2..].starts_with(|d: char| d.is_ascii_digit()))
    })
}

/// A value from what was given for it, and its text as it is kept.
fn read_value(given: &Value, place: &str) -> Result<(String, Said), NotRead> {
    let raw = match given {
        Value::Bool(t) => return Ok((t.to_string(), Said::Truth(*t))),
        Value::Number(n) if n.is_i64() || n.is_u64() => n.to_string(),
        Value::Number(n) => match n.as_f64() {
            // A whole number that came as one with a point: 3.0.
            Some(f) if f.fract() == 0.0 && f.abs() < 9_007_199_254_740_992.0 => format!("{f:.0}"),
            _ => {
                return wrong(
                    place,
                    format!(
                        "{n} came as a JSON number, whose exact value is already lost. Write it as text: \"{n}\""
                    ),
                );
            }
        },
        Value::String(s) => s.clone(),
        Value::Array(_) | Value::Object(_) => {
            return Err(NotRead::not_here(
                place,
                "array",
                "a list of numbers as one value is not worked with here yet",
            ));
        }
        Value::Null => {
            return wrong(
                place,
                "a value is text: \"1.4 mm\", \"0.1\", \"1/3\", or true or false",
            );
        }
    };
    let text = raw.trim();
    if text == "true" || text == "false" {
        let truth = text == "true";
        return Ok((raw, Said::Truth(truth)));
    }
    let Some((number, rest)) = number::number_then_rest(text) else {
        if text == "pi" || text == "e" {
            return Err(NotRead::not_here(
                place,
                text,
                format!("{text} is a rounded value, and those are not worked out here yet"),
            ));
        }
        return wrong(
            place,
            format!(
                "\"{raw}\" is not a value: write a number with its unit (\"1.4 mm\"), a plain number (\"0.1\" or \"1/3\"), or true or false"
            ),
        );
    };
    if is_arithmetic(rest) {
        return wrong(
            place,
            format!(
                "\"{raw}\" holds arithmetic, and a value is one number with its unit: give each number as an input, and the arithmetic as the formula or as steps"
            ),
        );
    }
    let number = number::read(number).map_err(|problem| NotRead::wrong(place, problem))?;
    let unit = read_unit(rest, place)?;
    Ok((raw.clone(), Said::Number(Quantity::new(number, unit))))
}

/// A source: free text, or a few named texts of the program that called. It is kept word for word and never read.
fn read_source(from: &Map<String, Value>, place: &str) -> Result<Option<Source>, NotRead> {
    let Some(given) = from.get("source") else {
        return Ok(None);
    };
    let place = below(place, "source");
    let short = |s: &str| !s.trim().is_empty() && s.chars().count() <= MAX_NOTE;
    match given {
        Value::Null => Ok(None),
        Value::String(s) if short(s) => Ok(Some(Source::Text(s.clone()))),
        Value::Object(named) if (1..=8).contains(&named.len()) => {
            let mut out = BTreeMap::new();
            for (key, value) in named {
                match value {
                    Value::String(s) if short(s) && short(key) => {
                        out.insert(key.clone(), s.clone())
                    }
                    _ => {
                        return wrong(
                            &below(&place, key),
                            "each part of a source is text, and not empty",
                        );
                    }
                };
            }
            Ok(Some(Source::Named(out)))
        }
        _ => wrong(
            &place,
            format!("a source is text (1 to {MAX_NOTE} characters), or 1 to 8 named texts"),
        ),
    }
}

/// An input, from the value and the source given for it.
pub(crate) fn input(
    id: &str,
    value: &Value,
    source: Option<Source>,
    note: Option<String>,
    place: &str,
) -> Result<Step, NotRead> {
    check_id(id, place)?;
    let (raw, value) = read_value(value, &below(place, "value"))?;
    if let Said::Number(q) = &value
        && source.is_none()
        && q.unit.currencies().len() > 1
    {
        return wrong(
            &below(place, "source"),
            format!(
                "\"{raw}\" is an exchange rate, and it must say where it came from and when, such as \"ECB reference rate, 2026-10-02\""
            ),
        );
    }
    Ok(Step {
        id: id.to_string(),
        what: What::Given { raw, value, source },
        note,
    })
}

fn check_id(id: &str, place: &str) -> Result<(), NotRead> {
    if is_an_id(id) {
        return Ok(());
    }
    wrong(
        &below(place, "id"),
        "an id is a letter or _, then up to 63 letters, digits, _ . or -, such as \"bend_radius\"",
    )
}

fn whole_from(
    from: &Map<String, Value>,
    key: &str,
    place: &str,
    low: i64,
    high: i64,
) -> Result<Option<i64>, NotRead> {
    match from.get(key) {
        None => Ok(None),
        Some(v) => match v.as_i64() {
            Some(n) if (low..=high).contains(&n) => Ok(Some(n)),
            _ => wrong(
                &below(place, key),
                format!("{key} is a whole number from {low} to {high}"),
            ),
        },
    }
}

/// The operator of that name, with the fewest and most values it takes.
pub(crate) fn operator(name: &str, place: &str) -> Result<(&'static str, usize, usize), NotRead> {
    if let Some(found) = OPERATORS.iter().find(|(n, ..)| *n == name) {
        return Ok(*found);
    }
    if not_here(name) {
        return Err(NotRead::not_here(
            place,
            name,
            format!("{name} is not worked out here yet"),
        ));
    }
    let names: Vec<&str> = OPERATORS.iter().map(|(n, ..)| *n).collect();
    wrong(
        place,
        format!(
            "\"{name}\" is not an operator. There are: {}",
            names.join(", ")
        ),
    )
}

/// A step, with the ids of the steps it takes still to be found.
fn read_step(given: &Value, place: &str) -> Result<(Step, Vec<String>), NotRead> {
    let Value::Object(from) = given else {
        return wrong(
            place,
            "a step is an object: {\"id\", \"value\"} for an input, or {\"id\", \"op\", \"args\"}",
        );
    };
    let Some(id) = from.get("id").and_then(Value::as_str) else {
        return wrong(
            &below(place, "id"),
            "every step has an id, such as \"bend_radius\"",
        );
    };
    check_id(id, place)?;
    let only = |known: &[&str], what: &str| match from.keys().find(|k| !known.contains(&k.as_str()))
    {
        Some(key) => wrong(
            &below(place, key),
            format!("{what} has only {}", known.join(", ")),
        ),
        None => Ok(()),
    };
    let note = text_of(from, "note", place)?.map(str::to_string);
    if let Some(value) = from.get("value") {
        if from.contains_key("op") {
            return wrong(
                place,
                format!(
                    "\"{id}\" has both a value and an op: an input has a value, a step worked out has an op"
                ),
            );
        }
        only(&["id", "value", "source", "note"], "an input")?;
        return Ok((
            input(id, value, read_source(from, place)?, note, place)?,
            Vec::new(),
        ));
    }
    let Some(op) = from.get("op") else {
        return wrong(
            place,
            format!("\"{id}\" has neither a value (an input) nor an op (a step worked out)"),
        );
    };
    let (op, least, most) = operator(op.as_str().unwrap_or_default(), &below(place, "op"))?;
    only(
        &[
            "id", "op", "args", "unit", "digits", "places", "mode", "source", "note",
        ],
        "a step worked out",
    )?;
    let args: Option<Vec<String>> = from
        .get("args")
        .and_then(Value::as_array)
        .and_then(|a| a.iter().map(|v| v.as_str().map(str::to_string)).collect());
    let args_at = below(place, "args");
    let Some(args) = args else {
        return wrong(
            &args_at,
            format!("\"{op}\" takes \"args\": the ids of the steps it works on, in order"),
        );
    };
    if !(least..=most).contains(&args.len()) {
        let want = if least == most {
            format!("{least}")
        } else {
            format!("{least} to {most}")
        };
        return wrong(
            &args_at,
            format!("\"{op}\" takes {want} of them, and here are {}", args.len()),
        );
    }
    let takes = |key: &str, ops: &[&str]| {
        if from.contains_key(key) && !ops.contains(&op) {
            return wrong(
                &below(place, key),
                format!(
                    "only {} take \"{key}\", and \"{op}\" does not",
                    ops.join(", ")
                ),
            );
        }
        Ok(())
    };
    takes("unit", &["convert", "magnitude", "with_unit"])?;
    takes("digits", &["pow", "convert", "magnitude"])?;
    takes("places", &["ceil", "floor", "round"])?;
    takes("mode", &["round"])?;
    takes("source", &["with_unit"])?;
    let unit_at = below(place, "unit");
    let unit_text = match (from.get("unit"), op) {
        (Some(Value::String(u)), "magnitude" | "with_unit") if u.trim().is_empty() => {
            return wrong(
                &unit_at,
                format!("{op} takes a unit to name, and \"\" is none"),
            );
        }
        (Some(Value::String(u)), _) => Some(u.clone()),
        (_, "convert" | "magnitude" | "with_unit") => {
            return wrong(&unit_at, format!("{op} needs \"unit\", such as \"mm\""));
        }
        _ => None,
    };
    let unit = unit_text
        .as_deref()
        .map(|u| read_unit(u, &unit_at))
        .transpose()?;
    let source = read_source(from, place)?;
    if op == "with_unit" && source.is_none() {
        return wrong(
            &below(place, "source"),
            "with_unit states a unit that cannot be checked, so it says where that unit comes from",
        );
    }
    let mode = match from.get("mode") {
        None => None,
        Some(given) => Some(Mode::named(
            given.as_str().unwrap_or_default(),
            &below(place, "mode"),
        )?),
    };
    let worker = Worker {
        op,
        args: Vec::new(),
        unit,
        unit_text,
        digits: whole_from(from, "digits", place, 1, 1000)?,
        places: whole_from(from, "places", place, -MAX_PLACES, MAX_PLACES)?,
        mode,
        source,
    };
    Ok((
        Step {
            id: id.to_string(),
            what: What::Worked(worker),
            note,
        },
        args,
    ))
}

impl Steps {
    /// Reads `{"nodes": [...], "result": ...}`.
    pub(crate) fn read(given: &Value) -> Result<Self, NotRead> {
        let Value::Object(from) = given else {
            return wrong(
                "",
                "a calculation is an object: {\"nodes\": [...], \"result\": \"<id>\"}",
            );
        };
        if let Some(key) = from
            .keys()
            .find(|k| !matches!(k.as_str(), "nodes" | "result"))
        {
            return wrong(
                key,
                "a calculation has only \"nodes\" and, where it is not the last, \"result\"",
            );
        }
        let Some(nodes) = from.get("nodes").and_then(Value::as_array) else {
            return wrong("nodes", "the steps of a calculation are a list");
        };
        if nodes.is_empty() || nodes.len() > MAX_STEPS {
            return wrong(
                "nodes",
                format!(
                    "a calculation has 1 to {MAX_STEPS} steps, and this one has {}",
                    nodes.len()
                ),
            );
        }
        let mut read = Vec::with_capacity(nodes.len());
        for (i, node) in nodes.iter().enumerate() {
            read.push(read_step(node, &format!("nodes[{i}]"))?);
        }
        let mut at: HashMap<String, usize> = HashMap::new();
        for (i, (step, _)) in read.iter().enumerate() {
            if let Some(first) = at.insert(step.id.clone(), i) {
                return wrong(
                    &format!("nodes[{i}].id"),
                    format!("\"{}\" is already the id of nodes[{first}]", step.id),
                );
            }
        }
        let mut steps = Vec::with_capacity(read.len());
        for (i, (mut step, args)) in read.into_iter().enumerate() {
            if let What::Worked(worker) = &mut step.what {
                for (j, arg) in args.iter().enumerate() {
                    match at.get(arg) {
                        Some(found) => worker.args.push(*found),
                        None => {
                            return wrong(
                                &format!("nodes[{i}].args[{j}]"),
                                format!("\"{arg}\" is the id of no step here"),
                            );
                        }
                    }
                }
            }
            steps.push(step);
        }
        let find = |v: &Value, place: &str| match v.as_str().and_then(|s| at.get(s)) {
            Some(found) => Ok(*found),
            None => wrong(place, format!("{v} is the id of no step here")),
        };
        let answers = match from.get("result") {
            None | Some(Value::Null) => Answers::Last,
            Some(Value::Array(many)) => {
                if many.is_empty() {
                    return wrong("result", "a list of results names at least one step");
                }
                let mut found = Vec::with_capacity(many.len());
                for (i, v) in many.iter().enumerate() {
                    let place = format!("result[{i}]");
                    let step = find(v, &place)?;
                    if found.contains(&step) {
                        return wrong(&place, format!("{v} is named twice"));
                    }
                    found.push(step);
                }
                Answers::Many(found)
            }
            Some(one) => Answers::One(find(one, "result")?),
        };
        Self::new(steps, answers)
    }

    pub(crate) fn new(steps: Vec<Step>, answers: Answers) -> Result<Self, NotRead> {
        let order = in_order(&steps)?;
        Ok(Self {
            steps,
            answers,
            order,
        })
    }

    /// The steps that answer, in the order they were named.
    pub(crate) fn results(&self) -> Vec<usize> {
        match &self.answers {
            Answers::Last => vec![self.steps.len() - 1],
            Answers::One(at) => vec![*at],
            Answers::Many(many) => many.clone(),
        }
    }

    pub(crate) fn to_json(&self) -> Value {
        let id = |at: &usize| Value::from(self.steps[*at].id.clone());
        let nodes: Vec<Value> = self
            .steps
            .iter()
            .map(|step| {
                let mut out = Map::new();
                out.insert("id".into(), step.id.clone().into());
                let source = match &step.what {
                    What::Given { raw, source, .. } => {
                        out.insert("value".into(), raw.clone().into());
                        source
                    }
                    What::Worked(w) => {
                        out.insert("op".into(), w.op.into());
                        out.insert("args".into(), w.args.iter().map(id).collect());
                        for (key, held) in [("digits", w.digits), ("places", w.places)] {
                            if let Some(n) = held {
                                out.insert(key.into(), n.into());
                            }
                        }
                        if let Some(unit) = &w.unit_text {
                            out.insert("unit".into(), unit.clone().into());
                        }
                        if let Some(mode) = w.mode {
                            out.insert("mode".into(), mode.name().into());
                        }
                        &w.source
                    }
                };
                if let Some(source) = source {
                    out.insert("source".into(), source.to_json());
                }
                if let Some(note) = &step.note {
                    out.insert("note".into(), note.clone().into());
                }
                Value::Object(out)
            })
            .collect();
        match &self.answers {
            Answers::Last => json!({ "nodes": nodes }),
            Answers::One(at) => json!({ "nodes": nodes, "result": id(at) }),
            Answers::Many(many) => {
                json!({ "nodes": nodes, "result": many.iter().map(id).collect::<Vec<_>>() })
            }
        }
    }
}

/// Each step as soon as all it takes is worked out, the earlier in the list first. Refuses a circle, naming it.
fn in_order(steps: &[Step]) -> Result<Vec<usize>, NotRead> {
    let takes = |at: usize| match &steps[at].what {
        What::Worked(w) => w.args.as_slice(),
        What::Given { .. } => &[],
    };
    let mut done = vec![false; steps.len()];
    let mut order = Vec::with_capacity(steps.len());
    while order.len() < steps.len() {
        let ready = (0..steps.len()).find(|at| !done[*at] && takes(*at).iter().all(|a| done[*a]));
        let Some(at) = ready else {
            // Every step left waits for another that is left, so walking on comes round.
            let mut path = vec![done.iter().position(|d| !d).unwrap_or(0)];
            loop {
                let here = path[path.len() - 1];
                let next = takes(here)
                    .iter()
                    .copied()
                    .find(|a| !done[*a])
                    .unwrap_or(here);
                let met = path.iter().position(|p| *p == next);
                path.push(next);
                if let Some(from) = met {
                    let circle: Vec<&str> =
                        path[from..].iter().map(|p| steps[*p].id.as_str()).collect();
                    return wrong(
                        "nodes",
                        format!(
                            "these steps wait for each other in a circle: {}",
                            circle.join(" -> ")
                        ),
                    );
                }
            }
        };
        done[at] = true;
        order.push(at);
    }
    Ok(order)
}
