use tachiko_semantic_core::{ColumnRef, CriterionCell, EntityId, FieldRef, Value};

use super::ValueStore;

// A missing numeric result or unsupported reference requires the full walk.
pub(super) fn criterion_cell<'a>(
    value: &'a Value,
    entity_id: &EntityId,
    column: &ColumnRef,
    values: &impl ValueStore,
) -> Option<CriterionCell<'a>> {
    match value {
        Value::Number(_) | Value::Formula(_) => {
            let reference = FieldRef::new(entity_id.clone(), column.field.clone());
            let value = values.number_value(&reference)?;
            Some(CriterionCell::Number(value.get()))
        }
        Value::Text(text) => Some(CriterionCell::Text(text)),
        Value::Boolean(boolean) => Some(CriterionCell::Boolean(*boolean)),
        Value::Date(date) => Some(CriterionCell::Date(*date)),
        Value::Reference(_) => None,
    }
}
