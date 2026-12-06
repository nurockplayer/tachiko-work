use std::collections::BTreeSet;

use super::{
    CalculatedValue, CalculationFailure, ColumnRef, CriterionCell, CriterionKey, EntityId,
    Evaluation, Expression, FieldRef, FieldType, Number, ValueStore, exact_key, lookup_key,
};

#[derive(Clone, Copy)]
pub(super) struct LookupOperands<'a> {
    pub(super) key: &'a Expression,
    pub(super) key_column: &'a ColumnRef,
    pub(super) result_column: &'a ColumnRef,
    pub(super) if_missing: Option<&'a Expression>,
    pub(super) rows: Option<(u32, u32)>,
}

impl<'a> LookupOperands<'a> {
    pub(super) fn from_expression(expression: &'a Expression) -> Self {
        let Expression::Lookup {
            key,
            key_column,
            result_column,
            if_missing,
            rows,
        } = expression
        else {
            unreachable!("lookup operands require a LOOKUP expression")
        };
        Self {
            key,
            key_column,
            result_column,
            if_missing: if_missing.as_deref(),
            rows: *rows,
        }
    }
}

impl<V: ValueStore> Evaluation<'_, V> {
    pub(super) fn lookup_number(
        &mut self,
        LookupOperands {
            key,
            key_column,
            result_column,
            if_missing,
            rows,
        }: LookupOperands<'_>,
    ) -> Result<Number, CalculationFailure> {
        let dependencies: BTreeSet<_> = [key_column, result_column]
            .into_iter()
            .filter_map(|column| self.lookup_column_failure(column, rows))
            .collect();
        if !dependencies.is_empty() {
            return Err(CalculationFailure::FailedDependencies { dependencies });
        }
        if let Some(entity) = self.lookup_row(key, key_column, rows)? {
            self.lookup_result_number(&FieldRef::new(entity, result_column.field.clone()))
        } else if let Some(expression) = if_missing {
            self.number(expression)
        } else {
            Err(CalculationFailure::LookupMissingKey)
        }
    }

    fn lookup_column_failure(
        &self,
        column: &ColumnRef,
        rows: Option<(u32, u32)>,
    ) -> Option<FieldRef> {
        if let Some((first, last)) = rows {
            return crate::range_aggregate::rows(self.document, column, first, last)
                .into_iter()
                .find_map(|row| lookup_key::cell_key(&row.id, row, column, self.values).err());
        }
        let values = self.columns.entry(column);
        values
            .first_failed
            .iter()
            .chain(&values.first_cell_error)
            .min()
            .cloned()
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
        rows: Option<(u32, u32)>,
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
        if let Some((first, last)) = rows {
            for row in crate::range_aggregate::rows(self.document, column, first, last) {
                let candidate = lookup_key::cell_key(&row.id, row, column, self.values)
                    .map_err(|reference| failed_key_dependency(&reference))?;
                if candidate.as_ref() == Some(&key) {
                    return Ok(Some(row.id.clone()));
                }
            }
            return Ok(None);
        }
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
