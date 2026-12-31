//! A calculation kept as text, and run again.
//!
//! The text is one JSON object on one line, its keys in order, with nothing in it of when or where it was made. So the
//! same calculation gives the same text everywhere. It holds the steps whole, what each gave, and the SHA-256 of all of
//! it. The hash shows a text that was changed or damaged; running it again shows a result that does not follow from its
//! inputs.

use std::fmt::Write as _;

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::steps::{Steps, What};
use crate::{Bounds, Calculation, Difference, NotRead, RanAgain, ShownValue, Worked};

const FORMAT: &str = "calculation";
const VERSION: u64 = 1;
const HASH: &str = "content_hash";

/// JSON with its keys in order and no spaces, whatever order a map holds them in.
fn canonical(value: &Value, out: &mut String) {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (i, key) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                let _ = write!(out, "{}:", Value::from(key.as_str()));
                canonical(&map[key], out);
            }
            out.push('}');
        }
        Value::Array(list) => {
            out.push('[');
            for (i, item) in list.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canonical(item, out);
            }
            out.push(']');
        }
        plain => {
            let _ = write!(out, "{plain}");
        }
    }
}

fn hash_of(body: &Map<String, Value>) -> String {
    let mut rest = body.clone();
    rest.remove(HASH);
    let mut text = String::new();
    canonical(&Value::Object(rest), &mut text);
    let mut said = String::from("sha256:");
    for byte in Sha256::digest(text.as_bytes()) {
        let _ = write!(said, "{byte:02x}");
    }
    said
}

fn entry(shown: &ShownValue) -> Value {
    let mut out = Map::new();
    out.insert("node".into(), shown.node.clone().into());
    out.insert("value".into(), shown.value.clone().into());
    for (key, held) in [
        ("exact", &shown.exact),
        ("simplified_from", &shown.simplified_from),
    ] {
        if let Some(text) = held {
            out.insert(key.into(), text.clone().into());
        }
    }
    Value::Object(out)
}

fn inputs(steps: &Steps, values: &[ShownValue]) -> Value {
    let mut out = Vec::new();
    for step in &steps.steps {
        let What::Given { source, .. } = &step.what else {
            continue;
        };
        let mut held = Map::new();
        held.insert("id".into(), step.id.clone().into());
        held.insert(
            "source".into(),
            source.as_ref().map_or(Value::Null, crate::Source::to_json),
        );
        if let Some(shown) = values.iter().find(|v| v.node == step.id) {
            held.insert("value".into(), shown.value.clone().into());
            held.insert("unit".into(), shown.unit.clone().into());
            if let Some(exact) = &shown.exact {
                held.insert("exact".into(), exact.clone().into());
            }
        }
        out.push(Value::Object(held));
    }
    Value::Array(out)
}

fn body(worked: &Worked) -> Map<String, Value> {
    let steps = &worked.steps;
    let mut out = Map::new();
    out.insert("record_format".into(), FORMAT.into());
    out.insert("schema_version".into(), VERSION.into());
    out.insert("status".into(), "computed".into());
    out.insert("graph".into(), steps.to_json());
    out.insert("inputs".into(), inputs(steps, &worked.values));
    out.insert("values".into(), worked.values.iter().map(entry).collect());
    let results: Vec<Value> = worked.results.iter().map(entry).collect();
    match (&steps.answers, results.as_slice()) {
        (crate::steps::Answers::Many(_), _) => out.insert("results".into(), results.into()),
        (_, [one]) => out.insert("result".into(), one.clone()),
        _ => None,
    };
    let lines = worked
        .formula
        .iter()
        .map(|l| json!({ "node": l.node, "text": l.text, "latex": l.latex }))
        .collect();
    out.insert("formula".into(), lines);
    let hash = hash_of(&out);
    out.insert(HASH.into(), hash.into());
    out
}

pub(crate) fn write(worked: &Worked) -> String {
    let mut text = String::new();
    canonical(&Value::Object(body(worked)), &mut text);
    text
}

struct Kept {
    body: Map<String, Value>,
    calculation: Calculation,
    whole: bool,
}

fn read(text: &str) -> Result<Kept, NotRead> {
    let wrong = |place: &str, problem: &str| Err(NotRead::wrong(place, problem));
    let Ok(Value::Object(body)) = serde_json::from_str::<Value>(text) else {
        return wrong("", "this is no kept calculation: it is not one JSON object");
    };
    if body.get("record_format").and_then(Value::as_str) != Some(FORMAT) {
        return wrong("record_format", "this is no calculation that was kept here");
    }
    if body.get("schema_version").and_then(Value::as_u64) != Some(VERSION) {
        return wrong(
            "schema_version",
            "this calculation was kept in a form this version does not read",
        );
    }
    let calculation =
        Calculation::from_steps(body.get("graph").unwrap_or(&Value::Null)).map_err(|e| {
            NotRead {
                place: format!("graph.{}", e.place),
                ..e
            }
        })?;
    let whole = body.get(HASH).and_then(Value::as_str) == Some(&hash_of(&body));
    Ok(Kept {
        body,
        calculation,
        whole,
    })
}

pub(crate) fn from_kept(text: &str) -> Result<Calculation, NotRead> {
    let kept = read(text)?;
    if !kept.whole {
        return Err(NotRead::wrong(
            HASH,
            "the text was changed since it was kept: its hash is not that of what it holds",
        ));
    }
    Ok(kept.calculation)
}

pub(crate) fn run_again(text: &str, bounds: &Bounds) -> Result<RanAgain, NotRead> {
    let kept = read(text)?;
    let worked = match kept.calculation.work_out(bounds) {
        Ok(worked) => worked,
        Err(refused) => return Ok(RanAgain::Refused(refused)),
    };
    let now = body(&worked);
    let mut differences = Vec::new();
    if !kept.whole {
        differences.push(Difference {
            place: HASH.into(),
            kept: kept.body.get(HASH).map_or_else(String::new, plain),
            now: hash_of(&kept.body),
        });
    }
    compare(
        "",
        &Value::Object(kept.body),
        &Value::Object(now),
        &mut differences,
    );
    Ok(if differences.is_empty() {
        RanAgain::Same(worked)
    } else {
        RanAgain::Differs(worked, differences)
    })
}

fn plain(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_string)
}

/// Every place where two values differ, down to the smallest.
fn compare(place: &str, kept: &Value, now: &Value, out: &mut Vec<Difference>) {
    let nothing = Value::Null;
    match (kept, now) {
        (Value::Object(a), Value::Object(b)) => {
            let mut keys: Vec<&String> = a
                .keys()
                .chain(b.keys().filter(|k| !a.contains_key(*k)))
                .collect();
            keys.sort();
            for key in keys.into_iter().filter(|k| !place.is_empty() || *k != HASH) {
                let here = if place.is_empty() {
                    key.clone()
                } else {
                    format!("{place}.{key}")
                };
                compare(
                    &here,
                    a.get(key).unwrap_or(&nothing),
                    b.get(key).unwrap_or(&nothing),
                    out,
                );
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            for i in 0..a.len().max(b.len()) {
                compare(
                    &format!("{place}[{i}]"),
                    a.get(i).unwrap_or(&nothing),
                    b.get(i).unwrap_or(&nothing),
                    out,
                );
            }
        }
        _ if kept == now => {}
        _ => out.push(Difference {
            place: place.into(),
            kept: plain(kept),
            now: plain(now),
        }),
    }
}
