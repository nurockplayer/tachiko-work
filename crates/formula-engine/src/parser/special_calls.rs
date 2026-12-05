use super::{
    ColumnAddress, FormulaParseError, Parser, UnboundExpression, format_unbound_expression,
    invalid_identifier_position, is_valid_identifier,
};

fn parse_column_suffix(suffix: &str, lookup: bool) -> Result<Option<(u32, u32)>, ()> {
    if suffix.eq_ignore_ascii_case("column") {
        return Ok(None);
    }
    let (kind, bounds) = suffix.split_once(':').ok_or(())?;
    if !lookup || !kind.eq_ignore_ascii_case("column") {
        return Err(());
    }
    let (first, last) = bounds.split_once(':').ok_or(())?;
    let (first, last) = (
        first.parse().map_err(|_| ())?,
        last.parse().map_err(|_| ())?,
    );
    tachiko_semantic_core::valid_row_span(first, last)
        .then_some(Some((first, last)))
        .ok_or(())
}

pub(crate) fn format_lookup_column(column: &ColumnAddress, rows: Option<(u32, u32)>) -> String {
    let suffix = rows.map_or_else(String::new, |(first, last)| format!(":{first}:{last}"));
    format!("[{}.{}:column{suffix}]", column.schema, column.field)
}
pub(super) fn format_lookup(expression: &UnboundExpression) -> String {
    let UnboundExpression::Lookup {
        key,
        key_column,
        result_column,
        if_missing,
        rows,
    } = expression
    else {
        unreachable!("lookup formatting requires a LOOKUP expression")
    };
    let fallback = if_missing
        .as_deref()
        .map(|value| format!(", {}", format_unbound_expression(value)))
        .unwrap_or_default();
    format!(
        "LOOKUP({}, {}, {}{fallback})",
        format_unbound_expression(key),
        format_lookup_column(key_column, *rows),
        format_lookup_column(result_column, *rows)
    )
}

impl Parser<'_> {
    pub(super) fn parse_column_argument(&mut self) -> Result<ColumnAddress, FormulaParseError> {
        self.parse_column(false).map(|(column, _)| column)
    }

    fn parse_column(
        &mut self,
        lookup: bool,
    ) -> Result<(ColumnAddress, Option<(u32, u32)>), FormulaParseError> {
        self.skip_whitespace();
        let start = self.position;
        if self.peek() != Some(b'[') {
            return Err(self.error("expected a [schema.field:column] column argument"));
        }
        self.position += 1;
        let inner_start = self.position;
        let Some(relative_close) = self.bytes[inner_start..]
            .iter()
            .position(|byte| *byte == b']')
        else {
            self.position = self.bytes.len();
            return Err(self.error("expected ']' after a column argument"));
        };
        let close = inner_start + relative_close;
        let inner = &self.input[inner_start..close];
        let suffix_error =
            || FormulaParseError::new(close, "column arguments require a ':column' suffix");
        let (inner, suffix) = inner.split_once(':').ok_or_else(suffix_error)?;
        let rows = parse_column_suffix(suffix, lookup).map_err(|()| suffix_error())?;
        let Some(dot) = inner.find('.') else {
            self.position = close;
            return Err(self.error("column argument must contain exactly one '.'"));
        };
        if let Some(second_dot) = inner[dot + 1..].find('.') {
            self.position = inner_start + dot + 1 + second_dot;
            return Err(self.error("column argument must contain exactly one '.'"));
        }
        let entity = &inner[..dot];
        let field = &inner[dot + 1..];
        if !is_valid_identifier(entity) {
            self.position = invalid_identifier_position(entity, inner_start);
            return Err(self.error("invalid column entity key"));
        }
        if !is_valid_identifier(field) {
            self.position = invalid_identifier_position(field, inner_start + dot + 1);
            return Err(self.error("invalid column field key"));
        }
        self.position = close + 1;
        self.record_node(start)?;
        Ok((ColumnAddress::new(entity, field), rows))
    }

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
            let (key_column, rows) = parser.parse_column(true)?;
            parser.expect(b',', "expected ',' after lookup key column")?;
            let (result_column, result_rows) = parser.parse_column(true)?;
            if rows != result_rows {
                return Err(parser.error("LOOKUP columns must cover the same stored rows"));
            }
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
                rows,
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
