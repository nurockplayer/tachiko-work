use crate::InteropMetadata;
use crate::capacity::SessionProfile;
use crate::interop_adapter::{FidelityCategory, FidelityFinding};
use crate::spreadsheet_request::SpreadsheetFormat;

pub(super) fn prepare(
    export_metadata: &mut InteropMetadata,
    format: SpreadsheetFormat,
    profile: SessionProfile,
) -> Vec<FidelityFinding> {
    let mut findings = Vec::new();
    if !matches!(format, SpreadsheetFormat::Xlsx) || matches!(profile, SessionProfile::TextCapacity)
    {
        return findings;
    }

    // The declared XLSX import profile requires a header. Updating the export
    // mapping before projection shifts bound formula coordinates for output.
    for sheet in &mut export_metadata.sheets {
        if !sheet.has_header {
            sheet.has_header = true;
            findings.push(FidelityFinding {
                category: FidelityCategory::Converted,
                code: "xlsx_header_inserted".to_owned(),
                location: sheet.name.clone(),
                message: "XLSX output inserts the declared column names as a header row and adjusts formula coordinates. The source project and its original header setting are unchanged.".to_owned(),
                blocking: false,
            });
        }
    }
    findings
}
