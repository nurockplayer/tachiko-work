mod column_aggregation;
mod condition_operands;
mod conditional;
mod criterion_index_cell;
mod decimal_carry;
mod failed_reference_columns;
mod lookup;
mod lookup_key;
mod pending_branches;
mod sum_partials;
mod typed_functions;

use std::collections::BTreeSet;

use tachiko_semantic_core::{
    ColumnAggregateFunction, ColumnCriterion, ColumnRef, ComparisonOperator, ConditionalAggregate,
    CriterionCell, CriterionKey, Date, DatePartKind, Document, EntityId, Expression, FieldRef,
    FieldType, Number, Value,
};

use crate::{CalculatedValue, CalculationFailure, FailureMap, ValueStore};

pub(crate) use column_aggregation::ColumnCache;
#[cfg(test)]
use conditional_walks::{bypass_caches, record_row, record_walk};
use criterion_index_cell::criterion_cell;

use lookup::LookupOperands;

/// In a normal build the walk counters and the forced-walk switch do not exist.
#[cfg(not(test))]
const fn bypass_caches() -> bool {
    false
}
#[cfg(not(test))]
const fn record_row() {}
#[cfg(not(test))]
const fn record_walk(_candidates: bool) {}

pub(crate) struct Evaluation<'a, V: ValueStore> {
    pub(crate) document: &'a Document,
    pub(crate) owner: &'a FieldRef,
    pub(crate) values: &'a V,
    // Conditional aggregates memoise their result and index their criteria
    // columns as the pass goes, so the cache is this evaluation's alone.
    pub(crate) columns: &'a mut ColumnCache,
}

