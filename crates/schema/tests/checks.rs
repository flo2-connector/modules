//! What a check of a record, a link or a value answers, and what is asked beside it.

use schema::{
    End, Properties, Refusal, RefusalKind, Schema, Settings, TypeKind, Value, ValueKind,
    declared_refs, plain_words, props, widen_whole_numbers,
};

const FILE: &str = r#"
schema:
  name: checks
  version: 1
  node_types:
    House:
      axis: size
      level: 0
      properties:
        name: { type: string, required: true }
        kind: { type: enum, values: [brick, wood], default: brick, required: true }
        rooms: { type: int, range: [1, 9] }
        area: { type: float, range: [0.5, 100] }
        lived_in: { type: bool }
        built: { type: datetime }
        colours: { type: "list:string" }
        street: { type: string, node_ref: true }
        next_to: { type: string, node_ref: true }
      retired_properties:
        age: { retired_at: "2026-01", successor: House.built }
        zip: {}
    Hall: { axis: size, level: 1 }
    Closet: { axis: size, level: 1 }
    Garden: { axis: other, level: 5 }
    Street: {}
  edge_types:
    HOLDS: { from: [House, Hall], to: [Hall, Closet, House, Garden], descends_axis: size, irreflexive: true }
    NEAR: { from: '*', to: '*', properties: { metres: { type: float, required: true } } }
"#;

fn schema() -> Schema {
    Schema::read(&[("checks.yaml", FILE)], &Settings::default()).expect("reads")
}

fn end<'a>(record_type: &'a str, id: &'a str) -> End<'a> {
    End { record_type, id }
}

fn found(refusals: &[Refusal]) -> Vec<(Option<&str>, &RefusalKind)> {
    refusals
        .iter()
        .map(|r| (r.property.as_deref(), &*r.kind))
        .collect()
}

#[test]
fn a_record_that_fits_is_accepted_with_its_defaults_and_what_is_undeclared_is_named() {
    let given = props! {
        "name" => "Mill", "rooms" => 9i64, "area" => 0.5, "lived_in" => true, "built" => "any text",
        "wings" => 2i64, "attic" => "yes",
    };
    let report = schema().check_record("House", given.clone());
    assert!(report.is_accepted(), "{:?}", report.refusals);
    assert_eq!(report.first_refusal(), None);
    assert_eq!(report.undeclared, ["attic", "wings"]);
    let mut stored = given;
    stored.insert("kind".into(), "brick".into());
    assert_eq!(report.properties, stored);
}

#[test]
fn every_refusal_of_a_record_comes_back_in_the_fixed_order() {
    let given = props! {
        "zip" => "1", "age" => 3i64,
        "kind" => "straw", "rooms" => 10i64, "area" => 1i64, "lived_in" => Value::Null, "built" => 5i64,
        "colours" => Value::List(vec!["red".into(), Value::Int(1), Value::Null]),
    };
    let report = schema().check_record("House", given);
    let wrong = |expected, got| RefusalKind::WrongKind { expected, got };
    assert_eq!(
        found(&report.refusals),
        [
            (
                Some("age"),
                &RefusalKind::Retired {
                    since: Some("2026-01".into()),
                    instead: Some("House.built".into())
                }
            ),
            (
                Some("zip"),
                &RefusalKind::Retired {
                    since: None,
                    instead: None
                }
            ),
            (Some("name"), &RefusalKind::MissingRequired),
            // A whole number is not a number.
            (Some("area"), &wrong(ValueKind::Float, "int")),
            (Some("built"), &wrong(ValueKind::Datetime, "int")),
            (
                Some("colours"),
                &RefusalKind::WrongKindInList { at: 1, got: "int" }
            ),
            (
                Some("kind"),
                &RefusalKind::NotAllowed {
                    got: "straw".into(),
                    allowed: vec!["brick".into(), "wood".into()]
                }
            ),
            (
                Some("rooms"),
                &RefusalKind::OutOfRange {
                    got: 10.0,
                    min: 1.0,
                    max: 9.0
                }
            ),
        ]
    );
    assert!(
        report
            .refusals
            .iter()
            .all(|r| r.on == TypeKind::Record && r.type_name == "House")
    );
}

#[test]
fn a_required_property_given_as_nothing_is_refused_and_takes_no_default() {
    let report = schema().check_record(
        "House",
        props! { "name" => Value::Null, "kind" => Value::Null },
    );
    assert_eq!(
        found(&report.refusals),
        [
            (Some("kind"), &RefusalKind::Empty),
            (Some("name"), &RefusalKind::Empty)
        ]
    );
}

#[test]
fn a_type_that_is_not_known_is_the_one_refusal_and_the_properties_come_back() {
    let schema = schema();
    let given = props! { "metres" => "far" };
    for report in [
        schema.check_record("NEAR", given.clone()),
        schema.check_link("House", end("Hall", "a"), end("Hall", "a"), given.clone()),
    ] {
        assert_eq!(found(&report.refusals), [(None, &RefusalKind::UnknownType)]);
        assert_eq!(report.properties, given);
    }
}

