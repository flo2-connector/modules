//! The three checks (a record, a link, one value), and what is asked beside them of the properties a definition
//! declares.
//!
//! There is one check of each, which answers with every refusal it finds, in a fixed order. A write is refused with
//! the first; a reader that lists faults reads them all.

use std::collections::BTreeMap;

use crate::{
    CheckReport, End, LinkType, Properties, PropertyDef, RecordType, Refusal, RefusalKind, Schema,
    TypeKind, TypeTables, Value, ValueKind,
};

impl Schema {
    /// Check one record against its type.
    ///
    /// 1. If the type is not known, the report has that one refusal.
    /// 2. Every property the type has given up is a refusal, by name.
    /// 3. Each missing property that has a default gets it.
    /// 4. Each required property still missing is a refusal, by name.
    /// 5. Each value is checked against its property, by name.
    /// 6. Each property the type does not declare is named, not refused, and kept.
    pub fn check_record(&self, record_type: &str, properties: Properties) -> CheckReport {
        let Some(def) = self.record_type(record_type) else {
            return self.unknown(TypeKind::Record, record_type, properties);
        };
        // Asked of the few names given up, for most types none, and not of every property of the record.
        let retired = def
            .retired
            .iter()
            .filter(|(name, _)| properties.contains_key(*name))
            .map(|(name, retired)| {
                self.refusal(
                    RefusalKind::Retired {
                        since: retired.since.clone(),
                        instead: retired.instead.clone(),
                    },
                    TypeKind::Record,
                    record_type,
                    Some(name),
                )
            })
            .collect();
        self.check_properties(
            (TypeKind::Record, record_type),
            &def.properties,
            &def.tables,
            properties,
            retired,
        )
    }

    /// Check one link against its type: the record at each end, then its properties as [`Schema::check_record`] checks a
    /// record's.
    ///
    /// The ends are checked first: whether the link joins a record to itself where its type does not allow that, then
    /// whether the record types at both ends are ones the type allows (`*` allows any), and only when they are, whether
    /// the link goes down in the order of types it names. A refused pair does not stop the property checks, so one
    /// answer names everything.
    ///
    /// A link that is stored and written again is not known here from a new one. Where a program lets an old link from
    /// a record to itself stand, `graph` takes that refusal out.
    pub fn check_link(
        &self,
        link_type: &str,
        from: End<'_>,
        to: End<'_>,
        properties: Properties,
    ) -> CheckReport {
        let Some(def) = self.link_type(link_type) else {
            return self.unknown(TypeKind::Link, link_type, properties);
        };
        let ends = self.end_refusals(link_type, def, from, to);
        self.check_properties(
            (TypeKind::Link, link_type),
            &def.properties,
            &def.tables,
            properties,
            ends,
        )
    }

    /// Check one value against one property of a record type or link type (step 5 of [`Schema::check_record`] alone).
    /// `None` when it fits, and when the type does not declare the property: an undeclared property is never refused. A
    /// type that is not known is refused as a record type.
    pub fn check_value(&self, type_name: &str, property: &str, value: &Value) -> Option<Refusal> {
        let (on, properties) = match (self.record_type(type_name), self.link_type(type_name)) {
            (Some(def), _) => (TypeKind::Record, &def.properties),
            (None, Some(def)) => (TypeKind::Link, &def.properties),
            (None, None) => {
                let kind = RefusalKind::UnknownType;
                return Some(self.refusal(kind, TypeKind::Record, type_name, None));
            }
        };
        let kind = fits(properties.get(property)?, value).err()?;
        Some(self.refusal(kind, on, type_name, Some(property)))
    }

    fn unknown(&self, on: TypeKind, type_name: &str, properties: Properties) -> CheckReport {
        CheckReport {
            refusals: vec![self.refusal(RefusalKind::UnknownType, on, type_name, None)],
            undeclared: Vec::new(),
            properties,
        }
    }

    fn end_refusals(
        &self,
        link_type: &str,
        def: &LinkType,
        from: End<'_>,
        to: End<'_>,
    ) -> Vec<Refusal> {
        let mut found = Vec::new();
        if def.irreflexive && from.id == to.id {
            found.push(RefusalKind::LinksToItself {
                id: from.id.to_string(),
            });
        }
        let (from, to) = (from.record_type, to.record_type);
        let start_allowed = def.from.accepts(from);
        let end_allowed = def.to.accepts(to);
        if !(start_allowed && end_allowed) {
            found.push(RefusalKind::EndNotAllowed {
                from: from.to_string(),
                to: to.to_string(),
                from_allows: (!start_allowed).then(|| def.from.names().to_vec()),
                to_allows: (!end_allowed).then(|| def.to.names().to_vec()),
            });
        } else if let Some(order) = &def.descends_axis {
            // A type with no place in the order is not held to it.
            if let (Some(start), Some(end)) = (self.place(order, from), self.place(order, to))
                && end <= start
            {
                found.push(RefusalKind::NotDownward {
                    axis: order.clone(),
                    from: from.to_string(),
                    from_level: start,
                    to: to.to_string(),
                    to_level: end,
                });
            }
        }
        found
            .into_iter()
            .map(|kind| self.refusal(kind, TypeKind::Link, link_type, None))
            .collect()
    }

