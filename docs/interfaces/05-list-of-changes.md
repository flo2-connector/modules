# Interface 5: list of changes

It says what `graph` gives a **consumer** when a batch commits, and what a consumer gives back. A consumer keeps
something current that is worked out from the design: a derived result, or a text index. It builds on
[interface 3](03-read-view-and-write-batch.md).

**Moved here from flo2-core on 2026-12-27**, without a change. Why each point is as it is, is in
[flo2-core's own text](https://github.com/flo2-connector/flo2-core/blob/0420a62bbe1421840cb59ecd934cb82f6808470d775e9c409899506eb898431c/docs/interfaces/05-list-of-changes.md);
the rules keep their numbers.

## 1. The sides

| Side | Who | What it does at this boundary |
|---|---|---|
| Provides | `graph` | builds the list of what a batch changed, and tells each consumer |
| Uses | a consumer in step (`views`) | keeps its derived results current from each list |
| Uses | a consumer that follows behind (`search`) | keeps its index current from each list |

The writer is handed the list too, in its receipt. It is no consumer.

## 2. The list

One per commit: the commit number before and after, and the entries in the order the batch made them.

| Entry | What it carries |
|---|---|
| Record created, record deleted | its type and id |
| Record changed | its type and id, and the names of the properties that changed |
| Link created, link changed, link deleted | its type and both ends |

An entry says **which** record or link, not what it holds: a consumer is handed a view as it was before the commit and
one as it is after. Several writes to one record come out as one entry. A record created and deleted in the same batch
does not appear. A deleted record's links are listed before it.

## 3. Two kinds of consumer

| Kind | When it is told | What that buys |
|---|---|---|
| **In step** | before the new view is handed to anyone | records, links and derived results read through one view are all as of one commit |
| **Follows behind** | after the commit, off the writer's path | a write does not wait for it |

## 4. What happens at a commit

```mermaid
sequenceDiagram
  participant W as writer (a batch)
  participant G as graph
  participant S as store
  participant V as in step
  participant X as follows behind
  W->>G: commit
  G->>S: the writes and the list, as one batch
  S-->>G: new commit number
  G->>V: list, view before, view after, your state before
  V-->>G: your state after
  G->>G: swap in the new view with the new state
  G-->>W: receipt
  G-)X: a list is ready
  X-)G: caught up to this commit number
```

Whoever holds the old view keeps the old state. The next batch may open once the receipt is given.

## 5. What crosses

| From | To | What |
|---|---|---|
| `graph` | a consumer in step | every commit, in order: the list, or "everything may have changed" when it is over a limit or missing; both views; its own state as of the commit before |
| a consumer in step | `graph` | its new state, attached to the new view without `graph` knowing what is in it; or "I failed" |
| `graph` | a consumer that follows behind | its bell rung: a list is ready |
| a consumer that follows behind | `graph` | "caught up to commit number N"; the lists after N, in order, or "everything may have changed" if one is no longer kept |

**What a consumer asks is three traits**, so it names neither the open design nor a view of `graph`:

| Trait | Asked by | Its asks |
|---|---|---|
| `TellsInStep` | a consumer in step, once | register |
| `TellsFollowers` | one that follows behind | the design's id; register; the view of the last commit; "caught up to N" |
| `CommitView` | both | every read ask; a state attached to this view; the lists after N |

**`StandInDesign`** answers the first two in tests, with its reader as the third (interface 3, section 7). Beside its
batch it can be handed the whole design as it is to stand, and works the list out from what differs. A test can have a
read fail, or the ask for the lists; have lists no longer kept; have a commit hand on "everything may have changed"; and
open the design again; and it can stand for one made under an earlier version of the schema. It keeps every list until told to forget it, and does not catch a consumer that panics.

## 6. Rules that hold

1. **Lists arrive in commit order with none left out.**
2. **A derived result never fails a write.** The commit is on disk by then. A consumer that fails has its state dropped,
   the failure is in the receipt, and the state is built again when next asked for. One that panics has failed the same way.
3. **A consumer with no state is not called.** It builds its state the first time it is needed, so opening scans nothing.
4. **An in-step consumer reads the two views and returns.** It writes nothing and asks for no batch.
5. **A follow-behind consumer may be behind, and must not answer behind.** Asked on a view at commit N, it first catches
   up to N.
6. **A list is kept in the store until every follow-behind consumer has confirmed it**, and only where one is known. A
   confirmation is written with the next commit, so after a stop without warning a consumer may be handed a list it had
   confirmed.
7. **"Everything may have changed" always works.** A consumer given it builds again from a view.
8. **Derived results answer for committed state.** Read inside a batch, one is as of the last commit.

The limits: a list of more than 10,000 entries is kept as "everything may have changed", and at most 1,000 unconfirmed
lists are kept.

## 7. What a check of this interface shows

In `crates/graph/tests`, on `store`'s stand-in and on RocksDB, with toy consumers (`list_of_changes.rs`): that after any
sequence of batches each derived result equals the one built fresh; that a view taken before a commit still reads the old
one; that a consumer that fails or panics fails no write; that lists are replayed after a stop without warning; and that
every link ends at records and is found from both its ends after every commit. In `the_stand_in_design.rs`: that the
stand-in and the open design, given the same writes, tell their consumers the same.

## 8. The names in the code

| What it belongs to | Names in `graph` |
|---|---|
| One commit's list and its entries | `graph::ChangeList`, `graph::ChangeList::is_empty`, `graph::Change` |
| What a consumer is handed, and the size over which a list is handed on as "everything" | `graph::Changes`, `graph::Changes::after`, `graph::LIST_LIMIT` |
| A consumer in step: registering it, its state, its failure | `graph::InStepConsumer`, `graph::Design::register_in_step`, `graph::ConsumerId`, `graph::DerivedState`, `graph::View::attach_derived`, `graph::ConsumerFailure` |
| A consumer that follows behind: registering it with its bell, and "caught up to N" | `graph::Design::register_follower`, `graph::FollowerId`, `graph::Bell`, `graph::Design::confirm` |
| What a consumer asks, as traits | `graph::TellsInStep`, `graph::TellsFollowers`, `graph::CommitView` |
| The stand-in design | `graph::stand_in::StandInDesign`, `graph::stand_in::StandInDesign::new`, `graph::stand_in::StandInDesign::view`, `graph::stand_in::StandInDesign::import_batch`, `graph::stand_in::StandInDesign::import_batch_as_held`, `graph::stand_in::StandInDesign::batch`, `graph::stand_in::StandInDesign::commit`, `graph::stand_in::StandInDesign::commit_with_no_list`, `graph::stand_in::StandInDesign::fail`, `graph::stand_in::StandInDesign::fail_lists`, `graph::stand_in::StandInDesign::mend`, `graph::stand_in::StandInDesign::forget_lists_through`, `graph::stand_in::StandInDesign::confirmed`, `graph::stand_in::StandInDesign::counter`, `graph::stand_in::StandInDesign::reopened`, `graph::stand_in::StandInDesign::set_clock`, `graph::stand_in::StandInDesign::set_made_under`, `graph::stand_in::StandInDesign::made_under`, `graph::stand_in::StandInDesign::written_under` |
| The lists after commit number N, and how many are kept | `graph::Design::lists_after`, `graph::View::lists_after`, `graph::ListsAfter`, `graph::LISTS_KEPT` |

## 9. How each function is called

```text
graph::ChangeList::is_empty(&self) -> bool
graph::Changes::after(&self) -> CommitNumber
graph::CommitView::attach_derived(&self, consumer: ConsumerId, state: DerivedState) -> DerivedState
graph::CommitView::lists_after(&self, after: CommitNumber) -> Result<ListsAfter, GraphError>
graph::Design::confirm(&self, follower: FollowerId, through: CommitNumber)
graph::Design::lists_after(&self, after: CommitNumber) -> Result<ListsAfter, GraphError>
graph::Design::register_follower(&self, name: &str, bell: Bell) -> Result<FollowerId, GraphError>
graph::Design::register_in_step(&self, consumer: Arc<dyn InStepConsumer>) -> Result<ConsumerId, GraphError>
graph::InStepConsumer::move_forward(&self, changes: &Changes, before: &dyn Reader, after: &dyn Reader, state: &DerivedState) -> Result<DerivedState, String>
graph::InStepConsumer::name(&self) -> &str
graph::TellsFollowers::confirm(&self, follower: FollowerId, through: CommitNumber)
graph::TellsFollowers::design_id(&self) -> String
graph::TellsFollowers::newest(&self) -> Arc<dyn CommitView>
graph::TellsFollowers::register_follower(&self, name: &str, bell: Bell) -> Result<FollowerId, GraphError>
graph::TellsInStep::register_in_step(&self, consumer: Arc<dyn InStepConsumer>) -> Result<ConsumerId, GraphError>
graph::View::attach_derived(&self, consumer: ConsumerId, state: DerivedState) -> DerivedState
graph::View::lists_after(&self, after: CommitNumber) -> Result<crate::ListsAfter, GraphError>
graph::stand_in::StandInDesign::batch(&self, wait: Duration, facts: WriterFacts) -> Result<StandInBatch, GraphError>
graph::stand_in::StandInDesign::commit(&self, write: impl FnOnce(StandInReader) -> StandInReader) -> Receipt
graph::stand_in::StandInDesign::commit_with_no_list(&self, write: impl FnOnce(StandInReader) -> StandInReader) -> Receipt
graph::stand_in::StandInDesign::confirmed(&self, name: &str) -> Option<CommitNumber>
graph::stand_in::StandInDesign::counter(&self) -> ReadCounter
graph::stand_in::StandInDesign::fail(&self, read: ReadKind, type_name: Option<&str>, message: &str)
graph::stand_in::StandInDesign::fail_lists(&self, message: &str)
graph::stand_in::StandInDesign::forget_lists_through(&self, through: CommitNumber)
graph::stand_in::StandInDesign::import_batch(&self, wait: Duration, facts: WriterFacts, keep_faulted: bool) -> Result<StandInBatch, GraphError>
graph::stand_in::StandInDesign::import_batch_as_held(&self, wait: Duration, facts: WriterFacts) -> Result<StandInBatch, GraphError>
graph::stand_in::StandInDesign::made_under(&self) -> Option<u32>
graph::stand_in::StandInDesign::mend(&self)
graph::stand_in::StandInDesign::new(id: &str, holding: StandInReader) -> Self
graph::stand_in::StandInDesign::reopened(&self) -> Self
graph::stand_in::StandInDesign::set_clock(&self, clock: Clock)
graph::stand_in::StandInDesign::set_made_under(&self, version: u32)
graph::stand_in::StandInDesign::view(&self) -> Arc<StandInReader>
graph::stand_in::StandInDesign::written_under(&self) -> Option<u32>
```
