use super::{
    CanonicalRoProjectV3, CanonicalRoProjectV3AdmissionError, Document, Expression, FormatError,
    PresentationStore, ROPROJ_V3_FORMAT_VERSION, ROPROJ_V3_MAX_JSON_NESTING, ROPROJ_V3_PATHS,
    ROPROJ_V4_FORMAT_VERSION, Value, VersionToken, decode_presentation, decode_with_limit,
    deserialize_roproj, encode_presented, inspect_roproj, invalid_representation,
    map_frontend_error, presentation_error, utf8, validate_presentation,
};
use crate::number_format::{document_uses_time, is_time};

/// Decode a canonical v3 or v4 tree. Upgrading its semantic document is identity.
///
/// # Errors
///
/// Returns format or semantic errors when the tree is invalid.
pub fn decode_current(tree: &CanonicalRoProjectV3) -> Result<Document, FormatError> {
    decode_with_limit(tree, ROPROJ_V4_FORMAT_VERSION)
}

/// Encode with the lowest supported version that represents the document.
///
/// # Errors
///
/// Returns semantic, presentation, or representation errors.
pub fn encode_current(
    document: &Document,
    store: &PresentationStore,
) -> Result<CanonicalRoProjectV3, FormatError> {
    let version = if uses_xlsx_layout(store) || presentation_uses_time(store) {
        ROPROJ_V4_FORMAT_VERSION
    } else {
        document_version(document)
    };
    encode_presented(document, store, version)
}

pub(super) fn check_presentation_version(
    store: &PresentationStore,
    version: u32,
) -> Result<(), FormatError> {
    if version >= ROPROJ_V4_FORMAT_VERSION {
        return Ok(());
    }
    if presentation_uses_time(store) {
        return Err(FormatError::UnsupportedTimeFormat);
    }
    if uses_xlsx_layout(store) {
        return invalid_representation("XLSX source layout requires .roproj/v4".to_owned());
    }
    Ok(())
}

pub(super) fn admit_presentation(
    bytes: &[u8],
    document: &Document,
    version: u32,
) -> Result<(), FormatError> {
    let store = decode_presentation(bytes)?;
    check_presentation_version(&store, version)?;
    validate_presentation(&store, document).map_err(|error| presentation_error(&error))
}

fn uses_xlsx_layout(store: &PresentationStore) -> bool {
    store
        .tables
        .values()
        .any(|table| table.xlsx_source_layout.is_some())
}

fn presentation_uses_time(store: &PresentationStore) -> bool {
    store
        .styles
        .values()
        .filter_map(|style| style.number_format.as_ref())
        .any(is_time)
}

/// Lowest project format that can preserve the document without presentation.
#[must_use]
pub fn document_version(document: &Document) -> u32 {
    if !document.retained_excel_formulas.is_empty()
        || !document.authored_formulas.is_empty()
        || document_uses_time(document)
        || uses_v4_expressions(document)
    {
        ROPROJ_V4_FORMAT_VERSION
    } else {
        ROPROJ_V3_FORMAT_VERSION
    }
}

fn uses_v4_expressions(document: &Document) -> bool {
    for value in document
        .entities
        .values()
        .flat_map(|entity| entity.fields.values())
    {
        if let Value::Formula(expression) = value {
            if expression_uses_v4(expression) {
                return true;
            }
        }
    }
    false
}

fn expression_uses_v4(expression: &Expression) -> bool {
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        if matches!(
            node,
            Expression::Lookup { rows: Some(_), .. }
                | Expression::RangeAggregate { .. }
                | Expression::TextLiteral(_)
                | Expression::TextFormat { .. }
                | Expression::DateConstructor(_)
        ) {
            return true;
        }
        pending.extend(node.children());
    }
    false
}
pub(super) fn check_document_version(document: &Document, version: u32) -> Result<(), FormatError> {
    if version >= ROPROJ_V4_FORMAT_VERSION {
        return super::retained_excel::validate(document);
    }
    crate::reject_formula_sources(document)?;
    if document_uses_time(document) {
        return Err(FormatError::UnsupportedTimeFormat);
    }
    if uses_v4_expressions(document) {
        return invalid_representation("this bound expression requires .roproj/v4".to_owned());
    }
    Ok(())
}

impl CanonicalRoProjectV3 {
    /// Admit v3 or v4 with the caller's resource profile.
    ///
    /// # Errors
    ///
    /// Returns format or profile errors before releasing the document.
    pub fn try_from_current_files_with_profile<E>(
        files: Vec<(String, Vec<u8>)>,
        profile: impl FnOnce(&Document) -> Result<(), E>,
    ) -> Result<(Self, Document), CanonicalRoProjectV3AdmissionError<E>> {
        Self::admit_files(files, ROPROJ_V4_FORMAT_VERSION, profile, |error| {
            FormatError::InvalidRoProjectRepresentation {
                message: format!("invalid keyed grouped-sum definition: {error}"),
            }
        })
    }
}

pub(crate) fn manifest_version(bytes: &[u8]) -> Result<u32, FormatError> {
    let path = ROPROJ_V3_PATHS[0];
    let source = utf8(path, bytes)?;
    let inspection = inspect_roproj(source, ROPROJ_V3_MAX_JSON_NESTING)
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
    match inspection.version {
        None => Err(FormatError::RoProjectVersionMissing),
        Some(VersionToken::Unsigned(version)) => {
            let version = version
                .parse::<u32>()
                .map_err(|_| FormatError::RoProjectVersionMalformed)?;
            if version == 0 {
                Err(FormatError::RoProjectVersionMalformed)
            } else {
                Ok(version)
            }
        }
        Some(VersionToken::Other) => Err(FormatError::RoProjectVersionMalformed),
    }
}
