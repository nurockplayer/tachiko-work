use super::{
    FormulaAdmission, SourceCell, SourceSheet, SourceValue, criterion_cell, criterion_literal,
    formula_admission, lookup_call, lookup_key, numeric_column,
};
use tachiko_workspace_engine::FieldType;

pub(crate) fn data_range_argument(
    argument: &str,
    current: usize,
    sheets: &[SourceSheet],
) -> Option<(usize, usize, u32, u32)> {
    use crate::interop_document::{qualified_a1_range, stored_a1_span, vertical_a1_range};
    let (name, range) = qualified_a1_range(argument);
    let sheet = match name {
        Some(name) => sheets
            .iter()
            .position(|sheet| sheet.name.eq_ignore_ascii_case(&name))?,
        None => current,
    };
    let source = &sheets[sheet];
    let (column, first, last) = vertical_a1_range(range)?;
    if column >= source.columns.len() || last >= tachiko_workspace_engine::MAX_STORED_ROW as usize {
        return None;
    }
    if source
        .layout
        .summary_row
        .as_ref()
        .is_some_and(|row| last + 1 >= row.row as usize)
    {
        return None;
    }
    let header = source.layout.rows_above_header as usize + usize::from(source.has_header);
    let (first, last) = stored_a1_span(first, last, header)?;
    Some((sheet, column, first, last))
}

pub(crate) fn positional_range_argument(
    argument: &str,
    current: usize,
    sheets: &[SourceSheet],
) -> Option<(usize, u32, u32)> {
    let (sheet, column, first, last) = data_range_argument(argument, current, sheets)?;
    (sheet == current).then_some((column, first, last))
}

fn lookup_value_type(value: &SourceValue) -> Option<FieldType> {
    match value {
        SourceValue::Empty => None,
        SourceValue::Text { value } if value.is_empty() => None,
        SourceValue::Text { .. } => Some(FieldType::Text),
        SourceValue::Number { .. } => Some(FieldType::Number),
        SourceValue::Date { .. } => Some(FieldType::Date),
        SourceValue::Boolean { .. } => Some(FieldType::Boolean),
    }
}

/// Admit literal matching only where the source values have the same meaning.
pub(super) fn lookup_admission(
    name: &str,
    argument: &str,
    current: usize,
    sheets: &[SourceSheet],
    numeric_columns: &[Vec<bool>],
) -> FormulaAdmission {
    const REASON: &str = "lookup requires exact-match arguments, aligned data ranges in one table, numeric results, a filled key of the key column's type, and no unescaped VLOOKUP/MATCH wildcards";
    let admitted = || -> Option<()> {
        let call = lookup_call(name, argument)?;
        let (sheet, keys, first, last) = data_range_argument(&call.keys, current, sheets)?;
        let (_, result_column, _, _) =
            aligned_range(&call.results, current, sheets, (sheet, first, last))?;
        if let Some(end) = &call.range_end {
            aligned_range(end, current, sheets, (sheet, first, last))?;
        }
        let rows = &sheets[sheet].rows;
        let rows = &rows[(first as usize - 1).min(rows.len())..(last as usize).min(rows.len())];
        if !numeric_column(rows, result_column) {
            return None;
        }
        admit_key(&call, (rows, keys), current, sheets, numeric_columns)?;
        if let Some(fallback) = call.if_missing {
            if !matches!(
                formula_admission(fallback, current, sheets, numeric_columns),
                FormulaAdmission::Admitted
            ) {
                return None;
            }
        }
        Some(())
    };
    if admitted().is_some() {
        FormulaAdmission::Admitted
    } else {
        FormulaAdmission::Refused(Some(REASON))
    }
}

fn aligned_range(
    argument: &str,
    current: usize,
    sheets: &[SourceSheet],
    span: (usize, u32, u32),
) -> Option<(usize, usize, u32, u32)> {
    let (sheet, column, first, last) = data_range_argument(argument, current, sheets)?;
    ((sheet, first, last) == span).then_some((sheet, column, first, last))
}

fn admit_key(
    call: &super::LookupCall<'_>,
    (rows, keys): (&[Vec<SourceCell>], usize),
    current: usize,
    sheets: &[SourceSheet],
    numeric_columns: &[Vec<bool>],
) -> Option<()> {
    let (key, guarded, escaped) = lookup_key(call.key);
    let column_type = rows
        .iter()
        .filter_map(|row| row.get(keys))
        .find_map(|cell| lookup_value_type(&cell.value));
    if escaped && column_type != Some(FieldType::Text) {
        return None;
    }
    admit_source_key(
        call,
        (key, guarded, escaped, &column_type),
        current,
        sheets,
        numeric_columns,
    )?;
    for row in rows {
        if let Some(cell) = row.get(keys) {
            if lookup_value_type(&cell.value).is_some_and(|kind| Some(kind) != column_type)
                || call.wildcards && !escaped && has_wildcard(&cell.value)
            {
                return None;
            }
        }
    }
    Some(())
}

fn has_wildcard(value: &SourceValue) -> bool {
    matches!(value, SourceValue::Text { value } if value.contains(['*', '?', '~']))
}

fn admit_source_key(
    call: &super::LookupCall<'_>,
    (key, guarded, escaped, column_type): (&str, bool, bool, &Option<FieldType>),
    current: usize,
    sheets: &[SourceSheet],
    numeric_columns: &[Vec<bool>],
) -> Option<()> {
    let kind = if let Some((key_sheet, column, row)) = criterion_cell(key, current, sheets) {
        let source = &sheets[key_sheet];
        let above = usize::try_from(source.layout.rows_above_header).ok()?;
        let row = row.checked_sub(above + 1 + usize::from(source.has_header))?;
        let value = &source.rows.get(row)?.get(column)?.value;
        if call.wildcards && !escaped && has_wildcard(value) {
            return None;
        }
        let kind = lookup_value_type(value);
        if kind.is_none() && !guarded {
            return None;
        }
        kind.or_else(|| {
            source
                .rows
                .iter()
                .filter_map(|row| row.get(column))
                .find_map(|cell| lookup_value_type(&cell.value))
        })
        .or_else(|| guarded.then(|| column_type.clone()).flatten())
    } else {
        // A non-reference key must be a Number expression. Translation
        // and binding validate its syntax and operands at the typed boundary.
        if criterion_literal(key)
            || key.is_empty()
            || !matches!(
                formula_admission(key, current, sheets, numeric_columns),
                FormulaAdmission::Admitted
            )
        {
            return None;
        }
        Some(FieldType::Number)
    };
    (&kind == column_type).then_some(())
}
