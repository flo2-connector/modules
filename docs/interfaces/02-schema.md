# Interface 2: schema

It says everything that crosses the boundary of `schema`, and the rules that hold there. How `schema` keeps them is in
[detailed design 2](../detailed-design/02-schema.md).

**Moved here from flo2-core on 2026-12-27**, with a change: the module here is the part any program can use. The
schema files, the names of their types and everything that is about one program's types stay in that program.

## 1. The sides

| Side | Who | What it does at this boundary |
|---|---|---|
| Provides | `schema` | says what the record types and link types are, and checks one record or link against them |
| Uses | the program | hands its schema files in, once, when it starts; reads its own keys back out of a definition |
| Uses | a module that keeps records (`graph`) | checks every write; learns which properties are indexed, searched, name a record or are paired with a link; makes a refusal of its own |
| Uses | any module above | reads which types there are and what they declare |

`schema` uses no other module, reads no file from a disk, and knows no type by name.

```mermaid
flowchart LR
  program["the program"] -- "its files, its keys, its words" --> schema["schema"]
  graph_["graph"] -- "check this record; check this link" --> schema
  schema -- "definitions, refusals, codes" --> graph_
  schema -- "the keys it kept" --> program
```

## 2. What a schema is

- **What a program's files declare, joined.** It is made once and never changes. Any number of threads read it with no
  lock.
- **It has no version of its own.** Each file has a name and a version, and the schema gives the list. A program whose
  files move together checks that they agree; one whose files move apart keeps the list.
- **A type has a code**: the first 8 bytes of the SHA-256 of its name. A store holds codes in its keys.

### A schema file

YAML, with everything under one key, `schema`.

| Where | Keys |
|---|---|
| the file | `name` and `version` (both needed), `description`, `node_types`, `edge_types` |
| a record type | `properties`, `description`, `retired_properties` (each with `retired_at` and `successor`, neither needed), `axis`, `level` |
| a link type | `from` and `to` (both needed: a record type, a list of them, or `*` for any), `properties`, `description`, `irreflexive`, `descends_axis` |
| a property | `type` (needed), `required`, `indexed`, `fulltext`, `default`, `values`, `range`, `description`, `node_ref`, `twin_of` (`edge`, `names`, `type_property`, `outlives_target`, `strays_become`) |

A property's `type` is one of `string`, `int`, `float`, `bool`, `datetime` (held as text), `enum` (one of `values`) and
`list:string`. `values` is a list, as `[low, high]`, and `range` is the least and the most allowed, as `[1, 9]`.

**Which keys are here.** Those `schema` or a module above it in this repository acts on, and `description`. A program may use
more: it names them for each of the four places, and their values are kept as written, beside the definition they stand
in. A key that is neither known nor named is refused.

## 3. What crosses

### Making a schema

| Ask | Given | Answer |
|---|---|---|
| Read the files | each file's name and text, in order; the settings | the schema, or why there is none |

The settings are two, and both have a default:

- **the keys to keep**, for a file, a record type, a link type and a property. By default none;
- **the words of a refusal**: a function from a refusal's data to its message. By default plain words of this module's.

### Asks about the types

| Ask | Given | Answer |
|---|---|---|
| The files' versions | nothing | for each file: what the program calls it, its name, version and description, and the keys kept |
| The record types; the link types | nothing | their names, sorted |
| One record type; one link type | its name | its definition with the keys kept, or "not known" |
| The indexed properties; the full-text properties | a record type's name | their names, sorted, or "not known" |
| The full-text mark | nothing | a short text that changes whenever any full-text property is added or dropped |
| The paired links | nothing | every case where a property and a link are two copies of one relation |
| The code of a type; the type of a code | a name; a code | the code; the name; or "not known" |
| Where a type or a property was first declared | its name | the file, or "not known" |

### Asks to check something

| Ask | Given | Answer |
|---|---|---|
| Check a record | its type and its properties | every refusal; the names of the properties the type does not declare; the properties with each missing one that has a default filled in |
| Check a link | its type; the type and the id of the record at each end; its properties | the same three things |
| Check one value | a type, a property, a value | a refusal, or none |
| Make a refusal | what is wrong, the type and the property | the refusal, in the program's words |
| Widen whole numbers | a type's properties and a record's | the record's, with a whole number written as a number where a number is declared and holds it exactly (within 2^53) |
| The records a record names | a type's properties and a record's | each `node_ref` property that holds an id, with that id |

