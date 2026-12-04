use crate::{Diagnostic, DiagnosticCode, FieldRef, Schema, SemanticSubject};

use super::core_diagnostic;

pub(super) fn unexpected_field_diagnostic(
    path: String,
    field: FieldRef,
    schema: &Schema,
) -> Diagnostic {
    let message = format!(
        "field '{}' is not declared by schema '{}'",
        field.field, schema.id,
    );
    let schema_field = SemanticSubject::SchemaField {
        schema: schema.id.clone(),
        field: field.field.clone(),
    };
    core_diagnostic(
        path,
        DiagnosticCode::UNEXPECTED_FIELD,
        message,
        vec![SemanticSubject::EntityField(field)],
    )
    .with_related_subjects(vec![schema_field])
}
