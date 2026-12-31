//! `calc`: works out a calculation exactly, with its units, shows its formula and its working, and writes it as text
//! that can be run again.
//!
//! It keeps [interface 19](../../../docs/interfaces/19-a-calculation.md) (a calculation). It uses no other module, reads
//! no file, no clock and no setting, and knows nothing of what a calculation is for. How it works is in
//! `docs/detailed-design/16-calc.md`.
//!
//! ```
//! use calc::{Bounds, Calculation, Formula, Input, Source};
//!
//! let formula = Formula {
//!     text: "capacity / draw",
//!     result: "lasts",
//!     unit: Some("h"),
//!     inputs: &[
//!         Input { name: "capacity", value: "450 mAh", source: Some(Source::Text("the cell's datasheet".into())), note: None },
//!         Input { name: "draw", value: "13 mA", source: None, note: Some("measured on the bench") },
//!     ],
//! };
//! let calculation = Calculation::from_formula(&formula)?;
//! let worked = calculation.work_out(&Bounds::default()).map_err(|refused| refused.reason)?;
//! assert_eq!(worked.results[0].exactly(), "450/13 h");
//! assert_eq!(worked.formula[0].text, "lasts = convert(capacity / draw, h) = 450/13 h");
//! assert_eq!(calculation.without_source(), ["draw"]);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Nothing is ever nearly right: a calculation is exact, or it is refused with the reason. A value whose decimal does not
//! end is written rounded with its exact fraction beside it, and what is worked out next takes the exact one.

mod formula;
mod kept;
mod number;
mod show;
mod steps;
mod temperature;
mod unit;
mod work;

use std::collections::BTreeMap;
use std::fmt;

use serde_json::Value;

use steps::{Steps, What};
use unit::Unit;
use work::Guard;

/// Where an input's value came from: kept word for word and never read here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// In words.
    Text(String),
    /// A few named texts, whose names the calling program gives a meaning to.
    Named(BTreeMap<String, String>),
}

impl Source {
    fn to_json(&self) -> Value {
        match self {
            Source::Text(text) => text.clone().into(),
            Source::Named(named) => named
                .iter()
                .map(|(k, v)| (k.clone(), Value::from(v.clone())))
                .collect(),
        }
    }
}

/// One input of a formula.
#[derive(Debug, Clone)]
pub struct Input<'a> {
    /// What the formula calls it.
    pub name: &'a str,
    /// Its value with its unit: `"1.4 mm"`, `"0.1"`, `"1/3"`, `"true"`.
    pub value: &'a str,
    /// Where the value came from.
    pub source: Option<Source>,
    /// Anything else to keep with it.
    pub note: Option<&'a str>,
}

/// A calculation written as a formula over named inputs.
#[derive(Debug, Clone)]
pub struct Formula<'a> {
    /// Such as `"capacity / draw"`.
    pub text: &'a str,
    /// What the answer is called.
    pub result: &'a str,
    /// The unit the answer is wanted in; left out, it is what the arithmetic gives.
    pub unit: Option<&'a str>,
    /// Every name in the formula, and no other.
    pub inputs: &'a [Input<'a>],
}

/// How much a calculation may take. Neither is a time, so the same calculation is stopped at the same place on every
/// machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    /// The most digits an exact number may have, above or below its fraction line.
    pub digits: usize,
    /// The most work: for each operation the square of the length of its numbers, in 64-bit words, added up.
    pub work: u64,
}

impl Default for Bounds {
    /// Far past what an everyday calculation needs, and worked out in about a second at the worst.
    fn default() -> Self {
        Self {
            digits: 2_000,
            work: 100_000_000,
        }
    }
}

/// Why a calculation was not read. Nothing was worked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotRead {
    /// Where in what was given: `nodes[2].unit`, `inputs[0].value`, `formula`.
    pub place: String,
    /// What is wrong there, in words.
    pub problem: String,
    /// Whether it is wrong, or only not worked out here.
    pub because: Because,
}

/// Whether what was given is wrong, or right and not worked out here yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Because {
    /// It has to be put right.
    Wrong,
    /// It names an operator, a unit or a kind of value that a fuller calculator may have.
    NotHere(String),
}

impl NotRead {
    fn wrong(place: &str, problem: impl Into<String>) -> Self {
        Self {
            place: place.into(),
            problem: problem.into(),
            because: Because::Wrong,
        }
    }

    fn not_here(place: &str, name: &str, problem: impl Into<String>) -> Self {
        Self {
            place: place.into(),
            problem: problem.into(),
            because: Because::NotHere(name.into()),
        }
    }
}

impl fmt::Display for NotRead {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.place.is_empty() {
            f.write_str(&self.problem)
        } else {
            write!(f, "{}: {}", self.place, self.problem)
        }
    }
}

