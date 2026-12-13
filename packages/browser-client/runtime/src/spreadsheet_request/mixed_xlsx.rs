use std::{borrow::Cow, mem::discriminant};

use tachiko_workspace_engine::{FieldRef, Value};

use super::{DesignerError, DesignerResponse, DesignerRuntime, ImportFieldType, SpreadsheetImport};
use crate::{
    DesignerWireReply, FormulaCalculationOutcome,
    capacity::SessionProfile,
    ensure_wire_reply_size,
    interop_adapter::{
        FidelityCategory, FidelityFinding, ImportOptions, SourceValue, SourceWorkbook,
        export_xlsx_for_profile, import_xlsx_source,
    },
    interop_document::ImportedOutput,
};

#[cfg(test)]
mod tests;

pub(super) fn admit(
    request: &SpreadsheetImport,
    workbook: &SourceWorkbook,
) -> Result<(DesignerRuntime, DesignerResponse), DesignerError> {
    let mut legacy = request.selection.clone();
    for kind in legacy.column_types.iter_mut().flatten() {
        if *kind == ImportFieldType::Auto {
            *kind = ImportFieldType::Text;
        }
    }
    let promoted = promote_selection(workbook, &request.selection, &legacy);
    let legacy_result = request.admit(Cow::Borrowed(workbook), &legacy, None);
    if promoted == legacy {
        return legacy_result;
    }
    // Both candidates remain private until the whole workbook passes the
    // legacy liveness check and the XLSX round trip.
    let Ok(candidate) = request.admit(Cow::Borrowed(workbook), &promoted, None) else {
        return legacy_result;
    };
    if !legacy_result
        .as_ref()
        .ok()
        .is_none_or(|(before, _)| preserves_formulas(before, &candidate.0))
    {
        return legacy_result;
    }
    match represents_xlsx(workbook, &candidate.0) {
        Ok(true) => Ok(candidate),
        Ok(false) => legacy_result,
        Err(message) => {
            let (runtime, response) = legacy_result?;
            let response = report_round_trip_error(response, runtime.profile, message);
            Ok((runtime, response))
        }
    }
}

fn report_round_trip_error(
    mut response: DesignerResponse,
    profile: SessionProfile,
    message: String,
) -> DesignerResponse {
    import_ledger(&mut response).push(FidelityFinding {
        category: FidelityCategory::PreservedReadable,
        code: "xlsx_auto_promotion_round_trip_failed".into(),
        location: "workbook".into(),
        message,
        blocking: false,
    });
    let reply = DesignerWireReply::Ok { response };
    let exceeds_budget = matches!(
        ensure_wire_reply_size(&reply, profile),
        Err(DesignerError::ProjectionTooLarge { .. })
    );
    let DesignerWireReply::Ok { mut response } = reply else {
        unreachable!("the reply wraps a successful import");
    };
    if exceeds_budget {
        import_ledger(&mut response).pop();
    }
    response
}

fn import_ledger(response: &mut DesignerResponse) -> &mut Vec<FidelityFinding> {
    match response {
        DesignerResponse::Imported(imported) => &mut imported.ledger,
        DesignerResponse::ImportedWindow(imported) => &mut imported.ledger,
        _ => unreachable!("spreadsheet admission returns an import response"),
    }
}

fn promote_selection(
    workbook: &SourceWorkbook,
    requested: &crate::ImportSelection,
    legacy: &crate::ImportSelection,
) -> crate::ImportSelection {
    let mut promoted = legacy.clone();
    for ((sheet, requested), kinds) in workbook
        .sheets
        .iter()
        .zip(&requested.column_types)
        .zip(&mut promoted.column_types)
    {
        for (column, (kind, requested)) in kinds.iter_mut().zip(requested).enumerate() {
            if *requested == ImportFieldType::Auto
                && sheet
                    .rows
                    .iter()
                    .any(|row| row.get(column).is_some_and(text_coerces))
            {
                *kind = ImportFieldType::Auto;
            }
        }
    }
    promoted
}

fn text_coerces(cell: &crate::interop_adapter::SourceCell) -> bool {
    cell.formula.is_none()
        && matches!(
            cell.value,
            SourceValue::Number { .. } | SourceValue::Date { .. } | SourceValue::Boolean { .. }
        )
}

fn preserves_formulas(before: &DesignerRuntime, after: &DesignerRuntime) -> bool {
    let targets = before
        .session
        .document()
        .entities
        .values()
        .flat_map(|entity| {
            entity
                .fields
                .iter()
                .filter(|(_, value)| matches!(value, Value::Formula(_)))
                .map(|(field, _)| FieldRef::new(entity.id.clone(), field.clone()))
        })
        .collect::<Vec<_>>();
    let Ok(current) = after.session.query_fields(&targets) else {
        return false;
    };
    let previous = before
        .session
        .query_fields(&targets)
        .expect("live formula subjects exist");
    previous
        .value()
        .iter()
        .zip(current.value())
        .all(|(before, after)| {
            let Some(after) = after.calculated_value.as_ref() else {
                return false;
            };
            before.calculated_value.as_ref().is_some_and(|before| {
                matches!(
                    before,
                    FormulaCalculationOutcome::CellFailure(_)
                        | FormulaCalculationOutcome::Failure(_)
                        | FormulaCalculationOutcome::Unavailable
                ) || discriminant(before) == discriminant(after)
            })
        })
}

fn represents_xlsx(source: &SourceWorkbook, runtime: &DesignerRuntime) -> Result<bool, String> {
    let metadata = &runtime
        .imported
        .as_ref()
        .expect("admitted import metadata")
        .metadata;
    let (workbook, errors) = runtime
        .export_imported_workbook(runtime.current_revision(), metadata, ImportedOutput::Xlsx)
        .map_err(|error| format!("XLSX Auto promotion round-trip export failed: {error}"))?;
    let bytes = export_xlsx_for_profile(
        (&workbook, errors.as_slice()),
        runtime.imported_output_profile(),
    )
    .map_err(|error| format!("XLSX Auto promotion round-trip export failed: {error}"))?;
    let bytes = bytes.as_slice();
    #[cfg(test)]
    let bytes = tests::round_trip_input(bytes);
    let round_trip = import_xlsx_source(
        bytes,
        &ImportOptions::default(),
        runtime.profile == SessionProfile::WorkingSize,
    )
    .map_err(|error| format!("XLSX Auto promotion round-trip re-import failed: {error}"))?;
    Ok(source
        .sheets
        .iter()
        .zip(&round_trip.sheets)
        .all(|(before, after)| {
            before.layout.summary_row.as_ref().is_none_or(|before| {
                after.layout.summary_row.as_ref().is_some_and(|after| {
                    before
                        .cells
                        .iter()
                        .map(|cell| (cell.column, cell.aggregate))
                        .eq(after.cells.iter().map(|cell| (cell.column, cell.aggregate)))
                })
            })
        }))
}
