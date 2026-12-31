//! Working a calculation out: every step in order, exactly, within the bounds that were handed in.
//!
//! A step that cannot be done is refused with its reason, and nothing after it is worked out. Nothing is ever answered
//! as nearly right.

use std::cmp::Ordering;

use num_bigint::BigInt;
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};

use crate::number::{self, Fraction};
use crate::steps::{Mode, Step, What, Worker};
use crate::temperature;
use crate::unit::{PowerTooHigh, Unit};
use crate::{Bounds, RefusalKind, Refusing};

/// A number with its unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Quantity {
    pub(crate) number: Fraction,
    pub(crate) unit: Unit,
}

impl Quantity {
    pub(crate) fn new(number: Fraction, unit: Unit) -> Self {
        Self { number, unit }
    }

    fn plain(number: Fraction) -> Self {
        Self::new(number, Unit::plain())
    }

    fn text(&self) -> String {
        let (number, _) = number::write(&self.number);
        if self.unit.is_plain() {
            number
        } else {
            format!("{number} {}", self.unit.text())
        }
    }
}

/// What a step gives: a number with its unit, or true or false.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Said {
    Number(Quantity),
    Truth(bool),
}

/// What a comparison asks of the order of its two values.
pub(crate) fn compare(op: &str) -> Option<fn(Ordering) -> bool> {
    Some(match op {
        "eq" => Ordering::is_eq,
        "ne" => Ordering::is_ne,
        "lt" => Ordering::is_lt,
        "le" => Ordering::is_le,
        "gt" => Ordering::is_gt,
        "ge" => Ordering::is_ge,
        _ => return None,
    })
}

/// The exact number that turns a value in one unit into another. Refuses two that measure different things.
pub(crate) fn conversion(from: &Unit, to: &Unit, op: &str) -> Result<Fraction, Refusing> {
    if from == to {
        return Ok(Fraction::one());
    }
    let (dims_from, dims_to) = (from.dimension(), to.dimension());
    if dims_from == dims_to {
        return Ok(from.size().over(&to.size()));
    }
    let (said, first, second) = if op == "convert" {
        (
            format!("convert cannot turn {} into {}", from.shown(), to.shown()),
            from,
            to,
        )
    } else {
        (
            format!("{op} cannot combine {} and {}", to.shown(), from.shown()),
            to,
            from,
        )
    };
    let (money, other_money) = (first.currencies(), second.currencies());
    let why = if first.mixes_deg_and_rad(second) {
        "deg and rad differ by pi/180, which no exact number holds, so the two are never mixed"
            .to_string()
    } else if !money.is_empty() && !other_money.is_empty() && money != other_money {
        "they are different currencies, and no exchange rate is held here. Give the rate as an input with its date and \
         source, such as 0.92 EUR/USD, and multiply by it"
            .to_string()
    } else {
        format!(
            "they measure different things ({} and {}). Nothing was worked out, and no unit was dropped",
            first.measures(),
            second.measures()
        )
    };
    Err(Refusing::over(
        RefusalKind::UnitMismatch,
        &[first, second],
        format!("{said}: {why}"),
    ))
}

/// What the bounds allow, and what has been spent of them.
#[derive(Debug)]
pub(crate) struct Guard {
    bounds: Bounds,
    ceiling: BigInt,
    spent: u64,
}

impl Guard {
    pub(crate) fn new(bounds: Bounds) -> Self {
        Self {
            bounds,
            ceiling: number::ten_to(bounds.digits),
            spent: 0,
        }
    }

    /// Counts one operation on numbers of these sizes, before it is done. Bringing a fraction to lowest terms grows with
    /// the square of its length, so that is what is counted.
    pub(crate) fn spend(&mut self, words: u64) -> Result<(), Refusing> {
        self.spent = self.spent.saturating_add(words.saturating_mul(words));
        if self.spent > self.bounds.work {
            return Err(Refusing::new(
                RefusalKind::PastTheBounds,
                format!(
                    "this calculation is more work than the {} it was given",
                    self.bounds.work
                ),
            ));
        }
        Ok(())
    }

