//! The withdrawn set: the records that some other record takes out of force. A program says what does that, as data
//! ([`Withdrawn`], choice V1): every record that a record of the withdrawing type, holding the value that puts it in
//! force, links to by the withdrawing link type. It is moved forward at each commit, instead of a scan of every record of
//! the withdrawing type.
//!
//! Its meaning is reflow2 0.105.0's `discontinued_ids` (`crates/reflow2-core/src/detect.rs`).

use std::collections::BTreeSet;

use graph::{Change, ChangeList, GraphError, Reader, Value};

/// What withdraws a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Withdrawn {
    /// The record type whose records withdraw others.
    pub by_type: String,
    /// The property, and the value of it, that say such a record is in force.
    pub property: String,
    pub value: String,
    /// The link type that runs from it to what it withdraws.
    pub link_type: String,
}

impl Withdrawn {
    /// The whole set, from `view`. Any reader serves: a view, a batch, or a stand-in in a test.
    pub(crate) fn build(&self, view: &dyn Reader) -> Result<BTreeSet<String>, GraphError> {
        let mut set = BTreeSet::new();
        for record in view.records_of_type(&self.by_type)? {
            let record = record?;
            if self.withdraws(&record) {
                for link in view.links_out(&record.id, Some(&self.link_type))? {
                    set.insert(link?.to);
                }
            }
        }
        Ok(set)
    }

    /// The set as of `after`, from the set before and the commit's list: each record an entry may have changed
    /// the standing of is looked at again, through any reader of the design after the commit.
    pub(crate) fn forward(
        &self,
        before: &BTreeSet<String>,
        list: &ChangeList,
        after: &dyn Reader,
    ) -> Result<BTreeSet<String>, GraphError> {
        let mut again = BTreeSet::new();
        for entry in &list.entries {
            match entry {
                Change::RecordCreated { record_type, id }
                | Change::RecordChanged {
                    record_type, id, ..
                } if *record_type == self.by_type => {
                    for link in after.links_out(id, Some(&self.link_type))? {
                        again.insert(link?.to);
                    }
                }
                Change::LinkCreated { link_type, to, .. }
                | Change::LinkChanged { link_type, to, .. }
                | Change::LinkDeleted { link_type, to, .. }
                    if *link_type == self.link_type =>
                {
                    again.insert(to.clone());
                }
                // A record deleted has its links deleted first, each an entry of its own; a record of the
                // withdrawing type deleted withdraws nothing more, and its links' entries say what to look at.
                _ => {}
            }
        }
        let mut set = before.clone();
        for id in again {
            if self.is_withdrawn_in(after, &id)? {
                set.insert(id);
            } else {
                set.remove(&id);
            }
        }
        Ok(set)
    }

    /// Whether the record `by`, of the withdrawing type, withdraws what its links of the withdrawing type run to: it
    /// holds the value. For a caller that has read the record itself.
    pub fn withdraws(&self, by: &graph::Record) -> bool {
        by.properties.get(&self.property) == Some(&Value::String(self.value.clone()))
    }

