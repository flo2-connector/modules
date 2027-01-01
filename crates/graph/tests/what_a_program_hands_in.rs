//! What a program hands in when it opens a store (`graph::Settings`), each choice tried both ways, and a kind's
//! rule as a program that must not lose one uses it.
#![cfg(feature = "stand-in")]

mod common;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{all, batch, recipe, settings};
use graph::stand_in::StandInReader;
use graph::{
    Design, Expect, GraphError, Identity, ImportWrite, ImportedTimes, Reader, Reason, Rule, Schema,
    Scope, Settings, Value, Versions, Writer, WriterFacts, key_spaces, props,
};
use store::OpenStore as _;
use store::stand_in::StandInStore;

/// A schema of these files, each a name, a version and one record type with a name of its own.
fn files(files: &[(&str, u32, &str)]) -> Settings {
    let texts: Vec<(String, String)> = files
        .iter()
        .map(|(name, version, record_type)| {
            let types = format!(
                "  node_types:\n    {record_type}: {{ properties: {{ name: {{ type: string, required: true, fulltext: \
                 true }}, size: {{ type: float }}, note: {{ type: string, default: none }} }} }}\n"
            );
            let text = format!("schema:\n  name: {name}\n  version: {version}\n{types}");
            (format!("{name}.yaml"), text)
        })
        .collect();
    let texts: Vec<(&str, &str)> = texts.iter().map(|(n, t)| (&n[..], &t[..])).collect();
    let schema = Schema::read(&texts, &schema::Settings::default()).expect("the files read");
    Settings::new(Box::leak(Box::new(schema)))
}

fn new_store() -> StandInStore {
    StandInStore::new(&key_spaces()).expect("a stand-in store")
}

fn named() -> Option<Identity> {
    Some(Identity::new("0123456789abcdef", "one"))
}

fn versions(of: &[(&str, u32)]) -> BTreeMap<String, u32> {
    of.iter().map(|(n, v)| (n.to_string(), *v)).collect()
}

/// Put one record of the type, in a commit of its own.
fn put(design: &Design, record_type: &str, id: &str) {
    let mut b = batch(design);
    b.put_record(record_type, id, props! {"name" => id}, Expect::New)
        .unwrap();
    b.commit().unwrap();
}

/// The one value of `meta`, as names.
fn names_in_meta(store: &StandInStore) -> Vec<String> {
    let view = store.view().unwrap();
    let mut all = view
        .scan("meta", store::KeyRange::all(), store::Direction::Forwards)
        .unwrap();
    let (_, bytes) = all.next().expect("one value").unwrap();
    let meta: BTreeMap<String, Value> = rmp_serde::from_slice(&bytes).unwrap_or_else(|_| {
        // Its values are of several kinds; the names are what is asked for here.
        let names: BTreeMap<String, serde::de::IgnoredAny> = rmp_serde::from_slice(&bytes).unwrap();
        names.into_keys().map(|n| (n, Value::Null)).collect()
    });
    meta.into_keys().collect()
}

// ---- versions ----------------------------------------------------------------------------------------------

#[test]
fn with_a_version_for_each_file_an_older_store_opens_and_the_next_commit_raises_it() {
    let store = new_store();
    let old = files(&[("tools", 1, "Tool"), ("walls", 4, "Wall")]);
    let design = Design::from_store(old, store.clone(), named()).unwrap();
    assert_eq!(design.made_under(), None);
    put(&design, "Tool", "saw");
    drop(design);

    let new = files(&[("tools", 2, "Tool"), ("walls", 4, "Wall")]);
    let design = Design::from_store(new, store, None).unwrap();
    assert!(design.view().record("Tool", "saw").unwrap().is_some());
    let was = versions(&[("tools", 1), ("walls", 4)]);
    assert_eq!(design.written_by_schema(), was, "reading raises nothing");
    put(&design, "Wall", "north");
    assert_eq!(
        design.written_by_schema(),
        versions(&[("tools", 2), ("walls", 4)])
    );
}

