# Detailed design 2: `schema`

How `schema` keeps [interface 2](../interfaces/02-schema.md).

**Moved here from flo2-core on 2026-12-27.** The choices S1 to S6 are flo2-core's, agreed by its owner on 2026-12-05 in its
[detailed design 2](https://github.com/flo2-connector/flo2-core/blob/main/docs/detailed-design/02-schema.md); what
they become here is in section 4. The choices M1 to M6 were made for the move.

## 1. Its parts

| File | Holds |
|---|---|
| `lib.rs` | what a program hands in, the schema and its asks, a type's code, the definitions a file is read into |
| `load.rs` | reading the files, joining them, comparing them, and the lookup tables |
| `check.rs` | the three checks, widening, and the records a record names |
| `refusal.rs` | a refusal as data, and its words |
| `value.rs` | the value of a property, and how one is read from stored bytes |

## 2. How a schema is made

1. The keys to keep are held against the known ones: a known key named there is a fault, since it would be read and
   the program would wait for it in vain.
2. Each file is read into definitions. serde puts every key a definition does not know into its `kept`; whatever is found
   there and was not named is refused, with the place it stands at.
3. Each file is joined to those before it, and the file each name was first declared in is noted.
4. The whole is compared with itself (interface 2, section 5). Only now, so that a link type may name a record type of
   a later file.
5. For each type: its required, default, indexed and full-text properties are listed. The paired links, the codes both
   ways and the full-text mark are made. No later ask walks a definition for these.

## 3. The checks

A check is a walk over the lists of step 5 and then over the properties given, which are in sorted order already, so the
order of the refusals costs no sort. Nothing is allocated for a record that fits beyond what it is given and its
defaults.

A refusal's words are made with it. A record that is refused is rare, and the words are then wanted; and a module
between `schema` and the program passes a refusal on without knowing whose words it carries.

**A value is read by hand** (flo2-core, 2026-12-15). serde's derived reading of an enum without tags tries each kind in turn and
writes an error for each that does not fit. Every property of every record read passes through here; the reading by hand
took a little over a third of the time, gives the same value for every input, and `tests/decoding_a_value.rs` holds both.

## 4. Choices

| # | Choice | What was chosen | Why |
|---|---|---|---|
| S1 | When the files are read | once, when the program starts. The program does it, and keeps the schema | a module with a schema of its own could serve one program only |
| S2 | The YAML reader | `serde_yaml_ng` | as before the move |
| S3 | A type's code | the first 8 bytes of the SHA-256 of its name; two alike stop the start | the same in every store and build, with no table to keep |
| S4 | Names in a map and in a record's properties | sorted | the same record is written as the same bytes |
| S5 | The type names a program's code uses | not here | they are the program's |
| S6 | Keys no module reads | kept for a program that names them, else refused | see M1 |
| M1 | Keys only one program uses | the program names them, and gets their values unread | two programs' files share about half of their keys. Knowing all of them would make this module know both programs; passing over the rest would let a misspelt key go unseen |
| M2 | Which keys are known here | those a module of this repository acts on, and `description` | it is a rule one can apply to the next key |
| M3 | What differs between programs | the keys to keep and the words of a refusal are settings; the rest are rules every program lives with | each other difference went away on looking: a rule does nothing where no file uses its key, and widening is a function one calls or does not |
| M4 | A refusal | data, with the words added by the program's function | the words were read by one program's callers and could not change; reading data back out of words is worse than carrying it |
| M5 | The version of a schema | the list of the files' versions | a program with one version can compare them; one with a version for each file could not take them apart again |
| M6 | A later file's link ends | allowed as well | passing over them, as flo2-core did, hides what a file says; no file of flo2-core's declares a link type twice, so nothing changed there |

## 5. Threads, memory and disk

A schema is read by any number of threads and changed by none. It holds its definitions and tables once. It reads no disk.

## 6. Where it came from

flo2-core's `crates/schema` at its commit 33d70e0, which came from reflow2 0.105.0 (`foundation/core/schema.rs` and
`value.rs`). `value.rs` moved as it was, with one ask more (`read_as`). `load.rs` and `check.rs` were written again for section
4's M1 to M6; `refusal.rs` is new. flo2-core keeps its 11 files, the names of their types, the description of the schema its tool
answers with, the words of its refusals, and the arithmetic of dates.
