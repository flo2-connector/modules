//! Reads a program's schema files, joins them, compares them, and builds the lookup tables every later ask uses, so no
//! ask walks the files.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use serde::Deserialize;

use crate::{
    Ends, FileVersion, KeysKept, LinkType, LoadError, PairedLink, Properties, PropertyDef,
    RecordType, Schema, Settings, TypeCode, TypeTables, ValueKind, Words,
};

/// A file as written: everything stands under one key.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    schema: Body,
}

#[derive(Debug, Deserialize)]
struct Body {
    name: String,
    version: u32,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    node_types: BTreeMap<String, RecordType>,
    #[serde(default)]
    edge_types: BTreeMap<String, LinkType>,
    #[serde(flatten)]
    kept: Properties,
}

/// The keys this module knows at each level, so that one of them is not named to be kept: serde reads a known key
/// first, and what is kept under it would stay empty without a word. A test holds each list against what is read.
pub(crate) const KNOWN_IN_A_FILE: &[&str] =
    &["name", "version", "description", "node_types", "edge_types"];
pub(crate) const KNOWN_IN_A_RECORD_TYPE: &[&str] = &[
    "properties",
    "description",
    "retired_properties",
    "axis",
    "level",
];
pub(crate) const KNOWN_IN_A_LINK_TYPE: &[&str] = &[
    "from",
    "to",
    "properties",
    "description",
    "irreflexive",
    "descends_axis",
];
pub(crate) const KNOWN_IN_A_PROPERTY: &[&str] = &[
    "type",
    "required",
    "indexed",
    "fulltext",
    "default",
    "values",
    "range",
    "description",
    "node_ref",
    "twin_of",
];

/// Which file each type, each property and each retired name was first declared in: what a fault names.
#[derive(Debug, Clone, Default)]
pub(crate) struct Origins {
    types: BTreeMap<String, String>,
    names: BTreeMap<(String, String), String>,
}

impl Origins {
    fn note<'a>(&mut self, file: &str, type_name: &str, names: impl Iterator<Item = &'a String>) {
        self.types
            .entry(type_name.to_string())
            .or_insert_with(|| file.to_string());
        for name in names {
            self.names
                .entry((type_name.to_string(), name.clone()))
                .or_insert_with(|| file.to_string());
        }
    }

    pub(crate) fn file_of(&self, type_name: &str, name: Option<&str>) -> Option<&str> {
        match name {
            None => self.types.get(type_name),
            Some(name) => self.names.get(&(type_name.to_string(), name.to_string())),
        }
        .map(String::as_str)
    }

    /// The fault of a declaration, laid to the file it stands in.
    fn fault(&self, type_name: &str, name: Option<&str>, fault: String) -> LoadError {
        LoadError::InFile {
            file: self
                .file_of(type_name, name)
                .unwrap_or_default()
                .to_string(),
            fault,
        }
    }
}

/// Read `files` into one schema, giving each type its code with `code_of`.
pub(crate) fn read(
    files: &[(&str, &str)],
    settings: &Settings<'_>,
    code_of: fn(&str) -> TypeCode,
) -> Result<Schema, LoadError> {
    let keys = &settings.keys_kept;
    for (known, kept) in [
        (KNOWN_IN_A_FILE, keys.file),
        (KNOWN_IN_A_RECORD_TYPE, keys.record_type),
        (KNOWN_IN_A_LINK_TYPE, keys.link_type),
        (KNOWN_IN_A_PROPERTY, keys.property),
    ] {
        if let Some(key) = kept.iter().find(|key| known.contains(key)) {
            return Err(LoadError::KeyKnown {
                key: (*key).to_string(),
            });
        }
    }
    if files.is_empty() {
        return Err(LoadError::Nothing);
    }

    let mut origins = Origins::default();
    let mut versions = Vec::new();
    let mut joined = Types::default();
    for (at, (file, text)) in files.iter().enumerate() {
        let in_file = |fault| LoadError::InFile {
            file: (*file).to_string(),
            fault,
        };
        if files[..at].iter().any(|(earlier, _)| earlier == file) {
            return Err(in_file("two files have this name".to_string()));
        }
        let body = serde_yaml_ng::from_str::<Written>(text)
            .map_err(|e| in_file(e.to_string()))?
            .schema;
        only_keys_kept(&body, keys).map_err(in_file)?;
        joined.add(file, &mut origins, body.node_types, body.edge_types);
        versions.push(FileVersion {
            name: body.name,
            version: body.version,
            description: body.description,
            kept: body.kept,
            file: (*file).to_string(),
        });
    }
    agree(&joined, &origins)?;
    build(joined, versions, origins, settings.words, code_of)
}

