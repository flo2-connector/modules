//! `views`: results worked out from the records and links, kept, and moved forward by each commit's list of changes.
//!
//! It keeps [interface 14](../../../docs/interfaces/14-derived-results.md); how is in
//! [detailed design 4](../../../docs/detailed-design/04-views.md). A result is built the first time it is asked for on a
//! view, and from then on each commit moves it forward, or drops it to be built again on the next ask:
//!
//! - **a count** (records of one type, links of one type): `counts.rs`;
//! - **the withdrawn set**, the records some other record takes out of force: `discontinued.rs`;
//! - **the design network**, records joined by links that couple them, and **the centrality measure** over it:
//!   `network.rs` and `centrality.rs`;
//! - **the ids chained to a record**, every id from which a chain of links leads to it: `chains.rs`.
//!
//! A record's **neighbours** are read on each ask and not kept: `neighbours.rs`.
//!
//! `views` names no type. What the last three are made of is handed in by the program, as data ([`Definitions`]); one it
//! leaves out is not kept, and asking for it fails by name.
//!
//! A module that reads the kept results of one view takes them as `&dyn` [`Kept`], which [`Views::of`] answers. One that
//! asks about whichever view it reads holds a [`Results`], which [`Views`] answers. With the `stand-in` feature
//! `stand_in` has something that answers each, for the tests of such a module.
//!
//! `views` names no open design and no read view of `graph`. It is registered with whatever tells it of each commit, a
//! [`TellsInStep`]; it reads through `graph`'s `Reader`; and its state is attached to a [`CommitView`], which only a view
//! of one commit is.
//!
//! ```
//! use graph::{Design, Expect, Schema, Settings, WriterFacts, props};
//! use std::{sync::LazyLock, time::Duration};
//! use views::{Count, Definitions, Views};
//!
//! static KITCHEN: LazyLock<Schema> = LazyLock::new(|| {
//!     let file = "schema: { name: k, version: 1, node_types: { Recipe: { properties: { name: { type: string } } } } }";
//!     Schema::read(&[("kitchen.yaml", file)], &schema::Settings::default()).unwrap()
//! });
//! let design = Design::in_memory(Settings::new(&KITCHEN), "0123456789abcdef", "a kitchen").unwrap();
//! let views = Views::register(&design, Definitions::default()).unwrap();
//! assert_eq!(views.count(&design.view(), Count::Records("Recipe")), Ok(0));
//!
//! let mut batch = design.batch(Duration::from_secs(1), WriterFacts::nobody("a test")).unwrap();
//! batch.put_record("Recipe", "recipe:soup", props! {"name" => "Soup"}, Expect::New).unwrap();
//! batch.commit().unwrap();
//! assert_eq!(views.count(&design.view(), Count::Records("Recipe")), Ok(1));
//! assert!(views.is_withdrawn(&design.view(), "recipe:soup").is_err(), "nobody said what withdraws a record");
//! ```

// Provenance: flo2-core's `views`, which has its meaning from reflow2 0.105.0 (crates/reflow2-core/src/detect.rs,
// structure.rs, search.rs and graphalg/). Each file says what it draws on.

mod centrality;
mod chains;
mod counts;
mod discontinued;
mod neighbours;
mod network;
/// Stand-ins for the kept results and for what answers them, for the tests of a module that reads through [`Kept`] or
/// holds a [`Results`]. Built only with the `stand-in` feature.
#[cfg(feature = "stand-in")]
pub mod stand_in;
mod state;

use std::any::Any;
use std::sync::Arc;

use graph::{CommitView, ConsumerId, GraphError, Reader, TellsInStep};

pub use centrality::Centrality;
pub use chains::{ChainedTo, Chains, MadeBy};
pub use counts::Count;
pub use discontinued::Withdrawn;
pub use neighbours::{Direction, Neighbour, neighbours};
pub use network::{Network, NetworkDefinition};
pub use state::Derived;
use state::{Builds, ViewsState};