#[test]
fn a_links_ends_are_checked_before_its_properties_and_both_ends_are_one_refusal() {
    let schema = schema();
    let holds = |from, to| {
        schema
            .check_link("HOLDS", from, to, Properties::new())
            .refusals
    };
    assert!(holds(end("House", "h"), end("Hall", "r")).is_empty());

    let from_allows = Some(vec!["House".to_string(), "Hall".into()]);
    let to_allows = Some(
        ["Hall", "Closet", "House", "Garden"]
            .map(String::from)
            .to_vec(),
    );
    let not_allowed = |from: &str, to: &str, from_allows, to_allows| RefusalKind::EndNotAllowed {
        from: from.into(),
        to: to.into(),
        from_allows,
        to_allows,
    };
    for (from, to, start, other) in [
        ("Street", "Hall", from_allows.clone(), None),
        ("House", "Street", None, to_allows.clone()),
        ("Street", "Street", from_allows.clone(), to_allows.clone()),
    ] {
        let refusals = holds(end(from, "a"), end(to, "b"));
        assert_eq!(
            found(&refusals),
            [(None, &not_allowed(from, to, start, other))]
        );
    }

    // To itself: said first, and the rest is said as well.
    let itself = RefusalKind::LinksToItself { id: "a".into() };
    let refusals = holds(end("Street", "a"), end("Hall", "a"));
    assert_eq!(
        found(&refusals),
        [
            (None, &itself),
            (None, &not_allowed("Street", "Hall", from_allows, None))
        ]
    );

    // A link type that does not say so takes a link to itself.
    let report = schema.check_link(
        "NEAR",
        end("Hall", "a"),
        end("Hall", "a"),
        Properties::new(),
    );
    assert_eq!(
        found(&report.refusals),
        [(Some("metres"), &RefusalKind::MissingRequired)]
    );
}

#[test]
fn a_link_that_runs_down_an_axis_goes_from_a_higher_type_to_a_lower_one() {
    let schema = schema();
    let holds = |from, to| {
        schema
            .check_link("HOLDS", end(from, "a"), end(to, "b"), Properties::new())
            .refusals
    };
    let up = |from: &str, from_level, to: &str, to_level| RefusalKind::NotDownward {
        axis: "size".into(),
        from: from.into(),
        from_level,
        to: to.into(),
        to_level,
    };
    assert!(holds("House", "Closet").is_empty());
    assert_eq!(
        found(&holds("Hall", "House")),
        [(None, &up("Hall", 1, "House", 0))]
    );
    assert_eq!(
        found(&holds("Hall", "Closet")),
        [(None, &up("Hall", 1, "Closet", 1))]
    );
    // A type that stands on another axis has no place on this one.
    assert!(holds("Hall", "Garden").is_empty());
}

#[test]
fn one_value_is_checked_as_a_records_is() {
    let schema = schema();
    let kind = |t: &str, p: &str, v: Value| schema.check_value(t, p, &v).map(|r| *r.kind);
    assert_eq!(kind("House", "rooms", Value::Int(1)), None);
    assert_eq!(kind("House", "not_declared", Value::Int(1)), None);
    assert_eq!(kind("House", "name", Value::Null), Some(RefusalKind::Empty));
    assert!(matches!(
        kind("NEAR", "metres", "far".into()),
        Some(RefusalKind::WrongKind { .. })
    ));
    assert_eq!(
        kind("Nope", "x", Value::Null),
        Some(RefusalKind::UnknownType)
    );
}

#[test]
fn a_refusal_is_said_in_the_programs_words_or_plainly() {
    let plain = schema().check_record("Nope", Properties::new());
    assert_eq!(
        plain.refusals[0].to_string(),
        "Nope is not a record type of this schema"
    );

    fn ours(refusal: &Refusal) -> String {
        format!("no! {} {:?}", refusal.type_name, refusal.kind)
    }
    let settings = Settings {
        words: ours,
        ..Settings::default()
    };
    let schema = Schema::read(&[("checks.yaml", FILE)], &settings).expect("reads");
    let refusals = schema.check_record("House", Properties::new()).refusals;
    assert_eq!(refusals[0].to_string(), "no! House MissingRequired");
    // One a module above makes itself is worded the same way.
    let own = schema.refusal(
        RefusalKind::MissingRequired,
        TypeKind::Record,
        "House",
        Some("name"),
    );
    assert_eq!(own, refusals[0]);
    let taken_off = |s: &Schema| {
        s.refusal(
            RefusalKind::TakenOff,
            TypeKind::Record,
            "House",
            Some("name"),
        )
        .to_string()
    };
    assert_eq!(taken_off(&schema), "no! House TakenOff");
    assert_eq!(
        taken_off(&self::schema()),
        "House.name is required and cannot be taken off"
    );
}

