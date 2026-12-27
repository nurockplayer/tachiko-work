use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use tachiko_semantic_core::{Document, Entity, EntityId, FieldId, FieldRef};

use super::{CanonicalDirectFact as Fact, EntityDefinitionPayload};

/// Exact sources belong to their existing fact, never to a separate change.
/// No field or accessor exposes the historical bodies outside this module.
#[derive(Clone, PartialEq)]
pub struct RetainedExcelFact {
    pub(super) fact: Fact,
    sources: Sources,
}

/// What a review may learn about a cell's source, relative to the prior state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RetainedSourceStatus {
    Added,
    Changed,
    Removed,
}

#[derive(Clone, PartialEq)]
enum Sources {
    Exact {
        before: BTreeMap<FieldId, String>,
        after: BTreeMap<FieldId, String>,
    },
    Review(BTreeMap<FieldId, RetainedSourceStatus>),
}

impl RetainedExcelFact {
    /// The scalar or whole-entity fact the sources belong to.
    #[must_use]
    pub fn fact(&self) -> &Fact {
        &self.fact
    }

    /// Status of every differing source. An equal source is not reported.
    #[must_use]
    pub fn source_statuses(&self) -> BTreeMap<FieldId, RetainedSourceStatus> {
        let (before, after) = match &self.sources {
            Sources::Review(statuses) => return statuses.clone(),
            Sources::Exact { before, after } => (before, after),
        };
        before
            .keys()
            .chain(after.keys())
            .filter_map(|field| {
                let status = match (before.get(field), after.get(field)) {
                    (None, _) => RetainedSourceStatus::Added,
                    (_, None) => RetainedSourceStatus::Removed,
                    (old, new) if old != new => RetainedSourceStatus::Changed,
                    _ => return None,
                };
                Some((field.clone(), status))
            })
            .collect()
    }

    pub(super) fn into_review(self) -> Fact {
        let statuses = self.source_statuses();
        if statuses.is_empty() {
            return self.fact;
        }
        Fact::WithRetainedExcel(Box::new(Self {
            fact: self.fact,
            sources: Sources::Review(statuses),
        }))
    }
}

impl fmt::Debug for RetainedExcelFact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fact.fmt(f)
    }
}

fn complete(
    fact: Fact,
    before: BTreeMap<FieldId, String>,
    after: BTreeMap<FieldId, String>,
) -> Fact {
    if before.is_empty() && after.is_empty() {
        fact
    } else {
        Fact::WithRetainedExcel(Box::new(RetainedExcelFact {
            fact,
            sources: Sources::Exact { before, after },
        }))
    }
}

fn source<'a>(doc: &'a Document, entity: &EntityId, field: &FieldId) -> Option<&'a String> {
    if doc.retained_excel_formulas.is_empty() {
        return None;
    }
    doc.retained_excel_formulas
        .get(&FieldRef::new(entity.clone(), field.clone()))
}

fn sources(doc: &Document, row: &Entity) -> BTreeMap<FieldId, String> {
    row.fields
        .keys()
        .filter_map(|field| source(doc, &row.id, field).map(|text| (field.clone(), text.clone())))
        .collect()
}

fn entity_payload(entity: &Entity) -> EntityDefinitionPayload {
    EntityDefinitionPayload {
        key: entity.key.clone(),
        schema: entity.schema.clone(),
        rank: entity.rank.clone(),
        fields: entity.fields.clone(),
    }
}

pub(super) fn compare_entity_pair(
    id: &EntityId,
    left: &Document,
    right: &Document,
    facts: &mut Vec<Fact>,
) {
    match (left.entities.get(id), right.entities.get(id)) {
        (None, Some(row)) => facts.push(complete(
            Fact::EntityCreated {
                entity: id.clone(),
                definition: entity_payload(row),
            },
            BTreeMap::new(),
            sources(right, row),
        )),
        (Some(row), None) => facts.push(complete(
            Fact::EntityDeleted {
                entity: id.clone(),
                definition: entity_payload(row),
            },
            sources(left, row),
            BTreeMap::new(),
        )),
        (Some(before), Some(after)) => {
            compare_entity(id, before, after, facts);
            compare_cells(left, right, before, after, facts);
        }
        (None, None) => {}
    }
}

fn compare_entity(id: &EntityId, before: &Entity, after: &Entity, facts: &mut Vec<Fact>) {
    if before.rank != after.rank {
        facts.push(Fact::EntityRankChanged {
            entity: id.clone(),
            schema: after.schema.clone(),
            before: before.rank.clone(),
            after: after.rank.clone(),
        });
    }
    if before.key != after.key {
        facts.push(Fact::EntityKeyChanged {
            entity: id.clone(),
            before: before.key.clone(),
            after: after.key.clone(),
        });
    }
    if before.schema != after.schema {
        facts.push(Fact::EntitySchemaChanged {
            entity: id.clone(),
            before: before.schema.clone(),
            after: after.schema.clone(),
        });
    }
}

fn compare_cells(
    left: &Document,
    right: &Document,
    before: &Entity,
    after: &Entity,
    facts: &mut Vec<Fact>,
) {
    let fields = before
        .fields
        .keys()
        .chain(after.fields.keys())
        .collect::<BTreeSet<_>>();
    let id = &before.id;
    for field in fields {
        let old = before.fields.get(field);
        let new = after.fields.get(field);
        let old_source = source(left, id, field);
        let new_source = source(right, id, field);
        let entries = |text: Option<&String>| {
            text.map(|s| (field.clone(), s.clone()))
                .into_iter()
                .collect()
        };
        if let (Some(a), Some(b), true) = (old, new, before.schema == after.schema) {
            if (a, old_source) != (b, new_source) {
                facts.push(complete(
                    Fact::EntityFieldValueChanged {
                        entity: id.clone(),
                        schema: before.schema.clone(),
                        field: field.clone(),
                        before: a.clone(),
                        after: b.clone(),
                    },
                    entries(old_source),
                    entries(new_source),
                ));
            }
            continue;
        }
        if let Some(value) = old {
            facts.push(complete(
                Fact::EntityFieldValueCleared {
                    entity: id.clone(),
                    schema: before.schema.clone(),
                    field: field.clone(),
                    before: value.clone(),
                },
                entries(old_source),
                BTreeMap::new(),
            ));
        }
        if let Some(value) = new {
            facts.push(complete(
                Fact::EntityFieldValueCreated {
                    entity: id.clone(),
                    schema: after.schema.clone(),
                    field: field.clone(),
                    after: value.clone(),
                },
                BTreeMap::new(),
                entries(new_source),
            ));
        }
    }
}
