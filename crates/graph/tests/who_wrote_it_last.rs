//! Who a record and a link were last written for, and through which agent (interface 3, rule 16): what moves it, what
//! leaves it, what a file brings, and what stands in the store for a program that does not keep it.

mod common;

use std::time::Duration;

use common::{Backend, batch, bench, design_named, on_both_backends, recipe, settings};
use graph::{
    Batch, Design, Established, Expect, LastWriter, Reader, Settings, StampOrigin, WriterFacts,
    props,
};
use store::OpenStore as _;
use store::stand_in::StandInStore;

const WAIT: Duration = Duration::from_secs(5);

fn writer(who: Option<&str>, agent: Option<&str>, origin: StampOrigin) -> LastWriter {
    LastWriter {
        writes_for: who.map(str::to_string),
        acting_agent: agent.map(str::to_string),
        origin,
    }
}

fn here(who: &str, agent: Option<&str>) -> LastWriter {
    writer(Some(who), agent, StampOrigin::Written)
}

fn facts(who: &str, agent: Option<&str>) -> WriterFacts {
    WriterFacts {
        writes_for: Some(who.to_string()),
        established: Established::CallerSaid,
        acting_agent: agent.map(str::to_string),
    }
}

/// Do this in a batch for somebody, and commit it.
fn by(design: &Design, who: &str, agent: Option<&str>, write: impl FnOnce(&mut Batch)) {
    let mut b = design.batch(WAIT, facts(who, agent)).unwrap();
    write(&mut b);
    b.commit().unwrap();
}

fn of(r: &impl Reader, id: &str) -> LastWriter {
    r.record_writer("Recipe", id).unwrap().expect("held")
}

fn of_link(r: &impl Reader, from: &str, to: &str) -> LastWriter {
    r.link_writer("NEEDS", from, to).unwrap().expect("held")
}

/// Two recipes and a link between them, for `crew:a` through an agent.
fn two(design: &Design) {
    by(design, "crew:a", Some("agent:x"), |b| {
        for id in ["rec:a", "rec:b"] {
            b.put_record("Recipe", id, recipe(id), Expect::New).unwrap();
        }
        b.put_link("NEEDS", "Recipe", "rec:a", "Recipe", "rec:b", props! {})
            .unwrap();
    });
}

fn the_last_change_says_who_and_a_write_that_changes_nothing_says_nobody_new(backend: Backend) {
    let design = backend.design();
    two(&design);
    let a = here("crew:a", Some("agent:x"));
    let view = design.view();
    for id in ["rec:a", "rec:b"] {
        assert_eq!(of(&view, id), a);
    }
    assert_eq!(of_link(&view, "rec:a", "rec:b"), a);
    assert_eq!(view.record_writer("Recipe", "rec:none").unwrap(), None);
    assert_eq!(view.link_writer("NEEDS", "rec:b", "rec:a").unwrap(), None);

    // The same again, for somebody else: nothing changed, so nobody new.
    by(&design, "crew:b", None, |b| {
        b.put_record("Recipe", "rec:a", recipe("rec:a"), Expect::Existing)
            .unwrap();
        b.put_link("NEEDS", "Recipe", "rec:a", "Recipe", "rec:b", props! {})
            .unwrap();
        assert_eq!(of(b, "rec:a"), a);
    });
    assert_eq!(design.commit_number(), view.commit_number());

    // A change of each, which the batch reads before it is committed, and going back to a mark takes off.
    let weighed = || props! {"weight" => 0.5};
    by(&design, "crew:b", None, |b| {
        let mark = b.mark();
        for again in [true, false] {
            b.change_record("Recipe", "rec:a", props! {"name" => "Soup"}, &[])
                .unwrap();
            b.put_link("NEEDS", "Recipe", "rec:a", "Recipe", "rec:b", weighed())
                .unwrap();
            assert_eq!(of(b, "rec:a"), here("crew:b", None));
            assert_eq!(of_link(b, "rec:a", "rec:b"), here("crew:b", None));
            if again {
                b.go_back(&mark);
                assert_eq!(of(b, "rec:a"), a);
                assert_eq!(of_link(b, "rec:a", "rec:b"), a);
            }
        }
    });
    let after = design.view();
    assert_eq!(of(&after, "rec:a"), here("crew:b", None));
    assert_eq!(of(&after, "rec:b"), a);
    assert_eq!(of_link(&after, "rec:a", "rec:b"), here("crew:b", None));
    // The view before answers as it did.
    assert_eq!(of(&view, "rec:a"), a);

    // An answer marked is no change: its words, and who wrote them, stand.
    by(&design, "crew:c", None, |b| {
        b.mark_answered("Recipe", "rec:a").unwrap();
    });
    assert_eq!(of(&design.view(), "rec:a"), here("crew:b", None));

    // A change for nobody named takes the name away: it is not theirs.
    let mut b = batch(&design);
    b.change_record("Recipe", "rec:a", props! {"name" => "Broth"}, &[])
        .unwrap();
    b.commit().unwrap();
    assert_eq!(of(&design.view(), "rec:a"), LastWriter::unknown());

    drop((view, after));
    let (reopened, _) = design.reopen();
    assert_eq!(of(&reopened.view(), "rec:b"), a);
    assert_eq!(
        of_link(&reopened.view(), "rec:a", "rec:b"),
        here("crew:b", None)
    );
}
on_both_backends!(the_last_change_says_who_and_a_write_that_changes_nothing_says_nobody_new);

