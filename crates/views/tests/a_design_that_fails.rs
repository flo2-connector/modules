//! What `views` does when the design it is kept in step with fails, forgets or says too little, on the stand-in design
//! `graph` ships: a read that fails at a commit or at an ask, a commit whose list was too long to hand on, a view with
//! no place for the state, and a design already put together. None of it can be asked for of a design in memory whose
//! store does not fail, so none of it was tested through [`Views`] before 2026-12-23.

mod common;

use std::collections::BTreeSet;
use std::sync::Arc;

use common::{as_views_answers, definitions, draft, network_definition, recipe};
use graph::stand_in::{StandInDesign, StandInReader};
use graph::{
    CommitNumber, CommitView, GraphError, Properties, ReadKind, Reader as _, Reason, props,
};
use views::{Count, Derived, Kept, Results, Views, ViewsError};

const WORDS: &str = "the disk failed under the design";

const EVERY_RESULT: [Derived; 5] = [
    Derived::Counts,
    Derived::Withdrawn,
    Derived::Network,
    Derived::Centrality,
    Derived::ChainedTo,
];

/// A design at commit 1: a bench that suits two recipes, one of them served at an open feast, and
/// a draft not yet accepted that would withdraw the other. `views` is registered.
fn design() -> (StandInDesign, Views) {
    let none = Properties::new;
    let holding = StandInReader::new()
        .with_record("Recipe", "recipe:a", recipe("A"))
        .with_record("Recipe", "recipe:b", recipe("B"))
        .with_record("Bench", "bench:x", props! {"name" => "X"})
        .with_record("Draft", "draft:drop", draft("proposed"))
        .with_record("Feast", "feast:one", props! {"status" => "planned"})
        .with_link("SUITS", "bench:x", "recipe:a", none())
        .with_link("SUITS", "bench:x", "recipe:b", none())
        .with_link("SERVED_AT", "recipe:a", "feast:one", none())
        .with_link("REPLACES", "draft:drop", "recipe:b", none());
    let design = StandInDesign::new("0123456789abcdef", holding);
    let views = Views::register(&design, definitions()).unwrap();
    (design, views)
}

/// Every result `views` keeps, asked of `view`, in words: what two views that hold the same answer the same.
fn every_answer(views: &Views, view: &dyn CommitView) -> Result<Vec<String>, ViewsError> {
    let network = views.network(view)?;
    let measure = views.centrality(view)?;
    let chained = views.chained_to(view, "feast:one")?;
    let ids: BTreeSet<&str> = chained.ids().collect();
    Ok(vec![
        format!("{}", views.count(view, Count::Records("Recipe"))?),
        format!("{}", views.count(view, Count::Links("SUITS"))?),
        format!("{}", views.is_withdrawn(view, "recipe:b")?),
        format!(
            "{:?} {:?}",
            network.ids(),
            network.links().collect::<Vec<_>>()
        ),
        format!("{:?}", measure.iter().collect::<Vec<_>>()),
        format!("{ids:?}"),
    ])
}

/// The same answers worked out by a `Views` that has never seen the design before.
fn built_fresh(design: &StandInDesign) -> Vec<String> {
    let fresh = design.reopened();
    let views = Views::register(&fresh, definitions()).unwrap();
    every_answer(&views, &*fresh.view()).unwrap()
}

#[test]
fn a_read_that_fails_at_a_commit_drops_every_result_and_each_is_built_again_once_the_disk_answers()
{
    let (design, views) = design();
    let before = design.view();
    let held = every_answer(&views, &*before).unwrap();

    // The draft is accepted, and what it withdraws cannot be read: the commit stands and says what failed.
    design.fail(ReadKind::LinksOut, Some("REPLACES"), WORDS);
    let receipt = design.commit(|d| d.with_record("Draft", "draft:drop", draft("accepted")));
    assert!(receipt.committed);
    let failures: Vec<String> = receipt
        .consumer_failures
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        failures,
        [format!(
            "views failed to move its state forward, and will build it again: the withdrawn set could not be moved \
             forward: {WORDS}"
        )]
    );

    // The disk still fails: the ask says which result could not be built, with the disk's words, and holds nothing.
    let now = design.view();
    let builds = EVERY_RESULT.map(|result| views.builds(result));
    assert_eq!(
        views.is_withdrawn(&*now, "recipe:b"),
        Err(ViewsError::NotBuilt {
            result: Derived::Withdrawn,
            failure: GraphError::Storage(WORDS.to_string()),
        })
    );
    assert_eq!(EVERY_RESULT.map(|result| views.builds(result)), builds);

    // It answers again: every result is built once more, and right.
    design.mend();
    let answers = every_answer(&views, &*now).unwrap();
    assert_eq!(answers, built_fresh(&design));
    assert_eq!(answers[2], "true", "withdrawn since the commit");
    for (result, before) in EVERY_RESULT.into_iter().zip(builds) {
        let again = if result == Derived::Counts { 2 } else { 1 };
        assert_eq!(views.builds(result), before + again, "{result}");
    }
    // The view before the commit still answers from what it held.
    assert_eq!(every_answer(&views, &*before).unwrap(), held);
}

