use super::{Evaluation, Expression, ValueStore};
use crate::cell_failure::is_catchable;

impl<V: ValueStore> Evaluation<'_, V> {
    pub(super) fn queue_if<'a>(
        &mut self,
        condition: &'a Expression,
        then_value: &'a Expression,
        else_value: &'a Expression,
        pending: &mut Vec<&'a Expression>,
    ) {
        pending.push(condition);
        if let Ok(condition) = self.condition(condition) {
            pending.push(if condition { then_value } else { else_value });
        }
    }

    pub(super) fn queue_if_error<'a>(
        &mut self,
        value: &'a Expression,
        fallback: &'a Expression,
        pending: &mut Vec<&'a Expression>,
    ) {
        pending.push(value);
        if self
            .calculated(value)
            .is_err_and(|failure| is_catchable(&failure))
        {
            pending.push(fallback);
        }
    }
}
