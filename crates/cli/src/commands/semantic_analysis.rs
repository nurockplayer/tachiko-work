use std::{fmt::Write as _, path::Path};

use serde_json::json;
use sha2::{Digest, Sha256};
use tachiko_storage::to_canonical_string;
use tachiko_workspace_engine::{
    Document, SemanticChange, analyze_changes as analyze_semantic_changes,
    analyze_field as analyze_semantic_field, analyze_validation as analyze_semantic_validation,
    inspect_document,
};
use tachiko_workspace_engine::{
    analysis_operations::{
        AnalysisDerivation, AnalysisFailure, AnalysisGroupKey, AnalysisOutcome, AnalysisPredicate,
        AnalysisPredicateOperator, AnalysisProjection, AnalysisResultRequest, AnalysisResultValue,
        NumericAggregateOutcome, PredicateOperand,
    },
    formula_operations::ValidatorConfiguration,
    patch_lifecycle::{
        AuthorizationDomainId, AuthorizationPolicyVersion, DocumentScopeId, Grant, GrantId,
        GrantRequirement, OperationFamily, PatchLifecycle, PolicyMeaningId, PrincipalId,
        PrincipalKind, ScopedSemanticSubject, SemanticApiContract, SemanticRevision, SemanticScope,
        TrustedInstant,
    },
};
use uuid::Uuid;

use super::{
    CommandError, analysis_failure_kind, analysis_predicate, analysis_query_input,
    calculation_failure_output, canonical_output, load_read_source, metric_incomplete,
    parse_field_ref, schema_field_change_output,
};

pub fn analyze_document(path: &Path, source_state: Option<String>) -> Result<String, CommandError> {
    let document = load_read_source(path)?;
    canonical_output(&inspect_document(
        &document,
        analysis_source_label(path, source_state),
    ))
}

pub fn analyze_field(
    path: &Path,
    field: &str,
    source_state: Option<String>,
) -> Result<String, CommandError> {
    let document = load_read_source(path)?;
    let address = parse_field_ref(field)?;
    let target =
        document
            .resolve_field(&address)
            .map_err(|_| CommandError::MissingAnalysisTarget {
                value: field.to_owned(),
            })?;
    canonical_output(&analyze_semantic_field(
        &document,
        analysis_source_label(path, source_state),
        &target,
    )?)
}

pub fn analyze_changes(
    before_path: &Path,
    after_path: &Path,
    before_state: Option<String>,
    after_state: Option<String>,
) -> Result<String, CommandError> {
    let before = load_read_source(before_path)?;
    let after = load_read_source(after_path)?;
    let analysis = analyze_semantic_changes(
        &before,
        analysis_source_label(before_path, before_state),
        &after,
        analysis_source_label(after_path, after_state),
    )?;
    let changes = analysis
        .changes
        .iter()
        .map(semantic_change_output)
        .collect::<Vec<_>>();
    canonical_output(&json!({
        "before": analysis.before,
        "after": analysis.after,
        "changes": changes,
        "affected_schemas": analysis.affected_schemas,
        "affected_entities": analysis.affected_entities,
        "affected_fields": analysis.affected_fields,
    }))
}

pub fn analyze_validation(
    path: &Path,
    source_state: Option<String>,
) -> Result<String, CommandError> {
    let document = load_read_source(path)?;
    canonical_output(&analyze_semantic_validation(
        &document,
        analysis_source_label(path, source_state),
    ))
}

#[derive(Clone, Copy)]
pub(crate) struct AnalysisQueryInput<'a> {
    pub(crate) schema: &'a str,
    pub(crate) entities: &'a [String],
    pub(crate) predicates: &'a [String],
    pub(crate) group_by: Option<&'a str>,
    pub(crate) results: &'a [String],
}

