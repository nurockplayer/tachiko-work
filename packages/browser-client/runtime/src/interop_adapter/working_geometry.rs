use super::{
    InteropError, MAX_TEXT_CAPACITY_ROWS, MAX_WORKING_SERIALIZED_SOURCE_BYTES, OutputProfile,
    Result, SourceSheet, SourceValue, SourceWorkbook, Xml, check_import_limit,
};
use crate::CapacityLimit;
use crate::capacity::{WORKING_LIMITS, working_row_limit};

fn plain_sheet(sheet: &SourceSheet) -> bool {
    sheet.has_header
        && sheet.layout.summary_row.is_none()
        && sheet
            .rows
            .iter()
            .flatten()
            .all(|cell| cell.formula.is_none())
}

pub(super) fn workbook_rows(workbook: &SourceWorkbook) -> usize {
    working_row_limit(matches!(workbook.sheets.as_slice(), [sheet] if plain_sheet(sheet)))
}

pub(super) fn xlsx_rows(
    working: bool,
    single_sheet: bool,
    options: &super::ImportOptions,
    data: &Xml<'_>,
    skipped: usize,
) -> usize {
    if !working {
        return MAX_TEXT_CAPACITY_ROWS;
    }
    // Inspect source formulas before decoding cells. Some formula forms are
    // reduced to scalars by the importer and must retain the lower row bound.
    working_row_limit(
        single_sheet
            && options.header
            && data
                .kids("row")
                // Rows above an explicit header are skipped, never imported.
                .filter(|row| {
                    row.attr("r")
                        .and_then(|r| r.parse::<usize>().ok())
                        .is_none_or(|r| r > skipped)
                })
                .flat_map(|row| row.kids("c"))
                .all(|cell| cell.child("f").is_none()),
    )
}

pub(super) fn validate_import(workbook: &SourceWorkbook) -> Result<usize> {
    let cells = workbook
        .sheets
        .iter()
        .flat_map(|sheet| &sheet.rows)
        .flatten()
        .filter(|cell| !matches!(cell.value, SourceValue::Empty) || cell.formula.is_some())
        .count();
    check_import_limit(
        CapacityLimit::PopulatedCells,
        WORKING_LIMITS.populated_cells,
        cells,
        None,
        false,
    )?;
    let bytes = crate::serialized_projection_bytes(workbook)
        .map_err(|_| InteropError::Invalid("source workbook is not encodable".into()))?;
    check_import_limit(
        CapacityLimit::SerializedSourceBytes,
        MAX_WORKING_SERIALIZED_SOURCE_BYTES,
        bytes,
        None,
        false,
    )?;
    Ok(bytes)
}

pub(super) fn validate_csv(sheet: &SourceSheet, profile: OutputProfile) -> Result<()> {
    check_import_limit(
        CapacityLimit::TableFields,
        profile.max_columns(),
        sheet.columns.len(),
        Some(&sheet.name),
        false,
    )?;
    check_import_limit(
        CapacityLimit::TableRows,
        working_row_limit(plain_sheet(sheet)),
        sheet.rows.len(),
        Some(&sheet.name),
        false,
    )
}
