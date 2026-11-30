use super::{
    AnalysisOperationError, AnalysisOutcome, EvaluatedAnalysis, NormalizedAnalysisDefinition,
    evaluate_authorized,
};
use crate::Document;
use crate::patch_lifecycle::{DocumentScopeId, PatchLifecycle, PrincipalId, TrustedInstant};

#[derive(Clone, Copy)]
pub(super) struct AnalysisDocument<'a> {
    pub(super) scope: &'a DocumentScopeId,
    pub(super) document: &'a Document,
}

impl PatchLifecycle {
    pub(super) fn evaluate_analysis(
        &self,
        AnalysisDocument {
            scope: document_scope,
            document,
        }: AnalysisDocument<'_>,
        definition: &NormalizedAnalysisDefinition,
        principal: &PrincipalId,
        now: TrustedInstant,
    ) -> Result<EvaluatedAnalysis, AnalysisOperationError> {
        self.require_document(document_scope, document)?;
        self.require_active_principal(principal)?;
        let prepared = self.prepare_analysis(document_scope, document, definition);
        self.require_analysis_query(principal, &prepared.requirements, now)?;

        let (outcome, formula_calculation_used) = if let Some(failure) = prepared.deferred_failure {
            (AnalysisOutcome::Failure(failure), false)
        } else {
            evaluate_authorized(document, definition, &prepared.candidates)
        };

        // This second check is the final complete-result disclosure gate. The
        // conservative preauthorization set is intentionally a safe superset
        // of every actual result/lineage fact this bounded slice can project.
        self.require_analysis_query(principal, &prepared.requirements, now)?;
        Ok(EvaluatedAnalysis {
            outcome,
            requirements: prepared.requirements,
            formula_calculation_used,
        })
    }
}
