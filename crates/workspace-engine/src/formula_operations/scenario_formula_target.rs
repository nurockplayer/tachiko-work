use std::collections::BTreeSet;

use crate::patch_lifecycle::{DisclosureRequirement, OperationFamily, PatchLifecycle};
use crate::{Expression, FieldRef};

use super::{
    ScenarioFormulaComparison, ScenarioTargetOutcome, ScenarioTargetProjection,
    calculation_dependencies_of, calculation_direct_dependents, calculation_evidence_subjects,
    calculation_for,
};

impl PatchLifecycle {
    pub(super) fn scenario_formula_target_outcome(
        &self,
        projection: &ScenarioTargetProjection<'_>,
        target: &FieldRef,
        target_requirement: DisclosureRequirement,
        expression: &Expression,
    ) -> ScenarioTargetOutcome {
        let direct_inputs = calculation_dependencies_of(projection.baseline, target)
            .unwrap_or_default()
            .into_iter()
            .collect::<Vec<_>>();
        let direct_dependents = calculation_direct_dependents(projection.baseline, target);
        let mut requirements = BTreeSet::from([target_requirement]);
        for field in direct_inputs.iter().chain(&direct_dependents) {
            requirements.insert(self.field_or_document_requirement(
                projection.document_scope,
                projection.document,
                OperationFamily::NumberOverrideScenario,
                field,
            ));
        }
        let baseline = calculation_for(projection.baseline, target);
        let candidate = calculation_for(projection.candidate, target);
        for field in calculation_evidence_subjects(&baseline)
            .into_iter()
            .chain(calculation_evidence_subjects(&candidate))
        {
            requirements.insert(self.field_or_document_requirement(
                projection.document_scope,
                projection.document,
                OperationFamily::NumberOverrideScenario,
                &field,
            ));
        }
        if self
            .authorize_query(projection.principal, &requirements, projection.now)
            .is_err()
        {
            return ScenarioTargetOutcome::DisclosureDenied;
        }
        ScenarioTargetOutcome::Formula(ScenarioFormulaComparison {
            expression: expression.clone(),
            direct_inputs,
            direct_dependents,
            baseline,
            candidate,
        })
    }
}
