//! `graph`'s own tests (detailed design 3, section 8), beside the checks of its interfaces; and the design's
//! identity across opens.

mod common;

use std::time::Duration;

use common::{all, batch, design, design_and_store, design_named, recipe, settings};
use graph::{
    Beside, Design, Expect, GraphError, Identity, Properties, ReadCounter, ReadKind, Reader,
    StopSignal, Value, WriterFacts, content_hash, key_spaces, props,
};
use store::stand_in::StandInStore;
use store::{Direction, KeyRange, OpenStore as _};

// ---- identity ----------------------------------------------------------------------------------------------

#[test]
fn a_design_keeps_its_identity_across_opens_and_refuses_another() {
    let (design, store) = design_named("00000000000000aa", "first name");
    let mut b = design
        .batch(Duration::from_secs(1), WriterFacts::nobody("a test"))
        .unwrap();
    b.set_name("second name");
    b.commit().unwrap();
    drop(design);
    let reopened = Design::from_store(settings(), store.clone(), None).unwrap();
    assert_eq!(
        reopened.identity(),
        Identity::new("00000000000000aa", "second name")
    );
    // The same id given again opens it, and keeps the stored name.
    drop(reopened);
    let again = Design::from_store(
        settings(),
        store.clone(),
        Some(Identity::new("00000000000000aa", "other")),
    )
    .unwrap();
    assert_eq!(again.identity().name, "second name");
    // Another id is refused.
    drop(again);
    let refused = Design::from_store(
        settings(),
        store,
        Some(Identity::new("00000000000000bb", "x")),
    );
    assert!(matches!(
        refused,
        Err(e) if matches!(e.reason(), Some(graph::Reason::IdentityMismatch { stored, given })
            if stored == "00000000000000aa" && given == "00000000000000bb")
    ));
}

#[test]
fn a_store_with_no_identity_is_given_one_in_its_first_commit_or_refused() {
    let empty = StandInStore::new(&key_spaces()).unwrap();
    assert!(matches!(
        Design::from_store(settings(), empty, None),
        Err(e) if matches!(e.reason(), Some(graph::Reason::NoIdentity))
    ));
    let empty = StandInStore::new(&key_spaces()).unwrap();
    assert_eq!(empty.last_commit_number().get(), 0);
    let design = Design::from_store(
        settings(),
        empty,
        Some(Identity::new("00000000000000cc", "new")),
    )
    .unwrap();
    assert_eq!(design.view().commit_number().get(), 1);
    assert_eq!(design.identity(), Identity::new("00000000000000cc", "new"));
    // A store opened without the design's key spaces is refused.
    let wrong = StandInStore::new(&[]).unwrap();
    assert!(matches!(
        Design::from_store(
            settings(),
            wrong,
            Some(Identity::new("00000000000000dd", "x"))
        ),
        Err(GraphError::Storage(_))
    ));
}

// ---- writes ------------------------------------------------------------------------------------------------

#[test]
fn a_write_that_changes_nothing_makes_no_entry_keeps_the_stamps_and_still_names_the_record() {
    let design = design();
    let mut b = batch(&design);
    b.put_record("Recipe", "rec:a", recipe("A"), Expect::New)
        .unwrap();
    b.commit().unwrap();
    let stamps = design.view().stamps("Recipe", "rec:a").unwrap().unwrap();

    let mut b = batch(&design);
    // The same properties, with the schema's default given outright.
    let mut same = recipe("A");
    same.insert("status".into(), "proposed".into());
    b.put_record("Recipe", "rec:a", same, Expect::Existing)
        .unwrap();
    b.change_record("Recipe", "rec:a", props! {"priority" => "medium"}, &[])
        .unwrap();
    assert_eq!(
        b.records_named(),
        [
            ("Recipe".to_string(), "rec:a".to_string()),
            ("Recipe".to_string(), "rec:a".to_string())
        ]
    );
    let receipt = b.commit().unwrap();
    assert!(!receipt.committed);
    assert!(receipt.changes.entries.is_empty());
    assert_eq!(
        design.view().stamps("Recipe", "rec:a").unwrap(),
        Some(stamps)
    );
}

