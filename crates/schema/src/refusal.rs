//! A refusal: what is wrong as data, and the words it is said in.
//!
//! The kind carries everything a sentence about it needs, so each program can word a refusal as its callers know it
//! ([`Settings::words`](crate::Settings::words)) and none has to read one back out of a text. The words are put in when
//! the refusal is made, so a module between this one and the program shows them without knowing whose they are.

use std::fmt;

use crate::{Schema, TypeKind, ValueKind};

/// How a refusal is worded: the whole message, from its data. [`Refusal::words`] is empty while this is asked.
pub type Words = fn(&Refusal) -> String;

/// What a check, or a module above that refuses by the schema, found wrong.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum RefusalKind {
    /// The type is not known.
    UnknownType,
    /// The record carries a property its type has given up.
    Retired {
        /// As [`Retired::since`](crate::Retired::since).
        since: Option<String>,
        /// As [`Retired::instead`](crate::Retired::instead).
        instead: Option<String>,
    },
    /// A link from a record to itself, where the link type does not allow it.
    LinksToItself {
        /// That record.
        id: String,
    },
    /// A record type at an end is one the link type does not allow.
    EndNotAllowed {
        /// The record type at the start.
        from: String,
        /// The record type at the other end.
        to: String,
        /// The types the start allows. `None` when the start is not what is wrong.
        from_allows: Option<Vec<String>>,
        /// The types the other end allows. `None` when that end is not what is wrong.
        to_allows: Option<Vec<String>>,
    },
    /// The link does not go down in the order of types it names.
    NotDownward {
        /// The order.
        axis: String,
        from: String,
        from_level: u32,
        to: String,
        to_level: u32,
    },
    /// A required property is missing, and has no default.
    MissingRequired,
    /// A required property is null.
    Empty,
    /// A write would take a required property off a record that is stored. No check here finds it, since a check is
    /// given a record as it would be: the module that changes one says it, through [`Schema::refusal`].
    TakenOff,
    /// A value is not of the property's kind.
    WrongKind {
        expected: ValueKind,
        /// What [`Value::type_name`](crate::Value::type_name) calls it.
        got: &'static str,
    },
    /// A list of text has something else in it.
    WrongKindInList {
        /// The place of the first such item, from 0.
        at: usize,
        /// What [`Value::type_name`](crate::Value::type_name) calls it.
        got: &'static str,
    },
    /// A value is not one of the property's allowed values.
    NotAllowed { got: String, allowed: Vec<String> },
    /// A number is outside the property's range.
    OutOfRange { got: f64, min: f64, max: f64 },
}

/// One refusal: the type, the property where it is about one, what is wrong, and the words for it.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Refusal {
    /// What is wrong. Boxed, so that an error that holds a refusal stays small.
    pub kind: Box<RefusalKind>,
    /// Whether the type is a record type or a link type.
    pub on: TypeKind,
    /// The record or link type.
    pub type_name: String,
    /// The property, where the refusal is about one.
    pub property: Option<String>,
    /// The whole message, as the program words it.
    pub words: String,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.words)
    }
}

impl std::error::Error for Refusal {}

impl Schema {
    /// A refusal in the program's words: how the checks make theirs, and how a module above makes one of its own that
    /// no check sees, such as a required property taken off a record already stored.
    pub fn refusal(
        &self,
        kind: RefusalKind,
        on: TypeKind,
        type_name: &str,
        property: Option<&str>,
    ) -> Refusal {
        let mut refusal = Refusal {
            kind: Box::new(kind),
            on,
            type_name: type_name.to_string(),
            property: property.map(str::to_string),
            words: String::new(),
        };
        refusal.words = (self.words)(&refusal);
        refusal
    }
}

/// The words a refusal is given in when the program hands in none of its own.
pub fn plain_words(refusal: &Refusal) -> String {
    let what = match refusal.on {
        TypeKind::Record => "record",
        TypeKind::Link => "link",
    };
    let name = &refusal.type_name;
    let on = match &refusal.property {
        Some(property) => format!("{name}.{property}"),
        None => name.clone(),
    };
    match &*refusal.kind {
        RefusalKind::UnknownType => format!("{name} is not a {what} type of this schema"),
        RefusalKind::Retired { since, instead } => {
            let mut said = format!("{on} was given up");
            if let Some(since) = since {
                said.push_str(&format!(" at {since}"));
            }
            if let Some(instead) = instead {
                said.push_str(&format!("; use {instead}"));
            }
            said
        }
        RefusalKind::LinksToItself { id } => {
            format!("{name} relates two different records, and '{id}' stands at both ends")
        }
        RefusalKind::EndNotAllowed {
            from,
            to,
            from_allows,
            to_allows,
        } => {
            let mut said = format!("{name} cannot connect {from} to {to}");
            if let Some(types) = from_allows {
                said.push_str(&format!("; it starts at: {}", types.join(", ")));
            }
            if let Some(types) = to_allows {
                said.push_str(&format!("; it ends at: {}", types.join(", ")));
            }
            said
        }
        RefusalKind::NotDownward {
            axis,
            from,
            from_level,
            to,
            to_level,
        } => format!(
            "{name} goes down in the order {axis}, and {to} ({to_level}) is not below {from} ({from_level})"
        ),
        RefusalKind::MissingRequired => format!("{on} is required and missing"),
        RefusalKind::Empty => format!("{on} is required and cannot be null"),
        RefusalKind::TakenOff => format!("{on} is required and cannot be taken off"),
        RefusalKind::WrongKind { expected, got } => format!("{on} holds {expected}, not {got}"),
        RefusalKind::WrongKindInList { at, got } => {
            format!(
                "{on} holds a list of text, and has {got} at place {}",
                at + 1
            )
        }
        RefusalKind::NotAllowed { got, allowed } => {
            format!(
                "{on} cannot be '{got}': the values allowed are {}",
                allowed.join(", ")
            )
        }
        RefusalKind::OutOfRange { got, min, max } => {
            format!("{on} cannot be {got}: it goes from {min} to {max}")
        }
    }
}
