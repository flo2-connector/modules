//! `graph`: the records and links of one design: read, list, write, link, delete, and the design's identity.
//!
//! It keeps [interface 3](../../../docs/interfaces/03-read-view-and-write-batch.md) (read view and write batch),
//! [interface 4](../../../docs/interfaces/04-a-kinds-rules.md) (a kind's rules) and [interface
//! 5](../../../docs/interfaces/05-list-of-changes.md) (list of changes), as [detailed design
//! 3](../../../docs/detailed-design/03-graph.md) says, on top of `store` and `schema` and nothing else.
//!
//! - [`Design`]: an open design. Asked for a [`View`] (never waits), a [`Batch`] (one at a time), and its identity.
//! - [`View`]: the design as of one commit number. Every read ask is on the [`Reader`] trait, which a [`Batch`] also
//!   answers, through its own writes.
//! - [`Batch`]: the writes made so far over a view; committed whole into a [`Receipt`] with its [`ChangeList`], or
//!   discarded.
//! - [`Settings`]: what the program hands in: its schema, its words for a refusal, how its store says the version it was
//!   made under, and what else it keeps. A refusal is a [`Reason`], as data, with those words.
//! - [`Rule`]: what a kind registers, run at the points of interface 4. `graph` holds no rule about any one kind.
//! - [`TellsInStep`], [`TellsFollowers`] and [`CommitView`]: the open design and a view of it as the two consumers of
//!   the list of changes ask them, `views` and `search`.
//! - `stand_in::StandInReader` and `stand_in::StandInDesign`, with the `stand-in` feature only: a design held in memory
//!   that answers [`Reader`], and one that commits, with no store, for the tests of the modules above.
//!
//! ```
//! use graph::{Design, Expect, Reader, Schema, Settings, WriterFacts, props};
//! use std::time::Duration;
//!
//! const TYPES: &str = "
//! schema:
//!   name: kitchen
//!   version: 1
//!   node_types:
//!     Bench: { properties: { name: { type: string, required: true } } }
//!     Recipe: { properties: { name: { type: string, required: true } } }
//!   edge_types:
//!     HELPS_MAKE: { from: Bench, to: Recipe }
//! ";
//! // Read once by the program and kept for its life.
//! let schema = Schema::read(&[("kitchen.yaml", TYPES)], &schema::Settings::default()).unwrap();
//! let settings = Settings::new(Box::leak(Box::new(schema)));
//!
//! let design = Design::in_memory(settings, "0123456789abcdef", "my-kitchen").unwrap();
//! let mut batch = design.batch(Duration::from_secs(1), WriterFacts::nobody("a test")).unwrap();
//! batch.put_record("Recipe", "soup", props! {"name" => "Soup"}, Expect::New).unwrap();
//! batch.put_record("Bench", "stove", props! {"name" => "Stove"}, Expect::New).unwrap();
//! batch.put_link("HELPS_MAKE", "Bench", "stove", "Recipe", "soup", props! {}).unwrap();
//! let receipt = batch.commit().unwrap();
//! assert_eq!(receipt.changes.entries.len(), 3);
//!
//! let view = design.view();
//! assert!(view.record_by_id("soup").unwrap().one().is_some());
//! let into: Vec<_> = view.links_in("soup", None).unwrap().collect::<Result<_, _>>().unwrap();
//! assert_eq!(into[0].from, "stove");
//! assert_eq!(design.identity().name, "my-kitchen");
//! ```

// Provenance: flo2-core's `graph`, which has its meaning from the storage half of reflow2 0.105.0's
// crates/reflow2-core/src/graph.rs, graph_read.rs and twins.rs (detailed design 3, section 7). Each file says what
// it carries.

