//! Temperatures on a scale with an offset: `degC` and `degF`.
//!
//! A **reading** is a value whose whole unit is `degC` or `degF`: a point on a scale whose zero is not zero temperature. A
//! **change** is a difference of temperatures: `delta_degC`, `delta_degF`, `delta_K`, or a degree inside a compound unit.
//! `K` has no offset, so a value in K can be either; where that makes the answer differ the step is refused.
//!
//! - **convert**: a reading to `degC`, `degF` or `K`, and `K` to a scale. Never a reading into a change, nor a change into
//!   a reading.
//! - **add**: at most one reading; all that is added to it is a change, and the sum is a reading.
//! - **sub**: a reading less a reading is a change; a reading less a change is a reading; a reading less a `K` is refused,
//!   since 5 K could be either; a `K` less a reading is a change.
//! - **comparisons, min, max**: readings, and `K` as a temperature, on one scale. Never a reading with a change.
//! - **anything else** is refused on a reading.

use crate::number::Fraction;
use crate::unit::{self, Unit};
use crate::work::{Quantity, Said, compare, conversion};
use crate::{RefusalKind, Refusing};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Is {
    Reading,
    Kelvin,
    Change,
    Other,
}

fn is(unit: &Unit) -> Is {
    if unit.scale().is_some() {
        Is::Reading
    } else if *unit == unit::kelvin() {
        Is::Kelvin
    } else if unit.dimension() == unit::kelvin().dimension() {
        Is::Change
    } else {
        Is::Other
    }
}

/// Whether a step takes a reading, or turns something into one.
pub(crate) fn involved(op: &str, args: &[Quantity], to: Option<&Unit>) -> bool {
    args.iter().any(|q| q.unit.scale().is_some())
        || (op == "convert" && to.is_some_and(|u| u.scale().is_some()))
}

fn in_kelvin(q: &Quantity) -> Fraction {
    if q.unit.scale().is_none() {
        return q.number.clone();
    }
    q.number
        .times(&q.unit.size())
        .plus(&q.unit.zero_in_kelvin())
}

fn on_scale(kelvin: &Fraction, unit: &Unit) -> Fraction {
    if unit.scale().is_none() {
        return kelvin.clone();
    }
    kelvin.minus(&unit.zero_in_kelvin()).over(&unit.size())
}

fn refuse<T>(units: &[&Unit], reason: String) -> Result<T, Refusing> {
    Err(Refusing::over(
        RefusalKind::OffsetTemperature,
        units,
        reason,
    ))
}

/// One step that takes a temperature reading.
pub(crate) fn apply(
    op: &str,
    args: &[Quantity],
    names: &[&str],
    to: Option<&Unit>,
) -> Result<Said, Refusing> {
    match (op, args) {
        ("convert", [x]) => convert(x, names[0], to.unwrap_or(&x.unit)).map(Said::Number),
        ("add", _) => add(args).map(Said::Number),
        ("sub", [a, b]) => sub(a, b, names).map(Said::Number),
        ("eq" | "ne" | "lt" | "le" | "gt" | "ge" | "min" | "max", _) => {
            side_by_side(op, args, names)
        }
        _ => {
            let at = args
                .iter()
                .position(|q| q.unit.scale().is_some())
                .unwrap_or(0);
            let unit = &args[at].unit;
            refuse(
                &[unit],
                format!(
                    "{op} cannot take \"{}\", a temperature in {}: that scale's zero is not zero temperature, so a \
                     temperature on it is not multiplied, divided, raised to a power or turned in sign. Convert it to K \
                     first, or work with a change of temperature (delta_degC, delta_degF)",
                    names[at],
                    unit.text()
                ),
            )
        }
    }
}

fn convert(x: &Quantity, name: &str, to: &Unit) -> Result<Quantity, Refusing> {
    let turn = || format!("convert cannot turn {} into {}", x.unit.shown(), to.shown());
    match (is(&x.unit), is(to)) {
        (Is::Reading, Is::Reading | Is::Kelvin) | (Is::Kelvin, Is::Reading) => {
            Ok(Quantity::new(on_scale(&in_kelvin(x), to), to.clone()))
        }
        (Is::Reading, Is::Change) => refuse(
            &[&x.unit, to],
            format!(
                "{}: \"{name}\" is a temperature, and a change is the difference of two temperatures (sub)",
                turn()
            ),
        ),
        (Is::Change, Is::Reading) => refuse(
            &[&x.unit, to],
            format!(
                "{}: \"{name}\" is a change of temperature, and turning it as a temperature would be wrong by the scale's \
                 offset. Convert it to {} for the same change on that scale, or add it to a temperature to get one",
                turn(),
                to.change_of_scale().text()
            ),
        ),
        _ => {
            // One of the two measures something else, so this refuses, naming both.
            let factor = conversion(&x.unit, to, "convert")?;
            Ok(Quantity::new(x.number.times(&factor), to.clone()))
        }
    }
}

