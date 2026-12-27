# What a program may expect of a helper

**Version 1, 2026-12-27.** This text changes only by changing this file, with a new version number and a line under
"Changes".

A **helper** is a program of its own that another program calls while it runs: a calculator, a CAD engine, a reader
of building models. This document says what any program that calls one may rely on, whichever program that is and
whichever helper it calls. A helper that meets it can be exchanged for another that does the same job, or a new one
added, and the program calling it learns nothing new.

It is one of two kinds of module:

| | Built in | Called beside (a helper) |
|---|---|---|
| What it is | a crate the program is built with | a program of its own, called while the other runs |
| Named by | the commit it is taken at | its version, or the image it runs from |
| Its interface | the functions it offers, in `docs/interfaces/` | the tools it serves, and this document |
| Where its code is | this repository | its own repository |
| Can it be missing | no: without it the program does not build | yes: it can be down, slow or out of date |

The last line is why the two are never told as one. A program that calls a helper has an answer ready for the day
the helper gives none.

Sections 1 to 3 are what a helper **must** meet. A program that needs more of its helpers, such as how they are
packed, what they may reach or how long an answer may be, says so in a document of its own, which points here for
the rest and does not repeat it.

## 1. How it is called

1. **It speaks the Model Context Protocol (MCP).** It answers `initialize`, offers tools, and serves `tools/list` and
   `tools/call`. Its own documentation says which transport it serves (its standard input and output, or HTTP) and
   which revisions of the protocol it answers.
2. **It names itself and its version, in two places that agree**: `serverInfo` in the answer to `initialize`, and in
   what it prints when started with `--version`. A helper reached over a network, which a caller cannot start, needs
   only the first.
3. **Every tool gives an input schema and says what it does**, and says whether it only reads or makes something to
   keep: in the tool's own `readOnlyHint`, or in the helper's documentation.
4. **It calls nothing of the program that calls it.** It is handed what it needs with each call. It works the same
   for a caller it has never met.
5. **What it keeps between two calls, it says.** A helper that holds one caller's work in memory says so, so that
   nobody lets two callers share it.
6. **A tool or an argument taken away or given another meaning is a new version that says so**, in the helper's own
   list of changes: which name, and what a caller does instead. Adding one is not such a change.

## 2. What an answer keeps

1. **A failing call gives its reason.** The answer carries `isError: true` and words that say what was wrong and, where
   the caller can mend it, which argument and how. "Error" alone is not a reason.
   (A Python server on the official MCP SDK 2.x raises `ToolError` with the reason; any other exception reaches the
   caller without it.)
2. **An unwelcome answer is not a failure.** A piece that does not pass its checks, a sum that cannot be done, a
   question with no solution: the call worked, so the answer comes without `isError`, and its first words say what the
   outcome is.
3. **The outcome is whole, however long the rest is.** The outcome is what a reader quotes and checks: the status or
   the refusal, the result with its unit and label, and the name and checksum of each file made. When an answer has to
   be shortened, everything else is shortened first, and the answer names what was left out and where it can be read.
4. **Nothing is guessed.** What the helper could not work out, or stopped before finishing, is said as that, never
   given as a result.
5. **A file it makes is handed over, and the answer names it.** The file is in the answer, or at an address or in a
   folder the caller gave for it. The helper never writes over a file the caller already has.

## 3. What a kept result carries

A caller may keep a result, in a design, a report or a repository, and rest a decision on it. Long after the
call, a reader who has only the kept file has to be able to tell what it is and whether it still holds. So a result
made to be kept carries, inside the file itself:

1. **What was computed**: the kind of result and the version of its format; what was asked; and the result, with its
   unit, and with a label where it is rounded, bounded or estimated. A result that is not finished says so.
2. **By which program and version**: the helper's, and that of each library whose own version can change the result.
3. **From what, with the values used**: every input, with the value and unit that went into the result.
   - When the caller said which record of its own an input came from, the result carries that reference as it was
     given. The helper does not look it up and does not judge it.
   - For an input that was a file: its name and the sha256 of its bytes. If the helper had changed its copy before
     working on it, the result says so.

Two things make that usable:

- **The answer gives the file's sha256**, or the file carries a checksum of its own content, so a changed copy is seen.
- **A result whose format changes gets a new format version**, and the helper says which older ones it still reads.

Some files cannot hold these facts, because their format is somebody else's: a mesh for a printer, a picture. Then a
report made in the same call carries them, and names the file with its sha256.

### What the caller does with it

The helper's part ends there. These are the caller's:

- **Linking** the kept result to what it supports.
- **Noticing that it is out of date.** The caller compares the values the result says it used with the values it
  holds now, and names a result whose inputs have moved as one to run again. Section 3.3 is what makes that
  possible without asking the helper.
- **Running it again**, with the helper as it is by then. The new result carries the version that made it.

## 4. How a helper shows that it meets this

It says so in its own README, naming this document and its version, with one line for any point it does not meet and
why. A caller may refuse a helper for such a line; a point missed and not named is a defect in the helper.

A caller tries at least this before it relies on a helper: `initialize`; `tools/list`; one call that answers; one call
that fails, whose reason arrives; and one kept result, read against section 3 with nothing but the file in hand.

## Changes

- **1, 2026-12-27.** First written. Sections 1 and 2 were already asked of helpers by one program that calls them.
  Section 3 had not been written anywhere.
