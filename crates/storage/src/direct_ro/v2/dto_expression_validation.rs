use std::collections::BTreeMap;

use super::{
    CodecError, ColumnAggregateArgsV2, ColumnRefV2, EntityV2, ExpressionV2, SchemaV2,
    comparison_operator, invalid, validate_number,
};

pub(super) fn validate_node<'a>(
    node: &'a ExpressionV2,
    schemas: &BTreeMap<String, SchemaV2>,
    entities: &BTreeMap<String, EntityV2>,
    child_depth: usize,
    stack: &mut Vec<(&'a ExpressionV2, usize)>,
) -> Result<(), CodecError> {
    match node {
        ExpressionV2::Number(number) => validate_number(*number)?,
        ExpressionV2::Reference(reference) | ExpressionV2::AnchoredReference(reference) => {
            reference.validate(schemas, entities)?;
        }
        ExpressionV2::SameRowReference(field) | ExpressionV2::AnchoredSameRowReference(field) => {
            validate_same_row_field(field, schemas)?;
        }
        ExpressionV2::ColumnTotal(column)
        | ExpressionV2::ColumnAggregate(ColumnAggregateArgsV2 { column, .. }) => {
            validate_column(column, schemas)?;
        }
        ExpressionV2::Add(args)
        | ExpressionV2::Subtract(args)
        | ExpressionV2::Multiply(args)
        | ExpressionV2::Divide(args)
        | ExpressionV2::Minimum(args)
        | ExpressionV2::Maximum(args) => {
            stack.push((&args.right, child_depth));
            stack.push((&args.left, child_depth));
        }
        ExpressionV2::Compare(args) => {
            comparison_operator(&args.operator)?;
            stack.push((&args.right, child_depth));
            stack.push((&args.left, child_depth));
        }
        ExpressionV2::If(args) => {
            stack.push((&args.else_value, child_depth));
            stack.push((&args.then_value, child_depth));
            stack.push((&args.condition, child_depth));
        }
        ExpressionV2::IfError(args) => {
            stack.push((&args.fallback, child_depth));
            stack.push((&args.value, child_depth));
        }
        ExpressionV2::And(expressions) | ExpressionV2::Or(expressions) => {
            stack.extend(
                expressions
                    .iter()
                    .map(|expression| (expression, child_depth)),
            );
        }
        ExpressionV2::Not(expression) | ExpressionV2::Abs(expression) => {
            stack.push((expression, child_depth));
        }
        ExpressionV2::Round(args) | ExpressionV2::RoundUp(args) | ExpressionV2::RoundDown(args) => {
            validate_round_digits(args.digits)?;
            stack.push((&args.value, child_depth));
        }
        ExpressionV2::IsBlank(expression) => {
            validate_is_blank_operand(expression)?;
            stack.push((expression, child_depth));
        }
    }
    Ok(())
}

fn validate_same_row_field(
    field: &str,
    schemas: &BTreeMap<String, SchemaV2>,
) -> Result<(), CodecError> {
    if !schemas
        .values()
        .any(|schema| schema.fields.contains_key(field))
    {
        return invalid(format!(
            "same-row formula field '{field}' does not exist in any schema"
        ));
    }
    Ok(())
}

fn validate_column(
    column: &ColumnRefV2,
    schemas: &BTreeMap<String, SchemaV2>,
) -> Result<(), CodecError> {
    let Some(schema) = schemas.get(&column.schema) else {
        return invalid(format!(
            "formula column schema '{}' does not exist",
            column.schema
        ));
    };
    if !schema.fields.contains_key(&column.field) {
        return invalid(format!(
            "formula column field '{}' does not exist in schema '{}'",
            column.field, column.schema
        ));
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

fn validate_is_blank_operand(expression: &ExpressionV2) -> Result<(), CodecError> {
    if !matches!(
        expression,
        ExpressionV2::Reference(_)
            | ExpressionV2::SameRowReference(_)
            | ExpressionV2::AnchoredReference(_)
            | ExpressionV2::AnchoredSameRowReference(_)
    ) {
        return invalid("ISBLANK requires a field reference".to_owned());
    }
    Ok(())
}
