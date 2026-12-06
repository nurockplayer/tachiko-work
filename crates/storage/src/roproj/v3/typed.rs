use super::{
    DatePartArgumentsV3, DaysArgumentsV3, Expression, ExpressionV3, FormatError, NumberV3,
    TextFormatArguments, WeekdayArgumentsV3, compact_member_number, compact_member_prefix,
    compact_member_string, invalid_representation, require_semantic_operand, require_wire_operand,
    write_expression,
};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RangeAggregateArgs {
    function: tachiko_semantic_core::RangeAggregateFunction,
    schema: String,
    field: String,
    first_row: u32,
    last_row: u32,
}

impl RangeAggregateArgs {
    fn validate(&self) -> Result<(), FormatError> {
        super::require_id("formula schema id", &self.schema)?;
        super::require_id("formula field id", &self.field)?;
        if !tachiko_semantic_core::valid_row_span(self.first_row, self.last_row) {
            return invalid_representation(
                "range aggregate has invalid stored row bounds".to_owned(),
            );
        }
        Ok(())
    }

    fn write(&self, output: &mut String) -> Result<(), FormatError> {
        compact_member_string(output, "op", "range_aggregate", true)?;
        compact_member_prefix(output, "args")?;
        output.push('{');
        compact_member_string(output, "function", self.function.suffix(), true)?;
        compact_member_string(output, "schema", &self.schema, true)?;
        compact_member_string(output, "field", &self.field, true)?;
        super::compact_member_literal(output, "first_row", &self.first_row.to_string(), true)?;
        super::compact_member_literal(output, "last_row", &self.last_row.to_string(), false)?;
        output.push('}');
        Ok(())
    }
}

impl ExpressionV3 {
    pub(super) fn typed_from_semantic(expression: &Expression) -> Self {
        match expression {
            Expression::IsBlank(value) => Self::IsBlank(Box::new(Self::from_semantic(value))),
            Expression::DatePart { part, operand } => Self::DatePart(DatePartArgumentsV3 {
                part: *part,
                operand: Box::new(Self::from_semantic(operand)),
            }),
            Expression::Weekday {
                operand,
                return_type,
            } => Self::Weekday(WeekdayArgumentsV3 {
                operand: Box::new(Self::from_semantic(operand)),
                return_type: *return_type,
            }),
            Expression::Days { end, start } => Self::Days(DaysArgumentsV3 {
                end: Box::new(Self::from_semantic(end)),
                start: Box::new(Self::from_semantic(start)),
            }),
            Expression::RangeAggregate {
                function,
                column,
                first_row,
                last_row,
            } => Self::RangeAggregate(RangeAggregateArgs {
                function: *function,
                schema: column.schema.as_str().to_owned(),
                field: column.field.as_str().to_owned(),
                first_row: *first_row,
                last_row: *last_row,
            }),
            Expression::TextLiteral(text) => Self::TextLiteral(text.clone()),
            Expression::TextFormat { value, format } => Self::TextFormat(TextFormatArguments {
                value: Box::new(Self::from_semantic(value)),
                format: format.clone(),
            }),
            Expression::DateConstructor(args) => {
                Self::DateConstructor(Box::new(args.each_ref().map(Self::from_semantic)))
            }
            _ => unreachable!("typed formula node"),
        }
    }

    pub(super) fn typed_into_semantic(self) -> Result<Expression, FormatError> {
        Ok(match self {
            Self::DatePart(args) => Expression::DatePart {
                part: args.part,
                operand: Box::new(args.operand.into_semantic()?),
            },
            Self::Weekday(args) => Expression::Weekday {
                operand: Box::new(args.operand.into_semantic()?),
                return_type: args.return_type,
            },
            Self::Days(args) => Expression::Days {
                end: Box::new(args.end.into_semantic()?),
                start: Box::new(args.start.into_semantic()?),
            },
            Self::RangeAggregate(args) => Expression::RangeAggregate {
                function: args.function,
                column: super::ColumnRef::new(args.schema, args.field),
                first_row: args.first_row,
                last_row: args.last_row,
            },
            Self::TextLiteral(text) => Expression::TextLiteral(text),
            Self::TextFormat(args) => Expression::TextFormat {
                value: Box::new(args.value.into_semantic()?),
                format: args.format,
            },
            Self::DateConstructor(args) => {
                let [year, month, day] = *args;
                Expression::DateConstructor(Box::new([
                    year.into_semantic()?,
                    month.into_semantic()?,
                    day.into_semantic()?,
                ]))
            }
            _ => unreachable!("typed formula node"),
        })
    }

