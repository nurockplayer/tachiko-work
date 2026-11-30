use std::collections::BTreeMap;

use tachiko_semantic_core::{Document, Entity, KeyedGroupedSumDefinition, Value};

use super::{
    KeyedGroupedSumDiagnostic, LOOKUP_AMBIGUOUS_KEY, LOOKUP_MISSING_KEY,
    MAX_KEYED_GROUPED_SUM_AMBIGUITY_CANDIDATES, RESULT_TOO_LARGE, text_input,
};

pub(super) struct MatchedOrder<'a> {
    pub(super) order: &'a Entity,
    pub(super) product: &'a Entity,
}

pub(super) struct MatchedOrders<'a> {
    pub(super) orders: Vec<MatchedOrder<'a>>,
    pub(super) formula_operand_required: bool,
}

pub(super) fn match_orders<'a>(
    document: &'a Document,
    definition: &KeyedGroupedSumDefinition,
) -> Result<MatchedOrders<'a>, Vec<KeyedGroupedSumDiagnostic>> {
    let products = entities_for_schema(document, &definition.products.schema);
    let orders = entities_for_schema(document, &definition.orders.schema);
    let product_index = index_products(products, &definition.products.key_field)?;

    let mut diagnostics = Vec::new();
    let mut matched = Vec::new();
    let mut formula_operand_required = false;
    for order in orders {
        let Some(lookup_key) =
            text_input(order, &definition.orders.lookup_key_field, &mut diagnostics)
        else {
            continue;
        };
        let candidates = product_index.get(lookup_key).map_or(&[][..], Vec::as_slice);
        match candidates {
            [] => diagnostics.push(KeyedGroupedSumDiagnostic::lookup(
                LOOKUP_MISSING_KEY,
                &order.id,
                lookup_key,
                Vec::new(),
            )),
            [product] => {
                formula_operand_required |= matches!(
                    order.fields.get(&definition.orders.quantity_field),
                    Some(Value::Formula(_))
                );
                formula_operand_required |= matches!(
                    product.fields.get(&definition.products.price_field),
                    Some(Value::Formula(_))
                );
                matched.push(MatchedOrder { order, product });
            }
            many => diagnostics.push(ambiguity_diagnostic(order, lookup_key, many)),
        }
    }
    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }
    Ok(MatchedOrders {
        orders: matched,
        formula_operand_required,
    })
}

fn index_products<'a>(
    products: Vec<&'a Entity>,
    key_field: &tachiko_semantic_core::FieldId,
) -> Result<BTreeMap<String, Vec<&'a Entity>>, Vec<KeyedGroupedSumDiagnostic>> {
    let mut product_index: BTreeMap<String, Vec<&Entity>> = BTreeMap::new();
    let mut diagnostics = Vec::new();

    // Complete Product membership/key universe is part of lookup meaning.
    for product in products {
        if let Some(key) = text_input(product, key_field, &mut diagnostics) {
            product_index
                .entry(key.to_owned())
                .or_default()
                .push(product);
        }
    }
    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }
    Ok(product_index)
}

fn ambiguity_diagnostic(
    order: &Entity,
    lookup_key: &str,
    candidates: &[&Entity],
) -> KeyedGroupedSumDiagnostic {
    if candidates.len() > MAX_KEYED_GROUPED_SUM_AMBIGUITY_CANDIDATES {
        return KeyedGroupedSumDiagnostic::lookup(
            RESULT_TOO_LARGE,
            &order.id,
            lookup_key,
            Vec::new(),
        );
    }
    let candidate_ids = candidates.iter().map(|entity| entity.id.clone()).collect();
    KeyedGroupedSumDiagnostic::lookup(LOOKUP_AMBIGUOUS_KEY, &order.id, lookup_key, candidate_ids)
}

fn entities_for_schema<'a>(
    document: &'a Document,
    schema: &tachiko_semantic_core::SchemaId,
) -> Vec<&'a Entity> {
    document
        .entities
        .values()
        .filter(|entity| &entity.schema == schema)
        .collect()
}
