use std::collections::{BTreeMap, BTreeSet};

use tachiko_formula_engine::{CalculatedValue, CalculationOutcome, calculate_complete};

use super::{
    AnalysisBucket, AnalysisCollectionKind, AnalysisFailure, AnalysisFieldRole, AnalysisGroupKey,
    AnalysisOutcome, AnalysisResultRequest, AnalysisResultValue, MAX_ANALYSIS_COLLECTION_RESULTS,
    MetricIncompleteReason, NormalizedAnalysisDefinition, NumericAggregateOutcome, group_key,
    is_calculated_field, predicate_targets, projection, requested_fields, selection, value_kind,
};
use crate::{CalculationFailure, Document, EntityId, FieldId, FieldRef, FieldType, Number, Value};

pub(super) fn evaluate_authorized(
    document: &Document,
    definition: &NormalizedAnalysisDefinition,
    candidates: &[EntityId],
) -> (AnalysisOutcome, bool) {
    if let Some(failure) = validate_targets(document, definition) {
        return (AnalysisOutcome::Failure(failure), false);
    }

    let formula_calculation_used = candidates.iter().any(|entity_id| {
        requested_fields(definition).iter().any(|field| {
            document.entities.get(entity_id).is_some_and(|entity| {
                matches!(entity.fields.get(field), Some(Value::Formula(_)))
                    && is_calculated_field(definition, field)
            })
        })
    });
    let calculation = formula_calculation_used.then(|| calculate_complete(document));
    let requested_failure =
        requested_formula_failure(document, definition, candidates, calculation.as_ref());
    if let Err(failure) = validate_formula_predicates(
        document,
        definition,
        candidates,
        calculation.as_ref(),
        requested_failure.as_ref(),
    ) {
        return (AnalysisOutcome::Failure(failure), formula_calculation_used);
    }
    let selected = match selection::select_entities(
        document,
        definition,
        candidates,
        calculation.as_ref(),
        requested_failure.as_ref(),
    ) {
        Ok(selected) => selected,
        Err(failure) => return (AnalysisOutcome::Failure(failure), formula_calculation_used),
    };
    let groups = match group_entities(document, definition, &selected) {
        Ok(groups) => groups,
        Err(failure) => return (AnalysisOutcome::Failure(failure), formula_calculation_used),
    };
    let metrics = match collect_metrics(
        document,
        definition,
        &selected,
        calculation.as_ref(),
        requested_failure.as_ref(),
    ) {
        Ok(metrics) => metrics,
        Err(failure) => return (AnalysisOutcome::Failure(failure), formula_calculation_used),
    };
    if let Some(failure) = collection_limit_failure(definition, &selected, &groups) {
        return (AnalysisOutcome::Failure(failure), formula_calculation_used);
    }
    let projection = projection::assemble_projection(definition, &selected, groups, &metrics);
    (
        AnalysisOutcome::Complete(projection),
        formula_calculation_used,
    )
}

fn requested_formula_failure(
    document: &Document,
    definition: &NormalizedAnalysisDefinition,
    candidates: &[EntityId],
    calculation: Option<&CalculationOutcome>,
) -> Option<(FieldRef, CalculationFailure)> {
    let Some(CalculationOutcome::Failed(failures)) = calculation else {
        return None;
    };
    let fields = requested_fields(definition);
    candidates.iter().find_map(|entity| {
        fields.iter().find_map(|field| {
            let target = FieldRef::new(entity.clone(), field.clone());
            (is_calculated_field(definition, field)
                && matches!(
                    document.entities[entity].fields.get(field),
                    Some(Value::Formula(_))
                ))
            .then(|| {
                failures
                    .failures()
                    .get(&target)
                    .cloned()
                    .map(|failure| (target, failure))
            })
            .flatten()
        })
    })
}

