//! How files are read and joined: what is refused, what is kept, and what counts when two files declare one type.

use schema::{KeysKept, LoadError, Properties, Schema, Settings, Value, ValueKind};
use serde::Deserialize;

const KEPT: KeysKept<'static> = KeysKept {
    file: &["season"],
    record_type: &["hint"],
    link_type: &["hint", "sense"],
    property: &["unit"],
};

fn read(files: &[(&str, &str)]) -> Result<Schema, LoadError> {
    let settings = Settings {
        keys_kept: KEPT,
        ..Settings::default()
    };
    Schema::read(files, &settings)
}

fn fault(files: &[(&str, &str)]) -> (String, String) {
    match read(files) {
        Err(LoadError::InFile { file, fault }) => (file, fault),
        other => panic!("a fault in a file was expected, not {other:?}"),
    }
}

const GARDEN: &str = r#"
schema:
  name: garden
  version: 3
  description: what grows
  season: spring
  node_types:
    Plant:
      description: something that grows
      hint: look for a leaf
      properties:
        name: { type: string, required: true, fulltext: true, description: what it is called }
        height: { type: float, range: [0, 200], unit: metres }
        bed: { type: string, node_ref: true, twin_of: { edge: GROWS_IN, names: target } }
      retired_properties:
        latin: { retired_at: "2", successor: Plant.name }
    Bed: {}
  edge_types:
    GROWS_IN:
      from: Plant
      to: Bed
      sense: { about: place, sure: true, parts: [soil, light] }
"#;

#[test]
fn a_file_is_read_with_the_keys_it_was_asked_to_keep() {
    let schema = read(&[("garden.yaml", GARDEN)]).expect("reads");
    let [file] = schema.versions() else {
        panic!("one file")
    };
    assert_eq!(
        (file.file.as_str(), file.name.as_str(), file.version),
        ("garden.yaml", "garden", 3)
    );
    assert_eq!(file.description.as_deref(), Some("what grows"));
    assert_eq!(
        file.kept,
        Properties::from([("season".into(), "spring".into())])
    );

    let plant = schema.record_type("Plant").expect("known");
    assert_eq!(plant.kept["hint"], Value::from("look for a leaf"));
    assert_eq!(
        plant.properties["height"].kept["unit"],
        Value::from("metres")
    );
    assert!(plant.properties["name"].kept.is_empty());
    assert_eq!(plant.properties["name"].kind, ValueKind::String);

    // A kept key is read into a type of the program's, which refuses what it does not know by name.
    #[derive(Debug, Deserialize, PartialEq)]
    #[serde(deny_unknown_fields)]
    struct Sense {
        about: String,
        sure: bool,
        parts: Vec<String>,
    }
    let link = schema.link_type("GROWS_IN").expect("known");
    let sense: Sense = link.kept["sense"].read_as().expect("reads");
    assert_eq!(sense.about, "place");
    assert!(sense.sure);
    assert_eq!(sense.parts, ["soil", "light"]);
    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Less {
        #[allow(dead_code)]
        about: String,
    }
    let said = link.kept["sense"].read_as::<Less>().unwrap_err();
    assert!(said.contains("sure") || said.contains("parts"), "{said}");
}

#[test]
fn a_program_can_name_the_file_a_type_or_property_was_first_declared_in() {
    let more = "schema: { name: more, version: 1, node_types: { Plant: { properties: { colour: { type: string }, name: { type: int } } } } }";
    let schema = read(&[("garden.yaml", GARDEN), ("more.yaml", more)]).expect("reads");
    assert_eq!(schema.declared_in("Plant", None), Some("garden.yaml"));
    assert_eq!(
        schema.declared_in("Plant", Some("name")),
        Some("garden.yaml")
    );
    assert_eq!(
        schema.declared_in("Plant", Some("colour")),
        Some("more.yaml")
    );
    assert_eq!(schema.declared_in("GROWS_IN", None), Some("garden.yaml"));
    assert_eq!(schema.declared_in("Plant", Some("wings")), None);
    assert_eq!(schema.declared_in("Bird", None), None);
}

#[test]
fn a_key_nobody_knows_is_refused_at_every_level_and_named_with_its_file_and_place() {
    let cases = [
        ("schema:\n", "beside: 1\nschema:\n", "beside", ""),
        (
            "  version: 3\n",
            "  version: 3\n  odd: 1\n",
            "`odd`",
            "the file",
        ),
        (
            "    Bed: {}\n",
            "    Bed: { odd: 1 }\n",
            "`odd`",
            "the record type Bed",
        ),
        (
            "      from: Plant\n",
            "      from: Plant\n      odd: 1\n",
            "`odd`",
            "the link type GROWS_IN",
        ),
        (
            "unit: metres",
            "odd: metres",
            "`odd`",
            "the property height of the record type Plant",
        ),
        // Kept at another level is not kept at this one.
        (
            "    Bed: {}\n",
            "    Bed: { sense: 1 }\n",
            "`sense`",
            "the record type Bed",
        ),
        ("names: target }", "names: target, odd: 1 }", "odd", ""),
        (
            "successor: Plant.name }",
            "successor: Plant.name, odd: 1 }",
            "odd",
            "",
        ),
    ];
    for (line, instead, key, place) in cases {
        assert_eq!(GARDEN.matches(line).count(), 1, "{line:?} is there once");
        let (file, said) = fault(&[("garden.yaml", &GARDEN.replace(line, instead))]);
        assert_eq!(file, "garden.yaml", "{instead:?}");
        assert!(
            said.contains(key) && said.contains(place),
            "{instead:?}: {said}"
        );
    }
}

