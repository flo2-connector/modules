# Interface 4: a kind's rules

A **kind** is what a program knows of one type of record. This says what it registers with `graph`, when each rule is
run, and what a rule may do. It builds on [interface 3](03-read-view-and-write-batch.md).

**Moved here from flo2-core on 2026-12-27.** Which rules flo2-core registers, and why, is in
[its own text](https://github.com/flo2-connector/flo2-core/blob/0420a62bbe1421840cb59ecd934cb82f6808470d775e9c409899506eb898431c/docs/interfaces/04-a-kinds-rules.md);
the rules here keep their numbers.

## 1. The sides

| Side | Who | What it does at this boundary |
|---|---|---|
| Provides | `graph` | a place where rules are registered, and the fixed points of a write or a read at which it runs them |
| Uses | the module that knows a kind | registers that kind's rules, once |
| Uses | the program | registers every module's rules while it puts a design together, and seals the set |

**A rule about one kind of record lives with that kind.** `graph` holds none.

## 2. The two places a kind's rule lives

| Place | Run when | Why there |
|---|---|---|
| In the kind's own code | the kind's own function is called | the rule belongs to that function and to no other way of writing |
| Registered with `graph` | any ordinary write, or any full read, of that type | it must hold however the record is reached |

Only the second is an interface, and only it is described here.

## 3. The points at which `graph` runs a registered rule

| Point | When | The rule is handed | It may |
|---|---|---|---|
| Before a record is put | an ordinary batch is asked to put **or change** a record | the batch, to read; the record as it would be stored, whole, its defaults filled in; the record as it is stored now, if any; the writer's facts | refuse |
| Before a link is put | an ordinary batch is asked to put a link | the batch, to read; the link; both end records; the writer's facts | refuse |
| Before a record is deleted | an ordinary batch is asked to delete one | the batch, to read; the record | refuse |
| Before a link is deleted | an ordinary batch is asked to delete a link by itself. One deleted with a record at its end is guarded by the record's rules | the batch, to read; the link; the writer's facts | refuse |
| After a write | the write has been made in the batch | the batch, to read and write; what was written; the writer's facts | add writes to the batch; give named fields for the reply |
| When a record is read in full | a record's reading is asked for | a reader; the record | give named fields for the reply |

A rule registers for one record type, for one link type, or for every type, which has to be said on purpose. It is
handed the batch as `&dyn Writer`, or `&mut dyn Writer` after a write, so the stand-in batch runs the same rules.

**The writer's facts** are who the write is for, how that was established, and the agent acting for them, if any.

## 4. What crosses

| From | To | What |
|---|---|---|
| the program | `graph`, once | a rule: its name, its point, its type, and whether it runs on an import too |
| a "before" rule | `graph` | go ahead, or a refusal in its own words (`GraphError::refused`) |
| an "after" rule | `graph` | named fields, or none; what it adds it has written through the batch |
| a read rule | `graph` | named fields, or none |

## 5. Rules that hold

1. **Rules are registered once, while the design is put together, and the set never changes after.** It is fixed when the
   program says so, or at the first view or batch asked for.
2. **Only the rules registered for the type written or read are run**, and those for every type.
3. **Only the rules registered to run on an import run in an import batch.** No other rule is asked there, in either kind
   of import, so a program that relies on a rule holds its imports to it itself.
4. **A refusal is passed up unchanged.** The write it refused is not in the batch, and the batch stays open.
5. **A "before" rule reads and does not write. An "after" rule writes through the same batch**, checked by the schema
   and the "before" rules, and starts no "after" rule of its own.
6. **The rules of one point run in the order they were registered, and stop at the first refusal.**
7. **A rule does not scan.** It reads by key, by the links of a record, by an indexed property, or from a derived result.
8. **A read rule adds fields and changes none**, never writes, and is not run by a scan, a count or a search.
9. **A rule is handed the writer's facts, and nothing of the connection or the client.**
10. **Whatever credits the writer is written in the same batch**, before the commit, so a record and its credit are
    committed together or not at all.

## 6. Failures

| Failure | When | What it carries |
|---|---|---|
| Refused by a rule | a "before" point | the rule's words, unchanged |
| A rule's own write was refused | after a write | which rule, and the refusal; the first write is undone with it |
| A rule failed | any point | which rule, and the failure it met. A read rule that fails does not fail the read: the reading says so |
| Registered too late | after the set is fixed | which rule |
| A type the point cannot be about | a link rule for a record type, say; a type the schema does not know | which rule |

## 7. What a check of this interface shows

In `crates/graph/tests/a_kinds_rules.rs` and `what_a_program_hands_in.rs`, with toy rules: that putting a record of one
type runs no rule of another; that a refused write leaves the batch as it was; that an "after" rule's write goes with
the one it followed; and, for one rule registered before a record is put, that it is asked at a put and at a change, is
handed the whole record, reads the rest of the batch, has its refusal come back word for word, and is asked by neither
kind of import.

## 8. The names in the code

| What it belongs to | Names in `graph` |
|---|---|
| One rule, the type it is for, and whether it runs on an import too | `graph::Rule`, `graph::Rule::name`, `graph::Scope`, `graph::Scope::of`, `graph::Rule::on_import_too` |
| The six points | `graph::Rule::before_record_put`, `graph::Rule::before_link_put`, `graph::Rule::before_record_delete`, `graph::Rule::before_link_delete`, `graph::Rule::after_write`, `graph::Rule::when_read` |
| What a rule is handed | `graph::RecordPut`, `graph::LinkPut`, `graph::Written`, `graph::Written::type_name` |
| The named fields a rule adds | `graph::Fields` |
| Registering a rule, the seal, and the first as a trait the stand-in answers too | `graph::Design::register_rule`, `graph::Design::seal`, `graph::RunsRules` |
| The registered rules, and how many times each has run | `graph::Design::rules`, `graph::RuleSet`, `graph::RuleSet::len`, `graph::RuleSet::is_empty`, `graph::RuleSet::listed`, `graph::RuleSet::runs` |

## 9. How each function is called

```text
graph::Design::register_rule(&self, rule: Rule) -> Result<(), GraphError>
graph::Design::rules(&self) -> Option<&RuleSet>
graph::Design::seal(&self)
graph::Rule::after_write(name: impl Into<String>, scope: Scope, rule: impl Fn(&mut dyn Writer, &Written, &WriterFacts) -> Result<Fields, GraphError> + Send + Sync + 'static) -> Rule
graph::Rule::before_link_delete(name: impl Into<String>, scope: Scope, rule: impl Fn(&dyn Writer, &Link, &WriterFacts) -> Result<(), GraphError> + Send + Sync + 'static) -> Rule
graph::Rule::before_link_put(name: impl Into<String>, scope: Scope, rule: impl Fn(&dyn Writer, &LinkPut<'_>) -> Result<(), GraphError> + Send + Sync + 'static) -> Rule
graph::Rule::before_record_delete(name: impl Into<String>, scope: Scope, rule: impl Fn(&dyn Writer, &Record) -> Result<(), GraphError> + Send + Sync + 'static) -> Rule
graph::Rule::before_record_put(name: impl Into<String>, scope: Scope, rule: impl Fn(&dyn Writer, &RecordPut<'_>) -> Result<(), GraphError> + Send + Sync + 'static) -> Rule
graph::Rule::name(&self) -> &str
graph::Rule::on_import_too(self) -> Rule
graph::Rule::when_read(name: impl Into<String>, scope: Scope, rule: impl Fn(&dyn Reader, &Record) -> Result<Fields, GraphError> + Send + Sync + 'static) -> Rule
graph::RuleSet::is_empty(&self) -> bool
graph::RuleSet::len(&self) -> usize
graph::RuleSet::listed(&self) -> Vec<(&str, &'static str, Option<&str>)>
graph::RuleSet::runs(&self, name: &str) -> u64
graph::RunsRules::register_rule(&self, rule: Rule) -> Result<(), GraphError>
graph::Scope::of(type_name: impl Into<String>) -> Scope
graph::Written::type_name(&self) -> &str
```
