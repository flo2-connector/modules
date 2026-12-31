//! `calc` gives the same answers as flo2-calc, the calculator it came from: every value, unit, formula and working, and
//! the same refusal at the same step. What flo2-calc said is kept in `answer-key/answers.json`, made by the script
//! beside it. Set `CALC_ANSWERS` to another file to hold `calc` to a longer list.

use std::path::PathBuf;

use calc::{
    Because, Bounds, Calculation, Formula, Input, Line, NotRead, RanAgain, RefusalKind, ShownValue,
    Source, WorkedStep, run_again,
};
use serde_json::{Value, json};

/// As many digits as flo2-calc allows by itself, and no bound on the work, so that what is refused is refused by a rule.
const BOUNDS: Bounds = Bounds {
    digits: 20_000,
    work: u64::MAX,
};

fn values(of: &[ShownValue]) -> Value {
    of.iter()
        .map(|v| {
            let mut out = json!({ "node": v.node, "value": v.value });
            for (key, held) in [("exact", &v.exact), ("simplified_from", &v.simplified_from)] {
                if let Some(held) = held {
                    out[key] = json!(held);
                }
            }
            out
        })
        .collect()
}

fn lines(of: &[Line]) -> Value {
    of.iter()
        .map(|l| json!({ "node": l.node, "text": l.text, "latex": l.latex }))
        .collect()
}

fn steps(of: &[WorkedStep]) -> Value {
    of.iter()
        .map(|s| json!({ "step": s.step, "node": s.node, "text": s.text, "latex": s.latex, "label": s.label }))
        .collect()
}

/// What is wrong with one answer, or nothing.
fn wrong(entry: &Value) -> Option<String> {
    let differs = |what: &str, ours: &Value| {
        let theirs = entry.get(what).unwrap_or(&Value::Null);
        // Two formulas read as another calculation without brackets, and have them here: `a * (b mod c)`, and something
        // added to a temperature.
        let plain = |v: &Value| {
            v.to_string()
                .replace(r"\\left(", "")
                .replace(r"\\right)", "")
                .replace(['(', ')'], "")
        };
        let bracketed = [" mod ", "degC", "degF"]
            .iter()
            .any(|s| ours.to_string().contains(s));
        let same = ours == theirs
            || (matches!(what, "formula" | "working") && bracketed && plain(ours) == plain(theirs));
        (!same).then(|| format!("{what}: here {ours}, there {theirs}"))
    };
    let read = Calculation::from_steps(&entry["graph"]);
    if let Some(place) = entry.get("malformed") {
        return match read {
            // What the parts of a source are called is the calling program's own business here.
            Ok(_) if place.as_str().is_some_and(|p| p.contains(".source")) => None,
            Ok(_) => Some(format!("read here, and refused there at {place}")),
            Err(NotRead {
                because: Because::NotHere(_),
                ..
            }) => None,
            Err(e)
                if entry["ours"] == true
                    && place.as_str().map(|p| p.trim_start_matches("graph.")) != Some(&e.place) =>
            {
                Some(format!(
                    "refused here at {} ({}), there at {place}",
                    e.place, e.problem
                ))
            }
            Err(_) => None,
        };
    }
    let worked = match read {
        Ok(calculation) => calculation.work_out(&BOUNDS),
        Err(e) => {
            // One number is no list to take the least of: said when it is read here, and when it is worked out there.
            let one = entry["refused"]["kind"] == "type_mismatch"
                && e.problem.contains("takes 2 to 100 of them, and here are 1");
            return match e.because {
                Because::NotHere(_) => None,
                Because::Wrong if one => None,
                Because::Wrong => Some(format!("not read here: {e}")),
            };
        }
    };
    // A power that is not whole, and deg into rad, give a rounded value: said to be not here, whatever comes of it there.
    if matches!(&worked, Err(r) if r.kind == RefusalKind::NotHere && matches!(r.op.as_deref(), Some("pow" | "convert" | "magnitude")))
    {
        return None;
    }
    if entry.get("not_here").is_some() {
        return match worked {
            Err(r) => Some(format!("refused here as {}: {}", r.kind.name(), r.reason)),
            Ok(w) => Some(format!(
                "answered here, and there it is not exact: {:?}",
                w.results
            )),
        };
    }
    match worked {
        Ok(w) => {
            if entry.get("refused").is_some() {
                return Some(format!(
                    "answered here, and refused there: {}",
                    entry["refused"]
                ));
            }
            let answered = if entry.get("results").is_some() {
                differs("results", &values(&w.results))
            } else {
                differs("result", &values(&w.results)[0])
            };
            answered
                .or_else(|| differs("values", &values(&w.values)))
                .or_else(|| differs("formula", &lines(&w.formula)))
                .or_else(|| differs("working", &steps(&w.working)))
                .or_else(|| {
                    // Kept as text, it runs again to the same.
                    let kept = w.to_keep();
                    let again = run_again(&kept, &BOUNDS);
                    (again != Ok(RanAgain::Same(w)))
                        .then(|| format!("kept and run again: {again:?}"))
                })
        }
        Err(r) => {
            let theirs = entry.get("refused").unwrap_or(&Value::Null);
            let units = if r.units.is_empty() {
                Value::Null
            } else {
                json!(r.units)
            };
            let ours = json!({ "node": r.node, "kind": r.kind.name(), "units": units });
            if ours != *theirs {
                return Some(format!(
                    "refused here {ours} ({}), there {theirs}",
                    r.reason
                ));
            }
            differs("values", &values(&r.values))
                .or_else(|| differs("formula", &lines(&r.formula)))
                .or_else(|| differs("working", &steps(&r.working)))
        }
    }
}

