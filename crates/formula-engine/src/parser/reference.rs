use tachiko_semantic_core::{ColumnAggregateFunction, FieldKey, is_valid_identifier};

use super::{FormulaParseError, Parser, UnboundExpression};

pub(super) enum Suffix {
    Cell,
    Total,
    Aggregate(ColumnAggregateFunction),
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
