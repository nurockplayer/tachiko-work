use std::collections::BTreeSet;

use super::{
    ColumnCriterion, ConditionalAggregate, Evaluation, Expression, FieldRef, LookupOperands,
    ValueStore,
};

impl<V: ValueStore> Evaluation<'_, V> {
    pub(super) fn failed_conditional<'a>(
        &mut self,
        aggregate: &ConditionalAggregate,
        criteria: &'a [ColumnCriterion],
        pending: &mut Vec<&'a Expression>,
        references: &mut BTreeSet<FieldRef>,
    ) {
        // A conditional aggregate reads every cell of every column it
        // names, matched row or not, so any failed contributor fails
        // the formula. That is stricter than Excel and visible.
        if let ConditionalAggregate::Sum(column) | ConditionalAggregate::Average(column) = aggregate
        {
            references.extend(self.columns.entry(column).first_failed.iter().cloned());
        }
        for criterion in criteria {
            references.extend(
                self.columns
                    .entry(&criterion.column)
                    .first_failed
                    .iter()
                    .cloned(),
            );
            pending.extend(criterion.value.as_deref());
        }
    }

    pub(super) fn failed_lookup<'a>(
        &mut self,
        operands: LookupOperands<'a>,
        pending: &mut Vec<&'a Expression>,
        references: &mut BTreeSet<FieldRef>,
    ) {
        let LookupOperands {
            key,
            key_column,
            result_column,
            if_missing,
        } = operands;
        pending.push(key);
        for column in [key_column, result_column] {
            references.extend(self.columns.entry(column).first_failed.iter().cloned());
        }
        if let Some(value) = if_missing {
            if matches!(self.lookup_row(key, key_column), Ok(None)) {
                pending.push(value);
            }
        }
    }
}