#[test]
fn with_a_version_for_each_file_a_store_with_a_newer_one_is_refused() {
    let store = new_store();
    let new = files(&[("tools", 3, "Tool")]);
    drop(Design::from_store(new, store.clone(), named()).unwrap());
    let before = store.last_commit_number();
    let old = files(&[("tools", 2, "Tool")]);
    let refused = Design::from_store(old, store.clone(), None).unwrap_err();
    let reason = Reason::FileIsNewer {
        file: "tools".into(),
        found: 3,
        known: 2,
    };
    assert_eq!(refused.reason(), Some(&reason));
    assert_eq!(store.last_commit_number(), before);
}

/// Two programs with one store: what the one with fewer files leaves there says nothing of the other's any less.
#[test]
fn a_file_the_program_was_not_given_keeps_its_version_through_a_commit() {
    let store = new_store();
    let both = files(&[("tools", 1, "Tool"), ("walls", 4, "Wall")]);
    let design = Design::from_store(both, store.clone(), named()).unwrap();
    put(&design, "Wall", "north");
    drop(design);

    let one = files(&[("tools", 2, "Tool")]);
    let design = Design::from_store(one, store.clone(), None).unwrap();
    put(&design, "Tool", "saw");
    let after = versions(&[("tools", 2), ("walls", 4)]);
    assert_eq!(design.written_by_schema(), after);
    drop(design);

    let older = files(&[("tools", 2, "Tool"), ("walls", 3, "Wall")]);
    let refused = Design::from_store(older, store, None).unwrap_err();
    assert!(matches!(
        refused.reason(),
        Some(Reason::FileIsNewer { file, .. }) if file == "walls"
    ));
}

#[test]
fn a_store_that_says_its_version_the_other_way_does_not_open() {
    let each = files(&[("tools", 1, "Tool")]);
    let one = Settings {
        versions: Versions::OneNumber {
            writes: 1,
            known: &[1],
        },
        ..each
    };
    for (first, then) in [(each, one), (one, each)] {
        let store = new_store();
        drop(Design::from_store(first, store.clone(), named()).unwrap());
        let refused = Design::from_store(then, store, None);
        assert!(
            matches!(refused, Err(GraphError::Storage(_))),
            "{refused:?}"
        );
    }
}

/// `files` under one number: what a program that knows these versions hands in, which makes a store under the last.
fn one_number(known: &'static [u32]) -> Settings {
    Settings {
        versions: Versions::OneNumber {
            writes: *known.last().unwrap(),
            known,
        },
        ..files(&[("tools", 1, "Tool")])
    }
}

/// A store written under a later version than it was made under is not opened by a program that does not know that
/// version, and told the first again it is the store it was.
#[test]
fn a_store_written_under_a_later_version_is_refused_by_a_program_that_does_not_know_it() {
    let store = new_store();
    let (older, newer) = (one_number(&[1]), one_number(&[1, 2]));
    drop(Design::from_store(older, store.clone(), named()).unwrap());
    let as_made = names_in_meta(&store);

    let under = |design: &Design| (design.made_under(), design.written_under());
    let design = Design::from_store(newer, store.clone(), None).unwrap();
    put(&design, "Tool", "saw");
    assert_eq!(under(&design), (Some(1), Some(1)), "no write raises it");
    let mut b = batch(&design);
    let mark = b.mark();
    b.write_under(2).unwrap();
    b.go_back(&mark);
    assert!(!b.commit().unwrap().committed, "gone back on");
    let mut b = batch(&design);
    b.write_under(2).unwrap();
    b.discard();
    assert_eq!(under(&design), (Some(1), Some(1)), "let go of");

    let mut b = batch(&design);
    b.write_under(2).unwrap();
    assert!(
        b.commit().unwrap().committed,
        "the version alone is a commit"
    );
    assert_eq!(under(&design), (Some(1), Some(2)));
    let mut b = batch(&design);
    b.write_under(2).unwrap();
    assert!(!b.commit().unwrap().committed, "it is under it already");
    drop(design);

    let refused = Design::from_store(older, store.clone(), None).unwrap_err();
    let reason = Reason::VersionNotKnown {
        found: 2,
        known: vec![1],
    };
    assert_eq!(refused.reason(), Some(&reason));
    let design = Design::from_store(newer, store.clone(), None).unwrap();
    assert_eq!(under(&design), (Some(1), Some(2)), "kept across an open");

    let mut b = batch(&design);
    b.write_under(1).unwrap();
    b.commit().unwrap();
    assert_eq!(under(&design), (Some(1), Some(1)));
    drop(design);
    assert_eq!(names_in_meta(&store), as_made);
    assert!(Design::from_store(older, store, None).is_ok());
}