impl<V: ValueStore> Evaluation<'_, V> {
    pub(crate) fn calculated(
        &mut self,
        expression: &Expression,
    ) -> Result<CalculatedValue, CalculationFailure> {
        match expression {
            Expression::TextLiteral(_)
            | Expression::TextFormat { .. }
            | Expression::DateConstructor(_)
            | Expression::RangeAggregate { .. } => self.calculated_typed(expression),
            Expression::Reference(reference) | Expression::AnchoredReference(reference) => {
                self.calculated_reference(reference)
            }
            Expression::SameRowReference(field) | Expression::AnchoredSameRowReference(field) => {
                self.calculated_reference(&FieldRef::new(self.owner.entity.clone(), field.clone()))
            }
            Expression::If {
                condition,
                then_value,
                else_value,
            } => {
                let condition = self.condition(condition)?;
                self.calculated(if condition { then_value } else { else_value })
            }
            Expression::IfError { value, fallback } => self.calculated(value).or_else(|failure| {
                if super::cell_failure::is_catchable(&failure) {
                    self.calculated(fallback)
                } else {
                    Err(failure)
                }
            }),
            Expression::Compare { .. }
            | Expression::And(_)
            | Expression::Or(_)
            | Expression::Not(_)
            | Expression::IsBlank(_) => self.condition(expression).map(CalculatedValue::Boolean),
            Expression::Add { left, right } | Expression::Subtract { left, right } => {
                let left = arithmetic_operand(self.calculated(left)?)?;
                let right = arithmetic_operand(self.calculated(right)?)?;
                let subtract = matches!(expression, Expression::Subtract { .. });
                typed_functions::add_subtract(left, right, subtract)
            }
            _ => self
                .number_expression(expression)
                .map(CalculatedValue::Number),
        }
    }

    fn calculated_reference(
        &self,
        reference: &FieldRef,
    ) -> Result<CalculatedValue, CalculationFailure> {
        if let Some(value) = self.values.calculated_value(reference) {
            return Ok(value.clone());
        }
        match self.document.entities[&reference.entity]
            .fields
            .get(&reference.field)
        {
            Some(Value::Text(text)) => Ok(CalculatedValue::Text(text.clone())),
            Some(Value::Boolean(value)) => Ok(CalculatedValue::Boolean(*value)),
            None if super::field_type(self.document, reference) == Some(&FieldType::Auto) => {
                Ok(CalculatedValue::Number(Number::default()))
            }
            _ => self.reference(reference).map(CalculatedValue::Number),
        }
    }

    // Static dependencies still govern scheduling, cycles, and invalidation.
    // Failure propagation follows only the branches that are actually read;
    // a column read names its first failed cell in entity order. The
    // differential oracle keeps this expanded per-formula form.
    #[cfg(test)]
    pub(crate) fn required_references(
        &mut self,
        expression: &Expression,
        failures: &FailureMap,
    ) -> BTreeSet<FieldRef> {
        let mut references = BTreeSet::new();
        let mut pending = vec![expression];
        while let Some(node) = pending.pop() {
            match node {
                Expression::Reference(reference) | Expression::AnchoredReference(reference) => {
                    references.insert(reference.clone());
                }
                Expression::SameRowReference(field)
                | Expression::AnchoredSameRowReference(field) => {
                    references.insert(FieldRef::new(self.owner.entity.clone(), field.clone()));
                }
                Expression::ColumnTotal(column) | Expression::ColumnAggregate { column, .. } => {
                    references.extend(first_failed_cell(self.document, column, failures));
                }
                // A conditional aggregate reads every cell of every column it
                // names, matched row or not, so any failed contributor fails
                // the formula. That is stricter than Excel and visible.
                Expression::ColumnConditional {
                    aggregate,
                    criteria,
                } => {
                    if let ConditionalAggregate::Sum(column)
                    | ConditionalAggregate::Average(column) = aggregate.as_ref()
                    {
                        references.extend(first_failed_cell(self.document, column, failures));
                    }
                    for criterion in criteria {
                        references.extend(first_failed_cell(
                            self.document,
                            &criterion.column,
                            failures,
                        ));
                        if let Some(expression) = &criterion.value {
                            match expression.as_ref() {
                                Expression::Reference(reference)
                                | Expression::AnchoredReference(reference) => {
                                    references.insert(reference.clone());
                                }
                                Expression::SameRowReference(field)
                                | Expression::AnchoredSameRowReference(field) => {
                                    references.insert(FieldRef::new(
                                        self.owner.entity.clone(),
                                        field.clone(),
                                    ));
                                }
                                other => pending.push(other),
                            }
                        }
                    }
                }
                Expression::Lookup {
                    key,
                    key_column,
                    result_column,
                    if_missing,
                    rows,
                } => {
                    pending.push(key);
                    for column in [key_column, result_column] {
                        let failed = match rows {
                            Some((first, last)) => {
                                crate::range_aggregate::cells(self.document, column, *first, *last)
                                    .find(|cell| failures.contains_key(cell))
                            }
                            None => first_failed_cell(self.document, column, failures),
                        };
                        references.extend(failed);
                    }
                    if let Some(value) = if_missing {
                        if matches!(self.lookup_row(key, key_column, *rows), Ok(None)) {
                            pending.push(value);
                        }
                    }
                }
                Expression::If {
                    condition,
                    then_value,
                    else_value,
                } => {
                    pending.push(condition);
                    if let Ok(condition) = self.condition(condition) {
                        pending.push(if condition { then_value } else { else_value });
                    }
                }
                Expression::IfError { value, fallback } => {
                    pending.push(value);
                    if self
                        .calculated(value)
                        .is_err_and(|failure| super::cell_failure::is_catchable(&failure))
                    {
                        pending.push(fallback);
                    }
                }
                // ISBLANK observes presence, not the referenced calculated value.
                Expression::IsBlank(_) => {}
                _ => pending.extend(node.children().into_iter().rev()),
            }
        }
        references
    }

    /// The failed references the expression actually reads: the same branch
    /// rules as the expanded reference walk, but its columns answered from the
    /// pass cache instead of expanded per cell.
    pub(crate) fn failed_required_references(
        &mut self,
        expression: &Expression,
        failures: &FailureMap,
        cell_failures: &super::CellFailures,
    ) -> BTreeSet<FieldRef> {
        let is_failed = |reference: &FieldRef| {
            failures.contains_key(reference) || cell_failures.contains_key(reference)
        };
        let mut references = BTreeSet::new();
        let mut pending = vec![expression];
        while let Some(node) = pending.pop() {
            match node {
                Expression::Reference(reference) | Expression::AnchoredReference(reference) => {
                    references.extend(is_failed(reference).then(|| reference.clone()));
                }
                Expression::SameRowReference(field)
                | Expression::AnchoredSameRowReference(field) => {
                    let reference = FieldRef::new(self.owner.entity.clone(), field.clone());
                    references.extend(is_failed(&reference).then_some(reference));
                }
                Expression::ColumnTotal(column) | Expression::ColumnAggregate { column, .. } => {
                    references.extend(self.columns.entry(column).first_failed.iter().cloned());
                }
                Expression::ColumnConditional {
                    aggregate,
                    criteria,
                } => self.failed_conditional(aggregate, criteria, &mut pending, &mut references),
                Expression::Lookup { .. } => self.failed_lookup(
                    LookupOperands::from_expression(node),
                    &mut pending,
                    &mut references,
                    is_failed,
                ),
                Expression::If {
                    condition,
                    then_value,
                    else_value,
                } => self.queue_if(condition, then_value, else_value, &mut pending),
                Expression::IfError { value, fallback } => {
                    self.queue_if_error(value, fallback, &mut pending);
                }
                // ISBLANK observes presence, not the referenced calculated value.
                Expression::IsBlank(_) => {}
                _ => pending.extend(node.children().into_iter().rev()),
            }
        }
        references
    }

    pub(crate) fn number(&mut self, expression: &Expression) -> Result<Number, CalculationFailure> {
        match arithmetic_operand(self.calculated(expression)?)? {
            CalculatedValue::Number(number) => Ok(number),
            CalculatedValue::Date(_) | CalculatedValue::Text(_) | CalculatedValue::Boolean(_) => {
                Err(CalculationFailure::TypeMismatch)
            }
        }
    }

    fn number_expression(&mut self, expression: &Expression) -> Result<Number, CalculationFailure> {
        match expression {
            Expression::Number(number) => Ok(*number),
            Expression::DeletedReference {} => Err(CalculationFailure::DeletedReference),
            Expression::Reference(reference) | Expression::AnchoredReference(reference) => {
                self.reference(reference)
            }
            Expression::SameRowReference(field) | Expression::AnchoredSameRowReference(field) => {
                self.reference(&FieldRef::new(self.owner.entity.clone(), field.clone()))
            }
            Expression::If {
                condition,
                then_value,
                else_value,
            } => self.number_if(condition, then_value, else_value),
            Expression::IfError { value, fallback } => self.number_if_error(value, fallback),
            Expression::ColumnTotal(column) => self.column_total(column),
            Expression::ColumnAggregate { function, column } => {
                self.column_aggregate(*function, column)
            }
            Expression::ColumnConditional {
                aggregate,
                criteria,
            } => self.conditional(aggregate, criteria),
            Expression::DatePart { .. } | Expression::Weekday { .. } | Expression::Days { .. } => {
                self.date_number(expression)
            }
            Expression::Lookup { .. } => {
                self.lookup_number(LookupOperands::from_expression(expression))
            }
            _ => self.numeric_operator(expression),
        }
    }

    fn number_if(
        &mut self,
        condition: &Expression,
        then_value: &Expression,
        else_value: &Expression,
    ) -> Result<Number, CalculationFailure> {
        let condition = self.condition(condition)?;
        self.number(if condition { then_value } else { else_value })
    }

    fn number_if_error(
        &mut self,
        value: &Expression,
        fallback: &Expression,
    ) -> Result<Number, CalculationFailure> {
        self.number(value).or_else(|failure| {
            if super::cell_failure::is_catchable(&failure) {
                self.number(fallback)
            } else {
                Err(failure)
            }
        })
    }

    fn column_total(&mut self, column: &ColumnRef) -> Result<Number, CalculationFailure> {
        // Blank cells are skipped, and the pass cache added the values
        // in entity order, so the total is bit-identical to a walk.
        let values = self.columns.entry(column);
        if let Some(reference) = &values.first_missing {
            return Err(CalculationFailure::FailedDependencies {
                dependencies: BTreeSet::from([reference.clone()]),
            });
        }
        number_result(values.total)
    }

    fn column_aggregate(
        &mut self,
        function: ColumnAggregateFunction,
        column: &ColumnRef,
    ) -> Result<Number, CalculationFailure> {
        let values = self.columns.entry(column);
        if let Some(reference) = &values.first_missing {
            return Err(CalculationFailure::FailedDependencies {
                dependencies: BTreeSet::from([reference.clone()]),
            });
        }
        let count = value_count(values.present.len());
        if values.present.is_empty() && function != ColumnAggregateFunction::Count {
            return Err(CalculationFailure::EmptyAggregate);
        }
        number_result(match function {
            ColumnAggregateFunction::Average => average(&values.present),
            ColumnAggregateFunction::Count => count,
            ColumnAggregateFunction::Minimum => {
                values.present.iter().copied().fold(f64::INFINITY, f64::min)
            }
            ColumnAggregateFunction::Maximum => values
                .present
                .iter()
                .copied()
                .fold(f64::NEG_INFINITY, f64::max),
        })
    }

    fn numeric_operator(&mut self, expression: &Expression) -> Result<Number, CalculationFailure> {
        match expression {
            Expression::Round { value, digits } => round(self.number(value)?, *digits),
            Expression::Abs(value) => number_result(self.number(value)?.get().abs()),
            Expression::RoundUp { value, digits } => {
                directed_round(self.number(value)?, *digits, true)
            }
            Expression::RoundDown { value, digits } => {
                directed_round(self.number(value)?, *digits, false)
            }
            Expression::Add { left, right } => {
                self.binary(left, right, |left, right| number_result(left + right))
            }
            Expression::Subtract { left, right } => {
                self.binary(left, right, |left, right| number_result(left - right))
            }
            Expression::Multiply { left, right } => {
                self.binary(left, right, |left, right| number_result(left * right))
            }
            Expression::Divide { left, right } => self.binary(left, right, divide),
            Expression::Minimum { left, right } => {
                self.binary(left, right, |left, right| number_result(left.min(right)))
            }
            Expression::Maximum { left, right } => {
                self.binary(left, right, |left, right| number_result(left.max(right)))
            }
            _ => Err(CalculationFailure::TypeMismatch),
        }
    }

    pub(super) fn criterion_cell<'a>(
        &'a self,
        entity: &'a tachiko_semantic_core::Entity,
        field: &tachiko_semantic_core::FieldId,
    ) -> Result<Option<CriterionCell<'a>>, CalculationFailure> {
        let Some(value) = entity.fields.get(field) else {
            return Ok(None);
        };
        let cell = criterion_cell(value, &entity.id, field, self.values).map_err(|reference| {
            CalculationFailure::FailedDependencies {
                dependencies: BTreeSet::from([reference]),
            }
        })?;
        cell.map(Some).ok_or(CalculationFailure::TypeMismatch)
    }

    fn binary(
        &mut self,
        left: &Expression,
        right: &Expression,
        operation: impl FnOnce(f64, f64) -> Result<Number, CalculationFailure>,
    ) -> Result<Number, CalculationFailure> {
        let left = self.number(left)?;
        let right = self.number(right)?;
        operation(left.get(), right.get())
    }

    fn date_number(&self, expression: &Expression) -> Result<Number, CalculationFailure> {
        match expression {
            Expression::DatePart { part, operand } => {
                let date = self.date(operand)?;
                number_result(f64::from(match part {
                    DatePartKind::Year => date.year(),
                    DatePartKind::Month => u16::from(date.month()),
                    DatePartKind::Day => u16::from(date.day()),
                }))
            }
            Expression::Weekday {
                operand,
                return_type,
            } => weekday_number(self.date(operand)?, *return_type),
            Expression::Days { end, start } => number_result(f64::from(
                days_from_civil(self.date(end)?) - days_from_civil(self.date(start)?),
            )),
            _ => unreachable!("only date functions reach date evaluation"),
        }
    }

    fn reference_operand(&self, operand: &Expression) -> Result<FieldRef, CalculationFailure> {
        match operand {
            Expression::DeletedReference {} => Err(CalculationFailure::DeletedReference),
            Expression::Reference(reference) | Expression::AnchoredReference(reference) => {
                Ok(reference.clone())
            }
            Expression::SameRowReference(field) | Expression::AnchoredSameRowReference(field) => {
                Ok(FieldRef::new(self.owner.entity.clone(), field.clone()))
            }
            _ => Err(CalculationFailure::TypeMismatch),
        }
    }

    fn date(&self, operand: &Expression) -> Result<Date, CalculationFailure> {
        let reference = self.reference_operand(operand)?;
        if let Some(value) = self.values.calculated_value(&reference) {
            return match value {
                CalculatedValue::Date(date) => Ok(*date),
                CalculatedValue::Number(_)
                | CalculatedValue::Text(_)
                | CalculatedValue::Boolean(_) => Err(CalculationFailure::TypeMismatch),
            };
        }
        match self
            .document
            .entities
            .get(&reference.entity)
            .and_then(|entity| entity.fields.get(&reference.field))
        {
            Some(Value::Date(date)) => Ok(*date),
            Some(Value::Formula(_)) | None => Err(CalculationFailure::FailedDependencies {
                dependencies: BTreeSet::from([reference]),
            }),
            Some(_) => Err(CalculationFailure::TypeMismatch),
        }
    }

    fn reference(&self, reference: &FieldRef) -> Result<Number, CalculationFailure> {
        if let Some(value) = self.values.number_value(reference) {
            return Ok(*value);
        }
        if self
            .document
            .entities
            .get(&reference.entity)
            .is_some_and(|entity| {
                !entity.fields.contains_key(&reference.field)
                    && self
                        .document
                        .schemas
                        .get(&entity.schema)
                        .and_then(|schema| schema.fields.get(&reference.field))
                        .is_some_and(|field| {
                            field.field_type == FieldType::Number && !field.required
                        })
            })
        {
            return Ok(Number::default());
        }
        Err(CalculationFailure::FailedDependencies {
            dependencies: BTreeSet::from([reference.clone()]),
        })
    }

    fn condition(&mut self, expression: &Expression) -> Result<bool, CalculationFailure> {
        match expression {
            Expression::Compare {
                operator,
                left,
                right,
            } => self.compare_condition(*operator, left, right),
            Expression::And(arguments) => self.fold_conditions(arguments, true),
            Expression::Or(arguments) => self.fold_conditions(arguments, false),
            Expression::Not(value) => self.condition(value).map(|value| !value),
            Expression::IsBlank(value) => {
                let reference = self.reference_operand(value)?;
                Ok(self
                    .document
                    .entities
                    .get(&reference.entity)
                    .is_some_and(|entity| !entity.fields.contains_key(&reference.field)))
            }
            _ => match self.calculated(expression)? {
                CalculatedValue::Boolean(value) => Ok(value),
                CalculatedValue::Number(number) => Ok(number.get() != 0.0),
                CalculatedValue::Date(_) => Ok(true),
                CalculatedValue::Text(_) => Err(CalculationFailure::TypeMismatch),
            },
        }
    }
}

