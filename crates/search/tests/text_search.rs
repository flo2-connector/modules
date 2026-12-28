//! The checks of interface 15 (`docs/interfaces/15-text-search.md`), section 8, that are `search`'s own, and the
//! ask "records that read like this text" (detailed design 5, choice T5). Each runs on the
//! stand-ins `graph` and `views` ship (`<check>::in_memory`), and on `graph`'s open design over RocksDB
//! (`<check>::on_rocksdb`) with `search`'s `rocksdb` feature.

mod common;

use std::collections::BTreeSet;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use common::{
    Backend, Fixture, LONG, OpenGate, batch, ids, on_both_backends, recipe, wait_until,
    write_recipe,
};
use graph::{ReadCounter, ReadKind};
use search::BatchRecord;
use views::Results as _;
use views::stand_in::StandInResults;

/// Interface 15, section 8: "A search reads a hit's linked records without a link scan of its own (read counter)".
/// Every link read a search makes is one `views`' neighbours makes for its hits, along the link types handed in;
/// a link of another type is not read along; and a hit carries at most 8.
fn a_hit_reads_its_linked_records_from_views_with_no_link_read_of_its_own(backend: Backend) {
    let fixture = Fixture::new(backend, "linked");
    let open = fixture.make();
    let mut b = batch(&open.design);
    b.put_record("Recipe", "recipe:pump", recipe("Pump", "The pump starts."));
    b.put_record(
        "Recipe",
        "recipe:pipe",
        recipe("Pipe", "The pipe holds water."),
    );
    for i in 0..10 {
        let id = format!("recipe:part-{i}");
        b.put_record("Recipe", &id, recipe("Part", "A part."));
        b.put_link("NEEDS", "recipe:pump", &id);
    }
    b.put_link("CLASHES_WITH", "recipe:pipe", "recipe:pump");
    b.put_link("SUITS", "recipe:pipe", "recipe:pump");
    b.commit();
    open.search
        .search(&*open.design.view(), "pump", None, 10, None)
        .unwrap();

    let counter = ReadCounter::new();
    let view = open.design.counted(counter.clone());
    let found = open
        .search
        .search(&*view, "pump pipe", None, 10, None)
        .unwrap();
    assert_eq!(ids(&found), ["recipe:pump", "recipe:pipe"]);

    let theirs = ReadCounter::new();
    let counted = open.design.counted(theirs.clone());
    let (definitions, results) = (common::definitions(), StandInResults::new());
    for hit in &found.hits {
        let mut expected = results
            .neighbours(&*counted, &hit.id, Some(&definitions.linked_types))
            .unwrap();
        expected.truncate(8);
        assert_eq!(hit.linked, expected);
    }
    for kind in [
        ReadKind::LinksOut,
        ReadKind::LinksIn,
        ReadKind::Link,
        ReadKind::LinksOfType,
    ] {
        assert_eq!(
            counter.get(kind),
            theirs.get(kind),
            "{kind:?}: no link read of the search's own"
        );
    }
    let pump = &found.hits[0].linked;
    assert_eq!(pump.len(), 8, "at most 8");
    assert_eq!(pump[0].link_type(), "NEEDS");
    assert!(
        pump.iter().all(|n| n.direction == views::Direction::Out),
        "outgoing first"
    );
    let pipe: Vec<(&str, &str)> = found.hits[1]
        .linked
        .iter()
        .map(|n| (n.link_type(), n.other()))
        .collect();
    assert_eq!(
        pipe,
        [("CLASHES_WITH", "recipe:pump")],
        "SUITS is not one of the link types handed in"
    );
}

/// Interface 15, section 8: "A write does not wait for the index: writes are committed while the index is stopped
/// with its writer open, and the next search waits for it and finds what was written." The index is stopped at a
/// gate, so no clock decides the check: a busy machine only makes it take longer.
fn a_write_does_not_wait_for_a_stopped_index_and_the_next_search_finds_it(backend: Backend) {
    let fixture = Fixture::new(backend, "stopped");
    let open = fixture.make();
    write_recipe(&open.design, "recipe:warm", "Warm", "Warm up.");
    open.search
        .search(&*open.design.view(), "warm", None, 10, None)
        .unwrap();
    open.search.wait_confirmed().unwrap();

    std::thread::scope(|scope| {
        let (design, search) = (&open.design, &open.search);
        search.gate(true);
        let _opened_again = OpenGate(search);
        // The first write rings the worker, which opens its writer and stops at the gate, under its lock.
        write_recipe(design, "recipe:stopped-0", "Stopped", "Written stopped0.");
        wait_until("the worker stopped at the gate", || {
            search.at_the_gate() == 1
        });

        let (done, written) = mpsc::channel();
        scope.spawn(move || {
            for i in 1..5 {
                write_recipe(
                    design,
                    &format!("recipe:stopped-{i}"),
                    "Stopped",
                    &format!("Written stopped{i}."),
                );
            }
            let _ = done.send(());
        });
        assert!(
            written.recv_timeout(LONG).is_ok(),
            "a write waited for the index, which is stopped at its gate"
        );
        assert_eq!(
            search.at_the_gate(),
            1,
            "the index was stopped all the while the four were written"
        );

        let (answered, answer) = mpsc::channel();
        scope.spawn(move || {
            let found = search
                .search(&*design.view(), "stopped4", None, 10, None)
                .unwrap();
            let _ = answered.send(ids(&found));
        });
        // An answer now would be one made without the lists the stopped worker holds. Waiting here can only let
        // a wrong answer arrive; it cannot fail a right one.
        assert!(
            matches!(
                answer.recv_timeout(Duration::from_millis(300)),
                Err(RecvTimeoutError::Timeout)
            ),
            "the search answered while the index was stopped: it did not wait for the lists being taken in"
        );
        search.gate(false);
        let found = answer
            .recv_timeout(LONG)
            .expect("the search answered once the index went on");
        assert_eq!(found, ["recipe:stopped-4"]);
    });
}

