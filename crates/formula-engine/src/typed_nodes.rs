use tachiko_semantic_core::FormulaExpressionType;

use super::{
    AddressIndex, BTreeMap, ColumnAddress, ColumnRef, Document, Expression, FieldAddress, FieldRef,
    FieldType, FormulaBindError, UnboundExpression, Value, bind_criterion_value,
    bind_date_reference, parser, render_bound, render_bound_function,
};

pub(super) fn bind_comparison_operands(
    document: &Document,
    index: &AddressIndex,
    owner: &FieldRef,
    left: &UnboundExpression,
    right: &UnboundExpression,
) -> Result<[Box<Expression>; 2], FormulaBindError> {
    Ok([
        Box::new(bind_criterion_value(document, index, owner, left)?),
        Box::new(bind_criterion_value(document, index, owner, right)?),
    ])
}

pub(super) fn formula_type_is_valid(
    document: &Document,
    owner: &FieldRef,
    expression: &Expression,
) -> bool {
    use FormulaExpressionType::{Any, Date, Number, Text};
    let field = super::field_type(document, owner);
    let inferred =
        expression.expression_type_with_references(field == Some(&FieldType::Auto), &|node| {
            let (entity, field) = match node {
                Expression::Reference(reference) | Expression::AnchoredReference(reference) => {
                    (&reference.entity, &reference.field)
                }
                Expression::SameRowReference(field)
                | Expression::AnchoredSameRowReference(field) => (&owner.entity, field),
                _ => unreachable!("scalar reference node"),
            };
            reference_type(document, entity, field)
        });
    match (field, inferred) {
        (Some(FieldType::Auto), inferred) => inferred.is_some(),
        (Some(FieldType::Text), inferred) => matches!(inferred, Some(Text | Any)),
        (Some(FieldType::Date), inferred) => matches!(inferred, Some(Date | Any)),
        // Date offsets already bound in Number columns. The calculated result
        // still has to satisfy the column when the formula is evaluated.
        (_, Some(Date)) => matches!(
            expression,
            Expression::Add { .. } | Expression::Subtract { .. }
        ),
        (_, inferred) => matches!(inferred, Some(Number | Any)),
    }
}

pub(super) fn has_type_mismatch(
    document: &Document,
    owner: &FieldRef,
    expression: &Expression,
) -> bool {
    !formula_type_is_valid(document, owner, expression)
        && !expression
            .reference_uses(owner)
            .into_iter()
            .any(|(reference, numeric)| {
                // Keep the target-specific error for legacy numeric reference positions.
                numeric
                    && super::structural_reference_failure(document, &reference, numeric)
                        == Some(super::ReferenceFailure::NonNumeric)
            })
}

fn reference_type(
    document: &Document,
    entity: &tachiko_semantic_core::EntityId,
    field: &tachiko_semantic_core::FieldId,
) -> FormulaExpressionType {
    use FormulaExpressionType::{Any, Boolean, Date, Number, Text};
    let Some(entity) = document.entities.get(entity) else {
        return Any;
    };
    match document
        .schemas
        .get(&entity.schema)
        .and_then(|schema| schema.fields.get(field))
    {
        Some(definition) => match definition.field_type {
            FieldType::Number => Number,
            FieldType::Text => Text,
            FieldType::Date => Date,
            FieldType::Boolean => Boolean,
            FieldType::Reference { .. } => Any,
            FieldType::Auto => scalar_value_type(entity.fields.get(field)),
        },
        None => Any,
    }
}

fn scalar_value_type(value: Option<&Value>) -> FormulaExpressionType {
    use FormulaExpressionType::{Any, Boolean, Date, Number, Text};
    match value {
        Some(Value::Number(_)) => Number,
        Some(Value::Text(_)) => Text,
        Some(Value::Date(_)) => Date,
        Some(Value::Boolean(_)) => Boolean,
        _ => Any,
    }
}