/// Run the provisional bounded typed Analysis Query adapter.
///
/// All request syntax and the disclosure-independent envelope are admitted
/// before either source is loaded. Semantic failures returned by the engine
/// remain successful structured JSON so callers never receive a partial
/// projection.
pub(crate) fn analyze_query(
    path: &Path,
    input: AnalysisQueryInput<'_>,
    compare: Option<&Path>,
) -> Result<String, CommandError> {
    let definition = analysis_query_input::parse_definition(input)?;
    definition
        .admit_envelope()
        .map_err(tachiko_workspace_engine::analysis_operations::AnalysisOperationError::from)?;

    let document = load_read_source(path)?;
    let (lifecycle, scope, principal, revision) =
        local_formula_query(&document, OperationFamily::AnalysisQuery)?;
    let source = (&revision, ValidatorConfiguration::WorkspaceFull);
    let output = if let Some(compare_path) = compare {
        let comparison = load_read_source(compare_path)?;
        let (comparison_lifecycle, comparison_scope, comparison_principal, comparison_revision) =
            local_formula_query(&comparison, OperationFamily::AnalysisQuery)?;
        let result = lifecycle.query_analysis_pair(
            &scope,
            &document,
            source,
            &comparison_lifecycle,
            &comparison_scope,
            &comparison,
            (&comparison_revision, ValidatorConfiguration::WorkspaceFull),
            &definition,
            &principal,
            &comparison_principal,
            TrustedInstant::new(1),
        )?;
        analysis_pair_output(&result)
    } else {
        let result = lifecycle.query_analysis(
            &scope,
            &document,
            source,
            &definition,
            &principal,
            TrustedInstant::new(1),
        )?;
        analysis_result_output(&result)
    };
    canonical_output(&output)
}

fn analysis_source_label(path: &Path, source_state: Option<String>) -> String {
    source_state.unwrap_or_else(|| path.display().to_string())
}

fn semantic_change_output(change: &SemanticChange) -> serde_json::Value {
    match change {
        SemanticChange::DocumentIdChanged { before, after } => {
            json!({ "kind": "document_id_changed", "before": before, "after": after })
        }
        SemanticChange::DocumentTitleChanged { before, after } => {
            json!({ "kind": "document_title_changed", "before": before, "after": after })
        }
        SemanticChange::SchemaAdded { .. }
        | SemanticChange::SchemaRemoved { .. }
        | SemanticChange::SchemaKeyChanged { .. }
        | SemanticChange::SchemaFieldAdded { .. }
        | SemanticChange::SchemaFieldRemoved { .. }
        | SemanticChange::SchemaFieldChanged { .. }
        | SemanticChange::FieldKeyChanged { .. } => schema_change_output(change),
        SemanticChange::EntityAdded { entity } => {
            json!({ "kind": "entity_added", "entity": entity })
        }
        SemanticChange::EntityRemoved { entity } => {
            json!({ "kind": "entity_removed", "entity": entity })
        }
        SemanticChange::EntityKeyChanged {
            entity,
            before,
            after,
        } => json!({
            "kind": "entity_key_changed",
            "entity": entity,
            "before": before,
            "after": after,
        }),
        SemanticChange::EntitySchemaChanged {
            entity,
            before,
            after,
        } => json!({
            "kind": "entity_schema_changed",
            "entity": entity,
            "before": before,
            "after": after,
        }),
        SemanticChange::FieldAdded { .. }
        | SemanticChange::FieldRemoved { .. }
        | SemanticChange::FieldChanged { .. }
        | SemanticChange::FormulaImpact { .. } => field_change_output(change),
    }
}

fn schema_change_output(change: &SemanticChange) -> serde_json::Value {
    match change {
        SemanticChange::SchemaAdded { schema, definition } => {
            json!({ "kind": "schema_added", "schema": schema, "definition": definition })
        }
        SemanticChange::SchemaRemoved { schema, definition } => {
            json!({ "kind": "schema_removed", "schema": schema, "definition": definition })
        }
        SemanticChange::SchemaKeyChanged {
            schema,
            before,
            after,
        } => json!({
            "kind": "schema_key_changed",
            "schema": schema,
            "before": before,
            "after": after,
        }),
        SemanticChange::SchemaFieldAdded {
            schema,
            field,
            definition,
        } => schema_field_change_output::output("schema_field_added", schema, field, definition),
        SemanticChange::SchemaFieldRemoved {
            schema,
            field,
            definition,
        } => schema_field_change_output::output("schema_field_removed", schema, field, definition),
        SemanticChange::SchemaFieldChanged {
            schema,
            field,
            before,
            after,
        } => json!({
            "kind": "schema_field_changed",
            "schema": schema,
            "field": field,
            "before": before,
            "after": after,
        }),
        SemanticChange::FieldKeyChanged {
            schema,
            field,
            before,
            after,
        } => json!({
            "kind": "field_key_changed",
            "schema": schema,
            "field": field,
            "before": before,
            "after": after,
        }),
        _ => unreachable!("schema change adapter called for non-schema change"),
    }
}