/// What a program hands in once, when a design is put together (choice V1): what each result that hangs on the
/// program's own types is made of. One left out is not kept, and an ask for it is [`ViewsError::NotDefined`]. The plainest
/// (`Definitions::default()`) defines none: the counts are kept, and nothing else.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Definitions {
    /// What withdraws a record.
    pub withdrawn: Option<Withdrawn>,
    /// Which records and links make up the design network, and so what the centrality measure is over.
    pub network: Option<NetworkDefinition>,
    /// Which chains of links lead to a record, and which records they are followed to.
    pub chains: Option<Chains>,
}

/// The definition of `result`, or the failure that says there is none.
fn defined<T>(of: &Option<T>, result: Derived) -> Result<&T, ViewsError> {
    of.as_ref().ok_or(ViewsError::NotDefined { result })
}

/// The failures of an ask. An ask for a result `views` does not know cannot be written: each is asked for by its own
/// function.
#[derive(Debug, Clone, PartialEq)]
pub enum ViewsError {
    /// Reading the view failed, in an ask that keeps no result (a record's neighbours): the failure, unchanged, so
    /// that "stopped" still reads as stopped.
    Read(GraphError),
    /// A result could not be built from the view: which, and the failure met (storage failed, stopped). Its slot
    /// stays empty, and the next ask builds it again.
    NotBuilt {
        result: Derived,
        failure: GraphError,
    },
    /// The program handed in no definition of this result ([`Definitions`]). It is never answered as "none".
    NotDefined { result: Derived },
    /// A held result could not be moved forward at a commit: which, and why. The state is dropped and the commit
    /// stands (interface 5, rule 2).
    NotMovedForward { result: Derived, failure: String },
}

impl std::fmt::Display for ViewsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ViewsError::Read(failure) => write!(f, "reading the view failed: {failure}"),
            ViewsError::NotBuilt { result, failure } => {
                write!(f, "{result} could not be built from the view: {failure}")
            }
            ViewsError::NotDefined { result } => {
                write!(f, "{result} is not kept: the program does not define it")
            }
            ViewsError::NotMovedForward { result, failure } => {
                write!(f, "{result} could not be moved forward: {failure}")
            }
        }
    }
}

impl std::error::Error for ViewsError {}

impl From<GraphError> for ViewsError {
    fn from(e: GraphError) -> Self {
        ViewsError::Read(e)
    }
}

/// The consumer registered with an open design, holding the definitions it was handed. Cloned, it is the same
/// consumer: every copy reads the same results and counts the same builds.
#[derive(Debug, Clone)]
pub struct Views {
    definitions: Definitions,
    id: ConsumerId,
    builds: Arc<Builds>,
}

/// The consumer as `graph` holds it: moves each held result forward at every commit.
#[derive(Debug)]
struct Consumer {
    definitions: Definitions,
}

impl Views {
    /// Register with `design` as its in-step consumer (interface 5, section 3). Before the design is sealed.
    pub fn register(
        design: &dyn TellsInStep,
        definitions: Definitions,
    ) -> Result<Self, GraphError> {
        let consumer = Arc::new(Consumer {
            definitions: definitions.clone(),
        });
        let id = design.register_in_step(consumer)?;
        Ok(Self {
            definitions,
            id,
            builds: Arc::new(Builds::default()),
        })
    }

    /// What a user of `views` kept with `view` under `name` (interface 14, section 2), when it kept a `T` there:
    /// a result it worked out from this view and would otherwise work out again on every ask. Every copy of the
    /// view sees it, and so does every later view of the same commit. It is not moved forward: after any commit
    /// nothing is kept, and the user works its result out again from the new view.
    pub fn kept<T: Any + Send + Sync>(
        &self,
        view: &dyn CommitView,
        name: &'static str,
    ) -> Option<Arc<T>> {
        self.state(view).kept(name)
    }

