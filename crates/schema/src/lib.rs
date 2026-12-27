//! `schema`: the record types and link types that schema files declare, and the check of one record or link against
//! them.
//!
//! It holds no file and names no type. A program hands its files in ([`Schema::read`]), builds the schema once
//! when it starts, and shares it for as long as it runs: a schema never changes. Nothing here reads a disk or knows
//! what a type means.
//!
//! **Which keys of a file it knows.** Those it acts on itself or a module above it acts on (`graph` keeps the pairs of
//! [`PropertyDef::twin_of`] and the ids of [`PropertyDef::node_ref`]), and a description of each thing in words. A
//! program names the further keys its files use, level by level ([`KeysKept`]): their values are kept as they stand,
//! and handed on with the definition they were written in. Every other key is refused, so a misspelt one is found when
//! the program starts and not passed over.
//!
//! It came from flo2-core's `schema`, which came from reflow2 0.105.0 (its `foundation/core/schema.rs` and `value.rs`).
//! What it asks of a file and what it answers is in `docs/interfaces/02-schema.md`; how, and why so, in
//! `docs/detailed-design/02-schema.md`.

mod check;
mod load;
mod refusal;
mod value;

use std::collections::{BTreeMap, HashMap};
use std::fmt;

use serde::{Deserialize, Serialize};

pub use check::{declared_refs, widen_whole_numbers};
pub use refusal::{Refusal, RefusalKind, Words, plain_words};
pub use value::{Properties, Value};

// =====================================================================================================================
// What a program hands in
// =====================================================================================================================

/// The keys a program's files use beside the ones this module knows, by the level they stand at. Each is kept, with
/// its value as written, in the `kept` of the definition it stands in.
#[derive(Debug, Clone, Copy, Default)]
pub struct KeysKept<'a> {
    /// Beside a file's `name` and `version`.
    pub file: &'a [&'a str],
    /// In a record type.
    pub record_type: &'a [&'a str],
    /// In a link type.
    pub link_type: &'a [&'a str],
    /// In a property, of a record type or a link type.
    pub property: &'a [&'a str],
}

/// What a program may set. The default keeps no further key and words a refusal plainly.
#[derive(Debug, Clone, Copy)]
pub struct Settings<'a> {
    pub keys_kept: KeysKept<'a>,
    /// How a refusal is worded, for a program whose callers know it by its own words.
    pub words: Words,
}

impl Default for Settings<'_> {
    fn default() -> Self {
        Settings {
            keys_kept: KeysKept::default(),
            words: plain_words,
        }
    }
}

/// Why a program's files make no schema. The fault is the program's own, and never one of the data it keeps: it should
/// not start.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LoadError {
    /// The list of files is empty.
    Nothing,
    /// [`KeysKept`] names a key that `schema` reads itself.
    KeyKnown {
        /// That key.
        key: String,
    },
    /// Something in one file is wrong by itself, or beside the other files (a link type names a record type that does
    /// not exist).
    InFile {
        /// The file, by the name the program gave it.
        file: String,
        /// The fault, as a sentence without its full stop.
        fault: String,
    },
    /// Two types' codes collide (choice S3).
    CodesCollide { first: String, second: String },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Nothing => f.write_str("a schema needs at least one file"),
            LoadError::KeyKnown { key } => {
                write!(
                    f,
                    "`{key}` is among the keys to keep, and `schema` reads it itself"
                )
            }
            LoadError::InFile { file, fault } => write!(f, "{file}: {fault}"),
            LoadError::CodesCollide { first, second } => write!(
                f,
                "the types {first} and {second} have the same 8-byte code; the program cannot tell them apart in a key"
            ),
        }
    }
}

impl std::error::Error for LoadError {}

// =====================================================================================================================
// The schema
// =====================================================================================================================

/// The whole schema: every record type and link type, and the lookup tables made when the files were read. Built once,
/// never changed.
#[derive(Debug, Clone)]
pub struct Schema {
    versions: Vec<FileVersion>,
    record_types: BTreeMap<String, RecordType>,
    link_types: BTreeMap<String, LinkType>,
    paired: Vec<PairedLink>,
    fulltext_mark: String,
    codes: BTreeMap<String, TypeCode>,
    /// Each code back to its type's name, and whether that type is a record type.
    coded: HashMap<[u8; TypeCode::LEN], (String, bool)>,
    origins: load::Origins,
    words: Words,
}

