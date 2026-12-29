//! ADR-0051 rules for v2 edits of cells that carry an inert Excel source.

use std::collections::BTreeSet;

use super::{
    AssociatedWriteRequirement, AuthorizationAction, CandidatePlan, DisclosureRequirement,
    Document, EvaluatedPatch, EvidenceProfile, ExecutionReceiptV2, FieldEditPlanning, FieldRef,
    GrantId, OperationFamily, PatchEvidence, PatchLifecycle, PatchLifecycleError, PrincipalId,
    ProposalRecord, SemanticCommand, SemanticPatch, SemanticPatchBody, SemanticScope,
    TrustedInstant, V2ReceiptEvidence, Value, WorkspaceError,
};
use crate::{apply_field_value_candidate_with_planning, unset_field_candidate_in_place};

/// Whether planning may continue past a same-value write.
pub(super) struct SourceAccess<'a> {
    /// Whether the caller may learn that this cell has a source.
    reads: &'a dyn Fn(&FieldRef) -> bool,
    /// A source alone made at least one same-value write a change.
    used: bool,
}

impl<'a> SourceAccess<'a> {
    pub(super) fn new(reads: &'a dyn Fn(&FieldRef) -> bool) -> Self {
        Self { reads, used: false }
    }
}

/// Write one value and drop the source it replaces.
///
/// A same-value write ends planning here unless the caller may read about the
/// source that makes it a change. Access is checked before the source is, so
/// no later command runs, and no work differs, because of a hidden source.
pub(super) fn set_field_value(
    candidate: &mut Document,
    field: &FieldRef,
    value: &Value,
    planning: &mut FieldEditPlanning,
    sources: &mut SourceAccess<'_>,
) -> Result<(), WorkspaceError> {
    let marked = candidate.retained_excel_formulas.remove(field).is_some();
    match apply_field_value_candidate_with_planning(candidate, field, value, planning) {
        // The stored scalar already holds this value. Losing its source is
        // the change.
        Err(WorkspaceError::NoChange { .. }) if (sources.reads)(field) && marked => {
            sources.used = true;
            Ok(())
        }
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

/// The part of one cell that publication compares, without its source.
fn visible_cell<'a>(
    document: &'a Document,
    cell: &FieldRef,
) -> (Option<&'a Value>, Option<&'a str>) {
    let entity = document.entities.get(&cell.entity);
    let value = entity.and_then(|entity| entity.fields.get(&cell.field));
    (value, document.authored_formula(cell))
}

/// Query for each source a batch removes, if it has no other net effect.
fn source_only_writes(
    document: &Document,
    plan: &CandidatePlan,
) -> BTreeSet<DisclosureRequirement> {
    let mut sources = BTreeSet::new();
    for write in &plan.writes {
        let SemanticScope::EntityField { entity, field, .. } = write.scope.subject() else {
            return BTreeSet::new();
        };
        let cell = FieldRef::new(entity.clone(), field.clone());
        if visible_cell(document, &cell) != visible_cell(&plan.candidate, &cell) {
            return BTreeSet::new();
        }
        if document.retained_excel_formulas.contains_key(&cell) {
            sources.insert(DisclosureRequirement {
                family: write.family,
                scope: write.scope.clone(),
            });
        }
    }
    sources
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
    /// Refuse marked documents outside v2 value edits.
    pub(super) fn require_supported_sources(
        &self,
        document: &Document,
        body: &SemanticPatchBody,
    ) -> Result<(), WorkspaceError> {
        if document.retained_excel_formulas.is_empty() || self.supports_sources(body.commands()) {
            return Ok(());
        }
        Err(WorkspaceError::UnsupportedRetainedExcel)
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

    /// Plan a new proposal without letting its outcome reveal a source.
    ///
    /// Only a source turns a same-value write into a change. An originator who
    /// may not read about it gets the outcome of an unmarked cell. Every
    /// document takes this one planning pass, with or without sources.
    pub(super) fn plan_proposal(
        &self,
        document: &Document,
        record: &mut ProposalRecord,
        document_query: &BTreeSet<DisclosureRequirement>,
        now: TrustedInstant,
    ) -> Result<(Document, BTreeSet<AssociatedWriteRequirement>), PatchLifecycleError> {
        let originator = &record.originator;
        let body = record.patch.exact_change.body();
        let reads_document = self
            .authorize_query(originator, document_query, now)
            .is_ok();
        let reject = |source| {
            if reads_document {
                PatchLifecycleError::CommandRejected {
                    source: Box::new(source),
                }
            } else {
                PatchLifecycleError::DisclosureDenied
            }
        };
        let supported = self.supports_sources(body.commands());
        let reads_source = |cell: &FieldRef| {
            reads_document || (supported && self.reads_cell(document, originator, cell, now))
        };
        let mut sources = SourceAccess::new(&reads_source);
        #[cfg(test)]
        crate::planning_counters::record_document_clone();
        let plan = self
            .plan_candidate(document, body, FieldEditPlanning::new(), &mut sources)
            .map_err(reject)?;
        if reads_document {
            self.require_supported_sources(document, body)
                .map_err(reject)?;
        }
        // A same-value write was issued knowing of its source. Any other batch
        // could be issued on an unmarked document too and must publish alike.
        if !sources.used {
            record.source_only = source_only_writes(document, &plan);
        }
        Ok((plan.candidate, plan.writes))
    }

    fn reads_cell(
        &self,
        document: &Document,
        principal: &PrincipalId,
        cell: &FieldRef,
        now: TrustedInstant,
    ) -> bool {
        self.field_scope(document, cell).is_ok_and(|scope| {
            let family = OperationFamily::SetFieldValue;
            let required = BTreeSet::from([DisclosureRequirement { family, scope }]);
            self.authorize_query(principal, &required, now).is_ok()
        })
    }

    /// Whether a publication would tell its executor only what they may read.
    ///
    /// Without its sources, a source-only batch changes nothing and cannot be
    /// published. An executor who may read none of them gets that outcome.
    /// Call this inside the publication guard, once execution is authorized.
    pub(super) fn may_observe_publication(
        &self,
        proposal: &ProposalRecord,
        executor: &PrincipalId,
        now: TrustedInstant,
    ) -> bool {
        let hidden = &proposal.source_only;
        hidden.is_empty()
            || hidden.iter().any(|required| {
                let required = BTreeSet::from([required.clone()]);
                self.authorize_query(executor, &required, now).is_ok()
            })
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
