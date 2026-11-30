use std::collections::BTreeSet;

use super::{
    CalculatedValue, CalculationFailure, ColumnRef, CriterionCell, CriterionKey, EntityId,
    Evaluation, Expression, FieldRef, FieldType, Number, Value, ValueStore,
    calculated_criterion_cell, exact_key,
};

impl<V: ValueStore> Evaluation<'_, V> {
    pub(super) fn lookup_number(
        &mut self,
        key: &Expression,
        key_column: &ColumnRef,
        result_column: &ColumnRef,
        fallback: Option<&Expression>,
    ) -> Result<Number, CalculationFailure> {
        let dependencies: BTreeSet<_> = [key_column, result_column]
            .into_iter()
            .filter_map(|column| {
                let values = self.columns.entry(column);
                values
                    .first_failed
                    .iter()
                    .chain(&values.first_cell_error)
                    .min()
                    .cloned()
            })
            .collect();
        if !dependencies.is_empty() {
            return Err(CalculationFailure::FailedDependencies { dependencies });
        }
        if let Some(entity) = self.lookup_row(key, key_column)? {
            self.lookup_result_number(&FieldRef::new(entity, result_column.field.clone()))
        } else if let Some(expression) = fallback {
            self.number(expression)
        } else {
            Err(CalculationFailure::LookupMissingKey)
        }
    }

    fn lookup_result_number(&self, reference: &FieldRef) -> Result<Number, CalculationFailure> {
        if crate::field_type(self.document, reference) == Some(&FieldType::Auto) {
            return match self.calculated_reference(reference)? {
                CalculatedValue::Number(number) => Ok(number),
                _ => Err(CalculationFailure::TypeMismatch),
            };
        }
        self.reference(reference)
    }

    pub(super) fn lookup_row(
        &mut self,
        key: &Expression,
        column: &ColumnRef,
    ) -> Result<Option<EntityId>, CalculationFailure> {
        let key = match key {
            Expression::Reference(reference) | Expression::AnchoredReference(reference) => {
                self.lookup_reference_key(reference)?
            }
            Expression::SameRowReference(field) | Expression::AnchoredSameRowReference(field) => {
                self.lookup_reference_key(&FieldRef::new(self.owner.entity.clone(), field.clone()))?
            }
            expression => exact_key(CriterionCell::Number(self.number(expression)?.get())),
        };
        self.columns
            .lookup_index(self.document, self.values, column);
        match &self.columns.lookup_indexes[column] {
            Ok(index) => Ok(index.get(&key).cloned()),
            Err(reference) => Err(failed_key_dependency(reference)),
        }
    }

    fn lookup_reference_key(
        &self,
        reference: &FieldRef,
    ) -> Result<CriterionKey, CalculationFailure> {
        if let Some(entity) = self.document.entities.get(&reference.entity) {
            if crate::field_type(self.document, reference) == Some(&FieldType::Auto)
                && matches!(entity.fields.get(&reference.field), Some(Value::Formula(_)))
            {
                return self
                    .calculated_reference(reference)
                    .map(|value| exact_key(calculated_criterion_cell(&value)));
            }
            if let Some(cell) = self.criterion_cell(entity, &reference.field)? {
                return Ok(exact_key(cell));
            }
        }
        Err(failed_key_dependency(reference))
    }
}

fn failed_key_dependency(reference: &FieldRef) -> CalculationFailure {
    CalculationFailure::FailedDependencies {
        dependencies: BTreeSet::from([reference.clone()]),
    }
}
