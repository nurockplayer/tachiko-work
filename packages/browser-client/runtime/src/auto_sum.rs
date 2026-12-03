use std::{borrow::Cow, collections::BTreeSet};

use serde::{Deserialize, Serialize};
use tachiko_workspace_engine::{RangeAggregateFunction, row_order::plan_insertion};
use thiserror::Error;

use super::{
    CapacityLimit, CollectionSpec, ColumnSpec, DesignerError, DesignerRuntime, Document, Entity,
    FieldId, FieldRef, FieldTarget, FieldType, PublicationProjection, RowIds, SchemaId,
    SemanticCommand, capacity, field_target, interop_document::positional_aggregate_source,
    native_table_row, table_error,
};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AutoSumRow {
    pub collection: String,
    /// One-based position in stored order.
    pub position: usize,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct AutoSumProjection {
    pub publication: PublicationProjection,
    pub targets: Vec<FieldTarget>,
}

#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum AutoSumRefusal {
    #[error("AutoSum requires selected rows from the same table")]
    CrossTable,
    #[error("AutoSum requires consecutive stored row positions")]
    NonContiguous,
    #[error("AutoSum requires existing rows and distinct columns of a scalar table")]
    InvalidSelection,
    #[error("AutoSum requires Number or Auto columns")]
    UnsupportedColumn,
    #[error("AutoSum requires a blank destination in every selected column")]
    DestinationOccupied,
}

impl AutoSumRefusal {
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::CrossTable => "auto_sum_cross_table",
            Self::NonContiguous => "auto_sum_non_contiguous",
            Self::InvalidSelection => "auto_sum_invalid_selection",
            Self::UnsupportedColumn => "auto_sum_unsupported_column",
            Self::DestinationOccupied => "auto_sum_destination_occupied",
        }
    }
}

impl DesignerRuntime {
    pub(super) fn auto_sum(
        &mut self,
        expected: &str,
        collection: &str,
        fields: &[FieldId],
        rows: &mut [AutoSumRow],
    ) -> Result<AutoSumProjection, DesignerError> {
        self.check_revision(expected)?;
        let spec = self.collection_spec(collection)?;
        let (first, last) = self.auto_sum_span(spec, rows)?;
        let columns = selected_columns(spec, fields)?;
        let schema_id = SchemaId::from(spec.summary.id.as_str());
        let document = self.session.document();
        let mut ids = RowIds::new(&self.row_namespace, self.row_serial, "native_table_row");
        let (mut forward, mut inverse) = (Vec::new(), Vec::new());
        let mut new_rows = Vec::new();
        let entity = if let Some(entity) = spec.entities.get(last) {
            let row = &document.entities[entity];
            if columns.iter().any(|col| row.fields.contains_key(&col.id)) {
                return Err(AutoSumRefusal::DestinationOccupied.into());
            }
            entity.clone()
        } else {
            let row = self.auto_sum_append(spec, collection, &mut ids)?;
            let entity = row.id.clone();
            new_rows.push(row);
            (forward, inverse) = plan_insertion(document, &schema_id, &mut new_rows, last, true);
            entity
        };
        let [first, last] =
            [first, last].map(|row| u32::try_from(row).expect("stored row limit fits u32"));
        let candidate = sum_candidate(document, &forward, new_rows.first());
        let mut formulas = Vec::with_capacity(columns.len());
        let mut targets = Vec::with_capacity(columns.len());
        for column in columns {
            let target = FieldRef::new(entity.clone(), column.id.clone());
            let address = format!("{}.{}", spec.summary.key, column.key);
            let source =
                positional_aggregate_source(&address, RangeAggregateFunction::Sum, (first, last));
            targets.push(field_target(&target));
            formulas.push(SemanticCommand::bind_formula_update(
                &candidate, target, &source,
            )?);
        }
        if let Some(row) = new_rows.pop() {
            inverse.insert(0, SemanticCommand::RemoveEntity { entity });
            forward.push(SemanticCommand::AppendEntity { entity: row });
        } else {
            inverse.extend(fields.iter().map(|field| SemanticCommand::UnsetField {
                field: FieldRef::new(entity.clone(), field.clone()),
            }));
        }
        forward.extend(formulas);
        let publication = self.record_edit(expected, forward, inverse)?;
        self.row_serial = ids.serial();
        Ok(AutoSumProjection {
            publication,
            targets,
        })
    }

    fn auto_sum_span(
        &self,
        spec: &CollectionSpec,
        rows: &mut [AutoSumRow],
    ) -> Result<(usize, usize), DesignerError> {
        if !spec.native_table_rows || rows.is_empty() {
            return Err(AutoSumRefusal::InvalidSelection.into());
        }
        if rows.iter().any(|row| {
            !self
                .collection_spec(&row.collection)
                .is_ok_and(|selected| selected.summary.id == spec.summary.id)
        }) {
            return Err(AutoSumRefusal::CrossTable.into());
        }
        rows.sort_unstable_by_key(|row| row.position);
        let (first, last) = (rows[0].position, rows[rows.len() - 1].position);
        if first == 0 || last > spec.entities.len() {
            return Err(AutoSumRefusal::InvalidSelection.into());
        }
        if rows
            .windows(2)
            .any(|pair| pair[0].position + 1 != pair[1].position)
        {
            return Err(AutoSumRefusal::NonContiguous.into());
        }
        Ok((first, last))
    }

    fn auto_sum_append(
        &self,
        spec: &CollectionSpec,
        collection: &str,
        ids: &mut RowIds,
    ) -> Result<Entity, DesignerError> {
        capacity::check_limit(
            CapacityLimit::TableRows,
            self.max_table_rows(),
            spec.entities.len() + 1,
            Some(collection),
        )?;
        if self.row_serial > usize::MAX - self.row_identity_reserve() {
            return Err(table_error("row identity allocation is exhausted"));
        }
        native_table_row(self.session.document(), spec, ids, &mut BTreeSet::new())
    }
}

fn sum_candidate<'a>(
    document: &'a Document,
    ranks: &[SemanticCommand],
    row: Option<&Entity>,
) -> Cow<'a, Document> {
    let Some(row) = row else {
        return Cow::Borrowed(document);
    };
    // Binding records the actual range dependencies for the publication lifecycle.
    let mut candidate = document.clone();
    for command in ranks {
        let SemanticCommand::SetEntityRank { entity, rank } = command else {
            unreachable!("row insertion planner returned a non-rank command");
        };
        candidate
            .entities
            .get_mut(entity)
            .expect("ranked row exists")
            .rank
            .clone_from(rank);
    }
    candidate.entities.insert(row.id.clone(), row.clone());
    Cow::Owned(candidate)
}

fn selected_columns<'a>(
    spec: &'a CollectionSpec,
    fields: &[FieldId],
) -> Result<Vec<&'a ColumnSpec>, DesignerError> {
    let distinct = fields.iter().collect::<BTreeSet<_>>();
    if fields.is_empty() || distinct.len() != fields.len() {
        return Err(AutoSumRefusal::InvalidSelection.into());
    }
    fields
        .iter()
        .map(|field| {
            let column = spec
                .columns
                .iter()
                .find(|column| &column.id == field)
                .ok_or(AutoSumRefusal::InvalidSelection)?;
            if !matches!(column.field_type, FieldType::Number | FieldType::Auto) {
                return Err(AutoSumRefusal::UnsupportedColumn.into());
            }
            Ok(column)
        })
        .collect()
}
