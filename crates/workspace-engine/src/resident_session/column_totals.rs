use super::{ResidentColumnTotal, ResidentQueryResult, ResidentWorkspaceSession};
use crate::{Entity, EntityId, FieldId, FieldRef, Number, Value, WorkspaceError};

impl ResidentWorkspaceSession {
    /// Fold each Number column over `members`, in the given order.
    ///
    /// `members` are collection entities in collection (stable-ID) order and
    /// `fields` are that collection's Number field ids. Every cell is
    /// classified exactly as [`Self::query_fields`] projects it: a calculated
    /// value or a stored Number adds, a failed or unavailable calculation or
    /// another stored value makes its column `None`, and a field the entity
    /// does not hold is skipped. Additions follow member order, so each total
    /// is bit-identical to summing the projected fields in that order.
    ///
    /// # Errors
    ///
    /// Returns [`WorkspaceError::MissingEntityId`] for a member absent from
    /// the resident revision, matching [`Self::query_entities`].
    pub fn query_column_totals(
        &self,
        members: &[EntityId],
        fields: &[FieldId],
    ) -> Result<ResidentQueryResult<Vec<ResidentColumnTotal>>, WorkspaceError> {
        let entities = &self.document.entities;
        let calculation = &self.retained.calculation_state;
        let mut fold = ColumnTotalsFold::new(fields);
        let ordered_document =
            entities.len() == members.len() && fields.is_sorted() && entities.keys().eq(members);
        if let (true, Some(values)) = (ordered_document, calculation.complete_values()) {
            // Both streams use stable entity/field order. Walk them together
            // instead of looking each formula field up in the retained map.
            let mut values = values.iter().peekable();
            for (id, entity) in entities {
                fold.add_entity(entity, |field| {
                    let target = (id, field);
                    while values
                        .next_if(|(key, _)| (&key.entity, &key.field) < target)
                        .is_some()
                    {}
                    values
                        .peek()
                        .filter(|(key, _)| (&key.entity, &key.field) == target)
                        .and_then(|(_, value)| crate::calculated_field_number(value))
                });
            }
        } else {
            for id in members {
                let entity = entities
                    .get(id)
                    .ok_or_else(|| WorkspaceError::MissingEntityId { entity: id.clone() })?;
                fold.add_entity(entity, |field| {
                    calculation.value(&FieldRef::new(id.clone(), field.clone()))
                });
            }
        }
        Ok(ResidentQueryResult {
            document_scope: self.document_scope.clone(),
            revision: self.revision.clone(),
            value: fold.finish(),
        })
    }
}

struct ColumnTotalsFold<'a> {
    fields: &'a [FieldId],
    totals: Vec<(f64, bool)>,
}

impl<'a> ColumnTotalsFold<'a> {
    fn new(fields: &'a [FieldId]) -> Self {
        Self {
            fields,
            totals: vec![(0.0, true); fields.len()],
        }
    }

    fn add_entity(
        &mut self,
        entity: &Entity,
        mut calculated: impl FnMut(&FieldId) -> Option<Number>,
    ) {
        for (field, (sum, complete)) in self.fields.iter().zip(&mut self.totals) {
            let Some(value) = entity.fields.get(field) else {
                continue;
            };
            let number = match value {
                Value::Number(value) => Some(*value),
                Value::Formula(_) => calculated(field),
                Value::Text(_) | Value::Boolean(_) | Value::Date(_) | Value::Reference(_) => None,
            };
            if let Some(number) = number {
                *sum += number.get();
            } else {
                *complete = false;
            }
        }
    }

    fn finish(self) -> Vec<ResidentColumnTotal> {
        self.fields
            .iter()
            .zip(self.totals)
            .map(|(field, (sum, complete))| ResidentColumnTotal {
                field: field.clone(),
                total: complete.then_some(sum).filter(|sum| sum.is_finite()),
            })
            .collect()
    }
}
