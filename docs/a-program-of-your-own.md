# A program of your own

This page starts at an empty folder and ends with a program of your own that keeps records on the disk, reads them back
and finds them by their words. It is built from four modules of this repository: [`schema`](../crates/schema),
[`graph`](../crates/graph), [`views`](../crates/views) and [`search`](../crates/search). `graph` brings `store` with it.

What it builds is a bird notebook: birds, places, and each time a bird was seen somewhere. The same program is in
[`example/`](../example), and is built and tested with the modules at every change. The files and the commands on this
page are held to it by a test.

## What you need

- Rust 1.99 or newer. This repository is tested on the version in [rust-toolchain.toml](../rust-toolchain.toml).
- A C++ compiler and libclang, for RocksDB, which keeps the records on the disk. On Debian or Ubuntu:
  `sudo apt install build-essential libclang-dev`.

## 1. Start a project

```sh
cargo new bird-notebook
cd bird-notebook
```

## 2. Name the modules

A program takes the modules at one commit of this repository, and takes them all at the same one. This gives the newest
commit's id:

```sh
git ls-remote https://github.com/flo2-connector/modules refs/heads/main
```

Put it in place of `THE-COMMIT`, all 40 characters. This is the whole of `Cargo.toml`:

<!-- example/Cargo.toml -->
```toml
[package]
name = "bird-notebook"
version = "0.1.0"
edition = "2024"
publish = false

[dependencies]
schema = { git = "https://github.com/flo2-connector/modules", rev = "THE-COMMIT" }
graph = { git = "https://github.com/flo2-connector/modules", rev = "THE-COMMIT", features = ["rocksdb"] }
views = { git = "https://github.com/flo2-connector/modules", rev = "THE-COMMIT" }
search = { git = "https://github.com/flo2-connector/modules", rev = "THE-COMMIT" }
```

The feature `rocksdb` keeps the records on the disk. Without it they are in memory and gone when the program ends, and
nothing of C++ is built.

## 3. Say what you keep

The types are yours, and the modules know none of them by name. They are in a file beside `Cargo.toml`, here
`birds.yaml`:

<!-- example/birds.yaml -->
```yaml
# What a bird notebook keeps: birds, places, and each time a bird was seen somewhere.
schema:
  name: birds
  version: 1
  node_types:
    Bird:
      properties:
        name: { type: string, required: true, fulltext: true }
        looks: { type: string, fulltext: true }
    Place:
      properties:
        name: { type: string, required: true, fulltext: true }
    Sighting:
      properties:
        date: { type: string, required: true }
        notes: { type: string, fulltext: true }
  edge_types:
    OF: { from: Sighting, to: Bird }
    AT: { from: Sighting, to: Place }
```