impl std::error::Error for NotRead {}

/// What kind of refusal it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RefusalKind {
    /// A number where true or false is taken, or the other way round.
    TypeMismatch,
    /// Two values that measure different things.
    UnitMismatch,
    /// Something divided by zero.
    DivisionByZero,
    /// Zero to the power zero.
    Undefined,
    /// An exponent with a unit.
    BadExponent,
    /// A number the operator does not take, such as a fraction where a whole number is.
    OutOfDomain,
    /// A temperature reading where only a change of temperature has a meaning.
    OffsetTemperature,
    /// More digits or more work than the bounds allow.
    PastTheBounds,
    /// The answer would be a rounded value, and those are not worked out here yet.
    NotHere,
}

impl RefusalKind {
    /// Its name as it is written: `unit_mismatch`.
    pub fn name(self) -> &'static str {
        match self {
            RefusalKind::TypeMismatch => "type_mismatch",
            RefusalKind::UnitMismatch => "unit_mismatch",
            RefusalKind::DivisionByZero => "division_by_zero",
            RefusalKind::Undefined => "undefined",
            RefusalKind::BadExponent => "bad_exponent",
            RefusalKind::OutOfDomain => "out_of_domain",
            RefusalKind::OffsetTemperature => "offset_temperature",
            RefusalKind::PastTheBounds => "exceeds_limits",
            RefusalKind::NotHere => "not_here",
        }
    }
}

/// A refusal as the step that makes it knows it.
#[derive(Debug)]
struct Refusing {
    kind: RefusalKind,
    reason: String,
    units: Vec<String>,
}

impl Refusing {
    fn new(kind: RefusalKind, reason: String) -> Self {
        Self {
            kind,
            reason,
            units: Vec::new(),
        }
    }

    fn over(kind: RefusalKind, units: &[&Unit], reason: String) -> Self {
        Self {
            kind,
            reason,
            units: units.iter().map(|u| u.text()).collect(),
        }
    }
}

/// A calculation that could not be finished: the step that was refused, and all that was worked out before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// The step.
    pub node: String,
    /// Its operator; `None` for an input.
    pub op: Option<String>,
    /// What kind of refusal.
    pub kind: RefusalKind,
    /// Why, in words.
    pub reason: String,
    /// The units that do not go together, where that is the reason; an empty one is a plain number.
    pub units: Vec<String>,
    /// What each step before it gave.
    pub values: Vec<ShownValue>,
    /// The formula, with the values there are.
    pub formula: Vec<Line>,
    /// The working, up to the step that was refused.
    pub working: Vec<WorkedStep>,
}

/// A value as it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownValue {
    /// The step that gave it.
    pub node: String,
    /// With its unit: `"0.3 mm"`, `"true"`.
    pub value: String,
    /// The exact fraction with its unit, where `value` is rounded.
    pub exact: Option<String>,
    /// The unit it was worked out in, where it is shown in a simpler one of the same kind.
    pub simplified_from: Option<String>,
    /// The number alone, as in `value`; empty for true and false.
    pub number: String,
    /// The unit alone; empty for a plain number and for true and false.
    pub unit: String,
}

impl ShownValue {
    /// The exact value with its unit.
    pub fn exactly(&self) -> &str {
        self.exact.as_deref().unwrap_or(&self.value)
    }

    /// The number as a binary fraction, for a program that keeps one; `None` for true and false, and for a number too
    /// large to be one.
    pub fn as_f64(&self) -> Option<f64> {
        self.number.parse().ok().filter(|n: &f64| n.is_finite())
    }
}

/// One line of the formula.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// The step it is about.
    pub node: String,
    /// `"t = C / I = 450/13 h"`.
    pub text: String,
    /// The same in LaTeX.
    pub latex: String,
}

/// One step of the working.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkedStep {
    /// Its number, from 1.
    pub step: usize,
    /// The step's id.
    pub node: String,
    /// Its formula, the same with the values written in, and what it gave.
    pub text: String,
    /// The same in LaTeX.
    pub latex: String,
    /// `given`, `exact`, or `refused: ` and the kind.
    pub label: String,
}

/// A calculation that was worked out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worked {
    /// The answers, in the order they were named: at least one.
    pub results: Vec<ShownValue>,
    /// What every step gave, in the order they were worked out.
    pub values: Vec<ShownValue>,
    /// The calculation as equations.
    pub formula: Vec<Line>,
    /// Every step.
    pub working: Vec<WorkedStep>,
    /// The calculation this is the answer to, so that what is kept is never another's.
    steps: Steps,
}

