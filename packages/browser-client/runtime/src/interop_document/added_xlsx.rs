use crate::interop_adapter::{
    CellStyle, FidelityCategory, OutputProfile, SourceSheet, native_tables_xlsx_number_findings,
    validate_output_for_profile, validate_xlsx_compatibility,
    xlsx_cells::{CachedErrors, added_worksheet_xml},
};

use super::{
    DesignerError, DesignerRuntime, ImportedOutput, InteropMetadata, current_import_metadata,
    imported_export_error,
};

impl DesignerRuntime {
    pub(crate) fn export_added_worksheets(
        &self,
        metadata: &InteropMetadata,
        original_count: usize,
        general_style: usize,
    ) -> Result<Vec<(String, Vec<u8>)>, DesignerError> {
        let document = self.session.document();
        let output = ImportedOutput::Xlsx;
        let (mut metadata, _) = current_import_metadata(document, metadata, output, self.profile)?;
        // Only regenerated worksheets have proven A1 coordinates in this output.
        // The preserved sheets may have physical gaps or other source-only rows.
        metadata.sheets.drain(..original_count);
        let profile = self.imported_output_profile();
        let (workbook, errors) = self.rebuild_workbook_from_metadata(
            self.current_revision(),
            document,
            &metadata,
            profile,
            output,
            None,
        )?;
        validate_xlsx_compatibility(&workbook)
            .map_err(|finding| DesignerError::ImportedSpreadsheetExport { finding })?;
        let lossy = workbook
            .ledger
            .iter()
            .find(|finding| finding.blocking || finding.category == FidelityCategory::LossyOnExport)
            .cloned()
            .or_else(|| {
                native_tables_xlsx_number_findings(&workbook)
                    .into_iter()
                    .next()
            });
        if let Some(finding) = lossy {
            return Err(DesignerError::ImportedSpreadsheetExport { finding });
        }
        validate_output_for_profile(&workbook, profile)
            .map_err(|error| imported_export_error("workbook", &error.to_string()))?;
        workbook
            .sheets
            .into_iter()
            .zip(errors)
            .map(|(sheet, errors)| encode_sheet(sheet, profile, &errors, general_style))
            .collect()
    }
}

fn encode_sheet(
    sheet: SourceSheet,
    profile: OutputProfile,
    errors: &CachedErrors,
    general_style: usize,
) -> Result<(String, Vec<u8>), DesignerError> {
    if !sheet.has_header {
        return Err(imported_export_error(
            &sheet.name,
            "This worksheet has no XLSX header.",
        ));
    }
    if sheet
        .columns
        .iter()
        .any(|column| column.number_format.is_some())
        || sheet
            .rows
            .iter()
            .flatten()
            .any(|cell| cell.style != CellStyle::default())
    {
        return Err(imported_export_error(
            &sheet.name,
            "Adding this worksheet would require modifying the original styles.",
        ));
    }
    let bytes = added_worksheet_xml(&sheet, profile, errors, general_style)
        .map_err(|error| imported_export_error(&sheet.name, &error.to_string()))?;
    Ok((sheet.name, bytes))
}