    /// How far from the top a record type stands in an order of types; `None` when it has no place in it.
    fn place(&self, order: &str, record_type: &str) -> Option<u32> {
        match self.record_type(record_type)? {
            RecordType {
                axis: Some(axis),
                level,
                ..
            } if axis == order => *level,
            _ => None,
        }
    }

    /// The part of a check that a record and a link share: defaults, then what is missing, then each value.
    fn check_properties(
        &self,
        (on, type_name): (TypeKind, &str),
        declared: &BTreeMap<String, PropertyDef>,
        tables: &TypeTables,
        mut properties: Properties,
        mut refusals: Vec<Refusal>,
    ) -> CheckReport {
        for (name, default) in &tables.defaults {
            if !properties.contains_key(name) {
                properties.insert(name.clone(), default.clone());
            }
        }
        for name in &tables.required {
            if !properties.contains_key(name) {
                refusals.push(self.refusal(
                    RefusalKind::MissingRequired,
                    on,
                    type_name,
                    Some(name),
                ));
            }
        }
        let mut undeclared = Vec::new();
        for (name, value) in &properties {
            match declared.get(name) {
                None => undeclared.push(name.clone()),
                Some(def) => {
                    if let Err(kind) = fits(def, value) {
                        refusals.push(self.refusal(kind, on, type_name, Some(name)));
                    }
                }
            }
        }
        CheckReport {
            refusals,
            undeclared,
            properties,
        }
    }
}

/// Check one value against one property's definition: its kind, its allowed values or range, and whether it may be
/// empty.
///
/// A whole number is not a number here, nor the other way round: a program that takes one for the other widens it
/// before it asks ([`widen_whole_numbers`]). A date and time is held as any text.
fn fits(def: &PropertyDef, value: &Value) -> Result<(), RefusalKind> {
    if value.is_null() {
        return match def.required {
            true => Err(RefusalKind::Empty),
            false => Ok(()),
        };
    }
    let of_its_kind = match (def.kind, value) {
        (ValueKind::String | ValueKind::Datetime | ValueKind::Enum, Value::String(_))
        | (ValueKind::Int, Value::Int(_))
        | (ValueKind::Float, Value::Float(_))
        | (ValueKind::Bool, Value::Bool(_)) => true,
        (ValueKind::ListString, Value::List(items)) => {
            for (at, item) in items.iter().enumerate() {
                if item.as_str().is_none() {
                    return Err(RefusalKind::WrongKindInList {
                        at,
                        got: item.type_name(),
                    });
                }
            }
            true
        }
        _ => false,
    };
    if !of_its_kind {
        return Err(RefusalKind::WrongKind {
            expected: def.kind,
            got: value.type_name(),
        });
    }
    if def.kind == ValueKind::Enum
        && let (Some(text), Some(allowed)) = (value.as_str(), &def.values)
        && allowed.iter().all(|a| a != text)
    {
        return Err(RefusalKind::NotAllowed {
            got: text.to_string(),
            allowed: allowed.clone(),
        });
    }
    if let (Some((min, max)), Some(got)) = (def.range, value.as_f64())
        && (got < min || got > max)
    {
        return Err(RefusalKind::OutOfRange { got, min, max });
    }
    Ok(())
}

/// Write a whole number given for a property declared as a number as a number, where a number holds it exactly
/// (within 2^53). No check does this: a program whose callers write `1` for `1.0` asks for it before a check.
pub fn widen_whole_numbers(declared: &BTreeMap<String, PropertyDef>, properties: &mut Properties) {
    let widened: Vec<(String, f64)> = properties
        .iter()
        .filter_map(|(name, value)| match value {
            Value::Int(n)
                if n.unsigned_abs() <= (1u64 << 53)
                    && declared
                        .get(name)
                        .is_some_and(|d| d.kind == ValueKind::Float) =>
            {
                Some((name.clone(), *n as f64))
            }
            _ => None,
        })
        .collect();
    for (name, number) in widened {
        properties.insert(name, Value::Float(number));
    }
}

/// The properties a definition declares as naming a record ([`PropertyDef::node_ref`]), with the id each names, sorted
/// by name. A value that is absent, empty or not text names nothing and is not returned.
pub fn declared_refs(
    declared: &BTreeMap<String, PropertyDef>,
    properties: &Properties,
) -> Vec<(String, String)> {
    declared
        .iter()
        .filter(|(_, d)| d.node_ref)
        .filter_map(|(name, _)| match properties.get(name) {
            Some(Value::String(id)) if !id.is_empty() => Some((name.clone(), id.clone())),
            _ => None,
        })
        .collect()
}
