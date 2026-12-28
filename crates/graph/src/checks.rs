//! The checks every ordinary write passes that belong to no kind: a reserved stamp name, widening a whole number, a
//! record-naming property, and a paired link (detailed design 3, section 3).

use std::collections::BTreeMap;

use schema::{PairedLink, PropertyDef, RefusalKind, Schema, TwinEnd, TypeKind};

/// The properties a type declares as naming a record, with the id each names here, sorted.
pub(crate) use schema::declared_refs as named_ids;

use crate::view::Ctx;
use crate::{GraphError, Properties, Reason, Settings, Value};

/// A caller's property under a reserved stamp name is refused (interface 3, rule 9).
pub(crate) fn refuse_stamp_names<'n>(
    settings: &Settings,
    type_name: &str,
    names: impl IntoIterator<Item = &'n String>,
) -> Result<(), GraphError> {
    for name in names {
        if settings.reserved_names().contains(&name.as_str()) {
            return Err(settings.refusal(Reason::TimeNamed {
                type_name: type_name.to_string(),
                property: name.clone(),
            }));
        }
    }
    Ok(())
}

/// Widen a whole number given for a number, in a program whose settings say so.
pub(crate) fn widen(
    settings: &Settings,
    defs: &BTreeMap<String, PropertyDef>,
    properties: &mut Properties,
) {
    if settings.widen_whole_numbers {
        schema::widen_whole_numbers(defs, properties);
    }
}

/// The refusal of a change that would remove a property the type requires.
pub(crate) fn cannot_be_unset(schema: &Schema, record_type: &str, name: &str) -> GraphError {
    GraphError::RefusedBySchema(schema.refusal(
        RefusalKind::TakenOff,
        TypeKind::Record,
        record_type,
        Some(name),
    ))
}

/// What the two checks below read, uncounted: a batch's own writes over its view, or in a test the stand-in's.
pub(crate) trait Held {
    /// Whether any record of the design holds this id.
    fn holds_id(&self, id: &str) -> Result<bool, GraphError>;

    /// The properties of one record.
    fn properties_of(&self, record_type: &str, id: &str) -> Result<Option<Properties>, GraphError>;
}

impl Held for Ctx<'_> {
    fn holds_id(&self, id: &str) -> Result<bool, GraphError> {
        Ok(!self.types_of(id)?.is_empty())
    }

    fn properties_of(&self, record_type: &str, id: &str) -> Result<Option<Properties>, GraphError> {
        let code = self.layout.record_code(record_type)?;
        Ok(self.raw_record(code, id)?.map(|(_, properties)| properties))
    }
}

/// The first record-naming property that names no record this design holds, read through the batch (a record put
/// earlier in the same batch counts).
pub(crate) fn first_naming_nothing(
    settings: &Settings,
    held: &impl Held,
    type_name: &str,
    defs: &BTreeMap<String, PropertyDef>,
    properties: &Properties,
) -> Result<Option<GraphError>, GraphError> {
    for (property, id) in named_ids(defs, properties) {
        if id.as_bytes().contains(&0) || !held.holds_id(&id)? {
            return Ok(Some(settings.refusal(Reason::NamesNoRecord {
                type_name: type_name.to_string(),
                property,
                id,
            })));
        }
    }
    Ok(None)
}

/// The text of a property, when it holds non-empty text.
pub(crate) fn text_of<'p>(properties: &'p Properties, name: &str) -> Option<&'p str> {
    properties
        .get(name)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

/// The pairs a record type carries the ruling property of.
pub(crate) fn pairs_of_record<'a>(
    schema: &'static Schema,
    record_type: &'a str,
) -> impl Iterator<Item = &'static PairedLink> + 'a {
    schema
        .paired_links()
        .iter()
        .filter(move |p| p.record_type == record_type)
}

/// A paired link's two ends, from the record carrying the property and the record it names.
pub(crate) fn paired_ends<'s>(
    names: TwinEnd,
    owner: &'s str,
    named: &'s str,
) -> (&'s str, &'s str) {
    match names {
        TwinEnd::Source => (named, owner),
        TwinEnd::Target => (owner, named),
    }
}

/// Why putting (or, with `deleting`, deleting) this link directly would put a paired property and its link out of
/// step, or `None` when the link is no property's copy or the write agrees with the property. Read through the batch.
///
/// As interface 3, rule 8: putting a link that disagrees with the property is refused; putting one that agrees goes
/// on as an ordinary put, which writes nothing when the link is already there as the property drew it; deleting the
/// copy of a property that still names its far end is refused; deleting a stray that disagrees with its property is
/// allowed, since it is no property's copy.
pub(crate) fn paired_refusal(
    settings: &Settings,
    held: &impl Held,
    link_type: &str,
    from: &str,
    to: &str,
    deleting: bool,
) -> Result<Option<GraphError>, GraphError> {
    for pair in settings.schema.paired_links() {
        if pair.twin.edge != link_type {
            continue;
        }
        let (owner_id, far) = match pair.twin.names {
            TwinEnd::Source => (to, from),
            TwinEnd::Target => (from, to),
        };
        let Some(owner) = held.properties_of(&pair.record_type, owner_id)? else {
            // Not this pair's record type at that end, or a missing end, which the end check refuses in its own
            // words.
            continue;
        };
        let names = text_of(&owner, &pair.property);
        if deleting != (names == Some(far)) {
            continue;
        }
        return Ok(Some(settings.refusal(Reason::PairedLink {
            link_type: link_type.to_string(),
            from: from.to_string(),
            to: to.to_string(),
            record_type: pair.record_type.clone(),
            owner: owner_id.to_string(),
            property: pair.property.clone(),
            far: far.to_string(),
            names: names.map(str::to_string),
            deleting,
            otherwise: pair.twin.strays_become.clone(),
        })));
    }
    Ok(None)
}