/// The types of the files read so far.
#[derive(Debug, Default)]
struct Types {
    records: BTreeMap<String, RecordType>,
    links: BTreeMap<String, LinkType>,
}

impl Types {
    fn add(
        &mut self,
        file: &str,
        origins: &mut Origins,
        records: BTreeMap<String, RecordType>,
        links: BTreeMap<String, LinkType>,
    ) {
        for (name, record) in records {
            let names = record.properties.keys().chain(record.retired.keys());
            origins.note(file, &name, names);
            join_record_type(&mut self.records, name, record);
        }
        for (name, link) in links {
            origins.note(file, &name, link.properties.keys());
            join_link_type(&mut self.links, name, link);
        }
    }
}

/// Refuse a key that neither this module knows nor the program asked to keep, wherever it stands.
fn only_keys_kept(body: &Body, keys: &KeysKept<'_>) -> Result<(), String> {
    let look = |held: &Properties, kept: &[&str], place: &dyn Fn() -> String| match held
        .keys()
        .find(|key| !kept.contains(&key.as_str()))
    {
        Some(key) => Err(format!("unknown key `{key}` in {}", place())),
        None => Ok(()),
    };
    let in_properties = |of: &str, properties: &BTreeMap<String, PropertyDef>| {
        properties.iter().try_for_each(|(name, def)| {
            look(&def.kept, keys.property, &|| {
                format!("the property {name} of {of}")
            })
        })
    };
    look(&body.kept, keys.file, &|| "the file".to_string())?;
    for (name, record) in &body.node_types {
        let place = format!("the record type {name}");
        look(&record.kept, keys.record_type, &|| place.clone())?;
        in_properties(&place, &record.properties)?;
    }
    for (name, link) in &body.edge_types {
        let place = format!("the link type {name}");
        look(&link.kept, keys.link_type, &|| place.clone())?;
        in_properties(&place, &link.properties)?;
    }
    Ok(())
}

/// Add what `later` has and `first` has not.
fn add_new<T>(first: &mut BTreeMap<String, T>, later: BTreeMap<String, T>) {
    for (name, value) in later {
        first.entry(name).or_insert(value);
    }
}

/// `later`, where it says anything.
fn said_later<T>(first: &mut Option<T>, later: Option<T>) {
    if later.is_some() {
        *first = later;
    }
}

fn join_record_type(types: &mut BTreeMap<String, RecordType>, name: String, later: RecordType) {
    match types.entry(name) {
        Entry::Vacant(place) => {
            place.insert(later);
        }
        Entry::Occupied(first) => {
            let first = first.into_mut();
            add_new(&mut first.properties, later.properties);
            add_new(&mut first.retired, later.retired);
            said_later(&mut first.description, later.description);
            said_later(&mut first.axis, later.axis);
            said_later(&mut first.level, later.level);
            first.kept.extend(later.kept);
        }
    }
}

fn join_link_type(types: &mut BTreeMap<String, LinkType>, name: String, later: LinkType) {
    match types.entry(name) {
        Entry::Vacant(place) => {
            place.insert(later);
        }
        Entry::Occupied(first) => {
            let first = first.into_mut();
            first.from.widen(&later.from);
            first.to.widen(&later.to);
            add_new(&mut first.properties, later.properties);
            said_later(&mut first.description, later.description);
            first.irreflexive |= later.irreflexive;
            said_later(&mut first.descends_axis, later.descends_axis);
            first.kept.extend(later.kept);
        }
    }
}