fn weekday_number(date: Date, return_type: u8) -> Result<Number, CalculationFailure> {
    let sunday = (days_from_civil(date) + 4).rem_euclid(7);
    let result = match return_type {
        1 => sunday + 1,
        2 => (sunday + 6) % 7 + 1,
        3 => (sunday + 6) % 7,
        _ => return Err(CalculationFailure::TypeMismatch),
    };
    number_result(f64::from(result))
}

fn arithmetic_operand(value: CalculatedValue) -> Result<CalculatedValue, CalculationFailure> {
    match value {
        CalculatedValue::Text(text) => {
            let text = text.trim_matches(' ');
            if !text
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'+' | b'-' | b'.' | b'e' | b'E'))
            {
                return Err(CalculationFailure::TypeMismatch);
            }
            let number = text
                .parse::<f64>()
                .map_err(|_| CalculationFailure::TypeMismatch)?;
            number_result(number).map(CalculatedValue::Number)
        }
        CalculatedValue::Boolean(value) => {
            number_result(f64::from(u8::from(value))).map(CalculatedValue::Number)
        }
        CalculatedValue::Date(_) | CalculatedValue::Number(_) => Ok(value),
    }
}

fn compare(
    operator: ComparisonOperator,
    left: Option<&CalculatedValue>,
    right: Option<&CalculatedValue>,
) -> Result<bool, CalculationFailure> {
    fn blank_order(value: &CalculatedValue) -> Option<std::cmp::Ordering> {
        use std::cmp::Ordering::{Equal, Less};
        match value {
            CalculatedValue::Number(number) => Some(Number::default().cmp(number)),
            CalculatedValue::Boolean(value) => Some(false.cmp(value)),
            CalculatedValue::Text(text) => Some(if text.is_empty() { Equal } else { Less }),
            CalculatedValue::Date(_) => None,
        }
    }
    let ordering = match (left, right) {
        (None, None) => Some(std::cmp::Ordering::Equal),
        (None, Some(right)) => blank_order(right),
        (Some(left), None) => blank_order(left).map(std::cmp::Ordering::reverse),
        (Some(CalculatedValue::Number(left)), Some(CalculatedValue::Number(right))) => {
            Some(left.cmp(right))
        }
        (Some(CalculatedValue::Boolean(left)), Some(CalculatedValue::Boolean(right))) => {
            Some(left.cmp(right))
        }
        (Some(CalculatedValue::Date(left)), Some(CalculatedValue::Date(right))) => {
            Some(left.cmp(right))
        }
        (Some(CalculatedValue::Text(_)), Some(CalculatedValue::Text(_))) => {
            return Err(CalculationFailure::TypeMismatch);
        }
        (Some(_), Some(_)) => None,
    };
    compare_order(operator, ordering)
}