fn validate_targets(
    document: &Document,
    definition: &NormalizedAnalysisDefinition,
) -> Option<AnalysisFailure> {
    let schema = document.schemas.get(&definition.schema)?;
    if let Err(failure) = predicate_targets::validate(schema, &definition.predicates) {
        return Some(failure);
    }
    if let Some(group) = &definition.group_by {
        if !schema.fields.contains_key(group) {
            return Some(AnalysisFailure::UnresolvedField {
                role: AnalysisFieldRole::Group,
                field: group.clone(),
            });
        }
    }
    for request in &definition.results {
        let field = match request {
            AnalysisResultRequest::Minimum(field)
            | AnalysisResultRequest::Maximum(field)
            | AnalysisResultRequest::Observations(field) => field,
            AnalysisResultRequest::Membership | AnalysisResultRequest::Count => continue,
        };
        let Some(definition) = schema.fields.get(field) else {
            return Some(AnalysisFailure::UnresolvedField {
                role: AnalysisFieldRole::Metric,
                field: field.clone(),
            });
        };
        if definition.field_type != FieldType::Number {
            return Some(AnalysisFailure::InvalidMetricType {
                field: field.clone(),
                declared: definition.field_type.clone(),
            });
        }
    }
    None
}

fn validate_formula_predicates(
    document: &Document,
    definition: &NormalizedAnalysisDefinition,
    candidates: &[EntityId],
    calculation: Option<&CalculationOutcome>,
    requested_failure: Option<&(FieldRef, CalculationFailure)>,
) -> Result<(), AnalysisFailure> {
    for entity_id in candidates {
        let entity = &document.entities[entity_id];
        for predicate in &definition.predicates {
            if matches!(entity.fields.get(&predicate.field), Some(Value::Formula(_))) {
                effective_formula_scalar(
                    &FieldRef::new(entity_id.clone(), predicate.field.clone()),
                    calculation,
                    requested_failure,
                )?;
            }
        }
    }
    Ok(())
}

fn group_entities(
    document: &Document,
    definition: &NormalizedAnalysisDefinition,
    selected: &[EntityId],
) -> Result<BTreeMap<AnalysisGroupKey, Vec<EntityId>>, AnalysisFailure> {
    let Some(field) = &definition.group_by else {
        return Ok(BTreeMap::new());
    };
    let mut groups = BTreeMap::<AnalysisGroupKey, Vec<EntityId>>::new();
    for entity_id in selected {
        let entity = &document.entities[entity_id];
        let declared = &document.schemas[&definition.schema].fields[field].field_type;
        let value = entity
            .fields
            .get(field)
            .ok_or_else(|| AnalysisFailure::MissingGroupValue {
                entity: entity_id.clone(),
                field: field.clone(),
            })?;
        let key = group_key::group_key(document, entity_id, field, declared, value)?;
        groups.entry(key).or_default().push(entity_id.clone());
    }
    Ok(groups)
}

fn collect_metrics(
    document: &Document,
    definition: &NormalizedAnalysisDefinition,
    selected: &[EntityId],
    calculation: Option<&CalculationOutcome>,
    requested_failure: Option<&(FieldRef, CalculationFailure)>,
) -> Result<BTreeMap<FieldId, BTreeMap<EntityId, Number>>, AnalysisFailure> {
    let fields = definition
        .results
        .iter()
        .filter_map(|request| match request {
            AnalysisResultRequest::Minimum(field)
            | AnalysisResultRequest::Maximum(field)
            | AnalysisResultRequest::Observations(field) => Some(field.clone()),
            AnalysisResultRequest::Membership | AnalysisResultRequest::Count => None,
        })
        .collect::<BTreeSet<_>>();
    let mut metrics = BTreeMap::new();
    for field in fields {
        let mut values = BTreeMap::new();
        for entity_id in selected {
            let entity = &document.entities[entity_id];
            let value =
                entity
                    .fields
                    .get(&field)
                    .ok_or_else(|| AnalysisFailure::MetricIncomplete {
                        entity: entity_id.clone(),
                        field: field.clone(),
                        reason: MetricIncompleteReason::Missing,
                    })?;
            let number = match value {
                Value::Number(number) => *number,
                Value::Formula(_) => effective_formula_number(
                    &FieldRef::new(entity_id.clone(), field.clone()),
                    calculation,
                    requested_failure,
                )?,
                other => {
                    return Err(AnalysisFailure::MetricIncomplete {
                        entity: entity_id.clone(),
                        field: field.clone(),
                        reason: MetricIncompleteReason::WrongKind(value_kind(other)),
                    });
                }
            };
            values.insert(entity_id.clone(), number);
        }
        metrics.insert(field, values);
    }
    Ok(metrics)
}

