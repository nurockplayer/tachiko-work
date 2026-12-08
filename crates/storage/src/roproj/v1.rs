//! Storage-owned `.roproj/v1` DTOs and canonical tree codec.

mod from_semantic;
mod wire_decode;

use std::convert::Infallible;

use sha2::{Digest, Sha256};
use tachiko_semantic_core::{
    Document, Entity, Expression, FieldDefinition, FieldRef, FieldType, Schema, Value,
};
#[cfg(test)]
use tachiko_semantic_core::{MAX_EXPRESSION_DEPTH, MAX_EXPRESSION_NODES};

use self::wire_decode::{
    BinaryArgumentsV1, DocumentIdentityV1, EntityV1, ExpressionV1, FieldDefinitionV1, FieldRefV1,
    FieldTypeV1, ManifestV1, NumberV1, ROPROJ_V1_MAX_JSON_NESTING, SchemaV1, ValueV1,
    decode_manifest, decode_unordered, decode_unvalidated, deserialize_roproj, ensure_increasing,
    map_frontend_error, require_id, utf8,
};
#[cfg(any(test, feature = "issue-175-research"))]
use self::wire_decode::{decode_json_file, schemas_into_semantic};
use crate::FormatError;
#[cfg(test)]
use crate::strict_json::inspect_roproj;