pub(super) fn bind(
    document: &Document,
    index: &AddressIndex,
    owner: &FieldRef,
    expression: &UnboundExpression,
) -> Result<Expression, FormulaBindError> {
    Ok(match expression {
        UnboundExpression::IsBlank(reference) => Expression::IsBlank(Box::new(
            super::bind_blank_reference(document, index, owner, reference)?,
        )),
        UnboundExpression::RangeAggregate {
            function,
            column,
            first_row,
            last_row,
        } => super::range_aggregate::bind(
            document,
            index,
            *function,
            column,
            (*first_row, *last_row),
        )?,
        UnboundExpression::TextLiteral(text) => Expression::TextLiteral(text.clone()),
        UnboundExpression::TextFormat { value, format } => Expression::TextFormat {
            value: Box::new(bind_criterion_value(document, index, owner, value)?),
            format: format.clone(),
        },
        UnboundExpression::DateConstructor(arguments) => {
            let [year, month, day] = arguments.as_ref();
            Expression::DateConstructor(Box::new([
                bind_criterion_value(document, index, owner, year)?,
                bind_criterion_value(document, index, owner, month)?,
                bind_criterion_value(document, index, owner, day)?,
            ]))
        }
        UnboundExpression::DatePart { part, operand } => Expression::DatePart {
            part: *part,
            operand: Box::new(bind_date_reference(
                document,
                index,
                owner,
                operand,
                &part.as_str().to_ascii_uppercase(),
            )?),
        },
        UnboundExpression::Weekday {
            operand,
            return_type,
        } => {
            let return_type = weekday_return_type(return_type.as_deref())?;
            Expression::Weekday {
                operand: Box::new(bind_date_reference(
                    document, index, owner, operand, "WEEKDAY",
                )?),
                return_type,
            }
        }
        UnboundExpression::Days { end, start } => Expression::Days {
            end: Box::new(bind_date_reference(document, index, owner, end, "DAYS")?),
            start: Box::new(bind_date_reference(document, index, owner, start, "DAYS")?),
        },
        _ => unreachable!("typed formula node"),
    })
}
pub(super) fn render(
    expression: &Expression,
    owner: &FieldRef,
    addresses: &BTreeMap<FieldRef, FieldAddress>,
    columns: &BTreeMap<ColumnRef, ColumnAddress>,
) -> String {
    match expression {
        Expression::IsBlank(value) => format!(
            "ISBLANK({})",
            render_bound(value, owner, addresses, columns)
        ),
        Expression::DatePart { part, operand } => format!(
            "{}({})",
            part.as_str().to_ascii_uppercase(),
            render_bound(operand, owner, addresses, columns)
        ),
        Expression::Weekday {
            operand,
            return_type,
        } => {
            let operand = render_bound(operand, owner, addresses, columns);
            if *return_type == 1 {
                format!("WEEKDAY({operand})")
            } else {
                format!("WEEKDAY({operand}, {return_type})")
            }
        }
        Expression::RangeAggregate {
            function,
            column,
            first_row,
            last_row,
        } => {
            format!(
                "[{}:{}:{first_row}:{last_row}]",
                columns[column],
                function.suffix()
            )
        }
        Expression::TextLiteral(text) => parser::format_string_literal(text),
        Expression::TextFormat { value, format } => format!(
            "TEXT({}, {})",
            render_bound(value, owner, addresses, columns),
            parser::format_string_literal(format),
        ),
        Expression::DateConstructor(arguments) => {
            render_bound_function("DATE", arguments.as_ref(), owner, addresses, columns)
        }
        Expression::Days { end, start } => format!(
            "DAYS({}, {})",
            render_bound(end, owner, addresses, columns),
            render_bound(start, owner, addresses, columns)
        ),
        _ => unreachable!("typed formula node"),
    }
}

fn weekday_return_type(return_type: Option<&UnboundExpression>) -> Result<u8, FormulaBindError> {
    match return_type {
        None => Ok(1),
        Some(UnboundExpression::Number(n)) if matches!(n.get(), 1.0) => Ok(1),
        Some(UnboundExpression::Number(n)) if matches!(n.get(), 2.0) => Ok(2),
        Some(UnboundExpression::Number(n)) if matches!(n.get(), 3.0) => Ok(3),
        _ => Err(FormulaBindError::TypeMismatch {
            message: "WEEKDAY return_type must be 1, 2 or 3".into(),
        }),
    }
}

pub(super) fn owner_reference_failures(
    document: &Document,
    field: &FieldRef,
    value: &Value,
) -> super::BTreeMap<FieldRef, super::ReferenceFailure> {
    let text_formula = matches!(
        (value, super::field_type(document, field)),
        (Value::Formula(_), Some(FieldType::Text))
    );
    super::reference_failure(document, field, !text_formula)
        .map(|failure| (field.clone(), failure))
        .into_iter()
        .collect()
}
