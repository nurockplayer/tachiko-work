//! Authoritative saved keyed lookup + grouped-sum evaluation for ADR-0036.
//!
//! This module owns semantic evaluation only. UI projection and persistence are
//! adapters over this result and must not implement a second evaluator.

use tachiko_formula_engine::{CalculationOutcome, calculate_complete};
use tachiko_semantic_core::{
    Document, Entity, EntityId, FieldId, KeyedGroupedSumDefinitionId, Number, Value,
    validate_keyed_grouped_sum_definitions,
};

mod matching;
mod reduction;

/// Provisional finite profile for a complete group-map projection.
pub const MAX_KEYED_GROUPED_SUM_GROUPS: usize = 256;
/// Provisional finite profile for a complete ambiguity-candidate projection.
pub const MAX_KEYED_GROUPED_SUM_AMBIGUITY_CANDIDATES: usize = 256;

pub const LOOKUP_MISSING_KEY: &str = "lookup.missing_key";
pub const LOOKUP_AMBIGUOUS_KEY: &str = "lookup.ambiguous_key";
pub const DEFINITION_INVALID: &str = "keyed_grouped_sum.invalid_definition";
pub const INPUT_MISSING: &str = "keyed_grouped_sum.missing_input";
pub const INPUT_WRONG_KIND: &str = "keyed_grouped_sum.wrong_input_kind";
pub const FORMULA_UNAVAILABLE: &str = "keyed_grouped_sum.formula_unavailable";
pub const NUMBER_NON_FINITE: &str = "keyed_grouped_sum.non_finite_number";
pub const RESULT_TOO_LARGE: &str = "keyed_grouped_sum.result_too_large";

/// One complete grouped value. Presentation order is deliberately not semantic.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KeyedGroupedSumGroup {
    pub category: String,
    pub value: Number,
}

/// Deterministic structured failure fact. No partial groups accompany failures.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct KeyedGroupedSumDiagnostic {
    pub code: &'static str,
    pub entity: Option<EntityId>,
    pub field: Option<FieldId>,
    pub lookup_key: Option<String>,
    pub candidates: Vec<EntityId>,
}

impl KeyedGroupedSumDiagnostic {
    fn definition(code: &'static str) -> Self {
        Self {
            code,
            entity: None,
            field: None,
            lookup_key: None,
            candidates: Vec::new(),
        }
    }

    fn input(code: &'static str, entity: &EntityId, field: &FieldId) -> Self {
        Self {
            code,
            entity: Some(entity.clone()),
            field: Some(field.clone()),
            lookup_key: None,
            candidates: Vec::new(),
        }
    }

    fn lookup(code: &'static str, entity: &EntityId, key: &str, candidates: Vec<EntityId>) -> Self {
        Self {
            code,
            entity: Some(entity.clone()),
            field: None,
            lookup_key: Some(key.to_owned()),
            candidates,
        }
    }
}

/// Complete current result or whole-definition unavailability.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum KeyedGroupedSumOutcome {
    Complete(Vec<KeyedGroupedSumGroup>),
    Unavailable(Vec<KeyedGroupedSumDiagnostic>),
}

/// Evaluate one saved definition against the current accepted snapshot.
///
/// Exact Text lookup is ordinary Rust `String` equality over decoded Unicode
/// scalar sequences: no normalization, case folding, locale handling, wildcard,
/// or numeric coercion occurs.
#[must_use]
pub fn evaluate_keyed_grouped_sum(
    document: &Document,
    definition_id: &KeyedGroupedSumDefinitionId,
) -> KeyedGroupedSumOutcome {
    if validate_keyed_grouped_sum_definitions(document).is_err() {
        return KeyedGroupedSumOutcome::Unavailable(vec![KeyedGroupedSumDiagnostic::definition(
            DEFINITION_INVALID,
        )]);
    }
    let Some(definition) = document.keyed_grouped_sum_definitions.get(definition_id) else {
        return KeyedGroupedSumOutcome::Unavailable(vec![KeyedGroupedSumDiagnostic::definition(
            DEFINITION_INVALID,
        )]);
    };

    let matched = match matching::match_orders(document, definition) {
        Ok(matched) => matched,
        Err(diagnostics) => return unavailable(diagnostics),
    };

    // ADR-0036 requires the authoritative complete Calculation when a required
    // operand is formula-backed, including unrelated roots whose failure makes
    // that complete Calculation unavailable.
    let calculation = if matched.formula_operand_required {
        match calculate_complete(document) {
            CalculationOutcome::Complete(calculation) => Some(calculation),
            CalculationOutcome::Failed(_) => {
                return KeyedGroupedSumOutcome::Unavailable(vec![
                    KeyedGroupedSumDiagnostic::definition(FORMULA_UNAVAILABLE),
                ]);
            }
        }
    } else {
        None
    };

    let contributions =
        match reduction::collect_contributions(definition, calculation.as_ref(), matched.orders) {
            Ok(contributions) => contributions,
            Err(diagnostics) => return unavailable(diagnostics),
        };
    reduction::reduce_groups(contributions)
}

fn text_input<'a>(
    entity: &'a Entity,
    field: &FieldId,
    diagnostics: &mut Vec<KeyedGroupedSumDiagnostic>,
) -> Option<&'a str> {
    match entity.fields.get(field) {
        Some(Value::Text(value)) => Some(value),
        Some(_) => {
            diagnostics.push(KeyedGroupedSumDiagnostic::input(
                INPUT_WRONG_KIND,
                &entity.id,
                field,
            ));
            None
        }
        None => {
            diagnostics.push(KeyedGroupedSumDiagnostic::input(
                INPUT_MISSING,
                &entity.id,
                field,
            ));
            None
        }
    }
}

fn unavailable(mut diagnostics: Vec<KeyedGroupedSumDiagnostic>) -> KeyedGroupedSumOutcome {
    diagnostics.sort();
    diagnostics.dedup();
    KeyedGroupedSumOutcome::Unavailable(diagnostics)
}

#[cfg(test)]
mod tests;
