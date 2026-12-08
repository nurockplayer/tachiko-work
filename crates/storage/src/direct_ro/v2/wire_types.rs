use std::collections::BTreeMap;

use serde::Deserialize;
use tachiko_semantic_core::{
    ColumnAggregateFunction, Date, Document, DocumentId, Entity, EntityId, EntityKey,
    FieldDefinition, FieldId, FieldKey, FieldType, Schema, SchemaId, SchemaKey, Value,
};

use super::{
    CodecError, FORMAT_VERSION, invalid, number_value, validate_number,
    validate_semantic_expressions,
};

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DocumentV2 {
    pub(crate) format_version: u32,
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) schemas: BTreeMap<String, SchemaV2>,
    pub(crate) entities: BTreeMap<String, EntityV2>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SchemaV2 {
    pub(crate) id: String,
    pub(crate) key: String,
    #[serde(default)]
    pub(crate) field_order: Option<Vec<String>>,
    pub(crate) fields: BTreeMap<String, FieldDefinitionV2>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FieldDefinitionV2 {
    pub(crate) id: String,
    pub(crate) key: String,
    pub(crate) field_type: FieldTypeV2,
    pub(crate) required: bool,
    #[serde(default, deserialize_with = "crate::number_format::optional_v2")]
    pub(crate) number_format: Option<crate::number_format::NumberFormatDto>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum FieldTypeV2 {
    Number,
    Text,
    Boolean,
    Date,
    Reference { schema: String },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EntityV2 {
    pub(crate) id: String,
    pub(crate) key: String,
    pub(crate) schema: String,
    pub(crate) fields: BTreeMap<String, ValueV2>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub(crate) enum ValueV2 {
    Number(f64),
    Text(String),
    Boolean(bool),
    Date(Date),
    Reference(String),
    Formula(ExpressionV2),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(
    tag = "op",
    content = "args",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub(crate) enum ExpressionV2 {
    Number(f64),
    Reference(FieldRefV2),
    SameRowReference(String),
    AnchoredReference(FieldRefV2),
    AnchoredSameRowReference(String),
    ColumnTotal(ColumnRefV2),
    ColumnAggregate(ColumnAggregateArgsV2),
    Add(BinaryArgsV2),
    Subtract(BinaryArgsV2),
    Multiply(BinaryArgsV2),
    Divide(BinaryArgsV2),
    Minimum(BinaryArgsV2),
    Maximum(BinaryArgsV2),
    Compare(ComparisonArgsV2),
    If(IfArgsV2),
    IfError(IfErrorArgsV2),
    And(Vec<ExpressionV2>),
    Or(Vec<ExpressionV2>),
    Not(Box<ExpressionV2>),
    Round(RoundArgsV2),
    Abs(Box<ExpressionV2>),
    RoundUp(RoundArgsV2),
    RoundDown(RoundArgsV2),
    IsBlank(Box<ExpressionV2>),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ColumnAggregateArgsV2 {
    pub(super) function: ColumnAggregateFunction,
    pub(super) column: ColumnRefV2,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ColumnRefV2 {
    pub(super) schema: String,
    pub(super) field: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FieldRefV2 {
    pub(crate) entity: String,
    pub(crate) field: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BinaryArgsV2 {
    pub(crate) left: Box<ExpressionV2>,
    pub(crate) right: Box<ExpressionV2>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ComparisonArgsV2 {
    pub(super) operator: String,
    pub(super) left: Box<ExpressionV2>,
    pub(super) right: Box<ExpressionV2>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct IfArgsV2 {
    pub(super) condition: Box<ExpressionV2>,
    pub(super) then_value: Box<ExpressionV2>,
    pub(super) else_value: Box<ExpressionV2>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct IfErrorArgsV2 {
    pub(super) value: Box<ExpressionV2>,
    pub(super) fallback: Box<ExpressionV2>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RoundArgsV2 {
    pub(super) value: Box<ExpressionV2>,
    #[serde(deserialize_with = "deserialize_round_digits")]
    pub(super) digits: u8,
}

fn deserialize_round_digits<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<u8, D::Error> {
    // The strict JSON frontend normalizes numeric tokens to binary64, including
    // integer-valued representation parameters such as ROUND precision.
    let digits = f64::deserialize(deserializer)?;
    if !(0.0..=10.0).contains(&digits) || digits.fract() != 0.0 {
        return Err(serde::de::Error::custom(
            "ROUND digits must be an integer in 0..=10",
        ));
    }
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "The representation value is a checked integer in 0..=10"
    )]
    Ok(digits as u8)
}

impl DocumentV2 {
    pub(crate) fn from_semantic(document: &Document) -> Result<Self, CodecError> {
        if document.has_auto_fields() {
            return Err(CodecError::UnsupportedAutoField);
        }
        if document.has_headerless_schemas() {
            return Err(CodecError::UnsupportedHeaderless);
        }
        if document.has_row_ranks() {
            return Err(CodecError::UnsupportedRowRank);
        }
        if !document.keyed_grouped_sum_definitions.is_empty() {
            return invalid(
                "direct .ro/v2 cannot encode saved keyed grouped-sum definitions; use .roproj/v2"
                    .to_owned(),
            );
        }
        validate_semantic_expressions(document)?;
        Ok(Self {
            format_version: FORMAT_VERSION,
            id: document.id.to_string(),
            title: document.title.clone(),
            schemas: document
                .schemas
                .iter()
                .map(|(id, schema)| (id.to_string(), SchemaV2::from_semantic(schema)))
                .collect(),
            entities: document
                .entities
                .iter()
                .map(|(id, entity)| (id.to_string(), EntityV2::from_semantic(entity)))
                .collect(),
        })
    }

    pub(crate) fn validate(&self) -> Result<(), CodecError> {
        if self.format_version != FORMAT_VERSION {
            return invalid(format!(
                "format_version must be {FORMAT_VERSION}, found {}",
                self.format_version
            ));
        }
        validate_stable_id("document id", &self.id)?;
        for (schema_id, schema) in &self.schemas {
            validate_stable_id("schema store key", schema_id)?;
            schema.validate(schema_id, &self.schemas)?;
        }
        for (entity_id, entity) in &self.entities {
            validate_stable_id("entity store key", entity_id)?;
            entity.validate(entity_id, &self.schemas, &self.entities)?;
        }
        Ok(())
    }

    pub(crate) fn into_semantic(self) -> Result<Document, CodecError> {
        self.validate()?;
        Ok(Document {
            schemas: self
                .schemas
                .into_iter()
                .map(|(id, schema)| (SchemaId::from(id), schema.into_semantic()))
                .collect(),
            entities: self
                .entities
                .into_iter()
                .map(|(id, entity)| Ok((EntityId::from(id), entity.into_semantic()?)))
                .collect::<Result<_, CodecError>>()?,
            ..Document::empty(DocumentId::from(self.id), self.title)
        })
    }
}

impl SchemaV2 {
    fn from_semantic(schema: &Schema) -> Self {
        Self {
            id: schema.id.to_string(),
            key: schema.key.to_string(),
            field_order: schema
                .field_order
                .as_ref()
                .map(|order| order.iter().map(ToString::to_string).collect()),
            fields: schema
                .fields
                .iter()
                .map(|(id, definition)| {
                    (id.to_string(), FieldDefinitionV2::from_semantic(definition))
                })
                .collect(),
        }
    }

    fn validate(
        &self,
        map_id: &str,
        schemas: &BTreeMap<String, SchemaV2>,
    ) -> Result<(), CodecError> {
        validate_stable_id("schema id", &self.id)?;
        if map_id != self.id {
            return invalid(format!(
                "schema store key '{map_id}' does not match nested id '{}'",
                self.id
            ));
        }
        for (field_id, field) in &self.fields {
            validate_stable_id("field store key", field_id)?;
            field.validate(field_id, schemas)?;
        }
        if let Some(order) = &self.field_order {
            let distinct = order.iter().collect::<std::collections::BTreeSet<_>>();
            if order.len() != self.fields.len()
                || distinct.len() != order.len()
                || !order.iter().all(|id| self.fields.contains_key(id))
            {
                return invalid("field_order must list every schema field exactly once".to_owned());
            }
        }
        Ok(())
    }

    fn into_semantic(self) -> Schema {
        Schema {
            headerless: false,
            field_order: self
                .field_order
                .map(|order| order.into_iter().map(FieldId::from).collect()),
            id: SchemaId::from(self.id),
            key: SchemaKey::from(self.key),
            display_name: None,
            fields: self
                .fields
                .into_iter()
                .map(|(id, field)| (FieldId::from(id), field.into_semantic()))
                .collect(),
        }
    }
}

impl FieldDefinitionV2 {
    fn from_semantic(definition: &FieldDefinition) -> Self {
        Self {
            id: definition.id.to_string(),
            key: definition.key.to_string(),
            field_type: FieldTypeV2::from_semantic(&definition.field_type),
            required: definition.required,
            number_format: definition.number_format.as_ref().map(Into::into),
        }
    }

    fn validate(
        &self,
        map_id: &str,
        schemas: &BTreeMap<String, SchemaV2>,
    ) -> Result<(), CodecError> {
        validate_stable_id("field id", &self.id)?;
        if map_id != self.id {
            return invalid(format!(
                "field store key '{map_id}' does not match nested id '{}'",
                self.id
            ));
        }
        if let FieldTypeV2::Reference { schema } = &self.field_type {
            if !schemas.contains_key(schema) {
                return invalid(format!("reference target schema '{schema}' does not exist"));
            }
        }
        Ok(())
    }

    fn into_semantic(self) -> FieldDefinition {
        FieldDefinition {
            id: FieldId::from(self.id),
            key: FieldKey::from(self.key),
            display_name: None,
            number_format: self.number_format.map(Into::into),
            date_format: None,
            field_type: self.field_type.into_semantic(),
            required: self.required,
            constraint: tachiko_semantic_core::FieldConstraint::None,
        }
    }
}

impl FieldTypeV2 {
    fn from_semantic(field_type: &FieldType) -> Self {
        match field_type {
            FieldType::Auto => unreachable!("Auto is refused before direct-ro/v2 encoding"),
            FieldType::Number => Self::Number,
            FieldType::Text => Self::Text,
            FieldType::Boolean => Self::Boolean,
            FieldType::Date => Self::Date,
            FieldType::Reference { schema } => Self::Reference {
                schema: schema.to_string(),
            },
        }
    }

    fn into_semantic(self) -> FieldType {
        match self {
            Self::Number => FieldType::Number,
            Self::Text => FieldType::Text,
            Self::Boolean => FieldType::Boolean,
            Self::Date => FieldType::Date,
            Self::Reference { schema } => FieldType::Reference {
                schema: SchemaId::from(schema),
            },
        }
    }
}

impl EntityV2 {
    fn from_semantic(entity: &Entity) -> Self {
        Self {
            id: entity.id.to_string(),
            key: entity.key.to_string(),
            schema: entity.schema.to_string(),
            fields: entity
                .fields
                .iter()
                .map(|(id, value)| (id.to_string(), ValueV2::from_semantic(value)))
                .collect(),
        }
    }

    fn validate(
        &self,
        map_id: &str,
        schemas: &BTreeMap<String, SchemaV2>,
        entities: &BTreeMap<String, EntityV2>,
    ) -> Result<(), CodecError> {
        validate_stable_id("entity id", &self.id)?;
        if map_id != self.id {
            return invalid(format!(
                "entity store key '{map_id}' does not match nested id '{}'",
                self.id
            ));
        }
        let schema = schemas.get(&self.schema).ok_or_else(|| {
            CodecError::InvalidRepresentation(format!(
                "entity '{}' targets missing schema '{}'",
                self.id, self.schema
            ))
        })?;
        for (field_id, value) in &self.fields {
            if !schema.fields.contains_key(field_id) {
                return invalid(format!(
                    "entity '{}' field '{field_id}' is not declared by schema '{}'",
                    self.id, self.schema
                ));
            }
            value.validate(schemas, entities)?;
        }
        Ok(())
    }

    fn into_semantic(self) -> Result<Entity, CodecError> {
        Ok(Entity {
            rank: None,
            id: EntityId::from(self.id),
            key: EntityKey::from(self.key),
            schema: SchemaId::from(self.schema),
            fields: self
                .fields
                .into_iter()
                .map(|(id, value)| Ok((FieldId::from(id), value.into_semantic()?)))
                .collect::<Result<_, CodecError>>()?,
        })
    }
}

impl ValueV2 {
    fn from_semantic(value: &Value) -> Self {
        match value {
            Value::Number(number) => Self::Number(number.get()),
            Value::Text(text) => Self::Text(text.clone()),
            Value::Boolean(boolean) => Self::Boolean(*boolean),
            Value::Date(date) => Self::Date(*date),
            Value::Reference(entity) => Self::Reference(entity.to_string()),
            Value::Formula(expression) => Self::Formula(ExpressionV2::from_semantic(expression)),
        }
    }

    fn validate(
        &self,
        schemas: &BTreeMap<String, SchemaV2>,
        entities: &BTreeMap<String, EntityV2>,
    ) -> Result<(), CodecError> {
        match self {
            Self::Number(number) => validate_number(*number),
            Self::Text(_) | Self::Boolean(_) | Self::Date(_) => Ok(()),
            Self::Reference(entity) => {
                if entities.contains_key(entity) {
                    Ok(())
                } else {
                    invalid(format!("entity reference target '{entity}' does not exist"))
                }
            }
            Self::Formula(expression) => expression.validate(schemas, entities),
        }
    }

    fn into_semantic(self) -> Result<Value, CodecError> {
        Ok(match self {
            Self::Number(number) => Value::Number(number_value(number)?),
            Self::Text(text) => Value::Text(text),
            Self::Boolean(boolean) => Value::Boolean(boolean),
            Self::Date(date) => Value::Date(date),
            Self::Reference(entity) => Value::Reference(EntityId::from(entity)),
            Self::Formula(expression) => Value::Formula(expression.into_semantic()?),
        })
    }
}

fn validate_stable_id(kind: &str, id: &str) -> Result<(), CodecError> {
    if id.is_empty() {
        invalid(format!("{kind} must not be empty"))
    } else {
        Ok(())
    }
}
