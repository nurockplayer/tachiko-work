use std::collections::BTreeSet;

use crate::patch_lifecycle::{
    OperationFamily, PatchLifecycle, PatchLifecycleError, TrustedInstant,
};
use crate::{FieldRef, Number, Value};

use super::{
    FormulaOperationError, MAX_SCENARIO_OVERRIDES, MAX_SCENARIO_TARGETS, NormalizedNumberOverride,
    ScenarioEnvelopeError, ScenarioEvaluationContext, ScenarioOverrideFailure, ScenarioRequest,
    ScenarioTargetOutcome, ScenarioTargetProjection, document_requirement, document_requirements,
    field_value, number_override_target_is_applicable, value_kind,
};

impl PatchLifecycle {
    pub(super) fn authorize_and_classify_overrides(
        &self,
        context: ScenarioEvaluationContext<'_>,
        overrides: &[NormalizedNumberOverride],
        now: TrustedInstant,
    ) -> Result<Vec<ScenarioOverrideFailure>, FormulaOperationError> {
        let ScenarioEvaluationContext {
            document_scope,
            document,
            principal,
        } = context;
        let requirements = overrides
            .iter()
            .map(|overrode| {
                self.field_requirement(
                    document,
                    OperationFamily::NumberOverrideScenario,
                    &overrode.target,
                )
                .unwrap_or_else(|_| {
                    document_requirement(
                        document_scope,
                        document,
                        OperationFamily::NumberOverrideScenario,
                    )
                })
            })
            .collect::<BTreeSet<_>>();
        self.require_query_projection(principal, &requirements, now)?;
        Ok(overrides
            .iter()
            .filter_map(|overrode| match field_value(document, &overrode.target) {
                None => Some(ScenarioOverrideFailure::UnresolvedTarget {
                    target: overrode.target.clone(),
                }),
                Some(value) if number_override_target_is_applicable(value) => None,
                Some(value) => Some(ScenarioOverrideFailure::UnsupportedKind {
                    target: overrode.target.clone(),
                    actual: value_kind(value),
                }),
            })
            .collect())
    }

    pub(super) fn require_scenario_source_query(
        &self,
        context: ScenarioEvaluationContext<'_>,
        overrides: &[NormalizedNumberOverride],
        requested_targets: &[FieldRef],
        now: TrustedInstant,
    ) -> Result<(), FormulaOperationError> {
        if !overrides.is_empty() {
            return Ok(());
        }
        let ScenarioEvaluationContext {
            document_scope,
            document,
            principal,
        } = context;
        let requirements = if requested_targets.is_empty() {
            document_requirements(
                document_scope,
                document,
                OperationFamily::NumberOverrideScenario,
            )
        } else {
            requested_targets
                .iter()
                .map(|target| {
                    self.field_or_document_requirement(
                        document_scope,
                        document,
                        OperationFamily::NumberOverrideScenario,
                        target,
                    )
                })
                .collect()
        };
        if requirements.iter().any(|requirement| {
            self.authorize_query(principal, &BTreeSet::from([requirement.clone()]), now)
                .is_ok()
        }) {
            Ok(())
        } else {
            Err(FormulaOperationError::Lifecycle(
                PatchLifecycleError::DisclosureDenied,
            ))
        }
    }

    pub(super) fn scenario_target_outcome(
        &self,
        projection: &ScenarioTargetProjection<'_>,
        target: &FieldRef,
    ) -> ScenarioTargetOutcome {
        let Some(value) = field_value(projection.document, target) else {
            let requirement = BTreeSet::from([document_requirement(
                projection.document_scope,
                projection.document,
                OperationFamily::NumberOverrideScenario,
            )]);
            return if self
                .authorize_query(projection.principal, &requirement, projection.now)
                .is_ok()
            {
                ScenarioTargetOutcome::UnresolvedTarget
            } else {
                ScenarioTargetOutcome::DisclosureDenied
            };
        };
        let Ok(target_requirement) = self.field_requirement(
            projection.document,
            OperationFamily::NumberOverrideScenario,
            target,
        ) else {
            return ScenarioTargetOutcome::DisclosureDenied;
        };
        let Value::Formula(expression) = value else {
            return if self
                .authorize_query(
                    projection.principal,
                    &BTreeSet::from([target_requirement]),
                    projection.now,
                )
                .is_ok()
            {
                ScenarioTargetOutcome::UnsupportedKind {
                    actual: value_kind(value),
                }
            } else {
                ScenarioTargetOutcome::DisclosureDenied
            };
        };

        self.scenario_formula_target_outcome(projection, target, target_requirement, expression)
    }
}

pub(super) fn admit_scenario_envelope(
    request: &ScenarioRequest,
) -> Result<(Vec<NormalizedNumberOverride>, Vec<FieldRef>), ScenarioEnvelopeError> {
    if request.overrides.len() > MAX_SCENARIO_OVERRIDES {
        return Err(ScenarioEnvelopeError::TooManyOverrides);
    }
    if request.requested_targets.len() > MAX_SCENARIO_TARGETS {
        return Err(ScenarioEnvelopeError::TooManyTargets);
    }
    let mut seen = BTreeSet::new();
    for overrode in &request.overrides {
        if !seen.insert(overrode.target.clone()) {
            return Err(ScenarioEnvelopeError::DuplicateOverride {
                target: overrode.target.clone(),
            });
        }
    }
    let normalized = request
        .overrides
        .iter()
        .map(|overrode| {
            Number::new(overrode.value)
                .map(|value| NormalizedNumberOverride {
                    target: overrode.target.clone(),
                    value,
                })
                .map_err(|_| ScenarioEnvelopeError::NonFiniteOverride {
                    target: overrode.target.clone(),
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let targets = request
        .requested_targets
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok((normalized, targets))
}
