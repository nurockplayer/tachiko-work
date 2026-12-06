use thiserror::Error;

use crate::{DocumentId, Expression, FieldRef, Number, ValidationReport};

use super::{
    FormulaCalculationOutcome, FormulaQueryContext, SemanticValueKind, admit_scenario_envelope,
};

/// Request-local override representation admitted into an ADR-0018 Number.
#[derive(Clone, Debug, PartialEq)]
pub struct NumberOverride {
    pub target: FieldRef,
    pub value: f64,
}

impl NumberOverride {
    #[must_use]
    pub fn new(target: FieldRef, value: f64) -> Self {
        Self { target, value }
    }
}

/// One normalized typed Number override preserving request order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NormalizedNumberOverride {
    pub target: FieldRef,
    pub value: Number,
}

/// Exact-snapshot scenario request. Membership is deliberately absent.
#[derive(Clone, Debug, PartialEq)]
pub struct ScenarioRequest {
    pub overrides: Vec<NumberOverride>,
    pub requested_targets: Vec<FieldRef>,
}

impl ScenarioRequest {
    #[must_use]
    pub fn new(overrides: Vec<NumberOverride>, requested_targets: Vec<FieldRef>) -> Self {
        Self {
            overrides,
            requested_targets,
        }
    }

    /// Admit only the disclosure-independent request envelope.
    ///
    /// Hosts may call this before dereferencing a source snapshot. The Query
    /// boundary repeats the same admission before using the request.
    ///
    /// # Errors
    ///
    /// Returns [`ScenarioEnvelopeError`] when the request exceeds the bounded
    /// profile, repeats an override target, or contains a non-finite Number.
    pub fn admit_envelope(&self) -> Result<(), ScenarioEnvelopeError> {
        admit_scenario_envelope(self).map(|_| ())
    }
}

/// Disclosure-independent request-local scenario admission failure.
#[derive(Clone, Debug, Error, PartialEq)]
pub enum ScenarioEnvelopeError {
    #[error("scenario has too many overrides")]
    TooManyOverrides,
    #[error("scenario has too many requested targets")]
    TooManyTargets,
    #[error("scenario override target '{target}' occurs more than once")]
    DuplicateOverride { target: FieldRef },
    #[error("scenario override for '{target}' is not a finite Number")]
    NonFiniteOverride { target: FieldRef },
}

/// Authorized semantic classification failure for one override.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScenarioOverrideFailure {
    UnresolvedTarget {
        target: FieldRef,
    },
    UnsupportedKind {
        target: FieldRef,
        actual: SemanticValueKind,
    },
}

/// Formula comparison for one supported requested target.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioFormulaComparison {
    pub expression: Expression,
    pub direct_inputs: Vec<FieldRef>,
    pub direct_dependents: Vec<FieldRef>,
    pub baseline: FormulaCalculationOutcome,
    pub candidate: FormulaCalculationOutcome,
}

/// Exactly one disclosure-safe outcome for one normalized requested target.
#[derive(Clone, Debug, Eq, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "Successful comparisons carry the expression inline so computing each target needs no extra allocation."
)]
pub enum ScenarioTargetOutcome {
    Formula(ScenarioFormulaComparison),
    UnresolvedTarget,
    UnsupportedKind { actual: SemanticValueKind },
    DisclosureDenied,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioTargetResult {
    pub target: FieldRef,
    pub outcome: ScenarioTargetOutcome,
}

/// Existing diff-derived scenario impact. Absence never claims an empty set.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScenarioImpact {
    pub changed_fields: Vec<FieldRef>,
    pub affected_fields: Vec<FieldRef>,
}

/// Authoritative baseline/candidate evaluation over one transient candidate.
#[derive(Clone, Debug, PartialEq)]
pub struct ScenarioEvaluation {
    /// Complete reports are projected only with document-wide Query coverage.
    pub baseline_validation: Option<ValidationReport>,
    pub candidate_validation: Option<ValidationReport>,
    pub impact: Option<ScenarioImpact>,
    pub targets: Vec<ScenarioTargetResult>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ScenarioOutcome {
    InvalidOverrides(Vec<ScenarioOverrideFailure>),
    Evaluated(ScenarioEvaluation),
}

/// Scenario result preserving exact source and normalized override evidence.
#[derive(Clone, Debug, PartialEq)]
pub struct ScenarioResult {
    pub document: DocumentId,
    pub context: FormulaQueryContext,
    pub normalized_overrides: Vec<NormalizedNumberOverride>,
    pub outcome: ScenarioOutcome,
}
