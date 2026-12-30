//! The notebook: the four modules put together, and what this program asks of them.

use std::error::Error;
use std::sync::LazyLock;
use std::time::Duration;

use graph::{
    Batch, Design, Expect, Identity, OpenMode, Place, Properties, Reader, Record, Schema, Settings,
    WriterFacts, props,
};
use search::{IndexPlace, Search};
use views::{Count, Direction, Views};

pub type Failure = Box<dyn Error>;

/// `schema` reads the program's own types, once.
static BIRDS: LazyLock<Schema> = LazyLock::new(|| {
    let file = ("birds.yaml", include_str!("../birds.yaml"));
    Schema::read(&[file], &schema::Settings::default()).expect("the schema reads")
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

    /// Change one property of a bird that is there. The others stay as they are.
    pub fn describe(&self, id: &str, looks: &str) -> Result<(), Failure> {
        let set = props! { "looks" => looks };
        self.write(|batch| batch.change_record("Bird", id, set, &[]).map(drop))
    }

    /// One sighting: a record and its two links. A bird or a place the notebook does not hold is refused by `graph`,
    /// and the sighting is not kept either.
    pub fn saw(
        &self,
        bird: &str,
        place: &str,
        date: &str,
        how_many: i64,
        notes: &str,
    ) -> Result<(), Failure> {
        let id = format!("{date}-{bird}-{place}");
        let sighting = props! { "date" => date, "how_many" => how_many, "notes" => notes };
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
                    let how_many = seen.properties.get("how_many").and_then(|n| n.as_i64());
                    let (how_many, place) = (how_many.unwrap_or_default(), text(&place, "name"));
                    said += &format!("  {date}, {place}, {how_many} seen: {notes}\n");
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
                // `->` for a link that leaves the hit, `<-` for one that enters it.
                let way = match linked.direction {
                    Direction::Out => "->",
                    Direction::In => "<-",
                };
                said += &format!(", {} {way} {}", linked.link_type(), linked.other());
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