/// Every key and value of every key space, as a store view reads them.
fn everything(store: StandInStore) -> Vec<(String, Vec<u8>, Vec<u8>)> {
    let view = store.view().unwrap();
    let mut all = Vec::new();
    for space in key_spaces() {
        for item in view
            .scan(space.name(), KeyRange::all(), Direction::Forwards)
            .unwrap()
        {
            let (key, value) = item.unwrap();
            all.push((space.name().to_string(), key, value));
        }
    }
    all
}

#[test]
fn the_same_record_written_two_ways_stores_the_same_bytes() {
    let write = |assessment: Properties| {
        let (design, store) = design_and_store();
        let mut b = batch(&design);
        b.put_record("Recipe", "rec:a", recipe("A"), Expect::New)
            .unwrap();
        b.put_record("Gauge", "gauge:1", assessment, Expect::New)
            .unwrap();
        b.commit().unwrap();
        (design, store)
    };
    let mut one = Properties::new();
    one.insert("target_id".into(), "rec:a".into());
    one.insert("dimension".into(), "reliability".into());
    one.insert("score".into(), Value::Int(1));
    let mut two = Properties::new();
    two.insert("score".into(), Value::Float(1.0));
    two.insert("dimension".into(), "reliability".into());
    two.insert("target_id".into(), "rec:a".into());
    let (one, stored_one) = write(one);
    let (_, stored_two) = write(two);
    // The whole number was widened to a decimal number, and the paired link drawn.
    let record = one.view().record("Gauge", "gauge:1").unwrap().unwrap();
    assert_eq!(record.properties["score"], Value::Float(1.0));
    assert_eq!(
        all(one.view().links_out("gauge:1", Some("GAUGED_ON"))).len(),
        1
    );
    assert_eq!(everything(stored_one), everything(stored_two));
}

#[test]
fn each_refusal_comes_back_in_the_programs_words() {
    let design = design();
    let mut b = batch(&design);
    b.put_record("Recipe", "rec:a", recipe("A"), Expect::New)
        .unwrap();
    let refused = |e: Result<graph::WriteOutcome, GraphError>| e.unwrap_err().to_string();
    assert_eq!(
        refused(b.put_record("Nothing", "x", props! {}, Expect::New)),
        "Nothing is not a record type of this schema"
    );
    assert_eq!(
        refused(b.put_link("NOTHING", "Recipe", "rec:a", "Recipe", "rec:a", props! {})),
        "NOTHING is not a link type of this schema"
    );
    assert_eq!(
        refused(b.change_record("Recipe", "rec:none", props! {}, &[])),
        "there is no Recipe 'rec:none'"
    );
    assert_eq!(
        refused(b.put_link("NEEDS", "Recipe", "rec:a", "Recipe", "rec:none", props! {})),
        "there is no Recipe 'rec:none'"
    );
    // An end named under a type the schema does not declare does not exist under it.
    assert_eq!(
        refused(b.put_link("NEEDS", "Gizmo", "rec:a", "Recipe", "rec:a", props! {})),
        "there is no Gizmo 'rec:a'"
    );
    assert_eq!(
        refused(b.put_record("Recipe", "rec:a", recipe("A"), Expect::New)),
        "there is a Recipe 'rec:a' already"
    );
    assert_eq!(
        refused(b.put_record("Recipe", "rec:b", props! {"name" => "B"}, Expect::New)),
        "Recipe.statement is required and missing"
    );
    assert_eq!(
        refused(b.change_record("Recipe", "rec:a", props! {}, &["statement".to_string()])),
        "Recipe.statement is required and cannot be taken off"
    );
    let stamp = refused(b.change_record(
        "Recipe",
        "rec:a",
        props! {"server_created_at" => "2020-01-01T00:00:00.000000Z"},
        &[],
    ));
    assert_eq!(
        stamp,
        "Recipe.server_created_at is a time the store keeps itself; no write can set it"
    );
    let dangling = refused(b.put_record(
        "Query",
        "query:1",
        props! {"question" => "Why?", "asked_of" => "crew:nobody"},
        Expect::New,
    ));
    assert_eq!(
        dangling,
        "Query.asked_of names 'crew:nobody', and there is no such record"
    );
    let itself = b
        .put_link("NEEDS", "Recipe", "rec:a", "Recipe", "rec:a", props! {})
        .unwrap_err();
    assert!(matches!(itself, GraphError::RefusedBySchema(_)));
    assert_eq!(
        itself.to_string(),
        "NEEDS relates two different records, and 'rec:a' stands at both ends"
    );
    // None of them wrote anything.
    let receipt = b.commit().unwrap();
    assert_eq!(receipt.changes.entries.len(), 1);
}

