//! The records whose words a program keeps out of the index (`Definitions::left_out`; choice M2), and the plainest
//! definitions. Here a diary whose `sealed` holds any text is left out. Each check runs on the stand-ins
//! (`<check>::in_memory`), and on an open design over RocksDB (`<check>::on_rocksdb`) with the `rocksdb` feature.

mod common;

use common::{
    Backend, Fixture, Open, batch, definitions, ids, on_both_backends, props, write_recipe,
};
use graph::Record;
use search::{Definitions, SearchResult, Why};

fn sealed(record: &Record) -> bool {
    let seal = record.properties.get("sealed").and_then(|v| v.as_str());
    seal.is_some_and(|text| !text.is_empty())
}

fn leaving_out_the_sealed() -> Definitions {
    Definitions {
        left_out: Some(sealed),
        ..definitions()
    }
}

/// Write one page of a diary in a batch of its own, `seal` being what its `sealed` holds.
fn write_page(open: &Open, id: &str, page: &str, seal: &str) {
    let mut b = batch(&open.design);
    let given = props(&[("name", "Page"), ("page", page), ("sealed", seal)]);
    b.put_record("Diary", id, given);
    b.commit();
}

fn found(open: &Open, words: &str) -> SearchResult {
    let view = open.design.view();
    open.search.search(&*view, words, None, 10, None).unwrap()
}

fn whys(found: &SearchResult) -> Vec<Why> {
    found.rebuilt.iter().map(|r| r.why.clone()).collect()
}

/// Taken in from a list: the words of a record left out find nothing, neither in a search nor among the records that
/// read alike, and its document is counted, so an empty search does not take the index for one that is short.
fn a_record_left_out_is_found_by_no_word_and_is_still_counted(backend: Backend) {
    let fixture = Fixture::new(backend, "left-out");
    let open = fixture.make_with(leaving_out_the_sealed());
    assert_eq!(whys(&found(&open, "anything")), [Why::New]);
    write_page(&open, "diary:open", "Plums by the garden wall.", "");
    write_page(&open, "diary:shut", "Plums by the garden wall.", "wax");

    let plums = found(&open, "plums garden");
    assert_eq!(ids(&plums), ["diary:open"]);
    assert_eq!(plums.searched, 2, "each has a document");
    assert!(plums.stale.is_empty());
    let view = open.design.view();
    let alike = open.search.read_alike(&*view, "plums on a wall", 10, &[]);
    let alike: Vec<String> = alike.unwrap().alike.into_iter().map(|a| a.id).collect();
    assert_eq!(alike, ["diary:open"]);

    let nothing = found(&open, "quicksilver");
    assert!(nothing.hits.is_empty() && nothing.rebuilt.is_empty());
    assert_eq!(open.search.rebuilds(), 1, "only the new index was built");
}

/// A record loses its words with the write that has it left out, and has them again with the write that does not.
fn a_record_that_comes_to_be_left_out_loses_its_words_with_that_write(backend: Backend) {
    let fixture = Fixture::new(backend, "comes-to-be-left-out");
    let open = fixture.make_with(leaving_out_the_sealed());
    let page = "Rain over the copper pans.";
    for (seal, expected) in [("", 1), ("wax", 0), ("", 1)] {
        write_page(&open, "diary:one", page, seal);
        let copper = found(&open, "copper pans");
        assert_eq!(copper.hits.len(), expected, "sealed with {seal:?}");
        assert_eq!(copper.searched, 1, "sealed with {seal:?}");
    }
    assert_eq!(open.search.rebuilds(), 1, "each write was taken in");
}

/// An index built again leaves out the same records.
fn an_index_built_again_holds_no_word_of_a_record_left_out(backend: Backend) {
    let fixture = Fixture::new(backend, "left-out-again");
    let open = fixture.make_with(leaving_out_the_sealed());
    write_page(&open, "diary:open", "A kestrel over the salt.", "");
    write_page(&open, "diary:shut", "A kestrel over the salt.", "wax");
    let closed = fixture.close(open);
    std::fs::remove_dir_all(fixture.index_folder()).unwrap();

    let open = fixture.reopen_with(closed, leaving_out_the_sealed());
    let kestrel = found(&open, "kestrel");
    assert_eq!(whys(&kestrel), [Why::New]);
    assert_eq!(
        (ids(&kestrel), kestrel.searched),
        (vec!["diary:open".to_string()], 2)
    );
}

/// The plainest definitions: every record's words are searched, whatever it holds, and a hit has no linked records.
fn the_plainest_definitions_leave_nothing_out_and_link_nothing(backend: Backend) {
    let fixture = Fixture::new(backend, "plainest");
    let open = fixture.make_with(Definitions::default());
    write_page(&open, "diary:shut", "Moths at the lamp.", "wax");
    write_recipe(&open.design, "recipe:one", "Lamp oil", "Not for eating.");
    write_recipe(&open.design, "recipe:two", "Wick", "Trim it.");
    let mut b = batch(&open.design);
    b.put_link("NEEDS", "recipe:one", "recipe:two");
    b.commit();
    let lamp = found(&open, "lamp");
    let mut named = ids(&lamp);
    named.sort();
    assert_eq!(named, ["diary:shut", "recipe:one"]);
    assert!(lamp.hits.iter().all(|h| h.linked.is_empty()));
}

on_both_backends!(
    a_record_left_out_is_found_by_no_word_and_is_still_counted,
    a_record_that_comes_to_be_left_out_loses_its_words_with_that_write,
    an_index_built_again_holds_no_word_of_a_record_left_out,
    the_plainest_definitions_leave_nothing_out_and_link_nothing,
);
