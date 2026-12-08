use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use tachiko_semantic_core::{
    Document, DocumentId, Entity, EntityId, EntityKey, Expression, FieldDefinition, FieldId,
    FieldKey, FieldRef, FieldType, KeyedGroupedSumDefinition, KeyedGroupedSumDefinitionId,
    KeyedGroupedSumOrdersBinding, KeyedGroupedSumProductsBinding, MAX_EXPRESSION_DEPTH,
    MAX_EXPRESSION_NODES, Number, Schema, SchemaId, SchemaKey, Value,
    validate_keyed_grouped_sum_definitions,
};

use super::{
    CanonicalRoProjectV2, FormatError, ROPROJ_V2_FORMAT_VERSION, ROPROJ_V2_MAX_JSON_NESTING,
    ROPROJ_V2_PATHS, decode_entities, encode_validated, entity_input, inspect_roproj,
    invalid_representation, scoped_field_ids, validate_semantic_expression_limits,
};
use crate::strict_json::{FrontendError, VersionToken};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ManifestV2 {
    pub(super) format: String,
    pub(super) format_version: u32,
    pub(super) document: DocumentIdentityV2,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DocumentIdentityV2 {
    pub(super) id: String,
    pub(super) title: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SchemaV2 {
    pub(super) id: String,
    pub(super) key: String,
    pub(super) fields: Vec<FieldDefinitionV2>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FieldDefinitionV2 {
    pub(super) id: String,
    pub(super) key: String,
    pub(super) field_type: FieldTypeV2,
    pub(super) required: bool,
}

pub(super) enum FieldTypeV2 {
    Number,
    Text,
    Boolean,
    Reference { schema: String },
}

impl<'de> Deserialize<'de> for FieldTypeV2 {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let mut object = BTreeMap::<String, serde_json::Value>::deserialize(deserializer)?;
        let field_type = object
            .remove("type")
            .ok_or_else(|| serde::de::Error::missing_field("type"))?;
        let serde_json::Value::String(field_type) = field_type else {
            return Err(serde::de::Error::custom("field `type` must be a string"));
        };

        match field_type.as_str() {
            "number" => {
                reject_unknown_field_type_members::<D>(&object, &["type"])?;
                Ok(Self::Number)
            }
            "text" => {
                reject_unknown_field_type_members::<D>(&object, &["type"])?;
                Ok(Self::Text)
            }
            "boolean" => {
                reject_unknown_field_type_members::<D>(&object, &["type"])?;
                Ok(Self::Boolean)
            }
            "reference" => {
                let schema = object.get("schema");
                reject_unknown_field_type_members::<D>(&object, &["type", "schema"])?;
                let schema = schema.ok_or_else(|| serde::de::Error::missing_field("schema"))?;
                let serde_json::Value::String(schema) = schema else {
                    return Err(serde::de::Error::custom("field `schema` must be a string"));
                };
                Ok(Self::Reference {
                    schema: schema.clone(),
                })
            }
            other => Err(serde::de::Error::unknown_variant(
                other,
                &["number", "text", "boolean", "reference"],
            )),
        }
    }
}

fn reject_unknown_field_type_members<'de, D>(
    object: &BTreeMap<String, serde_json::Value>,
    expected: &'static [&'static str],
) -> Result<(), D::Error>
where
    D: Deserializer<'de>,
{
    if let Some(member) = object
        .keys()
        .find(|member| !expected.contains(&member.as_str()))
    {
        return Err(serde::de::Error::unknown_field(member, expected));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EntityV2 {
    pub(super) id: String,
    pub(super) key: String,
    pub(super) schema: String,
    pub(super) fields: BTreeMap<String, ValueV2>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(transparent)]
pub(super) struct NumberV2(pub(super) f64);

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub(super) enum ValueV2 {
    Number(NumberV2),
    Text(String),
    Boolean(bool),
    Reference(String),
    Formula(ExpressionV2),
}

#[derive(Deserialize)]
#[serde(
    tag = "op",
    content = "args",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub(super) enum ExpressionV2 {
    Number(NumberV2),
    Reference(FieldRefV2),
    Add(BinaryArgumentsV2),
    Subtract(BinaryArgumentsV2),
    Multiply(BinaryArgumentsV2),
    Divide(BinaryArgumentsV2),
    Minimum(BinaryArgumentsV2),
    Maximum(BinaryArgumentsV2),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FieldRefV2 {
    pub(super) entity: String,
    pub(super) field: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BinaryArgumentsV2 {
    pub(super) left: Box<ExpressionV2>,
    pub(super) right: Box<ExpressionV2>,
}

struct UnorderedRoProjectV2 {
    manifest: ManifestV2,
    schemas: Vec<SchemaV2>,
    entities: Vec<EntityV2>,
    definitions: Vec<DefinitionV2>,
}

/// `.roproj/v2` owns this closed-world definition DTO; it intentionally does
/// not serialize the semantic-core type directly.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DefinitionV2 {
    pub(super) id: String,
    pub(super) orders: OrdersBindingV2,
    pub(super) products: ProductsBindingV2,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct OrdersBindingV2 {
    pub(super) schema: String,
    pub(super) lookup_key_field: String,
    pub(super) quantity_field: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ProductsBindingV2 {
    pub(super) schema: String,
    pub(super) key_field: String,
    pub(super) category_field: String,
    pub(super) price_field: String,
}

impl DefinitionV2 {
    fn into_semantic(self) -> KeyedGroupedSumDefinition {
        KeyedGroupedSumDefinition {
            id: self.id.into(),
            orders: KeyedGroupedSumOrdersBinding {
                schema: self.orders.schema.into(),
                lookup_key_field: self.orders.lookup_key_field.into(),
                quantity_field: self.orders.quantity_field.into(),
            },
            products: KeyedGroupedSumProductsBinding {
                schema: self.products.schema.into(),
                key_field: self.products.key_field.into(),
                category_field: self.products.category_field.into(),
                price_field: self.products.price_field.into(),
            },
        }
    }

    pub(super) fn from_semantic(definition: &KeyedGroupedSumDefinition) -> Self {
        Self {
            id: definition.id.to_string(),
            orders: OrdersBindingV2 {
                schema: definition.orders.schema.to_string(),
                lookup_key_field: definition.orders.lookup_key_field.to_string(),
                quantity_field: definition.orders.quantity_field.to_string(),
            },
            products: ProductsBindingV2 {
                schema: definition.products.schema.to_string(),
                key_field: definition.products.key_field.to_string(),
                category_field: definition.products.category_field.to_string(),
                price_field: definition.products.price_field.to_string(),
            },
        }
    }
}

/// Canonicalize the complete bounded v2 physical-input family. This accepts
/// reordered root members and schema/field/definition arrays, arbitrary
/// `entities/**.jsonl` placement/nesting, and missing empty canonical shards;
/// it never infers data from filenames or admits an unrecognised path.
pub(super) fn canonicalize_unordered(
    files: Vec<(String, Vec<u8>)>,
) -> Result<CanonicalRoProjectV2, FormatError> {
    let mut manifest = None;
    let mut schemas = None;
    let mut definitions = None;
    let mut paths = BTreeSet::new();
    let mut records = Vec::new();
    for (path, bytes) in files {
        if !paths.insert(path.clone()) {
            return invalid_representation(format!("duplicate physical path '{path}'"));
        }
        match path.as_str() {
            "manifest.json" => manifest = Some(bytes),
            "schemas.json" => schemas = Some(bytes),
            "definitions.json" => definitions = Some(bytes),
            _ if path.starts_with("entities/")
                && std::path::Path::new(&path).extension()
                    == Some(std::ffi::OsStr::new("jsonl")) =>
            {
                entity_input::collect_records(&path, &bytes, &mut records)?;
            }
            _ => return invalid_representation(format!("unrecognised v2 physical path '{path}'")),
        }
    }
    let manifest = manifest.ok_or(FormatError::RoProjectFormatMissing)?;
    // This is deliberately the first parse of any content: an unsupported
    // envelope cannot cause schema/entity/definition interpretation.
    decode_manifest(&manifest)?;
    let schemas = schemas.ok_or_else(|| FormatError::InvalidRoProjectRepresentation {
        message: "v2 physical input is missing schemas.json".to_owned(),
    })?;
    let definitions = definitions.ok_or_else(|| FormatError::InvalidRoProjectRepresentation {
        message: "v2 physical input is missing definitions.json".to_owned(),
    })?;
    let aggregate = UnorderedRoProjectV2::decode(&manifest, &schemas, records, &definitions)?;
    aggregate.prove_scoped_uniqueness()?;
    let document = aggregate.into_semantic()?;
    crate::check_document(&document)?;
    validate_semantic_expression_limits(&document)?;
    validate_keyed_grouped_sum_definitions(&document).map_err(|error| {
        FormatError::InvalidRoProjectRepresentation {
            message: format!("invalid keyed grouped-sum definition: {error}"),
        }
    })?;
    encode_validated(&document)
}

pub(super) fn decode_unvalidated(tree: &CanonicalRoProjectV2) -> Result<Document, FormatError> {
    let manifest = decode_manifest(tree.file(ROPROJ_V2_PATHS[0]).ok_or_else(|| {
        FormatError::InvalidRoProjectRepresentation {
            message: "canonical tree is missing manifest.json".to_owned(),
        }
    })?)?;
    let schemas: Vec<SchemaV2> = decode_json_file(
        ROPROJ_V2_PATHS[1],
        tree.file(ROPROJ_V2_PATHS[1]).ok_or_else(|| {
            FormatError::InvalidRoProjectRepresentation {
                message: "canonical tree is missing schemas.json".to_owned(),
            }
        })?,
    )?;
    let schemas = schemas_into_semantic(schemas)?;
    let entities = decode_entities(tree)?;
    let definitions = decode_definitions(tree.file("definitions.json").ok_or_else(|| {
        FormatError::InvalidRoProjectRepresentation {
            message: "canonical tree is missing definitions.json".to_owned(),
        }
    })?)?;
    let document = Document {
        schemas,
        entities,
        keyed_grouped_sum_definitions: definitions,
        ..Document::empty(
            DocumentId::from(manifest.document.id),
            manifest.document.title,
        )
    };
    validate_keyed_grouped_sum_definitions(&document).map_err(|error| {
        FormatError::InvalidRoProjectRepresentation {
            message: format!("invalid keyed grouped-sum definition: {error}"),
        }
    })?;
    Ok(document)
}

fn decode_manifest(bytes: &[u8]) -> Result<ManifestV2, FormatError> {
    let path = ROPROJ_V2_PATHS[0];
    let source = utf8(path, bytes)?;
    let inspection = inspect_roproj(source, ROPROJ_V2_MAX_JSON_NESTING)
        .map_err(|error| map_frontend_error(path, error))?;
    let value: serde_json::Value = deserialize_roproj(path, source)?;
    let object = value
        .as_object()
        .ok_or(FormatError::RoProjectFormatMalformed)?;
    match object.get("format") {
        None => return Err(FormatError::RoProjectFormatMissing),
        Some(serde_json::Value::String(format)) if format == "tachiko.roproj" => {}
        Some(_) => return Err(FormatError::RoProjectFormatMalformed),
    }
    let version = match inspection.version {
        None => return Err(FormatError::RoProjectVersionMissing),
        Some(VersionToken::Unsigned(version)) => version
            .parse::<u32>()
            .map_err(|_| FormatError::RoProjectVersionMalformed)?,
        Some(VersionToken::Other) => return Err(FormatError::RoProjectVersionMalformed),
    };
    if version == 0 {
        return Err(FormatError::RoProjectVersionMalformed);
    }
    if version != ROPROJ_V2_FORMAT_VERSION {
        return Err(FormatError::UnsupportedRoProjectVersion {
            found: version,
            supported: ROPROJ_V2_FORMAT_VERSION,
        });
    }
    let manifest: ManifestV2 = serde_json::from_value(value).map_err(|error| {
        FormatError::InvalidRoProjectRepresentation {
            message: format!("manifest.json does not match .roproj/v2: {error}"),
        }
    })?;
    if manifest.format != "tachiko.roproj" || manifest.format_version != ROPROJ_V2_FORMAT_VERSION {
        return Err(FormatError::RoProjectVersionMalformed);
    }
    require_id("document id", &manifest.document.id)?;
    Ok(manifest)
}

fn decode_json_file<T>(path: &str, bytes: &[u8]) -> Result<T, FormatError>
where
    T: for<'de> Deserialize<'de>,
{
    let source = utf8(path, bytes)?;
    inspect_roproj(source, ROPROJ_V2_MAX_JSON_NESTING)
        .map_err(|error| map_frontend_error(path, error))?;
    deserialize_roproj(path, source)
}

fn decode_json_file_unordered<T>(path: &str, bytes: &[u8]) -> Result<T, FormatError>
where
    T: DeserializeOwned,
{
    let source = utf8(path, bytes)?;
    inspect_roproj(source, ROPROJ_V2_MAX_JSON_NESTING)
        .map_err(|error| map_frontend_error(path, error))?;
    let value: serde_json::Value = deserialize_roproj(path, source)?;
    serde_json::from_value(value).map_err(|error| FormatError::InvalidRoProjectRepresentation {
        message: format!("'{path}' does not match .roproj/v2: {error}"),
    })
}

fn schemas_into_semantic(
    schemas: Vec<SchemaV2>,
) -> Result<BTreeMap<SchemaId, Schema>, FormatError> {
    let mut semantic = BTreeMap::new();
    let mut previous_id: Option<String> = None;
    for schema in schemas {
        require_id("schema id", &schema.id)?;
        ensure_increasing("schema", previous_id.as_deref(), &schema.id)?;
        previous_id = Some(schema.id.clone());
        let id = SchemaId::from(schema.id.clone());
        let id_text = schema.id.clone();
        let schema = schema.into_semantic()?;
        if semantic.insert(id, schema).is_some() {
            return invalid_representation(format!("duplicate schema id '{id_text}'"));
        }
    }
    Ok(semantic)
}

impl UnorderedRoProjectV2 {
    fn decode(
        manifest_bytes: &[u8],
        schemas_bytes: &[u8],
        entity_records: Vec<(String, Vec<u8>)>,
        definitions_bytes: &[u8],
    ) -> Result<Self, FormatError> {
        let manifest = decode_manifest(manifest_bytes)?;
        let schemas: Vec<SchemaV2> = decode_json_file_unordered(ROPROJ_V2_PATHS[1], schemas_bytes)?;
        let entities: Vec<EntityV2> = entity_records
            .into_iter()
            .map(|(record_path, bytes)| decode_json_file_unordered(&record_path, &bytes))
            .collect::<Result<_, _>>()?;
        let definitions: Vec<DefinitionV2> =
            decode_json_file_unordered("definitions.json", definitions_bytes)?;
        Ok(Self {
            manifest,
            schemas,
            entities,
            definitions,
        })
    }

    fn prove_scoped_uniqueness(&self) -> Result<(), FormatError> {
        let mut schema_ids = BTreeSet::new();
        for schema in &self.schemas {
            require_id("schema id", &schema.id)?;
            if !schema_ids.insert(schema.id.as_str()) {
                return invalid_representation(format!("duplicate schema id '{}'", schema.id));
            }
        }

        scoped_field_ids::prove_uniqueness(&self.schemas)?;

        let mut entity_ids = BTreeSet::new();
        for entity in &self.entities {
            require_id("entity id", &entity.id)?;
            if !entity_ids.insert(entity.id.as_str()) {
                return invalid_representation(format!("duplicate entity id '{}'", entity.id));
            }
        }
        let mut definition_ids = BTreeSet::new();
        for definition in &self.definitions {
            require_id("keyed grouped-sum definition id", &definition.id)?;
            if !definition_ids.insert(definition.id.as_str()) {
                return invalid_representation(format!(
                    "duplicate keyed grouped-sum definition id '{}'",
                    definition.id
                ));
            }
        }
        Ok(())
    }

    fn into_semantic(self) -> Result<Document, FormatError> {
        let schemas = self
            .schemas
            .into_iter()
            .map(|schema| {
                let id = SchemaId::from(schema.id.clone());
                Ok((id, schema.into_semantic_unordered()?))
            })
            .collect::<Result<_, FormatError>>()?;
        let entities = self
            .entities
            .into_iter()
            .map(|entity| {
                let id = EntityId::from(entity.id.clone());
                Ok((id, entity.into_semantic()?))
            })
            .collect::<Result<_, FormatError>>()?;
        let keyed_grouped_sum_definitions = self
            .definitions
            .into_iter()
            .map(|definition| {
                let id = KeyedGroupedSumDefinitionId::from(definition.id.clone());
                Ok((id, definition.into_semantic()))
            })
            .collect::<Result<_, FormatError>>()?;
        Ok(Document {
            id: DocumentId::from(self.manifest.document.id),
            title: self.manifest.document.title,
            schemas,
            entities,
            keyed_grouped_sum_definitions,
            authored_formulas: BTreeMap::new(),
        })
    }
}

impl SchemaV2 {
    fn into_semantic(self) -> Result<Schema, FormatError> {
        let mut fields = BTreeMap::new();
        let mut previous_id: Option<String> = None;
        for field in self.fields {
            require_id("field id", &field.id)?;
            ensure_increasing("field", previous_id.as_deref(), &field.id)?;
            previous_id = Some(field.id.clone());
            let id = FieldId::from(field.id.clone());
            let id_text = field.id.clone();
            let definition = field.into_semantic()?;
            if fields.insert(id, definition).is_some() {
                return invalid_representation(format!("duplicate field id '{id_text}'"));
            }
        }
        Ok(Schema {
            headerless: false,
            field_order: None,
            id: SchemaId::from(self.id),
            key: SchemaKey::from(self.key),
            display_name: None,
            fields,
        })
    }

    fn into_semantic_unordered(self) -> Result<Schema, FormatError> {
        let fields = self
            .fields
            .into_iter()
            .map(|field| {
                let id = FieldId::from(field.id.clone());
                Ok((id, field.into_semantic()?))
            })
            .collect::<Result<_, FormatError>>()?;
        Ok(Schema {
            headerless: false,
            field_order: None,
            id: SchemaId::from(self.id),
            key: SchemaKey::from(self.key),
            display_name: None,
            fields,
        })
    }
}

impl FieldDefinitionV2 {
    fn into_semantic(self) -> Result<FieldDefinition, FormatError> {
        Ok(FieldDefinition {
            id: FieldId::from(self.id),
            key: FieldKey::from(self.key),
            display_name: None,
            number_format: None,
            date_format: None,
            field_type: self.field_type.into_semantic()?,
            required: self.required,
            constraint: tachiko_semantic_core::FieldConstraint::None,
        })
    }
}

impl FieldTypeV2 {
    fn into_semantic(self) -> Result<FieldType, FormatError> {
        Ok(match self {
            Self::Number => FieldType::Number,
            Self::Text => FieldType::Text,
            Self::Boolean => FieldType::Boolean,
            Self::Reference { schema } => {
                require_id("reference field target schema id", &schema)?;
                FieldType::Reference {
                    schema: SchemaId::from(schema),
                }
            }
        })
    }
}

impl EntityV2 {
    pub(super) fn into_semantic(self) -> Result<Entity, FormatError> {
        require_id("entity schema id", &self.schema)?;
        let fields = self
            .fields
            .into_iter()
            .map(|(id, value)| {
                require_id("entity field id", &id)?;
                Ok((FieldId::from(id), value.into_semantic()?))
            })
            .collect::<Result<_, FormatError>>()?;
        Ok(Entity {
            rank: None,
            id: EntityId::from(self.id),
            key: EntityKey::from(self.key),
            schema: SchemaId::from(self.schema),
            fields,
        })
    }
}

impl ValueV2 {
    fn into_semantic(self) -> Result<Value, FormatError> {
        Ok(match self {
            Self::Number(number) => Value::Number(number.into_semantic()?),
            Self::Text(text) => Value::Text(text),
            Self::Boolean(boolean) => Value::Boolean(boolean),
            Self::Reference(entity) => {
                require_id("entity reference id", &entity)?;
                Value::Reference(EntityId::from(entity))
            }
            Self::Formula(expression) => {
                expression.validate_ids_and_limits()?;
                Value::Formula(expression.into_semantic()?)
            }
        })
    }
}

impl NumberV2 {
    pub(super) fn into_semantic(self) -> Result<Number, FormatError> {
        Number::new(self.0).map_err(|_| FormatError::InvalidRoProjectRepresentation {
            message: "number must be finite".to_owned(),
        })
    }
}

impl ExpressionV2 {
    fn validate_ids_and_limits(&self) -> Result<(), FormatError> {
        let mut nodes = 0_usize;
        let mut stack = vec![(self, 1_usize)];
        while let Some((node, depth)) = stack.pop() {
            if depth > MAX_EXPRESSION_DEPTH {
                return invalid_representation(format!(
                    "formula expression exceeds {MAX_EXPRESSION_DEPTH}-depth limit"
                ));
            }
            nodes += 1;
            if nodes > MAX_EXPRESSION_NODES {
                return invalid_representation(format!(
                    "formula expression exceeds {MAX_EXPRESSION_NODES}-node limit"
                ));
            }
            match node {
                Self::Reference(reference) => {
                    require_id("formula entity id", &reference.entity)?;
                    require_id("formula field id", &reference.field)?;
                }
                Self::Add(arguments)
                | Self::Subtract(arguments)
                | Self::Multiply(arguments)
                | Self::Divide(arguments)
                | Self::Minimum(arguments)
                | Self::Maximum(arguments) => {
                    stack.push((&arguments.right, depth + 1));
                    stack.push((&arguments.left, depth + 1));
                }
                Self::Number(_) => {}
            }
        }
        Ok(())
    }

    fn into_semantic(self) -> Result<Expression, FormatError> {
        Ok(match self {
            Self::Number(number) => Expression::Number(number.into_semantic()?),
            Self::Reference(reference) => {
                Expression::Reference(FieldRef::new(reference.entity, reference.field))
            }
            Self::Add(arguments) => {
                arguments.into_semantic(|left, right| Expression::Add { left, right })?
            }
            Self::Subtract(arguments) => {
                arguments.into_semantic(|left, right| Expression::Subtract { left, right })?
            }
            Self::Multiply(arguments) => {
                arguments.into_semantic(|left, right| Expression::Multiply { left, right })?
            }
            Self::Divide(arguments) => {
                arguments.into_semantic(|left, right| Expression::Divide { left, right })?
            }
            Self::Minimum(arguments) => {
                arguments.into_semantic(|left, right| Expression::Minimum { left, right })?
            }
            Self::Maximum(arguments) => {
                arguments.into_semantic(|left, right| Expression::Maximum { left, right })?
            }
        })
    }
}

impl BinaryArgumentsV2 {
    fn into_semantic(
        self,
        constructor: impl FnOnce(Box<Expression>, Box<Expression>) -> Expression,
    ) -> Result<Expression, FormatError> {
        Ok(constructor(
            Box::new(self.left.into_semantic()?),
            Box::new(self.right.into_semantic()?),
        ))
    }
}

fn decode_definitions(
    bytes: &[u8],
) -> Result<BTreeMap<KeyedGroupedSumDefinitionId, KeyedGroupedSumDefinition>, FormatError> {
    let records: Vec<DefinitionV2> = decode_json_file("definitions.json", bytes)?;
    let mut definitions = BTreeMap::new();
    for record in records {
        require_id("keyed grouped-sum definition id", &record.id)?;
        let id_text = record.id.clone();
        let definition = record.into_semantic();
        if definitions
            .insert(definition.id.clone(), definition)
            .is_some()
        {
            return invalid_representation(format!(
                "duplicate keyed grouped-sum definition id '{id_text}'"
            ));
        }
    }
    Ok(definitions)
}

pub(super) fn utf8<'a>(path: &str, bytes: &'a [u8]) -> Result<&'a str, FormatError> {
    std::str::from_utf8(bytes).map_err(|source| FormatError::InvalidRoProjectUtf8 {
        path: path.to_owned(),
        source,
    })
}

pub(super) fn map_frontend_error(path: &str, error: FrontendError) -> FormatError {
    match error {
        FrontendError::InvalidJson(source) => FormatError::InvalidRoProjectJson {
            path: path.to_owned(),
            source,
        },
        FrontendError::DuplicateMember(member) => FormatError::DuplicateRoProjectMember {
            path: path.to_owned(),
            member,
        },
        FrontendError::NestingLimit { limit, .. } => FormatError::InvalidRoProjectRepresentation {
            message: format!("'{path}' exceeds .roproj/v2 JSON nesting limit {limit}"),
        },
    }
}

pub(super) fn deserialize_roproj<T>(path: &str, source: &str) -> Result<T, FormatError>
where
    T: DeserializeOwned,
{
    let mut deserializer = serde_json::Deserializer::from_str(source);
    deserializer.disable_recursion_limit();
    let value = T::deserialize(&mut deserializer).map_err(|error| {
        FormatError::InvalidRoProjectRepresentation {
            message: format!("'{path}' does not match .roproj/v2: {error}"),
        }
    })?;
    deserializer
        .end()
        .map_err(|error| FormatError::InvalidRoProjectRepresentation {
            message: format!("'{path}' does not match .roproj/v2: {error}"),
        })?;
    Ok(value)
}

pub(super) fn require_id(kind: &str, id: &str) -> Result<(), FormatError> {
    if id.is_empty() {
        invalid_representation(format!("{kind} must not be empty"))
    } else {
        Ok(())
    }
}

pub(super) fn ensure_increasing(
    kind: &str,
    previous: Option<&str>,
    current: &str,
) -> Result<(), FormatError> {
    let Some(previous) = previous else {
        return Ok(());
    };
    match previous.as_bytes().cmp(current.as_bytes()) {
        std::cmp::Ordering::Less => Ok(()),
        std::cmp::Ordering::Equal => {
            invalid_representation(format!("duplicate {kind} id '{current}'"))
        }
        std::cmp::Ordering::Greater => invalid_representation(format!(
            "{kind} ids are not in unsigned UTF-8 order: '{current}' follows '{previous}'"
        )),
    }
}
