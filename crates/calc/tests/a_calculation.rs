//! A calculation through the module's boundary alone: written as a formula, worked out, stopped at its bounds, kept,
//! followed when an input changes, and run again.

use std::collections::BTreeMap;

use calc::{
    Because, Bounds, Calculation, Formula, Input, NotRead, RanAgain, RefusalKind, Refused, Source,
    Worked, run_again,
};
use serde_json::{Value, json};

fn inputs<'a>(given: &[(&'a str, &'a str)]) -> Vec<Input<'a>> {
    let source = || Some(Source::Text("a datasheet".into()));
    given
        .iter()
        .map(|(name, value)| Input {
            name,
            value,
            source: source(),
            note: None,
        })
        .collect()
}

fn read(text: &str, unit: Option<&str>, given: &[(&str, &str)]) -> Result<Calculation, NotRead> {
    Calculation::from_formula(&Formula {
        text,
        result: "result",
        unit,
        inputs: &inputs(given),
    })
}

fn worked(text: &str, given: &[(&str, &str)]) -> Worked {
    read(text, None, given)
        .expect(text)
        .work_out(&Bounds::default())
        .expect(text)
}

fn gives(text: &str, given: &[(&str, &str)]) -> String {
    worked(text, given).results[0].exactly().to_string()
}

fn not_read(text: &str, given: &[(&str, &str)]) -> String {
    read(text, None, given).expect_err(text).to_string()
}

fn refused(calculation: &Calculation, bounds: &Bounds) -> Box<Refused> {
    calculation.work_out(bounds).expect_err("refused")
}

#[test]
fn a_formula_is_read_as_it_is_written_by_hand() {
    let abc = [("a", "7"), ("b", "2"), ("c", "3")];
    for (text, value) in [
        ("a - b - c", "2"),
        ("a - (b - c)", "8"),
        ("a / b / c", "7/6"),
        ("a / b * c", "10.5"),
        ("a + b * c", "13"),
        ("-a^b + c", "-46"),
        ("(-a)^b + c", "52"),
        ("a^-b * c", "3/49"),
        ("a mod c + b", "3"),
        ("a × b ÷ c", "14/3"),
        ("a + b + c - a", "5"),
        ("|c - a| * b", "8"),
        ("max(a, b, c) - min(a, b, c)", "5"),
        ("round(a / c, places=2) + b", "4.33"),
        ("round(a / b, mode=half_up) + c", "7"),
        ("a > b and not b > c", "true"),
        ("a == 7 or b == 7 and c == 7", "true"),
        ("a*b >= 14 xor c != 3", "true"),
        ("k_of_n(2; a > 1, b > 2, c > 2)", "true"),
        ("choose(a, b) + factorial(c)", "27"),
        ("1.5e1 + .5 * a + b + c", "23.5"),
    ] {
        let used: Vec<_> = abc
            .iter()
            .copied()
            .filter(|(n, _)| text.split(|c: char| !c.is_alphanumeric()).any(|w| w == *n))
            .collect();
        assert_eq!(gives(text, &used), value, "{text}");
    }
}

#[test]
fn what_can_be_read_two_ways_is_refused() {
    let abc = [("a", "7"), ("b", "2"), ("c", "3")];
    for (text, says) in [
        ("a^b^c", "two ways"),
        ("a < b < c", "two ways"),
        ("2 a + b + c", "nothing between them"),
        ("a (b + c)", "\"a\" is not an operator"),
        ("(a + b", "not closed"),
        ("a + b) * c", "not opened"),
        ("x = a + b + c", "is the name of no input"),
        ("a = b + c", "give the formula alone"),
        ("a + b + c + 2 mm", "nothing between them"),
        ("a +", "a value was expected at the end"),
        ("a & b", "no meaning"),
        ("a + b + 5% * c", "no meaning"),
        ("", "empty"),
        ("a + b", "\"c\" is not in the formula"),
        ("min()", "takes 2 to 100"),
        ("convert(a)", "takes a unit second"),
        ("with_unit(a, mm)", "as an input with its unit"),
    ] {
        let said = not_read(text, &abc);
        assert!(said.contains(says), "{text}: {said}");
    }
    assert!(not_read(&"(".repeat(200), &[]).contains("at most 100 deep"));
    assert!(not_read(&"1+".repeat(3000), &[]).contains("at most 4000"));
}

#[test]
fn an_input_is_named_so_that_a_formula_can_name_it() {
    assert!(not_read("a", &[("wall-thickness", "1 mm")]).contains("reads as a minus"));
    assert!(not_read("a", &[("mod", "1 mm")]).contains("meanings of their own"));
    assert!(not_read("a", &[("a", "1"), ("a", "2")]).contains("already the name"));
    assert!(not_read("result + 1", &[("result", "1")]).contains("already the name"));
}

