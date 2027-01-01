// Draws from reflow2 0.105.0 crates/reflow2-core/src/identity.rs (a design's id and name) and src/provenance.rs (a
// design written by a newer schema is refused): kept in meaning, with both kept in `meta` instead of files beside the
// store (detailed design 3, section 7).
//! An open design: opening, the design's identity, the schema version check (choice G4), the current view, the one
//! writer, and the registration of rules and consumers.

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, RwLock};
use std::time::Duration;

use schema::Schema;
use serde::{Deserialize, Serialize};
use store::{OpenMode, OpenStore, Place, Store, StoreStats};

use crate::batch::{Batch, Importing};
use crate::changes::{Bell, ConsumerId, FollowerId, InStepConsumer, ListsAfter};
use crate::held::{Held, Room};
use crate::layout::{self, Layout, META_KEY, Space};
use crate::rules::{Rule, RuleSet};
use crate::runs::RunMark;
use crate::stamps::{Clock, system_clock};
use crate::view::{Based, View, ViewInner};
use crate::{CommitNumber, GraphError, Reason, Settings, WriterFacts};

/// A design's identity: its id, which never changes, and its name, which `design_identity` may set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    /// The design's id: whoever makes the design mints it.
    pub id: String,
    /// The design's name.
    pub name: String,
}

impl Identity {
    /// An identity of this id and name.
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Identity {
            id: id.into(),
            name: name.into(),
        }
    }
}

/// What `meta`'s one key holds: the design's id and name, the schema version it is written under, each follow-behind
/// consumer's confirmed commit number, the commit number through which lists of changes have been deleted, the
/// newest words or answer time a record holds, how many records of each type its commits made, and the last run of
/// each thing that marks its runs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Meta {
    pub(crate) id: String,
    pub(crate) name: String,
    /// The one schema version the design is written under ([`crate::Versions::OneNumber`]), which a program holds
    /// against those it opens; none in a store that keeps one for each file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) schema_version: Option<u32>,
    /// The version the design was made under, where a batch has since had it written under a later one
    /// ([`crate::Batch::write_under`]); none where the two are the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) made_under: Option<u32>,
    /// The version of each schema file it was last written with ([`crate::Versions::EachFile`]), by the name the file
    /// gives itself; empty in a store that keeps one number.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) schema_files: BTreeMap<String, u32>,
    #[serde(default)]
    pub(crate) followers: BTreeMap<String, u64>,
    #[serde(default)]
    pub(crate) lists_kept_after: u64,
    /// The newest words or answer time any record of the design holds, written here or brought by an import.
    /// A write gives such a time as the later of
    /// the clock and one microsecond past this one, so neither time goes back when the clock does. A design
    /// written before has none, and reads as it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) newest_time: Option<String>,
    /// How many records of each type the design's commits have made, counted from the list of changes of each
    /// commit. A design written before counts
    /// from its next commit.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) made: BTreeMap<String, u64>,
    /// The last run of each thing that marks its runs ([`crate::Batch::mark_ran`]), with `made` as it stood after
    /// the commit it ran at. An import's commit clears them. A design written before holds none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) runs: BTreeMap<String, RunMark>,
}

impl Meta {
    /// The one version the design was made under.
    pub(crate) fn made_under(&self) -> Option<u32> {
        self.made_under.or(self.schema_version)
    }

    /// Have it say that the design is written under `version`. Written under the version it was made under, it holds
    /// what it held before it was ever written under another.
    pub(crate) fn write_under(&mut self, version: u32) {
        let made_under = self.made_under();
        self.schema_version = Some(version);
        self.made_under = made_under.filter(|made| *made != version);
    }

    pub(crate) fn encode(&self) -> Result<Vec<u8>, GraphError> {
        rmp_serde::to_vec_named(self)
            .map_err(|e| GraphError::Storage(format!("the design's meta does not write: {e}")))
    }

    pub(crate) fn decode(bytes: &[u8]) -> Result<Meta, GraphError> {
        rmp_serde::from_slice(bytes)
            .map_err(|e| GraphError::Storage(format!("the design's meta does not read: {e}")))
    }
}

/// Take a lock. Every value guarded here is replaced whole, so a panic on another thread cannot leave one half
/// changed, and a poisoned lock is still sound to use.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What is registered while the design is put together, before it is sealed.
#[derive(Default)]
struct Setup {
    rules: Vec<Rule>,
    in_step: Vec<Arc<dyn InStepConsumer>>,
    bells: Vec<Bell>,
}

