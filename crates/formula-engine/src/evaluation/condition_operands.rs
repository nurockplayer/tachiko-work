use super::{
    CalculatedValue, CalculationFailure, ComparisonOperator, Evaluation, Expression, FieldRef,
    FieldType, ValueStore, compare,
};
use crate::field_type;

impl<V: ValueStore> Evaluation<'_, V> {
    pub(super) fn compare_condition(
        &mut self,
        operator: ComparisonOperator,
        left: &Expression,
        right: &Expression,
    ) -> Result<bool, CalculationFailure> {
        let explicit_text = left.is_text_comparison_operand() || right.is_text_comparison_operand();
        let text_equality = matches!(
            operator,
            ComparisonOperator::Equal | ComparisonOperator::NotEqual
        );
        if explicit_text && !text_equality {
            return Err(CalculationFailure::TypeMismatch);
        }
        let left_value = self.comparison_operand(left)?;
        let right_value = self.comparison_operand(right)?;
        match (left_value.as_ref(), right_value.as_ref()) {
            (Some(CalculatedValue::Text(left)), Some(CalculatedValue::Text(right)))
                if text_equality
                    && (explicit_text
                        || field_type(self.document, self.owner) != Some(&FieldType::Auto)) =>
            {
                let equal = left.to_lowercase() == right.to_lowercase();
                Ok(equal == (operator == ComparisonOperator::Equal))
            }
            _ => compare(operator, left_value.as_ref(), right_value.as_ref()),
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
