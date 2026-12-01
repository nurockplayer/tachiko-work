use tachiko_workspace_engine::{
    Document, DocumentId, EntityId, EntityKey, FieldId, FieldKey, FieldType, SchemaId, SchemaKey,
};

/// A deterministic projection of a document's semantic structure.
#[derive(Clone, Debug, PartialEq)]
pub struct DocumentDescription {
    pub id: DocumentId,
    pub title: String,
    pub schemas: Vec<SchemaDescription>,
    pub entities: Vec<EntityDescription>,
}

/// A schema and its sorted fields.
#[derive(Clone, Debug, PartialEq)]
pub struct SchemaDescription {
    pub id: SchemaId,
    pub key: SchemaKey,
    pub fields: Vec<FieldDescription>,
}

/// The structural constraints for one field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldDescription {
    pub id: FieldId,
    pub key: FieldKey,
    pub field_type: FieldType,
    pub required: bool,
}

/// An entity and its sorted field identifiers.
#[derive(Clone, Debug, PartialEq)]
pub struct EntityDescription {
    pub id: EntityId,
    pub key: EntityKey,
    pub schema: SchemaId,
    pub fields: Vec<FieldId>,
}

/// Describe document schemas and entities in deterministic identifier order.
#[must_use]
pub fn describe_document(document: &Document) -> DocumentDescription {
    let schemas = document
        .schemas
        .iter()
        .map(|(id, schema)| SchemaDescription {
            id: id.clone(),
            key: schema.key.clone(),
            fields: schema
                .fields
                .iter()
                .map(|(id, definition)| FieldDescription {
                    id: id.clone(),
                    key: definition.key.clone(),
                    field_type: definition.field_type.clone(),
                    required: definition.required,
                })
                .collect(),
        })
        .collect();
    let entities = document
        .entities
        .iter()
        .map(|(id, entity)| EntityDescription {
            id: id.clone(),
            key: entity.key.clone(),
            schema: entity.schema.clone(),
            fields: entity.fields.keys().cloned().collect(),
        })
        .collect();

    DocumentDescription {
        id: document.id.clone(),
        title: document.title.clone(),
        schemas,
        entities,
    }
}