#[test]
fn each_result_that_cannot_be_read_fails_its_ask_by_name_and_no_other() {
    // For each result, a read it makes and the others do not make first.
    let cases = [
        (ReadKind::CountRecords, None, Derived::Counts),
        (ReadKind::LinksOut, Some("REPLACES"), Derived::Withdrawn),
        (ReadKind::LinksOfType, None, Derived::Network),
        (ReadKind::LinksIn, Some("SERVED_AT"), Derived::ChainedTo),
    ];
    for (read, type_name, fails) in cases {
        let (design, views) = design();
        design.commit(|d| d.with_record("Draft", "draft:drop", draft("accepted")));
        design.fail(read, type_name, WORDS);
        let view = design.view();
        let kept = views.of(&*view);
        let failure = |result| ViewsError::NotBuilt {
            result,
            failure: GraphError::Storage(WORDS.to_string()),
        };
        let answers = [
            (Derived::Counts, kept.count(Count::Records("Recipe")).err()),
            (Derived::Withdrawn, kept.is_withdrawn("recipe:b").err()),
            (Derived::Network, kept.network().err()),
            (Derived::Centrality, kept.centrality().err()),
            (Derived::ChainedTo, kept.chained_to("feast:one").err()),
        ];
        for (result, answered) in answers {
            // The measure is built from the network, and fails with it under its own name.
            let expected =
                result == fails || (result, fails) == (Derived::Centrality, Derived::Network);
            if let Some(said) = &answered {
                let words = format!(
                    "{} could not be built from the view: {WORDS}",
                    result.name()
                );
                assert_eq!(said.to_string(), words);
            }
            assert_eq!(
                answered,
                expected.then(|| failure(result)),
                "{read:?}: {result}"
            );
        }
        design.mend();
        assert_eq!(every_answer(&views, &*view).unwrap(), built_fresh(&design));
    }
}

#[test]
fn a_commit_with_no_list_empties_every_result_and_reads_nothing_until_it_is_asked() {
    let (design, views) = design();
    every_answer(&views, &*design.view()).unwrap();
    let builds = EVERY_RESULT.map(|result| views.builds(result));
    let asked = design.counter().total();
    let receipt = design.commit_with_no_list(|d| {
        d.with_record("Draft", "draft:drop", draft("accepted"))
            .with_record("Recipe", "recipe:c", recipe("C"))
            .without_record("Bench", "bench:x")
    });
    assert!(receipt.consumer_failures.is_empty());
    assert_eq!(design.counter().total(), asked, "the commit read nothing");
    let answers = every_answer(&views, &*design.view()).unwrap();
    assert_eq!(answers, built_fresh(&design));
    assert_eq!((answers[0].as_str(), answers[1].as_str()), ("3", "0"));
    for (result, before) in EVERY_RESULT.into_iter().zip(builds) {
        assert!(views.builds(result) > before, "{result} was built again");
    }
}

/// A commit whose list has no entry (only a record's times changed): every result is held through it, and only what a
/// user kept with the view is let go.
#[test]
fn a_commit_that_names_no_record_keeps_every_result() {
    let (design, views) = design();
    let view = design.view();
    let held = every_answer(&views, &*view).unwrap();
    views.keep(&*view, "a number", Arc::new(7u32));
    let mut times = view.stamps("Recipe", "recipe:a").unwrap().unwrap();
    times.answered = Some("2026-12-23T09:00:00.000000Z".into());
    let receipt = design.commit(|d| d.with_stamps("Recipe", "recipe:a", times));
    assert!(receipt.committed && receipt.changes.is_empty());
    let builds = EVERY_RESULT.map(|result| views.builds(result));
    let now = design.view();
    assert_eq!(every_answer(&views, &*now).unwrap(), held);
    assert_eq!(EVERY_RESULT.map(|result| views.builds(result)), builds);
    assert_eq!(views.kept::<u32>(&*now, "a number"), None);
}