fn compare_order(
    operator: ComparisonOperator,
    order: Option<std::cmp::Ordering>,
) -> Result<bool, CalculationFailure> {
    use std::cmp::Ordering::{Equal, Greater, Less};
    Ok(match operator {
        ComparisonOperator::Equal => order == Some(Equal),
        ComparisonOperator::NotEqual => order != Some(Equal),
        ComparisonOperator::Less => order.ok_or(CalculationFailure::TypeMismatch)? == Less,
        ComparisonOperator::LessOrEqual => {
            order.ok_or(CalculationFailure::TypeMismatch)? != Greater
        }
        ComparisonOperator::Greater => order.ok_or(CalculationFailure::TypeMismatch)? == Greater,
        ComparisonOperator::GreaterOrEqual => {
            order.ok_or(CalculationFailure::TypeMismatch)? != Less
        }
    })
}

// Howard Hinnant's civil-date algorithm, with an arbitrary 1970-01-01 epoch.
#[must_use]
pub fn days_from_civil(date: Date) -> i32 {
    let mut year = i32::from(date.year());
    let month = i32::from(date.month());
    if month <= 2 {
        year -= 1;
    }
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let shifted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * shifted_month + 2) / 5 + i32::from(date.day()) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn shift_date(date: Date, offset: f64) -> Result<Date, CalculationFailure> {
    if offset.fract() != 0.0 {
        return Err(CalculationFailure::TypeMismatch);
    }
    let day = f64::from(days_from_civil(date)) + offset;
    if !(-719_162.0..=2_932_896.0).contains(&day) {
        return Err(CalculationFailure::NonFiniteResult);
    }
    #[allow(
        clippy::cast_possible_truncation,
        reason = "The whole-day offset keeps the day integral, and the civil-day bounds fit in i32"
    )]
    let day = day as i32 + 719_468;
    let era = day.div_euclid(146_097);
    let day_of_era = day - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i32::from(month <= 2);
    Date::new(
        u16::try_from(year).map_err(|_| CalculationFailure::NonFiniteResult)?,
        u8::try_from(month).map_err(|_| CalculationFailure::NonFiniteResult)?,
        u8::try_from(day).map_err(|_| CalculationFailure::NonFiniteResult)?,
    )
    .map_err(|_| CalculationFailure::NonFiniteResult)
}

