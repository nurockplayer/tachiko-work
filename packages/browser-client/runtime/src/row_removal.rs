use super::{
    BTreeSet, CollectionSpec, DesignerError, Document, EntityId, Expression, FieldRef, FieldType,
    SemanticCommand, Value,
};
use tachiko_workspace_engine::MAX_STORED_ROW;

pub(super) enum RowChange<'a> {
    Insert {
        position: u32,
        count: u32,
    },
    Delete {
        positions: Vec<u32>,
        removed: &'a BTreeSet<EntityId>,
    },
}

impl<'a> RowChange<'a> {
    pub(super) fn delete(rows: &[EntityId], removed: &'a BTreeSet<EntityId>) -> Self {
        let positions = rows
            .iter()
            .enumerate()
            .filter(|(_, entity)| removed.contains(*entity))
            .map(|(index, _)| u32::try_from(index + 1).expect("bounded table position"))
            .collect();
        Self::Delete { positions, removed }
    }

    pub(super) fn rewrite_formula(&self, expression: &mut Expression, collection: &str) -> bool {
        rewrite(expression, collection, self)
    }

    fn label(&self) -> &'static str {
        match self {
            Self::Insert { .. } => "inserted",
            Self::Delete { .. } => "removed",
        }
    }

    fn removes(&self, entity: &EntityId) -> bool {
        matches!(self, Self::Delete { removed, .. } if removed.contains(entity))
    }

    fn bounds(&self, first: u32, last: u32) -> (u32, u32) {
        match self {
            Self::Insert { position, count } => (
                first + u32::from(first >= *position) * count,
                (last + u32::from(last >= *position) * count).min(MAX_STORED_ROW),
            ),
            Self::Delete { positions, .. } => (
                first
                    - u32::try_from(positions.partition_point(|row| *row < first))
                        .expect("bounded deletion count"),
                last - u32::try_from(positions.partition_point(|row| *row <= last))
                    .expect("bounded deletion count"),
            ),
        }
    }
}

pub(super) fn rewrite_formulas(
    document: &Document,
    spec: &CollectionSpec,
    change: &RowChange<'_>,
    forward: &mut Vec<SemanticCommand>,
    inverse: &mut Vec<SemanticCommand>,
) -> Result<(), DesignerError> {
    let collection = spec.summary.id.as_str();
    let mut dependent_cells = 0;
    for (entity, field, expression) in retained_formulas(document, change) {
        if !affected(expression, collection, change) {
            continue;
        }
        let mut rewritten = expression.clone();
        let deleted = change.rewrite_formula(&mut rewritten, collection);
        if deleted && document.schemas[&entity.schema].fields[field].field_type != FieldType::Auto {
            dependent_cells += 1;
            continue;
        }
        let target = FieldRef::new(entity.id.clone(), field.clone());
        forward.push(SemanticCommand::set_field_value(
            target.clone(),
            Value::Formula(rewritten),
        ));
        inverse.push(SemanticCommand::set_field_value(
            target,
            Value::Formula(expression.clone()),
        ));
    }
    if dependent_cells > 0 {
        return Err(DesignerError::FormulaDependencyInUse {
            dependent_cells,
            subject: format!(
                "{} rows in collection '{}'",
                change.label(),
                spec.summary.display_name
            ),
        });
    }
    Ok(())
}

fn retained_formulas<'a>(
    document: &'a Document,
    change: &'a RowChange<'a>,
) -> impl Iterator<Item = (&'a super::Entity, &'a super::FieldId, &'a Expression)> {
    document
        .entities
        .values()
        .filter(|row| !change.removes(&row.id))
        .flat_map(|entity| {
            entity.fields.iter().filter_map(move |(field, value)| {
                let Value::Formula(expression) = value else {
                    return None;
                };
                Some((entity, field, expression))
            })
        })
}

fn removed_reference(expression: &Expression, change: &RowChange<'_>) -> bool {
    matches!(expression, Expression::Reference(target) | Expression::AnchoredReference(target)
        if change.removes(&target.entity))
}

fn affected(expression: &Expression, collection: &str, change: &RowChange<'_>) -> bool {
    removed_reference(expression, change)
        || match expression {
            Expression::RangeAggregate {
                column,
                first_row,
                last_row,
                ..
            }
            | Expression::Lookup {
                key_column: column,
                rows: Some((first_row, last_row)),
                ..
            } => {
                column.schema.as_str() == collection
                    && change.bounds(*first_row, *last_row) != (*first_row, *last_row)
            }
            _ => false,
        }
        || expression
            .children()
            .into_iter()
            .any(|child| affected(child, collection, change))
}

fn rewrite(expression: &mut Expression, collection: &str, change: &RowChange<'_>) -> bool {
    let deleted = match expression {
        Expression::RangeAggregate {
            column,
            first_row,
            last_row,
            ..
        }
        | Expression::Lookup {
            key_column: column,
            rows: Some((first_row, last_row)),
            ..
        } if column.schema.as_str() == collection => {
            (*first_row, *last_row) = change.bounds(*first_row, *last_row);
            *first_row > *last_row
        }
        _ => removed_reference(expression, change),
    };
    if deleted {
        *expression = Expression::DeletedReference {};
        return true;
    }
    expression
        .children_mut()
        .into_iter()
        .fold(false, |deleted, child| {
            rewrite(child, collection, change) | deleted
        })
}
