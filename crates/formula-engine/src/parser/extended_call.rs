use tachiko_semantic_core::DatePartKind;

use super::{FormulaParseError, Parser, UnboundExpression};

impl Parser<'_> {
    pub(super) fn parse_extended_arguments(
        &mut self,
    ) -> Result<Vec<UnboundExpression>, FormulaParseError> {
        let mut arguments = Vec::new();
        self.skip_whitespace();
        if self.peek() != Some(b')') {
            loop {
                arguments.push(self.parse_comparison()?);
                self.skip_whitespace();
                if self.peek() != Some(b',') {
                    break;
                }
                self.position += 1;
            }
        }
        self.expect(b')', "expected ')' after function arguments")?;
        Ok(arguments)
    }
}

pub(super) fn check_arity(start: usize, name: &str, count: usize) -> Result<(), FormulaParseError> {
    let valid_arity = match name {
        "IF" | "DATE" => count == 3,
        "IFERROR" | "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "DAYS" | "TEXT" => count == 2,
        "WEEKDAY" => (1..=2).contains(&count),
        "NOT" | "ABS" | "ISBLANK" | "YEAR" | "MONTH" | "DAY" => count == 1,
        _ => count != 0,
    };
    if !valid_arity {
        return Err(FormulaParseError::new(
            start,
            format!("invalid arity for {name}"),
        ));
    }
    Ok(())
}

pub(super) fn typed_call(
    start: usize,
    name: &str,
    mut arguments: Vec<UnboundExpression>,
) -> Result<UnboundExpression, FormulaParseError> {
    if matches!(name, "YEAR" | "MONTH" | "DAY") {
        return Ok(date_part(name, &mut arguments));
    }
    if name == "DATE" {
        return Ok(UnboundExpression::DateConstructor(Box::new(
            arguments.try_into().expect("checked arity"),
        )));
    }
    let UnboundExpression::TextLiteral(format) = arguments.pop().expect("checked arity") else {
        return Err(FormulaParseError::new(
            start,
            "TEXT requires a literal format string",
        ));
    };
    Ok(UnboundExpression::TextFormat {
        value: Box::new(arguments.remove(0)),
        format,
    })
}

pub(super) fn date_part(name: &str, arguments: &mut Vec<UnboundExpression>) -> UnboundExpression {
    UnboundExpression::DatePart {
        part: match name {
            "YEAR" => DatePartKind::Year,
            "MONTH" => DatePartKind::Month,
            _ => DatePartKind::Day,
        },
        operand: Box::new(arguments.remove(0)),
    }
}

pub(super) fn rounding(name: &str, arguments: &mut Vec<UnboundExpression>) -> UnboundExpression {
    let digits = Box::new(arguments.pop().expect("checked arity"));
    let value = Box::new(arguments.pop().expect("checked arity"));
    match name {
        "ROUND" => UnboundExpression::Round { value, digits },
        "ROUNDUP" => UnboundExpression::RoundUp { value, digits },
        _ => UnboundExpression::RoundDown { value, digits },
    }
}

pub(super) fn format_typed(expression: &UnboundExpression) -> String {
    use super::{format_function, format_string_literal, format_unbound_expression};
    match expression {
        UnboundExpression::IsBlank(value) => super::format_unary("ISBLANK", value),
        UnboundExpression::DatePart { part, operand } => format!(
            "{}({})",
            part.as_str().to_ascii_uppercase(),
            format_unbound_expression(operand)
        ),
        UnboundExpression::Weekday {
            operand,
            return_type,
        } => match return_type {
            Some(kind) => format!(
                "WEEKDAY({}, {})",
                format_unbound_expression(operand),
                format_unbound_expression(kind)
            ),
            None => format!("WEEKDAY({})", format_unbound_expression(operand)),
        },
        UnboundExpression::RangeAggregate {
            function,
            column,
            first_row,
            last_row,
        } => {
            format!("[{column}:{}:{first_row}:{last_row}]", function.suffix())
        }
        UnboundExpression::TextLiteral(text) => format_string_literal(text),
        UnboundExpression::TextFormat { value, format } => format!(
            "TEXT({}, {})",
            format_unbound_expression(value),
            format_string_literal(format)
        ),
        UnboundExpression::DateConstructor(arguments) => {
            format_function("DATE", arguments.as_ref())
        }
        UnboundExpression::Days { end, start } => format!(
            "DAYS({}, {})",
            format_unbound_expression(end),
            format_unbound_expression(start)
        ),
        _ => unreachable!("typed formula node"),
    }
}

pub(super) fn push_argument_children<'a>(
    expression: &'a UnboundExpression,
    stack: &mut Vec<(&'a UnboundExpression, usize)>,
    depth: usize,
) {
    let arguments = match expression {
        UnboundExpression::And(arguments) | UnboundExpression::Or(arguments) => {
            arguments.as_slice()
        }
        UnboundExpression::DateConstructor(arguments) => arguments.as_slice(),
        _ => unreachable!("formula argument list"),
    };
    stack.extend(arguments.iter().rev().map(|argument| (argument, depth)));
}
