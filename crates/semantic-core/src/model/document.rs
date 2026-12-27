use std::collections::{BTreeMap, btree_map::Entry};

use serde::{Deserialize, Serialize};

use super::{DocumentId, Entity, EntityId, FieldId, FieldRef, Schema, SchemaId, Value};
use crate::{KeyedGroupedSumDefinition, KeyedGroupedSumDefinitionId};

#[derive(Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub id: DocumentId,
    pub title: String,
    pub schemas: BTreeMap<SchemaId, Schema>,
    pub entities: BTreeMap<EntityId, Entity>,
    /// Editable A1 spelling keyed by stable entity and field IDs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub authored_formulas: BTreeMap<EntityId, BTreeMap<FieldId, String>>,
    /// Inert XLSX bodies by stable scalar cell, carried only by the v4 codec.
    #[serde(skip_deserializing, skip_serializing_if = "BTreeMap::is_empty")]
    pub retained_excel_formulas: BTreeMap<FieldRef, String>,
    #[serde(default)]
    pub keyed_grouped_sum_definitions:
        BTreeMap<KeyedGroupedSumDefinitionId, KeyedGroupedSumDefinition>,
}

impl std::fmt::Debug for Document {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut debug = f.debug_struct("Document");
        debug
            .field("id", &self.id)
            .field("title", &self.title)
            .field("schemas", &self.schemas)
            .field("entities", &self.entities)
            .field("authored_formulas", &self.authored_formulas);
        if self.retained_excel_formulas.is_empty() {
            debug.field("retained_excel_formulas", &self.retained_excel_formulas);
        } else {
            debug.field("retained_excel_formulas", &"[redacted]");
        }
        debug
            .field(
                "keyed_grouped_sum_definitions",
                &self.keyed_grouped_sum_definitions,
            )
            .finish()
    }
}

impl Document {
    #[must_use]
    pub fn empty(id: impl Into<DocumentId>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            schemas: BTreeMap::new(),
            entities: BTreeMap::new(),
            authored_formulas: BTreeMap::new(),
            retained_excel_formulas: BTreeMap::new(),
            keyed_grouped_sum_definitions: BTreeMap::new(),
        }
    }
}

// The manual implementation only adds an instrumentation hook. Semantics are
// identical to the derived `Clone`; the hook is an empty inline call unless the
// `capacity-instrumentation` feature is enabled.
impl Clone for Document {
    fn clone(&self) -> Self {
        crate::instrumentation::record_document_clone();
        Self {
            id: self.id.clone(),
            title: self.title.clone(),
            schemas: self.schemas.clone(),
            entities: self.entities.clone(),
            authored_formulas: self.authored_formulas.clone(),
            retained_excel_formulas: self.retained_excel_formulas.clone(),
            keyed_grouped_sum_definitions: self.keyed_grouped_sum_definitions.clone(),
        }
    }
}

impl Document {
    /// Check the v4 retained-body and stored-scalar requirement. Full document
    /// validation checks schema membership and the declared field type.
    #[must_use]
    pub fn retained_excel_sources_have_scalars(&self) -> bool {
        self.retained_excel_formulas.iter().all(|(cell, text)| {
            !text.is_empty()
                && matches!(
                    self.entities
                        .get(&cell.entity)
                        .and_then(|row| row.fields.get(&cell.field)),
                    Some(Value::Number(_) | Value::Text(_) | Value::Boolean(_) | Value::Date(_))
                )
        })
    }

    /// Return the editable A1 body, without its leading equals sign.
    #[must_use]
    pub fn authored_formula(&self, field: &FieldRef) -> Option<&str> {
        self.authored_formulas
            .get(&field.entity)?
            .get(&field.field)
            .map(String::as_str)
    }

    /// Set or remove the editable A1 body for an existing formula identity.
    pub fn set_authored_formula(&mut self, field: &FieldRef, text: Option<String>) {
        if let Some(text) = text {
            self.authored_formulas
                .entry(field.entity.clone())
                .or_default()
                .insert(field.field.clone(), text);
        } else if let Entry::Occupied(mut records) =
            self.authored_formulas.entry(field.entity.clone())
        {
            records.get_mut().remove(&field.field);
            if records.get().is_empty() {
                records.remove();
            }
        }
    }
}
