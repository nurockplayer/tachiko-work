use tachiko_semantic_core::{
    AddressIndex, ColumnAddress, ColumnRef, CriterionCell, Date, Document, Entity, Expression,
    FieldRef, FieldType, RangeAggregateFunction as Function, SchemaId, compare_row_order,
    valid_row_span,
};

use crate::evaluation::{Evaluation, average, exact_sum, number_result, value_count};
use crate::{CalculatedValue, CalculationFailure, FormulaBindError, ValueStore};

pub(super) fn bind(
    document: &Document,
    index: &AddressIndex,
    function: Function,
    address: &ColumnAddress,
    (first_row, last_row): (u32, u32),
) -> Result<Expression, FormulaBindError> {
    if !valid_row_span(first_row, last_row) {
        return Err(FormulaBindError::TypeMismatch {
            message: "range aggregate has invalid stored row bounds".to_owned(),
        });
    }
    Ok(Expression::RangeAggregate {
        function,
        column: super::bind_column_reference(document, index, address, true)?,
        first_row,
        last_row,
    })
}

pub(super) fn valid_sources(document: &Document, expression: &Expression) -> bool {
    expression
        .range_uses()
        .into_iter()
        .all(|(column, first, last, _)| {
            valid_row_span(first, last)
                && document
                    .schemas
                    .get(&column.schema)
                    .and_then(|schema| schema.fields.get(&column.field))
                    .is_some_and(|field| {
                        matches!(field.field_type, FieldType::Auto | FieldType::Number)
                    })
        })
}

pub(super) fn source_schemas(expression: &Expression) -> Option<BTreeSet<SchemaId>> {
    let schemas = expression
        .range_uses()
        .into_iter()
        .map(|(column, _, _, _)| column.schema.clone())
        .collect::<BTreeSet<_>>();
    (!schemas.is_empty()).then_some(schemas)
}

fn rows<'a>(document: &'a Document, column: &ColumnRef, first: u32, last: u32) -> Vec<&'a Entity> {
    if !valid_row_span(first, last) {
        return Vec::new();
    }
    let mut rows = document
        .entities
        .values()
        .filter(|row| row.schema == column.schema)
        .collect::<Vec<_>>();
    rows.sort_unstable_by(|left, right| compare_row_order(left, right));
    rows.truncate(last as usize);
    let start = rows.len().min(first as usize - 1);
    rows.drain(..start);
    rows
}

pub(super) fn cells(
    document: &Document,
    column: &ColumnRef,
    first: u32,
    last: u32,
) -> impl Iterator<Item = FieldRef> {
    rows(document, column, first, last)
        .into_iter()
        .map(|row| FieldRef::new(row.id.clone(), column.field.clone()))
}

impl<V: ValueStore> Evaluation<'_, V> {
    pub(super) fn range_aggregate(
        &self,
        function: Function,
        column: &ColumnRef,
        first: u32,
        last: u32,
    ) -> Result<CalculatedValue, CalculationFailure> {
        let mut numbers = Vec::new();
        let mut dates = Vec::new();
        for row in rows(self.document, column, first, last) {
            match self.criterion_cell(row, &column.field) {
                Ok(Some(CriterionCell::Number(number))) => numbers.push(number),
                Ok(Some(CriterionCell::Date(date))) => dates.push(date),
                Ok(_) => {}
                Err(CalculationFailure::FailedDependencies { .. })
                    if function == Function::Count => {}
                Err(error) => return Err(error),
            }
        }
        let auto = self.document.schemas[&column.schema].fields[&column.field].field_type
            == FieldType::Auto;
        range_result(function, &numbers, &dates, auto)
    }
}

fn range_result(
    function: Function,
    numbers: &[f64],
    dates: &[Date],
    auto: bool,
) -> Result<CalculatedValue, CalculationFailure> {
    if function == Function::Count {
        return number_result(value_count(numbers.len() + dates.len()))
            .map(CalculatedValue::Number);
    }
    if !dates.is_empty() {
        return date_extremum(function, dates, numbers.is_empty()).map(CalculatedValue::Date);
    }
    if numbers.is_empty() && function != Function::Sum {
        return empty_aggregate(function, auto).map(CalculatedValue::Number);
    }
    number_result(match function {
        Function::Sum => exact_sum(numbers.iter().copied()),
        Function::Average => average(numbers),
        Function::Min => numbers.iter().copied().fold(f64::INFINITY, f64::min),
        Function::Max => numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        Function::Count => unreachable!("COUNT handles numbers and dates together"),
    })
    .map(CalculatedValue::Number)
}

fn date_extremum(
    function: Function,
    dates: &[Date],
    only_dates: bool,
) -> Result<Date, CalculationFailure> {
    if !only_dates {
        return Err(CalculationFailure::TypeMismatch);
    }
    match function {
        Function::Min => dates.iter().min(),
        Function::Max => dates.iter().max(),
        _ => None,
    }
    .copied()
    .ok_or(CalculationFailure::TypeMismatch)
}

fn empty_aggregate(
    function: Function,
    auto: bool,
) -> Result<tachiko_semantic_core::Number, CalculationFailure> {
    match (auto, function) {
        (false, _) => Err(CalculationFailure::EmptyAggregate),
        (true, Function::Average) => Err(CalculationFailure::DivisionByZero),
        (true, _) => Ok(tachiko_semantic_core::Number::default()),
    }
}

use std::collections::BTreeSet;

/// Resolve direct and positional cell dependencies, excluding collection-wide reads.
#[must_use]
pub fn extract_cell_dependencies(
    document: &Document,
    owner: &FieldRef,
    expression: &Expression,
) -> BTreeSet<FieldRef> {
    let mut references = super::direct_references(owner, expression);
    for (column, first, last, _) in expression.range_uses() {
        references.extend(cells(document, column, first, last));
    }
    references
}

/// Extract the deterministic static dependency set from a bound expression.
///
/// Same-row references resolve against `owner`, and a column total expands to
/// that column on every entity of the document's current schema, so the set is
/// exactly the stable value nodes the formula reads. Because a column total's
/// expansion follows current row membership, retained incremental state
/// re-extracts it whenever a row of that schema changes.
#[must_use]
pub fn extract_dependencies(
    document: &Document,
    owner: &FieldRef,
    expression: &Expression,
) -> BTreeSet<FieldRef> {
    let mut dependencies = extract_cell_dependencies(document, owner, expression);
    for column in expression.column_totals() {
        for (entity_id, entity) in &document.entities {
            if entity.schema == column.schema {
                dependencies.insert(FieldRef::new(entity_id.clone(), column.field.clone()));
            }
        }
    }
    dependencies
}