/// The first cell of `column`, in entity order, that already carries a failure.
#[cfg(test)]
fn first_failed_cell(
    document: &Document,
    column: &ColumnRef,
    failures: &FailureMap,
) -> Option<FieldRef> {
    crate::column_cells(document, column).find(|cell| failures.contains_key(cell))
}

/// Merge two entity-id lists, each already in entity order, keeping that order.
/// A cell carries at most one key per kind, so the lists never share an id.
fn merge_ids(left: &[EntityId], right: &[EntityId]) -> Vec<EntityId> {
    use std::cmp::Ordering;

    let mut merged = Vec::with_capacity(left.len() + right.len());
    let (mut left_index, mut right_index) = (0_usize, 0_usize);
    while left_index < left.len() || right_index < right.len() {
        let ordering = match (left.get(left_index), right.get(right_index)) {
            (Some(left_id), Some(right_id)) => left_id.cmp(right_id),
            (Some(_), None) => Ordering::Less,
            (None, _) => Ordering::Greater,
        };
        if ordering != Ordering::Greater {
            merged.push(left[left_index].clone());
            left_index += 1;
        }
        if ordering != Ordering::Less {
            merged.push(right[right_index].clone());
            right_index += 1;
        }
    }
    merged
}

fn divide(left: f64, right: f64) -> Result<Number, CalculationFailure> {
    if right == 0.0 {
        Err(CalculationFailure::DivisionByZero)
    } else {
        number_result(left / right)
    }
}