    /// Whether the record `id` is withdrawn, read from that record's own links: one ask for the links of the
    /// withdrawing type into it, and the record at the other end of each. It builds nothing and keeps nothing.
    /// This is the reading the kept set is moved forward with, so it answers what the set answers.
    /// It is for a reading that looks at a few records after a write, where building the set would be a scan.
    pub fn is_withdrawn_in(&self, view: &dyn Reader, id: &str) -> Result<bool, GraphError> {
        for link in view.links_in(id, Some(&self.link_type))? {
            let link = link?;
            if let Some(by) = view.record(&self.by_type, &link.from)?
                && self.withdraws(&by)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use graph::stand_in::{StandInDesign, StandInReader};
    use graph::{CommitNumber, Properties, ReadKind};

    use crate::{Definitions, NetworkDefinition, Views};

    use super::*;

    /// A stand-in design before a commit: `draft:drop` and `draft:both` are accepted and `draft:maybe` is proposed.
    /// `recipe:old` is withdrawn twice over, `recipe:other` and `recipe:gone` once, and `recipe:kept` by nothing accepted.
    fn before() -> StandInReader {
        StandInReader::new()
            .with_record("Draft", "draft:drop", draft("accepted"))
            .with_record("Draft", "draft:both", draft("accepted"))
            .with_record("Draft", "draft:maybe", draft("proposed"))
            .with_record("Draft", "draft:gone", draft("accepted"))
            .with_link("REPLACES", "draft:drop", "recipe:old", Properties::new())
            .with_link("REPLACES", "draft:both", "recipe:old", Properties::new())
            .with_link("REPLACES", "draft:both", "recipe:other", Properties::new())
            .with_link("REPLACES", "draft:maybe", "recipe:kept", Properties::new())
            .with_link("REPLACES", "draft:gone", "recipe:gone", Properties::new())
            // A link of another type from an accepted draft withdraws nothing.
            .with_link("NEEDS", "draft:drop", "recipe:needed", Properties::new())
    }

    /// The same design after a commit, and the commit's list: `draft:maybe` was accepted; `draft:drop` no longer
    /// withdraws `recipe:old`, which `draft:both` still does; `draft:both` no longer withdraws `recipe:other`; `draft:gone`
    /// was deleted, its link first; and a new accepted draft withdraws `recipe:new`.
    fn after() -> (StandInReader, ChangeList) {
        let reader = StandInReader::new()
            .with_record("Draft", "draft:drop", draft("accepted"))
            .with_record("Draft", "draft:both", draft("accepted"))
            .with_record("Draft", "draft:maybe", draft("accepted"))
            .with_record("Draft", "draft:new", draft("accepted"))
            .with_link("REPLACES", "draft:both", "recipe:old", Properties::new())
            .with_link("REPLACES", "draft:maybe", "recipe:kept", Properties::new())
            .with_link("REPLACES", "draft:new", "recipe:new", Properties::new())
            .with_link("NEEDS", "draft:drop", "recipe:needed", Properties::new());
        let deleted = |from: &str, to: &str| Change::LinkDeleted {
            link_type: "REPLACES".into(),
            from: from.into(),
            to: to.into(),
        };
        let list = ChangeList {
            before: CommitNumber::new(1),
            after: CommitNumber::new(2),
            entries: vec![
                Change::RecordChanged {
                    record_type: "Draft".into(),
                    id: "draft:maybe".into(),
                    properties: vec!["status".into()],
                },
                deleted("draft:drop", "recipe:old"),
                deleted("draft:both", "recipe:other"),
                deleted("draft:gone", "recipe:gone"),
                Change::RecordDeleted {
                    record_type: "Draft".into(),
                    id: "draft:gone".into(),
                },
                Change::RecordCreated {
                    record_type: "Draft".into(),
                    id: "draft:new".into(),
                },
                Change::LinkCreated {
                    link_type: "REPLACES".into(),
                    from: "draft:new".into(),
                    to: "recipe:new".into(),
                },
            ],
        };
        (reader, list)
    }

    fn set(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    fn definitions() -> Definitions {
        Definitions {
            withdrawn: Some(Withdrawn {
                by_type: "Draft".into(),
                property: "status".into(),
                value: "accepted".into(),
                link_type: "REPLACES".into(),
            }),
            network: Some(NetworkDefinition {
                member_types: vec!["Draft".into(), "Recipe".into()],
                coupling_types: vec!["NEEDS".into(), "OBEYS".into()],
                review_prefix: "draft:check:".into(),
            }),
            chains: None,
        }
    }

    fn props(pairs: &[(&str, &str)]) -> Properties {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), Value::String((*v).to_string())))
            .collect()
    }

    fn draft(status: &str) -> Properties {
        props(&[
            ("name", "Drop the old one"),
            ("status", status),
            ("rationale", "r"),
            ("question", "q"),
            ("decision", "d"),
        ])
    }

    #[test]
    fn a_record_is_withdrawn_only_while_an_accepted_draft_replaces_it_and_the_set_moves_forward() {
        let holding = StandInReader::new()
            .with_record("Recipe", "recipe:old", props(&[("name", "Old")]))
            .with_record("Draft", "draft:drop", draft("proposed"))
            .with_link("REPLACES", "draft:drop", "recipe:old", Properties::new());
        let design = StandInDesign::new("0123456789abcdef", holding);
        let views = Views::register(&design, definitions()).unwrap();
        // Asked once, so the slot is held and moved forward from here on.
        assert!(!views.is_withdrawn(&*design.view(), "recipe:old").unwrap());

        design.commit(|d| d.with_record("Draft", "draft:drop", draft("accepted")));
        assert!(
            views.is_withdrawn(&*design.view(), "recipe:old").unwrap(),
            "moved forward on the status change"
        );
        let rebuilt = definitions()
            .withdrawn
            .unwrap()
            .build(&*design.view())
            .unwrap();
        assert!(
            rebuilt.contains("recipe:old"),
            "and agrees with a build from scratch"
        );

        design.commit(|d| d.without_link("REPLACES", "draft:drop", "recipe:old"));
        assert!(
            !views.is_withdrawn(&*design.view(), "recipe:old").unwrap(),
            "moved forward on the link deleted"
        );
        assert_eq!(views.builds(crate::Derived::Withdrawn), 1);
    }

    #[test]
    fn the_withdrawn_set_is_built_from_a_stand_in_design() {
        let design = before();
        let built = definitions().withdrawn.unwrap().build(&design).unwrap();
        assert_eq!(built, set(&["recipe:gone", "recipe:old", "recipe:other"]));
        // One stream of the withdrawing type, and the links out of each accepted record of it, narrowed by the key.
        let counter = design.counter();
        assert_eq!(counter.get(ReadKind::RecordsOfType), 1);
        assert_eq!(counter.get(ReadKind::LinksOut), 3);
        assert_eq!(counter.total(), 4);
    }