/// A link drawn for a property and one drawn by a rule are of the batch that drew them; a record made again after its
/// deletion is its maker's.
#[test]
fn what_graph_and_its_rules_write_is_for_whoever_the_batch_is_for() {
    let design = common::design();
    design
        .register_rule(graph::Rule::after_write(
            "a bench helps",
            graph::Scope::of("Bench"),
            |b, _, _| {
                let none = props! {};
                b.put_link("NEEDS", "Recipe", "rec:b", "Recipe", "rec:a", none)?;
                Ok(Vec::new())
            },
        ))
        .unwrap();
    two(&design);
    by(&design, "crew:b", None, |b| {
        b.put_record("Bench", "bench:a", bench("A"), Expect::New)
            .unwrap();
        let of = props! {"subject_id" => "rec:a"};
        b.put_record("Tasting", "tasting:1", of, Expect::New)
            .unwrap();
    });
    let view = design.view();
    assert_eq!(of_link(&view, "rec:b", "rec:a"), here("crew:b", None));
    let paired = view.link_writer("HAS_TASTING", "rec:a", "tasting:1");
    assert_eq!(paired.unwrap(), Some(here("crew:b", None)));

    by(&design, "crew:c", None, |b| {
        b.delete_record("Recipe", "rec:a").unwrap();
        b.put_record("Recipe", "rec:a", recipe("rec:a"), Expect::New)
            .unwrap();
        b.put_link("NEEDS", "Recipe", "rec:a", "Recipe", "rec:b", props! {})
            .unwrap();
    });
    let view = design.view();
    assert_eq!(of(&view, "rec:a"), here("crew:c", None));
    assert_eq!(of_link(&view, "rec:a", "rec:b"), here("crew:c", None));
}

fn a_file_is_believed_for_what_it_says_and_its_bringer_is_not_named(backend: Backend) {
    let design = backend.design();
    two(&design);
    let a = here("crew:a", Some("agent:x"));
    let said = here("crew:z", Some("agent:y"));
    let brought = writer(Some("crew:z"), Some("agent:y"), StampOrigin::Imported);
    let import = |write: &dyn Fn(&mut Batch)| {
        let mut b = design
            .import_batch(WAIT, facts("crew:b", None), false)
            .unwrap();
        write(&mut b);
        b.commit().unwrap()
    };
    let (recipes, none) = (["rec:c", "rec:d"], || props! {});
    import(&|b| {
        // New, with a name and with none; and two it holds already, as they are, with a name and with none.
        for (id, writer) in [("rec:c", Some(&said)), ("rec:d", None), ("rec:b", None)] {
            b.put_imported_record("Recipe", id, recipe(id), None, writer.cloned())
                .unwrap();
        }
        for (from, to, writer) in [("rec:c", "rec:d", Some(&said)), ("rec:d", "rec:c", None)] {
            let writer = writer.cloned();
            b.put_imported_link("NEEDS", "Recipe", from, "Recipe", to, none(), writer)
                .unwrap();
        }
    });
    let view = design.view();
    assert_eq!(recipes.map(|id| of(&view, id).is_unknown()), [false, true]);
    assert_eq!(of(&view, "rec:c"), brought);
    assert_eq!(of_link(&view, "rec:c", "rec:d"), brought);
    assert_eq!(of_link(&view, "rec:d", "rec:c"), LastWriter::unknown());
    assert_eq!(of(&view, "rec:b"), a);

    // The same file again changes nothing, and is no commit.
    let again = |b: &mut Batch| {
        let writer = Some(said.clone());
        b.put_imported_record("Recipe", "rec:c", recipe("rec:c"), None, writer.clone())
            .unwrap();
        b.put_imported_link(
            "NEEDS",
            "Recipe",
            "rec:c",
            "Recipe",
            "rec:d",
            none(),
            writer,
        )
        .unwrap();
    };
    assert!(!import(&again).committed);

    // One that changes what the design holds and names nobody leaves nobody named; one that only names somebody is a
    // commit with no change listed.
    import(&|b| {
        b.put_imported_record("Recipe", "rec:b", recipe("Other"), None, None)
            .unwrap();
    });
    assert_eq!(of(&design.view(), "rec:b"), LastWriter::unknown());
    let named = import(&|b| {
        b.put_imported_record("Recipe", "rec:b", recipe("Other"), None, Some(said.clone()))
            .unwrap();
        b.put_imported_link(
            "NEEDS",
            "Recipe",
            "rec:a",
            "Recipe",
            "rec:b",
            none(),
            Some(said.clone()),
        )
        .unwrap();
    });
    assert!(named.committed && named.changes.entries.is_empty());
    assert_eq!(of(&design.view(), "rec:b"), brought);
    assert_eq!(of_link(&design.view(), "rec:a", "rec:b"), brought);
}
on_both_backends!(a_file_is_believed_for_what_it_says_and_its_bringer_is_not_named);

