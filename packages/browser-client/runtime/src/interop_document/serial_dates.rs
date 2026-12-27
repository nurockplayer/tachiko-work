//! Check serial-date offsets before column selection using the import A1 translator.
use super::{
    A1Phase, DesignerError, Document, FormulaReferences, ImportA1Geometry, SourceSheet,
    UnboundExpression, column_source, declared_type, metadata_target, parse_a1_address,
    parse_expression, row_is_absolute, summary_cell_aggregate, tracker_error, translate_a1_with,
};
use crate::interop_adapter::numeric_columns;

pub(crate) struct Inspection {
    numeric: Vec<Vec<bool>>,
    // The shared translator takes a document. Geometry here uses only source coordinates.
    empty: Document,
}

impl Inspection {
    pub(crate) fn new(sheets: &[SourceSheet]) -> Self {
        Self {
            numeric: numeric_columns(sheets),
            empty: Document::empty("inspection", "Inspection"),
        }
    }

    pub(crate) fn needs_cache(
        &self,
        formula: &str,
        sheets: &[SourceSheet],
        sheet: usize,
        row: usize,
    ) -> bool {
        let mut geometry = ImportA1Geometry {
            sources: sheets,
            numeric_columns: &self.numeric,
            phase: A1Phase::Inspect { sheet, row },
            conditional_span: None,
        };
        let Ok((source, references)) =
            translate_a1_with(formula, &mut geometry, sheet, &self.empty)
        else {
            // Leave unresolved references and type-dependent translation to import.
            return false;
        };
        if references.deleted_reference {
            return false;
        }
        match parse_expression(&source) {
            Ok(expression) => matches!(
                expression,
                UnboundExpression::Add { .. } | UnboundExpression::Subtract { .. }
            ),
            Err(error) => {
                error.message.starts_with("invalid arity for ")
                    || omitted_argument(&source, error.position)
            }
        }
    }
}

/// Excel allows an empty final argument. Check the actual parser stop and
/// verify the remaining call syntax without supplying a made-up operand.
fn omitted_argument(source: &str, position: usize) -> bool {
    let Some(tail) = source.get(position..).filter(|s| s.starts_with(')')) else {
        return false;
    };
    let Some(prefix) = source[..position].trim_end().strip_suffix(',') else {
        return false;
    };
    let reduced = format!("{prefix}{tail}");
    match parse_expression(&reduced) {
        Ok(_) => true,
        Err(error) => error.message.starts_with("invalid arity for "),
    }
}

impl ImportA1Geometry<'_> {
    pub(super) fn resolve_cell(
        &self,
        sheet_index: usize,
        address: &str,
        document: &Document,
        references: &mut FormulaReferences,
    ) -> Result<String, DesignerError> {
        let sources = self.sources;
        let (column, sheet_row) = parse_a1_address(address)?;
        let layout = &sources
            .get(sheet_index)
            .ok_or_else(|| tracker_error("formula worksheet is unavailable"))?
            .layout;
        if let Some(summary) = layout
            .summary_row
            .as_ref()
            .filter(|summary| usize::try_from(summary.row).is_ok_and(|row| row == sheet_row + 1))
        {
            return column_source(
                summary_cell_aggregate(summary, column)?.suffix(),
                column,
                sheet_index,
                self.phase.metadata()?,
                document,
                references,
            );
        }
        let above = usize::try_from(layout.rows_above_header)
            .map_err(|_| tracker_error("header offset exceeds the row bound"))?;
        let row = sheet_row
            .checked_sub(above + usize::from(sources[sheet_index].has_header))
            .ok_or_else(|| tracker_error("formula cannot bind a header or title cell"))?;
        let (metadata, owner) = match self.phase {
            A1Phase::Typed { metadata, owner } => (metadata, owner),
            A1Phase::Inspect { sheet, row: origin } => {
                sources[sheet_index]
                    .rows
                    .get(row)
                    .and_then(|cells| cells.get(column))
                    .ok_or_else(|| tracker_error("formula cell outside source data"))?;
                let key = if (sheet, origin) == (sheet_index, row) && !row_is_absolute(address) {
                    String::new()
                } else {
                    format!("sheet_{}_row_{}", sheet_index + 1, row + 1)
                };
                let anchor = if address.starts_with('$') { "$" } else { "" };
                return Ok(format!("[{key}.{anchor}column_{}]", column + 1));
            }
        };
        let reference = metadata_target(metadata, sheet_index, row, column)?;
        // A row-relative reference to the owner's own row keeps Excel's
        // fill-down meaning as a same-row Tachiko reference.
        let same_row = reference.entity == owner.entity && !row_is_absolute(address);
        // The shared binder checks numeric uses after translation, when it
        // can distinguish an ISBLANK presence probe from a numeric operand.
        declared_type(document, &reference)?;
        let entity = &document.entities[&reference.entity];
        let field = &document.schemas[&entity.schema].fields[&reference.field];
        references.cells.insert(reference);
        Ok(format!(
            "[{}.{}{}]",
            if same_row { "" } else { entity.key.as_str() },
            if address.starts_with('$') { "$" } else { "" },
            field.key.as_str()
        ))
    }
}