    /// One record read from its own links answers what the built set answers, record by record, on the design
    /// before the commit and on the design after it; and it reads the links into the one record and the records
    /// at their other ends, never the withdrawing type through.
    #[test]
    fn one_record_read_from_its_own_links_answers_what_the_set_answers() {
        let withdrawn = definitions().withdrawn.unwrap();
        let ids = [
            "recipe:old",
            "recipe:other",
            "recipe:gone",
            "recipe:kept",
            "recipe:new",
            "recipe:needed",
            "recipe:nothing-names",
        ];
        for design in [before(), after().0] {
            let built = withdrawn.build(&design).unwrap();
            for id in ids {
                assert_eq!(
                    withdrawn.is_withdrawn_in(&design, id).unwrap(),
                    built.contains(id),
                    "{id}"
                );
            }
        }
        // The rule alone, of a record already read.
        for (status, withdraws) in [("accepted", true), ("proposed", false)] {
            let by = graph::Record {
                record_type: "Draft".to_string(),
                id: "draft:one".to_string(),
                properties: draft(status),
            };
            assert_eq!(withdrawn.withdraws(&by), withdraws, "{status}");
        }
        // `recipe:kept` before the commit: one link into it, from a draft that is not accepted.
        let design = before();
        assert!(!withdrawn.is_withdrawn_in(&design, "recipe:kept").unwrap());
        let counter = design.counter();
        assert_eq!(counter.get(ReadKind::LinksIn), 1);
        assert_eq!(counter.get(ReadKind::RecordsOfType), 0);
        assert_eq!(counter.total(), 2);
        // A record nothing withdraws costs the one ask.
        let design = before();
        assert!(
            !withdrawn
                .is_withdrawn_in(&design, "recipe:nothing-names")
                .unwrap()
        );
        assert_eq!(design.counter().total(), 1);
    }

    #[test]
    fn the_withdrawn_set_moved_forward_by_a_list_equals_the_set_built_fresh_from_the_reader_after()
    {
        let withdrawn = definitions().withdrawn.unwrap();
        let held = withdrawn.build(&before()).unwrap();
        let (after, list) = after();
        let moved = withdrawn.forward(&held, &list, &after).unwrap();
        assert_eq!(moved, set(&["recipe:kept", "recipe:new", "recipe:old"]));
        // Moved forward, the withdrawing type is not read through again: only the records the list names are.
        assert_eq!(after.counter().get(ReadKind::RecordsOfType), 0);
        assert_eq!(moved, withdrawn.build(&after).unwrap());

        // A list that names no draft and no withdrawing link reads nothing and leaves the set as it was.
        let (after, _) = self::after();
        let other = ChangeList {
            before: CommitNumber::new(1),
            after: CommitNumber::new(2),
            entries: vec![Change::RecordCreated {
                record_type: "Recipe".into(),
                id: "recipe:new".into(),
            }],
        };
        assert_eq!(withdrawn.forward(&held, &other, &after).unwrap(), held);
        assert_eq!(after.counter().total(), 0);
    }

    #[test]
    fn a_read_that_fails_fails_the_withdrawn_set_with_the_storage_failures_words() {
        let withdrawn = definitions().withdrawn.unwrap();
        let words = "the disk failed under the drafts";
        let failed = Err(GraphError::Storage(words.to_string()));

        let unreadable = before().failing(ReadKind::RecordsOfType, Some("Draft"), words);
        assert_eq!(withdrawn.build(&unreadable), failed);
        let no_links = before().failing(ReadKind::LinksOut, Some("REPLACES"), words);
        assert_eq!(withdrawn.build(&no_links), failed);

        // Moved forward: the set held is not answered half moved.
        let held = withdrawn.build(&before()).unwrap();
        let (after, list) = after();
        let after = after.failing(ReadKind::Record, Some("Draft"), words);
        assert_eq!(withdrawn.forward(&held, &list, &after), failed);
        let (after, list) = self::after();
        let after = after.failing(ReadKind::LinksIn, Some("REPLACES"), words);
        assert_eq!(withdrawn.forward(&held, &list, &after), failed);
    }

    #[test]
    fn a_stopped_reader_ends_the_withdrawn_set_as_stopped() {
        let withdrawn = definitions().withdrawn.unwrap();
        let design = before();
        design.stop();
        assert_eq!(withdrawn.build(&design), Err(GraphError::Stopped));
        // Stopped part-way: the stream of drafts is open when the links of the first accepted one are asked for.
        let part_way = before().stopped_from_read(2);
        assert_eq!(withdrawn.build(&part_way), Err(GraphError::Stopped));

        let held = withdrawn.build(&before()).unwrap();
        let (after, list) = after();
        after.stop();
        assert_eq!(
            withdrawn.forward(&held, &list, &after),
            Err(GraphError::Stopped)
        );
    }
}