/// What the design was put together with, fixed at the seal.
pub(crate) struct Sealed {
    pub(crate) in_step: Vec<Arc<dyn InStepConsumer>>,
    pub(crate) bells: Vec<Bell>,
}

/// What every handle on one open design shares.
pub(crate) struct Shared {
    /// The design's store, reached through `store`'s trait and never by its type: the real store, or in a test a
    /// stand-in whose read or commit fails. `store::Store` is named only where a design is opened on one or hands
    /// one back.
    pub(crate) store: Arc<dyn OpenStore>,
    pub(crate) layout: Layout,
    /// The place for what is held of the design in memory, which its views share.
    pub(crate) held: Arc<Held>,
    /// The current view. Locked only to copy the pointer out or swap a new one in (choice G5).
    pub(crate) current: Mutex<View>,
    /// The one writer: whether a batch is open, and the signal that it closed.
    writer_open: Mutex<bool>,
    writer_closed: Condvar,
    /// How many batches have been opened, ordinary and import: what a check reads to show that a call was refused
    /// before any batch was opened.
    batches_opened: AtomicU64,
    pub(crate) meta: Mutex<Meta>,
    pub(crate) rules: Arc<OnceLock<RuleSet>>,
    setup: Mutex<Option<Setup>>,
    pub(crate) sealed: OnceLock<Sealed>,
    pub(crate) clock: RwLock<Clock>,
    /// Each follow-behind consumer's name, by its id.
    pub(crate) follower_names: Mutex<Vec<String>>,
    /// Confirmations not yet written into `meta`: written with the next commit.
    pub(crate) confirmed: Mutex<BTreeMap<String, u64>>,
}

impl Shared {
    /// How many in-step consumers a new view has places for.
    pub(crate) fn consumers(&self) -> usize {
        self.sealed.get().map_or(0, |s| s.in_step.len())
    }

    /// A view of the store as it is now, with no consumer state attached.
    pub(crate) fn fresh_view(&self) -> Result<View, GraphError> {
        let store_view = self.store.view().map_err(GraphError::storage)?;
        let store_view = Based::new(store_view, Arc::clone(&self.held));
        Ok(View::new(Arc::new(ViewInner::new(
            store_view,
            self.consumers(),
            Arc::clone(&self.rules),
            self.layout,
        ))))
    }

    /// The names of every follow-behind consumer known: registered now, or confirmed in `meta` before.
    pub(crate) fn known_followers(&self, meta: &Meta) -> BTreeSet<String> {
        let mut known: BTreeSet<String> = lock(&self.follower_names).iter().cloned().collect();
        known.extend(meta.followers.keys().cloned());
        known
    }
}

/// The writer lock, held by an open batch and let go when the batch is.
pub(crate) struct WriterGuard {
    shared: Arc<Shared>,
}

impl fmt::Debug for WriterGuard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WriterGuard")
    }
}

impl Drop for WriterGuard {
    fn drop(&mut self) {
        *lock(&self.shared.writer_open) = false;
        self.shared.writer_closed.notify_one();
    }
}

/// An open design: the store, the schema, the registered rules, the consumers and the current view. Cloned, it is
/// the same design.
#[derive(Clone)]
pub struct Design {
    pub(crate) shared: Arc<Shared>,
}

impl fmt::Debug for Design {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let meta = lock(&self.shared.meta);
        f.debug_struct("Design")
            .field("id", &meta.id)
            .field("name", &meta.name)
            .field("commit_number", &lock(&self.shared.current).inner.commit)
            .finish()
    }
}

impl Design {
    /// Open a design's store at `place` with the eight key spaces, as `mode` asks, and open the design on it. For a
    /// store just made, `new` is the design's id and name, written in its first commit.
    ///
    /// `settings` is what the program hands in, the schema first: the design keeps it for as long as it is open, and
    /// `graph` reads no other.
    pub fn open(
        settings: Settings,
        place: &Place,
        mode: OpenMode,
        new: Option<Identity>,
    ) -> Result<Design, GraphError> {
        if mode == OpenMode::OpenExisting {
            Design::look_first(settings, place)?;
        }
        let store = Store::open(place, &layout::key_spaces(), mode).map_err(GraphError::storage)?;
        Design::from_store(settings, store, new)
    }

