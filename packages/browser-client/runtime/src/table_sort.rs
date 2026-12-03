use std::collections::{BTreeMap, BTreeSet};

use super::{
    CollectionSpec, DesignerError, DesignerResponse, DesignerRuntime, EntityId, FieldRef,
    TableView, ViewFilter, ViewPlan, ViewSortKey, ViewValue, compare_view_rows, plan_view,
    predicate_matches, validate_view_bounds, view_value,
};
use crate::auto_input;

impl DesignerRuntime {
    pub(super) fn sort_table(
        &mut self,
        expected_revision: &str,
        collection: &str,
        (sort, filters, keep_entities): (Vec<ViewSortKey>, Vec<ViewFilter>, Vec<String>),
    ) -> Result<DesignerResponse, DesignerError> {
        self.check_revision(expected_revision)?;
        if sort.is_empty() {
            return Err(DesignerError::InvalidView {
                message: "stored sort requires at least one sort key".into(),
            });
        }
        let spec = self.collection_spec(collection)?;
        let view = TableView {
            sort,
            filters,
            keep_entities,
        };
        validate_view_bounds(&view)?;
        let sorted = self.build_view_order(spec, &view, true)?;
        let mut slots = sorted.clone();
        slots.sort_unstable();
        let document = self.session.document();
        let mut rows = spec
            .entities
            .iter()
            .map(|id| &document.entities[id])
            .collect::<Vec<_>>();
        for (slot, source) in slots.into_iter().zip(sorted) {
            rows[slot] = &document.entities[&spec.entities[source]];
        }
        let (forward, inverse) = tachiko_workspace_engine::row_order::plan_reorder(&rows);
        self.record_edit(expected_revision, forward, inverse)
            .map(DesignerResponse::Published)
    }

    pub(super) fn build_view_order(
        &self,
        spec: &CollectionSpec,
        view: &TableView,
        stored_sort: bool,
    ) -> Result<Vec<usize>, DesignerError> {
        let plan = plan_view(spec, &spec.summary.id, view, stored_sort)?;
        let row_count = spec.entities.len();
        if plan.sort.is_empty() && plan.filters.is_empty() {
            // No filter can exclude a row and `spec.entities` is already the
            // stored order, so kept ids need no special handling.
            return Ok((0..row_count).collect());
        }
        let keep = view
            .keep_entities
            .iter()
            .map(|entity| EntityId::from(entity.as_str()))
            .collect::<BTreeSet<_>>();
        let entities = self.session.query_entities(&spec.entities)?;
        let mut targets = Vec::new();
        for entity in entities.value() {
            targets.extend(
                plan.fields
                    .iter()
                    .filter(|field| entity.fields.contains(*field))
                    .map(|field| FieldRef::new(entity.id.clone(), field.clone())),
            );
        }
        let values = self.session.query_fields(&targets)?;
        let mut cells: Vec<Vec<Option<ViewValue>>> = vec![vec![None; plan.fields.len()]; row_count];
        let row_of = &spec.stored_indices;
        let ordinal_of = plan
            .fields
            .iter()
            .enumerate()
            .map(|(ordinal, field)| (field.clone(), ordinal))
            .collect::<BTreeMap<_, _>>();
        for field in values.value() {
            let (Some(row), Some(ordinal)) = (
                row_of.get(field.field.entity.as_str()).copied(),
                ordinal_of.get(&field.field.field).copied(),
            ) else {
                continue;
            };
            cells[row][ordinal] = view_value(field);
        }
        let mut order = self.filtered_slots(spec, &plan, &cells, &keep);
        if !plan.sort.is_empty() {
            order.sort_by(|left, right| compare_view_rows(*left, *right, &plan.sort, &cells));
        }
        Ok(order)
    }

    fn filtered_slots(
        &self,
        spec: &CollectionSpec,
        plan: &ViewPlan,
        cells: &[Vec<Option<ViewValue>>],
        keep: &BTreeSet<EntityId>,
    ) -> Vec<usize> {
        let mut order = Vec::with_capacity(cells.len());
        for (row, row_cells) in cells.iter().enumerate() {
            let entity = spec.entities[row].as_str();
            let style = |ordinal: usize| {
                auto_input::stored_style(&self.presentation, entity, &plan.fields[ordinal])
            };
            let admitted = plan
                .filters
                .iter()
                .all(|predicate| predicate_matches(predicate, row_cells, style));
            if admitted || keep.contains(&spec.entities[row]) {
                order.push(row);
            }
        }
        order
    }
}