#[test]
fn what_has_not_come_here_says_so_apart_from_what_is_wrong() {
    for (text, name) in [
        ("sqrt(a)", "sqrt"),
        ("a * pi", "pi"),
        ("mean(a, 2)", "mean"),
    ] {
        let e = read(text, None, &[("a", "2")]).expect_err(text);
        assert_eq!(e.because, Because::NotHere(name.into()), "{text}");
    }
    let e = read("a * 2", None, &[("a", "3 dBm")]).expect_err("decibels");
    assert_eq!(
        (e.place.as_str(), e.because),
        ("inputs[0].value", Because::NotHere("dBm".into()))
    );
    let root = read("a ^ (1/2)", None, &[("a", "2")]).expect("read");
    assert_eq!(
        refused(&root, &Bounds::default()).kind,
        RefusalKind::NotHere
    );
}

#[test]
fn a_formula_is_shown_with_its_numbers_and_not_with_made_up_names() {
    let w = worked(
        "2 * (length + width) * height",
        &[("length", "4 m"), ("width", "300 cm"), ("height", "2.5 m")],
    );
    assert_eq!(w.formula.len(), 1);
    assert_eq!(
        w.formula[0].text,
        "result = 2 * (length + width) * height = 35 m^2"
    );
    assert!(w.working.iter().all(|s| s.node != "n1"), "{:?}", w.working);
    assert_eq!(
        w.working.iter().map(|s| s.step).collect::<Vec<_>>(),
        [1, 2, 3, 4, 5]
    );
}

#[test]
fn a_formula_keeps_the_brackets_it_would_be_misread_without() {
    let w = worked("a * (b mod c)", &[("a", "5"), ("b", "7"), ("c", "4")]);
    assert_eq!(w.formula[0].text, "result = a * (b mod c) = 15");
    let given = [
        ("room", "20 degC"),
        ("outside", "300 K"),
        ("inside", "17 degC"),
    ];
    let w = worked("room + (outside - inside)", &given);
    assert_eq!(
        w.formula[0].text,
        "result = room + (outside - inside) = 29.85 degC"
    );
    assert_eq!(
        gives("convert(a, %) + b", &[("a", "0.5"), ("b", "1 %")]),
        "51 %"
    );
}

#[test]
fn the_answer_is_given_in_the_unit_that_is_wanted() {
    let c = read(
        "flow * time",
        Some("L"),
        &[("flow", "0.2 m^3/h"), ("time", "90 min")],
    )
    .expect("read");
    let w = c.work_out(&Bounds::default()).expect("worked out");
    let [answer] = w.results.as_slice() else {
        panic!("one answer")
    };
    assert_eq!(
        (
            answer.value.as_str(),
            answer.number.as_str(),
            answer.unit.as_str()
        ),
        ("300 L", "300", "L")
    );
    assert_eq!(answer.as_f64(), Some(300.0));
    let wrong = read(
        "flow * time",
        Some("kg"),
        &[("flow", "0.2 m^3/h"), ("time", "90 min")],
    )
    .expect("read");
    let r = refused(&wrong, &Bounds::default());
    assert_eq!(r.kind, RefusalKind::UnitMismatch);
    assert!(
        r.reason.contains("volume") || r.reason.contains("length^3"),
        "{}",
        r.reason
    );
    assert_eq!(
        r.values.len(),
        3,
        "what was worked out before it is there: {:?}",
        r.values
    );
}

#[test]
fn an_input_without_a_source_is_named_and_a_number_in_the_formula_is_not() {
    let bare = Input {
        name: "a",
        value: "2 kg",
        source: None,
        note: None,
    };
    let c = Calculation::from_formula(&Formula {
        text: "3 * a",
        result: "r",
        unit: None,
        inputs: &[bare],
    })
    .expect("read");
    assert_eq!(c.without_source(), ["a"]);
    let rate = read("a * r", None, &[("a", "2 USD")]);
    assert!(rate.is_err());
    let rate = Input {
        name: "r",
        value: "0.92 EUR/USD",
        source: None,
        note: None,
    };
    let e = Calculation::from_formula(&Formula {
        text: "2 * r",
        result: "x",
        unit: None,
        inputs: &[rate],
    })
    .expect_err("a rate");
    assert!(e.problem.contains("exchange rate"), "{e}");
}

fn total() -> Calculation {
    read(
        "motor * 4 + frame",
        Some("g"),
        &[("motor", "31.5 g"), ("frame", "0.12 kg")],
    )
    .expect("read")
}

#[test]
fn a_kept_calculation_is_the_same_text_every_time_and_runs_again() {
    let worked = total().work_out(&Bounds::default()).expect("worked out");
    let text = worked.to_keep();
    let again = total().work_out(&Bounds::default()).expect("worked out");
    assert_eq!(text, again.to_keep());
    let kept: Value = serde_json::from_str(&text).expect("JSON");
    assert_eq!(
        kept["result"],
        json!({ "node": "result", "value": "246 g" })
    );
    assert_eq!(
        kept["inputs"][0],
        json!({ "id": "motor", "value": "31.5 g", "unit": "g", "source": "a datasheet" })
    );
    assert!(
        kept["content_hash"]
            .as_str()
            .is_some_and(|h| h.starts_with("sha256:") && h.len() == 71)
    );
    assert_eq!(
        run_again(&text, &Bounds::default()),
        Ok(RanAgain::Same(worked))
    );
}