    /// Keep `result` with `view` under `name`, for [`Views::kept`]. When two callers worked the result out at the
    /// same time, the first to keep it wins; both are answered with the one kept.
    pub fn keep<T: Any + Send + Sync>(
        &self,
        view: &dyn CommitView,
        name: &'static str,
        result: Arc<T>,
    ) -> Arc<T> {
        self.state(view).keep(name, result)
    }

    /// Whether the record `id` is withdrawn, as of `view`'s commit.
    pub fn is_withdrawn(&self, view: &dyn CommitView, id: &str) -> Result<bool, ViewsError> {
        let definition = defined(&self.definitions.withdrawn, Derived::Withdrawn)?;
        Ok(self
            .state(view)
            .withdrawn(view, definition, &self.builds)?
            .contains(id))
    }

    /// The ids chained to the record `end`, as of `view`'s commit: every id from which a chain of the table
    /// handed in leads to it, and its own id. Built on the first ask for that record, and from then on changed in
    /// place at each commit, until the record no longer holds the value the table names.
    pub fn chained_to(&self, view: &dyn CommitView, end: &str) -> Result<ChainedTo, ViewsError> {
        let definition = defined(&self.definitions.chains, Derived::ChainedTo)?;
        self.state(view)
            .chained_to(view, definition, end, &self.builds)
    }

    /// The state attached to `view`: the one there, or a new one with every slot empty.
    fn state(&self, view: &dyn CommitView) -> Arc<ViewsState> {
        let attached = match view.derived(self.id) {
            Some(state) => state,
            None => view.attach_derived(self.id, Arc::new(ViewsState::default())),
        };
        attached
            .downcast::<ViewsState>()
            .unwrap_or_else(|_| Arc::new(ViewsState::default()))
    }
}

/// The kept results of one design as of one commit, asked with no view argument: what a module that reads them is
/// handed, as `&dyn Kept`. [`Views::of`] answers one for a view, and each ask then answers what the ask of the same
/// name on [`Views`] answers for that view. A test hands in a stand-in instead (`stand_in::StandInKept`, with the
/// `stand-in` feature). It can be printed for a failure's words, so whatever holds one can be too.
pub trait Kept: std::fmt::Debug {
    /// Whether the record `id` is withdrawn.
    fn is_withdrawn(&self, id: &str) -> Result<bool, ViewsError>;

    /// How many records of one type, or links of one type.
    fn count(&self, which: Count<'_>) -> Result<u64, ViewsError>;

    /// The design network.
    fn network(&self) -> Result<Arc<Network>, ViewsError>;

    /// A network of another definition than the design network's, built on each ask and not kept
    /// ([`Network::build`] of the same view).
    fn network_by(&self, definition: &NetworkDefinition) -> Result<Network, ViewsError>;

    /// The centrality measure over the design network.
    fn centrality(&self) -> Result<Arc<Centrality>, ViewsError>;

    /// The ids chained to the record `end`: every id from which a chain of links leads to it, and its own id.
    fn chained_to(&self, end: &str) -> Result<ChainedTo, ViewsError>;

    /// What a user kept under `name`, whatever its type, or `None` ([`kept`] asks for one type).
    fn kept_any(&self, name: &'static str) -> Option<Arc<dyn Any + Send + Sync>>;

    /// Keep `result` under `name` unless something is kept there already; answers what is kept there now
    /// ([`keep`] keeps one type).
    fn keep_any(
        &self,
        name: &'static str,
        result: Arc<dyn Any + Send + Sync>,
    ) -> Arc<dyn Any + Send + Sync>;
}

/// What a user of `views` kept under `name` (interface 14, section 2), when it kept a `T` there: [`Views::kept`],
/// asked of a [`Kept`].
pub fn kept<T: Any + Send + Sync>(of: &dyn Kept, name: &'static str) -> Option<Arc<T>> {
    of.kept_any(name)?.downcast::<T>().ok()
}

/// Keep `result` under `name`: [`Views::keep`], asked of a [`Kept`]. Answers what is kept there now when it is a
/// `T`, and `result` itself when what was kept first is of another type.
pub fn keep<T: Any + Send + Sync>(of: &dyn Kept, name: &'static str, result: Arc<T>) -> Arc<T> {
    of.keep_any(name, Arc::clone(&result) as Arc<dyn Any + Send + Sync>)
        .downcast::<T>()
        .unwrap_or(result)
}

/// The kept results of one view of a design: [`Views`] together with the view each ask is about. It answers
/// [`Kept`] by asking `Views` with that view, so it builds, holds and moves forward nothing of its own.
#[derive(Debug, Clone, Copy)]
pub struct KeptOf<'a> {
    views: &'a Views,
    view: &'a dyn CommitView,
}

impl Views {
    /// The kept results of `view`, as a [`Kept`]: what a module that takes `&dyn Kept` is handed
    /// (`&views.of(&view)`).
    pub fn of<'a>(&'a self, view: &'a dyn CommitView) -> KeptOf<'a> {
        KeptOf { views: self, view }
    }
}

impl Kept for KeptOf<'_> {
    fn is_withdrawn(&self, id: &str) -> Result<bool, ViewsError> {
        self.views.is_withdrawn(self.view, id)
    }

