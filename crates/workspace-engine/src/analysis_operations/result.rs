use crate::formula_operations::ValidatorConfiguration;
use crate::patch_lifecycle::SemanticRevision;
use crate::{Date, DocumentId, EntityId, FieldId, Number};

use super::{AnalysisFailure, NormalizedAnalysisDefinition};

/// Exact source context recorded as semantic execution lineage.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AnalysisSourceContext {
    pub document: DocumentId,
    pub source_revision: SemanticRevision,
    pub validator_configuration: ValidatorConfiguration,
}

/// Structured derivation meaning for a normalized result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AnalysisDerivation {
    Predicate(FieldId),
    GroupedBy(FieldId),
    Membership,
    Count,
    Minimum(FieldId),
    Maximum(FieldId),
    Observations(FieldId),
}

/// Reproducibility evidence shared by one-context and paired results.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AnalysisLineage {
    pub sources: Vec<AnalysisSourceContext>,
    pub normalized_definition: NormalizedAnalysisDefinition,
    pub formula_calculation_used: bool,
    pub derivations: Vec<AnalysisDerivation>,
}

/// One complete or structured-failure analysis result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AnalysisQueryResult {
    pub lineage: AnalysisLineage,
    pub outcome: AnalysisOutcome,
}

/// Same normalized definition evaluated over two explicit exact contexts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PairedAnalysisQueryResult {
    pub lineage: AnalysisLineage,
    pub first: AnalysisOutcome,
    pub second: AnalysisOutcome,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AnalysisOutcome {
    Complete(AnalysisProjection),
    Failure(AnalysisFailure),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AnalysisProjection {
    Ungrouped(AnalysisBucket),
    Grouped(Vec<AnalysisGroup>),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AnalysisGroup {
    pub key: AnalysisGroupKey,
    pub bucket: AnalysisBucket,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum AnalysisGroupKey {
    Number(Number),
    Text(String),
    Boolean(bool),
    Date(Date),
    Reference(EntityId),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AnalysisBucket {
    pub values: Vec<AnalysisResultValue>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NumericAggregateOutcome {
    Value(Number),
    Empty,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AnalysisResultValue {
    Membership(Vec<EntityId>),
    Count(u64),
    Minimum {
        field: FieldId,
        outcome: NumericAggregateOutcome,
    },
    Maximum {
        field: FieldId,
        outcome: NumericAggregateOutcome,
    },
    Observations {
        field: FieldId,
        values: Vec<(EntityId, Number)>,
    },
}