pub const ROPROJ_V1_FORMAT_VERSION: u32 = 1;
pub const ROPROJ_V1_PATHS: [&str; 18] = [
    "manifest.json",
    "schemas.json",
    "entities/0.jsonl",
    "entities/1.jsonl",
    "entities/2.jsonl",
    "entities/3.jsonl",
    "entities/4.jsonl",
    "entities/5.jsonl",
    "entities/6.jsonl",
    "entities/7.jsonl",
    "entities/8.jsonl",
    "entities/9.jsonl",
    "entities/a.jsonl",
    "entities/b.jsonl",
    "entities/c.jsonl",
    "entities/d.jsonl",
    "entities/e.jsonl",
    "entities/f.jsonl",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CanonicalRoProjectFile {
    path: String,
    bytes: Vec<u8>,
}

impl CanonicalRoProjectFile {
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CanonicalRoProjectV1 {
    files: Vec<CanonicalRoProjectFile>,
}

#[derive(Debug)]
pub enum CanonicalRoProjectAdmissionError<E> {
    Format(FormatError),
    Profile(E),
}

impl CanonicalRoProjectV1 {
    #[must_use]
    pub fn files(&self) -> &[CanonicalRoProjectFile] {
        &self.files
    }

    #[must_use]
    pub fn file(&self, path: &str) -> Option<&[u8]> {
        self.files
            .iter()
            .find(|file| file.path == path)
            .map(CanonicalRoProjectFile::bytes)
    }

    /// Construct an exact canonical `.roproj/v1` tree from ordered path/byte pairs.
    ///
    /// # Errors
    ///
    /// Returns a `.roproj` format, version, JSON, semantic, or representation
    /// error unless the input is the exact canonical eighteen-file tree.
    pub fn try_from_files(files: Vec<(String, Vec<u8>)>) -> Result<Self, FormatError> {
        match Self::try_from_files_with_profile(files, |_| Ok::<(), Infallible>(())) {
            Ok((tree, _)) => Ok(tree),
            Err(CanonicalRoProjectAdmissionError::Format(error)) => Err(error),
            Err(CanonicalRoProjectAdmissionError::Profile(never)) => match never {},
        }
    }

    /// Admit an exact canonical tree while allowing a caller-owned resource
    /// profile to reject the decoded document before semantic validation.
    ///
    /// The callback must inspect resource shape only. Successful return still
    /// requires complete storage-owned semantic validation and byte-for-byte
    /// canonical re-encoding before the document is released.
    ///
    /// # Errors
    ///
    /// Returns a storage format error when the tree is invalid or noncanonical,
    /// or the caller's profile error when bounded admission rejects the decoded
    /// document before semantic validation.
    pub fn try_from_files_with_profile<E>(
        files: Vec<(String, Vec<u8>)>,
        profile: impl FnOnce(&Document) -> Result<(), E>,
    ) -> Result<(Self, Document), CanonicalRoProjectAdmissionError<E>> {
        if files.len() != ROPROJ_V1_PATHS.len() {
            return Err(CanonicalRoProjectAdmissionError::Format(
                FormatError::InvalidRoProjectRepresentation {
                    message: format!(
                        "canonical tree requires {} files, found {}",
                        ROPROJ_V1_PATHS.len(),
                        files.len()
                    ),
                },
            ));
        }
        for (index, ((path, _), expected)) in files.iter().zip(ROPROJ_V1_PATHS).enumerate() {
            if path != expected {
                return Err(CanonicalRoProjectAdmissionError::Format(
                    FormatError::InvalidRoProjectRepresentation {
                        message: format!(
                            "canonical path {index} must be '{expected}', found '{path}'"
                        ),
                    },
                ));
            }
        }
        let tree = Self {
            files: files
                .into_iter()
                .map(|(path, bytes)| CanonicalRoProjectFile { path, bytes })
                .collect(),
        };
        let document =
            decode_unvalidated(&tree).map_err(CanonicalRoProjectAdmissionError::Format)?;
        profile(&document).map_err(CanonicalRoProjectAdmissionError::Profile)?;
        super::super::check_document(&document)
            .map_err(CanonicalRoProjectAdmissionError::Format)?;
        validate_semantic_expression_limits(&document)
            .map_err(CanonicalRoProjectAdmissionError::Format)?;
        let canonical =
            encode_validated(&document).map_err(CanonicalRoProjectAdmissionError::Format)?;
        if tree != canonical {
            return Err(CanonicalRoProjectAdmissionError::Format(
                FormatError::InvalidRoProjectRepresentation {
                    message: "tree bytes are not canonical .roproj/v1".to_owned(),
                },
            ));
        }
        Ok((tree, document))
    }
}

/// Encode a valid semantic document into the exact canonical `.roproj/v1` tree.
///
/// # Errors
///
/// Returns [`FormatError::InvalidDocument`] when semantic validation fails or
/// [`FormatError::Json`] when canonical JSON string encoding fails.
pub fn encode(document: &Document) -> Result<CanonicalRoProjectV1, FormatError> {
    super::super::reject_legacy_project_facets(document)?;
    if !document.keyed_grouped_sum_definitions.is_empty() {
        return invalid_representation(
            "saved keyed grouped-sum definitions require .roproj/v2".to_owned(),
        );
    }
    super::super::check_document(document)?;
    validate_semantic_expression_limits(document)?;
    encode_validated(document)
}

fn encode_validated(document: &Document) -> Result<CanonicalRoProjectV1, FormatError> {
    let manifest = ManifestV1::from_semantic(document);
    let mut schemas = document
        .schemas
        .values()
        .map(SchemaV1::from_semantic)
        .collect::<Result<Vec<_>, _>>()?;
    schemas.sort_by(|left, right| left.id.as_bytes().cmp(right.id.as_bytes()));
    let mut entities = document
        .entities
        .values()
        .map(EntityV1::from_semantic)
        .collect::<Result<Vec<_>, _>>()?;
    entities.sort_by(|left, right| left.id.as_bytes().cmp(right.id.as_bytes()));

    let mut files = Vec::with_capacity(ROPROJ_V1_PATHS.len());
    files.push(CanonicalRoProjectFile {
        path: ROPROJ_V1_PATHS[0].to_owned(),
        bytes: render_manifest(&manifest)?.into_bytes(),
    });
    files.push(CanonicalRoProjectFile {
        path: ROPROJ_V1_PATHS[1].to_owned(),
        bytes: render_schemas(&schemas)?.into_bytes(),
    });

    let mut shards = std::array::from_fn::<String, 16, _>(|_| String::new());
    for entity in entities {
        let shard = shard_index(&entity.id);
        write_entity(&mut shards[shard], &entity)?;
        shards[shard].push('\n');
    }
    for (index, path) in ROPROJ_V1_PATHS.iter().enumerate().skip(2) {
        files.push(CanonicalRoProjectFile {
            path: (*path).to_owned(),
            bytes: std::mem::take(&mut shards[index - 2]).into_bytes(),
        });
    }

    Ok(CanonicalRoProjectV1 { files })
}

/// Decode an exact canonical `.roproj/v1` tree into the semantic document.
///
/// Manifest format/version dispatch completes before schema or entity bytes
/// receive DTO or semantic interpretation.
///
/// # Errors
///
/// Returns an explicit `.roproj` format/version error, a strict JSON or
/// representation error, or [`FormatError::InvalidDocument`] when semantic
/// validation fails.
pub fn decode(tree: &CanonicalRoProjectV1) -> Result<Document, FormatError> {
    let document = decode_unvalidated(tree)?;
    super::super::check_document(&document)?;
    validate_semantic_expression_limits(&document)?;
    Ok(document)
}

pub(crate) fn dispatch_manifest(bytes: &[u8]) -> Result<(), FormatError> {
    decode_manifest(bytes).map(|_| ())
}

pub(crate) fn canonicalize_unordered(
    manifest_bytes: &[u8],
    schemas_bytes: &[u8],
    entity_records: Vec<(String, Vec<u8>)>,
) -> Result<CanonicalRoProjectV1, FormatError> {
    let document = decode_unordered(manifest_bytes, schemas_bytes, entity_records)?;
    super::super::check_document(&document)?;
    validate_semantic_expression_limits(&document)?;
    encode(&document)
}

impl ManifestV1 {
    fn from_semantic(document: &Document) -> Self {
        Self {
            format: "tachiko.roproj".to_owned(),
            format_version: ROPROJ_V1_FORMAT_VERSION,
            document: DocumentIdentityV1 {
                id: document.id.to_string(),
                title: document.title.clone(),
            },
        }
    }
}

impl SchemaV1 {
    fn from_semantic(schema: &Schema) -> Result<Self, FormatError> {
        let mut fields = schema
            .fields
            .values()
            .map(FieldDefinitionV1::from_semantic)
            .collect::<Result<Vec<_>, _>>()?;
        fields.sort_by(|left, right| left.id.as_bytes().cmp(right.id.as_bytes()));
        Ok(Self {
            id: schema.id.to_string(),
            key: schema.key.to_string(),
            fields,
        })
    }
}

impl FieldDefinitionV1 {
    fn from_semantic(field: &FieldDefinition) -> Result<Self, FormatError> {
        Ok(Self {
            id: field.id.to_string(),
            key: field.key.to_string(),
            field_type: FieldTypeV1::from_semantic(&field.field_type)?,
            required: field.required,
        })
    }
}

impl FieldTypeV1 {
    fn from_semantic(field_type: &FieldType) -> Result<Self, FormatError> {
        Ok(match field_type {
            FieldType::Auto => return Err(FormatError::UnsupportedAutoField),
            FieldType::Number => Self::Number,
            FieldType::Text => Self::Text,
            FieldType::Boolean => Self::Boolean,
            FieldType::Date => {
                return invalid_representation(
                    "Date is not representable in frozen .roproj/v1; use direct-ro/v2".to_owned(),
                );
            }
            FieldType::Reference { schema } => Self::Reference {
                schema: schema.to_string(),
            },
        })
    }
}

impl EntityV1 {
    fn from_semantic(entity: &Entity) -> Result<Self, FormatError> {
        let fields = entity
            .fields
            .iter()
            .map(|(id, value)| Ok((id.to_string(), ValueV1::from_semantic(value)?)))
            .collect::<Result<_, FormatError>>()?;
        Ok(Self {
            id: entity.id.to_string(),
            key: entity.key.to_string(),
            schema: entity.schema.to_string(),
            fields,
        })
    }
}

impl ValueV1 {
    fn from_semantic(value: &Value) -> Result<Self, FormatError> {
        Ok(match value {
            Value::Number(number) => Self::Number(NumberV1(number.get())),
            Value::Text(text) => Self::Text(text.clone()),
            Value::Boolean(boolean) => Self::Boolean(*boolean),
            Value::Date(_) => {
                return invalid_representation(
                    "Date is not representable in frozen .roproj/v1; use direct-ro/v2".to_owned(),
                );
            }
            Value::Reference(entity) => Self::Reference(entity.to_string()),
            Value::Formula(expression) => Self::Formula(ExpressionV1::from_semantic(expression)?),
        })
    }
}

const SAME_ROW_REFERENCE_REFUSAL: &str = "same-row references are not representable in frozen .roproj/v1; use .roproj/v3 or direct-ro/v2";
const CONDITIONAL_EXPRESSION_REFUSAL: &str = "conditional and rounding formula expressions are not representable in frozen .roproj/v1; use .roproj/v3 or direct-ro/v2";
const LOOKUP_EXPRESSION_REFUSAL: &str = "lookups, conditional aggregates and deleted references are not representable in frozen .roproj/v1; use .roproj/v3";
const COLUMN_TOTAL_REFUSAL: &str =
    "column totals are not representable in frozen .roproj/v1; use .roproj/v3 or direct-ro/v2";

impl FieldRefV1 {
    fn from_semantic(reference: &FieldRef) -> Self {
        Self {
            entity: reference.entity.to_string(),
            field: reference.field.to_string(),
        }
    }
}

impl BinaryArgumentsV1 {
    fn from_semantic(left: &Expression, right: &Expression) -> Result<Self, FormatError> {
        Ok(Self {
            left: Box::new(ExpressionV1::from_semantic(left)?),
            right: Box::new(ExpressionV1::from_semantic(right)?),
        })
    }
}

fn render_manifest(manifest: &ManifestV1) -> Result<String, FormatError> {
    let mut output = String::new();
    output.push_str("{\n");
    pretty_member_string(&mut output, 1, "format", &manifest.format, true)?;
    pretty_member_literal(
        &mut output,
        1,
        "format_version",
        &manifest.format_version.to_string(),
        true,
    )?;
    pretty_member_prefix(&mut output, 1, "document")?;
    output.push_str("{\n");
    pretty_member_string(&mut output, 2, "id", &manifest.document.id, true)?;
    pretty_member_string(&mut output, 2, "title", &manifest.document.title, false)?;
    push_indent(&mut output, 1);
    output.push_str("}\n}\n");
    Ok(output)
}

fn render_schemas(schemas: &[SchemaV1]) -> Result<String, FormatError> {
    let mut output = String::new();
    if schemas.is_empty() {
        output.push_str("[]\n");
        return Ok(output);
    }
    output.push_str("[\n");
    for (index, schema) in schemas.iter().enumerate() {
        write_schema(&mut output, schema, 1)?;
        if index + 1 != schemas.len() {
            output.push(',');
        }
        output.push('\n');
    }
    output.push_str("]\n");
    Ok(output)
}

fn write_schema(output: &mut String, schema: &SchemaV1, indent: usize) -> Result<(), FormatError> {
    push_indent(output, indent);
    output.push_str("{\n");
    pretty_member_string(output, indent + 1, "id", &schema.id, true)?;
    pretty_member_string(output, indent + 1, "key", &schema.key, true)?;
    pretty_member_prefix(output, indent + 1, "fields")?;
    if schema.fields.is_empty() {
        output.push_str("[]\n");
    } else {
        output.push_str("[\n");
        for (index, field) in schema.fields.iter().enumerate() {
            write_field_definition(output, field, indent + 2)?;
            if index + 1 != schema.fields.len() {
                output.push(',');
            }
            output.push('\n');
        }
        push_indent(output, indent + 1);
        output.push_str("]\n");
    }
    push_indent(output, indent);
    output.push('}');
    Ok(())
}

fn write_field_definition(
    output: &mut String,
    field: &FieldDefinitionV1,
    indent: usize,
) -> Result<(), FormatError> {
    push_indent(output, indent);
    output.push_str("{\n");
    pretty_member_string(output, indent + 1, "id", &field.id, true)?;
    pretty_member_string(output, indent + 1, "key", &field.key, true)?;
    pretty_member_prefix(output, indent + 1, "field_type")?;
    write_field_type(output, &field.field_type, indent + 1)?;
    output.push_str(",\n");
    pretty_member_literal(
        output,
        indent + 1,
        "required",
        if field.required { "true" } else { "false" },
        false,
    )?;
    push_indent(output, indent);
    output.push('}');
    Ok(())
}

fn write_field_type(
    output: &mut String,
    field_type: &FieldTypeV1,
    indent: usize,
) -> Result<(), FormatError> {
    output.push_str("{\n");
    match field_type {
        FieldTypeV1::Number => pretty_member_string(output, indent + 1, "type", "number", false)?,
        FieldTypeV1::Text => pretty_member_string(output, indent + 1, "type", "text", false)?,
        FieldTypeV1::Boolean => pretty_member_string(output, indent + 1, "type", "boolean", false)?,
        FieldTypeV1::Reference { schema } => {
            pretty_member_string(output, indent + 1, "type", "reference", true)?;
            pretty_member_string(output, indent + 1, "schema", schema, false)?;
        }
    }
    push_indent(output, indent);
    output.push('}');
    Ok(())
}

fn write_entity(output: &mut String, entity: &EntityV1) -> Result<(), FormatError> {
    output.push('{');
    compact_member_string(output, "id", &entity.id, true)?;
    compact_member_string(output, "key", &entity.key, true)?;
    compact_member_string(output, "schema", &entity.schema, true)?;
    compact_member_prefix(output, "fields")?;
    output.push('{');
    for (index, (id, value)) in entity.fields.iter().enumerate() {
        write_json_string(output, id)?;
        output.push(':');
        write_value(output, value)?;
        if index + 1 != entity.fields.len() {
            output.push(',');
        }
    }
    output.push_str("}}");
    Ok(())
}

fn write_value(output: &mut String, value: &ValueV1) -> Result<(), FormatError> {
    output.push('{');
    match value {
        ValueV1::Number(number) => {
            compact_member_string(output, "kind", "number", true)?;
            compact_member_number(output, "value", *number, false)?;
        }
        ValueV1::Text(text) => {
            compact_member_string(output, "kind", "text", true)?;
            compact_member_string(output, "value", text, false)?;
        }
        ValueV1::Boolean(boolean) => {
            compact_member_string(output, "kind", "boolean", true)?;
            compact_member_literal(
                output,
                "value",
                if *boolean { "true" } else { "false" },
                false,
            )?;
        }
        ValueV1::Reference(entity) => {
            compact_member_string(output, "kind", "reference", true)?;
            compact_member_string(output, "value", entity, false)?;
        }
        ValueV1::Formula(expression) => {
            compact_member_string(output, "kind", "formula", true)?;
            compact_member_prefix(output, "value")?;
            write_expression(output, expression)?;
        }
    }
    output.push('}');
    Ok(())
}

fn write_expression(output: &mut String, expression: &ExpressionV1) -> Result<(), FormatError> {
    output.push('{');
    match expression {
        ExpressionV1::Number(number) => {
            compact_member_string(output, "op", "number", true)?;
            compact_member_number(output, "args", *number, false)?;
        }
        ExpressionV1::Reference(reference) => {
            compact_member_string(output, "op", "reference", true)?;
            compact_member_prefix(output, "args")?;
            output.push('{');
            compact_member_string(output, "entity", &reference.entity, true)?;
            compact_member_string(output, "field", &reference.field, false)?;
            output.push('}');
        }
        ExpressionV1::Add(args) => write_binary_expression(output, "add", args)?,
        ExpressionV1::Subtract(args) => write_binary_expression(output, "subtract", args)?,
        ExpressionV1::Multiply(args) => write_binary_expression(output, "multiply", args)?,
        ExpressionV1::Divide(args) => write_binary_expression(output, "divide", args)?,
        ExpressionV1::Minimum(args) => write_binary_expression(output, "minimum", args)?,
        ExpressionV1::Maximum(args) => write_binary_expression(output, "maximum", args)?,
    }
    output.push('}');
    Ok(())
}

fn write_binary_expression(
    output: &mut String,
    operator: &str,
    arguments: &BinaryArgumentsV1,
) -> Result<(), FormatError> {
    compact_member_string(output, "op", operator, true)?;
    compact_member_prefix(output, "args")?;
    output.push('{');
    compact_member_prefix(output, "left")?;
    write_expression(output, &arguments.left)?;
    output.push(',');
    compact_member_prefix(output, "right")?;
    write_expression(output, &arguments.right)?;
    output.push('}');
    Ok(())
}

fn pretty_member_prefix(output: &mut String, indent: usize, name: &str) -> Result<(), FormatError> {
    push_indent(output, indent);
    write_json_string(output, name)?;
    output.push_str(": ");
    Ok(())
}

fn pretty_member_string(
    output: &mut String,
    indent: usize,
    name: &str,
    value: &str,
    comma: bool,
) -> Result<(), FormatError> {
    pretty_member_prefix(output, indent, name)?;
    write_json_string(output, value)?;
    if comma {
        output.push(',');
    }
    output.push('\n');
    Ok(())
}

fn pretty_member_literal(
    output: &mut String,
    indent: usize,
    name: &str,
    value: &str,
    comma: bool,
) -> Result<(), FormatError> {
    pretty_member_prefix(output, indent, name)?;
    output.push_str(value);
    if comma {
        output.push(',');
    }
    output.push('\n');
    Ok(())
}

fn compact_member_prefix(output: &mut String, name: &str) -> Result<(), FormatError> {
    write_json_string(output, name)?;
    output.push(':');
    Ok(())
}

fn compact_member_string(
    output: &mut String,
    name: &str,
    value: &str,
    comma: bool,
) -> Result<(), FormatError> {
    compact_member_prefix(output, name)?;
    write_json_string(output, value)?;
    if comma {
        output.push(',');
    }
    Ok(())
}

fn compact_member_number(
    output: &mut String,
    name: &str,
    value: NumberV1,
    comma: bool,
) -> Result<(), FormatError> {
    if !value.0.is_finite() {
        return invalid_representation("number must be finite".to_owned());
    }
    let value = if value.0 == 0.0 { 0.0 } else { value.0 };
    let mut buffer = ryu_js::Buffer::new();
    compact_member_prefix(output, name)?;
    output.push_str(buffer.format_finite(value));
    if comma {
        output.push(',');
    }
    Ok(())
}

fn compact_member_literal(
    output: &mut String,
    name: &str,
    value: &str,
    comma: bool,
) -> Result<(), FormatError> {
    compact_member_prefix(output, name)?;
    output.push_str(value);
    if comma {
        output.push(',');
    }
    Ok(())
}

fn write_json_string(output: &mut String, value: &str) -> Result<(), FormatError> {
    output.push_str(&serde_json::to_string(value)?);
    Ok(())
}

fn push_indent(output: &mut String, indent: usize) {
    for _ in 0..indent {
        output.push_str("  ");
    }
}

fn shard_index(entity_id: &str) -> usize {
    usize::from(Sha256::digest(entity_id.as_bytes())[0] >> 4)
}

fn validate_semantic_expression_limits(document: &Document) -> Result<(), FormatError> {
    for entity in document.entities.values() {
        for value in entity.fields.values() {
            let Value::Formula(expression) = value else {
                continue;
            };
            expression_limits::validate(expression)?;
        }
    }
    Ok(())
}

fn invalid_representation<T>(message: String) -> Result<T, FormatError> {
    Err(FormatError::InvalidRoProjectRepresentation { message })
}

mod entity_shard;
mod expression_limits;

#[cfg(any(test, feature = "issue-175-research"))]
mod issue_175_oracle_bridge;

#[cfg(test)]
mod issue_175_research;

#[cfg(feature = "issue-175-research")]
pub use issue_175_oracle_bridge::issue_175_admit_a0_a1;

#[cfg(test)]
mod tests;
