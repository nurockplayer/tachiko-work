use tachiko_semantic_core::{
    MAX_EXPRESSION_DEPTH, MAX_EXPRESSION_NODES, Number, is_valid_identifier,
};

use super::reference::{Suffix, invalid_identifier_position};
use super::{DELETED_REFERENCE, FormulaParseError, Parser, UnboundExpression, comparison};

impl Parser<'_> {
    pub(super) fn parse(mut self) -> Result<UnboundExpression, FormulaParseError> {
        self.skip_whitespace();
        if self.is_finished() {
            return Err(self.error("expected expression"));
        }
        let expression = self.parse_comparison()?;
        self.skip_whitespace();
        if !self.is_finished() {
            return Err(self.error("unexpected trailing content"));
        }
        Ok(expression)
    }

    pub(super) fn parse_comparison(&mut self) -> Result<UnboundExpression, FormulaParseError> {
        let mut expression = self.parse_additive()?;
        loop {
            self.skip_whitespace();
            let start = self.position;
            let Some(operator) = comparison::parse_prefix(&self.input[start..]) else {
                return Ok(expression);
            };
            self.position += operator.as_str().len();
            self.record_node(start)?;
            let right = self.parse_additive()?;
            expression = UnboundExpression::Compare {
                operator,
                left: Box::new(expression),
                right: Box::new(right),
            };
        }
    }

    pub(super) fn parse_additive(&mut self) -> Result<UnboundExpression, FormulaParseError> {
        let mut expression = self.parse_multiplicative()?;
        loop {
            self.skip_whitespace();
            let Some(operator @ (b'+' | b'-')) = self.peek() else {
                return Ok(expression);
            };
            let operator_position = self.position;
            self.position += 1;
            self.record_node(operator_position)?;
            let right = self.parse_multiplicative()?;
            expression = if operator == b'+' {
                UnboundExpression::Add {
                    left: Box::new(expression),
                    right: Box::new(right),
                }
            } else {
                UnboundExpression::Subtract {
                    left: Box::new(expression),
                    right: Box::new(right),
                }
            };
        }
    }

    fn parse_multiplicative(&mut self) -> Result<UnboundExpression, FormulaParseError> {
        let mut expression = self.parse_unary()?;
        loop {
            self.skip_whitespace();
            let Some(operator @ (b'*' | b'/')) = self.peek() else {
                return Ok(expression);
            };
            let operator_position = self.position;
            self.position += 1;
            self.record_node(operator_position)?;
            let right = self.parse_unary()?;
            expression = if operator == b'*' {
                UnboundExpression::Multiply {
                    left: Box::new(expression),
                    right: Box::new(right),
                }
            } else {
                UnboundExpression::Divide {
                    left: Box::new(expression),
                    right: Box::new(right),
                }
            };
        }
    }

    fn parse_unary(&mut self) -> Result<UnboundExpression, FormulaParseError> {
        self.skip_whitespace();
        let Some(operator @ (b'+' | b'-')) = self.peek() else {
            return self.parse_primary();
        };
        let operator_position = self.position;
        self.position += 1;
        let operand = self.with_nesting(operator_position, Self::parse_unary)?;
        if operator == b'+' {
            return Ok(operand);
        }
        if let UnboundExpression::Number(number) = operand {
            return Ok(UnboundExpression::Number(
                Number::new(-number.get()).expect("negating a finite number stays finite"),
            ));
        }

        self.record_node(operator_position)?;
        self.record_node(operator_position)?;
        Ok(UnboundExpression::Subtract {
            left: Box::new(UnboundExpression::Number(Number::default())),
            right: Box::new(operand),
        })
    }

    fn parse_primary(&mut self) -> Result<UnboundExpression, FormulaParseError> {
        self.skip_whitespace();
        let Some(next) = self.peek() else {
            return Err(self.error("expected expression"));
        };
        match next {
            b'#' if self.input[self.position..].starts_with(DELETED_REFERENCE) => {
                self.record_node(self.position)?;
                self.position += DELETED_REFERENCE.len();
                Ok(UnboundExpression::DeletedReference)
            }
            b'0'..=b'9' | b'.' => self.parse_number(),
            b'"' => {
                self.record_node(self.position)?;
                self.read_string_literal()
                    .map(UnboundExpression::TextLiteral)
            }
            b'[' => self.parse_reference(),
            b'(' => self.parse_parenthesized(),
            byte if byte.is_ascii_alphabetic() => self.parse_function(),
            _ => Err(self.error("expected number, reference, function, or '('")),
        }
    }

    fn parse_number(&mut self) -> Result<UnboundExpression, FormulaParseError> {
        let start = self.position;
        let mut has_digits = self.consume_digits();
        if self.peek() == Some(b'.') {
            self.position += 1;
            has_digits |= self.consume_digits();
        }
        if !has_digits {
            return Err(FormulaParseError::new(
                start,
                "expected digits in numeric literal",
            ));
        }

        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.position += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.position += 1;
            }
            let exponent_start = self.position;
            if !self.consume_digits() {
                return Err(FormulaParseError::new(
                    exponent_start,
                    "expected exponent digits",
                ));
            }
        }

        let literal = &self.input[start..self.position];
        let percent = self.peek() == Some(b'%');
        let scaled;
        let literal = if percent {
            self.position += 1;
            let (mantissa, exponent) = literal.split_once(['e', 'E']).unwrap_or((literal, "0"));
            // Extremely large exponents have the same overflow/underflow outcome
            // after subtracting two; saturating keeps that conversion bounded.
            let exponent = exponent.parse::<i64>().unwrap_or_else(|_| {
                if exponent.starts_with('-') {
                    i64::MIN
                } else {
                    i64::MAX
                }
            });
            scaled = format!("{mantissa}e{}", exponent.saturating_sub(2));
            scaled.as_str()
        } else {
            literal
        };
        let number = literal
            .parse::<f64>()
            .map_err(|_| FormulaParseError::new(start, "invalid numeric literal"))?;
        let number = Number::new(number).map_err(|_| {
            FormulaParseError::new(start, "numeric literal must convert to a finite Number")
        })?;
        self.record_node(start)?;
        Ok(UnboundExpression::Number(number))
    }

    fn parse_reference(&mut self) -> Result<UnboundExpression, FormulaParseError> {
        let start = self.position;
        self.position += 1;
        let inner_start = self.position;
        let Some(relative_close) = self.bytes[inner_start..]
            .iter()
            .position(|byte| *byte == b']')
        else {
            self.position = self.bytes.len();
            return Err(self.error("expected ']' after reference"));
        };
        let close = inner_start + relative_close;
        let inner = &self.input[inner_start..close];

        if let Some(field) = inner.strip_prefix('.') {
            return self.parse_same_row_reference(field, start, inner_start, close);
        }

        let (inner, suffix) = self.parse_reference_suffix(inner, close)?;
        let Some(dot) = inner.find('.') else {
            self.position = close;
            return Err(self.error("reference must contain exactly one '.'"));
        };
        if let Some(second_dot) = inner[dot + 1..].find('.') {
            self.position = inner_start + dot + 1 + second_dot;
            return Err(self.error("reference must contain exactly one '.'"));
        }

        let entity = &inner[..dot];
        let field = &inner[dot + 1..];
        let anchored = matches!(suffix, Suffix::Cell) && field.starts_with('$');
        let field = &field[usize::from(anchored)..];
        if !is_valid_identifier(entity) {
            self.position = invalid_identifier_position(entity, inner_start);
            return Err(self.error("invalid reference entity key"));
        }
        if !is_valid_identifier(field) {
            self.position = invalid_identifier_position(field, inner_start + dot + 1);
            return Err(self.error("invalid reference field key"));
        }

        self.position = close + 1;
        self.record_node(start)?;
        Ok(suffix.expression(entity, field, anchored))
    }

    fn parse_parenthesized(&mut self) -> Result<UnboundExpression, FormulaParseError> {
        let open = self.position;
        self.position += 1;
        self.with_nesting(open, |parser| {
            let expression = parser.parse_comparison()?;
            parser.expect(b')', "expected ')' after expression")?;
            Ok(expression)
        })
    }

    fn consume_digits(&mut self) -> bool {
        let start = self.position;
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            self.position += 1;
        }
        self.position > start
    }

    pub(super) fn expect(&mut self, expected: u8, message: &str) -> Result<(), FormulaParseError> {
        self.skip_whitespace();
        if self.peek() == Some(expected) {
            self.position += 1;
            Ok(())
        } else {
            Err(self.error(message))
        }
    }

    pub(super) fn with_nesting<T>(
        &mut self,
        position: usize,
        parse: impl FnOnce(&mut Self) -> Result<T, FormulaParseError>,
    ) -> Result<T, FormulaParseError> {
        if self.nesting >= MAX_EXPRESSION_DEPTH {
            return Err(FormulaParseError::new(
                position,
                "expression exceeds 64-nesting limit",
            ));
        }
        self.nesting += 1;
        let result = parse(self);
        self.nesting -= 1;
        result
    }

    pub(super) fn record_node(&mut self, position: usize) -> Result<(), FormulaParseError> {
        if self.nodes >= MAX_EXPRESSION_NODES {
            return Err(FormulaParseError::new(
                position,
                "expression exceeds 256-node limit",
            ));
        }
        self.nodes += 1;
        Ok(())
    }

    pub(super) fn skip_whitespace(&mut self) {
        while self.peek().is_some_and(|byte| byte.is_ascii_whitespace()) {
            self.position += 1;
        }
    }

    pub(super) fn peek(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    fn is_finished(&self) -> bool {
        self.position == self.bytes.len()
    }

    pub(super) fn error(&self, message: impl Into<String>) -> FormulaParseError {
        FormulaParseError::new(self.position, message)
    }
}
