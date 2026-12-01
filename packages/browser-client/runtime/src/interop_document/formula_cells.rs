use tachiko_formula_engine::CellFailureCode;

use super::{
    A1Geometry, BTreeMap, BTreeSet, DesignerError, DesignerRuntime, Document, EntityId,
    ExportA1Maps, Expression, FidelityCategory, FidelityFinding, FieldId, FieldRef, FieldType,
    InteropMetadata, MAX_PROFILE_STRING_BYTES, OutputProfile, PendingImportFormula, SourceValue,
    export_a1_maps, export_expression, tracker_error,
};
use crate::FormulaCalculationOutcome;

const DELETED_REFERENCE: &str = CellFailureCode::Reference.display();

pub(super) fn copy_non_reference_token(
    source: &str,
    ch: char,
    cursor: &mut usize,
    output: &mut String,
    geometry: &impl A1Geometry,
) -> Result<bool, DesignerError> {
    let rest = &source[*cursor..];
    let deleted_reference = rest.starts_with(DELETED_REFERENCE);
    let length = if deleted_reference {
        DELETED_REFERENCE.len()
    } else if ch.is_ascii_digit() || ch == '.' {
        number_token_length(rest.as_bytes())
    } else {
        geometry.operator(ch)?;
        ch.len_utf8()
    };
    output.push_str(&rest[..length]);
    *cursor += length;
    Ok(deleted_reference)
}

// Keep the spelling of scientific notation through the shared formula parser.
fn number_token_length(bytes: &[u8]) -> usize {
    let mut end = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_digit() || **byte == b'.')
        .count();
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        end += 1;
        if matches!(bytes.get(end), Some(b'+' | b'-')) {
            end += 1;
        }
        end += bytes[end..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
    }
    end
}

pub(super) fn prepare_import_formula_maps(
    document: &mut Document,
    metadata: &InteropMetadata,
    pending: &BTreeMap<FieldRef, PendingImportFormula>,
    ledger: &mut Vec<FidelityFinding>,
) -> ExportA1Maps {
    let mut referenced = BTreeMap::<EntityId, BTreeSet<FieldId>>::new();
    for (target, (_, references, (sheet, _, column))) in pending {
        if references.deleted_reference {
            let sheet = &metadata.sheets[*sheet];
            let field = document
                .schemas
                .get_mut(sheet.schema_id.as_str())
                .unwrap()
                .fields
                .get_mut(&target.field)
                .unwrap();
            if field.field_type == FieldType::Number {
                field.field_type = FieldType::Auto;
                ledger.push(FidelityFinding {
                    category: FidelityCategory::Converted,
                    code: "deleted_reference_column_auto".into(),
                    location: format!("{}:column {}", sheet.name, column + 1),
                    message: "This column uses Auto so its live #REF! formulas and numeric values can be retained.".into(),
                    blocking: false,
                });
            }
        }
        for reference in std::iter::once(target).chain(&references.cells) {
            referenced
                .entry(reference.entity.clone())
                .or_default()
                .insert(reference.field.clone());
        }
    }
    // Guards wrap existing references. Column ranges still cover every row.
    export_a1_maps(document, metadata, Some(&referenced), |_| 0)
}

pub(super) type FormulaCell = (SourceValue, Option<String>, Option<CellFailureCode>);

pub(super) fn export_formula_cell(
    runtime: &DesignerRuntime,
    expression: &Expression,
    target: &FieldRef,
    maps: &ExportA1Maps,
    (profile, values_only): (OutputProfile, bool),
) -> Result<FormulaCell, DesignerError> {
    let result = runtime.session.query_fields(std::slice::from_ref(target))?;
    let (value, error) = match &result.value()[0].calculated_value {
        Some(FormulaCalculationOutcome::Value(number)) => (
            SourceValue::Number {
                value: number.get(),
            },
            None,
        ),
        Some(FormulaCalculationOutcome::CellFailure(failure))
            if !values_only && failure.code == CellFailureCode::Reference =>
        {
            (SourceValue::Empty, Some(failure.code))
        }
        _ => {
            return Err(tracker_error(
                "formula export requires a complete authoritative Number result",
            ));
        }
    };
    if values_only {
        return Ok((value, None, error));
    }
    let formula = export_expression(expression, target, &maps.0, &maps.1)?;
    if formula.len() > MAX_PROFILE_STRING_BYTES {
        return Err(if profile == OutputProfile::WorkingSize {
            DesignerError::ProjectionTooLarge {
                actual: formula.len(),
                maximum: MAX_PROFILE_STRING_BYTES,
            }
        } else {
            tracker_error("export formula exceeds the bounded reimport authoring profile")
        });
    }
    Ok((value, Some(formula), error))
}
