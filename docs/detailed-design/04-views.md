# Detailed design 4: `views`

How `views` keeps [interface 14](../interfaces/14-derived-results.md) (derived results), as a consumer in step by
[interface 5](../interfaces/05-list-of-changes.md) (list of changes), on top of `graph`.

**Moved here from flo2-core on 2026-12-27.** The choices V1 to V6 are flo2-core's, agreed by its owner on 2026-12-05
in its [detailed design
4](https://github.com/flo2-connector/flo2-core/blob/9e2b5c1bbc82cdf490b8bd33628ee89a5b74f6418471814cdff3b893ce542c46/docs/detailed-design/04-views.md);
what each cost and was weighed against, and what was measured and when, is there. M1 to M3 were made for the move.

## 1. What `views` is for

The results worked out from a design's records and links that more than one module reads, kept as of one commit and
moved forward by each list of changes, so that no caller scans the design to find them. It writes nothing and holds
no rule about any one kind of record.

## 2. Its parts

| File | Holds |
|---|---|
| `lib.rs` | the public types; registering; the failures |
| `state.rs` | what `graph` attaches to a view: one slot per result, each empty or holding the result as of that view's commit; and moving every held slot forward by a list, or dropping it |
| `neighbours.rs` | a record's neighbours, read from the view (V2) |
| `counts.rs` | records per type and links per type |
| `discontinued.rs` | the withdrawn set: built, moved forward, and asked of one record |
| `network.rs` | the design network (V3), a network of any other definition, and whether a list leaves the kept one as it was |
| `centrality.rs` | the centrality measure (V5) |
| `chains.rs` | the ids chained to a record: built on the first ask for that record, and changed in place by each list |
| `stand_in.rs` | the stand-ins, with the `stand-in` feature only |

## 3. How each ask is carried out

### The state, and building a result

A slot starts empty. The first ask on a view builds the result from that view and fills the slot; later asks on the
same view read it. Two callers asking for the same empty slot: the first builds, the others wait (V4). A build that
is stopped or fails fills nothing, and the next ask builds again. The slot of the chained ids holds one result for
each record asked about.

**A commit does not wait for a build.** What a slot holds has a lock of its own, taken only to read it or to put it
there; the one caller that builds holds another. With one lock for both, a write to a large design waited up to 4
seconds while the measure was worked out, and every write behind it waited too. When a commit leaves the network as
it was, the new state shares the measure's slot, so a measure being worked out as the commit is made serves both.

A result with no definition has no slot that is ever filled: the ask fails before the state is read (M1).

### Moving forward at each commit

`graph` hands over the list, the view before, the view after and the state before. For each slot that holds a
result:

| Result | How it is moved forward | What it costs the writer |
|---|---|---|
| Counts | each created entry adds one, each deleted one takes one away | one step per entry |
| The withdrawn set | each record named by an entry about the withdrawing type or link type is looked at again in the view after | a few reads per such entry |
| The design network | kept when the list leaves it as it was, dropped otherwise | one look per entry, no read |
| The centrality measure | kept or dropped with the network | none |
| The ids chained to a record | changed in place (below) | one look per entry; for a link made, the asks a build makes for each new id |

An empty slot stays empty. "Everything may have changed" empties every slot. A slot that cannot be moved forward
empties every slot, and the failure names the result; the commit stands. A consumer answers `graph` with a state or
a failure, not both, so one slot cannot be emptied alone.

### When the network is kept

The list leaves the network as it was unless it makes or deletes a record of the network, makes two records
neighbours, or parts two that were. That is worked out from the list and from what is kept, with no read:

| An entry | The network |
|---|---|
| A coupling link with an end that is no record of the network, or from a record to itself | kept |
| A coupling link made between two neighbours, or deleted between two that another still joins | kept; the count of links between them changes |
| A coupling link made between two that were not neighbours, or the last one between two neighbours deleted | dropped |
| A record made or deleted of a type left out, or one the review prefix leaves out | kept |
| Any other record of a member type made or deleted | dropped |
| Changed properties; a link of a type that does not couple | kept |

Each pair's links made and deleted are added up first, so one link taken away and another put between the same two
in one commit keeps the network. Beside the network stands a count, for each two neighbours that more than one link
joins, of how many do. Where the list cannot tell, the network is dropped: a slower answer is allowed, a stale one
is not. That is the case of one id under two member types.

### The ids chained to a record

The rows of the table are laid out from the record's end as stages: stage 0 is the record, and each further stage
the ids reached by crossing, backward, the last steps of some row. For each id the result holds at which stages it
is, as a count of the links that put it there; the ids each ask for links into it found; and whether a row starts
where it is.

It is built whole, one ask for the links of one type into one id, each made once. With rows like the four the tests
use, s ids one link from the record and c ids two links from it, that is 1 + 3s + 2c asks. Then each list changes
it:

| Entry | What it does |
|---|---|
| A link made, of a type of the table, into an id the result holds and has asked for that type | the id at its first end gains support at each stage the link leads to; where a stage is new to it, it is asked what a build asks |
| Such a link deleted | that support is taken away, with no read; an id whose support at a stage falls to nothing leaves it, and so does what hung on it |
| The end's own record deleted, or no longer holding the value | the result is let go, and built again on the first ask after it holds the value once more |
| Anything else | one look, and nothing more |

A result an entry changes is copied once in that commit, so the view of the commit before still answers as it did.
An entry that does not agree with what is held fails the moving forward.

### The centrality measure

Betweenness centrality over the network, undirected and normalised, exact. The numbers are reflow2 0.105.0's to the
last bit, which a test holds against that way of working it out. What was changed is how long it takes:

- a record's neighbours are kept as sets of 64 places, and so is what a walk has reached;
- a record with one neighbour, and one with the same neighbours as the record before it, needs no walk of its own;
- a network of 512 records or more is worked out on the caller's thread and up to three more, which end with it. The
  sums are added in the order of the records whatever the threads do, so the numbers are the same on any count of
  threads.

The caller's thread asks between records whether the reader is stopped, and ends them all.

### The stand-ins

`StandInKept` is put over any reader and builds with the functions `Views` builds with, on the first ask, and holds
what it built. `StandInResults` makes one over the view at each ask. So a module is tested on its own definitions,
with nothing real below it.

## 4. Choices

| # | Choice | Decided | Why |
|---|---|---|---|
| V1 | Where the definition of a result comes from | handed in by the program, as data | `views` uses `graph` alone, so it can check no type's name, and holds no rule |
| V2 | A record's neighbours | read from the view's keys on each ask, with no copy in memory | a record's links are one short scan of keys; a copy of every link would be held for every open design |
| V3 | Whether the network is kept | it is | one definition of what makes up the network, in one place, for every reader of it |
| V4 | Two callers asking at once | the first builds and the rest wait | the measure is costly, and twice at once costs most when the load is highest |
| V5 | The measure | exact, dropped when the network changes | callers compare its numbers; it cannot be moved forward cheaply |
| V6 | Which results there are | counts, the withdrawn set, the network, the measure, and since 2026-12-17 the chained ids; neighbours keep no state | what readers were found to scan for |
| M1 | A program that needs only some of the results | each definition may be left out; the ask then fails by name | a program with no such type would have had to hand in a made-up one. Answered "none", a definition left out by mistake would read as a true answer |
| M2 | The words of a failed build | `graph`'s failure is carried unchanged | its reason and the program's own words for it come through, and `views` needs no setting for words |
| M3 | Whether the measure is behind a build switch | no | it uses no other crate, and costs nothing when it is not asked for |

## 5. Failures

As in section 4 of interface 14. A failure of `graph` is never turned into a result, and a build that failed holds
nothing.

## 6. Threads, memory and disk

- **Threads:** none that last. A build runs on the caller's thread; moving forward runs on the writer's, inside the
  commit; the measure of a large network takes up to three more, which end with it.
- **Waiting:** a caller waits only for another's build of the same result on the same view. A commit waits for none.
- **Memory:** a filled slot is held as long as some view holding it is. Counts are a few numbers per type, the
  withdrawn set a set of ids, the network its records and links, the measure one number per record, and the ids
  chained to a record each link of its chains once. While measures are worked out, the walks kept for later records
  take at most 40 MiB in the whole process, however many designs' are worked out at once; where there is no room a
  walk is made again.
- **Disk:** none. After a restart every slot starts empty.

## 7. Where it comes from

flo2-core's `views`, whose meaning is reflow2 0.105.0's: the withdrawn set (`detect.rs`), the network
(`structure.rs`), the order of a record's neighbours (`search.rs`) and the measure (`graphalg/betweenness.rs`). Not
reflow2's: that a result is kept across a commit and moved forward. There, any write drops them all.

## 8. Tests

They run on `graph`'s stand-in design with nothing real below (`<check>::in_memory`), and with the feature `rocksdb`
on an open design over RocksDB too (`<check>::on_rocksdb`). The types are those of a kitchen, `tests/kitchen.yaml`.

| Where | What it shows |
|---|---|
| `tests/derived_results.rs` | counts, network and measure: each view answers as of its commit; asked twice, built once; two callers, one build; stopped, nothing filled; a hand-made network by hand; what is not defined says so |
| `tests/list_of_changes.rs` | after any sequence of random commits, each result kept equals the one built fresh, the measure bit for bit, and the network is kept exactly when nothing of it changed |
| `tests/a_design_that_fails.rs` | a read that fails at a commit or an ask, for each result; a commit with no list; a view with no place for the state |
| `tests/the_real_design.rs` | the stand-in design and the real one in memory: the same writes, the same answers, as many builds |
| `tests/write_time.rs` | a write's time does not grow with the size of the design. A timing: run by hand, in release |
| the unit tests in `src/` | each result built and moved forward on the stand-in reader by lists written by hand and at random; the measure against reflow2's own way; the stand-ins against `Views` |

What holds these results to reflow2's answers on real schemas is flo2-core's, and stays there.
