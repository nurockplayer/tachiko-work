use tachiko_semantic_core::Expression;

use super::{CodecError, invalid};

const UNSUPPORTED_FORMULA: &str =
    "lookups, deleted references and conditional aggregates are not representable in direct .ro/v2";

pub(super) fn push_children<'a>(
    node: &'a Expression,
    child_depth: usize,
    stack: &mut Vec<(&'a Expression, usize)>,
) -> Result<(), CodecError> {
    match node {
        Expression::Add { left, right }
        | Expression::Subtract { left, right }
        | Expression::Multiply { left, right }
        | Expression::Divide { left, right }
        | Expression::Minimum { left, right }
        | Expression::Maximum { left, right }
        | Expression::Compare { left, right, .. }
        | Expression::IfError {
            value: left,
            fallback: right,
        } => {
            stack.extend([(right.as_ref(), child_depth), (left.as_ref(), child_depth)]);
        }
        Expression::If {
            condition,
            then_value,
            else_value,
        } => {
            let children = [else_value, then_value, condition];
            stack.extend(children.map(|child| (child.as_ref(), child_depth)));
        }
        Expression::And(expressions) | Expression::Or(expressions) => {
            stack.extend(
                expressions
                    .iter()
                    .map(|expression| (expression, child_depth)),
            );
        }
        Expression::Not(expression) | Expression::Abs(expression) => {
            stack.push((expression, child_depth));
        }
        Expression::Round { value, digits }
        | Expression::RoundUp { value, digits }
        | Expression::RoundDown { value, digits } => {
            validate_round_digits(*digits)?;
            stack.push((value, child_depth));
        }
        Expression::IsBlank(expression) => {
            validate_is_blank_operand(expression)?;
            stack.push((expression, child_depth));
        }
        Expression::DatePart { .. } | Expression::Weekday { .. } | Expression::Days { .. } => {
            return invalid("date functions are not representable in direct .ro/v2".to_owned());
        }
        Expression::Lookup { .. }
        | Expression::ColumnConditional { .. }
        | Expression::DeletedReference {} => return invalid(UNSUPPORTED_FORMULA.to_owned()),
        Expression::Number(_)
        | Expression::Reference(_)
        | Expression::SameRowReference(_)
        | Expression::AnchoredReference(_)
        | Expression::AnchoredSameRowReference(_)
        | Expression::ColumnTotal(_)
        | Expression::ColumnAggregate { .. } => {}
    }
    Ok(())
}

fn validate_round_digits(digits: u8) -> Result<(), CodecError> {
    if digits > 10 {
        return invalid(format!(
            "ROUND digits must be between 0 and 10, found {digits}"
        ));
    }
    Ok(())
}

fn validate_is_blank_operand(expression: &Expression) -> Result<(), CodecError> {
    if !matches!(
        expression,
        Expression::Reference(_)
            | Expression::SameRowReference(_)
            | Expression::AnchoredReference(_)
            | Expression::AnchoredSameRowReference(_)
    ) {
        return invalid("ISBLANK requires a field reference".to_owned());
    }
    Ok(())
}
