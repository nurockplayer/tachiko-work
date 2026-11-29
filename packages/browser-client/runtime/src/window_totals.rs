use std::collections::BTreeMap;

use super::{CollectionSpec, DesignerError, DesignerRuntime, EntityId, FieldType};
use tachiko_workspace_engine::resident_session::ResidentProjectionInvalidation;

impl DesignerRuntime {
    pub(super) fn window_column_totals(
        &mut self,
        collection: &str,
    ) -> Result<BTreeMap<String, Option<f64>>, DesignerError> {
        let revision = self.current_revision();
        let cached =
            self.totals_cache
                .as_ref()
                .filter(|(cached_revision, cached_collection, _)| {
                    cached_revision == revision && cached_collection == collection
                });
        let mut totals = cached.map_or_else(BTreeMap::new, |(_, _, totals)| totals.clone());
        let spec = self.collection_spec(collection)?;
        let missing = spec
            .columns
            .iter()
            .filter(|column| {
                column.field_type == FieldType::Number && !totals.contains_key(column.id.as_str())
            })
            .map(|column| column.id.clone())
            .collect::<Vec<_>>();
        if missing.is_empty() && cached.is_some() {
            #[cfg(test)]
            super::totals_cache_counters::record_hit();
            return Ok(totals);
        }
        let computed = self
            .session
            .query_column_totals(&spec.canonical_entities, &missing)?;
        totals.extend(
            computed
                .value()
                .iter()
                .map(|total| (total.field.to_string(), total.total)),
        );
        #[cfg(test)]
        super::totals_cache_counters::record_fill();
        self.totals_cache = Some((revision.to_owned(), collection.to_owned(), totals.clone()));
        Ok(totals)
    }

    pub(super) fn advance_totals_after_edit(
        &mut self,
        value_only: bool,
        invalidation: &ResidentProjectionInvalidation,
    ) {
        let Some((revision, _, totals)) = &mut self.totals_cache else {
            return;
        };
        if value_only && revision == invalidation.base_revision.as_str() {
            // Re-fold only changed columns in stable member order. Subtracting
            // old values and adding new ones would change binary64 results.
            for target in invalidation
                .fields
                .iter()
                .chain(&invalidation.affected_calculations)
            {
                totals.remove(target.field.as_str());
            }
            invalidation
                .resulting_revision
                .as_str()
                .clone_into(revision);
        }
    }

    pub(super) fn totals_for_entities(
        &self,
        spec: &CollectionSpec,
        members: &[EntityId],
    ) -> Result<BTreeMap<String, Option<f64>>, DesignerError> {
        let fields = spec
            .columns
            .iter()
            .filter(|column| column.field_type == FieldType::Number)
            .map(|column| column.id.clone())
            .collect::<Vec<_>>();
        let totals = self.session.query_column_totals(members, &fields)?;
        Ok(totals
            .value()
            .iter()
            .map(|total| (total.field.to_string(), total.total))
            .collect())
    }
}
