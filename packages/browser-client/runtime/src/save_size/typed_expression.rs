use super::{
    Expression, compact_literal, compact_prefix, compact_string, expression_bytes,
    number_text_bytes, total,
};

pub(super) fn bytes(expression: &Expression) -> u64 {
    match expression {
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
        Expression::DatePart { part, operand } => total([
            1,
            compact_string("op", "date_part", true),
            compact_prefix("args"),
            1,
            compact_string("part", part.as_str(), true),
            compact_prefix("operand"),
            expression_bytes(operand),
            2,
        ]),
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