fn field_change_output(change: &SemanticChange) -> serde_json::Value {
    match change {
        SemanticChange::FieldAdded { field, value } => {
            json!({ "kind": "field_added", "field": field, "value": value })
        }
        SemanticChange::FieldRemoved { field, value } => {
            json!({ "kind": "field_removed", "field": field, "value": value })
        }
        SemanticChange::FieldChanged {
            field,
            before,
            after,
        } => json!({
            "kind": "field_changed",
            "field": field,
            "before": before,
            "after": after,
        }),
        SemanticChange::FormulaImpact {
            field,
            before,
            after,
            causes,
        } => json!({
            "kind": "formula_impact",
            "field": field,
            "before": match before {
                tachiko_workspace_engine::CalculatedValue::Number(number) => json!(number),
                tachiko_workspace_engine::CalculatedValue::Date(date) => json!(tachiko_workspace_engine::Value::Date(*date)),
                tachiko_workspace_engine::CalculatedValue::Text(text) => json!(tachiko_workspace_engine::Value::Text(text.clone())),
                tachiko_workspace_engine::CalculatedValue::Boolean(value) => json!(tachiko_workspace_engine::Value::Boolean(*value)),
            },
            "after": match after {
                tachiko_workspace_engine::CalculatedValue::Number(number) => json!(number),
                tachiko_workspace_engine::CalculatedValue::Date(date) => json!(tachiko_workspace_engine::Value::Date(*date)),
                tachiko_workspace_engine::CalculatedValue::Text(text) => json!(tachiko_workspace_engine::Value::Text(text.clone())),
                tachiko_workspace_engine::CalculatedValue::Boolean(value) => json!(tachiko_workspace_engine::Value::Boolean(*value)),
            },
            "causes": causes,
        }),
        _ => unreachable!("field change adapter called for non-field change"),
    }
}

pub(super) fn local_formula_query(
    document: &Document,
    family: OperationFamily,
) -> Result<
    (
        PatchLifecycle,
        DocumentScopeId,
        PrincipalId,
        SemanticRevision,
    ),
    CommandError,
> {
    // This executable is the local read host: successful source loading is its
    // policy input for a fresh, read-only Delegated occurrence. The client
    // occurrence never self-selects Human kind and receives no mutation grant.
    let occurrence = Uuid::now_v7().to_string();
    let scope = DocumentScopeId::from(format!("cli-document-{occurrence}"));
    let authority = PrincipalId::from(format!("cli-host-authority-{occurrence}"));
    let principal = PrincipalId::from(format!("cli-query-client-{occurrence}"));
    let revision = semantic_revision_for(document)?;
    let document_subject =
        ScopedSemanticSubject::new(scope.clone(), document.id.clone(), SemanticScope::Document);
    let mut lifecycle = PatchLifecycle::new(
        AuthorizationDomainId::from(format!("cli-domain-{occurrence}")),
        scope.clone(),
        document.id.clone(),
        SemanticApiContract::from("tachiko-semantic-api-provisional"),
        AuthorizationPolicyVersion::from("cli-local-query-policy-v1"),
        PolicyMeaningId::from("cli-local-readable-source-query"),
    );
    lifecycle.register_principal(authority.clone(), PrincipalKind::Human)?;
    lifecycle.register_principal(principal.clone(), PrincipalKind::Delegated)?;
    lifecycle.provision_grant(Grant::new(
        GrantId::from(format!("cli-query-grant-{occurrence}")),
        authority,
        principal.clone(),
        vec![GrantRequirement::query(family, document_subject)],
        None,
    ))?;
    Ok((lifecycle, scope, principal, revision))
}

fn semantic_revision_for(document: &Document) -> Result<SemanticRevision, CommandError> {
    let digest = Sha256::digest(to_canonical_string(document)?.as_bytes());
    let mut revision = String::from("cli-semantic-sha256:");
    for byte in digest {
        let _ = write!(revision, "{byte:02x}");
    }
    Ok(SemanticRevision::from(revision))
}

pub(super) fn parse_analysis_predicate(value: &str) -> Result<AnalysisPredicate, CommandError> {
    let parts = value.splitn(4, ':').collect::<Vec<_>>();
    if parts.len() != 4 || parts.iter().any(|part| part.is_empty()) {
        return Err(CommandError::InvalidAnalysisSyntax {
            kind: "predicate",
            value: value.to_owned(),
            expected: "field:operator:type:value",
        });
    }
    let field = tachiko_workspace_engine::FieldId::from(parts[0]);
    let operator = analysis_predicate::parse_operator(value, parts[1])?;
    let operand = analysis_predicate::parse_operand(value, parts[2], parts[3])?;
    Ok(AnalysisPredicate::new(field, operator, operand))
}