    fn too_long(&self, digits: usize, at_least: bool, what: &str) -> Refusing {
        let long = if at_least {
            if digits == usize::MAX {
                "far more".into()
            } else {
                format!("at least {digits}")
            }
        } else {
            digits.to_string()
        };
        Refusing::new(
            RefusalKind::PastTheBounds,
            format!(
                "{what} has {long} digits: an exact number may have {} here",
                self.bounds.digits
            ),
        )
    }

    pub(crate) fn check(&self, q: &Fraction, what: &str) -> Result<(), Refusing> {
        for part in [q.num(), q.den()] {
            if *part.magnitude() >= *self.ceiling.magnitude() {
                return Err(self.too_long(number::digits(part), false, what));
            }
        }
        Ok(())
    }

    /// Refuses a number known, before it is made, to have at least so many digits.
    fn check_before(&self, digits: usize, what: &str) -> Result<(), Refusing> {
        if digits > self.bounds.digits {
            Err(self.too_long(digits, true, what))
        } else {
            Ok(())
        }
    }
}

/// No more digits than `base` to the power `n` has, from the size of `base` alone.
fn at_least_digits(base: &BigInt, n: u64) -> usize {
    let bits = base.bits();
    if bits <= 1 || n == 0 {
        return 1;
    }
    let digits = u128::from(n) * u128::from(bits - 1) * 30_102 / 100_000 + 1;
    usize::try_from(digits).unwrap_or(usize::MAX)
}

fn number<'a>(op: &str, said: &'a Said, name: &str) -> Result<&'a Quantity, Refusing> {
    match said {
        Said::Number(q) => Ok(q),
        Said::Truth(t) => Err(Refusing::new(
            RefusalKind::TypeMismatch,
            format!("{op} takes numbers, and \"{name}\" is {t}"),
        )),
    }
}

fn truth(op: &str, said: &Said, name: &str) -> Result<bool, Refusing> {
    match said {
        Said::Truth(t) => Ok(*t),
        Said::Number(q) => Err(Refusing::new(
            RefusalKind::TypeMismatch,
            format!(
                "{op} takes true or false, and \"{name}\" is the number {}",
                q.text()
            ),
        )),
    }
}

/// An exact whole number with no unit, at least `least` where that is given.
fn whole(op: &str, said: &Said, name: &str, least: Option<i32>) -> Result<BigInt, Refusing> {
    let q = number(op, said, name)?;
    if !q.unit.is_plain() {
        return Err(Refusing::over(
            RefusalKind::UnitMismatch,
            &[&q.unit, &Unit::plain()],
            format!(
                "{op} takes a whole number with no unit, and \"{name}\" is {}",
                q.text()
            ),
        ));
    }
    let low = least.is_some_and(|l| *q.number.num() < BigInt::from(l));
    if !q.number.is_whole() || low {
        let from = least
            .map(|l| format!(" of at least {l}"))
            .unwrap_or_default();
        return Err(Refusing::new(
            RefusalKind::OutOfDomain,
            format!(
                "{op} takes a whole number{from}, and \"{name}\" is {}",
                q.text()
            ),
        ));
    }
    Ok(q.number.num().clone())
}

