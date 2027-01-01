//! A refusal: what `graph` would not do, as data, and the words it is said in.
//!
//! The words are the program's ([`Settings::words`](crate::Settings::words)) and are put in when the refusal is
//! made, so a module between this one and the program shows them without knowing whose they are, and none has to
//! read the data back out of a text.

use std::fmt;
use std::time::Duration;

/// How a refusal is worded: the whole message, from its data.
pub type Words = fn(&Reason) -> String;

/// Why `graph` did not do what was asked.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Reason {
    /// The schema declares no record type of this name.
    RecordTypeNotKnown(String),
    /// The schema declares no link type of this name.
    LinkTypeNotKnown(String),
    /// A write named as a property one of the times `graph` keeps itself (interface 3, rule 9).
    TimeNamed { type_name: String, property: String },
    /// A property declared as naming a record names none that is held (interface 3, rule 13).
    NamesNoRecord {
        type_name: String,
        property: String,
        id: String,
    },
    /// A link that a property is drawn as was put or deleted by itself: the property rules it (interface 3, rule 8).
    PairedLink {
        link_type: String,
        from: String,
        to: String,
        /// The record that carries the property, by its type and id.
        record_type: String,
        owner: String,
        property: String,
        /// The record at the link's other end.
        far: String,
        /// The record the property names now, if it names one.
        names: Option<String>,
        /// Whether the link was to be deleted, and not put.
        deleting: bool,
        /// The link type the schema gives for a link the property does not rule
        /// ([`TwinOf::strays_become`](schema::TwinOf::strays_become)).
        otherwise: Option<String>,
    },
    /// A put that said "must be new" found the record.
    AlreadyExists { record_type: String, id: String },
    /// A put or change that said "must exist" found no record, or a link's end is missing. The type is `None` where
    /// only the id was given (a link's end).
    DoesNotExist {
        record_type: Option<String>,
        id: String,
    },
    /// An id holding a zero byte (interface 3, rule 12).
    BadId { id: String },
    /// Records asked for by a property the schema does not declare indexed, or, with `by_value`, by a value of a
    /// kind no index holds.
    NotIndexed {
        record_type: String,
        property: String,
        by_value: bool,
    },
    /// Another batch was still open after the wait. (Its failure is [`GraphError::Busy`](crate::GraphError::Busy).)
    Busy { waited: Duration },
    /// The store is written under a schema version this program does not open, newer or not
    /// ([`Versions::OneNumber`](crate::Versions::OneNumber)).
    VersionNotKnown {
        /// The version the store says it is written under.
        found: u32,
        /// Every version the program opens, oldest first.
        known: Vec<u32>,
    },
    /// A batch was told that the store is written under a schema version it cannot be written under
    /// ([`Batch::write_under`](crate::Batch::write_under)).
    NotWrittenUnder {
        version: u32,
        /// Every version it can be, oldest first; none where each file has a version of its own.
        may: Vec<u32>,
    },
    /// The store was written with a newer version of one schema file than this program holds
    /// ([`Versions::EachFile`](crate::Versions::EachFile)).
    FileIsNewer {
        /// The name the file gives itself.
        file: String,
        found: u32,
        known: u32,
    },
    /// The store has no identity yet, and none was given to write in its first commit.
    NoIdentity,
    /// The store is another than the one named.
    IdentityMismatch { stored: String, given: String },
    /// A rule or consumer registered after the store was put together (interface 4, section 6): a fault in the build.
    RegisteredTooLate { what: String },
    /// A rule registered for a type its point cannot be about (a link rule for a record type, say).
    RuleScopeWrong {
        rule: String,
        point: &'static str,
        type_name: String,
    },
    /// An ask of an import batch, made of an ordinary one.
    WrongBatch { ask: &'static str },
    /// An ask for a time the program's settings do not keep
    /// ([`Settings::later_times`](crate::Settings::later_times)).
    TimeNotKept { ask: &'static str },
}

/// What `graph` would not do, with the words for it.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Refused {
    /// Boxed, so that every answer of `graph` stays small.
    pub reason: Box<Reason>,
    /// The whole message, as the program words it.
    pub words: String,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.words)
    }
}

/// Versions, for a reader.
fn listed(versions: &[u32]) -> String {
    let versions: Vec<String> = versions.iter().map(u32::to_string).collect();
    versions.join(", ")
}

/// The words a refusal is given in when the program hands in none of its own.
pub fn plain_words(reason: &Reason) -> String {
    match reason {
        Reason::RecordTypeNotKnown(name) => format!("{name} is not a record type of this schema"),
        Reason::LinkTypeNotKnown(name) => format!("{name} is not a link type of this schema"),
        Reason::TimeNamed {
            type_name,
            property,
        } => {
            format!("{type_name}.{property} is a time the store keeps itself; no write can set it")
        }
        Reason::NamesNoRecord {
            type_name,
            property,
            id,
        } => format!("{type_name}.{property} names '{id}', and there is no such record"),
        Reason::PairedLink {
            link_type,
            from,
            to,
            record_type,
            owner,
            property,
            names,
            deleting,
            ..
        } => {
            let what = if *deleting { "deleted" } else { "put" };
            let named = names.as_deref().unwrap_or("nothing");
            format!(
                "{link_type} {from} -> {to} cannot be {what} by itself: it follows {record_type}.{property} of \
                 '{owner}', which names {named}"
            )
        }
        Reason::AlreadyExists { record_type, id } => {
            format!("there is a {record_type} '{id}' already")
        }
        Reason::DoesNotExist {
            record_type: Some(record_type),
            id,
        } => format!("there is no {record_type} '{id}'"),
        Reason::DoesNotExist {
            record_type: None,
            id,
        } => format!("there is no record '{id}'"),
        Reason::BadId { id } => format!("the id {id:?} holds a zero byte, which no id may hold"),
        Reason::NotIndexed {
            record_type,
            property,
            by_value,
        } => {
            let why = match by_value {
                false => "the schema does not declare it indexed",
                true => "only text, whole numbers and true or false are indexed",
            };
            format!("no {record_type} can be found by its {property}: {why}")
        }
        Reason::Busy { waited } => format!(
            "another write held the store for {} ms; nothing was written",
            waited.as_millis()
        ),
        Reason::VersionNotKnown { found, known } => {
            format!(
                "the store is written under schema version {found}, and this program opens {}",
                listed(known)
            )
        }
        Reason::NotWrittenUnder { version, may } if may.is_empty() => format!(
            "the store cannot be written under one schema version, {version}: each file of its schema has its own"
        ),
        Reason::NotWrittenUnder { version, may } => format!(
            "the store cannot be written under schema version {version}, only under {}",
            listed(may)
        ),
        Reason::FileIsNewer { file, found, known } => format!(
            "the store was written with version {found} of the schema file {file}, and this program holds {known}"
        ),
        Reason::NoIdentity => "the store has no identity yet, and none was given".to_string(),
        Reason::IdentityMismatch { stored, given } => {
            format!("the store is {stored}, and not {given}")
        }
        Reason::RegisteredTooLate { what } => {
            format!("{what} was registered after the store was put together")
        }
        Reason::RuleScopeWrong {
            rule,
            point,
            type_name,
        } => format!("the rule `{rule}` runs {point}, and cannot be about {type_name}"),
        Reason::WrongBatch { ask } => format!("{ask} is asked of an import batch only"),
        Reason::TimeNotKept { ask } => {
            format!("{ask}: this program's settings keep no such time")
        }
    }
}