`node_types` are kinds of record, and `edge_types` are kinds of link, each with the kind of record it runs from and to.
A property marked `fulltext` is searched. Every key a schema file may hold is in
[interface 2](interfaces/02-schema.md#a-schema-file).

## 4. Put the modules together

This is `src/notebook.rs`, the only file that knows the modules:

<!-- example/src/notebook.rs -->
```rust
//! The notebook: the four modules put together, and what this program asks of them.

use std::error::Error;
use std::sync::LazyLock;
use std::time::Duration;

use graph::{
    Batch, Design, Expect, Identity, OpenMode, Place, Properties, Reader, Record, Schema, Settings,
    WriterFacts, props,
};
use search::{IndexPlace, Search};
use views::{Count, Views};

pub type Failure = Box<dyn Error>;

/// `schema` reads the program's own types, once.
static BIRDS: LazyLock<Schema> = LazyLock::new(|| {
    let file = ("birds.yaml", include_str!("../birds.yaml"));
    Schema::read(&[file], &schema::Settings::default()).expect("birds.yaml is a schema")
});

pub struct Notebook {
    design: Design,
    views: Views,
    search: Search,
}

impl Notebook {
    /// Open the notebook kept at `place`, or start one there.
    pub fn open(place: &Place) -> Result<Notebook, Failure> {
        // `graph` keeps the records and links. The id is this program's own, and never changes.
        let open = |mode| {
            let identity = Identity::new("bird-notebook", "My bird notebook");
            Design::open(Settings::new(&BIRDS), place, mode, Some(identity))
        };
        // Making a new one is refused where there is one already, and nothing there is touched.
        let design = open(OpenMode::MakeNew).or_else(|_| open(OpenMode::OpenExisting))?;
        // `views` and `search` are told of every commit. They are put in place before the first read or write.
        let views = Views::register(&design, views::Definitions::default())?;
        let found = search::Definitions {
            linked_types: vec!["OF".into(), "AT".into()],
            linked_at_most: 8,
            ..search::Definitions::default()
        };
        let search = Search::attach(&design, found, &IndexPlace::beside(place), views.clone())?;
        Ok(Notebook {
            design,
            views,
            search,
        })
    }

    /// Close it. Everything that holds the design is let go first: a store still held is not closed.
    pub fn close(self) -> Result<(), Failure> {
        self.search.let_go();
        let store = self
            .design
            .into_store()
            .map_err(|_| "the notebook is still in use")?;
        Ok(store.close()?)
    }

    /// Everything `write` does is one batch: all of it is kept, or none.
    fn write(
        &self,
        write: impl FnOnce(&mut Batch) -> Result<(), graph::GraphError>,
    ) -> Result<(), Failure> {
        let facts = WriterFacts::nobody("a notebook has one writer");
        let mut batch = self.design.batch(Duration::from_secs(5), facts)?;
        // On a refusal the batch is dropped here, and nothing of it is kept.
        write(&mut batch)?;
        batch.commit()?;
        Ok(())
    }

    pub fn add_bird(&self, id: &str, name: &str, looks: &str) -> Result<(), Failure> {
        let bird = props! { "name" => name, "looks" => looks };
        self.write(|batch| batch.put_record("Bird", id, bird, Expect::New).map(drop))
    }

    pub fn add_place(&self, id: &str, name: &str) -> Result<(), Failure> {
        let place = props! { "name" => name };
        self.write(|batch| batch.put_record("Place", id, place, Expect::New).map(drop))
    }

    /// One sighting: a record and its two links. A bird or a place the notebook does not hold is refused by `graph`,
    /// and the sighting is not kept either.
    pub fn saw(&self, bird: &str, place: &str, date: &str, notes: &str) -> Result<(), Failure> {
        let id = format!("{date}-{bird}-{place}");
        let sighting = props! { "date" => date, "notes" => notes };
        self.write(|batch| {
            batch.put_record("Sighting", &id, sighting, Expect::New)?;
            batch.put_link("OF", "Sighting", &id, "Bird", bird, Properties::new())?;
            batch.put_link("AT", "Sighting", &id, "Place", place, Properties::new())?;
            Ok(())
        })
    }

    /// A bird, and where it was seen: records read by their id and along their links, all as of one commit.
    pub fn show(&self, id: &str) -> Result<String, Failure> {
        let view = self.design.view();
        let bird = view
            .record("Bird", id)?
            .ok_or_else(|| format!("there is no bird `{id}`"))?;
        let mut said = format!("{}: {}\n", text(&bird, "name"), text(&bird, "looks"));
        for sighting in view.links_in(id, Some("OF"))? {
            let sighting = sighting?.from;
            let Some(seen) = view.record("Sighting", &sighting)? else {
                continue;
            };
            for place in view.links_out(&sighting, Some("AT"))? {
                if let Some(place) = view.record("Place", &place?.to)? {
                    let (date, notes) = (text(&seen, "date"), text(&seen, "notes"));
                    said += &format!("  {date}, {}: {notes}\n", text(&place, "name"));
                }
            }
        }
        Ok(said)
    }

    /// The records whose words match, the best first, each with what it is linked to.
    pub fn find(&self, words: &str) -> Result<String, Failure> {
        let view = self.design.view();
        let found = self.search.search(&view, words, None, 5, None)?;
        let mut said = String::new();
        for hit in found.hits {
            said += &format!("{} {}", hit.record_type, hit.id);
            for linked in &hit.linked {
                said += &format!(", {} {}", linked.link_type(), linked.other());
            }
            said += "\n";
        }
        // `views` keeps the counts, and moves them forward at each commit.
        let birds = self.views.count(&view, Count::Records("Bird"))?;
        let sightings = self.views.count(&view, Count::Records("Sighting"))?;
        said += &format!("in the notebook: birds {birds}, sightings {sightings}\n");
        Ok(said)
    }
}

/// A property that is text, or nothing.
fn text<'r>(record: &'r Record, property: &str) -> &'r str {
    record
        .properties
        .get(property)
        .and_then(|value| value.as_str())
        .unwrap_or_default()
}
```

## 5. Give it a way in

This is `src/main.rs`:

<!-- example/src/main.rs -->
```rust
//! A bird notebook on the command line: what is written is kept in the folder `notebook`, beside where it is run.

mod notebook;

use std::process::ExitCode;

use graph::Place;
use notebook::{Failure, Notebook};

const HOW: &str = "bird <id> <name> <looks>
place <id> <name>
saw <bird> <place> <date> <notes>
show <bird>
find <words>";

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match run(&words) {
        Ok(said) => {
            print!("{said}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

fn run(words: &[&str]) -> Result<String, Failure> {
    let notebook = Notebook::open(&Place::Folder("notebook/kept".into()))?;
    let said = answer(&notebook, words);
    // Closed whatever was answered, before the program ends.
    notebook.close()?;
    said
}

fn answer(notebook: &Notebook, words: &[&str]) -> Result<String, Failure> {
    match words {
        ["bird", id, name, looks] => notebook.add_bird(id, name, looks)?,
        ["place", id, name] => notebook.add_place(id, name)?,
        ["saw", bird, place, date, notes] => notebook.saw(bird, place, date, notes)?,
        ["show", bird] => return notebook.show(bird),
        ["find", words] => return notebook.find(words),
        _ => return Err(HOW.into()),
    }
    Ok("kept\n".into())
}
```

## 6. Run it

```sh
cargo build
```

The first build takes several minutes, nearly all of it RocksDB. Then:

```console
$ cargo run -q -- bird robin "European robin" "Orange breast and face, brown back"
kept
$ cargo run -q -- place mill "The old mill"
kept
$ cargo run -q -- saw robin mill 2026-05-02 "Singing on the water wheel"
kept
$ cargo run -q -- saw robin harbour 2026-05-03 "On a mooring post"
there is no Place 'harbour'
$ cargo run -q -- show robin
European robin: Orange breast and face, brown back
  2026-05-02, The old mill: Singing on the water wheel
$ cargo run -q -- find "singing on a wheel"
Sighting 2026-05-02-robin-mill, AT mill, OF robin
in the notebook: birds 1, sightings 1
$ cargo run -q -- find "orange breast"
Bird robin, OF 2026-05-02-robin-mill
in the notebook: birds 1, sightings 1
```

The fourth is refused: the notebook holds no such place, so neither the sighting nor its links are kept. Each command is
a run of its own, so what `show` and `find` answer was read from the disk.

## What each module does here

| Module | What it does | Where it shows |
|---|---|---|
| `schema` | reads `birds.yaml`, and says what a record or a link may be | `required`, `from` and `to` in `birds.yaml`: a bird with no `name`, or an `AT` link to a bird, is refused |
| `graph` | keeps records and links, reads them as of one commit, and writes a batch whole or not at all | `write`, `saw`, `show` |
| `views` | keeps results that would be slow to work out each time, and moves them forward at each commit | the counts under `find`; the links beside each hit |
| `search` | finds records by the words in them | `find` |

## Making it yours

1. Write your own schema file in place of `birds.yaml`, with `name` and types of your own, and change the name in both
   places in `BIRDS`.
2. Give `Identity::new` an id of your own. It is written into the store when it is made, and a store with another id is
   refused.
3. Change the names of types and properties in `add_bird`, `add_place`, `saw` and `show`, and the links beside a hit
   in `linked_types`.

Changing the schema once there are records: raise its `version`. A store written under a newer version than the
program's is refused, and left as it was.

## What to hold to

- **Register before the first read or write.** `Views::register` and `Search::attach` come straight after the design is
  opened. After the first view or batch they are refused.
- **Close by name.** Let go of everything that holds the design, take the store back with `into_store`, and close it
  before `main` returns. A store closed on another thread as a program ends can abort it.
- **One program at a time holds a store.** A second one is refused until the first has closed it.
- **Test on memory.** `Place::Memory` in place of `Place::Folder` keeps nothing on the disk, and the rest is the same.

What crosses each module's boundary is in its interface document, linked from the [README](../README.md).
