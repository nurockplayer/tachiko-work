use crate::{
    Diagnostic, DiagnosticCode, Document, EntityId, FieldId, FieldRef, Schema, SemanticSubject,
    Value,
};

use super::{core_diagnostic, validate_value};

#[derive(Clone, Copy)]
pub(super) struct EntityFieldValidation<'a> {
    pub(super) document: &'a Document,
    pub(super) schema: &'a Schema,
    pub(super) entity_id: &'a EntityId,
}

pub(super) fn validate_present_entity_field(
    context: EntityFieldValidation<'_>,
    field: &FieldId,
    value: &Value,
    include_formula_references: bool,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let EntityFieldValidation {
        document,
        schema,
        entity_id,
    } = context;
    let field_path = || format!("entities.{entity_id}.fields.{field}");
    let field_ref = || FieldRef::new(entity_id.clone(), field.clone());
    let Some(definition) = schema.fields.get(field) else {
        diagnostics.push(
            core_diagnostic(
                field_path(),
                DiagnosticCode::UNEXPECTED_FIELD,
                format!("field '{field}' is not declared by schema '{}'", schema.id),
                vec![SemanticSubject::EntityField(field_ref())],
            )
            .with_related_subjects(vec![SemanticSubject::SchemaField {
                schema: schema.id.clone(),
                field: field.clone(),
            }]),
        );
        return;
    };
    validate_value(
        document,
        &field_ref,
        value,
        &definition.field_type,
        &definition.constraint,
        &field_path,
        include_formula_references,
        diagnostics,
    );
}
