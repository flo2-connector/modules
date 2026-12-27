//! A shared module names nothing of a design: no record type, no link type and no status word.
//!
//! A module is fit to be shared when it can serve a program whose records are of other kinds. So this file reads each
//! module's source, by Rust's own tokens, and holds it against `checks/words-of-a-design.txt`. It fails on:
//!
//! - a string literal that is exactly one of the words;
//! - an identifier that is a record type or a link type, as a type is written (`DesignRule`) or as a constant is
//!   (`DESIGN_RULE`).
//!
//! What a module needs all the same is in [`EXCEPTIONS`], each with its reason. An exception nothing uses any more
//! fails too, so the list only holds what is true.
//!
//! Read: every `.rs` file under a module's `src/`. Not read: code built only for tests (an item under `#[cfg(test)]` or
//! `#[test]`), comments and attributes. A longer text that holds a word is not the word, and a name made of a word and
//! something else (`add_requirement`) is not caught: this shows a module knows none of the types, not that it was
//! never thought of for a design.
//!
//! To ask it of a module that has not moved here yet, name the folder that holds the modules:
//! `MODULES_FOLDER=/path/to/crates cargo test -p checks --test names_nothing_of_a_design -- --ignored --nocapture`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use proc_macro2::{Delimiter, TokenStream, TokenTree};

/// A module, an identifier it names that is also a type of a design, and why it may. The word in a string literal has
/// no exception here: it is found as `"Release"`, with its quotes.
const EXCEPTIONS: &[(&str, &str, &str)] = &[
    (
        "graph",
        "Release",
        "`Ordering::Release` of the standard library, on whether a design is held in memory",
    ),
    (
        "store",
        "Release",
        "`Ordering::Release` of the standard library, on the last commit number",
    ),
    (
        "store",
        "Snapshot",
        "a snapshot of RocksDB, which a view of the store holds",
    ),
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("checks sits one folder below the workspace root")
        .to_path_buf()
}

#[derive(Default)]
struct Words {
    /// Each word as it stands in a string literal.
    literals: BTreeSet<String>,
    /// Each form of a type's name an identifier may take, with the word it stands for.
    identifiers: BTreeMap<String, String>,
}

/// `DesignRule` as a constant is written: `DESIGN_RULE`.
fn as_a_constant(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() && !out.is_empty() {
            out.push('_');
        }
        out.push(c.to_ascii_uppercase());
    }
    out
}

fn words(text: &str) -> Words {
    let mut out = Words::default();
    let mut section = "";
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name;
            continue;
        }
        out.literals.insert(line.to_string());
        if section.ends_with("record types") {
            out.identifiers.insert(line.to_string(), line.to_string());
            out.identifiers
                .insert(as_a_constant(line), line.to_string());
        } else if section.ends_with("link types") {
            out.identifiers.insert(line.to_string(), line.to_string());
        } else {
            assert!(
                section.ends_with("status words"),
                "`{line}` stands under [{section}], which is no section this reads"
            );
        }
    }
    out
}

/// Whether an attribute's tokens keep what follows for tests alone: `test`, or `cfg(test)`.
fn for_tests_only(attribute: &TokenStream) -> bool {
    let text: String = attribute.to_string().split_whitespace().collect();
    text == "test" || text == "cfg(test)"
}

/// Every word the tokens name, with its line.
fn named(tokens: TokenStream, words: &Words, out: &mut Vec<(String, usize)>) {
    let tokens: Vec<TokenTree> = tokens.into_iter().collect();
    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i] {
            TokenTree::Punct(p) if p.as_char() == '#' => {
                let mut at = i + 1;
                if matches!(tokens.get(at), Some(TokenTree::Punct(p)) if p.as_char() == '!') {
                    at += 1;
                }
                if let Some(TokenTree::Group(g)) = tokens.get(at)
                    && g.delimiter() == Delimiter::Bracket
                {
                    i = at + 1;
                    if for_tests_only(&g.stream()) {
                        // The item it stands on ends at its body or its semicolon.
                        while let Some(token) = tokens.get(i) {
                            i += 1;
                            match token {
                                TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => break,
                                TokenTree::Punct(p) if p.as_char() == ';' => break,
                                _ => {}
                            }
                        }
                    }
                    continue;
                }
            }
            TokenTree::Group(g) => named(g.stream(), words, out),
            TokenTree::Ident(ident) => {
                if let Some(word) = words.identifiers.get(&ident.to_string()) {
                    out.push((word.clone(), ident.span().start().line));
                }
            }
            TokenTree::Literal(literal) => {
                if let Ok(text) = syn::parse_str::<syn::LitStr>(&literal.to_string())
                    && words.literals.contains(&text.value())
                {
                    out.push((format!("{:?}", text.value()), literal.span().start().line));
                }
            }
            TokenTree::Punct(_) => {}
        }
        i += 1;
    }
}

