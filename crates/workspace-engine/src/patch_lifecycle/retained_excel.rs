//! ADR-0051 rules for v2 edits of cells that carry an inert Excel source.

use std::collections::BTreeSet;

use super::{
    AssociatedWriteRequirement, AuthorizationAction, DisclosureRequirement, Document,
    EvaluatedPatch, EvidenceProfile, ExecutionReceiptV2, FieldEditPlanning, FieldRef, GrantId,
    PatchEvidence, PatchLifecycle, PatchLifecycleError, ProposalRecord, SemanticCommand,
    SemanticPatch, SemanticScope, TrustedInstant, V2ReceiptEvidence, Value, WorkspaceError,
    authored_formula,
};
use crate::{apply_field_value_candidate_with_planning, unset_field_candidate_in_place};

/// Write one value and drop the source it replaces.
pub(super) fn set_field_value(
    candidate: &mut Document,
    field: &FieldRef,
    value: &Value,
    planning: &mut FieldEditPlanning,
) -> Result<(), WorkspaceError> {
    let marked = candidate.retained_excel_formulas.remove(field).is_some();
    match apply_field_value_candidate_with_planning(candidate, field, value, planning) {
        // The stored scalar already holds this value. Losing its source is
        // the change.
        Err(WorkspaceError::NoChange { .. }) if marked => Ok(()),
        result => result,
    }
}

/// Clear one optional value together with its source.
pub(super) fn unset_field(
    candidate: &mut Document,
    field: &FieldRef,
    planning: &mut FieldEditPlanning,
) -> Result<(), WorkspaceError> {
    unset_field_candidate_in_place(candidate, field, planning)?;
    candidate.retained_excel_formulas.remove(field);
    Ok(())
}

/// The exact evidence a proposal on a marked document stays bound to.
fn source_evidence<'a>(
    document: &Document,
    evidence: &'a PatchEvidence,
) -> Option<&'a PatchEvidence> {
    (!document.retained_excel_formulas.is_empty()).then_some(evidence)
}

impl ProposalRecord {
    pub(super) fn bind(&mut self, document: &Document, evaluated: &EvaluatedPatch) {
        self.footprint = Some(evaluated.footprint.clone());
        self.source_evidence = source_evidence(document, &evaluated.evidence).cloned();
    }
}

impl PatchLifecycle {
    /// Finish a batch, refusing marked documents outside v2 value edits.
    pub(super) fn finish_batch(
        &self,
        base: &Document,
        candidate: &mut Document,
        commands: &[SemanticCommand],
    ) -> Result<(), WorkspaceError> {
        if !base.retained_excel_formulas.is_empty() && !self.supports_sources(commands) {
            return Err(WorkspaceError::UnsupportedRetainedExcel);
        }
        authored_formula::finish_batch(base, candidate, commands)
    }

    /// Whether this request is allowed on a document with Excel sources.
    fn supports_sources(&self, commands: &[SemanticCommand]) -> bool {
        self.evidence_profile == EvidenceProfile::V2
            && commands.iter().all(|command| {
                matches!(
                    command,
                    SemanticCommand::SetFieldValue { .. } | SemanticCommand::UnsetField { .. }
                )
            })
    }

    /// Prove the originator's Propose authority before issuing a proposal.
    ///
    /// Refusing a request only on a marked document would reveal that it has
    /// sources. A request that marked documents do not support therefore needs
    /// document-wide Query for each of its families on every document (#1438).
    pub(super) fn authorize_proposal(
        &self,
        record: &ProposalRecord,
        writes: &BTreeSet<AssociatedWriteRequirement>,
        document_query: &BTreeSet<DisclosureRequirement>,
        now: TrustedInstant,
    ) -> Result<BTreeSet<GrantId>, PatchLifecycleError> {
        let originator = &record.originator;
        let action = AuthorizationAction::Propose;
        let grants = self.authorize_mutation(originator, action, writes, now)?;
        if !self.supports_sources(record.patch.exact_change.body().commands())
            && self
                .authorize_query(originator, document_query, now)
                .is_err()
        {
            return Err(PatchLifecycleError::DisclosureDenied);
        }
        Ok(grants)
    }

