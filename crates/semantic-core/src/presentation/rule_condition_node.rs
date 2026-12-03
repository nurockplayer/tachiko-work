use crate::{Document, Expression, Schema};

use super::{
    PresentationError, RuleId, check_column, column_conditional::validate_column_conditional,
};

pub(super) fn validate_rule_condition_node(
    rule_id: &RuleId,
    schema: &Schema,
    node: &Expression,
    document: &Document,
) -> Result<(), PresentationError> {
    match node {
        Expression::Reference(_) | Expression::AnchoredReference(_) => {
            return Err(PresentationError::RuleConditionReference {
                rule: rule_id.clone(),
            });
        }
        Expression::SameRowReference(field) | Expression::AnchoredSameRowReference(field) => {
            if !schema.fields.contains_key(field) {
                return Err(PresentationError::MissingField {
                    schema: schema.id.clone(),
                    field: field.clone(),
                });
            }
        }
        Expression::ColumnTotal(column)
        | Expression::ColumnAggregate { column, .. }
        | Expression::RangeAggregate { column, .. } => {
            check_column(document, column)?;
        }
        Expression::Lookup {
            key_column,
            result_column,
            ..
        } => {
            check_column(document, key_column)?;
            check_column(document, result_column)?;
        }
        Expression::ColumnConditional {
            aggregate,
            criteria,
        } => {
            validate_column_conditional(document, aggregate, criteria)?;
        }
        _ => {}
    }
    Ok(())
}
