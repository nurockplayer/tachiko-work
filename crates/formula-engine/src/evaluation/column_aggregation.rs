use std::borrow::{Borrow, Cow};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use tachiko_semantic_core::{
    ColumnCriterion, ColumnRef, ComparisonOperator, ConditionalAggregate, CriterionCell,
    CriterionKey, CriterionTest, CriterionTestKey, Document, Entity, EntityId, Expression,
    FieldRef, Number,
};

use crate::range_aggregate;
use crate::{CalculationFailure, CellFailures, FailureMap, ValueStore, column_cells};

#[cfg(test)]
use super::LOOKUP_INDEX_BUILDS;
use super::conditional::{ConditionalCriteria, reduce};
use super::{
    Evaluation, bypass_caches, criterion_cell, lookup_key, merge_ids, record_row, record_walk,
};

#[cfg(test)]
mod tests;

/// One pass's read of one column, in entity order.
pub(super) struct ColumnValues {
    /// The column's first failed dependency in entity order.
    pub(super) first_failed: Option<FieldRef>,
    /// The first published Auto error, checked during lookup evaluation.
    pub(super) first_cell_error: Option<FieldRef>,
    /// The first cell with no entry in the pass's value map.
    pub(super) first_missing: Option<FieldRef>,
    /// The present values, in entity order.
    pub(super) present: Vec<f64>,
    /// The plain running sum of `present` in that same order.
    pub(super) total: f64,
}

/// One conditional criterion column's index for this pass.
struct CriterionIndex {
    /// The entities filed under each cell key, in entity order.
    entries: BTreeMap<CriterionKey, Vec<EntityId>>,
    /// A cell whose match cannot be decided from its key: the full walk.
    scan: bool,
}

/// The memo identity of one conditional aggregate. The rows a conditional
/// matches depend on the aggregate and on each criterion's column and resolved
/// test, never on the formula that computes it.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct ConditionalKey {
    aggregate: AggregateKey,
    criteria: Vec<(ColumnRef, CriterionTestKey)>,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum AggregateKey {
    Count,
    Sum(ColumnRef),
    Average(ColumnRef),
}

type LookupScope = (ColumnRef, Option<(u32, u32)>);

#[derive(Default)]
struct LookupColumn {
    index: Option<LookupIndex>,
    first_error: Option<Result<(), FieldRef>>,
    first_failed: Option<Result<(), FieldRef>>,
}

#[derive(Default)]
pub(super) struct LookupIndex {
    text: LookupTextIndex,
    other: BTreeMap<CriterionKey, EntityId>,
}

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
struct SharedText(Rc<String>);

impl Borrow<str> for SharedText {
    fn borrow(&self) -> &str {
        self.0.as_str()
    }
}

#[derive(Default)]
struct LookupTextIndex {
    owned: BTreeMap<String, EntityId>,
    shared: BTreeMap<SharedText, EntityId>,
}

impl LookupTextIndex {
    fn get_key_value(&self, key: &str) -> Option<(&str, &EntityId)> {
        if self.shared.is_empty() {
            self.owned
                .get_key_value(key)
                .map(|(text, id)| (text.as_str(), id))
        } else {
            self.shared
                .get_key_value(key)
                .map(|(text, id)| (text.borrow(), id))
        }
    }

    fn share(&mut self, pool: &mut BTreeSet<SharedText>) {
        for (text, id) in std::mem::take(&mut self.owned) {
            self.shared.insert(intern_text_key(text, pool), id);
        }
    }
}

impl LookupIndex {
    fn insert(
        &mut self,
        key: CriterionKey,
        id: &EntityId,
        text_keys: Option<&mut BTreeSet<SharedText>>,
    ) {
        match (key, text_keys) {
            (CriterionKey::Text(text), Some(text_keys)) => {
                self.text
                    .shared
                    .entry(intern_text_key(text, text_keys))
                    .or_insert_with(|| id.clone());
            }
            (CriterionKey::Text(text), None) => {
                self.text.owned.entry(text).or_insert_with(|| id.clone());
            }
            (key, _) => {
                self.other.entry(key).or_insert_with(|| id.clone());
            }
        }
    }

    pub(super) fn get(&self, key: &CriterionKey) -> Option<&EntityId> {
        match key {
            CriterionKey::Text(text) => self.text.get_key_value(text).map(|(_, id)| id),
            _ => self.other.get(key),
        }
    }
}

fn intern_text_key(text: String, text_keys: &mut BTreeSet<SharedText>) -> SharedText {
    if let Some(shared) = text_keys.get(text.as_str()) {
        shared.clone()
    } else {
        let shared = SharedText(Rc::new(text));
        text_keys.insert(shared.clone());
        shared
    }
}

