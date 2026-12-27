//! The checks of interface 14, section 8, for the counts, the design network and the centrality measure. That each result
//! moved forward equals the same result built fresh is in `list_of_changes.rs`. Each check runs on `graph`'s stand-in
//! design (`<check>::in_memory`), and with the `rocksdb` feature on its open design over RocksDB (`<check>::on_rocksdb`).

mod common;

use std::sync::{Arc, Barrier};

use common::{
    Backend, Expect, TestDesign, as_network, batch, definitions, draft, fresh_centrality,
    fresh_count, fresh_network, on_both_backends, props, recipe,
};
use graph::{CommitView, GraphError, Properties, ReadKind, StopSignal};
use views::{Count, Definitions, Derived, Kept as _, Views, ViewsError, Withdrawn};

fn bench(name: &str) -> Properties {
    props(&[("name", name), ("description", "Does it.")])
}

fn crate_(name: &str) -> Properties {
    props(&[("name", name), ("purpose", "Holds it.")])
}

/// Every one of those results, asked on `view`, and each checked against the same result built fresh from it.
fn each_answers_as_of_its_own_commit(views: &Views, view: &dyn CommitView) {
    for which in [
        Count::Records("Recipe"),
        Count::Records("Bench"),
        Count::Links("SUITS"),
        Count::Links("NEEDS"),
    ] {
        assert_eq!(
            views.count(view, which).unwrap(),
            fresh_count(view, which),
            "{which:?} at commit {}",
            view.commit_number()
        );
    }
    let network = views.network(view).unwrap();
    let fresh = fresh_network(view);
    assert_eq!(as_network(&network), fresh);
    let expected = fresh_centrality(&fresh.0, &fresh.1);
    let measure = views.centrality(view).unwrap();
    for (id, score) in measure.iter() {
        assert!((score - expected[id]).abs() < 1e-12, "{id}: {score}");
    }
}

fn two_views_held_at_once_each_answer_the_counts_the_network_and_the_centrality_as_of_their_own_commit(
    backend: Backend,
) {
    let design = backend.design();
    let views = Views::register(&design, definitions()).unwrap();

    // Commit 1: a path of three recipes. Its view is held and never asked until the end.
    let mut b = batch(&design);
    for id in ["recipe:a", "recipe:b", "recipe:c"] {
        b.put_record("Recipe", id, recipe(id), Expect::New).unwrap();
    }
    b.put_link(
        "NEEDS",
        "Recipe",
        "recipe:a",
        "Recipe",
        "recipe:b",
        Properties::new(),
    )
    .unwrap();
    b.put_link(
        "NEEDS",
        "Recipe",
        "recipe:b",
        "Recipe",
        "recipe:c",
        Properties::new(),
    )
    .unwrap();
    b.commit().unwrap();
    let never_asked = design.view();

    // Commit 2: a bench satisfying the end of the path. Its view is asked now, and again after commit 3.
    let mut b = batch(&design);
    b.put_record("Bench", "bench:x", bench("X"), Expect::New)
        .unwrap();
    b.put_link(
        "SUITS",
        "Bench",
        "bench:x",
        "Recipe",
        "recipe:c",
        Properties::new(),
    )
    .unwrap();
    b.commit().unwrap();
    let before = design.view();
    each_answers_as_of_its_own_commit(&views, &*before);
    let held_then = views.centrality(&*before).unwrap();
    assert_eq!(views.count(&*before, Count::Records("Recipe")).unwrap(), 3);
    assert_eq!(views.network(&*before).unwrap().link_count(), 3);
    // On the path bench:x - recipe:c - recipe:b - recipe:a, recipe:c lies between bench:x and two others: 4 of 6
    // ordered pairs.
    assert_eq!(held_then.of("recipe:c"), Some(4.0 * (1.0 / 6.0)));

    // Commit 3: recipe:b deleted with its links, and recipe:d made. The network changes, and the counts move.
    let mut b = batch(&design);
    b.delete_record("Recipe", "recipe:b").unwrap();
    b.put_record("Recipe", "recipe:d", recipe("D"), Expect::New)
        .unwrap();
    b.put_link(
        "NEEDS",
        "Recipe",
        "recipe:d",
        "Recipe",
        "recipe:a",
        Properties::new(),
    )
    .unwrap();
    b.commit().unwrap();
    let after = design.view();
    each_answers_as_of_its_own_commit(&views, &*after);
    assert_eq!(views.count(&*after, Count::Records("Recipe")).unwrap(), 3);
    assert_eq!(views.count(&*after, Count::Links("NEEDS")).unwrap(), 1);
    assert_eq!(
        views.network(&*after).unwrap().ids(),
        ["bench:x", "recipe:a", "recipe:c", "recipe:d"]
    );
    assert_eq!(views.centrality(&*after).unwrap().of("recipe:b"), None);

    // The view before commit 3, held across it, answers as of its own commit, from what it already held.
    let built = views.builds(Derived::Network);
    each_answers_as_of_its_own_commit(&views, &*before);
    assert!(Arc::ptr_eq(
        &views.centrality(&*before).unwrap(),
        &held_then
    ));
    assert_eq!(views.count(&*before, Count::Links("NEEDS")).unwrap(), 2);
    assert_eq!(views.builds(Derived::Network), built);

    // And the view of commit 1, asked only now, builds from its own commit, not the current one.
    each_answers_as_of_its_own_commit(&views, &*never_asked);
    assert_eq!(
        views.count(&*never_asked, Count::Records("Bench")).unwrap(),
        0
    );
    assert_eq!(
        views.network(&*never_asked).unwrap().ids(),
        ["recipe:a", "recipe:b", "recipe:c"]
    );
    assert_eq!(
        views.centrality(&*never_asked).unwrap().of("recipe:b"),
        Some(1.0)
    );
}

