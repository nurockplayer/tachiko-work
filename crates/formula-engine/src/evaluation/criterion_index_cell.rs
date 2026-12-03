use tachiko_semantic_core::{CriterionCell, EntityId, FieldId, FieldRef, Value};

use super::{CalculatedValue, ValueStore};

pub(super) fn criterion_cell<'a>(
    value: &'a Value,
    entity_id: &EntityId,
    field: &FieldId,
    values: &'a impl ValueStore,
) -> Result<Option<CriterionCell<'a>>, FieldRef> {
    Ok(Some(match value {
        Value::Number(_) | Value::Formula(_) => {
            let reference = FieldRef::new(entity_id.clone(), field.clone());
            match values.calculated_value(&reference).ok_or(reference)? {
                CalculatedValue::Number(value) => CriterionCell::Number(value.get()),
                CalculatedValue::Text(value) => CriterionCell::Text(value),
                CalculatedValue::Boolean(value) => CriterionCell::Boolean(*value),
                CalculatedValue::Date(value) => CriterionCell::Date(*value),
            }
        }
        Value::Text(text) => CriterionCell::Text(text),
        Value::Boolean(boolean) => CriterionCell::Boolean(*boolean),
        Value::Date(date) => CriterionCell::Date(*date),
        Value::Reference(_) => return Ok(None),
    }))
}