impl AggregateKey {
    fn new(aggregate: &ConditionalAggregate) -> Self {
        match aggregate {
            ConditionalAggregate::Count => Self::Count,
            ConditionalAggregate::Sum(column) => Self::Sum(column.clone()),
            ConditionalAggregate::Average(column) => Self::Average(column.clone()),
        }
    }
}

/// One calculation pass's read of each column, filled on first use.
///
/// A column's formula members are its static dependencies, so all of them have
/// resolved before the first reader of the column is ready, and nothing writes
/// to them later in the pass: an entry cannot go stale. A retained update reads
/// the same invariant from the other side, where members outside the dirty set
/// are already resolved.
#[derive(Default)]
pub(crate) struct ColumnCache {
    entries: BTreeMap<ColumnRef, ColumnValues>,
    indexes: BTreeMap<ColumnRef, CriterionIndex>,
    conditionals: BTreeMap<ConditionalKey, Result<Number, CalculationFailure>>,
    lookup_columns: BTreeMap<LookupScope, LookupColumn>,
    lookup_text_keys: BTreeMap<ColumnRef, BTreeSet<SharedText>>,
}

impl ColumnCache {
    /// One criterion column's key index, built at most once per pass, in entity
    /// order and under the same schema filter the row walk applies.
    fn criterion_index(
        &mut self,
        document: &Document,
        values: &impl ValueStore,
        column: &ColumnRef,
    ) {
        if self.indexes.contains_key(column) {
            return;
        }
        let mut index = CriterionIndex {
            entries: BTreeMap::new(),
            scan: false,
        };
        for (entity_id, entity) in &document.entities {
            if entity.schema != column.schema {
                continue;
            }
            let Some(value) = entity.fields.get(&column.field) else {
                continue;
            };
            let Ok(Some(cell)) = criterion_cell(value, entity_id, &column.field, values) else {
                index.scan = true;
                continue;
            };
            for key in cell.keys() {
                index
                    .entries
                    .entry(key)
                    .or_default()
                    .push(entity_id.clone());
            }
        }
        self.indexes.insert(column.clone(), index);
    }

    pub(super) fn lookup_index(
        &mut self,
        document: &Document,
        values: &impl ValueStore,
        column: &ColumnRef,
        rows: Option<(u32, u32)>,
    ) -> (&LookupIndex, Option<&FieldRef>) {
        let scope = (column.clone(), rows);
        if self
            .lookup_columns
            .get(&scope)
            .is_none_or(|entry| entry.index.is_none())
        {
            self.share_lookup_text_keys(column);
        }
        let entry = self.lookup_columns.entry(scope).or_default();
        let index = entry.index.get_or_insert_with(|| {
            let mut index = LookupIndex::default();
            let mut text_keys = self.lookup_text_keys.get_mut(column);
            let add = |(id, entity): (&EntityId, &Entity)| {
                if let Some(key) = lookup_key::cell_key(id, entity, column, values)? {
                    index.insert(key, id, text_keys.as_deref_mut());
                }
                Ok(())
            };
            // A finite scan used to stop at the first hit or error. Keep
            // the matches before that error for fallback dependency checks.
            let result = if let Some((first, last)) = rows {
                range_aggregate::rows(document, column, first, last)
                    .into_iter()
                    .map(|row| (&row.id, row))
                    .try_for_each(add)
            } else {
                document
                    .entities
                    .iter()
                    .filter(|(_, row)| row.schema == column.schema)
                    .try_for_each(add)
            };
            #[cfg(test)]
            if result.is_ok() {
                LOOKUP_INDEX_BUILDS.with(|builds| builds.set(builds.get() + 1));
            }
            entry.first_error = Some(result);
            index
        });
        (
            index,
            entry
                .first_error
                .as_ref()
                .and_then(|result| result.as_ref().err()),
        )
    }

    fn share_lookup_text_keys(&mut self, column: &ColumnRef) {
        if self.lookup_text_keys.contains_key(column) {
            return;
        }
        // Only a second built index can share keys with the first.
        let first_index = self
            .lookup_columns
            .range_mut((column.clone(), None)..)
            .take_while(|((candidate, _), _)| candidate == column)
            .find_map(|(_, entry)| entry.index.as_mut());
        if let Some(index) = first_index {
            index
                .text
                .share(self.lookup_text_keys.entry(column.clone()).or_default());
        }
    }

