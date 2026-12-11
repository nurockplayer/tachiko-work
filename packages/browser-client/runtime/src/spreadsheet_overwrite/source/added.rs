use std::collections::BTreeSet;

use crate::{
    DesignerError, DesignerRuntime, interop_adapter::native_tables_caseless_key,
    interop_document::InteropMetadata,
};

use super::{Original, finding, refusal, same_original_rows};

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
        let parts = runtime
            .export_added_worksheets(metadata, original_count)
            .map_err(|error| {
                added_refusal(
                    "xlsx_source_added_sheet_unrepresentable",
                    "workbook",
                    error.to_string(),
                )
            })?;
        self.write(runtime.profile, original, edits, parts)
    }
}

fn added_refusal(code: &str, path: &str, message: impl Into<String>) -> DesignerError {
    refusal(vec![finding(code, path, message)])
}
