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
        "IF" => count == 3,
        "IFERROR" | "ROUND" | "ROUNDUP" | "ROUNDDOWN" | "DAYS" => count == 2,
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