/// Interface 15, section 3: hits in order of score, each with its record as the view holds it; a hit the view
/// does not hold is `stale`; a type given narrows the hits; how many documents were searched.
fn a_search_answers_hits_by_score_each_with_its_record_and_says_how_many_it_searched(
    backend: Backend,
) {
    let fixture = Fixture::new(backend, "hits");
    let open = fixture.make();
    write_recipe(
        &open.design,
        "recipe:one",
        "Solar panel",
        "The solar panel faces south.",
    );
    write_recipe(&open.design, "recipe:two", "Panel", "The panel is mounted.");
    let mut b = batch(&open.design);
    b.put_record(
        "Draft",
        "draft:one",
        common::props(&[
            ("name", "Solar"),
            ("decision", "Solar is used."),
            ("status", "proposed"),
        ]),
    );
    b.commit();
    let before = open.design.view();

    let found = open
        .search
        .search(&*before, "solar panel", None, 10, None)
        .unwrap();
    assert_eq!(
        ids(&found)[0],
        "recipe:one",
        "the one record holding both words comes first"
    );
    assert_eq!(ids(&found).into_iter().collect::<BTreeSet<_>>().len(), 3);
    assert!(found.hits.windows(2).all(|w| w[0].score >= w[1].score));
    assert_eq!(found.hits[0].record_type, "Recipe");
    assert_eq!(
        found.hits[0].record,
        before.record("Recipe", "recipe:one").unwrap().unwrap()
    );
    assert_eq!((found.limit, found.searched), (10, 3));
    let narrowed = open
        .search
        .search(&*before, "solar panel", Some("Draft"), 10, None)
        .unwrap();
    assert_eq!(ids(&narrowed), ["draft:one"]);
    let limited = open
        .search
        .search(&*before, "solar panel", None, 1, None)
        .unwrap();
    assert_eq!(
        (ids(&limited), limited.limit),
        (vec!["recipe:one".to_string()], 1)
    );
    assert!(
        open.search
            .search(&*before, "?!", None, 10, None)
            .unwrap()
            .hits
            .is_empty()
    );

    let mut b = batch(&open.design);
    b.delete_record("Recipe", "recipe:two");
    b.commit();
    open.search
        .search(&*open.design.view(), "panel", None, 10, None)
        .unwrap();
    let on_the_older_view = open
        .search
        .search(&*before, "mounted", None, 10, None)
        .unwrap();
    assert!(on_the_older_view.hits.is_empty());
    let after = open.design.view();
    write_recipe(&open.design, "recipe:three", "Mounted", "Mounted later.");
    open.search.wait_confirmed().unwrap();
    let ahead = open
        .search
        .search(&*after, "mounted", None, 10, None)
        .unwrap();
    assert_eq!(
        (ahead.hits.len(), ahead.stale.clone()),
        (0, vec!["recipe:three".to_string()]),
        "the index is ahead of the view"
    );
}

