use std::{collections::BTreeMap, fmt};
use tachiko_semantic_core::{Document, EntityId, FieldId, FieldRef, SchemaId, Value};

use super::{FieldMergeEvidence, UnmaterializedStoredFact};

#[derive(Clone, PartialEq)]
pub(super) struct RetainedSource(String);

impl fmt::Debug for RetainedSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct StoredCell<'a> {
    pub(super) value: &'a Value,
    source: Option<&'a String>,
}

impl<'a> StoredCell<'a> {
    pub(super) fn at(
        doc: &'a Document,
        entity: &EntityId,
        schema: &SchemaId,
        field: &FieldId,
    ) -> Option<Self> {
        let row = doc.entities.get(entity)?;
        if &row.schema != schema {
            return None;
        }
        let value = row.fields.get(field)?;
        let source = if doc.retained_excel_formulas.is_empty() {
            None
        } else {
            doc.retained_excel_formulas
                .get(&FieldRef::new(entity.clone(), field.clone()))
        };
        Some(Self { value, source })
    }

    pub(super) fn materialize(
        self,
        entity: &EntityId,
        field: FieldId,
        fields: &mut BTreeMap<FieldId, Value>,
        evidence: &mut FieldMergeEvidence<'_>,
    ) {
        if let Some(source) = self.source {
            evidence
                .retained_excel_formulas
                .insert(FieldRef::new(entity.clone(), field.clone()), source.clone());
        }
        fields.insert(field, self.value.clone());
    }
}

#[derive(Clone, Copy)]
pub(super) struct EntityFieldSelection<'a> {
    entity_id: &'a EntityId,
    selected_schema: &'a SchemaId,
}

impl<'a> EntityFieldSelection<'a> {
    pub(super) fn new(entity_id: &'a EntityId, selected_schema: &'a SchemaId) -> Self {
        Self {
            entity_id,
            selected_schema,
        }
    }

    pub(super) fn unmaterialized_fact(
        self,
        source_schema: SchemaId,
        field: FieldId,
        cell: StoredCell<'_>,
    ) -> UnmaterializedStoredFact {
        UnmaterializedStoredFact {
            entity: self.entity_id.clone(),
            source_schema,
            selected_schema: self.selected_schema.clone(),
            field,
            value: cell.value.clone(),
            source: cell.source.cloned().map(RetainedSource),
        }
    }
}