#[test]
fn a_store_is_written_under_no_version_before_its_own_none_not_known_and_none_where_each_file_has_one()
 {
    let refused = |settings: Settings, version: u32| {
        let design = Design::from_store(settings, new_store(), named()).unwrap();
        let refused = batch(&design).write_under(version).unwrap_err();
        match refused.reason() {
            Some(Reason::NotWrittenUnder { version: of, may }) if *of == version => {
                (may.clone(), refused.to_string())
            }
            other => panic!("{other:?}"),
        }
    };
    let (may, words) = refused(one_number(&[1, 2]), 1);
    assert_eq!(may, [2], "made under 2");
    assert!(words.contains("version 1, only under 2"), "{words}");
    assert_eq!(refused(one_number(&[1, 2]), 3).0, [2]);
    let (may, words) = refused(files(&[("tools", 1, "Tool")]), 1);
    assert!(may.is_empty());
    assert!(
        words.contains("each file of its schema has its own"),
        "{words}"
    );
}

/// A store is looked at before it is opened for writing, which would change its files.
#[cfg(feature = "rocksdb")]
#[test]
fn a_store_that_is_refused_by_its_version_is_left_as_it_was_on_disk() {
    use graph::{OpenMode, Place};
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("graph-refused-{}", std::process::id()));
    let place = Place::Folder(folder.clone());
    let new = files(&[("tools", 3, "Tool")]);
    let design = Design::open(new, &place, OpenMode::MakeNew, named()).unwrap();
    let store = design.into_store().expect("the only handle");
    store.close().unwrap();
    let on_disk = || {
        let mut found: Vec<_> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|e| e.unwrap())
            .map(|e| (e.file_name(), e.metadata().unwrap().len()))
            .collect();
        found.sort();
        found
    };
    let before = on_disk();
    let old = files(&[("tools", 2, "Tool")]);
    let refused = Design::open(old, &place, OpenMode::OpenExisting, None).unwrap_err();
    assert!(matches!(refused.reason(), Some(Reason::FileIsNewer { .. })));
    let after = on_disk();
    let one_number = Settings {
        versions: Versions::OneNumber {
            writes: 1,
            known: &[1],
        },
        ..new
    };
    assert!(Design::look_first(new, &place).is_ok());
    assert!(Design::look_first(one_number, &place).is_err());
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(after, before);
}

// ---- what is kept ------------------------------------------------------------------------------------------

/// A program that asks for none of the further things leaves nothing of them in its store.
#[test]
fn the_plainest_program_keeps_two_times_and_five_things_of_its_store() {
    let store = new_store();
    let settings = files(&[("tools", 1, "Tool")]);
    let design = Design::from_store(settings, store.clone(), named()).unwrap();
    put(&design, "Tool", "saw");
    let mut b = batch(&design);
    b.change_record("Tool", "saw", props! {"name" => "hand saw"}, &[])
        .unwrap();
    let refused = b.mark_answered("Tool", "saw").unwrap_err();
    assert!(matches!(refused.reason(), Some(Reason::TimeNotKept { .. })));
    b.commit().unwrap();
    let stamps = design.view().stamps("Tool", "saw").unwrap().unwrap();
    assert!(stamps.created.is_some() && stamps.changed.is_some());
    assert_eq!((stamps.words, stamps.answered), (None, None));
    assert_eq!(
        names_in_meta(&store),
        [
            "followers",
            "id",
            "lists_kept_after",
            "name",
            "schema_files"
        ]
    );

    // Neither does a file bring one.
    let mut b = design
        .import_batch(Duration::from_secs(1), WriterFacts::nobody("a test"), false)
        .unwrap();
    let times = ImportedTimes {
        words: Some("2026-12-17T09:00:00.000000Z".into()),
        answered: Some("2026-12-17T09:00:00.000000Z".into()),
        ..ImportedTimes::default()
    };
    b.put_imported_record("Tool", "axe", props! {"name" => "axe"}, Some(times), None)
        .unwrap();
    b.commit().unwrap();
    let stamps = design.view().stamps("Tool", "axe").unwrap().unwrap();
    assert_eq!((stamps.words, stamps.answered), (None, None));
    assert!(!names_in_meta(&store).contains(&"newest_time".to_string()));
}