fn named_in(text: &str, words: &Words) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    named(
        text.parse().expect("a source file is Rust"),
        words,
        &mut out,
    );
    out
}

fn sources(folder: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display())) {
        let path = entry.expect("a folder can be listed").path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
    out.sort();
}

/// Every word each module names: the module, the word, and where.
fn of_every_module(crates: &Path) -> Vec<(String, String, String)> {
    let list = fs::read_to_string(root().join("checks/words-of-a-design.txt")).expect("the words");
    let words = words(&list);
    let mut found = Vec::new();
    let mut read = 0;
    for entry in fs::read_dir(crates).expect("the folder of the modules") {
        let folder = entry.expect("a module can be listed").path();
        if !folder.join("Cargo.toml").is_file() {
            continue;
        }
        let module = folder.file_name().unwrap().to_string_lossy().into_owned();
        let mut files = Vec::new();
        sources(&folder.join("src"), &mut files);
        for file in files {
            read += 1;
            let text = fs::read_to_string(&file).unwrap();
            for (word, line) in named_in(&text, &words) {
                let place = file.strip_prefix(&folder).unwrap().display();
                found.push((module.clone(), word, format!("{module}/{place}:{line}")));
            }
        }
    }
    assert!(read > 0, "no source was read under {}", crates.display());
    found.sort();
    found
}

#[test]
fn no_shared_module_names_a_type_or_a_status_of_a_design() {
    let found = of_every_module(&root().join("crates"));
    let mut wrong: Vec<String> = found
        .iter()
        .filter(|(m, w, _)| !EXCEPTIONS.iter().any(|(em, ew, _)| em == m && ew == w))
        .map(|(_, word, place)| format!("{place} names {word}"))
        .collect();
    for (module, word, _) in EXCEPTIONS {
        if !found.iter().any(|(m, w, _)| m == module && w == word) {
            wrong.push(format!(
                "`{module}` no longer names `{word}`: take its exception out"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "a shared module knows nothing of a design. Move what needs the word up into the program, or say in \
         EXCEPTIONS why the module needs it:\n{}",
        wrong.join("\n")
    );
}

/// Prints what the modules of another folder name, for a module on its way here.
#[test]
#[ignore = "reads the folder MODULES_FOLDER names, and checks nothing"]
fn print_what_the_modules_of_another_folder_name() {
    let folder = std::env::var("MODULES_FOLDER").expect("MODULES_FOLDER names a folder of modules");
    for (_, word, place) in of_every_module(Path::new(&folder)) {
        println!("{place}: {word}");
    }
}

#[test]
fn a_type_a_constant_and_a_status_word_are_caught_and_what_is_for_tests_is_not() {
    let words = words(
        "[record types]\nDesignRule\nRequirement\n[link types]\nDEPENDS_ON\n[status words]\naccepted\n",
    );
    let text = r##"
        //! A Requirement in a comment is not read.
        #[doc = "Requirement"]
        fn a() { let x = "Requirement"; }
        fn b() { call(DESIGN_RULE, [link::DEPENDS_ON]); }
        fn c(rule: DesignRule) { if s == r#"accepted"# {} }
        fn d() { let y = "a Requirement was accepted"; add_requirement(accepted); }
        #[cfg(test)]
        mod tests { fn e() { let z = "Requirement"; } }
        #[cfg(test)]
        mod more;
        fn f() { let last = "DEPENDS_ON"; }
    "##;
    let found: Vec<String> = named_in(text, &words).into_iter().map(|(w, _)| w).collect();
    assert_eq!(
        found,
        [
            "\"Requirement\"",
            "DesignRule",
            "DEPENDS_ON",
            "DesignRule",
            "\"accepted\"",
            "\"DEPENDS_ON\""
        ]
    );
}
