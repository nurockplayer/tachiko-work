use std::collections::{BTreeMap, BTreeSet};

use crate::{
    DesignerError, DesignerRuntime,
    capacity::SessionProfile,
    interop_adapter::{native_tables_caseless_key, xlsx_cells::added_worksheet_style},
    interop_document::InteropMetadata,
};

use super::{Original, Replacements, finding, refusal, same_original_rows, xml};

impl Original {
    pub(super) fn export_added(
        &self,
        runtime: &DesignerRuntime,
        metadata: &InteropMetadata,
    ) -> Result<(Vec<u8>, Vec<crate::interop_adapter::FidelityFinding>), DesignerError> {
        let document = runtime.session.document();
        let unsupported = || {
            added_refusal(
                "xlsx_source_added_sheet_structure",
                "workbook",
                "The original worksheets have other changes that cannot be patched alongside an added worksheet.",
            )
        };
        let original_count = self.sheet_ids.len();
        if metadata.sheets.len() <= original_count
            || self.presentation != runtime.presentation
            || !same_original_rows(&self.baseline, document)
            || self
                .baseline
                .schemas
                .iter()
                .any(|(id, schema)| document.schemas.get(id) != Some(schema))
        {
            return Err(unsupported());
        }
        let (original, added) = metadata.sheets.split_at(original_count);
        if original
            .iter()
            .map(|sheet| &sheet.schema_id)
            .ne(&self.sheet_ids)
        {
            return Err(unsupported());
        }
        let mut names: BTreeSet<_> = original
            .iter()
            .map(|sheet| native_tables_caseless_key(&sheet.name))
            .collect();
        for sheet in added {
            if !names.insert(native_tables_caseless_key(&sheet.name)) {
                return Err(added_refusal(
                    "xlsx_source_added_sheet_name",
                    &sheet.name,
                    "The added worksheet name collides with another XLSX worksheet name.",
                ));
            }
        }
        let edits = self
            .plan_edits(document, original)?
            .ok_or_else(unsupported)?;
        self.write(runtime.profile, original, edits, Some((runtime, metadata)))
    }

    pub(super) fn add_sheets(
        &self,
        runtime: &DesignerRuntime,
        metadata: &InteropMetadata,
        parts: &BTreeMap<String, Vec<u8>>,
        replacements: &mut Replacements<'_>,
    ) -> Result<Vec<(String, Vec<u8>)>, DesignerError> {
        let working = runtime.profile == SessionProfile::WorkingSize;
        let (style, append) = added_worksheet_style(parts, working).map_err(style_refusal)?;
        if let Some(normal) = append {
            for path in &self.paths {
                if xml::uses_cell_style(&parts[path], style).map_err(style_refusal)? {
                    return Err(style_refusal(
                        "An original worksheet already refers to the new style index.",
                    ));
                }
            }
            let updated = xml::append_general_style(&parts[xml::STYLES], style, normal)
                .map_err(style_refusal)?;
            replacements.insert(xml::STYLES, updated);
        }
        let sheets = runtime
            .export_added_worksheets(metadata, self.sheet_ids.len(), style)
            .map_err(|error| {
                added_refusal(
                    "xlsx_source_added_sheet_unrepresentable",
                    "workbook",
                    error.to_string(),
                )
            })?;
        xml::register_sheets(parts, replacements, sheets)
    }
}

fn added_refusal(code: &str, path: &str, message: impl Into<String>) -> DesignerError {
    refusal(vec![finding(code, path, message)])
}

fn style_refusal(message: impl std::fmt::Display) -> DesignerError {
    added_refusal(
        "xlsx_source_added_sheet_styles",
        xml::STYLES,
        format!("{message} Use Save a copy to keep the added worksheets."),
    )
}