mod batch;
mod beside;
mod changes;
mod checks;
mod clean;
mod days;
mod hash;
mod held;
mod last_writer;
mod layout;
mod open;
mod refused;
mod rules;
mod runs;
mod settings;
mod stamps;
/// Stand-ins for a read view, for an open design that commits and for its write batch, for the tests of a module
/// that reads through [`Reader`], writes through [`Writer`] or follows the lists of changes. Built only with the
/// `stand-in` feature.
#[cfg(feature = "stand-in")]
pub mod stand_in;
#[cfg(test)]
mod test_settings;
mod view;
mod writer;

use std::fmt;
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub use batch::{Batch, ImportFault, ImportReport, ImportWrite, Mark, Receipt, WriteOutcome};
pub use beside::Beside;
pub use changes::{
    Bell, Change, ChangeList, Changes, CommitView, ConsumerFailure, ConsumerId, DerivedState,
    FollowerId, InStepConsumer, LIST_LIMIT, LISTS_KEPT, ListsAfter, TellsFollowers, TellsInStep,
};
pub use clean::{SanitizeReport, sanitize_text};
pub use hash::content_hash;
pub use last_writer::LastWriter;
pub use layout::key_spaces;
pub use open::{Design, Identity};
pub use refused::{Reason, Refused, Words, plain_words};
pub use rules::{Fields, LinkPut, RecordPut, Rule, RuleSet, Scope, Written};
pub use runs::Runs;
pub use settings::{Settings, Versions};
pub use stamps::{
    Clock, ImportedTimes, STAMP_ANSWERED, STAMP_CHANGED, STAMP_CREATED, STAMP_NAMES, STAMP_WORDS,
    StampOrigin, Stamps, format_stamp_time,
};
pub use view::{ById, ReadCounter, ReadKind, Reader, Reading, StopSignal, Stream, View};
pub use writer::{ImportWriter, RunsRules, Writer};

/// The value of a property, and the properties of a record or link, handed on from `schema` so that a module that
/// may use `graph` and not `schema` still reads them (interface 2, section 3); and the schema itself, which a store is
/// opened with ([`Settings`]).
pub use schema::{Properties, Schema, Value, props};

/// Where a design's store is kept and how it is opened, the two arguments of [`Design::open`], handed on from
/// `store` so that a module that may use `graph` and not `store` can name them.
pub use store::{OpenMode, Place};

/// A whole number that goes up by one with each commit of the design. A new store is at zero.
// `graph`'s own commit number, converted from `store`'s (interface 3, section 3): `store::CommitNumber` has no
// public constructor, and a consumer must be able to name a number it holds, to ask for the lists after it
// (interface 5).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub struct CommitNumber(u64);

impl CommitNumber {
    /// The number of a store no commit has changed.
    pub const ZERO: CommitNumber = CommitNumber(0);

    /// This number, as a consumer that kept it gives it back.
    pub const fn new(n: u64) -> Self {
        CommitNumber(n)
    }

    /// The number as a plain whole number.
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl From<store::CommitNumber> for CommitNumber {
    fn from(n: store::CommitNumber) -> Self {
        CommitNumber(n.get())
    }
}

impl fmt::Display for CommitNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A record: its type, its id and its properties.
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    /// The record type's name, as the schema declares it.
    pub record_type: String,
    /// The id: any text without a zero byte (interface 3, rule 12).
    pub id: String,
    /// Its properties, names sorted.
    pub properties: Properties,
}

/// A link: its type, the id of the record it leaves, the id of the record it enters, and its properties.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    /// The link type's name, as the schema declares it.
    pub link_type: String,
    /// The id of the record the link leaves.
    pub from: String,
    /// The id of the record the link enters.
    pub to: String,
    /// Its properties, names sorted.
    pub properties: Properties,
}

/// The far ends of the links of one type into a record, as [`Reader::ends_in`] answers them: the ids the links
/// leave, in order of id, and whether there are more than were asked for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ends {
    /// The id of the record each link leaves, at most as many as were asked for.
    pub ids: Vec<String>,
    /// Whether the record has more such links than `ids` holds.
    pub more: bool,
}