#[test]
fn an_id_with_a_zero_byte_and_a_lookup_on_a_property_not_indexed_are_refused() {
    let design = design();
    let mut b = batch(&design);
    assert!(matches!(
        b.put_record("Recipe", "rec:\0", recipe("A"), Expect::New),
        Err(e) if matches!(e.reason(), Some(graph::Reason::BadId { .. }))
    ));
    b.discard();
    let view = design.view();
    assert!(matches!(
        view.records_by_property("Recipe", "statement", &"x".into()),
        Err(e) if matches!(e.reason(), Some(graph::Reason::NotIndexed { .. }))
    ));
    assert!(matches!(
        view.records_by_property("Recipe", "name", &Value::Float(1.0)),
        Err(e) if matches!(e.reason(), Some(graph::Reason::NotIndexed { .. }))
    ));
}

// ---- reads -------------------------------------------------------------------------------------------------

#[test]
fn the_content_hash_is_the_sha_256_of_the_properties_as_json() {
    // Expected values computed outside Rust: SHA-256 of the properties as compact JSON with sorted keys.
    let design = design();
    let mut b = batch(&design);
    b.put_record(
        "Recipe",
        "rec:a",
        props! {"name" => "Auth", "statement" => "Users sign in."},
        Expect::New,
    )
    .unwrap();
    b.put_record(
        "Recipe",
        "rec:b",
        props! {"name" => "Ünïcode — dash", "statement" => "中文 text", "status" => "accepted", "priority" => "high"},
        Expect::New,
    )
    .unwrap();
    b.put_record(
        "Gauge",
        "gauge:1",
        props! {"target_id" => "crate:a", "dimension" => "reliability", "score" => 0.5, "confidence" => 1},
        Expect::New,
    )
    .unwrap();
    b.commit().unwrap();
    let view = design.view();
    let hash = |t: &str, id: &str| view.content_hash(t, id).unwrap().unwrap();
    assert_eq!(
        hash("Recipe", "rec:a"),
        "sha256:082408c03bb532138db7569e973a31e16eaa632e8a3b133fed3a108904e22e94"
    );
    assert_eq!(
        hash("Recipe", "rec:b"),
        "sha256:5040aa82e6c56dab126d7f819df23820b16166f8f70c384ac3e02e8dc1fd2f49"
    );
    assert_eq!(
        hash("Gauge", "gauge:1"),
        "sha256:e6d1b554e728538209b8299d9b258719b6f8eb9bc99ef038ade68373c33a7f3e"
    );
    let mut lists = Properties::new();
    lists.insert("name".into(), "Lists".into());
    lists.insert("tags".into(), Value::List(vec!["a".into(), "b".into()]));
    lists.insert("flag".into(), true.into());
    lists.insert("nothing".into(), Value::Null);
    lists.insert("n".into(), Value::Int(-42));
    assert_eq!(
        content_hash(&lists),
        "sha256:1afbc31a6942fc8c4528ce07c2d06eb89d0e7a05a6b37938c78aab6f2613a887"
    );
}

#[test]
fn a_read_counter_counts_each_ask_and_a_stop_signal_stops_a_stream() {
    let design = design();
    let mut b = batch(&design);
    for i in 0..600 {
        b.put_record("Recipe", &format!("rec:{i:03}"), recipe("R"), Expect::New)
            .unwrap();
    }
    b.commit().unwrap();
    let counter = ReadCounter::new();
    let view = design.view().with_counter(counter.clone());
    view.record("Recipe", "rec:001").unwrap();
    view.record_by_id("rec:002").unwrap();
    assert_eq!(counter.total(), 2);
    assert_eq!(counter.get(ReadKind::Record), 1);

    let stop = StopSignal::new();
    let view = design.view().with_stop(stop.clone());
    let mut stream = view.records_of_type("Recipe").unwrap();
    assert!(stream.next().unwrap().is_ok());
    stop.raise();
    assert!(matches!(stream.next(), Some(Err(GraphError::Stopped))));
}

