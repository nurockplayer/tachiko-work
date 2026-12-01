use tachiko_workspace_engine::analysis_operations::AnalysisFailure;

pub(super) const fn invalid_kind(failure: &AnalysisFailure) -> &'static str {
    match failure {
        AnalysisFailure::InvalidPredicateType { .. } => "invalid_predicate_type",
        AnalysisFailure::InvalidMetricType { .. } => "invalid_metric_type",
        AnalysisFailure::InvalidPredicateValue { .. } => "invalid_predicate_value",
        AnalysisFailure::InvalidGroupValue { .. } => "invalid_group_value",
        _ => panic!("only invalid analysis type and value failures have this discriminator"),
    }
}