    pub(super) fn push_typed_children<'a>(
        &'a self,
        depth: usize,
        stack: &mut Vec<(&'a Self, usize)>,
    ) -> Result<(), FormatError> {
        match self {
            Self::TextFormat(args) => stack.push((&args.value, depth + 1)),
            Self::RangeAggregate(args) => args.validate()?,
            Self::DateConstructor(args) => {
                stack.extend(args.iter().map(|expression| (expression, depth + 1)));
            }
            Self::DatePart(args) => {
                require_wire_operand(&args.operand, "date function")?;
                stack.push((&args.operand, depth + 1));
            }
            Self::Weekday(args) => {
                require_wire_operand(&args.operand, "date function")?;
                if !(1..=3).contains(&args.return_type) {
                    return invalid_representation("invalid WEEKDAY return_type".to_owned());
                }
                stack.push((&args.operand, depth + 1));
            }
            Self::Days(args) => {
                require_wire_operand(&args.end, "date function")?;
                require_wire_operand(&args.start, "date function")?;
                stack.push((&args.start, depth + 1));
                stack.push((&args.end, depth + 1));
            }
            _ => unreachable!("typed formula node"),
        }
        Ok(())
    }
}

pub(super) fn write_typed(
    output: &mut String,
    expression: &ExpressionV3,
) -> Result<(), FormatError> {
    match expression {
        ExpressionV3::DatePart(args) => {
            compact_member_string(output, "op", "date_part", true)?;
            compact_member_prefix(output, "args")?;
            output.push('{');
            compact_member_string(output, "part", args.part.as_str(), true)?;
            compact_member_prefix(output, "operand")?;
            write_expression(output, &args.operand)?;
            output.push('}');
        }
        ExpressionV3::Weekday(args) => {
            compact_member_string(output, "op", "weekday", true)?;
            compact_member_prefix(output, "args")?;
            output.push('{');
            compact_member_prefix(output, "operand")?;
            write_expression(output, &args.operand)?;
            output.push(',');
            compact_member_number(
                output,
                "return_type",
                NumberV3(f64::from(args.return_type)),
                false,
            )?;
            output.push('}');
        }
        ExpressionV3::Days(args) => {
            compact_member_string(output, "op", "days", true)?;
            compact_member_prefix(output, "args")?;
            output.push('{');
            compact_member_prefix(output, "end")?;
            write_expression(output, &args.end)?;
            output.push(',');
            compact_member_prefix(output, "start")?;
            write_expression(output, &args.start)?;
            output.push('}');
        }
        ExpressionV3::RangeAggregate(args) => args.write(output)?,
        ExpressionV3::TextLiteral(text) => {
            compact_member_string(output, "op", "text_literal", true)?;
            compact_member_string(output, "args", text, false)?;
        }
        ExpressionV3::TextFormat(args) => {
            compact_member_string(output, "op", "text_format", true)?;
            compact_member_prefix(output, "args")?;
            output.push('{');
            compact_member_prefix(output, "value")?;
            write_expression(output, &args.value)?;
            output.push(',');
            compact_member_string(output, "format", &args.format, false)?;
            output.push('}');
        }
        ExpressionV3::DateConstructor(args) => write_date_constructor(output, args)?,
        _ => unreachable!("typed formula node"),
    }
    Ok(())
}

