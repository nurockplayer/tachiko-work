use std::{collections::BTreeMap, fmt};

use tachiko_semantic_core::{Document, Entity, FieldId, FieldRef, SchemaId};

use super::{EntitySubjectV2, MergeValueV2};
use crate::StoredCell;

/// Exact evidence is private, including when nested in a subject or conflict.
#[derive(Clone, PartialEq)]
pub struct CompleteFact {
    fact: MergeValueV2,
    sources: BTreeMap<FieldId, String>,
}

impl fmt::Debug for CompleteFact {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fact.fmt(f)
    }
}

fn complete(fact: MergeValueV2, sources: BTreeMap<FieldId, String>) -> MergeValueV2 {
    if sources.is_empty() {
        fact
    } else {
        MergeValueV2::WithRetainedExcel(Box::new(CompleteFact { fact, sources }))
    }
}

pub(super) fn subject(doc: &Document, row: &Entity) -> MergeValueV2 {
    let fact = MergeValueV2::EntitySubject(EntitySubjectV2::from(row));
    if doc.retained_excel_formulas.is_empty() {
        return fact;
    }
    let sources = row
        .fields
        .keys()
        .filter_map(|field| {
            let cell = FieldRef::new(row.id.clone(), field.clone());
            doc.retained_excel_formulas
                .get(&cell)
                .map(|text| (field.clone(), text.clone()))
        })
        .collect();
    complete(fact, sources)
}

pub(super) fn stored(doc: &Document, schema: &SchemaId, field: &FieldRef) -> Option<MergeValueV2> {
    let cell = StoredCell::at(doc, &field.entity, schema, &field.field)?;
    let fact = MergeValueV2::FieldValue(cell.value.clone());
    Some(match doc.retained_excel_formulas.get(field) {
        None => fact,
        Some(text) => complete(fact, BTreeMap::from([(field.field.clone(), text.clone())])),
    })
}