#[test]
fn files_that_are_wrong_or_disagree_make_no_schema_and_the_file_at_fault_is_named() {
    assert_eq!(read(&[]).unwrap_err(), LoadError::Nothing);
    let (file, _) = fault(&[("garden.yaml", GARDEN), ("garden.yaml", GARDEN)]);
    assert_eq!(file, "garden.yaml");

    let other = |types: &str, links: &str| {
        format!("schema:\n  name: o\n  version: 1\n  node_types: {types}\n  edge_types: {links}\n")
    };
    let cases = [
        ("not yaml", "schema: [".to_string(), ""),
        (
            "no schema key",
            "name: o\nversion: 1\n".to_string(),
            "schema",
        ),
        (
            "a kind misspelt",
            other("{ X: { properties: { a: { type: strng } } } }", "{}"),
            "strng",
        ),
        (
            "no such record type",
            other("{}", "{ L: { from: Plant, to: [Bed, Nowhere] } }"),
            "Nowhere",
        ),
        (
            "searched and not text",
            other(
                "{ X: { properties: { a: { type: int, fulltext: true } } } }",
                "{}",
            ),
            "X.a",
        ),
        (
            "paired with no link type",
            other(
                "{ X: { properties: { a: { type: string, twin_of: { edge: GONE, names: source } } } } }",
                "{}",
            ),
            "GONE",
        ),
        (
            "strays become no link type",
            other(
                "{ X: { properties: { a: { type: string, twin_of: { edge: GROWS_IN, names: source, strays_become: GONE } } } } }",
                "{}",
            ),
            "GONE",
        ),
        (
            "the type is in no property",
            other(
                "{ X: { properties: { a: { type: string, twin_of: { edge: GROWS_IN, names: source, type_property: b } } } } }",
                "{}",
            ),
            "in b",
        ),
        (
            "given up and declared",
            other(
                "{ X: { properties: { a: { type: string } }, retired_properties: { a: {} } } }",
                "{}",
            ),
            "X.a",
        ),
    ];
    for (case, text, names) in &cases {
        let (file, said) = fault(&[("garden.yaml", GARDEN), ("other.yaml", text)]);
        assert_eq!(file, "other.yaml", "{case}: {said}");
        assert!(said.contains(names), "{case}: {said}");
    }
    // The same files, whole: a link type may name what a later file declares.
    let ahead = other("{}", "{ L: { from: '*', to: [Bed, Plant] } }");
    assert!(read(&[("ahead.yaml", &ahead), ("garden.yaml", GARDEN)]).is_ok());
}

#[test]
fn a_key_of_schemas_own_cannot_be_asked_to_be_kept() {
    let settings = Settings {
        keys_kept: KeysKept {
            property: &["unit", "range"],
            ..KEPT
        },
        ..Settings::default()
    };
    let fault = Schema::read(&[("garden.yaml", GARDEN)], &settings).unwrap_err();
    assert_eq!(
        fault,
        LoadError::KeyKnown {
            key: "range".into()
        }
    );
}

#[test]
fn a_type_declared_twice_is_joined() {
    let first = r#"
schema:
  name: first
  version: 1
  node_types:
    A: { description: one, hint: old, properties: { p: { type: string, unit: x } }, retired_properties: { gone: { successor: A.p } } }
    B: { axis: rank, level: 1 }
    C: {}
  edge_types:
    L: { from: A, to: [B], irreflexive: true, hint: old, properties: { q: { type: int } } }
    M: { from: '*', to: B }
"#;
    let second = r#"
schema:
  name: second
  version: 7
  node_types:
    A: { hint: new, properties: { p: { type: int }, r: { type: bool } }, retired_properties: { gone: { successor: A.r }, late: {} } }
    B: { level: 2 }
  edge_types:
    L: { from: [A, C], to: [C, B], descends_axis: rank, sense: s, properties: { q: { type: bool } } }
    M: { from: '*', to: B, irreflexive: true }
"#;
    let schema = read(&[("first.yaml", first), ("second.yaml", second)]).expect("reads");
    let versions: Vec<_> = schema
        .versions()
        .iter()
        .map(|v| (v.name.as_str(), v.version))
        .collect();
    assert_eq!(versions, [("first", 1), ("second", 7)]);

    let a = schema.record_type("A").expect("known");
    assert_eq!(a.description.as_deref(), Some("one"));
    assert_eq!(a.kept["hint"], Value::from("new"));
    // A property stays whole with its first declaration, kept keys included.
    assert_eq!(a.properties["p"].kind, ValueKind::String);
    assert_eq!(a.properties["p"].kept["unit"], Value::from("x"));
    assert_eq!(a.properties["r"].kind, ValueKind::Bool);
    assert_eq!(a.retired["gone"].instead.as_deref(), Some("A.p"));
    assert!(a.retired.contains_key("late"));
    let b = schema.record_type("B").expect("known");
    assert_eq!((b.axis.as_deref(), b.level), (Some("rank"), Some(2)));

    let l = schema.link_type("L").expect("known");
    assert_eq!(l.from.names(), ["A", "C"]);
    assert_eq!(l.to.names(), ["B", "C"]);
    assert!(
        l.irreflexive,
        "a later file that does not say it does not undo it"
    );
    assert_eq!(l.descends_axis.as_deref(), Some("rank"));
    assert_eq!(
        (&l.kept["hint"], &l.kept["sense"]),
        (&"old".into(), &"s".into())
    );
    assert_eq!(l.properties["q"].kind, ValueKind::Int);
    assert!(schema.link_type("M").expect("known").irreflexive);
}
