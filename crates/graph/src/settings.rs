//! What a program hands in when it opens a store: its schema, its words for a refusal, and the few places where one
//! program's records are kept otherwise than another's.

use std::collections::BTreeMap;

use schema::Schema;

use crate::GraphError;
use crate::open::Meta;
use crate::refused::{Reason, Refused, Words, plain_words};
use crate::stamps::{STAMP_CHANGED, STAMP_CREATED, STAMP_NAMES, STAMP_SEAL};

/// Which stores a program opens, by the schema version that stands in them, and which version it writes there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Versions {
    /// The schema has one number, whatever files it is made of. A store keeps the number it was made under until a
    /// batch says that it is written under a later one ([`crate::Batch::write_under`]): no other commit changes it. A
    /// store under a number that is not in `known` is refused, whether it is newer or not.
    OneNumber {
        /// The number a new store is made under.
        writes: u32,
        /// Every number the program opens, oldest first.
        known: &'static [u32],
    },
    /// Each file of the schema has a version of its own, and a store keeps them all, by the name each file gives
    /// itself. A store that holds a newer version of a file than the program is refused, and an older one opens.
    /// The next commit raises the program's own files to the versions it holds; a file the store names and the
    /// program was not given stays as it is.
    EachFile,
}

/// What a program hands in when it opens a store. It holds for as long as the store is open.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    /// The record types and link types. `graph` knows no other, and names none.
    pub schema: &'static Schema,
    /// How a refusal is worded, for a program whose callers know it by its own words. A refusal by the schema's
    /// check is worded by the schema, which was handed its words when it was read.
    pub words: Words,
    /// Which stores the program opens.
    pub versions: Versions,
    /// Whether a whole number given for a property declared as a number is written as that number, where it is exact.
    /// Otherwise the schema refuses it.
    pub widen_whole_numbers: bool,
    /// Whether a record keeps two times beside when it was made and last changed: when its words last changed, and when
    /// it last answered ([`crate::Batch::mark_answered`]).
    pub later_times: bool,
    /// Whether each record and link keeps who it was last written for and through which agent
    /// ([`LastWriter`](crate::LastWriter)).
    pub last_writer: bool,
}

/// The three reserved names of a program that keeps no later times.
const FIRST_NAMES: [&str; 3] = [STAMP_CREATED, STAMP_CHANGED, STAMP_SEAL];

impl Settings {
    /// The plainest settings for a schema: plain words, a version for each file, no number widened, no later times
    /// and nobody named as the last writer.
    pub fn new(schema: &'static Schema) -> Self {
        Settings {
            schema,
            words: plain_words,
            versions: Versions::EachFile,
            widen_whole_numbers: false,
            later_times: false,
            last_writer: false,
        }
    }

    /// A refusal in the program's words: how `graph` makes its own, and how a module above makes one of the same kind.
    pub fn refusal(&self, reason: Reason) -> GraphError {
        in_words(self.words, reason)
    }

    /// The names no caller's property may have: those of the times `graph` keeps on a record.
    pub fn reserved_names(&self) -> &'static [&'static str] {
        if self.later_times {
            &STAMP_NAMES
        } else {
            &FIRST_NAMES
        }
    }

    /// The version of each of the schema's files, by the name the file gives itself.
    fn files(&self) -> BTreeMap<String, u32> {
        let files = self.schema.versions().iter();
        files.map(|f| (f.name.clone(), f.version)).collect()
    }

    /// What a new store is made under: its one number, or its files' versions.
    pub(crate) fn versions_written(&self) -> (Option<u32>, BTreeMap<String, u32>) {
        match self.versions {
            Versions::OneNumber { writes, .. } => (Some(writes), BTreeMap::new()),
            Versions::EachFile => (None, self.files()),
        }
    }

    /// Refuse a store this program does not open by its version.
    pub(crate) fn opens(&self, meta: &Meta) -> Result<(), GraphError> {
        let no_version = || GraphError::Storage("the store's meta names no schema version".into());
        match self.versions {
            Versions::OneNumber { known, .. } => {
                let found = meta.schema_version.ok_or_else(no_version)?;
                if known.contains(&found) {
                    return Ok(());
                }
                Err(self.refusal(Reason::VersionNotKnown {
                    found,
                    known: known.to_vec(),
                }))
            }
            Versions::EachFile => {
                if meta.schema_files.is_empty() {
                    return Err(no_version());
                }
                for (file, known) in self.files() {
                    if let Some(&found) = meta.schema_files.get(&file)
                        && found > known
                    {
                        return Err(self.refusal(Reason::FileIsNewer { file, found, known }));
                    }
                }
                Ok(())
            }
        }
    }

    /// Refuse a version that a store made under `made_under` cannot be written under: one this program does not open,
    /// one before that it was made under, or any at all where each file has a version of its own.
    pub(crate) fn may_write_under(
        &self,
        made_under: Option<u32>,
        version: u32,
    ) -> Result<(), GraphError> {
        let may: Vec<u32> = match self.versions {
            Versions::OneNumber { known, .. } => known
                .iter()
                .copied()
                .filter(|known| made_under.is_none_or(|made| *known >= made))
                .collect(),
            Versions::EachFile => Vec::new(),
        };
        if may.contains(&version) {
            return Ok(());
        }
        Err(self.refusal(Reason::NotWrittenUnder { version, may }))
    }

    /// Raise the versions in `meta` to what a commit of this program leaves there. Answers whether any changed.
    pub(crate) fn raise(&self, meta: &mut Meta) -> bool {
        let mut raised = false;
        if self.versions == Versions::EachFile {
            for (file, version) in self.files() {
                raised |= meta.schema_files.insert(file, version) != Some(version);
            }
        }
        raised
    }
}

/// A refusal in these words.
pub(crate) fn in_words(words: Words, reason: Reason) -> GraphError {
    let said = words(&reason);
    match reason {
        Reason::Busy { waited } => GraphError::Busy {
            waited,
            words: said,
        },
        reason => GraphError::Refused(Refused {
            reason: Box::new(reason),
            words: said,
        }),
    }
}