#[test]
fn the_names_of_the_later_times_are_a_callers_own_where_no_later_time_is_kept() {
    let plain = files(&[("tools", 1, "Tool")]);
    let keeping = Settings {
        later_times: true,
        ..plain
    };
    let refused = |settings: Settings, name: &str| {
        let design = Design::from_store(settings, new_store(), named()).unwrap();
        let mut b = batch(&design);
        let given = props! {"name" => "saw", name => "x"};
        b.put_record("Tool", "saw", given, Expect::New).is_err()
    };
    assert_eq!(plain.reserved_names().len(), 3);
    assert_eq!(keeping.reserved_names(), graph::STAMP_NAMES);
    for name in [graph::STAMP_CREATED, graph::STAMP_CHANGED, "server_seal"] {
        assert!(refused(plain, name) && refused(keeping, name), "{name}");
    }
    for name in [graph::STAMP_WORDS, graph::STAMP_ANSWERED] {
        assert!(!refused(plain, name) && refused(keeping, name), "{name}");
    }
}

#[test]
fn a_whole_number_for_a_number_is_widened_or_refused_as_the_program_says() {
    let plain = files(&[("tools", 1, "Tool")]);
    let widening = Settings {
        widen_whole_numbers: true,
        ..plain
    };
    let written = |settings: Settings| {
        let design = Design::from_store(settings, new_store(), named()).unwrap();
        let mut b = batch(&design);
        let given = props! {"name" => "saw", "size" => 2};
        b.put_record("Tool", "saw", given, Expect::New)?;
        let held = b.record("Tool", "saw")?.expect("held");
        Ok::<Value, GraphError>(held.properties["size"].clone())
    };
    assert_eq!(written(widening), Ok(Value::Float(2.0)));
    assert!(matches!(
        written(plain),
        Err(GraphError::RefusedBySchema(_))
    ));
}

// ---- the program's words -----------------------------------------------------------------------------------

fn in_capitals(reason: &Reason) -> String {
    graph::plain_words(reason).to_uppercase()
}

#[test]
fn a_refusal_is_said_in_the_programs_words_wherever_it_is_made() {
    let settings = Settings {
        words: in_capitals,
        ..settings()
    };
    let design = Design::from_store(settings, new_store(), named()).unwrap();
    let absent = || Reason::DoesNotExist {
        record_type: Some("Recipe".into()),
        id: "soup".into(),
    };
    let said = "THERE IS NO RECIPE 'SOUP'";
    let view = design.view();
    let mut b = batch(&design);
    let refused = b.change_record("Recipe", "soup", props! {}, &[]);
    assert_eq!(refused.unwrap_err().to_string(), said);
    // A module above makes one of the same kind, by whatever it reads or writes through.
    assert_eq!(view.refusal(absent()).to_string(), said);
    assert_eq!((&b as &dyn Writer).refusal(absent()).to_string(), said);
    let stand_in = StandInReader::new().with_settings(settings);
    assert_eq!(stand_in.refusal(absent()).to_string(), said);
    assert_eq!(view.refusal(absent()).reason(), Some(&absent()));
    // A store that another write holds says so in them too.
    let waited = Duration::from_millis(1);
    let busy = design.batch(waited, WriterFacts::nobody("a test"));
    let busy = busy.unwrap_err();
    assert!(matches!(busy, GraphError::Busy { .. }));
    assert_eq!(
        busy.to_string(),
        "ANOTHER WRITE HELD THE STORE FOR 1 MS; NOTHING WAS WRITTEN"
    );
}

