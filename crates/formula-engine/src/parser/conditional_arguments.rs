use tachiko_semantic_core::{ComparisonOperator, CriterionTest, MAX_CONDITIONAL_CRITERIA, Number};

use super::{FormulaParseError, Parser, UnboundExpression, conditional};

impl Parser<'_> {
    pub(super) fn parse_plural_conditional_arguments(
        &mut self,
        name: &str,
        counting: bool,
    ) -> Result<UnboundExpression, FormulaParseError> {
        let values = if counting {
            None
        } else {
            let values = self.parse_column_argument()?;
            self.skip_whitespace();
            self.expect(b',', "expected ',' after the value column")?;
            Some(values)
        };
        let mut criteria = Vec::new();
        loop {
            if criteria.len() == MAX_CONDITIONAL_CRITERIA {
                return Err(self.error(format!(
                    "a conditional aggregate admits at most {MAX_CONDITIONAL_CRITERIA} criteria"
                )));
            }
            criteria.push(self.parse_column_criterion()?);
            self.skip_whitespace();
            if self.peek() != Some(b',') {
                break;
            }
            self.position += 1;
        }
        self.expect(b')', "expected ')' after function arguments")?;
        Ok(conditional(name, values, criteria))
    }
}

impl Parser<'_> {
    pub(super) fn read_string_literal(&mut self) -> Result<String, FormulaParseError> {
        self.position += 1;
        let mut value = String::new();
        loop {
            let Some(byte) = self.peek() else {
                self.position = self.input.len();
                return Err(self.error("unterminated string literal"));
            };
            if byte == b'"' {
                if self.bytes.get(self.position + 1) == Some(&b'"') {
                    value.push('"');
                    self.position += 2;
                } else {
                    self.position += 1;
                    break;
                }
            } else {
                let character = self.input[self.position..]
                    .chars()
                    .next()
                    .expect("position is inside the input");
                value.push(character);
                self.position += character.len_utf8();
            }
        }
        Ok(value)
    }

    pub(super) fn parse_criterion_literal(
        &mut self,
    ) -> Result<(ComparisonOperator, Option<Box<UnboundExpression>>), FormulaParseError> {
        let start = self.position;
        let value = self.read_string_literal()?;
        let test = CriterionTest::parse(&value).map_err(|error| {
            FormulaParseError::new(start, format!("invalid criterion literal: {error}"))
        })?;
        let operator = test.operator();
        if test.is_blank() {
            return Ok((operator, None));
        }
        if let Some(value) = test.number_operand() {
            let number = Number::new(value)
                .map_err(|_| FormulaParseError::new(start, "criterion number is not finite"))?;
            return Ok((operator, Some(Box::new(UnboundExpression::Number(number)))));
        }
        Err(FormulaParseError::new(
            start,
            "text, date and yes/no criteria can't be written in the formula yet; put the value in a cell and reference it",
        ))
    }
}