fn write_date_constructor(
    output: &mut String,
    args: &[ExpressionV3; 3],
) -> Result<(), FormatError> {
    compact_member_string(output, "op", "date_constructor", true)?;
    compact_member_prefix(output, "args")?;
    output.push('[');
    for (index, argument) in args.iter().enumerate() {
        if index != 0 {
            output.push(',');
        }
        write_expression(output, argument)?;
    }
    output.push(']');
    Ok(())
}

pub(super) fn validate_semantic_operands(node: &Expression) -> Result<(), FormatError> {
    match node {
        Expression::Round { digits, .. }
        | Expression::RoundUp { digits, .. }
        | Expression::RoundDown { digits, .. }
            if *digits > 10 =>
        {
            return invalid_representation(format!(
                "ROUND digits must be between 0 and 10, found {digits}"
            ));
        }
        Expression::DatePart { operand, .. } | Expression::Weekday { operand, .. } => {
            require_semantic_operand(operand, "date function")?;
            if matches!(node, Expression::Weekday { return_type, .. } if !(1..=3).contains(return_type))
            {
                return invalid_representation("invalid WEEKDAY return_type".to_owned());
            }
        }
        Expression::Days { end, start } => {
            require_semantic_operand(end, "date function")?;
            require_semantic_operand(start, "date function")?;
        }
        Expression::IsBlank(expression) => require_semantic_operand(expression, "ISBLANK")?,
        _ => {}
    }
    Ok(())
}

pub(super) fn optional_lookup_rows<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<(u32, u32)>, D::Error> {
    <(u32, u32) as serde::Deserialize>::deserialize(deserializer).map(Some)
}

impl super::LookupArgumentsV3 {
    pub(super) fn from_semantic(expression: &Expression) -> Self {
        let Expression::Lookup {
            key,
            key_column,
            result_column,
            if_missing,
            rows,
        } = expression
        else {
            unreachable!("lookup encoding requires a LOOKUP expression")
        };
        Self {
            key: Box::new(ExpressionV3::from_semantic(key)),
            key_column: super::wire_column(key_column),
            result_column: super::wire_column(result_column),
            rows: *rows,
            if_missing: if_missing
                .as_deref()
                .map(|value| Box::new(ExpressionV3::from_semantic(value))),
        }
    }

    pub(super) fn push_children<'a>(
        &'a self,
        depth: usize,
        stack: &mut Vec<(&'a ExpressionV3, usize)>,
    ) -> Result<(), FormatError> {
        for column in [&self.key_column, &self.result_column] {
            super::require_formula_column_ids(column)?;
        }
        if self
            .rows
            .is_some_and(|(first, last)| !tachiko_semantic_core::valid_row_span(first, last))
        {
            return invalid_representation("lookup has invalid stored row bounds".to_owned());
        }
        stack.push((&self.key, depth + 1));
        if let Some(value) = &self.if_missing {
            stack.push((value, depth + 1));
        }
        Ok(())
    }

    pub(super) fn write(&self, output: &mut String) -> Result<(), FormatError> {
        compact_member_string(output, "op", "lookup", true)?;
        compact_member_prefix(output, "args")?;
        output.push('{');
        compact_member_prefix(output, "key")?;
        write_expression(output, &self.key)?;
        for (name, column) in [
            ("key_column", &self.key_column),
            ("result_column", &self.result_column),
        ] {
            output.push(',');
            compact_member_prefix(output, name)?;
            output.push('{');
            compact_member_string(output, "schema", &column.schema, true)?;
            compact_member_string(output, "field", &column.field, false)?;
            output.push('}');
        }
        if let Some((first, last)) = self.rows {
            output.push(',');
            super::compact_member_literal(output, "rows", &format!("[{first},{last}]"), false)?;
        }
        if let Some(value) = &self.if_missing {
            output.push(',');
            compact_member_prefix(output, "if_missing")?;
            write_expression(output, value)?;
        }
        output.push('}');
        Ok(())
    }
}
