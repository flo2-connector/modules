//! What `docs/a-program-of-your-own.md` shows is what is here. A block of the page under `<!-- example/<file> -->` is
//! that file, word for word; in its `Cargo.toml` alone the modules are named in this repository, where here they are
//! beside it. The commands of the page's `console` block are run, in order, and answer what stands under them.

use std::path::Path;
use std::process::Command;

const PAGE: &str = include_str!("../../docs/a-program-of-your-own.md");

/// Each fenced block of the page: the line before it, the language it is marked with, and its text.
fn blocks() -> Vec<(&'static str, &'static str, String)> {
    let mut out = Vec::new();
    let mut before = "";
    let mut lines = PAGE.lines();
    while let Some(line) = lines.next() {
        if let Some(language) = line.strip_prefix("```") {
            let text = lines.by_ref().take_while(|l| *l != "```");
            out.push((before, language, text.map(|l| format!("{l}\n")).collect()));
        }
        before = line;
    }
    out
}

#[test]
fn each_file_on_the_page_is_the_file_here() {
    let mut shown = Vec::new();
    for (before, language, text) in blocks() {
        let named = before.strip_prefix("<!-- example/");
        let Some(file) = named.and_then(|l| l.strip_suffix(" -->")) else {
            assert!(
                ["sh", "console"].contains(&language),
                "a block of `{language}` is of no file here: it could say anything\n{text}"
            );
            continue;
        };
        let here = Path::new(env!("CARGO_MANIFEST_DIR")).join(file);
        let here = std::fs::read_to_string(here).expect("a file the page shows");
        assert_eq!(text, as_the_page_has_it(file, &here), "{file}");
        shown.push(file);
    }
    shown.sort_unstable();
    assert_eq!(
        shown,
        ["Cargo.toml", "birds.yaml", "src/main.rs", "src/notebook.rs"],
        "the page shows every file of the program, each once"
    );
}

/// `{ path = "../crates/graph" }` as somebody outside this repository writes it.
fn as_the_page_has_it(file: &str, here: &str) -> String {
    if file != "Cargo.toml" {
        return here.to_string();
    }
    let outside = r#"git = "https://github.com/flo2-connector/modules", rev = "THE-COMMIT""#;
    let line = |line: &str| match line.split_once(r#"path = "../crates/"#) {
        Some((before, rest)) => {
            let (_, after) = rest.split_once('"').expect("the path ends");
            format!("{before}{outside}{after}\n")
        }
        None => format!("{line}\n"),
    };
    here.lines().map(line).collect()
}

/// The words of a command line, quotes taken off.
fn words(line: &str) -> Vec<String> {
    let apart = line.split('"').enumerate();
    apart
        .flat_map(|(i, part)| match i % 2 {
            0 => part.split_whitespace().map(str::to_string).collect(),
            _ => vec![part.to_string()],
        })
        .collect()
}

#[test]
fn the_commands_on_the_page_answer_what_it_says() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("the-page");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a folder");

    let console: Vec<_> = blocks().into_iter().filter(|b| b.1 == "console").collect();
    let [(_, _, console)] = &console[..] else {
        panic!("the page has one `console` block");
    };
    let mut answered = String::new();
    for line in console.lines() {
        let Some(asked) = line.strip_prefix("$ cargo run -q -- ") else {
            continue;
        };
        // Each is a run of its own, so what one kept the next finds on the disk.
        let run = Command::new(env!("CARGO_BIN_EXE_bird-notebook"))
            .args(words(asked))
            .current_dir(&folder)
            .output()
            .expect("the program runs");
        answered += &format!("{line}\n");
        answered += &String::from_utf8(run.stdout).expect("text");
        answered += &String::from_utf8(run.stderr).expect("text");
    }
    assert_eq!(&answered, console);
    std::fs::remove_dir_all(&folder).expect("the folder removed");
}