/// What a call puts beside a view or a batch is met by whoever reads through it, and by nobody who reads the design
/// another way, before or after; nothing of it is written.
#[test]
fn what_is_put_beside_a_view_or_a_batch_is_that_ones_alone() {
    let design = design();
    let said = |reader: &dyn Reader| reader.beside().and_then(|b| b.get::<u8>().copied());
    let view = design.view().with_beside(Beside::of(7_u8));
    assert_eq!(said(&view), Some(7));
    assert_eq!(said(&view.with_stop(StopSignal::new())), Some(7));
    assert_eq!(view.beside().unwrap().get::<u16>(), None, "of another type");
    assert_eq!(said(&design.view()), None);
    let mut b = batch(&design);
    assert_eq!(said(&b), None);
    b.set_beside(Beside::of(8_u8));
    b.put_record("Recipe", "rec:1", recipe("R"), Expect::New)
        .unwrap();
    assert_eq!(said(&b), Some(8));
    b.commit().unwrap();
    assert_eq!(said(&design.view()), None);
    assert_eq!(said(&batch(&design)), None);
}

/// A stop signal with a time of its own (interface 3, section 3): it is raised of itself once the time has passed and
/// stops a stream as one raised by hand does; it says so only when a reader asked after that, so what was read to its
/// end before is known to be whole; raising the signal it was made from raises it, and its time raises nothing else.
#[test]
fn a_stop_signal_with_a_time_stops_a_stream_once_it_has_passed_and_says_whether_it_did() {
    let design = design();
    let mut b = batch(&design);
    b.put_record("Recipe", "rec:a", recipe("A"), Expect::New)
        .unwrap();
    b.commit().unwrap();
    let call = StopSignal::new();
    let past = std::time::Instant::now();
    let later = past + std::time::Duration::from_secs(600);
    let read = |signal: &StopSignal| {
        let view = design.view().with_stop(signal.clone());
        view.records_of_type("Recipe").unwrap().next()
    };
    let timed = call.with_time(later);
    assert!(matches!(read(&timed), Some(Ok(_))));
    assert!(!timed.time_stopped_it());
    let ended = call.with_time(past);
    assert!(!ended.time_stopped_it(), "nobody has asked it since");
    assert!(matches!(read(&ended), Some(Err(GraphError::Stopped))));
    assert!(ended.time_stopped_it() && ended.clone().time_stopped_it());
    assert!(
        !call.is_raised() && !timed.is_raised(),
        "it raised no other"
    );
    call.raise();
    assert!(timed.is_raised() && !timed.time_stopped_it());
}

/// A stop signal put around a batch (interface 3, section 3): once raised, the next pull on a
/// stream of the batch, and of the view it writes over, ends with "stopped", and the batch answers that it is
/// stopped. Before it is raised, both read as they would with none.
#[test]
fn a_stop_signal_put_around_a_batch_stops_its_streams_and_the_view_it_writes_over() {
    let design = design();
    let mut b = batch(&design);
    for i in 0..10 {
        b.put_record("Recipe", &format!("rec:{i:03}"), recipe("R"), Expect::New)
            .unwrap();
    }
    b.commit().unwrap();

    let mut b = batch(&design);
    assert!(!b.is_stopped(), "a batch with no signal around it");
    let stop = StopSignal::new();
    b.set_stop(stop.clone());
    assert!(!b.is_stopped(), "a signal not yet raised");
    assert_eq!(b.records_of_type("Recipe").unwrap().count(), 10);
    let mut stream = b.records_of_type("Recipe").unwrap();
    let mut before = b.view_before_writes().records_of_type("Recipe").unwrap();
    assert!(stream.next().unwrap().is_ok());
    assert!(before.next().unwrap().is_ok());
    stop.raise();
    assert!(b.is_stopped());
    assert!(b.view_before_writes().is_stopped());
    assert!(matches!(stream.next(), Some(Err(GraphError::Stopped))));
    assert!(matches!(before.next(), Some(Err(GraphError::Stopped))));
    drop((stream, before));
    b.discard();
}
