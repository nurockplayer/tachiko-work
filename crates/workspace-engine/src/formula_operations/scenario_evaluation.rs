use std::collections::BTreeSet;

use crate::patch_lifecycle::{OperationFamily, PatchLifecycle, TrustedInstant};
use crate::{Document, FieldRef, calculate_complete, validation_report};

use super::{
    ScenarioEvaluation, ScenarioEvaluationContext, ScenarioImpact, ScenarioTargetProjection,
    ScenarioTargetResult, ValidationDisclosureInputs, scenario_impact,
};

impl PatchLifecycle {
    pub(super) fn evaluate_scenario(
        &self,
        context: ScenarioEvaluationContext<'_>,
        now: TrustedInstant,
        candidate: &Document,
        requested_targets: Vec<FieldRef>,
    ) -> ScenarioEvaluation {
        let ScenarioEvaluationContext {
            document_scope,
            document,
            principal,
        } = context;
        let baseline_calculation = calculate_complete(document);
        let candidate_calculation = calculate_complete(candidate);
        let baseline_report = validation_report(document);
        let candidate_report = validation_report(candidate);
        let impact = self.authorized_scenario_impact(context, now, candidate);

        let disclosure_inputs = ValidationDisclosureInputs {
            document_scope,
            source_document: document,
            principal,
        };
        let baseline_validation = self.complete_validation_projection(
            disclosure_inputs,
            OperationFamily::NumberOverrideScenario,
            now,
            baseline_report,
        );
        let candidate_validation = self.complete_validation_projection(
            disclosure_inputs,
            OperationFamily::NumberOverrideScenario,
            now,
            candidate_report,
        );
        let target_projection = ScenarioTargetProjection {
            document_scope,
            document,
            principal,
            now,
            baseline: &baseline_calculation,
            candidate: &candidate_calculation,
        };
        let targets = requested_targets
            .into_iter()
            .map(|target| ScenarioTargetResult {
                outcome: self.scenario_target_outcome(&target_projection, &target),
                target,
            })
            .collect::<Vec<_>>();

        ScenarioEvaluation {
            baseline_validation,
            candidate_validation,
            impact,
            targets,
        }
    }

    fn authorized_scenario_impact(
        &self,
        context: ScenarioEvaluationContext<'_>,
        now: TrustedInstant,
        candidate: &Document,
    ) -> Option<ScenarioImpact> {
        let ScenarioEvaluationContext {
            document_scope,
            document,
            principal,
        } = context;
        let mut impact = scenario_impact(document, candidate);
        if let Some(projected) = &impact {
            let requirements = projected
                .changed_fields
                .iter()
                .chain(&projected.affected_fields)
                .map(|field| {
                    self.field_or_document_requirement(
                        document_scope,
                        document,
                        OperationFamily::NumberOverrideScenario,
                        field,
                    )
                })
                .collect::<BTreeSet<_>>();
            if self.authorize_query(principal, &requirements, now).is_err() {
                impact = None;
            }
        }
        impact
    }
}