fn key() -> Vec<Value> {
    let file = std::env::var_os("CALC_ANSWERS").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/answer-key/answers.json"),
        PathBuf::from,
    );
    let key: Vec<Value> =
        serde_json::from_slice(&std::fs::read(&file).expect("the key is there")).expect("JSON");
    assert!(
        key.len() > 500,
        "the key holds only {} calculations",
        key.len()
    );
    key
}

fn none_wrong(found: &[String], of: usize) {
    let shown: Vec<String> = found
        .iter()
        .take(25)
        .map(|f| f.chars().take(1500).collect())
        .collect();
    assert!(
        found.is_empty(),
        "{} of {of} differ:\n{}",
        found.len(),
        shown.join("\n")
    );
}

#[test]
fn every_answer_is_the_one_flo2_calc_gives() {
    let key = key();
    // What has not come here is passed over above, so this says that not everything is.
    let answered = |e: &&Value| {
        Calculation::from_steps(&e["graph"]).is_ok_and(|c| c.work_out(&BOUNDS).is_ok())
    };
    let many = key.iter().filter(answered).count();
    assert!(many > 400, "only {many} were worked out");
    let found: Vec<String> = key
        .iter()
        .filter_map(|e| wrong(e).map(|said| format!("{said}\n    for {}", e["graph"])))
        .collect();
    none_wrong(&found, key.len());
}

/// The formula shown for a calculation is itself read as a formula, and gives the same answer.
#[test]
fn a_formula_that_is_shown_can_be_read() {
    let (mut asked, mut found) = (0, Vec::new());
    for entry in key() {
        let Some(nodes) = entry["graph"]["nodes"].as_array() else {
            continue;
        };
        let Ok(Ok(first)) = Calculation::from_steps(&entry["graph"]).map(|c| c.work_out(&BOUNDS))
        else {
            continue;
        };
        let ([result], [line]) = (first.results.as_slice(), first.formula.as_slice()) else {
            continue;
        };
        let text = line.text.as_str();
        let parts: Vec<&str> = text.split(" = ").collect();
        // Its name, the formula, and what it gave; with_unit has no place in a formula.
        let [name, formula, _] = parts[..] else {
            continue;
        };
        if formula.contains("with_unit") {
            continue;
        }
        let texts: Vec<(&str, String)> = nodes
            .iter()
            .filter_map(|n| Some((n["id"].as_str()?, n.get("value")?)))
            .filter(|(id, _)| {
                formula
                    .split(|c: char| !(c.is_ascii_alphanumeric() || "_.".contains(c)))
                    .any(|w| w == *id)
            })
            .map(|(id, v)| (id, v.as_str().map_or_else(|| v.to_string(), str::to_string)))
            .collect();
        if texts.iter().any(|(id, _)| id.contains('-')) {
            continue;
        }
        let source = || Some(Source::Text("the key".into()));
        let inputs: Vec<Input<'_>> = texts
            .iter()
            .map(|(name, value)| Input {
                name,
                value,
                source: source(),
                note: None,
            })
            .collect();
        asked += 1;
        let read = Calculation::from_formula(&Formula {
            text: formula,
            result: name,
            unit: None,
            inputs: &inputs,
        });
        let said = match read.map(|c| c.work_out(&BOUNDS)) {
            Ok(Ok(worked)) if worked.results[0].value == result.value => continue,
            Ok(Ok(worked)) => format!("{:?}, not {result:?}", worked.results),
            Ok(Err(refused)) if refused.kind == RefusalKind::NotHere => continue,
            Ok(Err(refused)) => refused.reason,
            Err(NotRead {
                because: Because::NotHere(_),
                ..
            }) => continue,
            Err(e) => e.to_string(),
        };
        found.push(format!("{text}: {said}"));
    }
    assert!(asked > 150, "only {asked} formulas were read");
    none_wrong(&found, asked);
}
