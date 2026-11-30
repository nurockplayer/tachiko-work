use std::{collections::BTreeMap, io::Cursor};

use tachiko_workspace_engine::{Document, PresentationStore, Value};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::{
    DesignerError, DesignerRuntime,
    capacity::SessionProfile,
    interop_adapter::{
        FidelityCategory, FidelityFinding, SourceValue, archive, column_name,
        xlsx_cells::{nonplain_shared_strings, overwrite_scalar, source_sheet_paths},
    },
    interop_document::InteropSheetMetadata,
};

use super::{finding, package_error, refusal};

mod xml;

const WORKBOOK: &str = "xl/workbook.xml";
const STRINGS: &str = "xl/sharedStrings.xml";

pub(super) struct Original {
    bytes: Vec<u8>,
    baseline: Document,
    presentation: PresentationStore,
    paths: Vec<String>,
    offsets: Vec<u32>,
    summary_rows: Vec<Option<usize>>,
    table_sheets: Vec<bool>,
    has_formulas: bool,
}

type CellEdits<'a> = BTreeMap<(usize, usize), Option<&'a Value>>;
type ExportedEdits = Option<(Vec<u8>, Vec<FidelityFinding>)>;

#[derive(Default)]
struct SheetEdits<'a> {
    cells: CellEdits<'a>,
    appended: Vec<Vec<(usize, &'a Value)>>,
}

impl SheetEdits<'_> {
    fn is_empty(&self) -> bool {
        self.cells.is_empty() && self.appended.is_empty()
    }

    fn has_unsupported_values(&self) -> bool {
        self.cells
            .values()
            .copied()
            .flatten()
            .chain(self.appended.iter().flatten().map(|&(_, value)| value))
            .any(|value| matches!(value, Value::Formula(_) | Value::Reference(_)))
    }
}

impl Original {
    pub(super) fn new(
        runtime: &DesignerRuntime,
        bytes: &[u8],
        offsets: Vec<u32>,
    ) -> Result<Self, DesignerError> {
        let parts = archive(bytes, runtime.profile == SessionProfile::WorkingSize)
            .map_err(package_error)?;
        let paths = source_sheet_paths(&parts, runtime.profile == SessionProfile::WorkingSize)
            .map_err(package_error)?;
        let has_formulas = paths.iter().any(|path| xml::has_formulas(&parts[path]));
        let summary_rows = if has_formulas {
            paths
                .iter()
                .zip(&offsets)
                .map(|(path, offset)| xml::trailing_summary(&parts[path], *offset as usize + 1))
                .collect::<Result<Vec<_>, _>>()?
        } else {
            vec![None; paths.len()]
        };
        let table_sheets = paths
            .iter()
            .map(|path| xml::has_table_parts(&parts[path]))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            bytes: bytes.to_vec(),
            baseline: runtime.session.document().clone(),
            presentation: runtime.presentation.clone(),
            paths,
            offsets,
            summary_rows,
            table_sheets,
            has_formulas,
        })
    }

    pub(super) fn export_edits(
        &self,
        runtime: &DesignerRuntime,
    ) -> Result<ExportedEdits, DesignerError> {
        let document = runtime.session.document();
        let imported = runtime.imported.as_ref().expect("admitted source mapping");
        if imported.lifecycle_changed
            || runtime.presentation != self.presentation
            || !same_structure(&self.baseline, document)
        {
            return Ok(None);
        }
        let sheets = &imported.metadata.sheets;
        let mut edits = Vec::with_capacity(sheets.len());
        for (index, sheet) in sheets.iter().enumerate() {
            let Some(changes) = sheet_edits(
                &self.baseline,
                document,
                sheet,
                self.offsets[index] as usize,
            ) else {
                return Ok(None);
            };
            if !changes.appended.is_empty() {
                self.check_append(index, &sheet.name)?;
            }
            if changes.has_unsupported_values() {
                return Ok(None);
            }
            edits.push(changes);
        }
        if edits.iter().all(SheetEdits::is_empty) {
            return Ok(None);
        }
        self.write(runtime.profile, sheets, edits).map(Some)
    }

    fn check_append(&self, index: usize, sheet_name: &str) -> Result<(), DesignerError> {
        if self.table_sheets[index] {
            return Err(refusal(vec![finding(
                "xlsx_source_table_append",
                sheet_name,
                "Appending rows here would leave the original Excel table range unchanged. Use Save a copy to keep the new rows.",
            )]));
        }
        if let Some(row) = self.summary_rows[index] {
            return Err(refusal(vec![finding(
                "xlsx_source_summary_append",
                &format!("{sheet_name}!{row}:{row}"),
                "Appending rows here would leave the original summary formula above the new data.",
            )]));
        }
        Ok(())
    }

    fn write(
        &self,
        profile: SessionProfile,
        sheets: &[InteropSheetMetadata],
        edits: Vec<SheetEdits<'_>>,
    ) -> Result<(Vec<u8>, Vec<FidelityFinding>), DesignerError> {
        let working = profile == SessionProfile::WorkingSize;
        let parts = archive(&self.bytes, working).map_err(package_error)?;
        let mut replacements = BTreeMap::new();
        let mut ledger = Vec::new();
        let mut changed_strings = false;
        let strings = parts
            .get(STRINGS)
            .map(|bytes| nonplain_shared_strings(bytes, working))
            .transpose()
            .map_err(package_error)?
            .unwrap_or_default();
        for ((sheet, path), edits) in sheets
            .iter()
            .zip(&self.paths)
            .zip(edits)
            .filter(|(_, edits)| !edits.is_empty())
        {
            let (bytes, replaced_shared) =
                xml::worksheet(&parts[path], &sheet.name, edits, &strings)?;
            replacements.insert(path.as_str(), bytes);
            changed_strings |= replaced_shared;
        }
        if changed_strings {
            if let Some(bytes) = xml::remove_string_counts(&parts[STRINGS])? {
                replacements.insert(STRINGS, bytes);
                ledger.push(conversion(STRINGS, "Removed optional shared-string counts after editing a shared-string cell. Existing string entries were preserved."));
            }
        }
        if self.has_formulas {
            if let Some(bytes) = xml::recalculate(&parts[WORKBOOK])? {
                replacements.insert(WORKBOOK, bytes);
                ledger.push(conversion(
                    WORKBOOK,
                    "Enabled full calculation on open so formula results can reflect the edits.",
                ));
            }
        }
        let bytes = replace_parts(&self.bytes, replacements)?;
        archive(&bytes, working).map_err(package_error)?;
        Ok((bytes, ledger))
    }
}