fn round(value: Number, digits: u8) -> Result<Number, CalculationFailure> {
    if digits > 10 {
        return Err(CalculationFailure::TypeMismatch);
    }
    let value = value.get();
    // Integral binary64 values already satisfy every supported precision.
    if value.fract() == 0.0 {
        return number_result(value);
    }
    number_result(round_decimal(value, usize::from(digits), None))
}

fn directed_round(value: Number, digits: u8, away: bool) -> Result<Number, CalculationFailure> {
    if digits > 10 {
        return Err(CalculationFailure::TypeMismatch);
    }
    let value = value.get();
    if value.fract() == 0.0 {
        return number_result(value);
    }
    number_result(round_decimal(value, usize::from(digits), Some(away)))
}

/// Round half away from zero on the decimal the user sees, not on the binary64
/// product: `1.005 * 100.0` is `100.49999999999999`, which would round down,
/// while spreadsheets give `ROUND(1.005, 2) = 1.01`. Rust's `Display` prints
/// the shortest decimal that round-trips to the same binary64 value, so the
/// digit after the kept places decides, then the result is parsed back.
fn round_decimal(value: f64, digits: usize, directed: Option<bool>) -> f64 {
    let text = format!("{}", value.abs());
    let (integer, fraction) = text.split_once('.').unwrap_or((text.as_str(), ""));
    if fraction.len() <= digits {
        return value;
    }
    let mut kept = integer
        .bytes()
        .chain(fraction.bytes().take(digits))
        .collect::<Vec<_>>();
    let increment = match directed {
        None => fraction.as_bytes()[digits] >= b'5',
        Some(away) => {
            away && fraction.as_bytes()[digits..]
                .iter()
                .any(|digit| *digit != b'0')
        }
    };
    if increment {
        decimal_carry::increment_digits(&mut kept);
    }
    let (whole, places) = kept.split_at(kept.len() - digits);
    let mut rounded = String::from_utf8_lossy(whole).into_owned();
    if !places.is_empty() {
        rounded.push('.');
        rounded.push_str(&String::from_utf8_lossy(places));
    }
    let magnitude = rounded
        .parse::<f64>()
        .expect("ASCII decimal digits always parse");
    if magnitude == 0.0 {
        0.0
    } else {
        magnitude.copysign(value)
    }
}

