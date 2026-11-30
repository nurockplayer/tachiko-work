use super::{
    CalculatedValue, CalculationFailure, ComparisonOperator, Evaluation, Expression, FieldRef,
    FieldType, Value, ValueStore, compare, compare_order,
};
use crate::field_type;

impl<V: ValueStore> Evaluation<'_, V> {
    pub(super) fn compare_condition(
        &mut self,
        operator: ComparisonOperator,
        left: &Expression,
        right: &Expression,
    ) -> Result<bool, CalculationFailure> {
        if left.is_text_comparison_operand() || right.is_text_comparison_operand() {
            return self.compare_text_condition(operator, left, right);
        }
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

    fn compare_text_condition(
        &mut self,
        operator: ComparisonOperator,
        left: &Expression,
        right: &Expression,
    ) -> Result<bool, CalculationFailure> {
        if !matches!(
            operator,
            ComparisonOperator::Equal | ComparisonOperator::NotEqual
        ) {
            return Err(CalculationFailure::TypeMismatch);
        }
        let left = self.comparison_operand(left)?;
        let right = self.comparison_operand(right)?;
        match (left.as_ref(), right.as_ref()) {
            (Some(CalculatedValue::Text(left)), Some(CalculatedValue::Text(right))) => {
                let equal = left.to_lowercase() == right.to_lowercase();
                Ok(equal == (operator == ComparisonOperator::Equal))
            }
            (left, right) => compare(operator, left, right),
        }
    }

    fn comparison_operand(
        &mut self,
        expression: &Expression,
    ) -> Result<Option<CalculatedValue>, CalculationFailure> {
        let reference = match expression {
            Expression::Reference(reference) | Expression::AnchoredReference(reference) => {
                Some(reference.clone())
            }
            Expression::SameRowReference(field) | Expression::AnchoredSameRowReference(field) => {
                Some(FieldRef::new(self.owner.entity.clone(), field.clone()))
            }
            _ => None,
        };
        if let Some(reference) = reference {
            let value = self.document.entities[&reference.entity]
                .fields
                .get(&reference.field);
            match (field_type(self.document, &reference), value) {
                (Some(FieldType::Auto), None) => return Ok(None),
                (Some(FieldType::Text), None) => {
                    return Ok(Some(CalculatedValue::Text(String::new())));
                }
                (Some(FieldType::Text), Some(Value::Text(text))) => {
                    return Ok(Some(CalculatedValue::Text(text.clone())));
                }
                _ => {}
            }
        }
        self.calculated(expression).map(Some)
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
