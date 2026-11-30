use tachiko_semantic_core::{
    ColumnRef, CriterionCell, CriterionKey, Entity, EntityId, FieldRef, Value,
};

use super::{ValueStore, calculated_criterion_cell, exact_key};

pub(super) fn cell_key(
    entity_id: &EntityId,
    entity: &Entity,
    column: &ColumnRef,
    values: &impl ValueStore,
    auto: bool,
) -> Result<Option<CriterionKey>, FieldRef> {
    let calculated;
    let cell = match entity.fields.get(&column.field) {
        Some(Value::Formula(_)) if auto => {
            let reference = FieldRef::new(entity_id.clone(), column.field.clone());
            calculated = values.calculated_value(&reference).ok_or(reference)?;
            calculated_criterion_cell(&calculated)
        }
        Some(Value::Number(_) | Value::Formula(_)) => {
            let reference = FieldRef::new(entity_id.clone(), column.field.clone());
            let Some(value) = values.number_value(&reference) else {
                return Ok(None);
            };
            CriterionCell::Number(value.get())
        }
        Some(Value::Text(text)) => CriterionCell::Text(text),
        Some(Value::Boolean(value)) => CriterionCell::Boolean(*value),
        Some(Value::Date(value)) => CriterionCell::Date(*value),
        None | Some(Value::Reference(_)) => return Ok(None),
    };
    Ok(Some(exact_key(cell)))
}