    fn count(&self, which: Count<'_>) -> Result<u64, ViewsError> {
        self.views.count(self.view, which)
    }

    fn network(&self) -> Result<Arc<Network>, ViewsError> {
        self.views.network(self.view)
    }

    fn network_by(&self, definition: &NetworkDefinition) -> Result<Network, ViewsError> {
        Ok(Network::build(self.view, definition)?)
    }

    fn centrality(&self) -> Result<Arc<Centrality>, ViewsError> {
        self.views.centrality(self.view)
    }

    fn chained_to(&self, end: &str) -> Result<ChainedTo, ViewsError> {
        self.views.chained_to(self.view, end)
    }

    fn kept_any(&self, name: &'static str) -> Option<Arc<dyn Any + Send + Sync>> {
        self.views.state(self.view).kept_any(name)
    }

    fn keep_any(
        &self,
        name: &'static str,
        result: Arc<dyn Any + Send + Sync>,
    ) -> Arc<dyn Any + Send + Sync> {
        self.views.state(self.view).keep_any(name, result)
    }
}

/// The derived results of a design, for a module that holds them and asks about whichever view it reads: a text
/// search, say, that wants the counts of its newest view and a hit's neighbours in the view it was asked on. [`Views`]
/// answers it, and a test hands in a stand-in instead (`stand_in::StandInResults`, with the `stand-in` feature).
pub trait Results: Send + Sync {
    /// The kept results of `view`: [`Views::of`].
    fn kept_of<'a>(&'a self, view: &'a dyn CommitView) -> Box<dyn Kept + 'a>;

    /// The records linked to `id` as `reader` holds them, along `link_types` when they are given: [`neighbours`].
    fn neighbours(
        &self,
        reader: &dyn Reader,
        id: &str,
        link_types: Option<&[String]>,
    ) -> Result<Vec<Neighbour>, ViewsError>;
}

impl Results for Views {
    fn kept_of<'a>(&'a self, view: &'a dyn CommitView) -> Box<dyn Kept + 'a> {
        Box::new(self.of(view))
    }

    fn neighbours(
        &self,
        reader: &dyn Reader,
        id: &str,
        link_types: Option<&[String]>,
    ) -> Result<Vec<Neighbour>, ViewsError> {
        neighbours(reader, id, link_types)
    }
}

impl graph::InStepConsumer for Consumer {
    fn name(&self) -> &str {
        "views"
    }

    fn move_forward(
        &self,
        changes: &graph::Changes,
        _before: &dyn Reader,
        after: &dyn Reader,
        state: &graph::DerivedState,
    ) -> Result<graph::DerivedState, String> {
        let Some(before) = state.downcast_ref::<ViewsState>() else {
            return Err("the state attached is not views' own".into());
        };
        let moved = before
            .moved_forward(changes, after, &self.definitions)
            .map_err(|e| e.to_string())?;
        Ok(Arc::new(moved))
    }
}