/// The exactly rounded sum over the count, so cancelling values keep their
/// remainder. A sum beyond f64 is taken again in two parts: values that scale
/// exactly are summed at 2^-64 (the count stays below 2^64, so this part
/// cannot overflow), and the rest unscaled, so tiny values are not lost.
///
/// Callers supply a nonempty slice of finite values.
#[must_use]
pub fn average(values: &[f64]) -> f64 {
    let count = value_count(values.len());
    let sum = exact_sum(values.iter().copied());
    if sum.is_finite() {
        return sum / count;
    }
    let scale = 2f64.powi(64);
    let exact = f64::MIN_POSITIVE * scale;
    let large = exact_sum(
        values
            .iter()
            .filter(|value| value.abs() >= exact)
            .map(|value| value / scale),
    );
    let small = exact_sum(values.iter().copied().filter(|value| value.abs() < exact));
    // Unscale before dividing whenever that cannot overflow, so a large part
    // that cancels to a tiny remainder does not underflow in the division.
    let large = if large.abs() < f64::MAX / scale {
        large * scale / count
    } else {
        large / count * scale
    };
    large + small / count
}

// Columns hold far fewer than 2^32 rows, so the count converts exactly.
pub(super) fn value_count(len: usize) -> f64 {
    f64::from(u32::try_from(len).unwrap_or(u32::MAX))
}