impl Worked {
    /// The calculation and what it gave as text, to be kept. The same calculation gives the same text everywhere.
    pub fn to_keep(&self) -> String {
        kept::write(self)
    }
}

/// What came of running a kept calculation again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RanAgain {
    /// The text is whole, and gives what it says.
    Same(Worked),
    /// What it gives now, and every place where the text says something else.
    Differs(Worked, Vec<Difference>),
    /// It could not be worked out, within these bounds or at all.
    Refused(Box<Refused>),
}

/// One place where a kept text and what it gives now differ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Difference {
    /// Where in the text.
    pub place: String,
    /// What the text says.
    pub kept: String,
    /// What it gives now.
    pub now: String,
}

/// A calculation, read and ready to be worked out.
#[derive(Debug, Clone)]
pub struct Calculation(Steps);

impl Calculation {
    /// From a list of steps as JSON: `{"nodes": [...], "result": ...}`.
    pub fn from_steps(steps: &Value) -> Result<Self, NotRead> {
        Steps::read(steps).map(Self)
    }

    /// From a formula written as text.
    pub fn from_formula(formula: &Formula<'_>) -> Result<Self, NotRead> {
        formula::read(formula).map(Self)
    }

    /// From a text that was kept. A text that was changed since is refused; [`run_again`] says how it differs.
    pub fn from_kept(text: &str) -> Result<Self, NotRead> {
        kept::from_kept(text)
    }

    /// The same calculation with another value for one input, and where that value came from.
    pub fn with_input(
        &self,
        name: &str,
        value: &str,
        source: Option<Source>,
    ) -> Result<Self, NotRead> {
        let mut changed = self.clone();
        let input = changed
            .0
            .steps
            .iter_mut()
            .find(|s| s.id == name && matches!(s.what, What::Given { .. }));
        let Some(input) = input else {
            return Err(NotRead::wrong(
                "inputs",
                format!("\"{name}\" is no input of this calculation"),
            ));
        };
        // A number that stood in the formula and is given anew is an input like any other.
        let note = input
            .note
            .take()
            .filter(|n| n != steps::WRITTEN_IN_THE_FORMULA);
        *input = steps::input(name, &Value::from(value), source, note, name)?;
        Ok(changed)
    }

    /// The inputs that do not say where their value came from, but for the numbers written in the formula itself.
    pub fn without_source(&self) -> Vec<&str> {
        let bare = |s: &&steps::Step| {
            matches!(s.what, What::Given { source: None, .. }) && s.literal().is_none()
        };
        self.0
            .steps
            .iter()
            .filter(bare)
            .map(|s| s.id.as_str())
            .collect()
    }

    /// Works it out.
    pub fn work_out(&self, bounds: &Bounds) -> Result<Worked, Box<Refused>> {
        let steps = &self.0;
        let mut guard = Guard::new(*bounds);
        let mut said = vec![None; steps.steps.len()];
        let mut shown: Vec<Option<ShownValue>> = vec![None; steps.steps.len()];
        let in_order = |shown: &[Option<ShownValue>]| {
            steps
                .order
                .iter()
                .filter_map(|at| shown[*at].clone())
                .collect()
        };
        for &at in &steps.order {
            let step = &steps.steps[at];
            let takes = match &step.what {
                What::Worked(w) => w.args.as_slice(),
                What::Given { .. } => &[],
            };
            let args: Vec<_> = takes.iter().filter_map(|a| said[*a].as_ref()).collect();
            let names: Vec<_> = takes.iter().map(|a| steps.steps[*a].id.as_str()).collect();
            match work::one(step, &args, &names, &mut guard) {
                Ok(gave) => {
                    shown[at] = Some(show::value(step, &gave));
                    said[at] = Some(gave);
                }
                Err(refusing) => {
                    let (formula, working) = show::render(steps, &shown, Some((at, refusing.kind)));
                    return Err(Box::new(Refused {
                        node: step.id.clone(),
                        op: match &step.what {
                            What::Worked(w) => Some(w.op.to_string()),
                            What::Given { .. } => None,
                        },
                        kind: refusing.kind,
                        reason: refusing.reason,
                        units: refusing.units,
                        values: in_order(&shown),
                        formula,
                        working,
                    }));
                }
            }
        }
        let (formula, working) = show::render(steps, &shown, None);
        let results = steps
            .results()
            .iter()
            .filter_map(|at| shown[*at].clone())
            .collect();
        Ok(Worked {
            results,
            values: in_order(&shown),
            formula,
            working,
            steps: steps.clone(),
        })
    }
}

/// Runs a kept calculation again and sets what it gives beside what the text says.
pub fn run_again(text: &str, bounds: &Bounds) -> Result<RanAgain, NotRead> {
    kept::run_again(text, bounds)
}
