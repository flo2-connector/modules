//! What a store on disk holds that this module makes: a type's code, the full-text mark, and a value's bytes. Programs
//! have stores written under each. A test here that fails means those stores are no longer read right: the change is
//! wrong, not the test.

use std::collections::BTreeMap;

use schema::{Properties, Schema, Settings, Value};

const FILE: &str = r#"
schema:
  name: stored
  version: 1
  node_types:
    Zebra: { properties: { name: { type: string, fulltext: true, indexed: true }, age: { type: int, indexed: true } } }
    Apple: { properties: { text: { type: string, fulltext: true }, alias: { type: string, fulltext: true } } }
    Plain: {}
  edge_types:
    EATS: { from: Zebra, to: Apple, properties: { note: { type: string, fulltext: true } } }
"#;

fn schema() -> Schema {
    Schema::read(&[("stored.yaml", FILE)], &Settings::default()).expect("reads")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn a_types_code_is_the_first_8_bytes_of_the_sha256_of_its_name_and_leads_back_to_it() {
    let schema = schema();
    // Written down once, computed apart from this crate.
    for (name, code) in [
        ("Zebra", "459bed2926d04bcd"),
        ("Apple", "f223faa96f229162"),
        ("Plain", "8b854ade2cd01bdc"),
        ("EATS", "c9b146ab6d3b7106"),
    ] {
        let made = schema.type_code(name).expect("known");
        assert_eq!(made.to_string(), code, "{name}");
        assert_eq!(hex(&made.bytes()), code, "{name}");
        let record = schema.record_type_coded(made.bytes());
        let link = schema.link_type_coded(made.bytes());
        assert_eq!(
            (record, link),
            if name == "EATS" {
                (None, Some(name))
            } else {
                (Some(name), None)
            }
        );
    }
    assert_eq!(schema.type_code("Nope"), None);
    assert_eq!(schema.record_type_coded([0; 8]), None);
}

#[test]
fn the_full_text_mark_is_the_hash_of_the_record_types_searched_properties() {
    let schema = schema();
    // The SHA-256 of "Apple.alias\nApple.text\nZebra.name": a link's text is not searched.
    assert_eq!(
        schema.fulltext_mark(),
        "sha256:76ef80270dc93e167c76b7de0cfabd4f3070703ab9b0b3ab2487556a7656c13d"
    );
    assert_eq!(
        schema.fulltext_properties("Apple").expect("known"),
        ["alias", "text"]
    );
    assert_eq!(
        schema.indexed_properties("Zebra").expect("known"),
        ["age", "name"]
    );
    assert_eq!(schema.indexed_properties("EATS"), None);
}

#[test]
fn a_records_properties_are_stored_as_the_bytes_they_always_were() {
    let bytes = |v: &Value| hex(&rmp_serde::to_vec(v).expect("writes"));
    for (value, stored) in [
        (Value::Float(1.0), "cb3ff0000000000000"),
        (Value::Int(128), "cc80"),
        (Value::Int(-33), "d0df"),
        (Value::Int(-129), "d1ff7f"),
        (Value::Int(65_536), "ce00010000"),
        (Value::Int(4_294_967_296), "cf0000000100000000"),
        (Value::Int(i64::MIN), "d38000000000000000"),
    ] {
        assert_eq!(bytes(&value), stored, "{value:?}");
    }

    let named = [
        ("a", Value::Float(0.5)),
        ("b", Value::Int(2)),
        (
            "c",
            Value::Map(BTreeMap::from([
                ("x".to_string(), Value::Null),
                ("y".to_string(), Value::Bool(true)),
            ])),
        ),
        ("d", Value::List(vec!["one".into(), Value::Int(-3)])),
    ];
    let stored = "84a161cb3fe0000000000000a16202a16382a178c0a179c3a16492a36f6e65fd";
    let forward: Properties = named
        .iter()
        .map(|(n, v)| (n.to_string(), v.clone()))
        .collect();
    let backward: Properties = named
        .iter()
        .rev()
        .map(|(n, v)| (n.to_string(), v.clone()))
        .collect();
    for properties in [forward, backward] {
        let written = rmp_serde::to_vec(&properties).expect("writes");
        assert_eq!(hex(&written), stored);
        let read: Properties = rmp_serde::from_slice(&written).expect("reads");
        assert_eq!(read, properties);
    }
}

#[test]
fn what_is_paired_is_listed_by_record_type_and_then_property() {
    let text = r#"
schema:
  name: paired
  version: 1
  node_types:
    B: { properties: { z: { type: string, twin_of: { edge: L, names: target } }, a: { type: string, twin_of: { edge: L, names: source, type_property: z, outlives_target: true, strays_become: M } } } }
    A: { properties: { m: { type: string, twin_of: { edge: M, names: source } } } }
  edge_types:
    L: { from: '*', to: '*' }
    M: { from: '*', to: '*' }
"#;
    let schema = Schema::read(&[("paired.yaml", text)], &Settings::default()).expect("reads");
    let listed: Vec<_> = schema
        .paired_links()
        .iter()
        .map(|p| {
            (
                p.record_type.as_str(),
                p.property.as_str(),
                p.twin.edge.as_str(),
            )
        })
        .collect();
    assert_eq!(listed, [("A", "m", "M"), ("B", "a", "L"), ("B", "z", "L")]);
    assert_eq!(
        serde_json::to_value(&schema.paired_links()[1]).expect("writes"),
        serde_json::json!({
            "node_type": "B", "property": "a", "edge": "L", "names": "source",
            "type_property": "z", "outlives_target": true, "strays_become": "M",
        })
    );
}
