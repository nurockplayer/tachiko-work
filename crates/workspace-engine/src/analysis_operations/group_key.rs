use super::{
    AnalysisFailure, AnalysisGroupKey, AnalysisValueKind, Document, EntityId, FieldId, FieldType,
    Value, reference_value_is_typed, value_kind,
};

pub(super) fn group_key(
    document: &Document,
    entity_id: &EntityId,
    field: &FieldId,
    declared: &FieldType,
    value: &Value,
) -> Result<AnalysisGroupKey, AnalysisFailure> {
    Ok(match (declared, value) {
        (_, Value::Formula(_)) => {
            return Err(AnalysisFailure::FormulaGroupingUnsupported {
                field: field.clone(),
            });
        }
        (FieldType::Number, Value::Number(value)) => AnalysisGroupKey::Number(*value),
        (FieldType::Text, Value::Text(value)) => AnalysisGroupKey::Text(value.clone()),
        (FieldType::Boolean, Value::Boolean(value)) => AnalysisGroupKey::Boolean(*value),
        (FieldType::Date, Value::Date(value)) => AnalysisGroupKey::Date(*value),
        (FieldType::Reference { schema }, Value::Reference(value)) => {
            if !reference_value_is_typed(document, schema, value) {
                return Err(AnalysisFailure::InvalidGroupValue {
                    entity: entity_id.clone(),
                    field: field.clone(),
                    actual: AnalysisValueKind::Reference,
                });
            }
            AnalysisGroupKey::Reference(value.clone())
        }
        (_, other) => {
            return Err(AnalysisFailure::InvalidGroupValue {
                entity: entity_id.clone(),
                field: field.clone(),
                actual: value_kind(other),
            });
        }
    })
}
