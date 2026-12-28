# Detailed design 5: `search`

How `search` keeps [interface 15](../interfaces/15-text-search.md) (text search), as the one consumer that follows
behind by [interface 5](../interfaces/05-list-of-changes.md) (list of changes), on top of `graph` and `views`.

**Moved here from flo2-core on 2026-12-27.** The choices T1 to T7 are flo2-core's, agreed by its owner on 2026-12-05
and 2026-12-07 in its [detailed design
5](https://github.com/flo2-connector/flo2-core/blob/9e2b5c1bbc82cdf490b8bd33628ee89a5b74f6418471814cdff3b893ce542c46/docs/detailed-design/05-search.md);
what each was weighed against, and what was measured and when, is there. M1 to M3 were made for the move.

## 1. What `search` is for

Full-text search over the prose of one design's records, ranked by BM25, in step with the design without its writer
waiting. It holds no rule about any one kind of record.

## 2. Its parts

| File | Holds |
|---|---|
| `lib.rs` | the public types; attaching; the failures |
| `index.rs` | one design's Tantivy index: the document, reading a query, committing with the commit number |
| `follow.rs` | taking lists in: the worker, catching up before an ask, confirming to `graph`; the words a record's document holds |
| `rebuild.rs` | building the index again from a view, and counting the records that belong in it |
| `hits.rs` | a search: hits in order of score, each with its record and its linked records |
| `near.rs` | weighing a text against the committed records with the batch's own counted |
| `stand_in.rs` | the stand-in, with the `stand-in` feature only |

## 3. How each ask is carried out

### Attaching, once

`search` opens the index at the place it is given, reads what its last commit carried, and registers with the design
as the consumer that follows behind, from that commit number. The design then holds for it every list after that
number. Opening reads no record: whether the index can be trusted is settled at the first list taken in or the first
ask.

### Taking a list in

The design rings a bell after each commit, which puts it on the worker's queue once, however many commits ring
before the worker gets there. The worker takes in every list that is ready:

1. It reads the newest view.
2. Each record a list names, of a type with full-text properties, has its document replaced from that view, or
   removed when the view no longer holds it. Links are passed over.
3. It commits the index once, carrying the view's commit number, the design's id, the full-text mark and the
   document format.
4. It confirms that number to `graph`, which may then drop the lists up to it.

It reads the newest view and not the view of each list, so the index never holds a record as it stood between two
lists. The index may then be ahead of an older view, which a search shows as `stale`.

### Catching up before an ask

Asked on a view at commit N with the index behind N, the caller's thread takes the ready lists in itself, under the
same lock as the worker, so the two never do it twice.

### Building again

When the index cannot be trusted, every record of every type with full-text properties is read through the newest
view, the index is cleared and written, and committed as in step 3. The record types are the schema's (M1), in order
of name. A rebuild that is stopped or fails keeps nothing, and the next ask builds it.

### Search

1. Catch up to the view's commit number.
2. Read the words with the analyzer the text field uses: split on what is no letter or digit, words over 40 bytes
   dropped, lower case. One term for each word, any of them enough to match.
3. Take the top hits up to the limit, of the type if one was given. When the hit at the limit is tied with one
   beyond it, more are collected until the tie is passed, so which tied hits are kept does not depend on the order
   documents were written in.
4. Read each hit's record through the view. One the view does not hold goes in `stale`.
5. Read each hit's linked records from `views`, along the link types handed in.

When nothing came back, the documents are counted against the records that belong in the index, whose counts `views`
keeps. If they differ, the index is built again and the words asked again.

### Records that read like this text

The text is weighed against the committed index with statistics that add the batch's records: how many documents,
how many words, and which words each holds. Tantivy offers a place for that (`Bm25StatisticsProvider`). Each of the
batch's records is weighed the same way. One that is committed already stands in the place of its committed
document.

### Letting go

`Search` holds the design until it is let go or dropped, and lets go on the thread that drops it. The worker may
hold the follower last. Without this it would close the design, and a store on disk with it, on a thread a program
that is ending does not wait for, and RocksDB aborts when it is closed under a process that is exiting.

## 4. Choices

| # | Choice | Decided | Why |
|---|---|---|---|
| T1 | Which library holds the index | Tantivy 0.27.0, that release exactly, with reflow2's document and analyzer | only the same library, analyzer and document give the same scores |
| T2 | Where the index is, and how it knows it matches the design | one index for each design, in a folder of its own beside the store, or in memory. Each commit carries the design's commit number, its id, the full-text mark and the document format. If all agree the lists after that number are replayed; anything else is a rebuild | `graph` keeps every list until the index confirms it, so the number is all the index needs. Each document holds the design's id and every search asks for it: it narrows nothing, and it is part of every score |
| T3 | When lists are taken in | by one worker thread for the process, all that are ready with one index commit; and by the caller before an ask, when the worker is behind | only before an ask, a design written and never searched would pile lists up; a thread for each design does not scale |
| T4 | The index's writer | open only while lists are taken in or the index built, with one indexing thread and 50 MB | the memory is held once and not for every open design |
| T5 | How a record not in the index is weighed | with the batch's records counted in the statistics | no text of a write that is refused is left behind, and the scores compare with the index's own |
| T6 | What a hit carries | its id, type and score, its record, and its linked records from `views` | whatever else is shown is a rule about one kind of record, and the program's |
| T7 | A search that finds nothing from an index that holds another number of documents than it should | built again and asked again, and reported | "nothing matched" is an answer a caller acts on |
| M1 | Where the record types come from | the design's schema, through `graph` | the full-text properties already did. Handed in, the list could leave a type out, and its records would be missing from every rebuild |
| M2 | Whether a program may keep words out | yes: a function of one record, or none. The record keeps an empty document | one program needs it, for text only its author may read. An empty document keeps the count of T7 right with nothing more to ask |
| M3 | The names of the index's fields, which the programs this module came from had chosen differently | flo2-core's | one side has to build its indexes again whichever is taken, and the first search does that by itself |

M2 is a plain function and not a closure, so two definitions can be compared, and so that it holds no state that
could change its answer behind the index's back.

## 5. Failures

As in section 4 of interface 15. A failure of the design or of `views` is carried unchanged. An index that fails to
take a list in is marked, and the next ask builds it again; a panic on the worker's thread is taken the same way,
and ends neither the worker nor the design.

## 6. Threads, memory and disk

- **Threads:** one worker for the process, started with the first design attached. Should it fail to start, each ask
  catches up by itself. A writer adds one indexing thread while it is open.
- **Waiting:** a writer never waits for the index. A search waits for its own catching up, and for another's on the
  same design.
- **Memory:** the writer's 50 MB while one is open; Tantivy's reader for each open design.
- **Disk:** one folder for each design. The largest real one measured took 4.3 MB.

**The index keeps no word's place in its text.** Only a search for a phrase reads that, and none is made. An index
that keeps them is opened as it is, and gives the same scores to the last bit; it goes on keeping them until it is
built again. Leaving them out took a commit on a made-up design of 9,506 records from 65.6 ms of processor time to
44.8.

**When segments merge is Tantivy's own rule, because the scores depend on it.** A deleted document counts in the
scores until its segment is merged. On the same made-up design a rule that merges less took 8.1 ms where this one
took 40.0, and gave other scores: in 500 of 1,118 asks the records named, or their order, differed. So an index
built again may order the same records otherwise than the one before it.

## 7. Where it comes from

flo2-core's `search`, which draws on reflow2 0.105.0: the document, the analyzer, the query and the reader that
reloads only on its own commits (`foundation/text.rs`), building again (`foundation/store/engine/fulltext.rs`), what
a search answers and the order of linked records (`search.rs`). Not reflow2's: following behind the writer by lists
of changes, and weighing a batch's records without writing them.

## 8. Tests

They run on `graph`'s stand-in design and `views`' stand-in results with nothing real below (`<check>::in_memory`),
and with the feature `rocksdb` on an open design over RocksDB too (`<check>::on_rocksdb`). The index is Tantivy's
own in both. The types are those of a kitchen, `tests/kitchen.yaml`.

| Where | What it shows |
|---|---|
| `tests/text_search.rs` | hits, their order, their records and linked records; ties in one order however the index was built; a write that does not wait; a batch's records weighed as once committed |
| `tests/list_of_changes.rs` | a record written or deleted in the last commit; replaying after a stop, and after a program is killed; an index or a store from an older copy; many lists, one index commit; an index short of a document |
| `tests/left_out.rs` | words kept out, taken in and built again; the plainest definitions |
| `tests/a_design_that_fails.rs` | lists, records and counts that cannot be read; a rebuild stopped; a take-in that panics; a design let go |
| `tests/one_writer.rs` | a design with nothing to take in holds no writer, and a writer runs one indexing thread. `tests/thread_count.rs` holds the way it counts them |
| `tests/like_reflow2.rs` | the same records and scores as reflow2's index, built in the test as reflow2 builds it |
| `tests/the_real_design.rs` | the stand-ins and the real two in memory: the same writes, the same answers to the last bit; and the stand-in for the index against an index |
| the unit tests in `src/` | the index itself, one that keeps words' places, one with other field names; each reading on the stand-in reader |

What holds the answers to reflow2's on real designs is flo2-core's, and stays there.