    /// Before the design at `place` is opened for writing: refuse it when it is written under a schema version that
    /// `schema` does not know, having read `meta` only and written nothing. Opening a store for writing changes its
    /// files before the first key can be read, so the check [`Design::from_store`] makes comes too late to leave them
    /// as they were.
    ///
    /// Only that is refused here. A place with no store, one another process holds, or one that does not read is left
    /// for the open itself to answer, in its own words.
    pub fn look_first(settings: Settings, place: &Place) -> Result<(), GraphError> {
        if *place == Place::Memory {
            return Ok(());
        }
        let meta_only: Vec<_> = layout::key_spaces()
            .into_iter()
            .filter(|space| space.name() == Space::Meta.name())
            .collect();
        let stored = Store::open(place, &meta_only, OpenMode::ReadOnly)
            .and_then(|store| store.view()?.get(Space::Meta.name(), META_KEY));
        match stored.ok().flatten().map(|bytes| Meta::decode(&bytes)) {
            Some(Ok(meta)) => settings.opens(&meta),
            _ => Ok(()),
        }
    }

    /// A new design in memory, for tests: its id and name written in its first commit.
    pub fn in_memory(
        settings: Settings,
        id: impl Into<String>,
        name: impl Into<String>,
    ) -> Result<Design, GraphError> {
        Design::open(
            settings,
            &Place::Memory,
            OpenMode::MakeNew,
            Some(Identity::new(id, name)),
        )
    }

    /// Open a design on a store that is already open with [`crate::key_spaces`]. Reads `meta` by its one key and
    /// scans nothing (interface 3, rule 10).
    ///
    /// The store is anything that answers `store`'s trait for an open store: `store::Store` in the program, and
    /// in a test also a stand-in whose read or commit fails.
    ///
    /// - A store with no identity is given `new` in a first commit of its own; with no `new`, it is refused.
    /// - A store whose identity names another id than `new` is refused.
    /// - A store whose version the program cannot read is refused, as [`Versions`](crate::Versions) says (G4).
    // `Design::open` takes a place and opens the store itself; this one is for a program whose stores are opened, and
    // let go of, in one place of its own.
    pub fn from_store(
        settings: Settings,
        store: impl OpenStore,
        new: Option<Identity>,
    ) -> Result<Design, GraphError> {
        Design::on_store(settings, Arc::new(store), new)
    }

    fn on_store(
        settings: Settings,
        store: Arc<dyn OpenStore>,
        new: Option<Identity>,
    ) -> Result<Design, GraphError> {
        let held = store.key_spaces();
        for space in layout::key_spaces() {
            if !held.contains(&space) {
                return Err(GraphError::Storage(format!(
                    "the store was not opened with the design's key spaces: `{}` is missing or read another way",
                    space.name()
                )));
            }
        }
        let view = store.view().map_err(GraphError::storage)?;
        let stored = view
            .get(Space::Meta.name(), META_KEY)
            .map_err(GraphError::storage)?;
        drop(view);
        let meta = match stored {
            Some(bytes) => {
                let meta = Meta::decode(&bytes)?;
                settings.opens(&meta)?;
                if let Some(new) = &new
                    && new.id != meta.id
                {
                    return Err(settings.refusal(Reason::IdentityMismatch {
                        stored: meta.id,
                        given: new.id.clone(),
                    }));
                }
                meta
            }
            None => {
                let Some(new) = new else {
                    return Err(settings.refusal(Reason::NoIdentity));
                };
                let (schema_version, schema_files) = settings.versions_written();
                let meta = Meta {
                    id: new.id,
                    name: new.name,
                    schema_version,
                    made_under: None,
                    schema_files,
                    followers: BTreeMap::new(),
                    lists_kept_after: 0,
                    newest_time: None,
                    made: BTreeMap::new(),
                    runs: BTreeMap::new(),
                };
                let mut first = store::Batch::new();
                first.put(Space::Meta.name(), META_KEY, meta.encode()?);
                store.commit(first).map_err(GraphError::storage)?;
                meta
            }
        };
        Design::assemble(store, meta, Layout::standard(settings))
    }

