use crate::{
    Diagnostic, DiagnosticCode, DiagnosticFact, Expression, FieldDefinition, FieldId, FieldRef,
    FieldType, FormulaExpressionType, SemanticSubject, Value,
};

use super::{
    core_diagnostic, field_type_name, present_entity_field::EntityFieldValidation,
    reference_diagnostic::reference_schema_mismatch, validate_expression,
    validate_stored_value_constraint, value_type_name,
};

#[derive(Clone, Copy)]
pub(super) struct StoredValueValidation<'a> {
    pub(super) context: EntityFieldValidation<'a>,
    pub(super) field_id: &'a FieldId,
    pub(super) definition: &'a FieldDefinition,
}

pub(super) fn validate_value(
    validation: StoredValueValidation<'_>,
    value: &Value,
    include_formula_references: bool,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let StoredValueValidation {
        context,
        field_id,
        definition,
    } = validation;
    let document = context.document;
    let entity_id = context.entity_id;
    let path = || format!("entities.{entity_id}.fields.{field_id}");
    let field = || FieldRef::new(entity_id.clone(), field_id.clone());

    match (&definition.field_type, value) {
        (
            FieldType::Auto,
            Value::Number(_) | Value::Text(_) | Value::Boolean(_) | Value::Date(_),
        )
        | (FieldType::Number, Value::Number(_))
        | (FieldType::Text, Value::Text(_))
        | (FieldType::Boolean, Value::Boolean(_))
        | (FieldType::Date, Value::Date(_)) => {}
        (expected, Value::Formula(expression)) if allows_formula(expected, expression) => {
            if include_formula_references {
                validate_expression(document, &field(), expression, &path(), diagnostics);
            }
        }
        (FieldType::Reference { schema }, Value::Reference(entity_id)) => {
            let Some(target) = document.entities.get(entity_id) else {
                diagnostics.push(
                    core_diagnostic(
                        path(),
                        DiagnosticCode::MISSING_REFERENCE,
                        format!("referenced entity stable id '{entity_id}' does not exist"),
                        vec![SemanticSubject::EntityField(field())],
                    )
                    .with_related_subjects(vec![SemanticSubject::Entity(entity_id.clone())]),
                );
                return;
            };
            if &target.schema != schema {
                diagnostics.push(reference_schema_mismatch(
                    &path,
                    &field,
                    entity_id,
                    schema,
                    &target.schema,
                ));
            }
        }
        (expected, actual) => diagnostics.push(type_mismatch(path(), field(), expected, actual)),
    }

    validate_stored_value_constraint(
        &definition.constraint,
        value,
        || (field(), path()),
        diagnostics,
    );
}

fn type_mismatch(path: String, field: FieldRef, expected: &FieldType, value: &Value) -> Diagnostic {
    let expected_kind = field_type_name(expected);
    let actual_kind = value_type_name(value);
    core_diagnostic(
        path,
        DiagnosticCode::TYPE_MISMATCH,
        format!("field '{field}' expects {expected_kind}, but found {actual_kind}"),
        vec![SemanticSubject::EntityField(field)],
    )
    .with_fact(DiagnosticFact::new("expected_kind", expected_kind))
    .with_fact(DiagnosticFact::new("actual_kind", actual_kind))
}

pub(super) fn allows_formula(field: &FieldType, expression: &Expression) -> bool {
    use FormulaExpressionType::{Boolean, Condition, Date, Number, Text};
    match field {
        FieldType::Auto | FieldType::Number => true,
        FieldType::Text => !matches!(
            expression.expression_type(),
            Some(Number | Date | Boolean | Condition)
        ),
        FieldType::Date => !matches!(
            expression.expression_type(),
            Some(Number | Text | Boolean | Condition)
        ),
        FieldType::Boolean | FieldType::Reference { .. } => false,
    }
}
