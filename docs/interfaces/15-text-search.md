# Interface 15: text search

It says what a module asks of `search`: full-text search over the prose of one design's records. It builds on
interfaces [3 (read view and write batch)](03-read-view-and-write-batch.md), [5 (list of
changes)](05-list-of-changes.md) and [14 (derived results)](14-derived-results.md). Interface 5 is how the text
index is kept current after a commit; this one is the other half, what is asked of it.

**Moved here from flo2-core on 2026-12-27.** Why each point is as it is, is in [flo2-core's own
text](https://github.com/flo2-connector/flo2-core/blob/9e2b5c1bbc82cdf490b8bd33628ee89a5b74f6418471814cdff3b893ce542c46/docs/interfaces/15-text-search.md);
the rules keep their numbers. Two things changed in the move, both in what a program hands in (section 2): the
record types are read from the design's schema and no longer handed in, and a program may keep the words of some
records out of the index.

## 1. The sides

| Side | Who | What it does at this boundary |
|---|---|---|
| Provides | `search` | keeps the text index of one design, and answers from it |
| Uses | the program that opens a design | attaches the index, once; waits for it before it takes the design apart |
| Uses | any module that searches | asks for hits as of the view it reads |
| Uses | a module about to write a record | asks which records read like it |

## 2. What crosses

### Asked once, when a design is put together

| Ask | Given | Answer |
|---|---|---|
| Attach | the open design, or anything else that tells its followers of its commits (`graph`'s `TellsFollowers`); the definitions; where the index is kept, in memory or in a folder of its own; the results of `views` (`views::Results`) | `Search`: the consumer that follows behind (interface 5, section 3) |

**The definitions**, for the life of the open design:

| Definition | What it says | Left as it is by default |
|---|---|---|
| `linked_types`, `linked_at_most` | the link types a hit's linked records are read along, and how many a hit carries at most | a hit has no linked records |
| `left_out` | a test of one record. The words of a record it says yes to are never in the index | every record's words are searched |

**A record left out is still counted.** It has a document with no words: no search finds it, it is not among the
records that read like a text, and the count an empty search compares (rule 6) is right. The test is asked each time
a record is taken in or the index built again, and is given the record alone. So it must answer from what the record
holds: one that comes to be left out loses its words with the write that made it so, and a test whose answer changes
with nothing written to the record is not asked again.

Two things a program that leaves records out has to know. The batch's own records of the ask below are weighed by
the words they are handed in with, so the program hands in none for one it leaves out. And a record that comes to be
left out is found by its old words no more from that write on, but the index's files hold them until Tantivy merges
the part they are in, as the store's own files hold a value replaced until it is compacted: the index's folder is
kept as closely as the store's.

**What is searched is not handed in.** Which record types there are, and which of their properties are full text, is
the design's schema's to say, and `search` reads both through `graph`.

### Asked by a module that searches

| Ask | Given | Answer |
|---|---|---|
| Search | a view of one commit; the words; a record type, or all; how many hits at most; a stop signal, if the call has one | the hits in order of score, and among equal scores in order of record id, then type: each with its record as the view holds it and its linked records; the ids the index named that the view does not hold (`stale`); the limit; how many documents were searched; and any rebuild |

### Asked by a module about to write

| Ask | Given | Answer |
|---|---|---|
| Records that read like this text | a view or a batch; the text; how many; when given a batch, the batch's own records with their words | the records of every type that read alike, in order of score, each marked as committed or the batch's; among equal scores the committed first, then by record id and type; and any rebuild |

The index holds committed records only. The batch's own are scored as if they were in it: their documents and words
are counted in the statistics, and each is weighed the same way. What to make of a score is the asker's.

This ask is a trait too, `ReadsAlike`, so a module that takes `&dyn ReadsAlike` runs on anything that answers it.

### Asked when a design is taken apart

| Ask | Answer |
|---|---|
| Has the index confirmed the last commit (`wait_confirmed`) | the commit number, once it has |
| Let go (`let_go`) | done: `search` no longer holds the design. Dropping `Search` does the same, on the thread that drops it |

### The stand-in

With the feature `stand-in`, which a module turns on for its tests alone. `StandInSearch` answers `ReadsAlike` with
no index: it reads the records of the types it was told through the reader it is asked with, and weighs them and the
batch's own by the same measure over the same words. Its scores are an index's but for the last digits, for texts of
40 words or fewer; an index keeps the length of a longer one rounded. It can be given a test of what is left out,
and told to fail, to report a rebuild, and to name a record the design does not hold, as an index does until it has
taken a delete in.

## 3. Rules that hold

1. **A search answers for the view it is asked on.** Asked on a view at commit number N, `search` first catches up
   to N, so the answer reflects every commit up to that view.
2. **A write does not wait for the index.** It is told after the commit, off the writer's path.
3. **What is searched is handed on by `graph`**: the record types and the full-text properties of each, from the
   design's schema.
4. **A hit's linked records come from `views`**, as of the same commit.
5. **After a stop without warning the index replays the lists it has not confirmed.** Nothing is built again for it,
   and nothing has to be written at close.
6. **An index that cannot be trusted is built again, and that is reported** beside the next answer, with why. It
   fails no write and refuses no ask.
7. **`search` knows one design.** Putting the hits of several in one list is a program's.
8. **Any words are a query.** They are read as plain words, with no query grammar. Words that hold no searchable
   word answer no hits.

## 4. Failures

| Failure | When | What it carries |
|---|---|---|
| Reading failed, or was stopped | any ask | `graph`'s failure, unchanged; `views`' for a hit's linked records and the counts |
| Held by another program | attaching, or taking a list in | the folder: another program is writing this index, and it is never taken from it |
| The index failed | an ask | what the index library said |
| Closed | an ask after the design was let go | nothing more |

An index built again is no failure. `Rebuilt` says why it was:

| Why | When |
|---|---|
| New | it held no commit this module made |
| Unreadable | it could not be opened, or its fields are not this module's; it was set aside |
| Another design, another format | its last commit says so |
| The full-text mark changed | a full-text property was added or dropped since |
| Unknown commit | the store does not know its commit number, as after the store was put back from an older copy |
| Lists not kept | a list it needed was no longer kept, or was "everything may have changed" |
| Counts differed | a search found nothing, and the index held another number of documents than the design holds records that belong in it |
| Failed to take in | taking a list in failed |

## 5. What a check of this interface shows

- A search on a view at commit N finds a record written in commit N, and neither finds nor names as stale one
  deleted in it, whether the worker has taken the list in or not.
- A stop between the commit and the index loses nothing, and the next search scans nothing.
- A write does not wait: writes are committed while the index is stopped at a gate with its writer open, and the
  next search waits for it and finds them. No clock decides it.
- Hits of equal score come in the same order from two indexes built from the same records in opposite orders, and a
  limit keeps the same ones.
- A search reads a hit's linked records with no link read of its own.
- Each reason of section 4 has the index built again, once, and says so once.
- A record left out is found by no word, whether it was taken in or read by a rebuild, and no count is off for it.
- An index whose fields have other names is set aside and built again, whatever format number it carries.
- The same words give the same records with the same scores as reflow2 0.105.0's index, on made-up records.
- Every ask runs on the stand-ins of `graph` and `views` with nothing real below `search`; and the stand-ins and the
  real two get the same answers, to the last bit of a score.

## 6. The names in the code

Every name `search` makes public. A check reads this section and the next, and fails when they and the code differ
(`checks/tests/public_names.rs`).

| What it belongs to | Names in `search` |
|---|---|
| Attaching, with the definitions and the place | `search::Search`, `search::Search::attach`, `search::Definitions`, `search::IndexPlace`, `search::IndexPlace::beside` |
| Search | `search::Search::search`, `search::Hit`, `search::SearchResult` |
| Records that read like this text, and the ask as a trait | `search::Search::read_alike`, `search::ReadsAlike`, `search::ReadAlike`, `search::Alike`, `search::BatchRecord` |
| Taking a design apart | `search::Search::wait_confirmed`, `search::Search::let_go` |
| The index was built again, and why | `search::Rebuilt`, `search::Why` |
| A failure | `search::SearchError` |
| The stand-in, with the feature `stand-in` | `search::stand_in::StandInSearch`, `search::stand_in::StandInSearch::over`, `search::stand_in::StandInSearch::with_alike`, `search::stand_in::StandInSearch::with_left_out`, `search::stand_in::StandInSearch::with_rebuilt`, `search::stand_in::StandInSearch::failing` |
| For a test: where the index stands, how often it was built and committed, and stopping it | `search::Search::rebuilds`, `search::Search::index_commits`, `search::Search::at`, `search::Search::hold`, `search::Search::gate`, `search::Search::at_the_gate` |

## 7. How each function is called

```text
search::IndexPlace::beside(store: &graph::Place) -> IndexPlace
search::ReadsAlike::read_alike(&self, reader: &dyn Reader, text: &str, how_many: usize, batch: &[BatchRecord]) -> Result<ReadAlike, SearchError>
search::Search::at(&self) -> Option<CommitNumber>
search::Search::at_the_gate(&self) -> usize
search::Search::attach(design: &(impl TellsFollowers + Clone + 'static), definitions: Definitions, place: &IndexPlace, views: impl views::Results + 'static) -> Result<Search, SearchError>
search::Search::gate(&self, closed: bool)
search::Search::hold(&self, held: bool)
search::Search::index_commits(&self) -> u64
search::Search::let_go(&self)
search::Search::read_alike<R: Reader + ?Sized>(&self, reader: &R, text: &str, how_many: usize, batch: &[BatchRecord]) -> Result<ReadAlike, SearchError>
search::Search::rebuilds(&self) -> u64
search::Search::search(&self, view: &dyn CommitView, words: &str, record_type: Option<&str>, limit: usize, stop: Option<&StopSignal>) -> Result<SearchResult, SearchError>
search::Search::wait_confirmed(&self) -> Result<CommitNumber, SearchError>
search::stand_in::StandInSearch::failing(self, message: &str) -> Self
search::stand_in::StandInSearch::over(record_types: &[String]) -> Self
search::stand_in::StandInSearch::with_alike(self, record_type: &str, id: &str, score: f32) -> Self
search::stand_in::StandInSearch::with_left_out(self, left_out: fn(&Record) -> bool) -> Self
search::stand_in::StandInSearch::with_rebuilt(self, rebuilt: Rebuilt) -> Self
```
