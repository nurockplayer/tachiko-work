use tachiko_semantic_core::{
    ColumnAddress, ColumnAggregateFunction, FieldAddress, FieldKey, RangeAggregateFunction,
    is_valid_identifier, valid_row_span,
};

use super::{FormulaParseError, Parser, UnboundExpression};

pub(super) enum Suffix {
    Cell,
    Total,
    Aggregate(ColumnAggregateFunction),
    Range(RangeAggregateFunction, u32, u32),
}

impl Parser<'_> {
    pub(super) fn parse_same_row_reference(
        &mut self,
        field: &str,
        start: usize,
        inner_start: usize,
        close: usize,
    ) -> Result<UnboundExpression, FormulaParseError> {
        // `[.field]` admits exactly one dot.
        let anchored = field.starts_with('$');
        let field = field.strip_prefix('$').unwrap_or(field);
        if field.contains('.') {
            self.position = close;
            return Err(self.error("reference must contain exactly one '.'"));
        }
        if !is_valid_identifier(field) {
            self.position = invalid_identifier_position(field, inner_start + 1);
            return Err(self.error("invalid reference field key"));
        }
        self.position = close + 1;
        self.record_node(start)?;
        Ok(if anchored {
            UnboundExpression::AnchoredSameRowReference(FieldKey::from(field))
        } else {
            UnboundExpression::SameRowReference(FieldKey::from(field))
        })
    }

    pub(super) fn parse_reference_suffix<'reference>(
        &mut self,
        inner: &'reference str,
        close: usize,
    ) -> Result<(&'reference str, Suffix), FormulaParseError> {
        if let Some((column, rest)) = inner.split_once(':') {
            if let Some((function, bounds)) = rest.split_once(':') {
                return parse_range_suffix(function, bounds)
                    .map(|suffix| (column, suffix))
                    .ok_or_else(|| self.error("invalid range aggregate or row bounds"));
            }
        }
        // `[schema.field:total]` keeps the column identity so the total never
        // depends on which rows happen to exist.
        Ok(match inner.rsplit_once(':') {
            Some((column, suffix)) if suffix.eq_ignore_ascii_case("total") => {
                (column, Suffix::Total)
            }
            Some((_, suffix)) if suffix.eq_ignore_ascii_case("column") => {
                self.position = close;
                return Err(self.error(
                    "the ':column' suffix is only legal as a conditional aggregate column argument",
                ));
            }
            Some((column, suffix)) => match ColumnAggregateFunction::from_suffix(suffix) {
                Some(function) => (column, Suffix::Aggregate(function)),
                None => (inner, Suffix::Cell),
            },
            None => (inner, Suffix::Cell),
        })
    }
}

fn parse_range_suffix(function: &str, bounds: &str) -> Option<Suffix> {
    let (first, last) = bounds.split_once(':')?;
    let first = first.parse().ok()?;
    let last = last.parse().ok()?;
    let function = RangeAggregateFunction::from_name(function)?;
    valid_row_span(first, last).then_some(Suffix::Range(function, first, last))
}

pub(super) fn invalid_identifier_position(identifier: &str, start: usize) -> usize {
    let mut characters = identifier.char_indices();
    let Some((_, first)) = characters.next() else {
        return start;
    };
    if !first.is_ascii_lowercase() && !first.is_ascii_digit() {
        return start;
    }
    characters
        .find(|(_, character)| {
            !character.is_ascii_lowercase()
                && !character.is_ascii_digit()
                && !matches!(character, '_' | '-')
        })
        .map_or(start, |(offset, _)| start + offset)
}

impl Suffix {
    pub(super) fn expression(self, entity: &str, field: &str, anchored: bool) -> UnboundExpression {
        match self {
            Suffix::Range(function, first_row, last_row) => UnboundExpression::RangeAggregate {
                function,
                column: ColumnAddress::new(entity, field),
                first_row,
                last_row,
            },
            Suffix::Total => UnboundExpression::ColumnTotal(ColumnAddress::new(entity, field)),
            Suffix::Aggregate(function) => UnboundExpression::ColumnAggregate {
                function,
                column: ColumnAddress::new(entity, field),
            },
            Suffix::Cell if anchored => {
                UnboundExpression::AnchoredReference(FieldAddress::new(entity, field))
            }
            Suffix::Cell => UnboundExpression::Reference(FieldAddress::new(entity, field)),
        }
    }
}
