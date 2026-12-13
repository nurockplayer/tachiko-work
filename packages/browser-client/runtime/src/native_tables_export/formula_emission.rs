use tachiko_workspace_engine::{Document, FieldRef, Value};

use crate::interop_adapter::{FidelityCategory, FidelityFinding, SourceSheet};

use super::formula_fidelity::export_formula;
use super::{FormulaAddressMap, SheetFormulaSource, finding};

pub(super) fn write_sheet_formulas(
    document: &Document,
    SheetFormulaSource { spec, formulas }: SheetFormulaSource<'_>,
    sheet: &mut SourceSheet,
    addresses: &FormulaAddressMap,
    ledger: &mut Vec<FidelityFinding>,
) {
    let mut written = false;
    for (i, entity) in spec.entities.iter().enumerate() {
        for (j, column) in spec.columns.iter().enumerate() {
            let Some(Value::Formula(expression)) = document.entities[entity].fields.get(&column.id)
            else {
                continue;
            };
            let target = FieldRef::new(entity.clone(), column.id.clone());
            let location = format!(
                "collection {}/field {}/row {entity}",
                spec.summary.id, column.id
            );
            let reason = match export_formula(
                expression,
                &target,
                document,
                (&addresses.cells, &addresses.columns),
                (&location, formulas.live_lookups.contains(&(i, j))),
            ) {
                Ok(text) => {
                    sheet.rows[i][j].formula = Some(text);
                    written = true;
                    continue;
                }
                Err(reason) => reason,
            };
            ledger.push(finding(FidelityCategory::LossyOnExport, "native_tables_formula_value_only", &location,
                format!("Formula cell exports its current computed value only and will not recalculate in Excel: {reason}. Retain the Tachiko source to keep the formula.")));
        }
    }
    if written {
        ledger.push(finding(FidelityCategory::Converted, "native_tables_formulas_written", &spec.summary.id,
            "Formula cells export as Excel formulas over the exported cells, with their current computed value kept as the cached value.".into()));
    }
}