/// What one step gives, from what the steps it takes gave.
pub(crate) fn one(
    step: &Step,
    args: &[&Said],
    names: &[&str],
    guard: &mut Guard,
) -> Result<Said, Refusing> {
    let What::Worked(worker) = &step.what else {
        // An input: read already, and held to the same bound as anything else.
        let What::Given { value, .. } = &step.what else {
            unreachable!()
        };
        if let Said::Number(q) = value {
            guard.check(&q.number, "the value")?;
        }
        return Ok(value.clone());
    };
    let op = worker.op;
    let said = match op {
        "and" | "or" | "not" | "nand" | "nor" | "xor" => {
            let mut held = Vec::with_capacity(args.len());
            for (a, n) in args.iter().zip(names) {
                held.push(truth(op, a, n)?);
            }
            Said::Truth(match op {
                "and" => held.iter().all(|t| *t),
                "or" => held.iter().any(|t| *t),
                "nand" => !held.iter().all(|t| *t),
                "nor" => !held.iter().any(|t| *t),
                "xor" => held.iter().filter(|t| **t).count() % 2 == 1,
                _ => !held[0],
            })
        }
        "count_true" | "to_number" => {
            let mut count = 0u32;
            for (a, n) in args.iter().zip(names) {
                count += u32::from(truth(op, a, n)?);
            }
            Said::Number(Quantity::plain(Fraction::whole(count)))
        }
        "k_of_n" => k_of_n(args, names)?,
        "choose" | "factorial" => Said::Number(Quantity::plain(Fraction::whole(counted(
            op, args, names, guard,
        )?))),
        "mod" | "divides" | "gcd" => of_whole_numbers(op, args, names, guard)?,
        "magnitude" | "with_unit" => Said::Number(named_unit(worker, args[0], names[0], guard)?),
        "ceil" | "floor" | "round" => {
            let q = number(op, args[0], names[0])?;
            guard.spend(q.number.words() + worker.places.unwrap_or(0).unsigned_abs() / 16)?;
            Said::Number(Quantity::new(to_places(&q.number, worker), q.unit.clone()))
        }
        _ => with_units(worker, args, names, guard)?,
    };
    if let Said::Number(q) = &said {
        guard.check(&q.number, "the result")?;
    }
    Ok(said)
}

fn with_units(
    worker: &Worker,
    args: &[&Said],
    names: &[&str],
    guard: &mut Guard,
) -> Result<Said, Refusing> {
    let op = worker.op;
    if let (Some(asked), [Said::Truth(a), Said::Truth(b)]) =
        (compare(op).filter(|_| matches!(op, "eq" | "ne")), args)
    {
        return Ok(Said::Truth(asked(a.cmp(b))));
    }
    let mut numbers = Vec::with_capacity(args.len());
    for (a, n) in args.iter().zip(names) {
        numbers.push(number(op, a, n)?.clone());
    }
    for q in &numbers {
        guard.spend(q.number.words())?;
    }
    if temperature::involved(op, &numbers, worker.unit.as_ref()) {
        return temperature::apply(op, &numbers, names, worker.unit.as_ref());
    }
    if let Some(asked) = compare(op) {
        let [a, b] = numbers.as_slice() else {
            unreachable!()
        };
        let factor = conversion(&b.unit, &a.unit, op)?;
        return Ok(Said::Truth(asked(a.number.cmp(&b.number.times(&factor)))));
    }
    arithmetic(worker, &numbers, names, guard).map(Said::Number)
}

