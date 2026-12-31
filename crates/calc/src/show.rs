//! The calculation shown back: its formula, and its working.
//!
//! Both are made from the steps that were worked out and what they gave, so neither can say something else than the
//! answer. Each line is plain text, with LaTeX beside it.
//!
//! **The formula** has a line for each answer, and for each step that is not written into the one that uses it. A step is
//! written into its user when exactly one step uses it, it is no answer, and its text is at most [`FOLD_AT`] characters.
//! So a small calculation reads as one equation: `t = C / I = 450/13 h`.
//!
//! **The working** is every step in order: its formula by name, the same with the values written in where each is at most
//! [`SUBSTITUTE_AT`] characters, and what it gave.

use crate::number;
use crate::steps::{Answers, Step, Steps, What, Worker};
use crate::unit::Unit;
use crate::work::{Quantity, Said};
use crate::{Line, RefusalKind, ShownValue, WorkedStep};

const FOLD_AT: usize = 80;
const SUBSTITUTE_AT: usize = 40;
/// A value longer than this is not repeated in a line.
const SHOW_VALUE_AT: usize = 80;

// How tightly a piece of a formula holds together: a piece is put in brackets where it holds looser than its place asks.
const OR: u8 = 10;
const XOR: u8 = 15;
const AND: u8 = 20;
const NOT: u8 = 30;
const CMP: u8 = 40;
const ADD: u8 = 50;
/// Looser than a product, so that `a * (b mod c)` keeps its brackets: without them it reads as `(a * b) mod c`.
const MOD: u8 = 55;
const MUL: u8 = 60;
const NEG: u8 = 70;
const FRAC: u8 = 75;
const POW: u8 = 80;
const CALL: u8 = 90;
const ATOM: u8 = 100;

/// A piece of a formula, as text and as LaTeX, each with how tightly it holds together.
#[derive(Debug, Clone)]
struct Piece {
    text: String,
    holds: u8,
    latex: String,
    latex_holds: u8,
}

impl Piece {
    fn new(text: String, holds: u8, latex: String, latex_holds: u8) -> Self {
        Self {
            text,
            holds,
            latex,
            latex_holds,
        }
    }

    fn at(&self, need: u8) -> String {
        if self.holds >= need {
            self.text.clone()
        } else {
            format!("({})", self.text)
        }
    }

    fn latex_at(&self, need: u8) -> String {
        if self.latex_holds >= need {
            self.latex.clone()
        } else {
            format!(r"\left({}\right)", self.latex)
        }
    }
}

fn latex_name(name: &str) -> String {
    format!(r"\text{{{}}}", name.replace('_', r"\_"))
}

fn latex_operator(name: &str) -> String {
    format!(r"\operatorname{{{}}}", name.replace('_', r"\_"))
}

fn latex_unit(unit: Option<&Unit>) -> String {
    match unit {
        Some(unit) if !unit.is_plain() => unit.latex(),
        _ => "1".into(),
    }
}

fn latex_number(text: &str) -> String {
    let (sign, digits) = text
        .strip_prefix('-')
        .map_or(("", text), |rest| ("-", rest));
    if let Some((above, below)) = digits.split_once('/') {
        return format!(r"{sign}\frac{{{above}}}{{{below}}}");
    }
    match digits.split_once('e') {
        Some((mantissa, power)) => format!(
            r"{sign}{mantissa}\times 10^{{{}}}",
            power.trim_start_matches('+')
        ),
        None => format!("{sign}{digits}"),
    }
}

fn of_name(id: &str) -> Piece {
    Piece::new(id.into(), ATOM, latex_name(id), ATOM)
}

/// A value's text ("450/13 h", "-1.4 mm", "true") as a piece.
fn of_value(text: &str) -> Piece {
    if matches!(text, "true" | "false") {
        return Piece::new(text.into(), ATOM, format!(r"\text{{{text}}}"), ATOM);
    }
    let (number, unit) = text.split_once(' ').unwrap_or((text, ""));
    let latex = latex_number(number);
    let negative = number.starts_with('-');
    if !unit.is_empty() {
        let holds = if negative { NEG } else { MUL };
        let unit = Unit::read(unit).map_or_else(|_| latex_name(unit), |u| u.latex());
        return Piece::new(text.into(), holds, format!(r"{latex}\,{unit}"), holds);
    }
    if negative {
        return Piece::new(text.into(), NEG, latex, NEG);
    }
    let (holds, latex_holds) = if number.contains('/') {
        (MUL, FRAC)
    } else {
        (ATOM, ATOM)
    };
    Piece::new(text.into(), holds, latex, latex_holds)
}

fn list(args: &[Piece], between: &str, piece: impl Fn(&Piece) -> String) -> String {
    args.iter().map(piece).collect::<Vec<_>>().join(between)
}