fn same_structure(before: &Document, after: &Document) -> bool {
    before.title == after.title
        && before.schemas == after.schemas
        && before.keyed_grouped_sum_definitions == after.keyed_grouped_sum_definitions
        && before.entities.iter().all(|(id, row)| {
            after.entities.get(id).is_some_and(|current| {
                current.key == row.key && current.schema == row.schema && current.rank == row.rank
            })
        })
}

fn sheet_edits<'a>(
    before: &Document,
    after: &'a Document,
    sheet: &InteropSheetMetadata,
    offset: usize,
) -> Option<SheetEdits<'a>> {
    let mut appended = Vec::new();
    for row in after.entities.values().filter(|row| {
        row.schema.as_str() == sheet.schema_id && !before.entities.contains_key(&row.id)
    }) {
        // Unranked additions follow the source rows in the imported projection.
        if row.rank.is_some() || row.fields.is_empty() {
            return None;
        }
        appended.push(
            sheet
                .columns
                .iter()
                .enumerate()
                .filter_map(|(column, field)| {
                    row.fields
                        .get(field.field_id.as_str())
                        .map(|value| (column, value))
                })
                .collect(),
        );
    }
    Some(SheetEdits {
        cells: cell_edits(before, after, sheet, offset),
        appended,
    })
}

fn cell_edits<'a>(
    before: &Document,
    after: &'a Document,
    sheet: &InteropSheetMetadata,
    offset: usize,
) -> CellEdits<'a> {
    let mut changes = BTreeMap::new();
    for (id, row) in before
        .entities
        .iter()
        .filter(|(_, row)| row.schema.as_str() == sheet.schema_id)
    {
        let current = &after.entities[id];
        if current.fields == row.fields {
            continue;
        }
        // The import assigns row keys in physical order, including gap rows.
        let ordinal: usize = row
            .key
            .as_str()
            .rsplit('_')
            .next()
            .expect("imported row key")
            .parse()
            .expect("imported row ordinal");
        for (column, field) in sheet.columns.iter().enumerate() {
            let value = current.fields.get(field.field_id.as_str());
            if value != row.fields.get(field.field_id.as_str()) {
                changes.insert((ordinal + offset, column), value);
            }
        }
    }
    changes
}

fn contents(
    value: Option<&Value>,
    location: &str,
) -> Result<(&'static str, String), DesignerError> {
    let value = match value {
        None => SourceValue::Empty,
        Some(Value::Text(value)) => SourceValue::Text {
            value: value.clone(),
        },
        Some(Value::Number(value)) => SourceValue::Number { value: value.get() },
        Some(Value::Boolean(value)) => SourceValue::Boolean { value: *value },
        Some(Value::Date(value)) => SourceValue::Date {
            value: value.to_string(),
        },
        Some(Value::Formula(_) | Value::Reference(_)) => unreachable!("scalar edit"),
    };
    overwrite_scalar(value, location).map_err(|finding| refusal(vec![finding]))
}

fn replace_parts(
    original: &[u8],
    mut replacements: BTreeMap<&str, Vec<u8>>,
) -> Result<Vec<u8>, DesignerError> {
    use std::io::Write;

    let mut input = ZipArchive::new(Cursor::new(original)).map_err(package_error)?;
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for i in 0..input.len() {
        let member = input.by_index(i).map_err(package_error)?;
        if let Some(bytes) = replacements.remove(member.name()) {
            output
                .start_file(member.name(), options)
                .map_err(package_error)?;
            output.write_all(&bytes).map_err(package_error)?;
        } else {
            output.raw_copy_file(member).map_err(package_error)?;
        }
    }
    assert!(
        replacements.is_empty(),
        "all edited parts must exist in the source"
    );
    Ok(output.finish().map_err(package_error)?.into_inner())
}

fn conversion(path: &str, message: &str) -> FidelityFinding {
    FidelityFinding {
        category: FidelityCategory::Converted,
        code: "xlsx_overwrite_package_update".into(),
        location: path.into(),
        message: message.into(),
        blocking: false,
    }
}