fn arithmetic(
    worker: &Worker,
    args: &[Quantity],
    names: &[&str],
    guard: &mut Guard,
) -> Result<Quantity, Refusing> {
    let (op, first) = (worker.op, &args[0]);
    match op {
        "add" => {
            let mut total = first.number.clone();
            for q in &args[1..] {
                let factor = conversion(&q.unit, &first.unit, op)?;
                guard.spend(total.words() + q.number.words() + factor.words())?;
                total = total.plus(&q.number.times(&factor));
                guard.check(&total, "the sum so far")?;
            }
            Ok(Quantity::new(total, first.unit.clone()))
        }
        "sub" => {
            let factor = conversion(&args[1].unit, &first.unit, op)?;
            guard.spend(first.number.words() + args[1].number.words() + factor.words())?;
            Ok(Quantity::new(
                first.number.minus(&args[1].number.times(&factor)),
                first.unit.clone(),
            ))
        }
        "min" | "max" => {
            let mut chosen = first.number.clone();
            for q in &args[1..] {
                let factor = conversion(&q.unit, &first.unit, op)?;
                guard.spend(chosen.words() + q.number.words() + factor.words())?;
                let here = q.number.times(&factor);
                if (op == "min" && here < chosen) || (op == "max" && here > chosen) {
                    chosen = here;
                }
            }
            Ok(Quantity::new(chosen, first.unit.clone()))
        }
        "neg" => Ok(Quantity::new(first.number.negated(), first.unit.clone())),
        "abs" => Ok(Quantity::new(first.number.absolute(), first.unit.clone())),
        "mul" => {
            let mut made = first.clone();
            for q in &args[1..] {
                made = product(&made, &q.number, &q.unit, guard)?;
                guard.check(&made.number, "the product so far")?;
            }
            Ok(made)
        }
        "div" => {
            let by = &args[1];
            if by.number.is_zero() {
                return Err(Refusing::new(
                    RefusalKind::DivisionByZero,
                    format!(
                        "div: \"{}\" is zero ({}), and nothing is divided by zero",
                        names[1],
                        by.text()
                    ),
                ));
            }
            product(
                first,
                &Fraction::one().over(&by.number),
                &by.unit.inverted(),
                guard,
            )
        }
        "pow" => power(first, &args[1], names, guard).map_err(|mut refusing| {
            if worker.digits.is_some() && refusing.kind == RefusalKind::PastTheBounds {
                refusing.kind = RefusalKind::NotHere;
                refusing.reason += ", and rounded to so many digits it is not worked out here yet";
            }
            refusing
        }),
        "convert" => {
            let to = worker.unit.clone().unwrap_or_default();
            let factor = conversion(&first.unit, &to, op).map_err(|refusing| {
                if first.unit.differs_by_pi(&to) {
                    return Refusing::over(
                        RefusalKind::NotHere,
                        &[&first.unit, &to],
                        format!(
                            "turning {} into {} takes pi/180, which gives a rounded value, and rounded values are not \
                             worked out here yet",
                            first.unit.text(),
                            to.text()
                        ),
                    );
                }
                refusing
            })?;
            guard.spend(first.number.words() + factor.words())?;
            Ok(Quantity::new(
                first.number.times(&factor),
                first.unit.converted_to(&to),
            ))
        }
        _ => unreachable!("an operator that is read is worked out"),
    }
}

fn too_high(_: PowerTooHigh) -> Refusing {
    Refusing::new(
        RefusalKind::PastTheBounds,
        "the result's unit would have a power above 1000".into(),
    )
}

fn product(
    a: &Quantity,
    number: &Fraction,
    unit: &Unit,
    guard: &mut Guard,
) -> Result<Quantity, Refusing> {
    let (unit, scale) = a.unit.times(unit).map_err(too_high)?;
    guard.spend(a.number.words() + number.words() + scale.words())?;
    Ok(Quantity::new(a.number.times(number).times(&scale), unit))
}

fn power(
    first: &Quantity,
    exponent: &Quantity,
    names: &[&str],
    guard: &mut Guard,
) -> Result<Quantity, Refusing> {
    if !exponent.unit.is_plain() {
        return Err(Refusing::new(
            RefusalKind::BadExponent,
            format!(
                "pow: the exponent \"{}\" is {}; it must be a plain number",
                names[1],
                exponent.text()
            ),
        ));
    }
    if !exponent.number.is_whole() {
        return Err(Refusing::new(
            RefusalKind::NotHere,
            format!(
                "pow: the exponent \"{}\" is {}. A power that is not whole is a root, which gives a rounded value, and \
                 rounded values are not worked out here yet",
                names[1],
                exponent.text()
            ),
        ));
    }
    let n = exponent.number.num();
    if first.number.is_zero() && n.is_negative() {
        return Err(Refusing::new(
            RefusalKind::DivisionByZero,
            format!(
                "pow: \"{}\" is zero, and a negative power of zero divides by zero",
                names[0]
            ),
        ));
    }
    if first.number.is_zero() && n.is_zero() {
        return Err(Refusing::new(
            RefusalKind::Undefined,
            "pow: zero to the power zero has no single agreed value, so none is picked".into(),
        ));
    }
    let far = if n.is_negative() { i64::MIN } else { i64::MAX };
    let times = n.to_i64().unwrap_or(far);
    let (unit, percent_folded) = first.unit.to_the(times).map_err(too_high)?;
    // A percentage goes into the number before the power, so that what is sized is what is worked out.
    let base = if percent_folded {
        first.number.times(&first.unit.without_percent().1)
    } else {
        first.number.clone()
    };
    let small = |part: &BigInt| part.magnitude().bits() <= 1;
    if small(base.num()) && small(base.den()) {
        // 0, 1 or -1, to a power of any size.
        let odd = n.is_odd() || base.num().is_zero();
        return Ok(Quantity::new(
            if odd { base } else { Fraction::one() },
            unit,
        ));
    }
    for part in [base.num(), base.den()] {
        guard.check_before(at_least_digits(part, times.unsigned_abs()), "the power")?;
    }
    guard.spend(base.words().saturating_mul(times.unsigned_abs()))?;
    let raised = base.to_the(times);
    guard.check(&raised, "the power")?;
    Ok(Quantity::new(raised, unit))
}