A refusal says what is wrong as data (the kind, with what was expected and what was given), which type and property it
is about, and the message.

### The value of a property

One of: nothing, true or false, a whole number, a number, text, a list of values, or a map from names to values. A
record's properties are such a map. The names of both are in sorted order, so the same record is always written as the
same bytes. A value can be read as a type of the caller's, which is how a program reads the keys it kept.

## 4. Rules that hold

1. **Reading is never checked.** Only what a module hands to a check is.
2. **A check answers with every refusal, always in the same order.** For a record: a retired name, by name; then a
   required property that is missing, by name; then each value that does not fit, by name. For a link, before the last
   two: a link from a record to itself, then the types at its ends, then the direction. A type that is not known is the
   only refusal there is.
3. **A default is filled in before what is missing is looked for**, and only where the property is not given: one given as
   nothing keeps it.
4. **A property the type does not declare is never refused.** It is kept and named in the answer.
5. **A whole number is not a number, nor the other way round.** A program that takes one for the other widens it before
   it asks.
6. **A link from a record to itself is refused only where its type says `irreflexive`.** A check cannot know whether such a
   link is already stored.
7. **A wrong end is one refusal, whether one end is wrong or both**, and says what each wrong end allows.
8. **`descends_axis` holds a link to going down**: its start's `level` is smaller than its end's. It is asked only when both
   ends are allowed and both types have a level on that axis.
9. **A type declared in more than one file is joined.** Of a property or a retired name, the earlier declaration counts,
   whole. The ends allow what any of the declarations allows. `irreflexive` holds once one says so. Of every other key,
   a kept one included, the latest that gives it counts.
10. **A type's code, the full-text mark and the bytes a value is written as never change.** Stores hold them.
11. **A name that is not known is an answer, not a failure.**

## 5. Failures

Only when the files are read: there is then no schema, and the program should not start. Each names the file.

- a file is not YAML of the shape above, lacks a key it needs, or holds one that is neither known nor named;
- two files have one name, or there is no file;
- a link's end is a record type that does not exist; a paired property names a link type that does not exist, or a
  `type_property` that is not beside it; `fulltext` stands on a property that is not text; a name is both a property and
  retired;
- two types' codes are the same (both are named);
- a key named to be kept is one `schema` knows itself.

## 6. What a program does beside it

- It holds its files, and its types' names if it writes them in code.
- It reads the keys it kept into types of its own when it starts, and refuses there what it does not know inside them. It
  can name the file, from "where a type or a property was first declared".
- It words the refusals its callers already know.

## 7. What a check of this interface shows

`crates/schema/tests`: `files.rs` (reading, joining, keeping, each failure), `checks.rs` (every kind of refusal, their order,
defaults, the words), `what_is_stored.rs` (rule 10, against values made apart from this code), `decoding_a_value.rs` (a stored
value is read right, and quickly).

## 8. The names in the code

Every name `schema` makes public. A test reads this section and fails when it and the code differ, either way
(`checks/tests/public_names.rs`).