fn effective_formula_number(
    field: &FieldRef,
    calculation: Option<&CalculationOutcome>,
    requested_failure: Option<&(FieldRef, CalculationFailure)>,
) -> Result<Number, AnalysisFailure> {
    if let CalculatedValue::Number(number) =
        effective_formula_scalar(field, calculation, requested_failure)?
    {
        Ok(number)
    } else {
        Err(AnalysisFailure::CalculationFailed {
            field: field.clone(),
            failure: None,
        })
    }
}

pub(super) fn effective_formula_scalar(
    field: &FieldRef,
    calculation: Option<&CalculationOutcome>,
    requested_failure: Option<&(FieldRef, CalculationFailure)>,
) -> Result<CalculatedValue, AnalysisFailure> {
    match calculation {
        Some(CalculationOutcome::Complete(calculation)) => calculation
            .calculated_value(field)
            .ok_or_else(|| AnalysisFailure::CalculationFailed {
                field: field.clone(),
                failure: None,
            }),
        Some(CalculationOutcome::Failed(failures)) => {
            let exact = failures
                .failures()
                .get_key_value(field)
                .map(|(field, failure)| (field.clone(), failure.clone()));
            let (field, failure) = exact
                .or_else(|| requested_failure.cloned())
                .map_or((field.clone(), None), |(field, failure)| {
                    (field, Some(failure))
                });
            Err(AnalysisFailure::CalculationFailed { field, failure })
        }
        None => Err(AnalysisFailure::CalculationFailed {
            field: field.clone(),
            failure: None,
        }),
    }
}

fn collection_limit_failure(
    definition: &NormalizedAnalysisDefinition,
    selected: &[EntityId],
    groups: &BTreeMap<AnalysisGroupKey, Vec<EntityId>>,
) -> Option<AnalysisFailure> {
    if definition.group_by.is_some() && groups.len() > MAX_ANALYSIS_COLLECTION_RESULTS {
        return Some(AnalysisFailure::ResultTooLarge {
            collection: AnalysisCollectionKind::Groups,
            limit: MAX_ANALYSIS_COLLECTION_RESULTS,
        });
    }
    if selected.len() > MAX_ANALYSIS_COLLECTION_RESULTS
        && definition
            .results
            .contains(&AnalysisResultRequest::Membership)
    {
        return Some(AnalysisFailure::ResultTooLarge {
            collection: AnalysisCollectionKind::Membership,
            limit: MAX_ANALYSIS_COLLECTION_RESULTS,
        });
    }
    if selected.len() > MAX_ANALYSIS_COLLECTION_RESULTS
        && definition
            .results
            .iter()
            .any(|request| matches!(request, AnalysisResultRequest::Observations(_)))
    {
        return Some(AnalysisFailure::ResultTooLarge {
            collection: AnalysisCollectionKind::Observations,
            limit: MAX_ANALYSIS_COLLECTION_RESULTS,
        });
    }
    None
}

pub(super) fn build_bucket(
    definition: &NormalizedAnalysisDefinition,
    members: &[EntityId],
    metrics: &BTreeMap<FieldId, BTreeMap<EntityId, Number>>,
) -> AnalysisBucket {
    let values = definition
        .results
        .iter()
        .map(|request| match request {
            AnalysisResultRequest::Membership => AnalysisResultValue::Membership(members.to_vec()),
            AnalysisResultRequest::Count => AnalysisResultValue::Count(members.len() as u64),
            AnalysisResultRequest::Minimum(field) => AnalysisResultValue::Minimum {
                field: field.clone(),
                outcome: aggregate(members, &metrics[field], true),
            },
            AnalysisResultRequest::Maximum(field) => AnalysisResultValue::Maximum {
                field: field.clone(),
                outcome: aggregate(members, &metrics[field], false),
            },
            AnalysisResultRequest::Observations(field) => AnalysisResultValue::Observations {
                field: field.clone(),
                values: members
                    .iter()
                    .map(|entity| (entity.clone(), metrics[field][entity]))
                    .collect(),
            },
        })
        .collect();
    AnalysisBucket { values }
}

fn aggregate(
    members: &[EntityId],
    values: &BTreeMap<EntityId, Number>,
    minimum: bool,
) -> NumericAggregateOutcome {
    let selected = members.iter().map(|entity| values[entity]);
    let value = if minimum {
        selected.min()
    } else {
        selected.max()
    };
    value.map_or(
        NumericAggregateOutcome::Empty,
        NumericAggregateOutcome::Value,
    )
}