/// Check the joined files agree with each other.
fn agree(types: &Types, origins: &Origins) -> Result<(), LoadError> {
    for (name, link) in &types.links {
        for (side, ends) in [("from", &link.from), ("to", &link.to)] {
            for end in ends.names() {
                if end != Ends::WILDCARD && !types.records.contains_key(end) {
                    let fault = format!(
                        "the link type {name} names {end} under `{side}`, and there is no such record type"
                    );
                    return Err(origins.fault(name, None, fault));
                }
            }
        }
    }
    for (name, record) in &types.records {
        for property in record.retired.keys() {
            if record.properties.contains_key(property) {
                let fault = format!("{name}.{property} is given up and declared at once");
                return Err(origins.fault(name, Some(property), fault));
            }
        }
    }
    let of_records = types.records.iter().map(|(t, d)| (t, &d.properties));
    let of_links = types.links.iter().map(|(t, d)| (t, &d.properties));
    for (owner, properties) in of_records.chain(of_links) {
        for (property, def) in properties {
            if let Some(fault) = fault_of(def, properties, types) {
                let fault = format!("{owner}.{property} {fault}");
                return Err(origins.fault(owner, Some(property), fault));
            }
        }
    }
    Ok(())
}

/// What is wrong with one property's declaration beside the rest, after its name; `None` when nothing is.
fn fault_of(
    def: &PropertyDef,
    beside: &BTreeMap<String, PropertyDef>,
    types: &Types,
) -> Option<String> {
    if def.fulltext && def.kind != ValueKind::String {
        return Some(format!(
            "says `fulltext` and holds {}: only text is searched",
            def.kind
        ));
    }
    let twin = def.twin_of.as_ref()?;
    for link in std::iter::once(&twin.edge).chain(&twin.strays_become) {
        if !types.links.contains_key(link) {
            return Some(format!(
                "is paired with {link}, and there is no such link type"
            ));
        }
    }
    let holds_the_type = twin.type_property.as_ref()?;
    (!beside.contains_key(holds_the_type)).then(|| {
        format!(
            "is paired by the type in {holds_the_type}, and there is no such property beside it"
        )
    })
}

/// The lookups for one type's properties.
fn tables_of(properties: &BTreeMap<String, PropertyDef>) -> TypeTables {
    let names_where = |keep: fn(&PropertyDef) -> bool| -> Vec<String> {
        properties
            .iter()
            .filter(|(_, d)| keep(d))
            .map(|(n, _)| n.clone())
            .collect()
    };
    TypeTables {
        required: names_where(|d| d.required),
        defaults: properties
            .iter()
            .filter_map(|(n, d)| d.default.clone().map(|v| (n.clone(), v)))
            .collect(),
        indexed: names_where(|d| d.indexed),
        fulltext: names_where(|d| d.fulltext),
    }
}

/// Every property a full-text search reads, as sorted `Type.property` lines, hashed. Stores hold it: it is never made
/// another way.
fn fulltext_mark(record_types: &BTreeMap<String, RecordType>) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;
    let mut lines: Vec<String> = record_types
        .iter()
        .flat_map(|(t, d)| d.tables.fulltext.iter().map(move |p| format!("{t}.{p}")))
        .collect();
    lines.sort_unstable();
    let digest = Sha256::digest(lines.join("\n").as_bytes());
    let mut mark = String::with_capacity(7 + 64);
    mark.push_str("sha256:");
    for b in digest {
        let _ = write!(mark, "{b:02x}");
    }
    mark
}

/// Give every record and link type its code, and refuse two that are the same.
fn codes<'a>(
    names: impl Iterator<Item = &'a String>,
    code_of: fn(&str) -> TypeCode,
) -> Result<BTreeMap<String, TypeCode>, LoadError> {
    let mut by_code: BTreeMap<TypeCode, &str> = BTreeMap::new();
    let mut out = BTreeMap::new();
    for name in names {
        let code = code_of(name);
        if let Some(first) = by_code.insert(code, name) {
            return Err(LoadError::CodesCollide {
                first: first.to_string(),
                second: name.clone(),
            });
        }
        out.insert(name.clone(), code);
    }
    Ok(out)
}