/// The value at so many decimal places, as the step says to round.
fn to_places(q: &Fraction, worker: &Worker) -> Fraction {
    let places = worker.places.unwrap_or(0);
    let power = Fraction::whole(number::ten_to(
        usize::try_from(places.unsigned_abs()).unwrap_or(usize::MAX),
    ));
    let scaled = if places >= 0 {
        q.times(&power)
    } else {
        q.over(&power)
    };
    let down = scaled.floor();
    let up = if scaled.is_whole() {
        false
    } else {
        match worker.op {
            "floor" => false,
            "ceil" => true,
            _ => {
                let twice = scaled
                    .minus(&Fraction::whole(down.clone()))
                    .times(&Fraction::whole(2));
                match (
                    twice.cmp(&Fraction::one()),
                    worker.mode.unwrap_or(Mode::Even),
                ) {
                    (Ordering::Greater, _) | (Ordering::Equal, Mode::Up) => true,
                    (Ordering::Less, _) | (Ordering::Equal, Mode::Down) => false,
                    (Ordering::Equal, Mode::Even) => down.is_odd(),
                    (Ordering::Equal, Mode::AwayFromZero) => !q.is_negative(),
                    (Ordering::Equal, Mode::TowardZero) => q.is_negative(),
                }
            }
        }
    };
    let kept = Fraction::whole(if up { down + 1 } else { down });
    if places >= 0 {
        kept.over(&power)
    } else {
        kept.times(&power)
    }
}

fn k_of_n(args: &[&Said], names: &[&str]) -> Result<Said, Refusing> {
    let votes = args.len() - 1;
    let k = match args[0] {
        Said::Number(q) => q,
        Said::Truth(t) => {
            return Err(Refusing::new(
                RefusalKind::TypeMismatch,
                format!(
                    "k_of_n takes a whole number first, and \"{}\" is {t}",
                    names[0]
                ),
            ));
        }
    };
    let within =
        k.number.is_whole() && !k.number.is_negative() && *k.number.num() <= BigInt::from(votes);
    if !k.unit.is_plain() || !within {
        let kind = if k.unit.is_plain() {
            RefusalKind::OutOfDomain
        } else {
            RefusalKind::UnitMismatch
        };
        return Err(Refusing::new(
            kind,
            format!(
                "k_of_n takes a whole number from 0 to {votes} first, and \"{}\" is {}",
                names[0],
                k.text()
            ),
        ));
    }
    let mut count = 0usize;
    for (a, n) in args[1..].iter().zip(&names[1..]) {
        count += usize::from(truth("k_of_n", a, n)?);
    }
    Ok(Said::Truth(BigInt::from(count) >= *k.number.num()))
}