pub(super) fn parse_analysis_result(value: &str) -> Result<AnalysisResultRequest, CommandError> {
    Ok(match value {
        "membership" => AnalysisResultRequest::Membership,
        "count" => AnalysisResultRequest::Count,
        value if value.starts_with("min:") => {
            AnalysisResultRequest::Minimum(parse_analysis_result_field(value, "min:")?)
        }
        value if value.starts_with("max:") => {
            AnalysisResultRequest::Maximum(parse_analysis_result_field(value, "max:")?)
        }
        value if value.starts_with("observations:") => AnalysisResultRequest::Observations(
            parse_analysis_result_field(value, "observations:")?,
        ),
        _ => {
            return Err(CommandError::InvalidAnalysisSyntax {
                kind: "result",
                value: value.to_owned(),
                expected: "membership, count, min:FIELD, max:FIELD, or observations:FIELD",
            });
        }
    })
}

fn parse_analysis_result_field(
    value: &str,
    prefix: &str,
) -> Result<tachiko_workspace_engine::FieldId, CommandError> {
    let field = value.strip_prefix(prefix).unwrap_or_default();
    if field.is_empty() {
        return Err(CommandError::InvalidAnalysisSyntax {
            kind: "result",
            value: value.to_owned(),
            expected: "a non-empty stable field ID",
        });
    }
    Ok(tachiko_workspace_engine::FieldId::from(field))
}

fn analysis_result_output(
    result: &tachiko_workspace_engine::analysis_operations::AnalysisQueryResult,
) -> serde_json::Value {
    let mut output = analysis_lineage_output(&result.lineage);
    if let serde_json::Value::Object(fields) = &mut output {
        fields.insert(
            "outcome".to_owned(),
            analysis_outcome_output(&result.outcome),
        );
    }
    output
}

fn analysis_pair_output(
    result: &tachiko_workspace_engine::analysis_operations::PairedAnalysisQueryResult,
) -> serde_json::Value {
    let mut output = analysis_lineage_output(&result.lineage);
    if let serde_json::Value::Object(fields) = &mut output {
        fields.insert("first".to_owned(), analysis_outcome_output(&result.first));
        fields.insert("second".to_owned(), analysis_outcome_output(&result.second));
    }
    output
}

fn analysis_lineage_output(
    lineage: &tachiko_workspace_engine::analysis_operations::AnalysisLineage,
) -> serde_json::Value {
    json!({
        "sources": lineage.sources.iter().map(|source| json!({ "document": source.document, "source_revision": source.source_revision.as_str(), "validator_configuration": validator_name(source.validator_configuration) })).collect::<Vec<_>>(),
        "normalized_definition": normalized_analysis_definition_output(&lineage.normalized_definition),
        "formula_calculation_used": lineage.formula_calculation_used,
        "derivations": lineage.derivations.iter().map(analysis_derivation_output).collect::<Vec<_>>(),
    })
}

fn normalized_analysis_definition_output(
    definition: &tachiko_workspace_engine::analysis_operations::NormalizedAnalysisDefinition,
) -> serde_json::Value {
    json!({
        "schema": definition.schema,
        "narrowing": definition.narrowing.as_ref().map(|entities| entities.iter().collect::<Vec<_>>()),
        "predicates": definition.predicates.iter().map(|p| json!({ "field": p.field, "operator": analysis_operator_name(p.operator), "operand": analysis_operand_output(&p.operand) })).collect::<Vec<_>>(),
        "group_by": definition.group_by,
        "results": definition.results.iter().map(analysis_result_request_output).collect::<Vec<_>>(),
    })
}

fn analysis_operand_output(operand: &PredicateOperand) -> serde_json::Value {
    match operand {
        PredicateOperand::Number(v) => json!({ "type": "number", "value": v }),
        PredicateOperand::Text(v) => json!({ "type": "text", "value": v }),
        PredicateOperand::Boolean(v) => json!({ "type": "boolean", "value": v }),
        PredicateOperand::Date(v) => json!({ "type": "date", "value": v }),
        PredicateOperand::Reference(v) => json!({ "type": "reference", "value": v }),
    }
}