| What it belongs to | Names in `schema` |
|---|---|
| Making a schema, and why there is none | `schema::Schema`, `schema::Schema::read`, `schema::Settings`, `schema::KeysKept`, `schema::Words`, `schema::LoadError` |
| The files' versions, and where a thing was declared | `schema::Schema::versions`, `schema::FileVersion`, `schema::Schema::declared_in` |
| The types, by name | `schema::Schema::record_types`, `schema::Schema::link_types`, `schema::Schema::record_type`, `schema::Schema::link_type` |
| A definition | `schema::RecordType`, `schema::LinkType`, `schema::PropertyDef`, `schema::ValueKind`, `schema::Retired`, `schema::Ends`, `schema::Ends::WILDCARD`, `schema::Ends::accepts`, `schema::Ends::names`, `schema::TwinOf`, `schema::TwinEnd` |
| Lookups made when the files are read | `schema::Schema::indexed_properties`, `schema::Schema::fulltext_properties`, `schema::Schema::fulltext_mark`, `schema::Schema::paired_links`, `schema::PairedLink` |
| Codes | `schema::TypeCode`, `schema::TypeCode::LEN`, `schema::TypeCode::bytes`, `schema::Schema::type_code`, `schema::Schema::record_type_coded`, `schema::Schema::link_type_coded` |
| The checks | `schema::Schema::check_record`, `schema::Schema::check_link`, `schema::Schema::check_value`, `schema::End`, `schema::TypeKind`, `schema::CheckReport`, `schema::CheckReport::is_accepted`, `schema::CheckReport::first_refusal` |
| A refusal | `schema::Refusal`, `schema::RefusalKind`, `schema::Schema::refusal`, `schema::plain_words` |
| Beside the checks | `schema::widen_whole_numbers`, `schema::declared_refs` |
| A value, and a record's properties (`props!` writes them out) | `schema::Value`, `schema::Value::as_str`, `schema::Value::as_i64`, `schema::Value::as_f64`, `schema::Value::as_bool`, `schema::Value::is_null`, `schema::Value::type_name`, `schema::Value::read_as`, `schema::Properties`, `schema::Properties::new`, `schema::props!` |

## 9. How each function is called

A test holds these lines against the code, as above.

```text
schema::CheckReport::first_refusal(&self) -> Option<&Refusal>
schema::CheckReport::is_accepted(&self) -> bool
schema::Ends::accepts(&self, record_type: &str) -> bool
schema::Ends::names(&self) -> &[String]
schema::Properties::new() -> Self
schema::Schema::check_link(&self, link_type: &str, from: End<'_>, to: End<'_>, properties: Properties) -> CheckReport
schema::Schema::check_record(&self, record_type: &str, properties: Properties) -> CheckReport
schema::Schema::check_value(&self, type_name: &str, property: &str, value: &Value) -> Option<Refusal>
schema::Schema::declared_in(&self, type_name: &str, property: Option<&str>) -> Option<&str>
schema::Schema::fulltext_mark(&self) -> &str
schema::Schema::fulltext_properties(&self, record_type: &str) -> Option<&[String]>
schema::Schema::indexed_properties(&self, record_type: &str) -> Option<&[String]>
schema::Schema::link_type(&self, name: &str) -> Option<&LinkType>
schema::Schema::link_type_coded(&self, code: [u8; TypeCode::LEN]) -> Option<&str>
schema::Schema::link_types(&self) -> impl ExactSizeIterator<Item = &str> + '_
schema::Schema::paired_links(&self) -> &[PairedLink]
schema::Schema::read(files: &[(&str, &str)], settings: &Settings<'_>) -> Result<Schema, LoadError>
schema::Schema::record_type(&self, name: &str) -> Option<&RecordType>
schema::Schema::record_type_coded(&self, code: [u8; TypeCode::LEN]) -> Option<&str>
schema::Schema::record_types(&self) -> impl ExactSizeIterator<Item = &str> + '_
schema::Schema::refusal(&self, kind: RefusalKind, on: TypeKind, type_name: &str, property: Option<&str>) -> Refusal
schema::Schema::type_code(&self, name: &str) -> Option<TypeCode>
schema::Schema::versions(&self) -> &[FileVersion]
schema::TypeCode::bytes(self) -> [u8; 8]
schema::Value::as_bool(&self) -> Option<bool>
schema::Value::as_f64(&self) -> Option<f64>
schema::Value::as_i64(&self) -> Option<i64>
schema::Value::as_str(&self) -> Option<&str>
schema::Value::is_null(&self) -> bool
schema::Value::read_as<T: serde::de::DeserializeOwned>(&self) -> Result<T, String>
schema::Value::type_name(&self) -> &'static str
schema::declared_refs(declared: &BTreeMap<String, PropertyDef>, properties: &Properties) -> Vec<(String, String)>
schema::plain_words(refusal: &Refusal) -> String
schema::widen_whole_numbers(declared: &BTreeMap<String, PropertyDef>, properties: &mut Properties)
```
