use super::{
    CalculationFailure, ComparisonOperator, Evaluation, Expression, FieldType, ValueStore, compare,
    compare_order,
};
use crate::field_type;

impl<V: ValueStore> Evaluation<'_, V> {
    pub(super) fn compare_condition(
        &mut self,
        operator: ComparisonOperator,
        left: &Expression,
        right: &Expression,
    ) -> Result<bool, CalculationFailure> {
        if field_type(self.document, self.owner) == Some(&FieldType::Auto)
            || [left, right].into_iter().any(|operand| {
                operand
                    .reference_uses(self.owner)
                    .into_iter()
                    .any(|(target, _)| field_type(self.document, &target) == Some(&FieldType::Auto))
            })
        {
            let left = self.comparison_operand(left)?;
            let right = self.comparison_operand(right)?;
            compare(operator, left.as_ref(), right.as_ref())
        } else {
            let left = self.number(left)?;
            let right = self.number(right)?;
            compare_order(operator, Some(left.cmp(&right)))
        }
    }

    pub(super) fn fold_conditions(
        &mut self,
        arguments: &[Expression],
        and: bool,
    ) -> Result<bool, CalculationFailure> {
        let mut result = and;
        for argument in arguments {
            let value = self.condition(argument)?;
            result = if and { result & value } else { result | value };
        }
        Ok(result)
    }
}
