use super::{FormulaParseError, Parser, UnboundExpression};

impl Parser<'_> {
    pub(super) fn parse_lookup_call(
        &mut self,
        start: usize,
    ) -> Result<UnboundExpression, FormulaParseError> {
        self.skip_whitespace();
        let open = self.position;
        self.expect(b'(', "expected '(' after LOOKUP")?;
        self.record_node(start)?;
        self.with_nesting(open, |parser| {
            let key = Box::new(parser.parse_comparison()?);
            parser.expect(b',', "expected ',' after lookup key")?;
            let key_column = parser.parse_column_argument()?;
            parser.expect(b',', "expected ',' after lookup key column")?;
            let result_column = parser.parse_column_argument()?;
            parser.skip_whitespace();
            let if_missing = if parser.peek() == Some(b',') {
                parser.position += 1;
                Some(Box::new(parser.parse_comparison()?))
            } else {
                None
            };
            parser.expect(b')', "expected ')' after LOOKUP arguments")?;
            Ok(UnboundExpression::Lookup {
                key,
                key_column,
                result_column,
                if_missing,
            })
        })
    }

    pub(super) fn parse_legacy_min_max_call(
        &mut self,
        start: usize,
        name: &str,
    ) -> Result<UnboundExpression, FormulaParseError> {
        let is_minimum = match name {
            "min" | "MIN" => true,
            "max" | "MAX" => false,
            _ => {
                return Err(FormulaParseError::new(
                    start,
                    format!(
                        "unknown function '{name}'; expected min, max, IF, IFERROR, AND, OR, NOT, ROUND, ABS, ROUNDUP, ROUNDDOWN, ISBLANK, or a conditional aggregate"
                    ),
                ));
            }
        };

        self.skip_whitespace();
        let open = self.position;
        self.expect(b'(', "expected '(' after function name")?;
        self.record_node(start)?;
        self.with_nesting(open, |parser| {
            let left = parser.parse_comparison()?;
            parser.expect(b',', "expected ',' between function arguments")?;
            let right = parser.parse_comparison()?;
            parser.expect(b')', "expected ')' after function arguments")?;
            if is_minimum {
                Ok(UnboundExpression::Minimum {
                    left: Box::new(left),
                    right: Box::new(right),
                })
            } else {
                Ok(UnboundExpression::Maximum {
                    left: Box::new(left),
                    right: Box::new(right),
                })
            }
        })
    }
}
