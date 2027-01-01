//! Who a record or a link was last written for, and through which agent (choice G9).
//!
//! It is kept in a program that asks for it ([`crate::Settings::last_writer`]), after the properties: a record's or a
//! link's stored value is what it was before, and then, where anybody was named, one MessagePack list of who it was
//! written for, the agent acting for them, and whether a file said so. A reader of the properties stops at their end, so
//! a program built before this was kept reads such a value as it reads every other, and the value it writes in its place
//! names nobody. So a name never stands beside a change somebody else made.
//!
//! What was written for nobody named, and what was written before this was kept, answer "unknown": nothing is stored for
//! either, and neither is guessed.

use rmp_serde::Deserializer;
use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::{GraphError, StampOrigin, WriterFacts};

/// Who the last write that changed a record or a link was for, and through which agent it was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastWriter {
    /// Who it was written for: the id the batch was opened with ([`WriterFacts::writes_for`]), or `None` when nobody was
    /// named.
    pub writes_for: Option<String>,
    /// The agent acting for them, when one was named.
    pub acting_agent: Option<String>,
    /// Whether that was written here, or is what a file said that was brought in.
    pub origin: StampOrigin,
}

impl LastWriter {
    /// Nobody known: what was written for nobody named, or before this was kept.
    pub fn unknown() -> Self {
        LastWriter {
            writes_for: None,
            acting_agent: None,
            origin: StampOrigin::Written,
        }
    }

    /// Whether neither a person nor an agent is known.
    pub fn is_unknown(&self) -> bool {
        self.writes_for.is_none() && self.acting_agent.is_none()
    }

    /// The writer a batch was opened for.
    fn of(facts: &WriterFacts) -> Self {
        LastWriter {
            writes_for: facts.writes_for.clone(),
            acting_agent: facts.acting_agent.clone(),
            origin: StampOrigin::Written,
        }
    }

    /// What a file said, marked so; nobody known when it named neither.
    fn brought(said: &LastWriter) -> Self {
        match said.is_unknown() {
            true => LastWriter::unknown(),
            false => LastWriter {
                origin: StampOrigin::Imported,
                ..said.clone()
            },
        }
    }
}

/// Who a record or a link was last written for, once it is written.
///
/// - A write that changes none of its properties leaves who it was, `held`.
/// - One that changes them is for whoever the batch was opened for, in a program that keeps it (`keeps`). In one that does
///   not, nobody is known from then on: the name that stood there is not of this change.
/// - A file (`from_a_file`) is believed for what it says, which is marked as brought in. One that says nothing leaves a
///   record it did not change as it was, and one it changed or made with nobody known: who ran the import did not write
///   it.
pub(crate) fn after_a_write(
    keeps: bool,
    held: Option<LastWriter>,
    changed: bool,
    facts: &WriterFacts,
    from_a_file: Option<Option<&LastWriter>>,
) -> LastWriter {
    match from_a_file {
        Some(Some(said)) if keeps => LastWriter::brought(said),
        None if keeps && changed => LastWriter::of(facts),
        _ if changed => LastWriter::unknown(),
        _ => held.unwrap_or_else(LastWriter::unknown),
    }
}

/// Put the writer after the properties in `value`; nothing when nobody is known.
pub(crate) fn encode_after(value: &mut Vec<u8>, writer: &LastWriter) -> Result<(), GraphError> {
    if writer.is_unknown() {
        return Ok(());
    }
    let imported = writer.origin == StampOrigin::Imported;
    let parts = (&writer.writes_for, &writer.acting_agent, imported);
    rmp_serde::encode::write(value, &parts)
        .map_err(|e| GraphError::Storage(format!("who wrote it last does not write: {e}")))
}