/// A new design with `views` registered on it, filled.
fn filled_with_views(backend: Backend, definitions: Definitions) -> (TestDesign, Views) {
    let design = backend.design();
    let views = Views::register(&design, definitions).unwrap();
    fill(&design);
    (design, views)
}

/// A new design, filled, with no in-step consumer.
fn filled(backend: Backend) -> TestDesign {
    let design = backend.design();
    fill(&design);
    design
}

/// A hundred recipes in a chain, each satisfied by a bench of its own.
fn fill(design: &TestDesign) {
    let mut b = batch(design);
    for i in 0..100 {
        let (r, c) = (format!("recipe:{i:03}"), format!("bench:{i:03}"));
        b.put_record("Recipe", &r, recipe("R"), Expect::New)
            .unwrap();
        b.put_record("Bench", &c, bench("C"), Expect::New).unwrap();
        b.put_link("SUITS", "Bench", &c, "Recipe", &r, Properties::new())
            .unwrap();
        if i > 0 {
            b.put_link(
                "NEEDS",
                "Recipe",
                &r,
                "Recipe",
                &format!("recipe:{:03}", i - 1),
                Properties::new(),
            )
            .unwrap();
        }
    }
    b.commit().unwrap();
}

/// The same writes on any design: a recipe made, linked and changed, another's link deleted.
fn the_same_writes(design: &TestDesign) {
    let mut b = batch(design);
    b.put_record("Recipe", "recipe:new", recipe("New"), Expect::New)
        .unwrap();
    b.put_link(
        "NEEDS",
        "Recipe",
        "recipe:new",
        "Recipe",
        "recipe:050",
        Properties::new(),
    )
    .unwrap();
    b.change_record("Recipe", "recipe:010", props(&[("statement", "Changed.")]))
        .unwrap();
    b.delete_link("SUITS", "bench:020", "recipe:020").unwrap();
    assert!(b.commit().unwrap().consumer_failures.is_empty());
}

