use super::core_diagnostic;
use crate::{
    Diagnostic, DiagnosticCode, DiagnosticFact, EntityId, FieldRef, SchemaId, SemanticSubject,
};

pub(super) fn reference_schema_mismatch(
    path: &impl Fn() -> String,
    field: &impl Fn() -> FieldRef,
    entity_id: &EntityId,
    expected_schema: &SchemaId,
    actual_schema: &SchemaId,
) -> Diagnostic {
    core_diagnostic(
        path(),
        DiagnosticCode::REFERENCE_TYPE_MISMATCH,
        format!(
            "field '{}' expects schema '{expected_schema}', but entity '{entity_id}' uses schema '{actual_schema}'",
            field()
        ),
        vec![SemanticSubject::EntityField(field())],
    )
    .with_related_subjects(vec![SemanticSubject::Entity(entity_id.clone())])
    .with_fact(DiagnosticFact::new(
        "expected_schema",
        expected_schema.as_str(),
    ))
    .with_fact(DiagnosticFact::new("actual_schema", actual_schema.as_str()))
}
