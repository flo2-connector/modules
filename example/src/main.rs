//! A bird notebook on the command line: what is written is kept in the folder `notebook`, beside where it is run.

mod notebook;

use std::process::ExitCode;

use graph::Place;
use notebook::{Failure, Notebook};

const HOW: &str = "bird <id> <name> <looks>
describe <bird> <looks>
place <id> <name>
saw <bird> <place> <date> <how many> <notes>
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
    // The records are in `kept`, and the search index beside it, in `kept.search`.
    let notebook = Notebook::open(&Place::Folder("notebook/kept".into()))?;
    let said = answer(&notebook, words);
    // Closed whatever was answered, before the program ends.
    notebook.close()?;
    said
}

fn answer(notebook: &Notebook, words: &[&str]) -> Result<String, Failure> {
    match words {
        ["bird", id, name, looks] => notebook.add_bird(id, name, looks)?,
        ["describe", bird, looks] => notebook.describe(bird, looks)?,
        ["place", id, name] => notebook.add_place(id, name)?,
        ["saw", bird, place, date, how_many, notes] => {
            notebook.saw(bird, place, date, how_many.parse()?, notes)?
        }
        ["show", bird] => return notebook.show(bird),
        ["find", words] => return notebook.find(words),
        _ => return Err(HOW.into()),
    }
    Ok("kept\n".into())
}