/// Choice T5: the batch's own records are scored as they would be once committed. reflow2 0.105.0 committed them
/// into the index before the near-match check searched; the same records committed in a second design give the
/// scores to match. A record the batch changes stands in for its committed document.
fn a_batchs_own_records_score_as_they_would_once_committed(backend: Backend) {
    let committed: [(&str, &str, &str); 4] = [
        (
            "recipe:a",
            "Water tank",
            "The water tank holds two days of water.",
        ),
        (
            "recipe:b",
            "Water pump",
            "The pump moves water from the tank.",
        ),
        ("recipe:c", "Filter", "The filter cleans the water."),
        ("recipe:d", "Roof", "The roof sheds rain."),
    ];
    let in_the_batch: [(&str, &str, &str); 3] = [
        (
            "recipe:e",
            "Rain tank",
            "The rain tank collects water from the roof.",
        ),
        (
            "recipe:f",
            "Overflow",
            "The overflow takes water away from the tank.",
        ),
        (
            "recipe:c",
            "Filter",
            "The filter cleans rain water and tank water.",
        ),
    ];
    let text = "a tank that holds rain water";

    // reflow2's way: the batch's records committed too.
    let fixture = Fixture::new(backend, "near-committed");
    let theirs = fixture.make();
    let mut b = batch(&theirs.design);
    for (id, name, statement) in committed {
        b.put_record("Recipe", id, recipe(name, statement));
    }
    b.commit();
    theirs
        .search
        .search(&*theirs.design.view(), "water", None, 10, None)
        .unwrap();
    let mut b = batch(&theirs.design);
    for (id, name, statement) in in_the_batch {
        b.put_record("Recipe", id, recipe(name, statement));
    }
    b.commit();
    let expected = theirs
        .search
        .read_alike(&*theirs.design.view(), text, 12, &[])
        .unwrap()
        .alike;

    // Here: the batch open, its records handed in.
    let fixture = Fixture::new(backend, "near-batch");
    let ours = fixture.make();
    let mut b = batch(&ours.design);
    for (id, name, statement) in committed {
        b.put_record("Recipe", id, recipe(name, statement));
    }
    b.commit();
    ours.search
        .search(&*ours.design.view(), "water", None, 10, None)
        .unwrap();
    let mut b = batch(&ours.design);
    let mut records = Vec::new();
    for (id, name, statement) in in_the_batch {
        b.put_record("Recipe", id, recipe(name, statement));
        records.push(BatchRecord {
            record_type: "Recipe".into(),
            id: id.into(),
            values: vec![name.into(), statement.into()],
        });
    }
    let got = ours
        .search
        .read_alike(b.reader(), text, 12, &records)
        .unwrap()
        .alike;
    drop(b);

    let named =
        |alike: &[search::Alike]| -> Vec<String> { alike.iter().map(|a| a.id.clone()).collect() };
    assert_eq!(named(&got), named(&expected));
    for (g, e) in got.iter().zip(&expected) {
        assert!(
            (g.score - e.score).abs() <= 1e-4 * e.score.abs().max(1.0),
            "{}: {} against {}",
            g.id,
            g.score,
            e.score
        );
    }
    let from_batch: BTreeSet<&str> = got
        .iter()
        .filter(|a| a.from_batch)
        .map(|a| a.id.as_str())
        .collect();
    assert_eq!(
        from_batch,
        BTreeSet::from(["recipe:c", "recipe:e", "recipe:f"])
    );
    assert_eq!(
        got.iter().filter(|a| a.id == "recipe:c").count(),
        1,
        "the batch's recipe:c stands in for the committed one"
    );
}

/// Interface 15, section 6: among equal scores, hits are in order of record id, then type, so a limit keeps the same
/// ones on every index of a design. The same five records are written into two designs, one commit each, in opposite
/// orders; both give the one order, whole and cut short.
fn hits_of_equal_score_come_in_the_same_order_however_the_index_was_built(backend: Backend) {
    // The words of all five are alike, and so is how many there are, so the scores are.
    let expected = [
        ("a", "Draft"),
        ("a", "Recipe"),
        ("b", "Recipe"),
        ("c", "Draft"),
        ("d", "Recipe"),
    ];
    for (name, backwards) in [("ties", false), ("ties-backwards", true)] {
        let fixture = Fixture::new(backend, name);
        let open = fixture.make();
        let mut written = [3, 0, 4, 2, 1];
        if backwards {
            written.reverse();
        }
        for at in written {
            let (id, record_type) = expected[at];
            let mut b = batch(&open.design);
            let words = match record_type {
                "Draft" => common::props(&[
                    ("name", "Sluice"),
                    ("decision", "The sluice opens."),
                    ("status", "proposed"),
                ]),
                _ => recipe("Sluice", "The sluice opens."),
            };
            b.put_record(record_type, id, words);
            b.commit();
            open.search.wait_confirmed().unwrap();
        }
        for limit in [10, 2] {
            let found = open
                .search
                .search(&*open.design.view(), "sluice", None, limit, None)
                .unwrap();
            let score = found.hits[0].score;
            assert!(
                found.hits.iter().all(|h| h.score == score),
                "{name}: the scores are equal: {:?}",
                found.hits.iter().map(|h| h.score).collect::<Vec<_>>()
            );
            let order: Vec<(&str, &str)> = found
                .hits
                .iter()
                .map(|h| (h.id.as_str(), h.record_type.as_str()))
                .collect();
            assert_eq!(order, expected[..limit.min(5)], "{name}, limit {limit}");
        }
    }
}

on_both_backends!(
    a_hit_reads_its_linked_records_from_views_with_no_link_read_of_its_own,
    a_write_does_not_wait_for_a_stopped_index_and_the_next_search_finds_it,
    a_search_answers_hits_by_score_each_with_its_record_and_says_how_many_it_searched,
    a_batchs_own_records_score_as_they_would_once_committed,
    hits_of_equal_score_come_in_the_same_order_however_the_index_was_built,
);