    fn assemble(
        store: Arc<dyn OpenStore>,
        meta: Meta,
        layout: Layout,
    ) -> Result<Design, GraphError> {
        let rules = Arc::new(OnceLock::new());
        let held = Held::in_room(&Room::of_the_process());
        let store_view = store.view().map_err(GraphError::storage)?;
        let store_view = Based::new(store_view, Arc::clone(&held));
        let current = View::new(Arc::new(ViewInner::new(
            store_view,
            0,
            Arc::clone(&rules),
            layout,
        )));
        Ok(Design {
            shared: Arc::new(Shared {
                store,
                layout,
                held,
                current: Mutex::new(current),
                writer_open: Mutex::new(false),
                writer_closed: Condvar::new(),
                batches_opened: AtomicU64::new(0),
                meta: Mutex::new(meta),
                rules,
                setup: Mutex::new(Some(Setup::default())),
                sealed: OnceLock::new(),
                clock: RwLock::new(system_clock()),
                follower_names: Mutex::new(Vec::new()),
                confirmed: Mutex::new(BTreeMap::new()),
            }),
        })
    }

    /// A design in memory whose ids are hashed by `hash`: for tests that force two ids onto one hash.
    #[cfg(test)]
    pub(crate) fn in_memory_with_hasher(
        settings: Settings,
        hash: crate::layout::IdHasher,
    ) -> Design {
        let design =
            Design::in_memory(settings, "0123456789abcdef", "test").expect("an in-memory design");
        let shared = Arc::into_inner(design.shared).expect("one handle");
        let meta = shared
            .meta
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner);
        Design::assemble(
            shared.store,
            meta,
            crate::layout::Layout::with_hasher(hash, settings),
        )
        .expect("assembled")
    }

    /// The design's id and name.
    pub fn identity(&self) -> Identity {
        let meta = lock(&self.shared.meta);
        Identity::new(meta.id.clone(), meta.name.clone())
    }

    /// What the design was opened with.
    pub fn settings(&self) -> &Settings {
        &self.shared.layout.settings
    }

    /// The record types and link types it holds.
    pub fn schema(&self) -> &'static Schema {
        self.shared.layout.schema()
    }

    /// The one schema version it was made under, or none where each file has its own (choice G4).
    pub fn made_under(&self) -> Option<u32> {
        lock(&self.shared.meta).made_under()
    }

    /// The one schema version it is written under: the one it was made under, or the later one a batch has had it
    /// written under since ([`Batch::write_under`]). A program that does not know it does not open the store. None
    /// where each file has its own.
    pub fn written_under(&self) -> Option<u32> {
        lock(&self.shared.meta).schema_version
    }

    /// The version of each schema file it was last written with, by the name the file gives itself; a file this program
    /// was not given is among them. Empty where the schema has one number.
    pub fn written_by_schema(&self) -> BTreeMap<String, u32> {
        lock(&self.shared.meta).schema_files.clone()
    }

    /// A view of the last commit, with every in-step consumer's state attached. Never waits on a writer. Asking for
    /// the first view seals the rules and consumers registered, as asking for the first batch does: a view handed
    /// out has a place for each in-step consumer's state.
    pub fn view(&self) -> View {
        self.seal();
        let current = lock(&self.shared.current).clone();
        let behind =
            current.inner.commit < CommitNumber::from(self.shared.store.last_commit_number());
        // Behind the store with no batch open: a commit failed after the store took it. Otherwise a commit is
        // under way, and its view, with the consumers' states moved forward, is not handed out before it is ready.
        if behind && !*lock(&self.shared.writer_open) {
            return self.catch_up();
        }
        current
    }

    /// The current view, taken again from the store when it is behind it.
    fn catch_up(&self) -> View {
        let mut current = lock(&self.shared.current);
        if current.inner.commit < CommitNumber::from(self.shared.store.last_commit_number())
            && let Ok(fresh) = self.shared.fresh_view()
        {
            *current = fresh;
        }
        current.clone()
    }

    /// The one write batch of this design, for an ordinary write, with the writer's facts, which `graph` keeps with
    /// the batch and reads none of. Waits up to `wait` for another batch to close, then answers "busy". Asking for
    /// the first batch, or the first view, seals the rules and consumers registered (interface 4, rule 1).
    pub fn batch(&self, wait: Duration, facts: WriterFacts) -> Result<Batch, GraphError> {
        self.open_batch(wait, facts, None)
    }

    /// An import batch: for the one module that reads whole documents in (interface 3, rule 6). Only the rules
    /// registered to run on an import run in it; the times an import brings are kept and marked imported; every
    /// schema fault is listed in its report, and a faulted record or link is kept only when `keep_faulted` is true.
    pub fn import_batch(
        &self,
        wait: Duration,
        facts: WriterFacts,
        keep_faulted: bool,
    ) -> Result<Batch, GraphError> {
        self.open_batch(wait, facts, Some(Importing::keeping(keep_faulted)))
    }

    /// An import batch that keeps every record and link exactly as it is handed over, for a copy of another store:
    /// no default is filled in and no number widened, and what the schema faults is listed and kept. A type the
    /// schema does not declare has no place in the store, and is listed and not written.
    pub fn import_batch_as_held(
        &self,
        wait: Duration,
        facts: WriterFacts,
    ) -> Result<Batch, GraphError> {
        self.open_batch(wait, facts, Some(Importing::AsHeld))
    }

    fn open_batch(
        &self,
        wait: Duration,
        facts: WriterFacts,
        import: Option<Importing>,
    ) -> Result<Batch, GraphError> {
        self.seal();
        let guard = self.take_writer(wait)?;
        self.shared.batches_opened.fetch_add(1, Ordering::Relaxed);
        // The writer is held: no commit is under way, so a view behind the store is taken again from it.
        let base = self.catch_up();
        Ok(Batch::new(
            Arc::clone(&self.shared),
            base,
            facts,
            import,
            guard,
        ))
    }

    fn take_writer(&self, wait: Duration) -> Result<WriterGuard, GraphError> {
        let open = lock(&self.shared.writer_open);
        let (mut open, _) = self
            .shared
            .writer_closed
            .wait_timeout_while(open, wait, |open| *open)
            .unwrap_or_else(PoisonError::into_inner);
        if *open {
            return Err(self.shared.layout.refusal(Reason::Busy { waited: wait }));
        }
        *open = true;
        Ok(WriterGuard {
            shared: Arc::clone(&self.shared),
        })
    }

    // ---- putting the design together ------------------------------------------------------------------------

    fn registering<T>(
        &self,
        what: impl FnOnce() -> String,
        add: impl FnOnce(&mut Setup) -> T,
    ) -> Result<T, GraphError> {
        match lock(&self.shared.setup).as_mut() {
            Some(setup) => Ok(add(setup)),
            None => Err(self
                .shared
                .layout
                .refusal(Reason::RegisteredTooLate { what: what() })),
        }
    }

    /// Register a kind's rule, while the design is put together (interface 4). Refused after the seal.
    pub fn register_rule(&self, rule: Rule) -> Result<(), GraphError> {
        rule.check_scope(&self.shared.layout.settings)?;
        let name = rule.name.clone();
        self.registering(
            || format!("the rule `{name}`"),
            |setup| setup.rules.push(rule),
        )
    }

    /// Register an in-step consumer (`views`): told of every commit before the new view is handed out (interface
    /// 5). Answers the id its state is attached under.
    pub fn register_in_step(
        &self,
        consumer: Arc<dyn InStepConsumer>,
    ) -> Result<ConsumerId, GraphError> {
        let name = consumer.name().to_string();
        self.registering(
            || format!("the consumer `{name}`"),
            |setup| {
                setup.in_step.push(consumer);
                ConsumerId(setup.in_step.len() - 1)
            },
        )
    }

    /// Register a follow-behind consumer (`search`) by its name, with the bell rung after each commit (choice G6).
    /// The lists of changes are kept until it confirms them, across opens: its confirmations are kept in `meta`.
    pub fn register_follower(&self, name: &str, bell: Bell) -> Result<FollowerId, GraphError> {
        self.registering(
            || format!("the follower `{name}`"),
            |setup| {
                setup.bells.push(bell);
                let mut names = lock(&self.shared.follower_names);
                names.push(name.to_string());
                FollowerId(names.len() - 1)
            },
        )
    }

    /// Seal what was registered: the rule set and the consumers are fixed from now on. Asking for a view or a batch
    /// seals them too. Sealing again does nothing.
    // The rule set is fixed here, or at the first view or batch asked for, whichever comes first: a view handed out
    // must have a place for each in-step consumer's state (interface 4, rule 1).
    pub fn seal(&self) {
        let Some(setup) = lock(&self.shared.setup).take() else {
            return;
        };
        let _ = self.shared.rules.set(RuleSet::new(setup.rules));
        let _ = self.shared.sealed.set(Sealed {
            in_step: setup.in_step,
            bells: setup.bells,
        });
        // The current view gets a place for each in-step consumer's state.
        let mut current = lock(&self.shared.current);
        let store_view = current.inner.store.clone();
        *current = View::new(Arc::new(ViewInner::new(
            store_view,
            self.shared.consumers(),
            Arc::clone(&self.shared.rules),
            self.shared.layout,
        )));
    }

    /// The registered rules, once sealed, with how many times each has run.
    pub fn rules(&self) -> Option<&RuleSet> {
        self.shared.rules.get()
    }

    /// Set the clock stamps are read from. For tests: a reading cannot hold the wall clock.
    pub fn set_clock(&self, clock: Clock) {
        *self
            .shared
            .clock
            .write()
            .unwrap_or_else(PoisonError::into_inner) = clock;
    }

    // ---- lists of changes, for a follow-behind consumer -----------------------------------------------------

    /// The lists of changes after commit number `after`, through the last commit: [`View::lists_after`] on a view
    /// of the last commit.
    pub fn lists_after(&self, after: CommitNumber) -> Result<ListsAfter, GraphError> {
        self.view().lists_after(after)
    }

    /// A follow-behind consumer has taken in every list through `through`. Written into `meta` with the next
    /// commit; the lists every known consumer has confirmed are deleted then.
    pub fn confirm(&self, follower: FollowerId, through: CommitNumber) {
        let Some(name) = lock(&self.shared.follower_names).get(follower.0).cloned() else {
            return;
        };
        let mut confirmed = lock(&self.shared.confirmed);
        let entry = confirmed.entry(name).or_insert(0);
        *entry = (*entry).max(through.get());
    }

    // ---- measurement and closing ----------------------------------------------------------------------------

    /// What the store reports of itself: views held, and values copied out (for the checks counted at the store).
    pub fn store_stats(&self) -> StoreStats {
        self.shared.store.stats()
    }

    /// The number of the design's last commit, as its store holds it: what a check reads to show that a call
    /// changed nothing.
    pub fn commit_number(&self) -> CommitNumber {
        CommitNumber::from(self.shared.store.last_commit_number())
    }

    /// How many batches, ordinary and import, have been opened on this design since it was opened: for the check
    /// that a write is refused before its batch is opened.
    pub fn batches_opened(&self) -> u64 {
        self.shared.batches_opened.load(Ordering::Relaxed)
    }

    /// Copy the design's store, while the design stays open, into `into`, an empty or absent folder: `store`'s "copy
    /// while open" (interface 1). A whole store as of one commit, whose number is answered: a commit waits for the
    /// copy, and a read does not. The text index is not in the copy, and is built again when the copy is opened.
    pub fn copy_while_open(&self, into: &Path) -> Result<CommitNumber, GraphError> {
        self.shared
            .store
            .copy_while_open(into)
            .map(CommitNumber::from)
            .map_err(GraphError::storage)
    }

    /// Close the design and hand its store back, to close it or open it again. Refused (the design is handed back)
    /// while another handle on it or an open batch holds it.
    ///
    /// What is handed back is `store::Store`, the store a design is opened on outside a test. A design opened on
    /// another form of a store (a test's stand-in) has none to hand back, and is handed back itself.
    pub fn into_store(self) -> Result<Store, Design> {
        // The design holds its store behind the trait, so it asks whether that store is `store::Store` before it
        // takes itself apart.
        let behind: Arc<dyn Any + Send + Sync> = self.shared.store.clone();
        let Ok(real) = behind.downcast::<Store>() else {
            return Err(self);
        };
        let shared = match Arc::try_unwrap(self.shared) {
            Ok(shared) => shared,
            Err(shared) => return Err(Design { shared }),
        };
        // The design's own hold on the store is let go, and `real` is then the only one: nothing else is ever
        // handed the store. Were it not, the design would be put back as it was and handed back.
        drop(shared.store);
        match Arc::try_unwrap(real) {
            Ok(store) => Ok(store),
            Err(real) => Err(Design {
                shared: Arc::new(Shared {
                    store: real,
                    ..shared
                }),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_settings::settings;
    use crate::{Expect, Reader, Versions, props};

    fn store_with_meta(schema_version: u32) -> Store {
        let store = Store::open(&Place::Memory, &layout::key_spaces(), OpenMode::MakeNew).unwrap();
        let meta = Meta {
            id: "00000000000000ee".into(),
            name: "written elsewhere".into(),
            schema_version: Some(schema_version),
            made_under: None,
            schema_files: BTreeMap::new(),
            followers: BTreeMap::new(),
            lists_kept_after: 0,
            newest_time: None,
            made: BTreeMap::new(),
            runs: BTreeMap::new(),
        };
        let mut first = store::Batch::new();
        first.put(Space::Meta.name(), META_KEY, meta.encode().unwrap());
        store.commit(first).unwrap();
        store
    }

    #[test]
    fn a_store_made_under_a_version_not_known_is_refused_whether_newer_or_not() {
        let settings = crate::Settings {
            versions: Versions::OneNumber {
                writes: 3,
                known: &[1, 3],
            },
            ..settings()
        };
        for version in [0, 2, 4] {
            let refused = Design::from_store(settings, store_with_meta(version), None).unwrap_err();
            let reason = Reason::VersionNotKnown {
                found: version,
                known: vec![1, 3],
            };
            assert_eq!(refused.reason(), Some(&reason));
        }
        let known = Design::from_store(settings, store_with_meta(1), None).unwrap();
        assert_eq!(known.made_under(), Some(1));
    }

    /// A store's one version moves only when its owner says so, and a commit is not that.
    #[test]
    fn a_commit_leaves_the_version_a_design_is_written_under_as_it_was() {
        let settings = crate::Settings {
            versions: Versions::OneNumber {
                writes: 1,
                known: &[0, 1],
            },
            ..settings()
        };
        let store = store_with_meta(0);
        let stored = |design: &Design| {
            let bytes = design
                .shared
                .store
                .view()
                .unwrap()
                .get(Space::Meta.name(), META_KEY)
                .unwrap()
                .expect("the design's own record");
            Meta::decode(&bytes).unwrap()
        };
        let older = Design::from_store(settings, store, None).unwrap();
        let mut b = older
            .batch(Duration::from_secs(1), WriterFacts::nobody("a test"))
            .unwrap();
        b.put_record(
            "Recipe",
            "rec:a",
            props! {"name" => "A", "statement" => "A."},
            Expect::New,
        )
        .unwrap();
        b.commit().unwrap();
        assert_eq!(older.made_under(), Some(0));
        let after = stored(&older);
        assert_eq!(after.schema_version, Some(0));
        assert!(
            after.newest_time.is_some(),
            "the commit wrote the store's own record"
        );
    }

    /// `meta` as a program wrote it that kept no later time: no newest time.
    #[derive(Serialize)]
    struct MetaBefore {
        id: String,
        name: String,
        schema_version: u32,
        followers: BTreeMap<String, u64>,
        lists_kept_after: u64,
    }

    #[test]
    fn a_design_stored_before_the_two_newer_times_reads_with_neither_and_takes_them_from_its_next_writes()
     {
        let settings = settings();
        let layout = Layout::standard(settings);
        let store = Store::open(&Place::Memory, &layout::key_spaces(), OpenMode::MakeNew).unwrap();
        let meta = MetaBefore {
            id: "00000000000000ee".into(),
            name: "written before".into(),
            schema_version: 1,
            followers: BTreeMap::new(),
            lists_kept_after: 0,
        };
        // A record as it was stored then: the flags hold neither newer bit, and the two older times follow.
        let (created, changed) = ("2026-12-01T09:00:00.000000Z", "2026-12-02T09:00:00.000000Z");
        let before = crate::Stamps {
            created: Some(created.into()),
            changed: Some(changed.into()),
            words: None,
            answered: None,
            origin: crate::StampOrigin::Written,
        };
        let properties = props! {"name" => "A", "statement" => "A holds.", "status" => "proposed", "priority" => "medium"};
        let value =
            crate::stamps::encode_record(&before, &properties, &crate::LastWriter::unknown())
                .unwrap();
        assert_eq!(value[0], 0b110, "one byte of flags, with neither newer bit");
        let code = layout.record_code("Recipe").unwrap();
        let mut first = store::Batch::new();
        first.put(
            Space::Meta.name(),
            META_KEY,
            rmp_serde::to_vec_named(&meta).unwrap(),
        );
        first.put(
            Space::Records.name(),
            layout.record_key(code, "rec:a"),
            value,
        );
        first.put(
            Space::IdTypes.name(),
            layout.id_types_key("rec:a", code),
            Vec::new(),
        );
        store.commit(first).unwrap();

        let design = Design::from_store(settings, store, None).unwrap();
        assert_eq!(lock(&design.shared.meta).newest_time, None);
        let stamps = |design: &Design| design.view().stamps("Recipe", "rec:a").unwrap().unwrap();
        assert_eq!(stamps(&design), before);
        assert_eq!(
            design
                .view()
                .record("Recipe", "rec:a")
                .unwrap()
                .unwrap()
                .properties,
            properties
        );

        // A write that changes its status only leaves it with no words time, as it leaves one alone.
        let batch = |design: &Design| {
            design
                .batch(Duration::from_secs(1), WriterFacts::nobody("a test"))
                .unwrap()
        };
        let mut b = batch(&design);
        b.change_record("Recipe", "rec:a", props! {"status" => "accepted"}, &[])
            .unwrap();
        b.commit().unwrap();
        let after_status = stamps(&design);
        assert_eq!(
            (
                &after_status.created,
                &after_status.words,
                &after_status.answered
            ),
            (&before.created, &None, &None)
        );
        assert_eq!(lock(&design.shared.meta).newest_time, None);

        // A write that changes its words gives it one, and `meta` holds it from that commit on.
        let mut b = batch(&design);
        b.change_record(
            "Recipe",
            "rec:a",
            props! {"statement" => "A holds, always."},
            &[],
        )
        .unwrap();
        b.commit().unwrap();
        let after_words = stamps(&design);
        assert!(after_words.words.is_some());
        assert_eq!(lock(&design.shared.meta).newest_time, after_words.words);
    }

    #[test]
    fn ids_whose_hashes_collide_are_kept_apart_through_every_ask() {
        let design = Design::in_memory_with_hasher(settings(), |_| [7; 8]);
        let mut b = design
            .batch(Duration::from_secs(1), WriterFacts::nobody("a test"))
            .unwrap();
        for id in ["x", "xy", "y", "x\u{1}"] {
            b.put_record(
                "Recipe",
                id,
                props! {"name" => id, "statement" => "S."},
                Expect::New,
            )
            .unwrap();
        }
        b.put_record(
            "Bench",
            "x",
            props! {"name" => "bench x", "description" => "D."},
            Expect::New,
        )
        .unwrap();
        b.put_link("NEEDS", "Bench", "x", "Recipe", "xy", props! {})
            .unwrap();
        b.put_link("NEEDS", "Recipe", "xy", "Recipe", "y", props! {})
            .unwrap();
        b.put_link("NEEDS", "Recipe", "y", "Bench", "x", props! {})
            .unwrap();
        b.commit().unwrap();

        let view = design.view();
        let links = |id: &str, out: bool| -> Vec<String> {
            let stream = if out {
                view.links_out(id, None)
            } else {
                view.links_in(id, None)
            };
            stream
                .unwrap()
                .map(|l| {
                    let l = l.unwrap();
                    format!("{}>{}", l.from, l.to)
                })
                .collect()
        };
        assert_eq!(links("x", true), ["x>xy"]);
        assert_eq!(links("x", false), ["y>x"]);
        assert_eq!(links("xy", true), ["xy>y"]);
        assert!(links("x\u{1}", true).is_empty());
        assert_eq!(view.count_records(Some("Recipe")).unwrap(), 4);
        let crate::ById::Several(types) = view.record_by_id("x").unwrap() else {
            panic!("two records have the id x")
        };
        assert_eq!(types, ["Bench", "Recipe"]);
        assert_eq!(
            view.record("Recipe", "xy").unwrap().unwrap().properties["name"],
            "xy".into()
        );
        assert!(matches!(
            view.record_by_id("x\u{1}").unwrap(),
            crate::ById::One(r) if r.id == "x\u{1}"
        ));

        let mut b = design
            .batch(Duration::from_secs(1), WriterFacts::nobody("a test"))
            .unwrap();
        assert!(b.delete_record("Recipe", "xy").unwrap());
        b.commit().unwrap();
        let view = design.view();
        assert!(view.record("Recipe", "xy").unwrap().is_none());
        assert!(view.record("Recipe", "x").unwrap().is_some());
        assert!(view.links_out("x", None).unwrap().next().is_none());
        assert_eq!(view.links_in("x", None).unwrap().count(), 1, "y -> x stays");
    }
}