    pub(super) fn finite_lookup_error(
        &mut self,
        document: &Document,
        values: &impl ValueStore,
        column: &ColumnRef,
        (first, last): (u32, u32),
    ) -> Option<&FieldRef> {
        self.lookup_columns
            .entry((column.clone(), Some((first, last))))
            .or_default()
            .first_error
            .get_or_insert_with(|| {
                range_aggregate::rows(document, column, first, last)
                    .into_iter()
                    .try_for_each(|row| {
                        lookup_key::cell_key(&row.id, row, column, values).map(|_| ())
                    })
            })
            .as_ref()
            .err()
    }

    pub(super) fn finite_lookup_failed_reference(
        &mut self,
        document: &Document,
        column: &ColumnRef,
        (first, last): (u32, u32),
        is_failed: impl Fn(&FieldRef) -> bool,
    ) -> Option<&FieldRef> {
        self.lookup_columns
            .entry((column.clone(), Some((first, last))))
            .or_default()
            .first_failed
            .get_or_insert_with(|| {
                range_aggregate::cells(document, column, first, last)
                    .find(is_failed)
                    .map_or(Ok(()), Err)
            })
            .as_ref()
            .err()
    }

    pub(crate) fn fill(
        &mut self,
        document: &Document,
        values: &impl ValueStore,
        (failures, cell_failures): (&FailureMap, &CellFailures),
        column: &ColumnRef,
    ) {
        if self.entries.contains_key(column) {
            return;
        }
        let (mut first_failed, mut first_cell_error) = (None, None);
        let mut first_missing = None;
        let mut present = Vec::new();
        let mut total = 0.0;
        for reference in column_cells(document, column) {
            if first_failed.is_none() && failures.contains_key(&reference) {
                first_failed = Some(reference.clone());
            }
            if cell_failures.contains_key(&reference) {
                first_cell_error.get_or_insert_with(|| reference.clone());
            }
            match values.number_value(&reference) {
                Some(value) => {
                    present.push(value.get());
                    total += value.get();
                }
                None if first_missing.is_none() => first_missing = Some(reference),
                None => {}
            }
        }
        self.entries.insert(
            column.clone(),
            ColumnValues {
                first_failed,
                first_cell_error,
                first_missing,
                present,
                total,
            },
        );
    }

    pub(super) fn entry(&self, column: &ColumnRef) -> &ColumnValues {
        self.entries
            .get(column)
            .expect("every column a formula names is filled before evaluation")
    }
}

