//! The check of interface 4 (`docs/interfaces/04-a-kinds-rules.md`), section 10, for what `graph` alone can show:
//! toy rules registered at each run point, in place of a program's own.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use common::{all, batch, batch_for, bench, design, recipe, shown};
use graph::{Design, Expect, Fields, GraphError, Reader, Rule, Scope, Value, Written, props};

#[test]
fn putting_a_record_of_one_kind_runs_no_rule_of_another_kind() {
    let design = design();
    for (name, scope) in [
        ("recipe rule", Scope::of("Recipe")),
        ("bench rule", Scope::of("Bench")),
        ("every type", Scope::EveryType),
    ] {
        design
            .register_rule(Rule::before_record_put(name, scope, |_, _| Ok(())))
            .unwrap();
    }
    design
        .register_rule(Rule::before_link_put(
            "serves rule",
            Scope::of("HELPS_MAKE"),
            |_, _| Ok(()),
        ))
        .unwrap();
    let mut b = batch(&design);
    b.put_record("Recipe", "rec:a", recipe("A"), Expect::New)
        .unwrap();
    b.put_record("Recipe", "rec:b", recipe("B"), Expect::New)
        .unwrap();
    b.put_link("NEEDS", "Recipe", "rec:a", "Recipe", "rec:b", props! {})
        .unwrap();
    b.commit().unwrap();
    let rules = design.rules().unwrap();
    assert_eq!(rules.runs("recipe rule"), 2);
    assert_eq!(rules.runs("every type"), 2);
    assert_eq!(rules.runs("bench rule"), 0);
    assert_eq!(rules.runs("serves rule"), 0);
}

#[test]
fn a_refused_write_leaves_the_batch_as_it_was_and_the_batch_can_go_on() {
    let design = design();
    // An "after" rule whose added write is refused: the record it followed is undone with it.
    design
        .register_rule(Rule::after_write(
            "link to a missing record",
            Scope::of("Bench"),
            |batch, written, _| {
                if let Written::RecordPut { record, .. } = written {
                    batch.put_link(
                        "HELPS_MAKE",
                        "Bench",
                        &record.id,
                        "Recipe",
                        "rec:missing",
                        props! {},
                    )?;
                }
                Ok(Fields::new())
            },
        ))
        .unwrap();
    let mut b = batch(&design);
    b.put_record("Recipe", "rec:a", recipe("A"), Expect::New)
        .unwrap();
    let before: Vec<String> = all(b.records_of_type("Recipe"))
        .into_iter()
        .map(|r| r.id)
        .collect();
    let refused = b
        .put_record("Bench", "bench:x", bench("X"), Expect::New)
        .unwrap_err();
    assert!(matches!(
        &refused,
        GraphError::AddedWriteRefused { rule, refusal }
            if rule == "link to a missing record" && refusal.to_string() == "there is no Recipe 'rec:missing'"
    ));
    assert!(b.record("Bench", "bench:x").unwrap().is_none());
    assert_eq!(b.records_named().len(), 1);
    assert_eq!(
        all(b.records_of_type("Recipe"))
            .into_iter()
            .map(|r| r.id)
            .collect::<Vec<_>>(),
        before
    );
    // The batch goes on.
    b.put_record("Recipe", "rec:b", recipe("B"), Expect::New)
        .unwrap();
    let receipt = b.commit().unwrap();
    assert_eq!(receipt.changes.entries.len(), 2);
    assert_eq!(design.view().count_records(None).unwrap(), 2);
}

/// An "after a write" rule that signs every recipe put for the crew member the batch writes for.
fn sign_recipes(design: &Design) {
    design
        .register_rule(Rule::after_write(
            "sign",
            Scope::of("Recipe"),
            |batch, written, facts| {
                let (Written::RecordPut { record, .. }, Some(who)) = (written, &facts.writes_for)
                else {
                    return Ok(Fields::new());
                };
                batch.put_link(
                    "MADE_BY",
                    "Recipe",
                    &record.id,
                    "Crew",
                    who,
                    props! {"roles" => Value::List(vec!["author".into()])},
                )?;
                Ok(vec![("signed_by".to_string(), Value::from(who.as_str()))])
            },
        ))
        .unwrap();
}