/// What one file says of itself. A schema has no version beside these: a program whose files move together compares
/// them, and one whose files move apart stores the list.
#[derive(Debug, Clone, PartialEq)]
pub struct FileVersion {
    /// What the program calls the file.
    pub file: String,
    /// Its `name`.
    pub name: String,
    /// Its `version`.
    pub version: u32,
    /// Its `description`.
    pub description: Option<String>,
    /// The keys kept from beside them ([`KeysKept::file`]).
    pub kept: Properties,
}

impl Schema {
    /// Make a schema of `files`, each given as its name and its text; a name may stand there once.
    ///
    /// All of them are joined before anything is compared, so a link type may name a record type that stands in a
    /// later file. A type may be declared in more than one:
    ///
    /// - of two declarations of one property, or of one retired name, the earlier counts, whole;
    /// - a link type may start, and end, at every record type that any of its declarations allows;
    /// - `irreflexive` holds as soon as one of them says so;
    /// - of every other key, a kept one among them, the latest declaration that has it counts.
    pub fn read(files: &[(&str, &str)], settings: &Settings<'_>) -> Result<Schema, LoadError> {
        load::read(files, settings, TypeCode::of_name)
    }

    /// The files' versions, in the order the files were given.
    pub fn versions(&self) -> &[FileVersion] {
        &self.versions
    }

    /// The file a type was first declared in, or one of its properties: what a program names when it finds a fault in
    /// the keys it kept. `None` for a type or property that does not exist.
    pub fn declared_in(&self, type_name: &str, property: Option<&str>) -> Option<&str> {
        self.origins.file_of(type_name, property)
    }

    /// The record types' names, sorted.
    pub fn record_types(&self) -> impl ExactSizeIterator<Item = &str> + '_ {
        self.record_types.keys().map(String::as_str)
    }

    /// The link types' names, sorted.
    pub fn link_types(&self) -> impl ExactSizeIterator<Item = &str> + '_ {
        self.link_types.keys().map(String::as_str)
    }

    /// One record type's definition, or `None`: not known.
    pub fn record_type(&self, name: &str) -> Option<&RecordType> {
        self.record_types.get(name)
    }

    /// One link type's definition, or `None`: not known.
    pub fn link_type(&self, name: &str) -> Option<&LinkType> {
        self.link_types.get(name)
    }

    /// The names of a record type's indexed properties, sorted; `None` when
    /// the type is not known.
    pub fn indexed_properties(&self, record_type: &str) -> Option<&[String]> {
        self.record_type(record_type)
            .map(|t| t.tables.indexed.as_slice())
    }

    /// The names of a record type's full-text properties, sorted; `None` when
    /// the type is not known.
    pub fn fulltext_properties(&self, record_type: &str) -> Option<&[String]> {
        self.record_type(record_type)
            .map(|t| t.tables.fulltext.as_slice())
    }

    /// A short text that changes whenever a full-text property is added or dropped: `sha256:` and the hash of every
    /// `Type.property` a search reads. An index built under another mark is out of date.
    pub fn fulltext_mark(&self) -> &str {
        &self.fulltext_mark
    }

    /// Every case where a property and a link are two copies of one relation, sorted by record type and then
    /// property. The property rules; the link is its copy.
    pub fn paired_links(&self) -> &[PairedLink] {
        &self.paired
    }

    /// The 8-byte code of a record or link type, or `None`: not known.
    pub fn type_code(&self, name: &str) -> Option<TypeCode> {
        self.codes.get(name).copied()
    }

    /// The record type with this code, or `None`: [`Schema::type_code`] the other way round, for a module that reads
    /// a code out of a key.
    pub fn record_type_coded(&self, code: [u8; TypeCode::LEN]) -> Option<&str> {
        match self.coded.get(&code) {
            Some((name, true)) => Some(name),
            _ => None,
        }
    }

    /// The link type with this code, or `None`.
    pub fn link_type_coded(&self, code: [u8; TypeCode::LEN]) -> Option<&str> {
        match self.coded.get(&code) {
            Some((name, false)) => Some(name),
            _ => None,
        }
    }
}

/// A short fixed-length code for each record and link type (choice S3): the first 8 bytes of the SHA-256 of the type's
/// name, as UTF-8.
///
/// Nothing but the name goes into it. Two builds, two stores and two programs that share a type's name therefore share
/// its code, and there is no table to carry along. The keys of the stores already written begin with it, so how it is
/// made is settled for good.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TypeCode([u8; 8]);