fn build(
    types: Types,
    versions: Vec<FileVersion>,
    origins: Origins,
    words: Words,
    code_of: fn(&str) -> TypeCode,
) -> Result<Schema, LoadError> {
    let Types {
        records: mut record_types,
        links: mut link_types,
    } = types;
    for record in record_types.values_mut() {
        record.tables = tables_of(&record.properties);
    }
    for link in link_types.values_mut() {
        link.tables = tables_of(&link.properties);
    }
    // In order already: both maps are walked by name.
    let paired = record_types
        .iter()
        .flat_map(|(t, d)| {
            d.properties.iter().filter_map(move |(p, def)| {
                def.twin_of.clone().map(|twin| PairedLink {
                    record_type: t.clone(),
                    property: p.clone(),
                    twin,
                })
            })
        })
        .collect();
    let codes = codes(record_types.keys().chain(link_types.keys()), code_of)?;
    let coded = codes
        .iter()
        .map(|(name, code)| {
            (
                code.bytes(),
                (name.clone(), record_types.contains_key(name)),
            )
        })
        .collect();
    Ok(Schema {
        fulltext_mark: fulltext_mark(&record_types),
        record_types,
        link_types,
        paired,
        codes,
        coded,
        versions,
        origins,
        words,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: &str = "schema:\n  name: one\n  version: 1\n  node_types:\n    Thing: {}\n  edge_types:\n    LINKS: { from: Thing, to: Thing }\n";

    #[test]
    fn two_types_with_one_code_make_no_schema_and_are_both_named() {
        let same = |_: &str| TypeCode([7; 8]);
        let fault = read(&[("one.yaml", ONE)], &Settings::default(), same).unwrap_err();
        assert_eq!(
            fault,
            LoadError::CodesCollide {
                first: "Thing".to_string(),
                second: "LINKS".to_string(),
            }
        );
    }

    /// Each key a level knows is read there: named in the list, it is not found among the kept ones.
    #[test]
    fn the_keys_listed_as_known_are_the_keys_that_are_read() {
        fn kept(level: &str, known: &[&str], held: impl Fn(&str) -> Vec<String>) {
            for key in known {
                assert!(held(key).is_empty(), "{level}: `{key}` is not read");
            }
            assert_eq!(held("else_where"), ["else_where"], "{level}");
        }
        // A value each key takes, so the text reads.
        let given = |key: &str| match key {
            "name" | "description" | "from" | "to" | "axis" | "descends_axis" => "x",
            "version" | "level" => "1",
            "type" => "string",
            "required" | "indexed" | "fulltext" | "node_ref" | "irreflexive" => "true",
            "range" => "[0, 1]",
            "values" => "[x]",
            "twin_of" => "{ edge: X, names: source }",
            _ => "{}",
        };
        let text = |must: &[&str], key: &str| {
            let mut keys: Vec<&str> = must.iter().copied().filter(|m| *m != key).collect();
            keys.push(key);
            keys.iter()
                .map(|k| format!("{k}: {}\n", given(k)))
                .collect::<String>()
        };
        let names = |p: &Properties| p.keys().cloned().collect::<Vec<_>>();
        kept("a file", KNOWN_IN_A_FILE, |key| {
            let body: Body =
                serde_yaml_ng::from_str(&text(&["name", "version"], key)).expect("reads");
            names(&body.kept)
        });
        kept("a record type", KNOWN_IN_A_RECORD_TYPE, |key| {
            let def: RecordType = serde_yaml_ng::from_str(&text(&[], key)).expect("reads");
            names(&def.kept)
        });
        kept("a link type", KNOWN_IN_A_LINK_TYPE, |key| {
            let def: LinkType =
                serde_yaml_ng::from_str(&text(&["from", "to"], key)).expect("reads");
            names(&def.kept)
        });
        kept("a property", KNOWN_IN_A_PROPERTY, |key| {
            let def: PropertyDef = serde_yaml_ng::from_str(&text(&["type"], key)).expect("reads");
            names(&def.kept)
        });
    }
}
