use tachiko_semantic_core::{EntityId, FieldId, SchemaId, Value};

use super::UnmaterializedStoredFact;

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
        value: Value,
    ) -> UnmaterializedStoredFact {
        UnmaterializedStoredFact {
            entity: self.entity_id.clone(),
            source_schema,
            selected_schema: self.selected_schema.clone(),
            field,
            value,
        }
    }
}
