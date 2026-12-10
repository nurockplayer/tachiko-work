use crate::{Diagnostic, DiagnosticCode, DiagnosticFact, EntityId, SchemaId, SemanticSubject};

use super::{FormulaValidationContext, core_diagnostic};

/// Report reference diagnostics and return whether the target exists.
pub(super) fn validate_reference_target(
    FormulaValidationContext {
        document,
        owner: field,
        path,
    }: FormulaValidationContext<'_>,
    schema: &SchemaId,
    entity_id: &EntityId,
    diagnostics: &mut Vec<Diagnostic>,
) -> bool {
    let Some(target) = document.entities.get(entity_id) else {
        diagnostics.push(
            core_diagnostic(
                path,
                DiagnosticCode::MISSING_REFERENCE,
                format!("referenced entity stable id '{entity_id}' does not exist"),
                vec![SemanticSubject::EntityField(field.clone())],
            )
            .with_related_subjects(vec![SemanticSubject::Entity(entity_id.clone())]),
        );
        return false;
    };
    if &target.schema != schema {
        diagnostics.push(
            core_diagnostic(
                path,
                DiagnosticCode::REFERENCE_TYPE_MISMATCH,
                format!(
                    "field '{field}' expects schema '{schema}', but entity '{entity_id}' uses schema '{}'",
                    target.schema
                ),
                vec![SemanticSubject::EntityField(field.clone())],
            )
            .with_related_subjects(vec![SemanticSubject::Entity(entity_id.clone())])
            .with_fact(DiagnosticFact::new("expected_schema", schema.as_str()))
            .with_fact(DiagnosticFact::new("actual_schema", target.schema.as_str())),
        );
    }
    true
}