#[test]
fn each_kind_of_refusal_has_plain_words_that_name_what_it_is_about() {
    let schema = schema();
    let bad = props! {
        "age" => 1i64, "zip" => 1i64, "kind" => "straw", "rooms" => 10i64, "area" => "big",
        "colours" => Value::List(vec![Value::Int(1)]), "name" => Value::Null,
    };
    let said: Vec<String> = schema
        .check_record("House", bad)
        .refusals
        .iter()
        .chain(
            &schema
                .check_link(
                    "HOLDS",
                    end("Street", "a"),
                    end("Street", "a"),
                    Properties::new(),
                )
                .refusals,
        )
        .chain(
            &schema
                .check_link(
                    "HOLDS",
                    end("Hall", "a"),
                    end("House", "b"),
                    Properties::new(),
                )
                .refusals,
        )
        .chain(
            &schema
                .check_link(
                    "NEAR",
                    end("Hall", "a"),
                    end("Hall", "b"),
                    Properties::new(),
                )
                .refusals,
        )
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        said,
        [
            "House.age was given up at 2026-01; use House.built",
            "House.zip was given up",
            "House.area holds a number, not string",
            "House.colours holds a list of text, and has int at place 1",
            "House.kind cannot be 'straw': the values allowed are brick, wood",
            "House.name is required and cannot be null",
            "House.rooms cannot be 10: it goes from 1 to 9",
            "HOLDS relates two different records, and 'a' stands at both ends",
            "HOLDS cannot connect Street to Street; it starts at: House, Hall; it ends at: Hall, Closet, House, Garden",
            "HOLDS goes down in the order size, and House (0) is not below Hall (1)",
            "NEAR.metres is required and missing",
        ]
    );
}

#[test]
fn a_whole_number_is_widened_only_where_a_number_is_declared_and_holds_it() {
    let schema = schema();
    let declared = &schema.record_type("House").expect("known").properties;
    let exact = 1i64 << 53;
    for (given, area) in [
        (exact, Value::Float(exact as f64)),
        (-exact, Value::Float(-exact as f64)),
        (exact + 1, Value::Int(exact + 1)),
        (i64::MIN, Value::Int(i64::MIN)),
    ] {
        let mut properties = props! { "area" => given, "rooms" => given, "wings" => given };
        widen_whole_numbers(declared, &mut properties);
        assert_eq!(properties["area"], area);
        assert_eq!(properties["rooms"], Value::Int(given));
        assert_eq!(properties["wings"], Value::Int(given));
    }
}

#[test]
fn the_properties_that_name_a_record_are_given_with_the_id_each_names() {
    let schema = schema();
    let declared = &schema.record_type("House").expect("known").properties;
    let given = props! { "street" => "st:1", "next_to" => "", "name" => "Mill" };
    assert_eq!(
        declared_refs(declared, &given),
        [("street".to_string(), "st:1".to_string())]
    );
    let given = props! { "street" => "st:1", "next_to" => "h:2" };
    assert_eq!(
        declared_refs(declared, &given),
        [
            ("next_to".to_string(), "h:2".to_string()),
            ("street".to_string(), "st:1".to_string())
        ]
    );
    assert!(declared_refs(declared, &props! { "street" => 4i64 }).is_empty());
}

#[test]
fn a_schema_lists_its_types_by_name() {
    let schema = schema();
    let records: Vec<&str> = schema.record_types().collect();
    assert_eq!(records, ["Closet", "Garden", "Hall", "House", "Street"]);
    assert_eq!(schema.link_types().collect::<Vec<_>>(), ["HOLDS", "NEAR"]);
    let holds = schema.link_type("HOLDS").unwrap();
    assert!(holds.to.accepts("Closet") && !holds.to.accepts("Street"));
    assert!(schema.link_type("NEAR").unwrap().to.accepts("Street"));
}

#[test]
fn a_value_says_its_kind_and_is_read_as_no_other() {
    let list = Value::List(vec!["a".into()]);
    let kinds = [
        (Value::Null, "null"),
        (Value::Bool(true), "bool"),
        (Value::Int(2), "int"),
        (Value::Float(2.5), "float"),
        (Value::from("a"), "string"),
        (list, "list"),
    ];
    for (value, name) in &kinds {
        assert_eq!(value.type_name(), *name);
        assert_eq!(value.is_null(), *name == "null");
        assert_eq!(value.as_bool(), (*name == "bool").then_some(true));
        assert_eq!(value.as_i64(), (*name == "int").then_some(2));
    }
    // A whole number is a number too.
    assert_eq!(
        kinds.map(|(v, _)| v.as_f64()),
        [None, None, Some(2.0), Some(2.5), None, None]
    );
}

/// The place in a list is told as a person counts, from one; the refusal's own data counts from nothing, as a list does.
#[test]
fn a_program_that_hands_in_no_words_has_the_plain_ones() {
    let colours = Value::List(vec!["red".into(), Value::Int(4)]);
    let given = props! {"name" => "a", "colours" => colours};
    let refusal = schema().check_record("House", given).refusals.remove(0);
    assert!(matches!(
        *refusal.kind,
        RefusalKind::WrongKindInList { at: 1, .. }
    ));
    let words = plain_words(&refusal);
    assert_eq!(
        words,
        "House.colours holds a list of text, and has int at place 2"
    );
    assert_eq!(refusal.to_string(), words);
}
