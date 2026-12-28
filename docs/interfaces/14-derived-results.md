# Interface 14: derived results

It says what a module asks of `views`: results worked out from the records and links of a design, and kept current.
It builds on interfaces [3 (read view and write batch)](03-read-view-and-write-batch.md) and [5 (list of
changes)](05-list-of-changes.md). Interface 5 is how `graph` keeps `views` current at a commit; this one is the
other half, how what is kept is read.

**Moved here from flo2-core on 2026-12-27.** Why each point is as it is, is in [flo2-core's own
text](https://github.com/flo2-connector/flo2-core/blob/9e2b5c1bbc82cdf490b8bd33628ee89a5b74f6418471814cdff3b893ce542c46/docs/interfaces/14-derived-results.md);
the rules keep their numbers. One thing changed in the move: a program may leave a definition out (section 2).

## 1. The sides

| Side | Who | What it does at this boundary |
|---|---|---|
| Provides | `views` | keeps the results, and answers for them |
| Uses | the program that opens a design | registers `views` with it, once, and hands in what its results are made of |
| Uses | any module that reads | asks for a result as of the view it reads, and scans for nothing `views` can answer |

## 2. What crosses

### Asked once, when a design is put together

| Ask | Given | Answer |
|---|---|---|
| Register | the open design, or anything else that tells of its commits in step (`graph`'s `TellsInStep`); the definitions | `Views`: the consumer in step (interface 5, section 3). A copy of it shares what it keeps |

**The definitions are data, and each may be left out.** `views` names no type; a program says what three of the
results are made of, for the life of the open design:

| Definition | What it says | Without it, not kept |
|---|---|---|
| `withdrawn` | what takes a record out of force: a record type, a property and the value that puts such a record in force, and the link type from it to what it withdraws | the withdrawn set |
| `network` | the record types that are members, the link types that couple two members, and the id prefix of the records left out whatever their type | the design network, the centrality measure |
| `chains` | a rule's name and version; the record type at whose records the chains end, and the property and value that say its result is held; and rows, each the steps of one chain in order toward that record, each step the link types that may be crossed at it | the ids chained to a record |

The plainest, `Definitions::default()`, leaves out all three: the counts are kept, and neighbours are read. An ask
for a result with no definition fails and says so. It is never answered "none".

### Asked by a module that reads

Every ask is given a view of one commit, `graph`'s `CommitView`: the state of `views` is attached to such a view,
and a batch cannot be handed in.

| Ask | Given | Answer |
|---|---|---|
| A record's neighbours | anything that reads; the record; the link types to follow, or all | the records linked to it: for each, the link with its type and properties, and its direction |
| A count | records of one type, or links of one type | a number |
| Whether a record is withdrawn | the record | yes or no |
| The design network | | its records in sorted id order, and which are neighbours; a link has no direction there, and two neighbours are neighbours once |
| The centrality measure | | one number per record of the network: its betweenness centrality |
| The ids chained to a record | the record | every id from which a chain of the table leads to it, and its own; with the rule's name and version, and the commit the answer is current at |
| A network of another definition | anything that reads; that definition | that network, built on the ask and not kept. It needs no definition handed in before |
| A result its user keeps with the view | a name; to keep one, the result | what is kept under that name on that view, or nothing. The first kept wins. `views` does not read it, and after a commit nothing is kept |

**The kept results of one view.** `Views::of` answers one thing for a view, and every ask above but neighbours is
made of it with no view named again. It is a trait, `Kept`, so a module that takes `&dyn Kept` runs on anything that
answers it.

**The results a module holds.** A module that asks about whichever view it reads holds a `Results`, a trait of two
asks: the kept results of a view, and a record's neighbours. `Views` answers it.

**Whether one record is withdrawn, with no set.** A definition of what withdraws a record can be asked of one
record, in anything that reads (`Withdrawn::is_withdrawn_in`), and of a record the caller has read itself
(`Withdrawn::withdraws`). It is for a reading that looks at a few records after a write.

### The stand-ins

With the feature `stand-in`, which a module turns on for its tests alone. Neither is told of commits, so nothing in
one is moved forward.

| Stand-in | Is | What it works out, and what it is told |
|---|---|---|
| `StandInKept` | a `Kept` over anything that reads | works out counts, and by the definitions it is given the network, the measure, the chained ids and what is withdrawn, with `views`' own functions, on the first ask. It can be told ids that are withdrawn, and a count to answer |
| `StandInResults` | a `Results` | a `StandInKept` over the view at each ask, and neighbours by `views`' own function. It can be given the program's definitions, and a count of records to answer |

Given no network and no table of chains, a stand-in fails those asks as `views` does. Told nothing of what is
withdrawn, it answers that nothing is.

## 3. Rules that hold

1. **An answer is as of the view's commit number.** Records, links and results read through one view are all as of
   one commit.
2. **Inside a batch, a result is as of the last commit.** It does not see the batch's own writes.
3. **A result that has never been asked for costs nothing.** It is built from a view the first time it is asked for,
   and opening a design scans nothing.
4. **A result never fails a write.** One that cannot be moved forward is dropped, reported in the commit's receipt,
   and built again the next time it is asked for.
5. **`views` writes nothing to the design.**
6. **`views` does not follow behind.** Every result is moved forward, or dropped, as a batch commits.
7. **A result is worked out from records and links alone.** `views` uses only `graph`, calls no rule of a program
   and reads no schema.
8. **A module that can read a result here does not scan for the same thing.**

## 4. Failures

| Failure | When | What it carries |
|---|---|---|
| Not defined | an ask for a result the program handed in no definition of | which result |
| Not built | an ask, when a read failed or the reader was stopped | which result, and `graph`'s own failure, unchanged: its reason and the program's words for it |
| Not moved forward | at a commit | which result, and why, as text. `graph` carries it in the receipt; no ask answers it |

## 5. What a check of this interface shows

- Of two views held at once, one from before a commit and one from after, each answers as of its own commit.
- A design never asked for a result scans nothing; one asked twice scans once.
- After any sequence of commits, each result kept equals the same result built fresh.
- A result made to fail fails the ask by name, fails no write, and is right on the next ask.
- What a program does not define fails by name, and the rest is kept as ever.
- Every ask runs on `graph`'s stand-ins, with nothing real below `views`; and the stand-in design and the real one
  get the same answers, with as many builds.
- The sources of `views` name no module but `graph`, and no type or word of a design.

## 6. The names in the code

Every name `views` makes public. A check reads this section and the next, and fails when they and the code differ
(`checks/tests/public_names.rs`).

| What it belongs to | Names in `views` |
|---|---|
| Registering, with the definitions | `views::Views`, `views::Views::register`, `views::Definitions` |
| A record's neighbours | `views::neighbours`, `views::Neighbour`, `views::Neighbour::link_type`, `views::Neighbour::other`, `views::Direction`, `views::Direction::word` |
| A count | `views::Views::count`, `views::Count` |
| What is withdrawn, and what withdraws a record | `views::Views::is_withdrawn`, `views::Withdrawn`, `views::Withdrawn::is_withdrawn_in`, `views::Withdrawn::withdraws` |
| The design network, and reading one | `views::Views::network`, `views::Network`, `views::Network::len`, `views::Network::is_empty`, `views::Network::ids`, `views::Network::id`, `views::Network::record_type`, `views::Network::index_of`, `views::Network::neighbours`, `views::Network::links`, `views::Network::link_count` |
| A network of another definition; asked through `Kept` as `network_by` | `views::Network::build`, `views::NetworkDefinition` |
| The centrality measure | `views::Views::centrality`, `views::Centrality`, `views::Centrality::of`, `views::Centrality::scores`, `views::Centrality::iter`, `views::Centrality::network` |
| The ids chained to a record | `views::Chains`, `views::Views::chained_to`, `views::ChainedTo`, `views::ChainedTo::contains`, `views::ChainedTo::count`, `views::ChainedTo::ids`, `views::ChainedTo::made_by`, `views::MadeBy` |
| A result its user keeps with the view | `views::Views::kept`, `views::Views::keep` |
| The kept results of one view: the asks as a trait, what answers them for a view, and a kept result of one type asked through it | `views::Kept`, `views::Views::of`, `views::KeptOf`, `views::kept`, `views::keep` |
| The results a module holds | `views::Results` |
| The stand-in for them, with the feature `stand-in` | `views::stand_in::StandInResults`, `views::stand_in::StandInResults::new`, `views::stand_in::StandInResults::with_records`, `views::stand_in::StandInResults::with_definitions` |
| The stand-in for the kept results, with the feature `stand-in` | `views::stand_in::StandInKept`, `views::stand_in::StandInKept::over`, `views::stand_in::StandInKept::with_chains`, `views::stand_in::StandInKept::with_network`, `views::stand_in::StandInKept::with_withdrawn`, `views::stand_in::StandInKept::with_withdrawn_by`, `views::stand_in::StandInKept::with_count` |
| A failure, and which result | `views::ViewsError`, `views::Derived`, `views::Derived::name` |
| For a test: how many times a result was built | `views::Views::builds` |

## 7. How each function is called

```text
views::Centrality::iter(&self) -> impl Iterator<Item = (&str, f64)> + '_
views::Centrality::network(&self) -> &Arc<Network>
views::Centrality::of(&self, id: &str) -> Option<f64>
views::Centrality::scores(&self) -> &[f64]
views::ChainedTo::contains(&self, id: &str) -> bool
views::ChainedTo::count(&self) -> usize
views::ChainedTo::ids(&self) -> impl Iterator<Item = &str> + '_
views::ChainedTo::made_by(&self) -> MadeBy
views::Derived::name(self) -> &'static str
views::Direction::word(self) -> &'static str
views::Kept::centrality(&self) -> Result<Arc<Centrality>, ViewsError>
views::Kept::chained_to(&self, end: &str) -> Result<ChainedTo, ViewsError>
views::Kept::count(&self, which: Count<'_>) -> Result<u64, ViewsError>
views::Kept::is_withdrawn(&self, id: &str) -> Result<bool, ViewsError>
views::Kept::keep_any(&self, name: &'static str, result: Arc<dyn Any + Send + Sync>) -> Arc<dyn Any + Send + Sync>
views::Kept::kept_any(&self, name: &'static str) -> Option<Arc<dyn Any + Send + Sync>>
views::Kept::network(&self) -> Result<Arc<Network>, ViewsError>
views::Kept::network_by(&self, definition: &NetworkDefinition) -> Result<Network, ViewsError>
views::Neighbour::link_type(&self) -> &str
views::Neighbour::other(&self) -> &str
views::Network::build(view: &dyn Reader, def: &NetworkDefinition) -> Result<Network, GraphError>
views::Network::id(&self, index: usize) -> &str
views::Network::ids(&self) -> &[String]
views::Network::index_of(&self, id: &str) -> Option<usize>
views::Network::is_empty(&self) -> bool
views::Network::len(&self) -> usize
views::Network::link_count(&self) -> usize
views::Network::links(&self) -> impl Iterator<Item = (usize, usize)> + '_
views::Network::neighbours(&self, index: usize) -> &[usize]
views::Network::record_type(&self, index: usize) -> &str
views::Results::kept_of<'a>(&'a self, view: &'a dyn CommitView) -> Box<dyn Kept + 'a>
views::Results::neighbours(&self, reader: &dyn Reader, id: &str, link_types: Option<&[String]>) -> Result<Vec<Neighbour>, ViewsError>
views::Views::builds(&self, result: Derived) -> u64
views::Views::centrality(&self, view: &dyn CommitView) -> Result<Arc<Centrality>, ViewsError>
views::Views::chained_to(&self, view: &dyn CommitView, end: &str) -> Result<ChainedTo, ViewsError>
views::Views::count(&self, view: &dyn CommitView, which: Count<'_>) -> Result<u64, ViewsError>
views::Views::is_withdrawn(&self, view: &dyn CommitView, id: &str) -> Result<bool, ViewsError>
views::Views::keep<T: Any + Send + Sync>(&self, view: &dyn CommitView, name: &'static str, result: Arc<T>) -> Arc<T>
views::Views::kept<T: Any + Send + Sync>(&self, view: &dyn CommitView, name: &'static str) -> Option<Arc<T>>
views::Views::network(&self, view: &dyn CommitView) -> Result<Arc<Network>, ViewsError>
views::Views::of<'a>(&'a self, view: &'a dyn CommitView) -> KeptOf<'a>
views::Views::register(design: &dyn TellsInStep, definitions: Definitions) -> Result<Self, GraphError>
views::Withdrawn::is_withdrawn_in(&self, view: &dyn Reader, id: &str) -> Result<bool, GraphError>
views::Withdrawn::withdraws(&self, by: &graph::Record) -> bool
views::keep<T: Any + Send + Sync>(of: &dyn Kept, name: &'static str, result: Arc<T>) -> Arc<T>
views::kept<T: Any + Send + Sync>(of: &dyn Kept, name: &'static str) -> Option<Arc<T>>
views::neighbours<R: Reader + ?Sized>(reader: &R, id: &str, link_types: Option<&[String]>) -> Result<Vec<Neighbour>, ViewsError>
views::stand_in::StandInKept::over(reader: &'a dyn Reader) -> Self
views::stand_in::StandInKept::with_chains(self, definition: Chains) -> Self
views::stand_in::StandInKept::with_count(self, which: Count<'_>, n: u64) -> Self
views::stand_in::StandInKept::with_network(self, definition: NetworkDefinition) -> Self
views::stand_in::StandInKept::with_withdrawn(self, ids: &[&str]) -> Self
views::stand_in::StandInKept::with_withdrawn_by(self, definition: Withdrawn) -> Self
views::stand_in::StandInResults::new() -> Self
views::stand_in::StandInResults::with_definitions(self, definitions: Definitions) -> Self
views::stand_in::StandInResults::with_records(self, record_type: &str, n: u64) -> Self
```