/// Every value of the records and links of a store.
fn stored(store: &StandInStore) -> Vec<Vec<u8>> {
    let view = store.view().unwrap();
    let mut out = Vec::new();
    for space in ["records", "links"] {
        let all = view
            .scan(space, store::KeyRange::all(), store::Direction::Forwards)
            .unwrap();
        out.extend(all.map(|item| item.unwrap().1));
    }
    out
}

/// One store opened by a program that keeps it and by one that does not, as a program built before is: each reads what
/// the other wrote, and no change is ever shown under the name of somebody who did not make it.
#[test]
fn a_program_that_does_not_keep_it_reads_the_same_and_leaves_no_name_beside_its_own_change() {
    let without = Settings {
        last_writer: false,
        ..settings()
    };
    let (design, store) = design_named("0123456789abcdef", "one");
    two(&design);
    drop(design);
    let plain = Design::from_store(without, store.clone(), None).unwrap();
    let view = plain.view();
    for id in ["rec:a", "rec:b"] {
        let held = view.record("Recipe", id).unwrap().expect("held");
        assert_eq!(held.properties["name"], recipe(id)["name"]);
        assert!(view.stamps("Recipe", id).unwrap().unwrap().words.is_some());
    }
    assert!(view.link("NEEDS", "rec:a", "rec:b").unwrap().is_some());
    by(&plain, "crew:b", None, |b| {
        b.change_record("Recipe", "rec:a", props! {"name" => "Soup"}, &[])
            .unwrap();
        b.mark_answered("Recipe", "rec:b").unwrap();
        b.put_record("Recipe", "rec:c", recipe("rec:c"), Expect::New)
            .unwrap();
    });
    drop((view, plain));
    let design = Design::from_store(settings(), store, None).unwrap();
    let view = design.view();
    assert_eq!(of(&view, "rec:a"), LastWriter::unknown());
    assert_eq!(of(&view, "rec:b"), here("crew:a", Some("agent:x")));
    assert_eq!(of(&view, "rec:c"), LastWriter::unknown());
    assert!(
        !of_link(&view, "rec:a", "rec:b").is_unknown(),
        "a link not written since keeps its name"
    );

    // What such a program stores is what is stored where nobody is named, byte for byte.
    let store_of = |settings: Settings, facts: WriterFacts| {
        let store = StandInStore::new(&graph::key_spaces()).unwrap();
        let named = Some(graph::Identity::new("0123456789abcdef", "one"));
        let design = Design::from_store(settings, store.clone(), named).unwrap();
        design.set_clock(std::sync::Arc::new(|| {
            "2027-01-01T00:00:00.000000Z".to_string()
        }));
        let mut b = design.batch(WAIT, facts).unwrap();
        for id in ["rec:a", "rec:b"] {
            b.put_record("Recipe", id, recipe(id), Expect::New).unwrap();
        }
        b.put_link("NEEDS", "Recipe", "rec:a", "Recipe", "rec:b", props! {})
            .unwrap();
        b.commit().unwrap();
        stored(&store)
    };
    let not_kept = store_of(without, facts("crew:a", Some("agent:x")));
    assert_eq!(
        not_kept,
        store_of(settings(), WriterFacts::nobody("a test"))
    );
    let kept = store_of(settings(), facts("crew:a", Some("agent:x")));
    assert_eq!(kept.len(), not_kept.len());
    for (kept, plain) in kept.iter().zip(&not_kept) {
        assert!(kept.len() > plain.len() && kept.starts_with(plain));
    }
}