/// What a put of a record says about the record already stored under its type and id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expect {
    /// It must not exist yet.
    New,
    /// It must exist.
    Existing,
    /// Either.
    Either,
}

/// How the fact of who a write is for was established.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Established {
    /// The trusted gateway said so, hosted.
    Gateway {
        /// The gateway's name, as the operator gave it.
        name: String,
        /// The owners of what is held, as the gateway named them on this call. Empty when it named none.
        owners: Vec<String>,
    },
    /// The caller said so, on a person's own machine.
    CallerSaid,
    /// Nobody was named, with why.
    Nobody(String),
    /// Hosted, and nothing establishes who is calling: no gateway was named at start, or the gateway named nobody
    /// on this call. With why.
    NotEstablished(String),
}

/// The three facts about the writer, kept with an ordinary batch and handed to a kind's rules. `graph` reads none
/// of them itself (interface 4, section 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriterFacts {
    /// Who the write is for: a crew member's id, or `None` when nobody was named.
    pub writes_for: Option<String>,
    /// How that was established.
    pub established: Established,
    /// The agent acting for them, if one was named.
    pub acting_agent: Option<String>,
}

impl WriterFacts {
    /// A write for nobody named, with why.
    pub fn nobody(why: impl Into<String>) -> Self {
        WriterFacts {
            writes_for: None,
            established: Established::Nobody(why.into()),
            acting_agent: None,
        }
    }
}

/// The failures of `graph` (detailed design 3, section 5). One that a caller can do something about, or that a module
/// above treats apart, is a variant; what `graph` itself refuses is [`GraphError::Refused`], as data and in the
/// program's words.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum GraphError {
    /// `graph` would not do what was asked.
    Refused(Refused),
    /// The schema's check refused a write: its first refusal.
    RefusedBySchema(schema::Refusal),
    /// A kind's rule refused, in its own words, passed up unchanged (interface 4, rule 4).
    RefusedByRule { message: String },
    /// A kind's rule failed for another reason (interface 4, section 6).
    RuleFailed {
        rule: String,
        failure: Box<GraphError>,
    },
    /// What an "after a write" rule wrote was refused; the first write was undone with it (interface 4, section 6).
    AddedWriteRefused {
        rule: String,
        refusal: Box<GraphError>,
    },
    /// Another batch was still open after the wait. Sending the call again may do.
    Busy {
        waited: Duration,
        /// The whole message, as the program words it ([`Reason::Busy`]).
        words: String,
    },
    /// A pull on a stream after the stop signal was raised.
    Stopped,
    /// The store failed: its message, unchanged; or a stored value that does not read.
    Storage(String),
}

impl GraphError {
    /// A kind's refusal, in its own words (interface 4, rule 4).
    pub fn refused(message: impl Into<String>) -> Self {
        GraphError::RefusedByRule {
            message: message.into(),
        }
    }

    /// Why `graph` refused, when that is what this is: what a module above matches on.
    pub fn reason(&self) -> Option<&Reason> {
        match self {
            GraphError::Refused(refused) => Some(&refused.reason),
            _ => None,
        }
    }

    pub(crate) fn storage(e: store::StoreError) -> Self {
        GraphError::Storage(e.to_string())
    }
}

impl fmt::Display for GraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GraphError::Refused(refused) => refused.fmt(f),
            GraphError::RefusedBySchema(refusal) => refusal.fmt(f),
            GraphError::RefusedByRule { message } => f.write_str(message),
            GraphError::RuleFailed { rule, failure } => {
                write!(f, "the rule `{rule}` failed: {failure}")
            }
            GraphError::AddedWriteRefused { refusal, .. } => refusal.fmt(f),
            GraphError::Busy { words, .. } => f.write_str(words),
            GraphError::Stopped => f.write_str("stopped"),
            GraphError::Storage(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for GraphError {}
