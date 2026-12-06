use serde::{Deserialize, Serialize};

pub const MAX_STORED_ROW: u32 = 1_048_576;

#[must_use]
pub const fn valid_row_span(first_row: u32, last_row: u32) -> bool {
    first_row != 0 && first_row <= last_row && last_row <= MAX_STORED_ROW
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RangeAggregateFunction {
    Sum,
    Average,
    Count,
    Min,
    Max,
}

impl RangeAggregateFunction {
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        ["SUM", "AVERAGE", "COUNT", "MIN", "MAX"]
            .iter()
            .zip([Self::Sum, Self::Average, Self::Count, Self::Min, Self::Max])
            .find_map(|(token, function)| name.eq_ignore_ascii_case(token).then_some(function))
    }

    #[must_use]
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Sum => "sum",
            Self::Average => "average",
            Self::Count => "count",
            Self::Min => "min",
            Self::Max => "max",
        }
    }
}

use super::{ColumnRef, Entity, Expression};
use std::cmp::Ordering;

/// Rank-present first, then unsigned rank bytes, then stable entity identity.
#[must_use]
pub fn compare_row_order(left: &Entity, right: &Entity) -> Ordering {
    match (&left.rank, &right.rank) {
        (Some(left), Some(right)) => left.as_str().as_bytes().cmp(right.as_str().as_bytes()),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
    .then_with(|| left.id.cmp(&right.id))
}

impl Expression {
    /// Columns read over a finite span in stored row order.
    #[must_use]
    pub fn positional_columns(&self) -> Vec<(&ColumnRef, u32, u32)> {
        let mut ranges = Vec::new();
        let mut pending = vec![self];
        while let Some(node) = pending.pop() {
            match node {
                Self::RangeAggregate {
                    column,
                    first_row,
                    last_row,
                    ..
                } => {
                    ranges.push((column, *first_row, *last_row));
                }
                Self::Lookup {
                    key_column,
                    result_column,
                    rows: Some((first, last)),
                    ..
                } => {
                    ranges.extend([(key_column, *first, *last), (result_column, *first, *last)]);
                }
                _ => {}
            }
            pending.extend(node.children().into_iter().rev());
        }
        ranges
    }

    /// The positional bounds that must be resolved against the current stored order.
    #[must_use]
    pub fn range_uses(&self) -> Vec<(&ColumnRef, u32, u32, RangeAggregateFunction)> {
        let mut ranges = Vec::new();
        let mut pending = vec![self];
        while let Some(node) = pending.pop() {
            if let Self::RangeAggregate {
                function,
                column,
                first_row,
                last_row,
            } = node
            {
                ranges.push((column, *first_row, *last_row, *function));
            }
            pending.extend(node.children().into_iter().rev());
        }
        ranges
    }
}