fn joined(op: &str, args: &[Piece]) -> Piece {
    let (holds, word, latex) = match op {
        "and" => (AND, "and", r"\land"),
        "or" => (OR, "or", r"\lor"),
        _ => (XOR, "xor", r"\oplus"),
    };
    Piece::new(
        list(args, &format!(" {word} "), |a| a.at(holds)),
        holds,
        list(args, &format!(" {latex} "), |a| a.latex_at(holds)),
        holds,
    )
}

/// Whether what a step gave is a temperature reading.
fn is_a_reading(shown: Option<&ShownValue>) -> bool {
    shown.is_some_and(|v| matches!(v.unit.as_str(), "degC" | "degF"))
}

/// One operation over the pieces it takes. A sum that gives a temperature `reading` keeps the brackets of what is added,
/// since there `t + (a - b)` and `(t + a) - b` are not the same.
fn of_step(worker: &Worker, args: &[Piece], reading: bool) -> Piece {
    let op = worker.op;
    let compared = |text: &str, latex: &str| {
        Piece::new(
            format!("{} {text} {}", args[0].at(CMP + 1), args[1].at(CMP + 1)),
            CMP,
            format!(
                "{} {latex} {}",
                args[0].latex_at(CMP + 1),
                args[1].latex_at(CMP + 1)
            ),
            CMP,
        )
    };
    let unit_text = worker.unit_text.as_deref().unwrap_or("");
    let unit_latex = || latex_unit(worker.unit.as_ref());
    match op {
        "add" => {
            let need = |i: usize| if reading && i > 0 { ADD + 1 } else { ADD };
            let sum = |piece: &dyn Fn(usize, &Piece) -> String| {
                args.iter()
                    .enumerate()
                    .map(|(i, a)| piece(i, a))
                    .collect::<Vec<_>>()
                    .join(" + ")
            };
            Piece::new(
                sum(&|i, a| a.at(need(i))),
                ADD,
                sum(&|i, a| a.latex_at(need(i))),
                ADD,
            )
        }
        "sub" => Piece::new(
            format!("{} - {}", args[0].at(ADD), args[1].at(ADD + 1)),
            ADD,
            format!("{} - {}", args[0].latex_at(ADD), args[1].latex_at(ADD + 1)),
            ADD,
        ),
        "mul" => Piece::new(
            list(args, " * ", |a| a.at(MUL)),
            MUL,
            list(args, r" \cdot ", |a| a.latex_at(MUL)),
            MUL,
        ),
        "div" => Piece::new(
            format!("{} / {}", args[0].at(MUL), args[1].at(MUL + 1)),
            MUL,
            format!(r"\frac{{{}}}{{{}}}", args[0].latex, args[1].latex),
            FRAC,
        ),
        "neg" => Piece::new(
            format!("-{}", args[0].at(NEG + 1)),
            NEG,
            format!("-{}", args[0].latex_at(NEG + 1)),
            NEG,
        ),
        "abs" => Piece::new(
            format!("|{}|", args[0].text),
            ATOM,
            format!(r"\left|{}\right|", args[0].latex),
            ATOM,
        ),
        "pow" => Piece::new(
            format!("{}^{}", args[0].at(POW + 1), args[1].at(POW + 1)),
            POW,
            format!("{}^{{{}}}", args[0].latex_at(POW + 1), args[1].latex),
            POW,
        ),
        "eq" => compared("==", r"\overset{?}{=}"),
        "ne" => compared("!=", r"\neq"),
        "lt" => compared("<", "<"),
        "le" => compared("<=", r"\le"),
        "gt" => compared(">", ">"),
        "ge" => compared(">=", r"\ge"),
        "and" | "or" | "xor" => joined(op, args),
        "not" => Piece::new(
            format!("not {}", args[0].at(NOT)),
            NOT,
            format!(r"\lnot {}", args[0].latex_at(NOT)),
            NOT,
        ),
        "nand" | "nor" => {
            let inner = joined(if op == "nand" { "and" } else { "or" }, args);
            Piece::new(
                format!("not ({})", inner.text),
                NOT,
                format!(r"\lnot\left({}\right)", inner.latex),
                NOT,
            )
        }
        "convert" => Piece::new(
            format!(
                "convert({}, {})",
                args[0].text,
                if unit_text.is_empty() { "1" } else { unit_text }
            ),
            CALL,
            format!(
                r"{}\left({},\ {}\right)",
                latex_operator("convert"),
                args[0].latex,
                unit_latex()
            ),
            CALL,
        ),
        "magnitude" => Piece::new(
            format!("magnitude({}, {unit_text})", args[0].text),
            CALL,
            format!(r"\left\{{{}\right\}}_{{{}}}", args[0].latex, unit_latex()),
            ATOM,
        ),
        "with_unit" => Piece::new(
            format!("with_unit({}, {unit_text})", args[0].text),
            CALL,
            format!(r"{}\,{}", args[0].latex_at(MUL + 1), unit_latex()),
            MUL,
        ),
        "k_of_n" => Piece::new(
            format!(
                "k_of_n({}; {})",
                args[0].text,
                list(&args[1..], ", ", |a| a.text.clone())
            ),
            CALL,
            format!(
                r"{}\left({};\ {}\right)",
                latex_operator("k_of_n"),
                args[0].latex,
                list(&args[1..], r",\ ", |a| a.latex.clone())
            ),
            CALL,
        ),
        "choose" => Piece::new(
            format!("choose({}, {})", args[0].text, args[1].text),
            CALL,
            format!(r"\binom{{{}}}{{{}}}", args[0].latex, args[1].latex),
            ATOM,
        ),
        "factorial" => Piece::new(
            format!("factorial({})", args[0].text),
            CALL,
            format!("{}!", args[0].latex_at(ATOM)),
            POW,
        ),
        "mod" => Piece::new(
            format!("{} mod {}", args[0].at(MUL), args[1].at(MUL + 1)),
            MOD,
            format!(
                r"{} \bmod {}",
                args[0].latex_at(MUL),
                args[1].latex_at(MUL + 1)
            ),
            MOD,
        ),
        "divides" => Piece::new(
            format!("divides({}, {})", args[0].text, args[1].text),
            CALL,
            format!(
                r"{} \mid {}",
                args[0].latex_at(CMP + 1),
                args[1].latex_at(CMP + 1)
            ),
            CMP,
        ),
        "to_number" => Piece::new(
            format!("to_number({})", args[0].text),
            CALL,
            format!(r"\left[{}\right]", args[0].latex),
            ATOM,
        ),
        "ceil" | "floor" | "round" => rounding(worker, &args[0]),
        _ => {
            let latex = match op {
                "min" => r"\min".into(),
                "max" => r"\max".into(),
                "gcd" => r"\gcd".into(),
                _ => latex_operator(op),
            };
            Piece::new(
                format!("{op}({})", list(args, ", ", |a| a.text.clone())),
                CALL,
                format!(
                    r"{latex}\left({}\right)",
                    list(args, r",\ ", |a| a.latex.clone())
                ),
                CALL,
            )
        }
    }
}