fn analysis_result_request_output(request: &AnalysisResultRequest) -> serde_json::Value {
    match request {
        AnalysisResultRequest::Membership => json!({ "kind": "membership" }),
        AnalysisResultRequest::Count => json!({ "kind": "count" }),
        AnalysisResultRequest::Minimum(f) => json!({ "kind": "minimum", "field": f }),
        AnalysisResultRequest::Maximum(f) => json!({ "kind": "maximum", "field": f }),
        AnalysisResultRequest::Observations(f) => json!({ "kind": "observations", "field": f }),
    }
}

fn analysis_derivation_output(derivation: &AnalysisDerivation) -> serde_json::Value {
    match derivation {
        AnalysisDerivation::Predicate(f) => json!({ "kind": "predicate", "field": f }),
        AnalysisDerivation::GroupedBy(f) => json!({ "kind": "grouped_by", "field": f }),
        AnalysisDerivation::Membership => json!({ "kind": "membership" }),
        AnalysisDerivation::Count => json!({ "kind": "count" }),
        AnalysisDerivation::Minimum(f) => json!({ "kind": "minimum", "field": f }),
        AnalysisDerivation::Maximum(f) => json!({ "kind": "maximum", "field": f }),
        AnalysisDerivation::Observations(f) => json!({ "kind": "observations", "field": f }),
    }
}

fn analysis_outcome_output(outcome: &AnalysisOutcome) -> serde_json::Value {
    match outcome {
        AnalysisOutcome::Complete(p) => {
            json!({ "kind": "complete", "projection": analysis_projection_output(p) })
        }
        AnalysisOutcome::Failure(f) => {
            json!({ "kind": "failure", "failure": analysis_failure_output(f) })
        }
    }
}

fn analysis_projection_output(projection: &AnalysisProjection) -> serde_json::Value {
    match projection {
        AnalysisProjection::Ungrouped(b) => {
            json!({ "kind": "ungrouped", "bucket": analysis_bucket_output(b) })
        }
        AnalysisProjection::Grouped(groups) => {
            json!({ "kind": "grouped", "groups": groups.iter().map(|g| json!({ "key": analysis_group_key_output(&g.key), "bucket": analysis_bucket_output(&g.bucket) })).collect::<Vec<_>>() })
        }
    }
}

fn analysis_group_key_output(key: &AnalysisGroupKey) -> serde_json::Value {
    match key {
        AnalysisGroupKey::Number(v) => json!({ "type": "number", "value": v }),
        AnalysisGroupKey::Text(v) => json!({ "type": "text", "value": v }),
        AnalysisGroupKey::Boolean(v) => json!({ "type": "boolean", "value": v }),
        AnalysisGroupKey::Date(v) => json!({ "type": "date", "value": v }),
        AnalysisGroupKey::Reference(v) => json!({ "type": "reference", "value": v }),
    }
}

fn analysis_bucket_output(
    bucket: &tachiko_workspace_engine::analysis_operations::AnalysisBucket,
) -> serde_json::Value {
    json!({ "values": bucket.values.iter().map(analysis_result_value_output).collect::<Vec<_>>() })
}

fn analysis_result_value_output(value: &AnalysisResultValue) -> serde_json::Value {
    match value {
        AnalysisResultValue::Membership(es) => json!({ "kind": "membership", "entities": es }),
        AnalysisResultValue::Count(n) => json!({ "kind": "count", "value": n }),
        AnalysisResultValue::Minimum { field, outcome } => {
            json!({ "kind": "minimum", "field": field, "outcome": numeric_aggregate_output(outcome) })
        }
        AnalysisResultValue::Maximum { field, outcome } => {
            json!({ "kind": "maximum", "field": field, "outcome": numeric_aggregate_output(outcome) })
        }
        AnalysisResultValue::Observations { field, values } => {
            json!({ "kind": "observations", "field": field, "values": values.iter().map(|(e, v)| json!({ "entity": e, "value": v })).collect::<Vec<_>>() })
        }
    }
}

fn numeric_aggregate_output(outcome: &NumericAggregateOutcome) -> serde_json::Value {
    match outcome {
        NumericAggregateOutcome::Value(v) => json!({ "kind": "value", "value": v }),
        NumericAggregateOutcome::Empty => json!({ "kind": "empty" }),
    }
}

