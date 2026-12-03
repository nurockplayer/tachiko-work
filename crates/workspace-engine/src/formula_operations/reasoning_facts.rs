use std::collections::BTreeSet;

use super::{
    FormulaOperationError, FormulaReasoningFacts, FormulaReasoningSubject,
    ValidationDisclosureInputs, calculation_dependencies_of, calculation_direct_dependents,
    calculation_evidence_subjects, calculation_for,
};
use crate::patch_lifecycle::{
    DisclosureRequirement, OperationFamily, PatchLifecycle, TrustedInstant,
};
use crate::{CalculationOutcome, Expression, FieldRef, calculate_complete, validation_report};

impl PatchLifecycle {
    pub(super) fn formula_reasoning_facts(
        &self,
        subject: FormulaReasoningSubject<'_>,
        mut requirements: BTreeSet<DisclosureRequirement>,
        expression: &Expression,
        now: TrustedInstant,
    ) -> Result<FormulaReasoningFacts, FormulaOperationError> {
        let FormulaReasoningSubject {
            document_scope,
            document,
            target,
            principal,
        } = subject;
        let calculation = calculate_complete(document);
        let direct_inputs = calculation_dependencies_of(&calculation, target)
            .unwrap_or_default()
            .into_iter()
            .collect::<Vec<_>>();
        let direct_dependents = calculation_direct_dependents(&calculation, target);
        let affected_subjects = calculation_affected_by(&calculation, target);
        for field in direct_inputs
            .iter()
            .chain(&direct_dependents)
            .chain(&affected_subjects)
        {
            requirements.insert(self.field_or_document_requirement(
                document_scope,
                document,
                OperationFamily::FormulaReasoning,
                field,
            ));
        }
        let calculation = calculation_for(&calculation, target);
        for field in calculation_evidence_subjects(&calculation) {
            requirements.insert(self.field_or_document_requirement(
                document_scope,
                document,
                OperationFamily::FormulaReasoning,
                &field,
            ));
        }
        self.require_query_projection(principal, &requirements, now)?;
        let report = validation_report(document);
        let complete_validation = self.complete_validation_projection(
            ValidationDisclosureInputs {
                document_scope,
                source_document: document,
                principal,
            },
            OperationFamily::FormulaReasoning,
            now,
            report,
        );
        Ok(FormulaReasoningFacts {
            target: target.clone(),
            expression: expression.clone(),
            direct_inputs,
            direct_dependents,
            affected_subjects,
            calculation,
            validation_report: complete_validation,
        })
    }
}

fn calculation_affected_by(outcome: &CalculationOutcome, target: &FieldRef) -> Vec<FieldRef> {
    match outcome {
        CalculationOutcome::Complete(calculation) => calculation.affected_by(target),
        CalculationOutcome::Failed(failures) => failures.affected_by(target),
    }
}
