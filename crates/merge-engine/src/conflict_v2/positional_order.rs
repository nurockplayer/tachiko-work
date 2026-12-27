use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

use tachiko_semantic_core::{
    ColumnRef, Document, Entity, EntityId, Expression, FieldRef, RowRank, SchemaId, Value,
};

use super::{ConflictFacetV2, MergeConflictV2, MergeValueV2, entity_ids};
use crate::{ConflictKind, ConflictTarget, choose};

struct Row<'a> {
    id: &'a EntityId,
    schema: &'a SchemaId,
    rank: Option<&'a RowRank>,
}

#[derive(Default)]
struct LookupRows<'a> {
    // Each comparison prefers the opposite branch when a row facet already conflicts.
    merged: [Vec<Row<'a>>; 2],
    written: [Vec<Row<'a>>; 2],
}

type LookupRowsBySchema<'a> = BTreeMap<&'a SchemaId, LookupRows<'a>>;

impl<'a> From<&'a Entity> for Row<'a> {
    fn from(entity: &'a Entity) -> Self {
        Self {
            id: &entity.id,
            schema: &entity.schema,
            rank: entity.rank.as_ref(),
        }
    }
}

pub(super) fn add_conflicts(
    base: &Document,
    left: &Document,
    right: &Document,
    conflicts: &mut Vec<MergeConflictV2>,
) {
    let documents = [base, left, right];
    let lookup_rows = OnceCell::new();
    let mut fields = conflicting_fields(documents, 0, &lookup_rows);
    fields.extend(conflicting_fields(documents, 1, &lookup_rows));
    for (field, schema) in fields {
        let marked = documents
            .iter()
            .any(|doc| doc.retained_excel_formulas.contains_key(&field));
        let fact = |doc: &Document| {
            if marked {
                super::retained_excel::stored(doc, &schema, &field).into()
            } else {
                value_at(doc, &field)
                    .cloned()
                    .map(MergeValueV2::FieldValue)
                    .into()
            }
        };
        conflicts.push(MergeConflictV2 {
            document: base.id.clone(),
            target: ConflictTarget::StoredEntityField {
                entity: field.entity.clone(),
                schema: schema.clone(),
                field: field.field.clone(),
            },
            facet: ConflictFacetV2::StoredValue,
            kind: ConflictKind::PositionalOrderChange,
            base: fact(base),
            left: fact(left),
            right: fact(right),
        });
    }
}

fn conflicting_fields<'a>(
    documents: [&'a Document; 3],
    side: usize,
    lookup_rows: &OnceCell<LookupRowsBySchema<'a>>,
) -> BTreeSet<(FieldRef, SchemaId)> {
    let [base, left, right] = documents;
    let (order, formula) = [(right, left), (left, right)][side];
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
                || edits_reordered_lookup(expression, prior, documents, side, lookup_rows)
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
fn edits_reordered_lookup<'a>(
    expression: &Expression,
    prior: Option<&Expression>,
    documents: [&'a Document; 3],
    side: usize,
    lookup_rows: &OnceCell<LookupRowsBySchema<'a>>,
) -> bool {
    if prior == Some(expression) {
        return false;
    }
    finite_lookups(expression).any(|(column, first, last)| {
        lookup_rows
            .get_or_init(|| lookup_rows_by_schema(documents))
            .get(&column.schema)
            .is_some_and(|rows| {
                span_rows(&rows.merged[side], first, last).ne(span_rows(
                    &rows.written[side],
                    first,
                    last,
                ))
            })
    })
}

fn lookup_rows_by_schema([base, left, right]: [&Document; 3]) -> LookupRowsBySchema<'_> {
    let mut rows_by_schema = LookupRowsBySchema::new();
    for id in entity_ids(base, left, right) {
        let base = base.entities.get(id);
        let left = left.entities.get(id);
        let right = right.entities.get(id);
        for (side, (order, formula)) in [(right, left), (left, right)].into_iter().enumerate() {
            if let Some(row) = merged_row(base, order, formula) {
                rows_by_schema.entry(row.schema).or_default().merged[side].push(row);
            }
            if let Some(row) = formula.map(Row::from) {
                rows_by_schema.entry(row.schema).or_default().written[side].push(row);
            }
        }
    }
    for rows in rows_by_schema.values_mut() {
        for order in rows.merged.iter_mut().chain(&mut rows.written) {
            order.sort_unstable_by_key(|row| (row.rank.is_none(), row.rank, row.id));
        }
    }
    rows_by_schema
}

fn merged_row<'a>(
    base: Option<&'a Entity>,
    order: Option<&'a Entity>,
    formula: Option<&'a Entity>,
) -> Option<Row<'a>> {
    if let (Some(base), Some(order), Some(formula)) = (base, order, formula) {
        let (base, order, formula) = (Row::from(base), Row::from(order), Row::from(formula));
        // A divergent facet already conflicts. Keep the order branch's fact for this comparison.
        return Some(Row {
            id: order.id,
            schema: choose(&base.schema, &order.schema, &formula.schema).unwrap_or(order.schema),
            rank: choose(&base.rank, &order.rank, &formula.rank).unwrap_or(order.rank),
        });
    }
    if row_fact(order) == row_fact(base) {
        formula.map(Row::from)
    } else {
        order.map(Row::from)
    }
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

fn span_rows<'a>(rows: &'a [Row<'a>], first: u32, last: u32) -> impl Iterator<Item = &'a EntityId> {
    let first = usize::try_from(first.saturating_sub(1)).unwrap_or(usize::MAX);
    let last = usize::try_from(last).unwrap_or(usize::MAX);
    rows.iter().take(last).skip(first).map(|row| row.id)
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
