# Interface 3: read view and write batch

It says what `graph` offers whoever reads and writes records and links, and the rules that hold there. A kind's rules
are in [interface 4](04-a-kinds-rules.md), the list of changes in [interface 5](05-list-of-changes.md), and how `graph`
keeps all three in [detailed design 3](../detailed-design/03-graph.md).

**Moved here from flo2-core on 2026-12-27**, with a change: what differs from program to program is handed in
(section 6). Why each point is as it is, and when it was decided, is in
[flo2-core's own text](https://github.com/flo2-connector/flo2-core/blob/0420a62bbe1421840cb59ecd934cb82f6808470d775e9c409899506eb898431c/docs/interfaces/03-read-view-and-write-batch.md);
the rules keep their numbers.

## 1. The sides

| Side | Who | What it does at this boundary |
|---|---|---|
| Provides | `graph` | the records and links of one design, as a read view or a write batch |
| Uses | the program | opens a design with its settings; opens a batch and commits it or lets it go |
| Uses | a module above that reads | takes the read asks, and names no view |
| Uses | a module above that writes | takes the write asks, and names no batch |

A **design** is what one store holds: a set of records, joined by links. No key, stored byte or store is offered here.

```mermaid
flowchart TB
  above["the program and its modules"]
  gr["graph"]
  schema["schema"]
  store["store"]
  above -- "settings; ask for a view; ask for a batch; read; write; commit" --> gr
  gr -- "records, links, times, a receipt, refusals as data" --> above
  gr -- "check this write" --> schema
  gr -- "take a view; commit" --> store
```

## 2. The three things handed out

| Thing | What it is | How many at once |
|---|---|---|
| **An open design** | one design whose store is open; what a view or a batch is asked of | one per design in a process |
| **A read view** | the design as it stood at one commit number | any number; none makes a writer wait |
| **A write batch** | the design plus the writes made so far in this batch, not yet committed | one per design |

**A record** is its type, its id and its properties. **A link** is its type, the id of the record it leaves, the id of
the record it enters, and its properties.

## 3. What crosses

### Opening a design

Given: the program's settings (section 6); a place, or a store already open; and for a store just made, the design's id
and name. The design keeps the settings for as long as it is open, and every view and batch reads them from it. A store
already open is anything that answers `store`'s trait for one: a test hands in `store`'s stand-in.

A store may be asked first whether this program can read it (`look_first`). It is then opened for reading only, and
nothing in it changes; opening a store for writing changes its files before the first key can be read. `Design::open`
asks that itself.

### Asked of an open design

| Ask | Given | Answer |
|---|---|---|
| A read view | nothing | a view of the last commit; never waits |
| A write batch | how long to wait; the writer's facts, which `graph` keeps with the batch and hands to rules, and reads none of | a batch, or "busy" when another is still open after the wait |
| An import batch | the same, and whether to keep what the schema faults; or "as held" (rule 6) | the same |
| Its identity | nothing | its id and name |
| What it says of its schema | nothing | the number it was made under and the one it is written under, or each file's version (section 6) |

### Asked of a read view, and of a write batch, which answers the same

These are the trait `Reader`.

| Ask | Given | Answer |
|---|---|---|
| The settings, and the schema | nothing | what the design was opened with |
| A refusal | a reason | the refusal `graph` itself would make of it, in the program's words, for a module above that finds, say, that a record asked for is not there |
| The commit number | nothing | the number this view is as of |
| One record | its type and id | the record, or "absent" |
| One record, type not known | its id | the record; "absent"; or the types, when more than one holds that id |
| The records of one type | the type | a stream |
| How many records | a type, or none for all | a number; no record is read |
| The links out of a record, and into one | its id; optionally a link type, narrowed by the key | a stream |
| The far ends of one type's links into a record | its id, the link type, the most to answer | that many ids at most, in order, and whether there are more. A view passes over one key more than was asked for, and copies no value |
| One link | its type and both ends | the link, or "absent" |
| Every link of one type | the type | a stream |
| Records by an indexed property | a type, a property, a value | a stream |
| Whether one record's indexed property holds a value | its type and id, the property, the value | yes or no; a view reads one key |
| A record's times | its type and id | when it was created and last changed, and whether those were written here or came with an import; and the two later times, where the program keeps them (rule 9) |
| Who a record or a link was last written for | its type and id; a link's type and both ends | the id of who it was for, the agent acting for them, and whether a file said so; "nobody known"; or "absent" (rule 16) |
| A record's content hash | its type and id | the hash of its properties, or "absent" |
| The full-text properties of a type, and the full-text mark | the type; nothing | handed on from `schema` |
| A record in full | its type and id | the record, with what the read rules add (interface 4) |
| A derived result | which one | what an in-step consumer attached (interface 5) |
| Whether it is stopped | nothing | whether a stop signal put around it has been raised |
| What was put beside it | nothing | what whoever holds it put there, or nothing |
| Hold the design | nothing | nothing. Said before a reading that asks for nearly everything, many times over: a view then reads it all once and answers from memory, the same answers in the same order |

Asked of a view alone: **the runs marked** (rule 14).

Whoever holds a view or a batch can put three things to it. A **read counter** counts each kind of ask. A **stop
signal**, once raised, ends the next pull on any stream with "stopped"; it may be raised of itself at a time. Something
**beside** it is a value for the length of one call, which `graph` neither looks at nor keeps.

### Asked of a write batch only

The first nine and what the batch says of itself are the trait `Writer`, which is `Reader` too: a module that writes
takes `&mut dyn Writer`, and so does every rule.

| Ask | Given | Answer |
|---|---|---|
| Put a record | type, id, properties; whether it must be new, must exist, or either | done, with the names of any undeclared properties; or a refusal |
| Change a record | type, id, properties to set, properties to take off | done; or a refusal. A change never creates one |
| Delete a record | type, id | done; its links go with it, guarded by the record's rules and not by each link's |
| Put a link | type; both ends, each a type and an id; properties | done; or a refusal. `graph` never works out the type of an end from its id |
| Delete a link | type, both ends | done, or "absent" |
| Mark a record as having answered | type, id | done: its answer time is written and nothing else of it. No entry in the list of changes, no record named, no rule run |
| Mark a point, and go back to it | nothing; a mark | every write since the mark is undone |
| Say which version of the schema the design is written under | the version | done, with the commit (rule 15); or a refusal |
| The writer's facts; the records named; what the design held before | nothing | what the batch was opened with; every record a write named, changed or not; a reader of the design without this batch's writes |
| Whether a link would be refused as a paired copy | type, both ends' ids | the refusal, or none; nothing is written |
| What has changed so far | nothing | the entries its commit would list |
| Set the design's name | the name | done, with the commit |
| Say that a run ran | its name | done, with the commit (rule 14) |
| Commit | nothing | a receipt: the new commit number, the list of changes, the undeclared properties met, the consumers that failed |
| Discard | nothing | nothing is written. A batch let go of is discarded |

An **import batch** answers four asks more, the trait `ImportWriter`: put an imported record, put an imported link, set
the design's id, and the report of what it met. A batch opened for an ordinary write refuses the three that write.

## 4. Rules that hold

1. **A view answers every ask as of one commit number.** No later commit changes it.
2. **A batch reads its own writes.** Nothing outside it sees them before the commit.
3. **A commit is whole or not at all**, and is on disk when the receipt is returned.
4. **One batch per design at a time.** A second waits, up to the time it was given, then answers "busy". A view never
   waits.
5. **Every ordinary write is checked against the schema.** A program's own rules run at the points interface 4 names;
   `graph` holds no rule about any one kind of record.
6. **An import batch is the exception.** Only the rules registered to run on an import run in it, the times it brings
   are kept, and every fault is listed instead of the first one returned.
   - *Ordinary import*: a record or link with a fault is left out, or kept when asked to; defaults are filled in.
   - *As held*, for a copy that is to be the same as what it was made from: every record and link of a type the schema
     knows is kept exactly as handed over, no default filled in, no number widened, and what is faulted is listed.
   A record put in an import batch by an ordinary put is one the import makes itself, and is stamped as any write is.
7. **A link's ends must exist when it is put**; a record put earlier in the batch counts. An import batch skips a link
   whose end is nowhere, and names it in the report.
8. **A property paired with a link is kept in step by `graph`.** Writing the record writes the link. Putting such a link
   directly is refused when it disagrees with the property, and writes nothing when it agrees; deleting it is refused
   while the property still names its far end.
9. **Times are written by `graph`, not by the caller.** A property under a reserved name is refused. A write that
   changes nothing keeps them. The names are `server_created_at`, `server_changed_at` and `server_seal`, a name kept
   from an earlier program; and, in a program that keeps the two later times, theirs.
   - *When its words last changed* (`server_words_changed_at`): moved by a write that changes the value of a full-text
     property, and by no other.
   - *When it last answered* (`server_answered_at`): written when asked, and at no other time.
   - *Neither goes back within a design*: each is the later of the clock and one microsecond past the newest the design
     holds. The two older times follow the clock.
   - *An import* keeps one it brings when it reads as a time `graph` writes. One that does not is not believed: the words
     are taken as changed at the import, and there is no answer time. An import that changes the words of a record held
     gives it a new words time.
   - *A program that does not keep them* writes neither, takes none from a file, and refuses to mark an answer.
10. **Opening a design scans nothing.** Its identity is read by one key.
11. **A stream uses bounded memory** and keeps its view alive until it is let go of.
12. **An id is any text without a zero byte.**
13. **A property that names a record must name one the design holds, and a link may join a record to itself only where
    the schema allows it.** An import batch keeps what it is given and names it in the report.
14. **A run is marked with what the design's commits have made.** From the first mark on, each commit counts, by type,
    the records it made. A batch told that a run ran commits even when it writes nothing else, and its commit writes the
    commit's number beside the run's name, with the count. An import's commit clears every mark. A view answers both as of
    its own commit. A design in which no run was ever marked keeps no count.
15. **A store that is written under a later version of its schema than it was made under says so, and is not opened by a
    program that does not know that version.** A batch says it, where the schema has one number: from its commit on the
    store holds the version it is written under, and beside it the one it was made under. Told the first again, the store
    holds what it held before. `graph` raises it for nobody and does not ask what the design holds: a program whose later
    version brings a record type says it when it first lets a design hold one.
16. **A record and a link say who they were last written for, and through which agent**, in a program that keeps it: what
    the batch that last changed them was opened with. A view and a batch answer it apart from the properties, when asked.
    - *A write that changes nothing* leaves the name, and so does marking an answer.
    - *Nobody known* is an answer of its own: for what was written for nobody named, and for what was written before this
      was kept. Neither is guessed.
    - *An import* keeps whom the file names, marked as brought in. Where the file names nobody, what the import made or
      changed has nobody known: whoever ran it did not write it. What a rule of the import draws of its own is the
      batch's.
    - *A program that does not keep it*, one built before this among them, reads the same records and links, and takes
      the name away with each change it makes. So a name never stands beside a change somebody else made, and the store
      needs no later version for it.

## 5. Failures

A refusal is **a reason, as data, with words beside it**. The words are the program's (section 6); what a module above
decides by is the reason.

| Failure | When | Reason |
|---|---|---|
| Type not known | any ask naming one | `RecordTypeNotKnown`, `LinkTypeNotKnown` |
| Refused by the schema | an ordinary write; a link to itself where the schema forbids it | `RefusedBySchema`, with `schema`'s own refusal |
| Refused by a rule | an ordinary write | `RefusedByRule`, with the rule's words unchanged |
| A rule failed, or what it added was refused | interface 4, section 6 | `RuleFailed`, `AddedWriteRefused` |
| Exists already, or does not | a put that said which; a link's end | `AlreadyExists`, `DoesNotExist` |
| A time named as a property | rule 9 | `TimeNamed` |
| A property naming no record | rule 13 | `NamesNoRecord` |
| A paired link written directly | rule 8 | `PairedLink` |
| An id that cannot be a key | rule 12 | `BadId` |
| Not indexed | a property that is not, or a value of a kind the index does not hold: text, whole numbers and true or false are held | `NotIndexed` |
| Not a version the program can read | opening | `VersionNotKnown`, `FileIsNewer` |
| Not a version the store can be written under | rule 15: one the program does not open, one before that it was made under, or any where each file has its own | `NotWrittenUnder` |
| No identity, or another's | opening | `NoIdentity`, `IdentityMismatch` |
| Registered too late, or for a type its point cannot be about | interface 4 | `RegisteredTooLate`, `RuleScopeWrong` |
| Asked of the wrong batch, or of a program that keeps no such time | rules 6 and 9 | `WrongBatch`, `TimeNotKept` |
| Busy | asking for a batch | `Busy`, a failure of its own, with how long was waited |
| Stopped | a pull after the stop signal | `Stopped` |
| Storage failed | any ask | `Storage`, `store`'s message unchanged |

A failure inside a batch leaves the batch open and as it was before the failed write.

## 6. What a program hands in

| Setting | What it says | `Settings::new` |
|---|---|---|
| `schema` | the program's schema, made once from its files | given |
| `words` | how a reason reads: a function from a reason to a text | `plain_words` |
| `versions` | how the store says which schema it was made under | each file's |
| `widen_whole_numbers` | whether a whole number written for a number becomes one | no: the schema refuses it |
| `later_times` | whether the two later times are kept (rule 9) | no |
| `last_writer` | whether each record and link keeps who it was last written for (rule 16) | no |

**How a store says its version**, one way for the life of a store:

| | `OneNumber` | `EachFile` |
|---|---|---|
| Who it is for | a program whose schema files move together | one whose files move apart, or two programs with files of their own in one store |
| Written | the number the program gives, when the store is made; a later one only when a batch says so (rule 15) | each file's name and version, when it is made; a commit raises the program's own |
| Opens | a store under any number the program knows | a store with every file as old as the program's, or older |
| Refused | any other number, newer or not | a file newer than the program's |
| A file the program was not given | is not told | keeps its version |

A store that says its version one way does not open under the other: it fails as a store that cannot be read. A refused
store is left as it was, every file of it.

## 7. The stand-ins, for tests only

Built when the switch `stand-in` is on, which a module turns on for its tests alone.

- **`StandInReader`**: a design in memory that answers `Reader`. It is given its records, links and times, told which
  read fails and when it is stopped, and counts what is asked. Given settings, it refuses what a view refuses, in the
  program's words, and orders links as a view does. Given none it checks nothing, knows no full-text property but those it
  was given, says its refusals in plain words, and has no settings to answer.
- **`StandInDesign`** and **`StandInBatch`**: a design in memory that opens one batch at a time, ordinary, import or as
  held, runs rules, commits and tells its consumers (interface 5). It makes every check of a real write by `graph`'s own
  functions. It has no key and no stored byte, sets no name and marks no run.

## 8. What a check of this interface shows

In `crates/graph/tests`, on `store`'s stand-in and on RocksDB:

- the rules above, one check for each (`read_view_and_write_batch.rs`, `graph_own.rs`, `words_and_answers.rs`,
  `an_import_sets_the_id.rs`, `the_smaller_asks.rs`, `who_wrote_it_last.rs`);
- each setting both ways, the words of a program wherever a refusal is made, and an import as held
  (`what_a_program_hands_in.rs`);
- a store that fails at a read, a scan or a commit: the failure in the store's words, nothing committed, the writer let
  go of (`a_store_that_fails.rs`);
- the stand-in batch and the real one, given the same thousands of random writes, answer the same, refusals, times, who
  wrote each last and receipts among it (`the_stand_in_batch.rs`).

What a program holds for itself: which of its modules opens an import batch, and its words.

## 9. The names in the code

Every name `graph` makes public, but for those of interfaces 4 and 5. A name in none of the three is private. A check
holds these sections against the code (`checks/tests/public_names.rs`).

| What it belongs to | Names in `graph` |
|---|---|
| An open design, and opening one: at a place, on a store already open, in memory; and the look before | `graph::Design`, `graph::Design::open`, `graph::Design::from_store`, `graph::Design::in_memory`, `graph::Design::look_first` |
| What a program hands in (section 6), and `schema`'s own type of a schema, handed on | `graph::Settings`, `graph::Settings::new`, `graph::Settings::refusal`, `graph::Settings::reserved_names`, `graph::Versions`, `graph::Words`, `graph::Schema` |
| What an open design says of them | `graph::Design::settings`, `graph::Design::schema`, `graph::Design::made_under`, `graph::Design::written_under`, `graph::Design::written_by_schema` |
| What a store is opened with: the key spaces, and `store`'s place and way of opening, handed on | `graph::key_spaces`, `graph::Place`, `graph::OpenMode` |
| Closing a design and handing its store back; copying it while it stays open | `graph::Design::into_store`, `graph::Design::copy_while_open` |
| Asked of an open design | `graph::Design::view`, `graph::Design::batch`, `graph::Design::import_batch`, `graph::Design::import_batch_as_held`, `graph::Design::identity`, `graph::Identity`, `graph::Identity::new`, `graph::Design::commit_number` |
| For checks that count, and a clock a test sets | `graph::Design::store_stats`, `graph::Design::batches_opened`, `graph::Design::set_clock`, `graph::Clock`, `graph::format_stamp_time` |
| A record, a link, and what their properties are made of (`schema`'s, handed on) | `graph::Record`, `graph::Link`, `graph::Properties`, `graph::Value`, `graph::props` |
| A commit number | `graph::CommitNumber`, `graph::CommitNumber::ZERO`, `graph::CommitNumber::new`, `graph::CommitNumber::get` |
| A read view, and every read ask | `graph::View`, `graph::Reader` |
| What the reads answer | `graph::Stream`, `graph::ById`, `graph::ById::one`, `graph::Reading`, `graph::Ends` |
| A record's times and their reserved names | `graph::Stamps`, `graph::StampOrigin`, `graph::STAMP_CREATED`, `graph::STAMP_CHANGED`, `graph::STAMP_NAMES`, `graph::STAMP_WORDS`, `graph::STAMP_ANSWERED` |
| Who a record or a link was last written for (rule 16) | `graph::LastWriter`, `graph::LastWriter::unknown`, `graph::LastWriter::is_unknown` |
| A record's content hash | `graph::content_hash` |
| A read counter | `graph::ReadCounter`, `graph::ReadCounter::new`, `graph::ReadCounter::get`, `graph::ReadCounter::total`, `graph::ReadKind`, `graph::View::with_counter`, `graph::Batch::set_counter` |
| A stop signal | `graph::StopSignal`, `graph::StopSignal::new`, `graph::StopSignal::raise`, `graph::StopSignal::is_raised`, `graph::StopSignal::with_time`, `graph::StopSignal::time_stopped_it`, `graph::View::with_stop`, `graph::View::is_stopped`, `graph::Batch::set_stop` |
| What is put beside a view or a batch | `graph::Beside`, `graph::Beside::of`, `graph::Beside::get`, `graph::View::with_beside`, `graph::Batch::set_beside` |
| The stand-in reader (section 7) | `graph::stand_in::StandInReader`, `graph::stand_in::StandInReader::new`, `graph::stand_in::StandInReader::with_record`, `graph::stand_in::StandInReader::with_link`, `graph::stand_in::StandInReader::without_record`, `graph::stand_in::StandInReader::without_link`, `graph::stand_in::StandInReader::with_counter`, `graph::stand_in::StandInReader::with_stop`, `graph::stand_in::StandInReader::with_beside`, `graph::stand_in::StandInReader::with_stamps`, `graph::stand_in::StandInReader::with_record_writer`, `graph::stand_in::StandInReader::with_link_writer`, `graph::stand_in::StandInReader::with_fulltext`, `graph::stand_in::StandInReader::with_settings`, `graph::stand_in::StandInReader::failing`, `graph::stand_in::StandInReader::stopped_from_read`, `graph::stand_in::StandInReader::stop`, `graph::stand_in::StandInReader::counter` |
| The stand-in batch (section 7) | `graph::stand_in::StandInBatch`, `graph::stand_in::StandInBatch::commit`, `graph::stand_in::StandInBatch::discard`, `graph::stand_in::StandInBatch::set_counter`, `graph::stand_in::StandInBatch::set_stop`, `graph::stand_in::StandInBatch::set_beside`, `graph::stand_in::StandInBatch::view_before_writes`, `graph::stand_in::StandInBatch::changes_so_far` |
| A write batch, the write asks and an import's, and the writer's facts | `graph::Batch`, `graph::Writer`, `graph::ImportWriter`, `graph::WriterFacts`, `graph::WriterFacts::nobody`, `graph::Established`, `graph::Batch::writer_facts` |
| Put, change and delete a record | `graph::Batch::put_record`, `graph::Expect`, `graph::Batch::change_record`, `graph::Batch::delete_record`, `graph::WriteOutcome` |
| Put and delete a link, and the refusal asked ahead | `graph::Batch::put_link`, `graph::Batch::delete_link`, `graph::Batch::paired_link_refusal` |
| Marks, an answer marked, and runs | `graph::Batch::mark`, `graph::Mark`, `graph::Batch::go_back`, `graph::Batch::mark_answered`, `graph::Batch::mark_ran`, `graph::View::runs`, `graph::Runs`, `graph::Runs::ran_at`, `graph::Runs::made_since` |
| Commit and discard | `graph::Batch::commit`, `graph::Receipt`, `graph::Batch::discard` |
| What a batch says of itself, and the design's name | `graph::Batch::view_before_writes`, `graph::Batch::changes_so_far`, `graph::Batch::records_named`, `graph::Batch::set_name` |
| The version it is written under (rule 15) | `graph::Batch::write_under` |
| An import batch only | `graph::Batch::put_imported_record`, `graph::Batch::put_imported_link`, `graph::ImportedTimes`, `graph::ImportWrite`, `graph::Batch::set_id`, `graph::Batch::import_report`, `graph::ImportReport`, `graph::ImportFault` |
| Hidden characters taken out of a text, for whoever takes text in from outside | `graph::sanitize_text`, `graph::SanitizeReport`, `graph::SanitizeReport::total`, `graph::SanitizeReport::is_clean`, `graph::SanitizeReport::merge`, `graph::SanitizeReport::describe` |
| A failure, its reason, and a rule's refusal in its own words (section 5) | `graph::GraphError`, `graph::GraphError::reason`, `graph::GraphError::refused`, `graph::Refused`, `graph::Reason`, `graph::plain_words` |

## 10. How each function is called

Changing how a function is called means changing its line here in the same pull request.

```text
graph::Batch::change_record(&mut self, record_type: &str, id: &str, set: Properties, remove: &[String]) -> Result<WriteOutcome, GraphError>
graph::Batch::changes_so_far(&self) -> Result<Vec<Change>, GraphError>
graph::Batch::commit(self) -> Result<Receipt, GraphError>
graph::Batch::delete_link(&mut self, link_type: &str, from: &str, to: &str) -> Result<bool, GraphError>
graph::Batch::delete_record(&mut self, record_type: &str, id: &str) -> Result<bool, GraphError>
graph::Batch::discard(self)
graph::Batch::go_back(&mut self, mark: &Mark)
graph::Batch::import_report(&self) -> &ImportReport
graph::Batch::mark(&self) -> Mark
graph::Batch::mark_answered(&mut self, record_type: &str, id: &str) -> Result<(), GraphError>
graph::Batch::mark_ran(&mut self, name: &str)
graph::Batch::paired_link_refusal(&self, link_type: &str, from: &str, to: &str) -> Result<Option<GraphError>, GraphError>
graph::Batch::put_imported_link(&mut self, link_type: &str, from_type: &str, from: &str, to_type: &str, to: &str, properties: Properties, writer: Option<LastWriter>) -> Result<ImportWrite, GraphError>
graph::Batch::put_imported_record(&mut self, record_type: &str, id: &str, properties: Properties, times: Option<ImportedTimes>, writer: Option<LastWriter>) -> Result<ImportWrite, GraphError>
graph::Batch::put_link(&mut self, link_type: &str, from_type: &str, from: &str, to_type: &str, to: &str, properties: Properties) -> Result<WriteOutcome, GraphError>
graph::Batch::put_record(&mut self, record_type: &str, id: &str, properties: Properties, expect: Expect) -> Result<WriteOutcome, GraphError>
graph::Batch::records_named(&self) -> &[(String, String)]
graph::Batch::set_beside(&mut self, beside: Beside)
graph::Batch::set_counter(&mut self, counter: ReadCounter)
graph::Batch::set_id(&mut self, id: impl Into<String>) -> Result<(), GraphError>
graph::Batch::set_name(&mut self, name: impl Into<String>)
graph::Batch::set_stop(&mut self, stop: StopSignal)
graph::Batch::view_before_writes(&self) -> &View
graph::Batch::write_under(&mut self, version: u32) -> Result<(), GraphError>
graph::Batch::writer_facts(&self) -> &WriterFacts
graph::Beside::get<T: Any + Send + Sync>(&self) -> Option<&T>
graph::Beside::of<T: Any + Send + Sync>(what: T) -> Self
graph::ById::one(self) -> Option<Record>
graph::CommitNumber::get(self) -> u64
graph::CommitNumber::new(n: u64) -> Self
graph::Design::batch(&self, wait: Duration, facts: WriterFacts) -> Result<Batch, GraphError>
graph::Design::batches_opened(&self) -> u64
graph::Design::commit_number(&self) -> CommitNumber
graph::Design::copy_while_open(&self, into: &Path) -> Result<CommitNumber, GraphError>
graph::Design::from_store(settings: Settings, store: impl OpenStore, new: Option<Identity>) -> Result<Design, GraphError>
graph::Design::identity(&self) -> Identity
graph::Design::import_batch(&self, wait: Duration, facts: WriterFacts, keep_faulted: bool) -> Result<Batch, GraphError>
graph::Design::import_batch_as_held(&self, wait: Duration, facts: WriterFacts) -> Result<Batch, GraphError>
graph::Design::in_memory(settings: Settings, id: impl Into<String>, name: impl Into<String>) -> Result<Design, GraphError>
graph::Design::into_store(self) -> Result<Store, Design>
graph::Design::look_first(settings: Settings, place: &Place) -> Result<(), GraphError>
graph::Design::made_under(&self) -> Option<u32>
graph::Design::open(settings: Settings, place: &Place, mode: OpenMode, new: Option<Identity>) -> Result<Design, GraphError>
graph::Design::schema(&self) -> &'static Schema
graph::Design::set_clock(&self, clock: Clock)
graph::Design::settings(&self) -> &Settings
graph::Design::store_stats(&self) -> StoreStats
graph::Design::view(&self) -> View
graph::Design::written_by_schema(&self) -> BTreeMap<String, u32>
graph::Design::written_under(&self) -> Option<u32>
graph::GraphError::reason(&self) -> Option<&Reason>
graph::GraphError::refused(message: impl Into<String>) -> Self
graph::Identity::new(id: impl Into<String>, name: impl Into<String>) -> Self
graph::ImportWriter::import_report(&self) -> &ImportReport
graph::ImportWriter::put_imported_link(&mut self, link_type: &str, from_type: &str, from: &str, to_type: &str, to: &str, properties: Properties, writer: Option<LastWriter>) -> Result<ImportWrite, GraphError>
graph::ImportWriter::put_imported_record(&mut self, record_type: &str, id: &str, properties: Properties, times: Option<ImportedTimes>, writer: Option<LastWriter>) -> Result<ImportWrite, GraphError>
graph::ImportWriter::set_id(&mut self, id: String) -> Result<(), GraphError>
graph::LastWriter::is_unknown(&self) -> bool
graph::LastWriter::unknown() -> Self
graph::ReadCounter::get(&self, kind: ReadKind) -> u64
graph::ReadCounter::new() -> Self
graph::ReadCounter::total(&self) -> u64
graph::Reader::beside(&self) -> Option<&Beside>
graph::Reader::commit_number(&self) -> CommitNumber
graph::Reader::content_hash(&self, record_type: &str, id: &str) -> Result<Option<String>, GraphError>
graph::Reader::count_records(&self, record_type: Option<&str>) -> Result<u64, GraphError>
graph::Reader::derived(&self, consumer: ConsumerId) -> Option<DerivedState>
graph::Reader::ends_in(&self, id: &str, link_type: &str, most: usize) -> Result<Ends, GraphError>
graph::Reader::fulltext_mark(&self) -> &'static str
graph::Reader::fulltext_properties(&self, record_type: &str) -> Result<&'static [String], GraphError>
graph::Reader::hold_links(&self)
graph::Reader::holds_value(&self, record_type: &str, id: &str, property: &str, value: &Value) -> Result<bool, GraphError>
graph::Reader::is_stopped(&self) -> bool
graph::Reader::link(&self, link_type: &str, from: &str, to: &str) -> Result<Option<Link>, GraphError>
graph::Reader::link_writer(&self, link_type: &str, from: &str, to: &str) -> Result<Option<LastWriter>, GraphError>
graph::Reader::links_in(&self, id: &str, link_type: Option<&str>) -> Result<Stream<'_, Link>, GraphError>
graph::Reader::links_of_type(&self, link_type: &str) -> Result<Stream<'_, Link>, GraphError>
graph::Reader::links_out(&self, id: &str, link_type: Option<&str>) -> Result<Stream<'_, Link>, GraphError>
graph::Reader::reading(&self, record_type: &str, id: &str) -> Result<Option<Reading>, GraphError>
graph::Reader::record(&self, record_type: &str, id: &str) -> Result<Option<Record>, GraphError>
graph::Reader::record_by_id(&self, id: &str) -> Result<ById, GraphError>
graph::Reader::record_writer(&self, record_type: &str, id: &str) -> Result<Option<LastWriter>, GraphError>
graph::Reader::records_by_property(&self, record_type: &str, property: &str, value: &Value) -> Result<Stream<'_, Record>, GraphError>
graph::Reader::records_of_type(&self, record_type: &str) -> Result<Stream<'_, Record>, GraphError>
graph::Reader::refusal(&self, reason: Reason) -> GraphError
graph::Reader::schema(&self) -> &'static Schema
graph::Reader::settings(&self) -> &Settings
graph::Reader::stamps(&self, record_type: &str, id: &str) -> Result<Option<Stamps>, GraphError>
graph::Runs::made_since(&self, name: &str, record_type: &str) -> Option<u64>
graph::Runs::ran_at(&self, name: &str) -> Option<CommitNumber>
graph::SanitizeReport::describe(&self) -> String
graph::SanitizeReport::is_clean(&self) -> bool
graph::SanitizeReport::merge(&mut self, other: &SanitizeReport)
graph::SanitizeReport::total(&self) -> usize
graph::Settings::new(schema: &'static Schema) -> Self
graph::Settings::refusal(&self, reason: Reason) -> GraphError
graph::Settings::reserved_names(&self) -> &'static [&'static str]
graph::StopSignal::is_raised(&self) -> bool
graph::StopSignal::new() -> Self
graph::StopSignal::raise(&self)
graph::StopSignal::time_stopped_it(&self) -> bool
graph::StopSignal::with_time(&self, ends: Instant) -> Self
graph::View::is_stopped(&self) -> bool
graph::View::runs(&self) -> Result<Runs, GraphError>
graph::View::with_beside(&self, beside: Beside) -> View
graph::View::with_counter(&self, counter: ReadCounter) -> View
graph::View::with_stop(&self, stop: StopSignal) -> View
graph::Writer::before_writes(&self) -> &dyn Reader
graph::Writer::change_record(&mut self, record_type: &str, id: &str, set: Properties, remove: &[String]) -> Result<WriteOutcome, GraphError>
graph::Writer::delete_link(&mut self, link_type: &str, from: &str, to: &str) -> Result<bool, GraphError>
graph::Writer::delete_record(&mut self, record_type: &str, id: &str) -> Result<bool, GraphError>
graph::Writer::go_back(&mut self, mark: &Mark)
graph::Writer::mark(&self) -> Mark
graph::Writer::mark_answered(&mut self, record_type: &str, id: &str) -> Result<(), GraphError>
graph::Writer::put_link(&mut self, link_type: &str, from_type: &str, from: &str, to_type: &str, to: &str, properties: Properties) -> Result<WriteOutcome, GraphError>
graph::Writer::put_record(&mut self, record_type: &str, id: &str, properties: Properties, expect: Expect) -> Result<WriteOutcome, GraphError>
graph::Writer::records_named(&self) -> &[(String, String)]
graph::Writer::write_under(&mut self, version: u32) -> Result<(), GraphError>
graph::Writer::writer_facts(&self) -> &WriterFacts
graph::WriterFacts::nobody(why: impl Into<String>) -> Self
graph::content_hash(properties: &Properties) -> String
graph::format_stamp_time(secs: i64, micros: u32) -> String
graph::key_spaces() -> Vec<KeySpace>
graph::plain_words(reason: &Reason) -> String
graph::sanitize_text(input: &str) -> (Cow<'_, str>, SanitizeReport)
graph::stand_in::StandInBatch::changes_so_far(&self) -> Vec<Change>
graph::stand_in::StandInBatch::commit(self) -> Result<Receipt, GraphError>
graph::stand_in::StandInBatch::discard(self)
graph::stand_in::StandInBatch::set_beside(&mut self, beside: Beside)
graph::stand_in::StandInBatch::set_counter(&mut self, counter: ReadCounter)
graph::stand_in::StandInBatch::set_stop(&mut self, stop: StopSignal)
graph::stand_in::StandInBatch::view_before_writes(&self) -> &StandInReader
graph::stand_in::StandInReader::counter(&self) -> &ReadCounter
graph::stand_in::StandInReader::failing(self, read: ReadKind, type_name: Option<&str>, message: &str) -> Self
graph::stand_in::StandInReader::new() -> Self
graph::stand_in::StandInReader::stop(&self)
graph::stand_in::StandInReader::stopped_from_read(self, n: u64) -> Self
graph::stand_in::StandInReader::with_beside(&self, beside: Beside) -> Self
graph::stand_in::StandInReader::with_counter(&self, counter: ReadCounter) -> Self
graph::stand_in::StandInReader::with_fulltext(self, record_type: &str, names: &[&str]) -> Self
graph::stand_in::StandInReader::with_link(self, link_type: &str, from: &str, to: &str, properties: Properties) -> Self
graph::stand_in::StandInReader::with_link_writer(self, link_type: &str, from: &str, to: &str, writer: LastWriter) -> Self
graph::stand_in::StandInReader::with_record(self, record_type: &str, id: &str, properties: Properties) -> Self
graph::stand_in::StandInReader::with_record_writer(self, record_type: &str, id: &str, writer: LastWriter) -> Self
graph::stand_in::StandInReader::with_settings(self, settings: Settings) -> Self
graph::stand_in::StandInReader::with_stamps(self, record_type: &str, id: &str, stamps: Stamps) -> Self
graph::stand_in::StandInReader::with_stop(&self, stop: StopSignal) -> Self
graph::stand_in::StandInReader::without_link(self, link_type: &str, from: &str, to: &str) -> Self
graph::stand_in::StandInReader::without_record(self, record_type: &str, id: &str) -> Self
```