/// The writer after the properties that `bytes` begins with; nobody known when nothing follows them.
pub(crate) fn decode_after(bytes: &[u8]) -> Result<LastWriter, GraphError> {
    let unreadable = |e: &dyn std::fmt::Display| {
        GraphError::Storage(format!("who wrote it last does not read: {e}"))
    };
    let mut properties = Deserializer::new(std::io::Cursor::new(bytes));
    IgnoredAny::deserialize(&mut properties).map_err(|e| unreadable(&e))?;
    let end = usize::try_from(properties.position()).map_err(|e| unreadable(&e))?;
    let after = bytes.get(end..).unwrap_or_default();
    if after.is_empty() {
        return Ok(LastWriter::unknown());
    }
    let (writes_for, acting_agent, imported): (Option<String>, Option<String>, bool) =
        rmp_serde::from_slice(after).map_err(|e| unreadable(&e))?;
    let origin = match imported {
        true => StampOrigin::Imported,
        false => StampOrigin::Written,
    };
    Ok(LastWriter {
        writes_for,
        acting_agent,
        origin,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Established;
    use crate::stamps::{
        Stamps, decode_properties, decode_record, decode_record_writer, encode_link, encode_record,
    };
    use crate::{Properties, Value, props};

    fn writer(
        writes_for: Option<&str>,
        acting_agent: Option<&str>,
        origin: StampOrigin,
    ) -> LastWriter {
        LastWriter {
            writes_for: writes_for.map(str::to_string),
            acting_agent: acting_agent.map(str::to_string),
            origin,
        }
    }

    fn facts(writes_for: Option<&str>, acting_agent: Option<&str>) -> WriterFacts {
        WriterFacts {
            writes_for: writes_for.map(str::to_string),
            established: Established::CallerSaid,
            acting_agent: acting_agent.map(str::to_string),
        }
    }

    /// Properties of every kind of value, and none at all.
    fn of_every_kind() -> Vec<Properties> {
        let nested = Value::Map([("of".to_string(), Value::Null)].into_iter().collect());
        vec![
            props! {},
            props! {"name" => "Auth"},
            props! {
                "text" => "é".repeat(70_000), "whole" => -3, "number" => 0.5, "yes" => true,
                "list" => Value::List(vec![Value::from("a"), Value::Int(1), nested.clone()]),
                "map" => nested,
            },
            (0..40).map(|n| (format!("p{n}"), Value::Int(n))).collect(),
        ]
    }

    /// The reading of the properties is the one a program built before this was kept has: it stops where they end.
    #[test]
    fn the_writer_stands_after_the_properties_where_reading_them_never_comes() {
        let time = Some("2026-01-03T00:00:00.000000Z".to_string());
        let stamps = Stamps {
            created: time.clone(),
            changed: time.clone(),
            words: time,
            answered: None,
            origin: StampOrigin::Written,
        };
        let long = "a".repeat(70_000);
        for properties in of_every_kind() {
            for said in [
                writer(Some("crew:a"), Some("agent:x"), StampOrigin::Written),
                writer(Some("crew:a"), None, StampOrigin::Imported),
                writer(None, Some(&long), StampOrigin::Written),
            ] {
                let record = encode_record(&stamps, &properties, &said).unwrap();
                assert_eq!(
                    decode_record(&record).unwrap(),
                    (stamps.clone(), properties.clone())
                );
                assert_eq!(decode_record_writer(&record).unwrap(), said);
                let link = encode_link(&properties, &said).unwrap();
                assert_eq!(decode_properties(&link).unwrap(), properties);
                assert_eq!(decode_after(&link).unwrap(), said);
            }
            // With nobody known the value is byte for byte what it was before this was kept.
            let unknown = LastWriter::unknown();
            let link = encode_link(&properties, &unknown).unwrap();
            assert_eq!(link, rmp_serde::to_vec(&properties).unwrap());
            assert_eq!(decode_after(&link).unwrap(), unknown);
            let record = encode_record(&stamps, &properties, &unknown).unwrap();
            assert!(record.ends_with(&link));
            assert_eq!(decode_record_writer(&record).unwrap(), unknown);
        }
    }

    #[test]
    fn what_follows_the_properties_and_is_no_writer_is_refused_and_not_guessed_at() {
        let mut value = encode_link(&props! {"name" => "x"}, &LastWriter::unknown()).unwrap();
        value.push(0xc1);
        assert!(matches!(decode_after(&value), Err(GraphError::Storage(_))));
        assert!(matches!(decode_after(&[]), Err(GraphError::Storage(_))));
    }

    #[test]
    fn a_change_is_for_whoever_made_it_and_a_write_that_changes_nothing_leaves_the_name() {
        let before = writer(Some("crew:a"), None, StampOrigin::Written);
        let b = facts(Some("crew:b"), Some("agent:x"));
        let held = || Some(before.clone());
        let by_b = writer(Some("crew:b"), Some("agent:x"), StampOrigin::Written);
        assert_eq!(after_a_write(true, None, true, &b, None), by_b);
        assert_eq!(after_a_write(true, held(), true, &b, None), by_b);
        assert_eq!(after_a_write(true, held(), false, &b, None), before);
        // For nobody named, nobody is known, whoever it was before.
        let nobody = WriterFacts::nobody("a test");
        assert!(after_a_write(true, held(), true, &nobody, None).is_unknown());
        // A program that does not keep it takes the name away with the change, and adds none.
        assert!(after_a_write(false, held(), true, &b, None).is_unknown());
        assert_eq!(after_a_write(false, held(), false, &b, None), before);
    }

    #[test]
    fn a_file_is_believed_for_what_it_says_and_one_that_says_nothing_names_nobody() {
        let before = writer(Some("crew:a"), None, StampOrigin::Written);
        let (b, held) = (facts(Some("crew:b"), None), || Some(before.clone()));
        let said = writer(Some("crew:c"), None, StampOrigin::Written);
        let brought = writer(Some("crew:c"), None, StampOrigin::Imported);
        for changed in [true, false] {
            let of_the_file = after_a_write(true, held(), changed, &b, Some(Some(&said)));
            assert_eq!(of_the_file, brought);
        }
        assert!(after_a_write(true, None, true, &b, Some(None)).is_unknown());
        assert!(after_a_write(true, held(), true, &b, Some(None)).is_unknown());
        assert_eq!(after_a_write(true, held(), false, &b, Some(None)), before);
        // One that names neither says nobody, and nothing of where that came from.
        let neither = writer(None, None, StampOrigin::Imported);
        let none = after_a_write(true, held(), true, &b, Some(Some(&neither)));
        assert_eq!(none, LastWriter::unknown());
        // A program that does not keep it takes none from a file.
        assert!(after_a_write(false, None, true, &b, Some(Some(&said))).is_unknown());
        let as_it_was = after_a_write(false, held(), false, &b, Some(Some(&said)));
        assert_eq!(as_it_was, before);
    }
}