/// A result a user of `views` keeps: seen by every ask of that view, through `Views` and through its kept results, and
/// gone after any commit. The first kept wins; asked for as another type, nothing is answered.
#[test]
fn what_a_user_keeps_with_a_view_is_there_until_the_next_commit() {
    let (design, views) = design();
    let view = design.view();
    assert_eq!(views.kept::<u32>(&*view, "a number"), None);
    assert_eq!(*views.keep(&*view, "a number", Arc::new(7u32)), 7);
    assert_eq!(*views.keep(&*view, "a number", Arc::new(8u32)), 7);
    assert_eq!(views.kept::<String>(&*view, "a number"), None);
    let kept = views.of(&*view);
    assert_eq!(views::kept::<u32>(&kept, "a number").as_deref(), Some(&7));
    assert_eq!(*views::keep(&kept, "a word", Arc::new("w")), "w");
    assert_eq!(views.kept::<&str>(&*view, "a word").as_deref(), Some(&"w"));
    assert!(kept.kept_any("a word").is_some() && kept.kept_any("nothing").is_none());
    assert!(kept.keep_any("a word", Arc::new(1u8)).is::<&str>());

    design.commit(|d| d.with_record("Recipe", "recipe:c", recipe("C")));
    assert_eq!(views.kept::<u32>(&*design.view(), "a number"), None);
    assert_eq!(views.kept::<u32>(&*view, "a number").as_deref(), Some(&7));
}

/// What a module that holds the results of `views` asks of whichever view it reads (`search`): the kept results of
/// that view, and a record's neighbours.
#[test]
fn the_results_asked_of_a_view_are_the_ones_views_keeps_for_it() {
    let (design, views) = design();
    let results: &dyn Results = &views;
    let view = design.view();
    let count = Count::Records("Recipe");
    assert_eq!(results.kept_of(&*view).count(count), Ok(2));
    assert_eq!(views.count(&*view, count), Ok(2));
    assert_eq!(
        views.builds(Derived::Counts),
        1,
        "one count, kept with the view"
    );
    let types = ["SUITS".to_string()];
    let found = results.neighbours(&*view, "bench:x", Some(&types)).unwrap();
    assert_eq!(
        found,
        views::neighbours(&*view, "bench:x", Some(&types)).unwrap()
    );
    let named: Vec<_> = found
        .iter()
        .map(|n| (n.direction.word(), n.link_type(), n.other()))
        .collect();
    assert_eq!(
        named,
        [("out", "SUITS", "recipe:a"), ("out", "SUITS", "recipe:b")]
    );
}

/// A reader with no place for the state answers every ask right, and builds each result again at each.
#[test]
fn a_view_with_no_place_for_the_state_is_answered_and_keeps_nothing() {
    let (_, views) = design();
    let reader = StandInReader::new().with_record("Recipe", "recipe:a", recipe("A"));
    for _ in 0..2 {
        assert_eq!(views.count(&reader, Count::Records("Recipe")), Ok(1));
    }
    assert_eq!(views.builds(Derived::Counts), 2);
    let network = views.network(&reader).unwrap();
    assert!(!network.is_empty());
    assert_eq!(network.index_of("recipe:a"), Some(0));
    assert_eq!(network.neighbours(0), Vec::<usize>::new());
    let built = views::Network::build(&reader, &network_definition()).unwrap();
    assert_eq!(built, *network);
}

#[test]
fn views_is_registered_before_the_design_is_put_together_and_never_after() {
    let design = StandInDesign::new("0123456789abcdef", StandInReader::new());
    assert_eq!(design.view().commit_number(), CommitNumber::new(1));
    let late = Views::register(&design, definitions()).unwrap_err();
    assert_eq!(
        late.reason(),
        Some(&Reason::RegisteredTooLate {
            what: "the consumer `views`".into()
        })
    );
}

/// The withdrawn set as `views` answers it follows a design that is opened again: nothing of it is kept from one life
/// to the next, and the first ask builds it.
#[test]
fn a_design_opened_again_has_its_results_built_on_the_first_ask() {
    let (design, views) = design();
    design.commit(|d| d.with_record("Draft", "draft:drop", draft("accepted")));
    let ids = ["recipe:a".to_string(), "recipe:b".to_string()];
    let (then, _) = as_views_answers(&views, &*design.view(), &ids);
    let again = design.reopened();
    let views = Views::register(&again, definitions()).unwrap();
    assert_eq!(again.counter().total(), 0, "registering reads nothing");
    assert_eq!(as_views_answers(&views, &*again.view(), &ids), (then, true));
    assert_eq!(again.view().commit_number(), CommitNumber::new(2));
}