impl TypeCode {
    /// The code's length in bytes.
    pub const LEN: usize = 8;

    /// The code's bytes.
    pub fn bytes(self) -> [u8; 8] {
        self.0
    }

    /// The code of a name. Private: only a declared type has a code, through [`Schema::type_code`].
    fn of_name(name: &str) -> TypeCode {
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(name.as_bytes());
        let mut code = [0u8; 8];
        code.copy_from_slice(&digest[..8]);
        TypeCode(code)
    }
}

impl fmt::Display for TypeCode {
    /// The code as 16 lowercase hex digits.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in self.0 {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

// =====================================================================================================================
// What a file declares
// =====================================================================================================================

/// One record type's definition.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RecordType {
    #[serde(default)]
    pub properties: BTreeMap<String, PropertyDef>,
    #[serde(default)]
    pub description: Option<String>,
    /// Property names of an earlier day: a check refuses a record that carries one. (The files call it
    /// `retired_properties`.)
    #[serde(default, rename = "retired_properties")]
    pub retired: BTreeMap<String, Retired>,
    /// With `level`, the type's place in an order of types from the top down, by the order's name.
    #[serde(default)]
    pub axis: Option<String>,
    /// Counted from the top, so a smaller number stands higher.
    #[serde(default)]
    pub level: Option<u32>,
    /// What stands under the keys of [`KeysKept::record_type`].
    #[serde(flatten)]
    pub kept: Properties,
    #[serde(skip)]
    tables: TypeTables,
}

/// One link type's definition.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct LinkType {
    /// The record types allowed at the start of the link; `*` is any.
    pub from: Ends,
    /// The record types allowed at the end of the link; `*` is any.
    pub to: Ends,
    #[serde(default)]
    pub properties: BTreeMap<String, PropertyDef>,
    #[serde(default)]
    pub description: Option<String>,
    /// The relation cannot hold from a record to itself: such a link is refused.
    #[serde(default)]
    pub irreflexive: bool,
    /// The name of an order of types (see [`RecordType::axis`]) this link must go down in. It says nothing of a type
    /// that has no place there.
    #[serde(default)]
    pub descends_axis: Option<String>,
    /// What stands under the keys of [`KeysKept::link_type`].
    #[serde(flatten)]
    pub kept: Properties,
    #[serde(skip)]
    tables: TypeTables,
}

/// The lookups made for one type when the schema is read, so no check or ask walks the definition.
#[derive(Debug, Clone, Default)]
struct TypeTables {
    /// The required properties, sorted.
    required: Vec<String>,
    /// The properties that declare a default, with it, sorted by name.
    defaults: Vec<(String, Value)>,
    /// The indexed properties, sorted.
    indexed: Vec<String>,
    /// The full-text properties, sorted.
    fulltext: Vec<String>,
}

/// One property of a record type or link type.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct PropertyDef {
    /// The kind of value it holds. (The files call it `type`.)
    #[serde(rename = "type")]
    pub kind: ValueKind,
    /// Must be there, and hold something.
    #[serde(default)]
    pub required: bool,
    /// Kept in the exact-match index.
    #[serde(default)]
    pub indexed: bool,
    /// Its text is kept in the full-text index. Only text properties may be.
    #[serde(default)]
    pub fulltext: bool,
    /// The value it takes when a write leaves it out.
    #[serde(default)]
    pub default: Option<Value>,
    /// For a fixed list: the values allowed.
    #[serde(default)]
    pub values: Option<Vec<String>>,
    /// For a number: `[min, max]`.
    #[serde(default)]
    pub range: Option<(f64, f64)>,
    #[serde(default)]
    pub description: Option<String>,
    /// Its value is the id of another record, which must exist. Declared here; kept by `graph`, which can look a
    /// record up.
    #[serde(default)]
    pub node_ref: bool,
    /// The property and a link are two copies of one relation, and this property rules. Declared here; kept by
    /// `graph`.
    #[serde(default)]
    pub twin_of: Option<TwinOf>,
    /// What stands under the keys of [`KeysKept::property`].
    #[serde(flatten)]
    pub kept: Properties,
}

/// The kind of value a property holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ValueKind {
    /// Text.
    #[default]
    String,
    /// A whole number.
    Int,
    /// A number.
    Float,
    /// True or false.
    Bool,
    /// A date and time, held as text.
    Datetime,
    /// One of a fixed list of text values.
    Enum,
    /// A list of text.
    #[serde(rename = "list:string")]
    ListString,
}

