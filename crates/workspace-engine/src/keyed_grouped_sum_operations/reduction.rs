use std::collections::BTreeMap;

use tachiko_formula_engine::Calculation;
use tachiko_semantic_core::{Entity, FieldId, FieldRef, KeyedGroupedSumDefinition, Number, Value};

use super::matching::MatchedOrder;
use super::{
    FORMULA_UNAVAILABLE, INPUT_MISSING, INPUT_WRONG_KIND, KeyedGroupedSumDiagnostic,
    KeyedGroupedSumGroup, KeyedGroupedSumOutcome, MAX_KEYED_GROUPED_SUM_GROUPS, NUMBER_NON_FINITE,
    RESULT_TOO_LARGE, text_input,
};

pub(super) fn collect_contributions(
    definition: &KeyedGroupedSumDefinition,
    calculation: Option<&Calculation>,
    matched: Vec<MatchedOrder<'_>>,
) -> Result<BTreeMap<String, Vec<Number>>, Vec<KeyedGroupedSumDiagnostic>> {
    let mut diagnostics = Vec::new();
    let mut contributions: BTreeMap<String, Vec<Number>> = BTreeMap::new();
    for MatchedOrder { order, product } in matched {
        let Some(category) = text_input(
            product,
            &definition.products.category_field,
            &mut diagnostics,
        ) else {
            continue;
        };
        let Some(quantity) = number_input(
            calculation,
            order,
            &definition.orders.quantity_field,
            &mut diagnostics,
        ) else {
            continue;
        };
        let Some(price) = number_input(
            calculation,
            product,
            &definition.products.price_field,
            &mut diagnostics,
        ) else {
            continue;
        };
        let Ok(amount) = Number::new(price.get() * quantity.get()) else {
            diagnostics.push(KeyedGroupedSumDiagnostic::input(
                NUMBER_NON_FINITE,
                &order.id,
                &definition.orders.quantity_field,
            ));
            continue;
        };
        contributions
            .entry(category.to_owned())
            .or_default()
            .push(amount);
    }
    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }
    Ok(contributions)
}

pub(super) fn reduce_groups(
    contributions: BTreeMap<String, Vec<Number>>,
) -> KeyedGroupedSumOutcome {
    if contributions.len() > MAX_KEYED_GROUPED_SUM_GROUPS {
        return KeyedGroupedSumOutcome::Unavailable(vec![KeyedGroupedSumDiagnostic::definition(
            RESULT_TOO_LARGE,
        )]);
    }

    let mut groups = Vec::with_capacity(contributions.len());
    for (category, values) in contributions {
        let Some(sum) = sum_group(values) else {
            return KeyedGroupedSumOutcome::Unavailable(vec![
                KeyedGroupedSumDiagnostic::definition(NUMBER_NON_FINITE),
            ]);
        };
        groups.push(KeyedGroupedSumGroup {
            category,
            value: sum,
        });
    }
    KeyedGroupedSumOutcome::Complete(groups)
}

fn sum_group(mut values: Vec<Number>) -> Option<Number> {
    values.sort_unstable();
    let mut sum = Number::default();
    for value in values {
        sum = Number::new(sum.get() + value.get()).ok()?;
    }
    Some(sum)
}

fn number_input(
    calculation: Option<&Calculation>,
    entity: &Entity,
    field: &FieldId,
    diagnostics: &mut Vec<KeyedGroupedSumDiagnostic>,
) -> Option<Number> {
    match entity.fields.get(field) {
        Some(Value::Number(value)) => Some(*value),
        Some(Value::Formula(_)) => {
            let target = FieldRef::new(entity.id.clone(), field.clone());
            if let Some(value) = calculation.and_then(|state| state.value(&target)) {
                Some(value)
            } else {
                diagnostics.push(KeyedGroupedSumDiagnostic::input(
                    FORMULA_UNAVAILABLE,
                    &entity.id,
                    field,
                ));
                None
            }
        }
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