fn rounding(worker: &Worker, arg: &Piece) -> Piece {
    let op = worker.op;
    let places = worker.places.map(|p| format!("places={p}"));
    let mode = worker.mode.map(|m| format!("mode={}", m.name()));
    let beside: Vec<String> = places.into_iter().chain(mode).collect();
    if beside.is_empty() && op != "round" {
        let (left, right) = if op == "ceil" {
            (r"\lceil", r"\rceil")
        } else {
            (r"\lfloor", r"\rfloor")
        };
        let latex = format!(r"\left{left} {} \right{right}", arg.latex);
        return Piece::new(format!("{op}({})", arg.text), CALL, latex, ATOM);
    }
    let text = std::iter::once(arg.text.clone())
        .chain(beside.iter().cloned())
        .collect::<Vec<_>>()
        .join(", ");
    let latex: String = beside
        .iter()
        .map(|b| format!(r";\ {}", latex_name(b)))
        .collect();
    Piece::new(
        format!("{op}({text})"),
        CALL,
        format!(r"{}\left({}{latex}\right)", latex_operator(op), arg.latex),
        CALL,
    )
}

/// A value as it is written: in a simpler unit where the arithmetic chose its unit, and its exact fraction beside a
/// number that is rounded.
pub(crate) fn value(step: &Step, said: &Said) -> ShownValue {
    let q = match said {
        Said::Truth(t) => {
            return ShownValue {
                node: step.id.clone(),
                value: t.to_string(),
                exact: None,
                simplified_from: None,
                number: String::new(),
                unit: String::new(),
            };
        }
        Said::Number(q) => q,
    };
    // An input stands as it was given, and a unit that a step names is the one it asked for.
    let by_rule = matches!(&step.what, What::Worked(w) if !matches!(w.op, "convert" | "with_unit" | "magnitude"));
    let simpler = if by_rule { q.unit.simpler() } else { None };
    let (shown, simplified_from) = match simpler {
        Some((unit, factor)) => (
            Quantity::new(q.number.times(&factor), unit),
            Some(q.unit.text()),
        ),
        None => (q.clone(), None),
    };
    let unit = shown.unit.text();
    let with_unit = |text: &str| {
        if unit.is_empty() {
            text.to_string()
        } else {
            format!("{text} {unit}")
        }
    };
    let (number, exact) = number::write(&shown.number);
    ShownValue {
        node: step.id.clone(),
        value: with_unit(&number),
        exact: exact.map(|e| with_unit(&e)),
        simplified_from,
        number,
        unit,
    }
}