#[test]
fn a_record_and_its_author_link_are_both_present_after_a_commit_and_both_absent_after_a_discard() {
    let design = design();
    sign_recipes(&design);
    let mut b = batch(&design);
    b.put_record("Crew", "crew:me", props! {"name" => "Me"}, Expect::New)
        .unwrap();
    b.commit().unwrap();

    let mut b = batch_for(&design, "crew:me");
    let outcome = b
        .put_record("Recipe", "rec:a", recipe("A"), Expect::New)
        .unwrap();
    assert_eq!(
        outcome.fields,
        [("signed_by".to_string(), "crew:me".into())]
    );
    b.commit().unwrap();
    let view = design.view();
    assert!(view.record("Recipe", "rec:a").unwrap().is_some());
    assert_eq!(
        shown(&all(view.links_out("rec:a", Some("MADE_BY")))),
        ["MADE_BY rec:a -> crew:me"]
    );

    let mut b = batch_for(&design, "crew:me");
    b.put_record("Recipe", "rec:b", recipe("B"), Expect::New)
        .unwrap();
    assert_eq!(all(b.links_out("rec:b", None)).len(), 1);
    b.discard();
    let view = design.view();
    assert!(view.record("Recipe", "rec:b").unwrap().is_none());
    assert!(
        all(view.links_in("crew:me", None))
            .iter()
            .all(|l| l.from != "rec:b")
    );
}

#[test]
fn a_write_made_by_an_after_rule_starts_no_after_rule_of_its_own() {
    let design = design();
    let runs = Arc::new(AtomicU64::new(0));
    let counted = Arc::clone(&runs);
    design
        .register_rule(Rule::after_write(
            "shadow",
            Scope::of("Recipe"),
            move |batch, written, _| {
                counted.fetch_add(1, Ordering::Relaxed);
                if let Written::RecordPut { record, .. } = written
                    && !record.id.ends_with(":shadow")
                {
                    let id = format!("{}:shadow", record.id);
                    batch.put_record("Recipe", &id, recipe("Shadow"), Expect::Either)?;
                }
                Ok(Fields::new())
            },
        ))
        .unwrap();
    let mut b = batch(&design);
    b.put_record("Recipe", "rec:a", recipe("A"), Expect::New)
        .unwrap();
    assert!(b.record("Recipe", "rec:a:shadow").unwrap().is_some());
    assert_eq!(runs.load(Ordering::Relaxed), 1);
    // The credit names both.
    assert_eq!(b.records_named().len(), 2);
}

