# Detailed design 3: `graph`

How `graph` keeps [interface 3](../interfaces/03-read-view-and-write-batch.md) (read view and write batch),
[interface 4](../interfaces/04-a-kinds-rules.md) (a kind's rules) and
[interface 5](../interfaces/05-list-of-changes.md) (list of changes), on top of `store` and `schema`.

**Moved here from flo2-core on 2026-12-27.** The choices G1 to G8 are flo2-core's, agreed by its owner on 2026-12-05 in
its [detailed design 3](https://github.com/flo2-connector/flo2-core/blob/0420a62bbe1421840cb59ecd934cb82f6808470d775e9c409899506eb898431c/docs/detailed-design/03-graph.md);
what each cost and was weighed against is there. M1 to M7 were made for the move.

## 1. What `graph` is for

The records and links of one design, handed out as a read view or a write batch. It lays them out as keys in `store`,
checks every ordinary write against `schema`, runs the rules registered with it, writes the times on a record, keeps
paired properties and links in step, and on each commit builds the list of what changed and hands it on. It holds no rule
about any one kind of record, and names no type.

## 2. Its parts

| File | Holds |
|---|---|
| `lib.rs` | the public types, and the failures |
| `settings.rs` | what a program hands in |
| `refused.rs` | the reasons `graph` refuses for, and plain words for each |
| `layout.rs` | the key spaces, and how a record, a link, an index entry and a list become keys and values (G1) |
| `open.rs` | an open design: opening, the identity, the version check (G4), the current view, the one writer |
| `view.rs` | a read view: every read ask, the read counter, the stop signal |
| `beside.rs` | what a call puts beside a view or a batch |
| `held.rs` | a design's records and links held in memory for a reading of all of it, and the room all open designs share for that (section 6) |
| `batch.rs` | a write batch: the writes so far, marks, commit and discard |
| `writer.rs` | the write asks as traits |
| `rules.rs` | the registered rules, and running them, for a batch and its stand-in alike |
| `checks.rs` | the checks of every ordinary write that belong to no kind |
| `runs.rs` | the runs marked, and the count of what commits made |
| `stamps.rs`, `days.rs` | the times on a record, and writing a time out |
| `last_writer.rs` | who a record or a link was last written for (G9) |
| `changes.rs` | the list of changes, keeping it, and telling the consumers |
| `clean.rs` | hidden characters taken out of a text |
| `hash.rs` | a record's content hash (G8), and the 8-byte hash of an id (G1) |
| `stand_in.rs`, `stand_in/` | the stand-ins, with the `stand-in` feature only |

## 3. How each ask is carried out

### The key spaces (G1)

Every key looked up by a record's id begins with an 8-byte hash of the id, so that the store's filters work on it; the id
follows whole, so two ids with one hash are still two keys. A type's code is `schema`'s.

| Key space | Key | Value |
|---|---|---|
| `meta` | a fixed name | one map (below) |
| `records` | type code, id | the record's times and its properties (G2), then who wrote it last (G9) |
| `id_types` | id hash, id, type code | nothing |
| `links` | link type code, from id, a zero byte, to id | the link's properties, then who wrote it last (G9) |
| `links_out` | from id hash, from id, a zero byte, link type code, to id | nothing |
| `links_in` | to id hash, to id, a zero byte, link type code, from id | nothing |
| `index` | type code, property name, a zero byte, the value written so that order is kept, id | nothing |
| `changes` | commit number, 8 bytes, high byte first | the list of changes |

**What `meta` holds.** Always `id`, `name`, `followers` (each one's confirmed commit number) and `lists_kept_after`. Then
`schema_version`, one number, or `schema_files`, a version by file name: the one the program's settings ask for. And
`made_under`, `newest_time`, `made` and `runs`, each only once there is something in it. A name that is absent reads as nothing, so a
store written before a name was added opens, and a program that does not know a name passes over it.

### Opening (G4)

Open the store with the eight key spaces, or take one that is open. Read `meta` by its one key; a new store has its
identity written in a first commit of its own. Hold what it says of its version against the settings. Take a view of the
last commit. Nothing is scanned.

Under `EachFile` a commit writes the program's own files' versions when any differs, and keeps every other. Under
`OneNumber` no commit writes the number but that of a batch told a version (`write_under`): `schema_version` is then the
version it is written under, which every program looks at before it opens the store, and `made_under` the one it was made
under. Where the two are the same, `made_under` is taken out: the map is the one a store never told a version holds.

### Reading

Each ask is a few gets or one prefix scan. A view learns once, at its first read of a key space, whether the space holds
anything, one reader at a time, and does not ask the store about an empty one again: a design being filled by its first
import reads almost nothing.

### Putting or changing a record in an ordinary batch

The first step to refuse stops the write, and the batch is as it was before it.

1. The type must be known.
2. A property under a reserved name is refused.
3. A whole number given for a number is widened, where the settings say so and a number holds it exactly.
4. The schema's check: defaults filled in, the first refusal returned.
5. A property that names a record must name one the design holds.
6. The "before a record is put" rules, in order.
7. The record's value, its `id_types` key when new, and its `index` entries that moved.
8. Its paired links, put or deleted to match.
9. The "after a write" rules. What they write passes steps 1 to 8.

### Putting a link in an ordinary batch

The link type must be known; both ends must exist under the types named; then the schema's check, with both end types; a
property naming a record; a paired copy that disagrees; the "before a link is put" rules, for which the end records are
read only when a rule covers the type; the three keys; the "after" rules. A stored link holds no word of its ends' types.
A paired copy's far end has the type its sibling property names, else the first type that holds the id.

### An import batch

The same, with only the rules registered for imports, the times it brings, and every fault listed. As held, steps 3 and 4
leave the properties as they were handed over.

### Times (G2, and rule 9 of interface 3)

A record's value starts with one byte of flags, then each time present as its length in two bytes and its text, in the
order created, changed, words, answered; then the properties, as one MessagePack map with its names sorted. The flags say
which times follow, and whether the first two came with an import. A program that keeps no later time writes the same
bytes as one that never knew them. A time is UTC to the microsecond, 27 characters, so times compare as text.

An ordinary write that changes an imported record drops the creation time it came with: a time from a file is never
turned into one this store vouches for.

### Who wrote it last (G9, and rule 16 of interface 3)

After the properties, in a record's value as in a link's, stands one MessagePack list of three: who it was written for,
the agent acting for them, and whether a file said so. Nothing stands there when neither is known, so a value written for
nobody, and every value of a program that does not keep it, is byte for byte what it was before this was kept.

A reader of the properties stops at the end of their map, as one built before this does. So it costs a reading nothing,
and is read only when asked for: the value is then passed over to the end of the map. A write reads the one that stands
there only when it may have to leave it, which is when it changes no property and yet writes the value: an answer marked,
or a file's times.

### Commit

1. A batch that wrote nothing commits nothing, unless it was told a run ran or given a name.
2. The list is built from the writes.
3. One `store` batch: every key whose value differs, the list, and what changed in `meta`.
4. Each in-step consumer with a state is called.
5. The new view becomes the current one, in one swap (G5).
6. The writer's hold is let go of, and the receipt answered.
7. Each follower's bell is rung (G6).

A list is written under the number its commit will have. Confirmed lists are deleted in a later commit, by whole blocks
of 256^k numbers, since `store` deletes by prefix.

## 4. Choices

| # | Choice | Taken | Because |
|---|---|---|---|
| G1 | The key layout | a link's properties written once, the copies by its ends carrying keys only; keys looked up by id begin with a hash | a link is one value and not three, and a record with no links of a kind costs no disk read |
| G2 | Where a record's times are | at the front of its value | one get serves both, and the property map holds exactly what the caller wrote |
| G3 | Which records the writer is credited with | every one a write named, changed or not | a list of changes leaves out a write that changed nothing |
| G4 | A design written under another version | refused when the program cannot say it reads it whole; what that means is the program's setting | read under a version it was not written under, it could show less than is there |
| G5 | How the current view is swapped | a lock held only to copy a pointer | no reader waits on a writer's work |
| G6 | How a follower is told | a bell; `graph` starts no thread | nothing to stop or wait for when a design closes |
| G7 | The limits on lists | 10,000 entries; 1,000 unconfirmed lists | only an import is large, and its consumers are better rebuilt |
| G8 | A record's content hash | SHA-256 of its properties as compact JSON in name order | one function, which files outside the store already hold hashes of |

Made since:

| # | Question | Taken | Weighed against |
|---|---|---|---|
| G9 | Where who wrote it last is | after the properties, in a record's value and a link's alike | at the front beside the times, which every program built before would misread, and which a link has no place for; a key space of its own, one more key for each record and link |

Made for the move:

| # | Question | Taken | Weighed against |
|---|---|---|---|
| M1 | What differs between programs | one value, `Settings`, handed in at opening | arguments added to each ask, which every module above would carry |
| M2 | A refusal | a reason, as data, with the program's words beside it, made by one function pointer | words in `graph`, which would be one program's; data alone, which would have every caller word it. Words are made when the refusal is, so that a refusal can be passed up and shown by code that has no settings |
| M3 | A link to itself where the schema forbids it | `schema`'s refusal, as any other | a variant of `graph`'s own for the same thing |
| M4 | Two ways to say a version | both, one for the life of a store | one for all: with a number alone, two programs with files of their own could not share a store; with files alone, a program whose files move together would lose its rule that no commit moves a design's version |
| M5 | A file the program was not given | its version is kept as it is | dropped, which would let an older program open what a newer one wrote |
| M6 | The two later times | a setting, off unless asked for | always kept, 29 bytes each on every record of a program that never reads them |
| M7 | A module above that needs a refusal | asks its reader or its batch for one | the settings passed down beside the reader |

## 5. Failures

Interface 3, section 5. `Refused` is boxed: it is far the largest, and every answer of `graph` has room for it.

## 6. Threads, memory and disk

- **Threads:** none started. A batch is used from one thread at a time; a view from any number.
- **Waiting:** only for the writer's hold, up to the time the asker gives.
- **Memory:** a batch holds its writes and its undo steps; an import is one batch, so it holds all of it.
- **A design held** (`held.rs`): a reading of a whole design asks for the same records and links over and over. Told so
  (`Reader::hold_links`), a view reads both key spaces once, decodes each value once and answers from memory. What is held
  is carried from commit to commit, and each copies only the runs it changed. At most 256 MiB is held for all the designs
  open in a process; the one least recently asked is let go of first, links stay before records, and one being read keeps
  its place. A design let go of answers the same from the store.
- **Disk:** a link is three keys and one value; a record one key and one value, one `id_types` key, and one `index` key
  for each indexed property.

## 7. Where it comes from

flo2-core's `crates/graph` at its commit 0420a62b, which took its meaning from reflow2 0.105.0: the storage half of
`graph.rs`, `graph_read.rs`, `twins.rs`, `identity.rs`, `provenance.rs`, and `sanitize.rs`, `node_content_hash` and the
clock of `stamps.rs` unchanged. New here: `settings.rs`, `refused.rs`, `days.rs`, a version for each file, and an import as
held. flo2-core keeps the words of its refusals, its schema's version, and the tests that hold both to reflow2.

## 8. Tests

What interfaces 3, 4 and 5 say their checks show, on types made up for them (`tests/kitchen.yaml`), so that no program's
own are needed. Every check in memory runs on `store`'s stand-in, with nothing real below but `schema`
(`checks/tests/tested_alone.rs`); what only the real store does is in `the_real_store.rs`. Beside them, in the source: that
every key reads back to what made it, ids whose hashes collide among them; that index keys follow the order of the
values; that a store written before the later times reads as it was, byte for byte; that a value with a writer after its
properties reads as it did to a program that knows none; that a commit leaves the one number of
a store as it was; and that what is held of a design answers as the store does, after every kind of write and with no room
left.
