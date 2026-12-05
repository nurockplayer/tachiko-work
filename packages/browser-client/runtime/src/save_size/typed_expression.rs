use super::{
    Expression, compact_literal, compact_prefix, compact_string, expression_bytes,
    number_text_bytes, total,
};

pub(super) fn bytes(expression: &Expression) -> u64 {
    match expression {
        Expression::RangeAggregate {
            function,
            column,
            first_row,
            last_row,
        } => range_bytes(function.suffix(), column, *first_row, *last_row),
        Expression::TextLiteral(text) => total([
            2,
            compact_string("op", "text_literal", true),
            compact_string("args", text, false),
        ]),
        Expression::TextFormat { value, format } => total([
            4,
            compact_string("op", "text_format", true),
            compact_prefix("args"),
            compact_prefix("value"),
            expression_bytes(value),
            1,
            compact_string("format", format, false),
        ]),
        Expression::DateConstructor(arguments) => total([
            6,
            compact_string("op", "date_constructor", true),
            compact_prefix("args"),
            total(arguments.each_ref().map(expression_bytes)),
        ]),
        Expression::DatePart { part, operand } => date_part_bytes(part.as_str(), operand),
        Expression::Weekday {
            operand,
            return_type,
        } => weekday_bytes(operand, *return_type),
        Expression::Days { end, start } => total([
            1,
            compact_string("op", "days", true),
            compact_prefix("args"),
            1,
            compact_prefix("end"),
            expression_bytes(end),
            1,
            compact_prefix("start"),
            expression_bytes(start),
            2,
        ]),
        Expression::IsBlank(value) => total([
            1,
            compact_string("op", "is_blank", true),
            compact_prefix("args"),
            expression_bytes(value),
            1,
        ]),
        _ => unreachable!("typed formula node"),
    }
}

fn weekday_bytes(operand: &Expression, return_type: u8) -> u64 {
    total([
        1,
        compact_string("op", "weekday", true),
        compact_prefix("args"),
        1,
        compact_prefix("operand"),
        expression_bytes(operand),
        1,
        compact_literal(
            "return_type",
            number_text_bytes(f64::from(return_type)),
            false,
        ),
        2,
    ])
}

fn range_bytes(function: &str, column: &super::ColumnRef, first_row: u32, last_row: u32) -> u64 {
    total([
        1,
        compact_string("op", "range_aggregate", true),
        compact_prefix("args"),
        1,
        compact_string("function", function, true),
        compact_string("schema", column.schema.as_str(), true),
        compact_string("field", column.field.as_str(), true),
        compact_prefix("first_row"),
        u64::from(first_row.checked_ilog10().unwrap_or(0) + 1),
        1,
        compact_prefix("last_row"),
        u64::from(last_row.checked_ilog10().unwrap_or(0) + 1),
        2,
    ])
}

fn date_part_bytes(part: &str, operand: &Expression) -> u64 {
    total([
        1,
        compact_string("op", "date_part", true),
        compact_prefix("args"),
        1,
        compact_string("part", part, true),
        compact_prefix("operand"),
        expression_bytes(operand),
        2,
    ])
}

pub(super) fn lookup_bytes(expression: &Expression) -> u64 {
    use super::column_bytes;
    let Expression::Lookup {
        key,
        key_column,
        result_column,
        if_missing,
        rows,
    } = expression
    else {
        unreachable!("lookup size requires a LOOKUP expression")
    };
    total([
        1,
        compact_string("op", "lookup", true),
        compact_prefix("args"),
        1,
        compact_prefix("key"),
        expression_bytes(key),
        1,
        compact_prefix("key_column"),
        column_bytes(key_column),
        1,
        compact_prefix("result_column"),
        column_bytes(result_column),
        if_missing.as_deref().map_or(0, |value| {
            total([1, compact_prefix("if_missing"), expression_bytes(value)])
        }),
        rows.map_or(0, |(first, last)| {
            4 + compact_prefix("rows") + u64::from(first.ilog10() + last.ilog10() + 2)
        }),
        2,
    ])
}