fn all_asks(views: &Views, view: &dyn CommitView) {
    views.count(view, Count::Records("Recipe")).unwrap();
    views.count(view, Count::Links("NEEDS")).unwrap();
    views.network(view).unwrap();
    views.centrality(view).unwrap();
}

fn a_design_opened_and_never_asked_scans_nothing_and_one_asked_twice_scans_at_most_once(
    backend: Backend,
) {
    // Two designs alike, closed and opened again as the next run of the program opens them. `views` is registered
    // on one; the other has no in-step consumer at all.
    let with = filled(backend).reopen();
    let bare = filled(backend).reopen();
    let opened = with.read();
    let views = Views::register(&with, definitions()).unwrap();
    assert_eq!(with.read(), opened, "registering reads nothing");

    // Never asked, `views` adds no read to a commit: the same writes read the same on each design.
    let (with_before, bare_before) = (with.read(), bare.read());
    the_same_writes(&with);
    the_same_writes(&bare);
    assert_eq!(
        with.read() - with_before,
        bare.read() - bare_before,
        "a design never asked for a derived result reads at a commit what one without `views` reads"
    );
    for result in [
        Derived::Counts,
        Derived::Withdrawn,
        Derived::Network,
        Derived::Centrality,
    ] {
        assert_eq!(views.builds(result), 0, "{result} was never built");
    }

    // Asked twice on one view: the first ask reads, the second reads nothing of the design.
    let view = with.view();
    let first = with.read();
    all_asks(&views, &*view);
    let second = with.read();
    assert!(
        second > first,
        "the first ask built each result from the view"
    );
    all_asks(&views, &*view);
    assert_eq!(with.read(), second, "the second ask read nothing");
    assert_eq!(
        views.builds(Derived::Counts),
        2,
        "one count of each type asked"
    );
    assert_eq!(views.builds(Derived::Network), 1);
    assert_eq!(views.builds(Derived::Centrality), 1);

    // After a commit that leaves the network as it was, every result was moved forward: asking reads nothing.
    let mut b = batch(&with);
    b.change_record("Recipe", "recipe:020", props(&[("statement", "Again.")]))
        .unwrap();
    b.put_record("Draft", "draft:a", draft("proposed"), Expect::New)
        .unwrap();
    b.delete_record("Draft", "draft:a").unwrap();
    b.put_link(
        "REPLACES",
        "Recipe",
        "recipe:030",
        "Recipe",
        "recipe:031",
        Properties::new(),
    )
    .unwrap();
    b.commit().unwrap();
    let next = with.view();
    let committed = with.read();
    all_asks(&views, &*next);
    assert_eq!(with.read(), committed);
    assert_eq!(views.builds(Derived::Counts), 2);
    assert_eq!(views.builds(Derived::Network), 1);
    assert_eq!(views.builds(Derived::Centrality), 1);
    each_answers_as_of_its_own_commit(&views, &*next);
}

