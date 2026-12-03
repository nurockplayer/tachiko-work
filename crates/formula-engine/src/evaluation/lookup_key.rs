use tachiko_semantic_core::{ColumnRef, CriterionKey, Entity, EntityId, FieldRef};

use super::{ValueStore, criterion_cell, exact_key};

pub(super) fn cell_key(
    entity_id: &EntityId,
    entity: &Entity,
    column: &ColumnRef,
    values: &impl ValueStore,
) -> Result<Option<CriterionKey>, FieldRef> {
    let Some(value) = entity.fields.get(&column.field) else {
        return Ok(None);
    };
    criterion_cell(value, entity_id, &column.field, values).map(|cell| cell.map(exact_key))
}
