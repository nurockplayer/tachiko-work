use crate::DesignerError;
use crate::interop_adapter::{
    FidelityCategory, FidelityFinding, OutputProfile, SourceWorkbook, export_csv_for_profile,
};

use super::output_error;

pub(super) fn export(
    workbook: &mut SourceWorkbook,
    working_size: bool,
) -> Result<Vec<u8>, DesignerError> {
    let sheet = workbook
        .sheets
        .first()
        .ok_or_else(|| DesignerError::InvalidProjectTransfer {
            message: "Native Tracker export has no worksheet.".to_owned(),
        })?;
    let bytes = export_csv_for_profile(
        sheet,
        if working_size {
            OutputProfile::WorkingSize
        } else {
            OutputProfile::NativeTracker
        },
    )
    .map_err(|error| output_error(error, working_size))?;
    workbook.ledger.push(FidelityFinding {
        category: FidelityCategory::LossyOnExport,
        code: "csv_values_only".to_owned(),
        location: sheet.name.clone(),
        message: "CSV exports Tracker scalar values only. Formatting is not preserved, and formula-leading Text is refused rather than changed; use typed XLSX for that Text.".to_owned(),
        blocking: false,
    });
    Ok(bytes)
}