#[test]
fn every_reader_answers_the_schema_it_was_opened_with() {
    let settings = settings();
    let design = Design::from_store(settings, new_store(), named()).unwrap();
    let (view, b) = (design.view(), batch(&design));
    let stand_in = StandInReader::new().with_settings(settings);
    for reader in [&view as &dyn Reader, &b, &stand_in] {
        assert!(std::ptr::eq(reader.schema(), settings.schema));
    }
    assert!(std::ptr::eq(design.schema(), settings.schema));
}

/// Each reason has words of its own that name what it is about.
#[test]
fn plain_words_name_what_a_refusal_is_about() {
    let paired = |deleting, names: Option<&str>| Reason::PairedLink {
        link_type: "HAS".into(),
        from: "a".into(),
        to: "b".into(),
        record_type: "Tool".into(),
        owner: "b".into(),
        property: "of".into(),
        far: "a".into(),
        names: names.map(str::to_string),
        deleting,
        otherwise: None,
    };
    let of = |s: &str| s.to_string();
    for (reason, named) in [
        (
            Reason::RecordTypeNotKnown(of("Tool")),
            vec!["Tool", "record type"],
        ),
        (
            Reason::LinkTypeNotKnown(of("HAS")),
            vec!["HAS", "link type"],
        ),
        (
            paired(true, Some("a")),
            vec!["HAS a -> b", "deleted", "Tool.of", "names a"],
        ),
        (paired(false, None), vec!["put", "names nothing"]),
        (Reason::NoIdentity, vec!["identity"]),
        (
            Reason::DoesNotExist {
                record_type: None,
                id: of("x"),
            },
            vec!["'x'"],
        ),
        (
            Reason::VersionNotKnown {
                found: 4,
                known: vec![1, 2],
            },
            vec!["version 4", "1, 2"],
        ),
        (
            Reason::NotIndexed {
                record_type: of("Tool"),
                property: of("size"),
                by_value: true,
            },
            vec!["Tool", "size", "only text"],
        ),
        (
            Reason::WrongBatch {
                ask: "setting the id",
            },
            vec!["setting the id"],
        ),
        (Reason::TimeNotKept { ask: "marking" }, vec!["marking"]),
    ] {
        let said = graph::plain_words(&reason);
        for part in named {
            assert!(said.contains(part), "{said:?} does not say {part:?}");
        }
    }
}

// ---- an import kept as it is held --------------------------------------------------------------------------

/// On the design and on its stand-in, which is held to the same.
#[test]
fn an_import_as_held_keeps_everything_as_it_was_handed_over_and_lists_what_is_faulted() {
    fn copy(b: &mut impl graph::ImportWriter) {
        let given = props! {"name" => "soup", "priority" => "urgent", "extra" => 1};
        let wrote = b
            .put_imported_record("Recipe", "soup", given, None, None)
            .unwrap();
        assert!(matches!(wrote, ImportWrite::Written(_)));
        let gauge = props! {"target_id" => "soup", "dimension" => "security", "score" => 1};
        b.put_imported_record("Gauge", "g", gauge, None, None)
            .unwrap();
        let link = props! {"weight" => 1};
        b.put_imported_link("NEEDS", "Recipe", "soup", "Gauge", "g", link, None)
            .unwrap();
        let unknown = b.put_imported_record("Nothing", "n", props! {}, None, None);
        assert_eq!(unknown.unwrap(), ImportWrite::Faulted);
        let held = b.record("Recipe", "soup").unwrap().expect("held");
        assert_eq!(
            held.properties,
            props! {"name" => "soup", "priority" => "urgent", "extra" => 1},
            "no default was filled in"
        );
        let held = b.record("Gauge", "g").unwrap().expect("held");
        assert_eq!(
            held.properties["score"],
            Value::Int(1),
            "nor a number widened"
        );
        let link = b.link("NEEDS", "soup", "g").unwrap().expect("held");
        assert_eq!(link.properties["weight"], Value::Int(1));
        let faulted: Vec<&str> = b
            .import_report()
            .faults
            .iter()
            .map(|f| &f.what[..])
            .collect();
        assert!(faulted.contains(&"Recipe soup") && faulted.contains(&"Nothing n"));
    }
    let (wait, facts) = (Duration::from_secs(1), WriterFacts::nobody("a copy"));
    let design = common::design();
    let mut b = design.import_batch_as_held(wait, facts.clone()).unwrap();
    copy(&mut b);
    b.commit().unwrap();
    assert!(design.view().record("Recipe", "soup").unwrap().is_some());
    let holding = StandInReader::new().with_settings(settings());
    let stand_in = graph::stand_in::StandInDesign::new("0123456789abcdef", holding);
    copy(&mut stand_in.import_batch_as_held(wait, facts).unwrap());
}

