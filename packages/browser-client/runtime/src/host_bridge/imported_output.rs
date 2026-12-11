use crate::DesignerError;
use crate::interop_adapter::xlsx_cells::CachedErrors;
use crate::interop_adapter::{
    FidelityCategory, FidelityFinding, InteropError, OutputProfile, SourceWorkbook,
    export_csv_for_profile, export_xlsx_for_profile,
};
use crate::interop_document::imported_export_error;
use crate::spreadsheet_request::SpreadsheetFormat;

pub(super) fn serialize(
    workbook: &mut SourceWorkbook,
    errors: &[CachedErrors],
    profile: OutputProfile,
    format: SpreadsheetFormat,
) -> Result<Vec<u8>, DesignerError> {
    match format {
        SpreadsheetFormat::Csv => {
            let sheet = &workbook.sheets[0];
            let bytes = export_csv_for_profile(sheet, profile)
                .map_err(|error| output_error(error, profile))?;
            workbook.ledger.push(FidelityFinding {
                category: FidelityCategory::LossyOnExport,
                code: "csv_values_only".to_owned(),
                location: sheet.name.clone(),
                message: "CSV exports selected-sheet scalar values only. Blank and present empty Text both become empty CSV fields. Formula definitions, presentation formatting, and other sheets are not preserved; retain the source project.".to_owned(),
                blocking: false,
            });
            Ok(bytes)
        }
        SpreadsheetFormat::Xlsx => export_xlsx_for_profile((&*workbook, errors), profile)
            .map_err(|error| output_error(error, profile)),
    }
}

fn output_error(error: InteropError, profile: OutputProfile) -> DesignerError {
    match error {
        InteropError::Capacity(capacity) | InteropError::CapacityLowerBound(capacity)
            if profile == OutputProfile::WorkingSize =>
        {
            DesignerError::CapacityExceeded(capacity)
        }
        other => imported_export_error("workbook", &other.to_string()),
    }
}