/// `choose` and `factorial`, sized before they are worked out.
fn counted(
    op: &str,
    args: &[&Said],
    names: &[&str],
    guard: &mut Guard,
) -> Result<BigInt, Refusing> {
    let n = whole(op, args[0], names[0], Some(0))?;
    let past = |guard: &Guard| guard.too_long(usize::MAX, true, op);
    if op == "factorial" {
        let Some(n) = n.to_u64() else {
            return Err(past(guard));
        };
        // n! is at least (n/3)^n.
        guard.check_before(
            at_least_digits(&BigInt::from((n / 3).max(1)), n),
            "the factorial",
        )?;
        let mut made = BigInt::one();
        for i in 2..=n {
            made *= i;
            guard.spend(1 + made.bits() / 640)?;
        }
        return Ok(made);
    }
    let k = whole(op, args[1], names[1], Some(0))?;
    if k > n {
        return Ok(BigInt::zero());
    }
    let j = k.clone().min(&n - &k);
    if j.is_zero() {
        return Ok(BigInt::one());
    }
    // C(n, j) is at least (n/j)^j.
    let Some(times) = j.to_u64() else {
        return Err(past(guard));
    };
    guard.check_before(
        at_least_digits(&(&n / &j), times),
        "the number of ways to choose",
    )?;
    let mut made = BigInt::one();
    for i in 0..times {
        made = made * (&n - i) / (i + 1);
        guard.spend(1 + made.bits() / 640)?;
    }
    Ok(made)
}

fn of_whole_numbers(
    op: &str,
    args: &[&Said],
    names: &[&str],
    guard: &mut Guard,
) -> Result<Said, Refusing> {
    let mut numbers = Vec::with_capacity(args.len());
    for (a, n) in args.iter().zip(names) {
        numbers.push(whole(op, a, n, None)?);
    }
    guard.spend(numbers.iter().map(|n| n.bits() / 64 + 1).sum())?;
    Ok(match (op, numbers.as_slice()) {
        ("mod", [_, b]) if b.is_zero() => {
            return Err(Refusing::new(
                RefusalKind::DivisionByZero,
                format!(
                    "mod: \"{}\" is zero, and there is no remainder on division by zero",
                    names[1]
                ),
            ));
        }
        // The remainder with the sign of what is divided by.
        ("mod", [a, b]) => Said::Number(Quantity::plain(Fraction::whole(a.mod_floor(b)))),
        ("divides", [d, n]) => Said::Truth(if d.is_zero() {
            n.is_zero()
        } else {
            (n % d).is_zero()
        }),
        _ => {
            let shared = numbers.iter().fold(BigInt::zero(), |g, n| g.gcd(n));
            Said::Number(Quantity::plain(Fraction::whole(shared)))
        }
    })
}

/// `magnitude`: how many of a unit a quantity is. `with_unit`: a unit put on a plain number, as its source states it.
fn named_unit(
    worker: &Worker,
    said: &Said,
    name: &str,
    guard: &mut Guard,
) -> Result<Quantity, Refusing> {
    let (op, q) = (worker.op, number(worker.op, said, name)?);
    let unit = worker.unit.clone().unwrap_or_default();
    if op == "magnitude" {
        let convert = Worker {
            op: "convert",
            ..worker.clone()
        };
        let turned = with_units(&convert, &[said], &[name], guard).map_err(|mut r| {
            if r.kind != RefusalKind::PastTheBounds {
                r.reason = format!(
                    "magnitude takes \"{name}\" ({}) as a number of {} only when it measures what that unit does. {}",
                    q.text(),
                    unit.text(),
                    r.reason
                );
            }
            r
        })?;
        return match turned {
            Said::Number(q) => Ok(Quantity::plain(q.number)),
            Said::Truth(_) => unreachable!("a conversion gives a number"),
        };
    }
    let (left, percent) = q.unit.without_percent();
    if !left.is_plain() {
        return Err(Refusing::over(
            RefusalKind::UnitMismatch,
            &[&q.unit, &unit],
            format!(
                "with_unit puts a unit on a plain number, and \"{name}\" is {}. A unit is never replaced: use convert to \
                 change one, or magnitude to take its number in a named unit first",
                q.text()
            ),
        ));
    }
    Ok(Quantity::new(q.number.times(&percent), unit))
}