/// Shewchuk's exact summation with a correctly rounded result (the algorithm
/// of Python's `math.fsum`): non-overlapping partials hold the sum exactly.
/// A non-finite result means the sum left f64.
#[must_use]
#[allow(
    clippy::float_cmp,
    reason = "Only an exactly zero residual can be discarded"
)]
pub fn exact_sum(values: impl Iterator<Item = f64>) -> f64 {
    let mut partials: Vec<f64> = Vec::new();
    for mut value in values {
        let mut kept = 0;
        for index in 0..partials.len() {
            let mut partial = partials[index];
            if value.abs() < partial.abs() {
                std::mem::swap(&mut value, &mut partial);
            }
            let high = value + partial;
            let low = partial - (high - value);
            if low != 0.0 {
                partials[kept] = low;
                kept += 1;
            }
            value = high;
        }
        if !value.is_finite() {
            // The sum left f64. Its NaN error terms would otherwise be kept
            // and grow the partials with every later value.
            return value;
        }
        partials.truncate(kept);
        partials.push(value);
    }
    sum_partials::finish_sum(partials)
}

// The first key is always the cell's own typed key. SUMIF's additional
// numeric key for numeric text is deliberately excluded from exact lookup.
fn exact_key(cell: CriterionCell<'_>) -> CriterionKey {
    cell.keys()
        .into_iter()
        .next()
        .expect("a scalar cell has its own typed key")
}

pub(super) fn number_result(value: f64) -> Result<Number, CalculationFailure> {
    Number::new(value).map_err(|_| CalculationFailure::NonFiniteResult)
}

#[cfg(test)]
mod conditional_tests;

/// Counts the rows a conditional walk reads and which walk ran, so a test can
/// bound one calculation's work and prove the path it took.
#[cfg(test)]
mod conditional_walks;

#[cfg(test)]
thread_local! {
    static LOOKUP_INDEX_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod lookup_tests;