/// A record's own rules guard the links deleted with it; a link's rules run when the link alone is deleted.
#[test]
fn the_rules_before_a_delete_run_for_the_record_and_its_links_go_with_it() {
    let design = design();
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    design
        .register_rule(Rule::before_link_delete(
            "log link deletes",
            Scope::EveryType,
            move |_, link, _| {
                log.lock()
                    .unwrap()
                    .push(format!("{} {} -> {}", link.link_type, link.from, link.to));
                Ok(())
            },
        ))
        .unwrap();
    design
        .register_rule(Rule::before_record_delete(
            "keep accepted recipes",
            Scope::of("Recipe"),
            |_, record| match record.properties.get("status") {
                Some(status) if *status == "accepted".into() => Err(GraphError::refused(format!(
                    "{} is accepted and is not deleted",
                    record.id
                ))),
                _ => Ok(()),
            },
        ))
        .unwrap();
    let mut b = batch(&design);
    b.put_record("Recipe", "rec:a", recipe("A"), Expect::New)
        .unwrap();
    b.put_record("Recipe", "rec:b", recipe("B"), Expect::New)
        .unwrap();
    b.put_record(
        "Recipe",
        "rec:kept",
        props! {"name" => "Kept", "statement" => "Kept.", "status" => "accepted"},
        Expect::New,
    )
    .unwrap();
    b.put_link("NEEDS", "Recipe", "rec:a", "Recipe", "rec:b", props! {})
        .unwrap();
    b.put_link("NEEDS", "Recipe", "rec:kept", "Recipe", "rec:a", props! {})
        .unwrap();
    b.put_link("NEEDS", "Recipe", "rec:kept", "Recipe", "rec:b", props! {})
        .unwrap();
    assert!(b.delete_record("Recipe", "rec:a").unwrap());
    assert!(seen.lock().unwrap().is_empty());
    assert!(b.link("NEEDS", "rec:kept", "rec:a").unwrap().is_none());
    assert!(b.delete_link("NEEDS", "rec:kept", "rec:b").unwrap());
    assert_eq!(*seen.lock().unwrap(), ["NEEDS rec:kept -> rec:b"]);
    assert_eq!(
        b.delete_record("Recipe", "rec:kept")
            .unwrap_err()
            .to_string(),
        "rec:kept is accepted and is not deleted"
    );
    assert!(b.record("Recipe", "rec:kept").unwrap().is_some());
    assert!(!b.delete_record("Recipe", "rec:a").unwrap());
    let receipt = b.commit().unwrap();
    // Created and deleted in one batch: no entry for rec:a or its links.
    assert_eq!(receipt.changes.entries.len(), 2);
}

#[test]
fn a_reading_gives_the_extra_fields_of_the_read_rules_and_a_failing_one_does_not_fail_the_read() {
    let design = design();
    design
        .register_rule(Rule::when_read(
            "links in",
            Scope::of("Recipe"),
            |reader, record| {
                let n = reader.links_in(&record.id, None)?.count();
                Ok(vec![("links_in".to_string(), Value::Int(n as i64))])
            },
        ))
        .unwrap();
    design
        .register_rule(Rule::when_read("broken", Scope::EveryType, |_, _| {
            Err(GraphError::refused("cannot"))
        }))
        .unwrap();
    let mut b = batch(&design);
    b.put_record("Recipe", "rec:a", recipe("A"), Expect::New)
        .unwrap();
    b.put_record("Recipe", "rec:b", recipe("B"), Expect::New)
        .unwrap();
    b.put_link("NEEDS", "Recipe", "rec:b", "Recipe", "rec:a", props! {})
        .unwrap();
    // Through the batch, its own writes are read.
    let in_batch = b.reading("Recipe", "rec:a").unwrap().unwrap();
    assert_eq!(in_batch.fields, [("links_in".to_string(), Value::Int(1))]);
    b.commit().unwrap();
    let reading = design.view().reading("Recipe", "rec:a").unwrap().unwrap();
    assert_eq!(reading.record.id, "rec:a");
    assert_eq!(reading.fields, [("links_in".to_string(), Value::Int(1))]);
    assert_eq!(reading.failed_rules, ["broken"]);
    assert!(
        design
            .view()
            .reading("Recipe", "rec:none")
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_rule_is_registered_only_before_the_seal_and_only_at_a_point_its_type_can_reach() {
    let design = design();
    let wrong = design.register_rule(Rule::before_link_put(
        "a link rule on a record type",
        Scope::of("Recipe"),
        |_, _| Ok(()),
    ));
    assert!(
        matches!(wrong, Err(e) if matches!(e.reason(), Some(graph::Reason::RuleScopeWrong { .. })))
    );
    let unknown = design.register_rule(Rule::before_record_put(
        "on nothing",
        Scope::of("Nothing"),
        |_, _| Ok(()),
    ));
    assert_eq!(
        unknown.unwrap_err().to_string(),
        "Nothing is not a record type of this schema"
    );
    drop(batch(&design));
    let late = design.register_rule(Rule::before_record_put("late", Scope::EveryType, |_, _| {
        Ok(())
    }));
    assert!(
        matches!(late, Err(e) if matches!(e.reason(), Some(graph::Reason::RegisteredTooLate { .. })))
    );
    assert!(design.rules().unwrap().is_empty());
}
