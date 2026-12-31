# modules

Rust modules that more than one program is built from. Each is a black box: it has one job, an interface document
that says everything that crosses its boundary, and a small design of its own. A program is a recipe of them: it
names the modules it uses and their version in its `Cargo.toml`, and joins them in its own code.

| Module | Job | Interface | Inside | Uses |
|---|---|---|---|---|
| [`store`](crates/store) | keeps keyed values, commits a batch whole or not at all, and gives a point-in-time view to read from; in memory or on RocksDB | [interface 1](docs/interfaces/01-storage.md) | [detailed design 1](docs/detailed-design/01-store.md) | no module |
| [`schema`](crates/schema) | reads the schema files a program hands it, and checks one record or link against the types they declare; it holds no file and names no type | [interface 2](docs/interfaces/02-schema.md) | [detailed design 2](docs/detailed-design/02-schema.md) | no module |
| [`graph`](crates/graph) | the records and links of one design: read them as of one commit, or write them in one batch, checked by the schema and by the rules a program registers, with a list of what each commit changed | [3](docs/interfaces/03-read-view-and-write-batch.md), [4](docs/interfaces/04-a-kinds-rules.md), [5](docs/interfaces/05-list-of-changes.md) | [detailed design 3](docs/detailed-design/03-graph.md) | `schema`, `store` |
| [`views`](crates/views) | results worked out from the records and links, kept, and moved forward at each commit: counts, neighbours, what is withdrawn, a network of the records and its centrality measure, the ids that lead to a record by chains of links | [interface 14](docs/interfaces/14-derived-results.md) | [detailed design 4](docs/detailed-design/04-views.md) | `graph` |
| [`search`](crates/search) | full-text search over the prose of one design's records, in step behind the writer: hits by score with their records and linked records, and the records that read like a text about to be written | [interface 15](docs/interfaces/15-text-search.md) | [detailed design 5](docs/detailed-design/05-search.md) | `graph`, `views` |
| [`calc`](crates/calc) | works out a calculation exactly, with its units, shows its formula and working, and writes it as text that can be run again | [interface 19](docs/interfaces/19-a-calculation.md) | [detailed design 16](docs/detailed-design/16-calc.md) | no module |

All but `calc` come from [flo2-core](https://github.com/flo2-connector/flo2-core); `calc` is the everyday part of the helper
[flo2-calc](https://github.com/flo2-connector/flo2-calc), in Rust. The interface documents have flo2-core's numbers, so they
have gaps here.

## Two kinds of module

The modules above are **built in**: crates a program is built with. The other kind is **called beside**: a **helper**,
a program of its own that another calls while it runs, such as [flo2-calc](https://github.com/flo2-connector/flo2-calc),
an exact calculator that does more than `calc`. A helper can be down, slow or out of date while the program runs; a built-in module cannot. So a
program lists the two apart. No helper's code is kept here.
[What a program may expect of a helper](docs/helper-standard.md) is, once, for every program and every helper.

## Using a built-in module

**To start a program of your own**, follow [this page](docs/a-program-of-your-own.md): from an empty folder to records
kept on the disk, read back and found by their words, with types of your own. The program it builds is in
[`example/`](example).

Name a module at a full commit id:

```toml
[dependencies]
store = { git = "https://github.com/flo2-connector/modules", rev = "<the full commit id>", features = ["rocksdb"] }
```

Take every module of this repository at the same commit: a module here is tested with the others as they stand
beside it. Without the `rocksdb` feature `store` and `graph` keep their values in memory only, and build without
RocksDB's C++ compile. Each module ships a stand-in where it can be stood in for, behind the feature `stand-in`: turn it on under
`[dev-dependencies]`, and a program tests its own modules with nothing real below them.

## Working on one

```sh
cargo test --workspace                 # without RocksDB: quick
cargo test --workspace --all-features  # with it: the first build is slow
cargo test --manifest-path example/Cargo.toml  # the example program, a project of its own, with RocksDB
```

[AGENTS.md](AGENTS.md) holds the rules, for people and for coding agents.

Licensed under the [Apache License, Version 2.0](LICENSE). See [NOTICE](NOTICE).
