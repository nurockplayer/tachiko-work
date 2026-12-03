use crate::{ColumnCriterion, ColumnRef, ConditionalAggregate, Document, Expression, Schema};

pub(super) fn node_references_survive_prune(
    node: &Expression,
    schema: &Schema,
    document: &Document,
) -> bool {
    match node {
        Expression::SameRowReference(field) | Expression::AnchoredSameRowReference(field) => {
            schema.fields.contains_key(field)
        }
        Expression::ColumnTotal(column)
        | Expression::ColumnAggregate { column, .. }
        | Expression::RangeAggregate { column, .. } => column_exists(document, column),
        Expression::Lookup {
            key_column,
            result_column,
            ..
        } => column_exists(document, key_column) && column_exists(document, result_column),
        Expression::ColumnConditional {
            aggregate,
            criteria,
        } => conditional_columns_exist(document, aggregate, criteria),
        _ => true,
    }
}

fn conditional_columns_exist(
    document: &Document,
    aggregate: &ConditionalAggregate,
    criteria: &[ColumnCriterion],
) -> bool {
    let aggregate_column_exists = match aggregate {
        ConditionalAggregate::Sum(column) | ConditionalAggregate::Average(column) => {
            column_exists(document, column)
        }
        ConditionalAggregate::Count => true,
    };
    aggregate_column_exists
        && criteria
            .iter()
            .all(|criterion| column_exists(document, &criterion.column))
}

fn column_exists(document: &Document, column: &ColumnRef) -> bool {
    document
        .schemas
        .get(&column.schema)
        .is_some_and(|schema| schema.fields.contains_key(&column.field))
}