impl fmt::Display for ValueKind {
    /// The kind in plain words.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ValueKind::String => "text",
            ValueKind::Int => "a whole number",
            ValueKind::Float => "a number",
            ValueKind::Bool => "true or false",
            ValueKind::Datetime => "a date and time",
            ValueKind::Enum => "one of a fixed list",
            ValueKind::ListString => "a list of text",
        })
    }
}

/// What a refusal may say of a property that was given up.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Retired {
    /// The day or the version it was given up at. (The files call it `retired_at`.)
    #[serde(default, rename = "retired_at")]
    pub since: Option<String>,
    /// Where its meaning went. (The files call it `successor`.)
    #[serde(default, rename = "successor")]
    pub instead: Option<String>,
}

/// The record types allowed at one end of a link: one, a list, or `*` (any).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Ends {
    Single(String),
    Multiple(Vec<String>),
}

impl Ends {
    /// The mark for "any record type".
    pub const WILDCARD: &str = "*";

    /// Whether a record of this type may stand at this end.
    pub fn accepts(&self, record_type: &str) -> bool {
        match self {
            Ends::Single(t) => t == Self::WILDCARD || t == record_type,
            Ends::Multiple(types) => types
                .iter()
                .any(|t| t == Self::WILDCARD || t == record_type),
        }
    }

    /// The names written at this end, as the files write them.
    pub fn names(&self) -> &[String] {
        match self {
            Ends::Single(t) => std::slice::from_ref(t),
            Ends::Multiple(ts) => ts,
        }
    }

    /// Allow what `later` allows as well. The names already here stay in front.
    fn widen(&mut self, later: &Ends) {
        let new: Vec<String> = later
            .names()
            .iter()
            .filter(|n| !self.names().contains(n))
            .cloned()
            .collect();
        if !new.is_empty() {
            let mut names = self.names().to_vec();
            names.extend(new);
            *self = Ends::Multiple(names);
        }
    }
}

impl Default for Ends {
    fn default() -> Self {
        Ends::Single(Self::WILDCARD.to_string())
    }
}

/// The link a [`PropertyDef::twin_of`] property is the authority for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TwinOf {
    /// The link type that is the property's copy.
    pub edge: String,
    /// Which end of that link the property names.
    pub names: TwinEnd,
    /// The sibling property holding the named record's type, where the record carries one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_property: Option<String>,
    /// The property may go on naming a record that no longer exists.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outlives_target: bool,
    /// What a link of this type becomes when it joins this record to anything other than the record the property
    /// names; when unset, a stray link is removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strays_become: Option<String>,
}

/// Which end of a [`TwinOf`] link the property names.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TwinEnd {
    /// The link runs from the named record to the record carrying the property.
    #[default]
    Source,
    /// The link runs from the record carrying the property to the named record.
    Target,
}

/// One case where a property and a link are two copies of one relation. The property rules; the link is its copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PairedLink {
    /// The record type that carries the property.
    #[serde(rename = "node_type")]
    pub record_type: String,
    /// The property that rules.
    pub property: String,
    /// The link that copies it.
    #[serde(flatten)]
    pub twin: TwinOf,
}

// =====================================================================================================================
// What a check is given and answers
// =====================================================================================================================

/// Whether a type is a record type or a link type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeKind {
    Record,
    Link,
}

/// One end of a link, as [`Schema::check_link`] is given it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct End<'a> {
    /// The type of the record at this end.
    pub record_type: &'a str,
    /// The record's id: what tells a link from a record to itself.
    pub id: &'a str,
}

/// What a check answers.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckReport {
    /// Every refusal, in the fixed order. Empty means the write may go ahead.
    pub refusals: Vec<Refusal>,
    /// The names of the properties the type does not declare, sorted. Never a refusal: they are accepted and kept.
    pub undeclared: Vec<String>,
    /// The properties as given, with each missing one that has a default filled in. What is stored carries the
    /// defaults.
    pub properties: Properties,
}

impl CheckReport {
    /// No refusal: the write may go ahead.
    pub fn is_accepted(&self) -> bool {
        self.refusals.is_empty()
    }

    /// The refusal a write is refused with: the first, in the fixed order.
    pub fn first_refusal(&self) -> Option<&Refusal> {
        self.refusals.first()
    }
}