fn two_callers_asking_at_once_on_one_view_make_one_build(backend: Backend) {
    let (design, views) = filled_with_views(backend, definitions());
    let view = design.view();
    let callers = 8;
    let start = Barrier::new(callers);
    let answers: Vec<_> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..callers)
            .map(|_| {
                s.spawn(|| {
                    let view = view.clone();
                    start.wait();
                    let measure = views.centrality(&*view).unwrap();
                    let count = views.count(&*view, Count::Links("NEEDS")).unwrap();
                    (measure, count)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(views.builds(Derived::Centrality), 1);
    assert_eq!(views.builds(Derived::Network), 1);
    assert_eq!(views.builds(Derived::Counts), 1);
    for (measure, count) in &answers {
        assert!(
            Arc::ptr_eq(measure, &answers[0].0),
            "every caller has the one build"
        );
        assert_eq!(*count, 99);
    }
}

fn a_result_made_to_fail_fails_the_ask_by_name_fails_no_write_and_is_right_on_the_next_ask(
    backend: Backend,
) {
    let (design, views) = filled_with_views(backend, definitions());
    let view = design.view();

    // Stopped: each build ends at its first read, fails the ask by name, and fills nothing.
    let stop = StopSignal::new();
    stop.raise();
    let stopped = design.stopped_by(stop);
    let failed = |result: Derived| ViewsError::NotBuilt {
        result,
        failure: GraphError::Stopped,
    };
    assert_eq!(
        views.network(&*stopped).unwrap_err(),
        failed(Derived::Network)
    );
    assert_eq!(
        views.centrality(&*stopped).unwrap_err(),
        failed(Derived::Centrality)
    );
    assert_eq!(
        views.count(&*stopped, Count::Links("NEEDS")).unwrap_err(),
        failed(Derived::Counts)
    );
    assert_eq!(
        views.centrality(&*stopped).unwrap_err().to_string(),
        "the centrality measure could not be built from the view: stopped"
    );
    for result in [Derived::Counts, Derived::Network, Derived::Centrality] {
        assert_eq!(views.builds(result), 0, "{result} filled nothing");
    }

    // A count of a type the schema does not know fails by name, and holds nothing.
    let words = "NoSuchType is not a record type of this schema";
    design.does_not_know(ReadKind::CountRecords, "NoSuchType", words);
    let unknown = views
        .count(&*view, Count::Records("NoSuchType"))
        .unwrap_err();
    assert_eq!(
        unknown.to_string(),
        "the counts could not be built from the view: NoSuchType is not a record type of this schema"
    );

    // The failures fail no write: the commit after them stands, with no consumer failing.
    let mut b = batch(&design);
    b.put_record("Recipe", "recipe:new", recipe("New"), Expect::New)
        .unwrap();
    b.put_link(
        "NEEDS",
        "Recipe",
        "recipe:new",
        "Recipe",
        "recipe:000",
        Properties::new(),
    )
    .unwrap();
    let receipt = b.commit().unwrap();
    assert!(receipt.committed && receipt.consumer_failures.is_empty());

    // The next ask builds, on the view that failed and on the one after the commit, and each is right.
    each_answers_as_of_its_own_commit(&views, &*view);
    each_answers_as_of_its_own_commit(&views, &*design.view());
    assert_eq!(views.network(&*view).unwrap().len(), 200);
    assert_eq!(views.network(&*design.view()).unwrap().len(), 201);
}

fn a_centrality_build_that_reads_nothing_still_ends_when_its_view_is_stopped(backend: Backend) {
    // Choice V5, the network is already held, so the centrality build reads
    // nothing of the design and could only see the stop signal by asking the view between sources.
    let (design, views) = filled_with_views(backend, definitions());
    let view = design.view();
    assert_eq!(views.network(&*view).unwrap().len(), 200);
    assert!(!view.is_stopped(), "no signal is put around the view");

    let stop = StopSignal::new();
    let stopped = design.stopped_by(stop.clone());
    assert!(!stopped.is_stopped(), "a signal not yet raised");
    stop.raise();
    assert!(stopped.is_stopped());
    assert!(
        !view.is_stopped(),
        "the view without the signal is not stopped"
    );

    assert_eq!(
        views.centrality(&*stopped).unwrap_err(),
        ViewsError::NotBuilt {
            result: Derived::Centrality,
            failure: GraphError::Stopped,
        }
    );
    assert_eq!(
        views.builds(Derived::Centrality),
        0,
        "a stopped build fills nothing"
    );
    assert_eq!(
        views.builds(Derived::Network),
        1,
        "the network was read once, before"
    );

    // The next ask, not stopped, builds the measure from the network already held.
    assert_eq!(views.centrality(&*view).unwrap().scores().len(), 200);
    assert_eq!(views.builds(Derived::Centrality), 1);
    assert_eq!(views.builds(Derived::Network), 1);
}

fn when_moving_a_result_forward_fails_the_write_stands_and_every_result_is_built_again_right(
    backend: Backend,
) {
    // The withdrawn set's definition names a link type the schema does not know, so moving it forward fails on the
    // first draft written. Every other result was held; the state is dropped whole, and each is built again.
    let broken = Definitions {
        withdrawn: Some(Withdrawn {
            link_type: "NO_SUCH_LINK".into(),
            ..definitions().withdrawn.expect("defined")
        }),
        ..definitions()
    };
    let (design, views) = filled_with_views(backend, broken);
    let words = "NO_SUCH_LINK is not a link type of this schema";
    design.does_not_know(ReadKind::LinksOut, "NO_SUCH_LINK", words);
    let view = design.view();
    assert!(!views.is_withdrawn(&*view, "recipe:000").unwrap());
    all_asks(&views, &*view);

    let mut b = batch(&design);
    b.put_record("Draft", "draft:1", draft("proposed"), Expect::New)
        .unwrap();
    b.put_link(
        "OBEYS",
        "Recipe",
        "recipe:000",
        "Draft",
        "draft:1",
        Properties::new(),
    )
    .unwrap();
    let receipt = b.commit().unwrap();
    assert!(receipt.committed);
    assert_eq!(receipt.consumer_failures.len(), 1);
    assert_eq!(
        receipt.consumer_failures[0].failure,
        "the withdrawn set could not be moved forward: NO_SUCH_LINK is not a link type of this schema"
    );

    let now = design.view();
    assert!(now.record("Draft", "draft:1").unwrap().is_some());
    each_answers_as_of_its_own_commit(&views, &*now);
    assert_eq!(
        views.builds(Derived::Network),
        2,
        "built again on the next ask"
    );
    assert_eq!(views.builds(Derived::Centrality), 2);
    assert_eq!(views.network(&*now).unwrap().len(), 201);
}

/// A hand-made design whose network is worked out by hand: which records and links count, and which do not.
fn the_hand_made_design(design: &TestDesign, reversed: bool) {
    let records: [(&str, &str, Properties); 11] = [
        ("Bench", "bench:a", bench("A")),
        ("Bench", "bench:b", bench("B")),
        ("Crate", "crate:c", crate_("C")),
        ("Recipe", "recipe:d", recipe("D")),
        ("Recipe", "recipe:e", recipe("E")),
        ("Draft", "draft:f", draft("accepted")),
        ("Recipe", "recipe:g", recipe("G")),
        ("Crew", "crew:someone", props(&[("name", "Someone")])),
        ("Party", "party:p", props(&[("name", "P")])),
        ("Feast", "feast:x", props(&[("name", "X")])),
        ("Draft", "draft:check:gap-1", draft("accepted")),
    ];
    let links: [(&str, &str, &str); 17] = [
        // The square bench:a - recipe:d - bench:b - crate:c, and the tail recipe:d - recipe:e - draft:f.
        ("SUITS", "bench:a", "recipe:d"),
        ("SUITS", "bench:b", "recipe:d"),
        ("BELONGS_AT", "bench:a", "crate:c"),
        ("BELONGS_AT", "bench:b", "crate:c"),
        ("NEEDS", "recipe:d", "recipe:e"),
        // A link and its reverse are one link; two links between the same records are one.
        ("NEEDS", "recipe:e", "recipe:d"),
        ("OBEYS", "recipe:e", "draft:f"),
        ("NEEDS", "recipe:e", "draft:f"),
        // A link from a record to itself is dropped.
        ("SUITS", "bench:a", "bench:a"),
        // COVERS does not couple, and a party is left out.
        ("COVERS", "party:p", "bench:a"),
        ("COVERS", "party:p", "recipe:g"),
        // A coupling link from a record of a type left out does not count.
        ("NEEDS", "feast:x", "recipe:g"),
        // Nor one to a review record, which would join recipe:g to crate:c.
        ("OBEYS", "recipe:g", "draft:check:gap-1"),
        ("OBEYS", "crate:c", "draft:check:gap-1"),
        // These three do not couple: the cook is a record of the network, alone.
        ("COOKED_BY", "crate:c", "crew:someone"),
        ("CALLS_FOR", "draft:f", "recipe:g"),
        ("REPLACES", "draft:f", "recipe:g"),
    ];
    let mut order: Vec<usize> = (0..records.len()).collect();
    if reversed {
        order.reverse();
    }
    for i in order {
        // One batch per record, in the order given, so the store sees them made in that order.
        let (t, id, p) = &records[i];
        let mut b = batch(design);
        b.put_record(t, id, p.clone(), Expect::New).unwrap();
        b.commit().unwrap();
    }
    let mut b = batch(design);
    let mut ordered: Vec<_> = links.iter().collect();
    if reversed {
        ordered.reverse();
    }
    for (t, from, to) in ordered {
        let type_of = |id: &str| records.iter().find(|r| r.1 == id).expect("a record").0;
        b.put_link(t, type_of(from), from, type_of(to), to, Properties::new())
            .unwrap();
    }
    b.commit().unwrap();
}

fn the_network_and_the_centrality_equal_those_worked_out_by_hand_on_a_hand_made_design(
    backend: Backend,
) {
    let design = backend.design();
    let views = Views::register(&design, definitions()).unwrap();
    the_hand_made_design(&design, false);
    let view = design.view();
    let network = views.network(&*view).unwrap();
    let ids = [
        "bench:a",
        "bench:b",
        "crate:c",
        "crew:someone",
        "draft:f",
        "recipe:d",
        "recipe:e",
        "recipe:g",
    ];
    assert_eq!(network.ids(), ids);
    let types: Vec<_> = (0..network.len()).map(|i| network.record_type(i)).collect();
    assert_eq!(
        types,
        [
            "Bench", "Bench", "Crate", "Crew", "Draft", "Recipe", "Recipe", "Recipe"
        ]
    );
    // bench:a-crate:c, bench:a-recipe:d, bench:b-crate:c, bench:b-recipe:d, draft:f-recipe:e, recipe:d-recipe:e.
    assert_eq!(
        network.links().collect::<Vec<_>>(),
        [(0, 2), (0, 5), (1, 2), (1, 5), (4, 6), (5, 6)]
    );
    assert_eq!(network.neighbours(5), [0, 1, 6]);

    // Worked out by hand: of the unordered pairs of the six joined records, recipe:d lies between a-b (one of two
    // shortest paths), a-e, a-f, b-e, b-f, c-e and c-f, so 6.5 pairs; recipe:e between a-f, b-f, c-f and d-f, so 4;
    // bench:a and bench:b each between half of c-d, c-e and c-f, so 1.5; crate:c half of a-b. The measure sums both orders
    // of each pair and normalizes over the 8 records by (8-1)(8-2) = 42, multiplying by 1/42 as it does.
    let measure = views.centrality(&*view).unwrap();
    let scale = 1.0 / (7.0 * 6.0);
    let by_hand = [
        ("bench:a", 3.0),
        ("bench:b", 3.0),
        ("crate:c", 1.0),
        ("crew:someone", 0.0),
        ("draft:f", 0.0),
        ("recipe:d", 13.0),
        ("recipe:e", 8.0),
        ("recipe:g", 0.0),
    ];
    for (id, both_orders) in by_hand {
        assert_eq!(
            measure.of(id),
            Some(both_orders * scale),
            "{id}, to the last bit"
        );
        assert!((measure.of(id).unwrap() - both_orders / 42.0).abs() < 1e-15);
    }
    // The same numbers as a line-for-line run of reflow2's `betweenness_centrality(&graph, false, true)` gives,
    // and as NetworkX's normalized betweenness gives, on this network.
    assert_eq!(measure.of("recipe:d"), Some(0.30952380952380953));
    assert_eq!(measure.of("recipe:e"), Some(0.19047619047619047));
    assert_eq!(measure.of("bench:a"), Some(0.07142857142857142));
    assert_eq!(measure.of("crate:c"), Some(0.023809523809523808));
    assert_eq!(
        measure.of("party:p"),
        None,
        "a project is not a record of the network"
    );
    assert_eq!(
        measure.of("draft:check:gap-1"),
        None,
        "nor is a review record"
    );
}

fn the_networks_records_and_the_centrality_come_out_the_same_whatever_order_they_were_written_in(
    backend: Backend,
) {
    let built: Vec<_> = [false, true]
        .into_iter()
        .map(|reversed| {
            let design = backend.design();
            let views = Views::register(&design, definitions()).unwrap();
            the_hand_made_design(&design, reversed);
            let view = design.view();
            (
                views.network(&*view).unwrap(),
                views.centrality(&*view).unwrap(),
            )
        })
        .collect();
    let (network, measure) = &built[0];
    assert!(network.ids().is_sorted());
    assert_eq!(network, &built[1].0);
    assert_eq!(measure.scores(), built[1].1.scores(), "to the last bit");
}

on_both_backends!(
    two_views_held_at_once_each_answer_the_counts_the_network_and_the_centrality_as_of_their_own_commit,
    a_design_opened_and_never_asked_scans_nothing_and_one_asked_twice_scans_at_most_once,
    two_callers_asking_at_once_on_one_view_make_one_build,
    a_result_made_to_fail_fails_the_ask_by_name_fails_no_write_and_is_right_on_the_next_ask,
    a_centrality_build_that_reads_nothing_still_ends_when_its_view_is_stopped,
    when_moving_a_result_forward_fails_the_write_stands_and_every_result_is_built_again_right,
    the_network_and_the_centrality_equal_those_worked_out_by_hand_on_a_hand_made_design,
    the_networks_records_and_the_centrality_come_out_the_same_whatever_order_they_were_written_in,
);

fn what_a_program_does_not_define_is_not_kept_and_the_ask_says_so(backend: Backend) {
    let design = backend.design();
    let views = Views::register(&design, Definitions::default()).unwrap();
    let mut b = batch(&design);
    b.put_record("Recipe", "recipe:a", recipe("A"), Expect::New)
        .unwrap();
    b.commit().unwrap();
    let view = design.view();
    let recipes = Count::Records("Recipe");
    assert_eq!(views.count(&*view, recipes), Ok(1));
    let kept = views.of(&*view);
    for (failed, result) in [
        (
            views.is_withdrawn(&*view, "recipe:a").err(),
            Derived::Withdrawn,
        ),
        (kept.is_withdrawn("recipe:a").err(), Derived::Withdrawn),
        (kept.network().err(), Derived::Network),
        (kept.centrality().err(), Derived::Centrality),
        (kept.chained_to("feast:x").err(), Derived::ChainedTo),
    ] {
        assert_eq!(failed, Some(ViewsError::NotDefined { result }));
        assert_eq!(views.builds(result), 0);
    }
    // A network asked for with a definition of its own needs none handed in before.
    let network = kept.network_by(&common::network_definition()).unwrap();
    assert_eq!(network.ids(), ["recipe:a"]);

    // The counts are moved forward at a commit all the same.
    let mut b = batch(&design);
    b.put_record("Recipe", "recipe:b", recipe("B"), Expect::New)
        .unwrap();
    assert!(b.commit().unwrap().consumer_failures.is_empty());
    assert_eq!(views.count(&*design.view(), recipes), Ok(2));
    assert_eq!(views.builds(Derived::Counts), 1);
}

on_both_backends!(what_a_program_does_not_define_is_not_kept_and_the_ask_says_so);