/// The end of a line: what it gave, exactly. A long value is named by its length.
fn ending(shown: &ShownValue) -> (String, String) {
    let text = shown.exactly();
    let long = text.chars().count();
    if long > SHOW_VALUE_AT {
        let long = grouped(long);
        return (
            format!(" = (a {long}-character value: see \"values\")"),
            format!(r" = \text{{(a {long}-character value: see values)}}"),
        );
    }
    (format!(" = {text}"), format!(" = {}", of_value(text).latex))
}

fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A step by its name, or by its number when it is a number written in the formula.
fn called(step: &Step) -> Piece {
    step.literal().map_or_else(|| of_name(&step.id), of_value)
}

/// The formula and the working. `values` holds what each step gave, by its place in the list; `stopped` is the step that
/// was refused, with what kind of refusal it was.
pub(crate) fn render(
    steps: &Steps,
    values: &[Option<ShownValue>],
    stopped: Option<(usize, RefusalKind)>,
) -> (Vec<Line>, Vec<WorkedStep>) {
    let answers = steps.results();
    // A single answer that nobody named is shown as any other.
    debug_assert!(!matches!(steps.answers, Answers::Last) || answers.len() == 1);
    let count = steps.steps.len();
    let mut uses = vec![0usize; count];
    for step in &steps.steps {
        if let What::Worked(w) = &step.what {
            for a in &w.args {
                uses[*a] += 1;
            }
        }
    }
    let mut formula = Vec::new();
    let mut whole: Vec<Option<Piece>> = vec![None; count];
    let mut folded = vec![false; count];
    for &at in &steps.order {
        let step = &steps.steps[at];
        let mut line = of_name(&step.id);
        if let What::Worked(w) = &step.what {
            let pick = |a: &usize| match &whole[*a] {
                Some(piece) if folded[*a] => piece.clone(),
                _ => called(&steps.steps[*a]),
            };
            let piece = of_step(
                w,
                &w.args.iter().map(pick).collect::<Vec<_>>(),
                is_a_reading(values[at].as_ref()),
            );
            folded[at] =
                uses[at] == 1 && !answers.contains(&at) && piece.text.chars().count() <= FOLD_AT;
            line.text += &format!(" = {}", piece.text);
            line.latex += &format!(" = {}", piece.latex);
            whole[at] = Some(piece);
            if folded[at] {
                continue;
            }
        } else if !answers.contains(&at) {
            continue;
        }
        if let Some(shown) = &values[at] {
            let (text, latex) = ending(shown);
            line.text += &text;
            line.latex += &latex;
        }
        formula.push(Line {
            node: step.id.clone(),
            text: line.text,
            latex: line.latex,
        });
    }
    (formula, working(steps, values, stopped))
}

fn working(
    steps: &Steps,
    values: &[Option<ShownValue>],
    stopped: Option<(usize, RefusalKind)>,
) -> Vec<WorkedStep> {
    let mut out = Vec::new();
    for &at in &steps.order {
        let step = &steps.steps[at];
        // A number written in the formula stands where it is used.
        if step.literal().is_some() {
            continue;
        }
        let here = values[at].as_ref();
        let refused = stopped.filter(|(s, _)| *s == at);
        if here.is_none() && refused.is_none() {
            break;
        }
        let mut line = of_name(&step.id);
        if let What::Worked(w) = &step.what {
            let by_name = of_step(
                w,
                &w.args
                    .iter()
                    .map(|a| called(&steps.steps[*a]))
                    .collect::<Vec<_>>(),
                is_a_reading(here),
            );
            line.text += &format!(" = {}", by_name.text);
            line.latex += &format!(" = {}", by_name.latex);
            let given: Option<Vec<&str>> = w
                .args
                .iter()
                .map(|a| values[*a].as_ref().map(ShownValue::exactly))
                .collect();
            if let Some(given) =
                given.filter(|g| g.iter().all(|t| t.chars().count() <= SUBSTITUTE_AT))
            {
                let written_in = of_step(
                    w,
                    &given.iter().map(|t| of_value(t)).collect::<Vec<_>>(),
                    is_a_reading(here),
                );
                line.text += &format!(" = {}", written_in.text);
                line.latex += &format!(" = {}", written_in.latex);
            }
        }
        if let Some(shown) = here {
            let (text, latex) = ending(shown);
            line.text += &text;
            line.latex += &latex;
        }
        let label = match (&step.what, refused) {
            (_, Some((_, kind))) => format!("refused: {}", kind.name()),
            (What::Given { .. }, None) => "given".into(),
            (What::Worked(_), None) => "exact".into(),
        };
        out.push(WorkedStep {
            step: out.len() + 1,
            node: step.id.clone(),
            text: line.text,
            latex: line.latex,
            label,
        });
        if refused.is_some() {
            break;
        }
    }
    out
}