fn add(args: &[Quantity]) -> Result<Quantity, Refusing> {
    let readings: Vec<usize> = (0..args.len())
        .filter(|i| is(&args[*i].unit) == Is::Reading)
        .collect();
    let first = &args[readings[0]];
    if let Some(second) = readings.get(1).map(|i| &args[*i]) {
        return refuse(
            &[&first.unit, &second.unit],
            format!(
                "add cannot take two temperatures, {} and {}: their sum means nothing. The change between two temperatures \
                 is found with sub; a temperature is moved by adding a change (delta_degC, delta_degF or K)",
                first.unit.shown(),
                second.unit.shown()
            ),
        );
    }
    let mut total = first.number.clone();
    for (i, q) in args.iter().enumerate() {
        if i != readings[0] {
            total = total.plus(&q.number.times(&conversion(&q.unit, &first.unit, "add")?));
        }
    }
    Ok(Quantity::new(total, first.unit.clone()))
}

fn sub(a: &Quantity, b: &Quantity, names: &[&str]) -> Result<Quantity, Refusing> {
    match (is(&a.unit), is(&b.unit)) {
        (Is::Reading, Is::Reading) => Ok(Quantity::new(
            a.number.minus(&on_scale(&in_kelvin(b), &a.unit)),
            a.unit.change_of_scale(),
        )),
        (Is::Reading, Is::Kelvin) => refuse(
            &[&a.unit, &b.unit],
            format!(
                "sub cannot tell whether \"{}\", in K, is a temperature or a change of temperature, and the answers differ. \
                 Write a change as delta_K, delta_degC or delta_degF, or convert \"{}\" to K first",
                names[1], names[0]
            ),
        ),
        (Is::Reading, _) => {
            let factor = conversion(&b.unit, &a.unit, "sub")?;
            Ok(Quantity::new(
                a.number.minus(&b.number.times(&factor)),
                a.unit.clone(),
            ))
        }
        (Is::Kelvin, _) => Ok(Quantity::new(
            a.number.minus(&in_kelvin(b)),
            unit::kelvin_change(),
        )),
        (Is::Change, _) => refuse(
            &[&a.unit, &b.unit],
            format!(
                "sub cannot take a temperature (\"{}\") from a change of temperature (\"{}\"): that means nothing. To move a \
                 temperature, take the change from it",
                names[1], names[0]
            ),
        ),
        (Is::Other, _) => {
            // The first measures something else, so this refuses, naming both.
            let factor = conversion(&b.unit, &a.unit, "sub")?;
            Ok(Quantity::new(
                a.number.minus(&b.number.times(&factor)),
                a.unit.clone(),
            ))
        }
    }
}

fn side_by_side(op: &str, args: &[Quantity], names: &[&str]) -> Result<Said, Refusing> {
    let reading = args
        .iter()
        .position(|q| is(&q.unit) == Is::Reading)
        .unwrap_or(0);
    for (i, q) in args.iter().enumerate() {
        match is(&q.unit) {
            Is::Change => {
                let from = &args[reading].unit;
                return refuse(
                    &[from, &q.unit],
                    format!(
                        "{op} cannot set a temperature (\"{}\", {}) beside a change of temperature (\"{}\", {})",
                        names[reading],
                        from.shown(),
                        names[i],
                        q.unit.shown()
                    ),
                );
            }
            Is::Other => {
                // It measures something else, so one of these refuses, naming both.
                if i == 0 {
                    conversion(&args[reading].unit, &args[0].unit, op)?;
                }
                conversion(&q.unit, &args[0].unit, op)?;
            }
            Is::Reading | Is::Kelvin => {}
        }
    }
    let kelvins: Vec<Fraction> = args.iter().map(in_kelvin).collect();
    if let ([a, b], Some(said)) = (kelvins.as_slice(), compare(op)) {
        return Ok(Said::Truth(said(a.cmp(b))));
    }
    let least = op == "min";
    let mut chosen = &kelvins[0];
    for k in &kelvins[1..] {
        if (least && k < chosen) || (!least && k > chosen) {
            chosen = k;
        }
    }
    Ok(Said::Number(Quantity::new(
        on_scale(chosen, &args[0].unit),
        args[0].unit.clone(),
    )))
}