// ---- a rule that must not be lost --------------------------------------------------------------------------

/// A program keeps one rule on one type: a record of it that is open, of a parent that is private, is refused. What
/// the rule rests on: it is asked at a put and at a change; it is handed the record as it would be stored; it reads
/// the rest of the store; its refusal comes back in its own words; and an import does not ask it.
#[test]
fn a_rule_before_a_record_is_put_is_asked_at_each_write_of_its_type_and_at_no_import() {
    const WORDS: &str = "a recipe of a private draft is not kept open";
    let design = common::design();
    let handed = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&handed);
    let rule = Rule::before_record_put("private stays private", Scope::of("Recipe"), {
        move |held: &dyn Writer, put: &graph::RecordPut<'_>| {
            seen.lock().unwrap().push(put.record.properties.clone());
            let open =
                put.record.properties.get("status").and_then(Value::as_str) == Some("proposed");
            let parent = put
                .record
                .properties
                .get("rationale")
                .and_then(Value::as_str);
            let parent = match parent {
                Some(id) => held.record("Draft", id)?,
                None => None,
            };
            let private =
                parent.is_some_and(|p| p.properties["decision"] == Value::from("private"));
            if open && private {
                return Err(GraphError::refused(WORDS));
            }
            Ok(())
        }
    });
    design.register_rule(rule).unwrap();
    let mut b = batch(&design);
    let draft = props! {"name" => "D", "decision" => "private"};
    b.put_record("Draft", "d", draft, Expect::New).unwrap();
    assert!(handed.lock().unwrap().is_empty(), "another type's put");

    // At a put, by the default the schema filled in.
    let mut given = recipe("A");
    given.insert("rationale".into(), "d".into());
    let refused = b.put_record("Recipe", "a", given.clone(), Expect::New);
    let refused = refused.unwrap_err();
    assert_eq!(refused, GraphError::refused(WORDS));
    assert_eq!(refused.to_string(), WORDS);
    let last = handed.lock().unwrap().last().cloned().unwrap();
    assert_eq!(last["priority"], Value::from("medium"), "defaults included");
    assert!(b.record("Recipe", "a").unwrap().is_none());

    // At a change, by the whole record and not only what changes.
    given.insert("status".into(), "accepted".into());
    b.put_record("Recipe", "a", given.clone(), Expect::New)
        .unwrap();
    let opened = b.change_record("Recipe", "a", props! {"status" => "proposed"}, &[]);
    assert_eq!(opened, Err(GraphError::refused(WORDS)));
    let last = handed.lock().unwrap().last().cloned().unwrap();
    assert_eq!(last["statement"], given["statement"]);
    let held = b.record("Recipe", "a").unwrap().expect("held");
    assert_eq!(held.properties["status"], Value::from("accepted"));
    b.commit().unwrap();

    // Not by either import.
    let asked = handed.lock().unwrap().len();
    given.insert("status".into(), "proposed".into());
    let (wait, facts) = (Duration::from_secs(1), WriterFacts::nobody("a copy"));
    let mut b = design.import_batch(wait, facts.clone(), false).unwrap();
    b.put_imported_record("Recipe", "b", given.clone(), None, None)
        .unwrap();
    b.commit().unwrap();
    let mut b = design.import_batch_as_held(wait, facts).unwrap();
    b.put_imported_record("Recipe", "c", given, None, None)
        .unwrap();
    b.commit().unwrap();
    assert_eq!(handed.lock().unwrap().len(), asked);
    assert_eq!(all(design.view().records_of_type("Recipe")).len(), 3);
}
