use std::collections::BTreeSet;
use tachiko_semantic_core::{ColumnRef, Document, Expression, FieldRef, SchemaId, Value};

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
            if changes_range_in(expression, value_at(base, &target), &changed) {
                fields.insert((target, row.schema.clone()));
            }
        }
    }
    fields
}

fn changes_range_in(
    expression: &Expression,
    prior: Option<&Value>,
    changed: &BTreeSet<&SchemaId>,
) -> bool {
    let prior = match prior {
        Some(Value::Formula(expression)) => positional_uses(expression),
        _ => Vec::new(),
    };
    positional_uses(expression)
        .into_iter()
        .any(|usage| changed.contains(usage.0) && !prior.contains(&usage))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Argument<'a> {
    Operand(usize),
    Criterion(usize, &'a ColumnRef),
}

type PositionalUse<'a> = (&'a SchemaId, &'a Expression, Option<Vec<Argument<'a>>>);

fn positional_uses(expression: &Expression) -> Vec<PositionalUse<'_>> {
    let mut uses = Vec::new();
    let mut pending = vec![(expression, Vec::new())];
    while let Some((node, path)) = pending.pop() {
        if let Some(operand) = arithmetic_operand(node) {
            pending.push((operand, path));
            continue;
        }
        pending.extend(arguments(node).into_iter().map(|(argument, child)| {
            let mut child_path = path.clone();
            child_path.push(argument);
            (child, child_path)
        }));
        match node {
            Expression::RangeAggregate { column, .. } => uses.push((&column.schema, node, None)),
            Expression::Lookup {
                key_column: column,
                rows: Some(_),
                ..
            } => uses.push((&column.schema, node, Some(path))),
            _ => {}
        }
    }
    uses
}

fn arithmetic_operand(node: &Expression) -> Option<&Expression> {
    // An arithmetic wrapper with a literal has only one operand that can contain lookups.
    match node {
        Expression::Add { left, right }
        | Expression::Subtract { left, right }
        | Expression::Multiply { left, right }
        | Expression::Divide { left, right } => match (left.as_ref(), right.as_ref()) {
            (Expression::Number(_), operand) | (operand, Expression::Number(_)) => Some(operand),
            _ => None,
        },
        _ => None,
    }
}

fn arguments(node: &Expression) -> Vec<(Argument<'_>, &Expression)> {
    if let Expression::ColumnConditional { criteria, .. } = node {
        return criteria
            .iter()
            .enumerate()
            .filter_map(|(index, criterion)| {
                criterion
                    .value
                    .as_deref()
                    .map(|value| (Argument::Criterion(index, &criterion.column), value))
            })
            .collect();
    }
    node.children()
        .into_iter()
        .enumerate()
        .map(|(index, child)| (Argument::Operand(index), child))
        .collect()
}

fn changed_row_facts<'a>(
    base: &'a Document,
    edited: &'a Document,
    formula: &'a Document,
) -> BTreeSet<&'a SchemaId> {
    let membership = |row: &'a tachiko_semantic_core::Entity| (&row.schema, row.rank.as_ref());
    let changed = |row: &'a tachiko_semantic_core::Entity| {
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

fn value_at<'a>(document: &'a Document, field: &FieldRef) -> Option<&'a Value> {
    document
        .entities
        .get(&field.entity)?
        .fields
        .get(&field.field)
}