impl<V: ValueStore> Evaluation<'_, V> {
    pub(super) fn conditional(
        &mut self,
        aggregate: &ConditionalAggregate,
        criteria: &[ColumnCriterion],
    ) -> Result<Number, CalculationFailure> {
        if criteria.is_empty() {
            return Err(CalculationFailure::TypeMismatch);
        }
        let mut tests = Vec::with_capacity(criteria.len());
        for criterion in criteria {
            tests.push(self.criterion_test(criterion)?);
        }
        let bypass = bypass_caches();
        let memo_key = (!bypass).then(|| ConditionalKey {
            aggregate: AggregateKey::new(aggregate),
            criteria: criteria
                .iter()
                .zip(&tests)
                .map(|(criterion, test)| (criterion.column.clone(), test.key()))
                .collect(),
        });
        if let Some(key) = &memo_key {
            if let Some(result) = self.columns.conditionals.get(key) {
                return result.clone();
            }
        }
        let keys = if bypass { None } else { tests[0].keys() };
        if keys.is_some() {
            self.columns
                .criterion_index(self.document, self.values, &criteria[0].column);
        }
        let candidates = keys
            .as_deref()
            .and_then(|keys| self.candidates(&criteria[0].column, keys));
        let criteria = ConditionalCriteria {
            criteria,
            tests: &tests,
        };
        let result = self.conditional_over(aggregate, criteria, candidates.as_deref());
        if let Some(key) = memo_key {
            self.columns.conditionals.insert(key, result.clone());
        }
        result
    }

    /// The entities the first criterion cannot reject, in entity order: `None`
    /// when its column holds a cell that may fail.
    ///
    /// A row the first criterion rejects without an error is dropped before
    /// any later criterion reads it, so a superset of the rows it matches, in
    /// entity order, gives the same matched rows, errors and sum order.
    fn candidates(&self, column: &ColumnRef, keys: &[CriterionKey]) -> Option<Cow<'_, [EntityId]>> {
        let index = &self.columns.indexes[column];
        if index.scan {
            return None;
        }
        let lists = keys
            .iter()
            .filter_map(|key| index.entries.get(key))
            .collect::<Vec<_>>();
        Some(match lists.as_slice() {
            [] => Cow::Borrowed(&[]),
            [only] => Cow::Borrowed(only.as_slice()),
            [left, right] => Cow::Owned(merge_ids(left, right)),
            _ => unreachable!("a test has at most two keys"),
        })
    }

    /// The rows one conditional reads, in entity order: the candidates when
    /// the first criterion names them, every row of the schema otherwise.
    fn conditional_over(
        &self,
        aggregate: &ConditionalAggregate,
        criteria: ConditionalCriteria<'_>,
        candidates: Option<&[EntityId]>,
    ) -> Result<Number, CalculationFailure> {
        record_walk(candidates.is_some());
        let document = self.document;
        let mut values = Vec::new();
        let mut matched = 0_usize;
        if let Some(candidates) = candidates {
            for entity in candidates.iter().map(|id| &document.entities[id]) {
                if self.conditional_row(aggregate, criteria, entity, &mut values)? {
                    matched += 1;
                }
            }
        } else {
            let schema = &criteria.criteria[0].column.schema;
            for entity in document
                .entities
                .values()
                .filter(|entity| entity.schema == *schema)
            {
                if self.conditional_row(aggregate, criteria, entity, &mut values)? {
                    matched += 1;
                }
            }
        }
        reduce(aggregate, matched, &values)
    }

    /// One row of a conditional: whether every criterion reads it as a match,
    /// adding its aggregate value when they all do.
    fn conditional_row(
        &self,
        aggregate: &ConditionalAggregate,
        criteria: ConditionalCriteria<'_>,
        entity: &Entity,
        values: &mut Vec<f64>,
    ) -> Result<bool, CalculationFailure> {
        record_row();
        for (criterion, test) in criteria.criteria.iter().zip(criteria.tests) {
            let cell = self.criterion_cell(entity, &criterion.column.field)?;
            if !test.matches(cell) {
                return Ok(false);
            }
        }
        if let ConditionalAggregate::Sum(column) | ConditionalAggregate::Average(column) = aggregate
        {
            if entity.fields.contains_key(&column.field) {
                let reference = FieldRef::new(entity.id.clone(), column.field.clone());
                let Some(value) = self.values.number_value(&reference) else {
                    return Err(CalculationFailure::FailedDependencies {
                        dependencies: BTreeSet::from([reference]),
                    });
                };
                values.push(value.get());
            }
        }
        Ok(true)
    }

    fn criterion_test(
        &mut self,
        criterion: &ColumnCriterion,
    ) -> Result<CriterionTest, CalculationFailure> {
        match (criterion.operator, criterion.value.as_deref()) {
            (ComparisonOperator::Equal, None) => {
                Ok(CriterionTest::blank(ComparisonOperator::Equal))
            }
            (ComparisonOperator::NotEqual, None) => {
                Ok(CriterionTest::blank(ComparisonOperator::NotEqual))
            }
            (
                ComparisonOperator::Equal,
                Some(Expression::Reference(reference) | Expression::AnchoredReference(reference)),
            ) => self.reference_criterion_test(reference),
            (
                ComparisonOperator::Equal,
                Some(
                    Expression::SameRowReference(field)
                    | Expression::AnchoredSameRowReference(field),
                ),
            ) => self
                .reference_criterion_test(&FieldRef::new(self.owner.entity.clone(), field.clone())),
            (_, Some(Expression::Number(number))) => {
                Ok(CriterionTest::number(criterion.operator, number.get()))
            }
            (ComparisonOperator::Equal, Some(other)) => {
                Ok(CriterionTest::equal_number(self.number(other)?.get()))
            }
            _ => Err(CalculationFailure::TypeMismatch),
        }
    }

    fn reference_criterion_test(
        &self,
        reference: &FieldRef,
    ) -> Result<CriterionTest, CalculationFailure> {
        let Some(entity) = self.document.entities.get(&reference.entity) else {
            return Ok(CriterionTest::equal_number(0.0));
        };
        match self.criterion_cell(entity, &reference.field)? {
            // Excel compares a blank referenced cell as zero.
            None => Ok(CriterionTest::equal_number(0.0)),
            Some(CriterionCell::Number(value)) => Ok(CriterionTest::equal_number(value)),
            Some(CriterionCell::Text(text)) => {
                CriterionTest::parse(text).map_err(|_| CalculationFailure::TypeMismatch)
            }
            Some(CriterionCell::Boolean(boolean)) => Ok(CriterionTest::equal_boolean(boolean)),
            Some(CriterionCell::Date(date)) => Ok(CriterionTest::equal_date(date)),
        }
    }
}