fn analysis_failure_output(failure: &AnalysisFailure) -> serde_json::Value {
    match failure {
        AnalysisFailure::UnresolvedSchema { schema } => {
            json!({ "kind": "unresolved_schema", "schema": schema })
        }
        AnalysisFailure::UnresolvedField { role, field } => {
            json!({ "kind": "unresolved_field", "role": analysis_field_role_name(*role), "field": field })
        }
        AnalysisFailure::UnresolvedNarrowingEntity { entity } => {
            json!({ "kind": "unresolved_narrowing_entity", "entity": entity })
        }
        AnalysisFailure::WrongDomainNarrowingEntity {
            entity,
            expected,
            actual,
        } => {
            json!({ "kind": "wrong_domain_narrowing_entity", "entity": entity, "expected": expected, "actual": actual })
        }
        AnalysisFailure::IncoherentCandidateIdentity { key, entity } => {
            json!({ "kind": "incoherent_candidate_identity", "key": key, "entity": entity })
        }
        AnalysisFailure::InvalidPredicateType { field, declared }
        | AnalysisFailure::InvalidMetricType { field, declared } => {
            json!({ "kind": analysis_failure_kind::invalid_kind(failure), "field": field, "declared": declared })
        }
        AnalysisFailure::InvalidPredicateValue {
            entity,
            field,
            actual,
        }
        | AnalysisFailure::InvalidGroupValue {
            entity,
            field,
            actual,
        } => {
            json!({ "kind": analysis_failure_kind::invalid_kind(failure), "entity": entity, "field": field, "actual": analysis_value_kind_name(*actual) })
        }
        AnalysisFailure::MissingGroupValue { entity, field } => {
            json!({ "kind": "missing_group_value", "entity": entity, "field": field })
        }
        AnalysisFailure::FormulaGroupingUnsupported { field } => {
            json!({ "kind": "formula_grouping_unsupported", "field": field })
        }
        AnalysisFailure::CalculationFailed { field, failure } => {
            json!({ "kind": "calculation_failed", "field": field, "failure": failure.as_ref().map(calculation_failure_output) })
        }
        AnalysisFailure::MetricIncomplete {
            entity,
            field,
            reason,
        } => metric_incomplete::output(entity, field, reason),
        AnalysisFailure::ResultTooLarge { collection, limit } => {
            json!({ "kind": "result_too_large", "collection": analysis_collection_kind_name(*collection), "limit": limit })
        }
    }
}

const fn analysis_operator_name(operator: AnalysisPredicateOperator) -> &'static str {
    match operator {
        AnalysisPredicateOperator::Equal => "equal",
        AnalysisPredicateOperator::NotEqual => "not_equal",
        AnalysisPredicateOperator::LessThan => "less_than",
        AnalysisPredicateOperator::LessThanOrEqual => "less_than_or_equal",
        AnalysisPredicateOperator::GreaterThan => "greater_than",
        AnalysisPredicateOperator::GreaterThanOrEqual => "greater_than_or_equal",
    }
}
const fn analysis_field_role_name(
    role: tachiko_workspace_engine::analysis_operations::AnalysisFieldRole,
) -> &'static str {
    match role {
        tachiko_workspace_engine::analysis_operations::AnalysisFieldRole::Predicate => "predicate",
        tachiko_workspace_engine::analysis_operations::AnalysisFieldRole::Group => "group",
        tachiko_workspace_engine::analysis_operations::AnalysisFieldRole::Metric => "metric",
    }
}
pub(super) const fn analysis_value_kind_name(
    kind: tachiko_workspace_engine::analysis_operations::AnalysisValueKind,
) -> &'static str {
    match kind {
        tachiko_workspace_engine::analysis_operations::AnalysisValueKind::Number => "number",
        tachiko_workspace_engine::analysis_operations::AnalysisValueKind::Formula => "formula",
        tachiko_workspace_engine::analysis_operations::AnalysisValueKind::Text => "text",
        tachiko_workspace_engine::analysis_operations::AnalysisValueKind::Boolean => "boolean",
        tachiko_workspace_engine::analysis_operations::AnalysisValueKind::Date => "date",
        tachiko_workspace_engine::analysis_operations::AnalysisValueKind::Reference => "reference",
    }
}
const fn analysis_collection_kind_name(
    kind: tachiko_workspace_engine::analysis_operations::AnalysisCollectionKind,
) -> &'static str {
    match kind {
        tachiko_workspace_engine::analysis_operations::AnalysisCollectionKind::Membership => {
            "membership"
        }
        tachiko_workspace_engine::analysis_operations::AnalysisCollectionKind::Groups => "groups",
        tachiko_workspace_engine::analysis_operations::AnalysisCollectionKind::Observations => {
            "observations"
        }
    }
}

pub(super) const fn validator_name(configuration: ValidatorConfiguration) -> &'static str {
    match configuration {
        ValidatorConfiguration::WorkspaceFull => "workspace_full",
    }
}