    /// Plan a new proposal without letting its acceptance reveal a source.
    ///
    /// Only a source turns a same-value write into a change. An originator
    /// without Query on that cell gets the outcome of an unmarked cell.
    pub(super) fn plan_proposal(
        &self,
        document: &Document,
        record: &ProposalRecord,
        now: TrustedInstant,
    ) -> Result<(Document, BTreeSet<AssociatedWriteRequirement>), WorkspaceError> {
        let body = record.patch.exact_change.body();
        let planned = self.plan_commands(document, body)?;
        if document.retained_excel_formulas.is_empty() {
            return Ok(planned);
        }
        let hidden = self.hidden_sources(document, record, &planned.1, now);
        if !hidden.is_empty() {
            let mut unmarked = document.clone();
            unmarked
                .retained_excel_formulas
                .retain(|cell, _| !hidden.contains(cell));
            self.plan_commands(&unmarked, body)?;
        }
        Ok(planned)
    }

    /// Refuse a failed plan whose reason the originator may not read.
    ///
    /// A marked document can fail where an unmarked one goes on to the grant
    /// check. Make that check here, so a missing grant is reported alike.
    pub(super) fn undisclosed_plan_failure(
        &self,
        document: &Document,
        record: &ProposalRecord,
        now: TrustedInstant,
    ) -> PatchLifecycleError {
        if document.retained_excel_formulas.is_empty() {
            return PatchLifecycleError::DisclosureDenied;
        }
        let mut unmarked = document.clone();
        unmarked.retained_excel_formulas.clear();
        self.plan_commands(&unmarked, record.patch.exact_change.body())
            .ok()
            .and_then(|(_, writes)| {
                let action = AuthorizationAction::Propose;
                self.authorize_mutation(&record.originator, action, &writes, now)
                    .err()
            })
            .unwrap_or(PatchLifecycleError::DisclosureDenied)
    }

    /// Written cells whose source the originator has no Query to learn about.
    fn hidden_sources(
        &self,
        document: &Document,
        record: &ProposalRecord,
        writes: &BTreeSet<AssociatedWriteRequirement>,
        now: TrustedInstant,
    ) -> BTreeSet<FieldRef> {
        writes
            .iter()
            .filter_map(|write| {
                let SemanticScope::EntityField { entity, field, .. } = write.scope.subject() else {
                    return None;
                };
                let cell = FieldRef::new(entity.clone(), field.clone());
                let required = BTreeSet::from([DisclosureRequirement {
                    family: write.family,
                    scope: write.scope.clone(),
                }]);
                let hidden = document.retained_excel_formulas.contains_key(&cell)
                    && self
                        .authorize_query(&record.originator, &required, now)
                        .is_err();
                hidden.then_some(cell)
            })
            .collect()
    }

    /// Evaluate a patch afresh. On a marked document the result must equal the
    /// exact private evidence recorded when the proposal was issued; an equal
    /// review projection is not enough.
    pub(super) fn evaluate_patch(
        &self,
        document: &Document,
        patch: &SemanticPatch,
    ) -> Result<EvaluatedPatch, PatchLifecycleError> {
        let body = patch.exact_change.body();
        let (candidate, writes) = self.plan_commands(document, body).map_err(|source| {
            PatchLifecycleError::CommandRejected {
                source: Box::new(source),
            }
        })?;
        let evaluated = self.finalize_evaluation(document, candidate, body, writes, None)?;
        let current = source_evidence(document, &evaluated.evidence);
        match self.proposals.get(patch.id()) {
            Some(record) if record.source_evidence.as_ref() != current => {
                Err(PatchLifecycleError::ApprovalBindingMismatch)
            }
            _ => Ok(evaluated),
        }
    }
}

impl ExecutionReceiptV2 {
    /// Reduce the trusted receipt to what its executor may see.
    pub(super) fn reduce(&mut self, can_disclose: bool) {
        let evidence = std::mem::replace(&mut self.evidence, V2ReceiptEvidence::Redacted);
        if !can_disclose {
            self.authorization_footprint = None;
            self.formula_impacts.clear();
            self.validation_report = None;
        } else if let V2ReceiptEvidence::Disclosed(delta) = evidence {
            self.evidence = V2ReceiptEvidence::Disclosed(delta.into_review());
        }
    }
}

#[cfg(test)]
mod tests;