#[test]
fn a_kept_calculation_follows_an_input_that_changed() {
    let first = total();
    let text = first
        .work_out(&Bounds::default())
        .expect("worked out")
        .to_keep();
    let source = Source::Named(BTreeMap::from([(
        "weighed".to_string(),
        "on the bench".to_string(),
    )]));
    let changed = Calculation::from_kept(&text)
        .and_then(|c| c.with_input("motor", "33 g", Some(source)))
        .expect("changed");
    let w = changed.work_out(&Bounds::default()).expect("worked out");
    assert_eq!(w.results[0].value, "252 g");
    let kept: Value = serde_json::from_str(&w.to_keep()).expect("JSON");
    assert_eq!(
        kept["inputs"][0]["source"],
        json!({ "weighed": "on the bench" })
    );
    assert!(first.with_input("rotor", "1 g", None).is_err());
    assert!(
        first.with_input("result", "1 g", None).is_err(),
        "a step worked out is no input"
    );
}

#[test]
fn a_kept_calculation_that_was_changed_by_hand_is_found_out() {
    let c = total();
    let text = c
        .work_out(&Bounds::default())
        .expect("worked out")
        .to_keep();
    let edited = text.replace("246 g", "240 g");
    assert!(Calculation::from_kept(&edited).is_err_and(|e| e.place == "content_hash"));
    let Ok(RanAgain::Differs(now, differences)) = run_again(&edited, &Bounds::default()) else {
        panic!("it differs")
    };
    assert_eq!(now.results[0].value, "246 g");
    let places: Vec<&str> = differences.iter().map(|d| d.place.as_str()).collect();
    assert!(
        places.contains(&"content_hash") && places.contains(&"result.value"),
        "{places:?}"
    );
    for text in [
        "",
        "[]",
        "{}",
        "{\"record_format\":\"calculation\",\"schema_version\":2}",
    ] {
        assert!(run_again(text, &Bounds::default()).is_err(), "{text}");
    }
}

#[test]
fn a_calculation_past_its_bounds_is_stopped_before_it_is_worked_out() {
    let long = |text: &str| read(text, None, &[]).expect(text);
    for text in [
        "99^99",
        "(1/7)^100000000000",
        "factorial(1000000000)",
        "choose(10^12, 10^9)",
        "2^(10^40)",
        "1.5^999999",
    ] {
        let r = refused(
            &long(text),
            &Bounds {
                digits: 100,
                work: u64::MAX,
            },
        );
        assert_eq!(r.kind, RefusalKind::PastTheBounds, "{text}: {}", r.reason);
    }
    let little = Bounds {
        digits: 2_000,
        work: 10,
    };
    assert_eq!(
        refused(&long("1/3 + 1/7"), &little).kind,
        RefusalKind::PastTheBounds
    );
    assert_eq!(gives("1^(10^40) + (-1)^(10^40 + 1)", &[]), "0");
}

/// The bound on the work holds the time: the heaviest calculations there is a way to ask for, within the default bounds.
#[test]
#[ignore = "it measures time: run it alone, with --release"]
fn the_heaviest_calculations_take_about_a_second() {
    let nodes = |op: &str| {
        let mut nodes = vec![
            json!({ "id": "a", "value": "1/3" }),
            json!({ "id": "b", "value": "7/11" }),
            json!({ "id": "n", "value": "1900" }),
        ];
        nodes.push(json!({ "id": "x0", "op": "pow", "args": ["b", "n"] }));
        nodes.push(json!({ "id": "y", "op": "add", "args": ["x0", "a"] }));
        for i in 0..400 {
            nodes.push(json!({ "id": format!("s{i}"), "op": op, "args": vec!["y"; 100] }));
        }
        json!({ "nodes": nodes })
    };
    for op in ["add", "max", "gcd", "min"] {
        let c = Calculation::from_steps(&nodes(op)).expect("read");
        let start = std::time::Instant::now();
        let kind = c
            .work_out(&Bounds::default())
            .map(|_| ())
            .map_err(|r| r.kind.name());
        println!("{op}: {:?} {kind:?}", start.elapsed());
    }
    for text in [
        "factorial(800)",
        "choose(6000, 3000)",
        "7^2300 / 11^1900 + 1/3",
    ] {
        let c = read(text, None, &[]).expect(text);
        let start = std::time::Instant::now();
        let kind = c
            .work_out(&Bounds::default())
            .map(|_| ())
            .map_err(|r| r.kind.name());
        println!("{text}: {:?} {kind:?}", start.elapsed());
    }
}
