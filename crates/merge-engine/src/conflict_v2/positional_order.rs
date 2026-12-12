use std::collections::BTreeSet;
use tachiko_semantic_core::{
    ColumnRef, Document, Entity, EntityId, Expression, FieldRef, RowRank, SchemaId, Value,
    compare_row_order,
};

use super::{ConflictFacetV2, MergeConflictV2, MergeValueV2};
use crate::{ConflictKind, ConflictTarget};

pub(super) fn add_conflicts(
    base: &Document,
    left: &Document,
    right: &Document,
    conflicts: &mut Vec<MergeConflictV2>,
) {
    let mut fields = conflicting_fields(base, left, right);
    fields.extend(conflicting_fields(base, right, left));
    for (field, schema) in fields {
        let fact = |value: Option<&Value>| value.cloned().map(MergeValueV2::FieldValue).into();
        conflicts.push(MergeConflictV2 {
            document: base.id.clone(),
            target: ConflictTarget::StoredEntityField {
                entity: field.entity.clone(),
                schema,
                field: field.field.clone(),
            },
            facet: ConflictFacetV2::StoredValue,
            kind: ConflictKind::PositionalOrderChange,
            base: fact(value_at(base, &field)),
            left: fact(value_at(left, &field)),
            right: fact(value_at(right, &field)),
        });
    }
}

fn conflicting_fields(
    base: &Document,
    order: &Document,
    formula: &Document,
) -> BTreeSet<(FieldRef, SchemaId)> {
    let changed = changed_row_facts(base, order, formula);
    let mut fields = BTreeSet::new();
    for row in formula.entities.values() {
        for (field, value) in &row.fields {
            let Value::Formula(expression) = value else {
                continue;
            };
            let target = FieldRef::new(row.id.clone(), field.clone());
            let prior = formula_at(base, &target);
            if adds_range_aggregate(expression, prior, &changed)
                || edits_reordered_lookup(expression, prior, [base, order, formula])
            {
                fields.insert((target, row.schema.clone()));
            }
        }
    }
    fields
}

fn adds_range_aggregate(
    expression: &Expression,
    prior: Option<&Expression>,
    changed: &BTreeSet<&SchemaId>,
) -> bool {
    let mut prior = prior.map(range_aggregates).unwrap_or_default();
    range_aggregates(expression)
        .into_iter()
        .filter(|usage| changed.contains(usage.0))
        .any(|usage| {
            let Some(index) = prior.iter().position(|previous| *previous == usage) else {
                return true;
            };
            prior.swap_remove(index);
            false
        })
}

fn range_aggregates(expression: &Expression) -> Vec<(&SchemaId, &Expression)> {
    nodes(expression)
        .filter_map(|node| match node {
            Expression::RangeAggregate { column, .. } => Some((&column.schema, node)),
            _ => None,
        })
        .collect()
}

/// An edited formula reads a finite lookup span whose rows the other branch reordered.
///
/// Lookup identity across a formula edit is not tracked: any edit to a formula that reads a
/// finite span conflicts with a concurrent order change inside that span, so a merge never
/// combines the edit with rows the edit was not written against.
fn edits_reordered_lookup(
    expression: &Expression,
    prior: Option<&Expression>,
    [base, order, formula]: [&Document; 3],
) -> bool {
    if prior == Some(expression) || finite_lookups(expression).next().is_none() {
        return false;
    }
    let merged = merged_rows(base, order, formula);
    let written = formula.entities.values().collect::<Vec<_>>();
    finite_lookups(expression).any(|(column, first, last)| {
        span_rows(&merged, column, first, last) != span_rows(&written, column, first, last)
    })
}

/// Rows with the membership and rank the merge keeps: the order branch's where it changed
/// them, the formula branch's otherwise.
fn merged_rows<'a>(
    base: &'a Document,
    order: &'a Document,
    formula: &'a Document,
) -> Vec<&'a Entity> {
    let ids = base
        .entities
        .keys()
        .chain(order.entities.keys())
        .chain(formula.entities.keys())
        .collect::<BTreeSet<_>>();
    ids.into_iter()
        .filter_map(|id| {
            let ordered = order.entities.get(id);
            if row_fact(ordered) == row_fact(base.entities.get(id)) {
                formula.entities.get(id)
            } else {
                ordered
            }
        })
        .collect()
}

fn finite_lookups(expression: &Expression) -> impl Iterator<Item = (&ColumnRef, u32, u32)> {
    nodes(expression).filter_map(|node| match node {
        Expression::Lookup {
            key_column,
            rows: Some((first, last)),
            ..
        } => Some((key_column, *first, *last)),
        _ => None,
    })
}

fn row_fact(row: Option<&Entity>) -> Option<(&SchemaId, Option<&RowRank>)> {
    row.map(|row| (&row.schema, row.rank.as_ref()))
}

fn span_rows<'a>(
    rows: &[&'a Entity],
    column: &ColumnRef,
    first: u32,
    last: u32,
) -> Vec<&'a EntityId> {
    let mut rows = rows
        .iter()
        .copied()
        .filter(|row| row.schema == column.schema)
        .collect::<Vec<_>>();
    rows.sort_unstable_by(|left, right| compare_row_order(left, right));
    let first = usize::try_from(first.saturating_sub(1)).unwrap_or(usize::MAX);
    let last = usize::try_from(last).unwrap_or(usize::MAX);
    rows.into_iter()
        .take(last)
        .skip(first)
        .map(|row| &row.id)
        .collect()
}

fn nodes(expression: &Expression) -> impl Iterator<Item = &Expression> {
    let mut pending = vec![expression];
    std::iter::from_fn(move || {
        let node = pending.pop()?;
        pending.extend(node.children());
        Some(node)
    })
}

fn changed_row_facts<'a>(
    base: &'a Document,
    edited: &'a Document,
    formula: &'a Document,
) -> BTreeSet<&'a SchemaId> {
    let membership = |row: &'a Entity| (&row.schema, row.rank.as_ref());
    let changed = |row: &'a Entity| {
        let fact = |document: &'a Document| document.entities.get(&row.id).map(membership);
        let after = fact(edited);
        (after != fact(base) && after != fact(formula)).then_some(&row.schema)
    };
    base.entities
        .values()
        .chain(edited.entities.values())
        .filter_map(changed)
        .collect()
}

fn formula_at<'a>(document: &'a Document, field: &FieldRef) -> Option<&'a Expression> {
    match value_at(document, field) {
        Some(Value::Formula(expression)) => Some(expression),
        _ => None,
    }
}

fn value_at<'a>(document: &'a Document, field: &FieldRef) -> Option<&'a Value> {
    document
        .entities
        .get(&field.entity)?
        .fields
        .get(&field.field)
}
