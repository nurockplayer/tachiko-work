use std::collections::BTreeMap;

use tachiko_semantic_core::{
    Entity, EntityKey, FieldDefinition, FieldId, FieldKey, FieldType, Schema, SchemaId, SchemaKey,
    Value,
};

#[derive(Clone, Debug, PartialEq)]
pub enum ConflictFact {
    Absent,
    Present(MergeValue),
}

impl From<Option<MergeValue>> for ConflictFact {
    fn from(value: Option<MergeValue>) -> Self {
        value.map_or(Self::Absent, Self::Present)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum MergeValue {
    DocumentTitle(String),
    SchemaSubject(SchemaSubject),
    SchemaFieldSubject(SchemaFieldSubject),
    EntitySubject(EntitySubject),
    SchemaId(SchemaId),
    SchemaKey(SchemaKey),
    EntityKey(EntityKey),
    FieldKey(FieldKey),
    FieldType(FieldType),
    Required(bool),
    FieldValue(Value),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchemaSubject {
    pub key: SchemaKey,
    pub fields: BTreeMap<FieldId, SchemaFieldSubject>,
}

impl From<&Schema> for SchemaSubject {
    fn from(schema: &Schema) -> Self {
        Self {
            key: schema.key.clone(),
            fields: schema
                .fields
                .iter()
                .map(|(field, definition)| (field.clone(), SchemaFieldSubject::from(definition)))
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SchemaFieldSubject {
    pub key: FieldKey,
    pub field_type: FieldType,
    pub required: bool,
}

impl From<&FieldDefinition> for SchemaFieldSubject {
    fn from(field: &FieldDefinition) -> Self {
        Self {
            key: field.key.clone(),
            field_type: field.field_type.clone(),
            required: field.required,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EntitySubject {
    pub key: EntityKey,
    pub schema: SchemaId,
    pub fields: BTreeMap<FieldId, Value>,
}

impl From<&Entity> for EntitySubject {
    fn from(entity: &Entity) -> Self {
        Self {
            key: entity.key.clone(),
            schema: entity.schema.clone(),
            fields: entity.fields.clone(),
        }
    }
}
