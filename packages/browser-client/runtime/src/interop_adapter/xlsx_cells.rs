use std::{collections::BTreeMap, fmt::Write};

use tachiko_formula_engine::CellFailureCode;
use tachiko_workspace_engine::FieldType;

use super::{
    FidelityCategory, FidelityFinding, InteropError, MAIN, NativeTablesCheck, NumberFormatKind,
    OutputProfile, REL, Result, SourceCell, SourceSheet, SourceValue, SourceWorkbook, Xml,
    cell_reference, column_name, escape, escape_xstring, fail, finding, future_ooxml_formula,
    grid_visibility, keep_cached_value, lookup_call, named_call, native_tables_compatibility,
    output_style, top_level_colon, unsupported_formula_function, worksheet_path, xml_part,
};
use crate::interop_document::{qualified_a1_range, vertical_a1_range};

fn formula_format_supported(format: NumberFormatKind, date_cache: bool) -> bool {
    matches!(
        (format, date_cache),
        (NumberFormatKind::Number, _) | (NumberFormatKind::Date, true)
    )
}

pub(super) fn source_formula_format_supported(cell: &Xml, format: NumberFormatKind) -> bool {
    let date_cache = cell.attr("t") == Some("d")
        || format == NumberFormatKind::Date
            && matches!(cell.attr("t"), None | Some("n"))
            && cell.child("v").is_some_and(|value| !value.text.is_empty())
            && cell
                .child("f")
                .is_some_and(|formula| named_call(&formula.text, "DATE").is_some());
    formula_format_supported(format, date_cache)
}

/// Inspect the formula element and report whether it used the mapped array metadata.
pub(super) fn inspect_formula(
    cell: &Xml,
    source: &mut SourceCell,
    location: &str,
    ledger: &mut Vec<FidelityFinding>,
    lookup_metadata: bool,
) -> bool {
    let formula = cell.child("f").expect("cell contains a formula");
    let scalar_lookup = lookup_metadata && scalar_xlookup(cell, formula).is_some();
    if formula.text.is_empty() || !scalar_lookup && formula.attr("t").is_some_and(|t| t != "normal")
    {
        ledger.push(finding(
            FidelityCategory::UnsupportedSafeDisabled,
            "shared_array_dynamic_formula",
            location,
            "Shared, empty, array or dynamic formula is safe-disabled; cached value is not semantic truth",
            true,
        ));
        source.value = SourceValue::Empty;
        return false;
    }
    if formula.text.eq_ignore_ascii_case("TRUE()") || formula.text.eq_ignore_ascii_case("FALSE()") {
        source.value = SourceValue::Boolean {
            value: formula.text.eq_ignore_ascii_case("TRUE()"),
        };
        source.formula = None;
        ledger.push(finding(
            FidelityCategory::Converted,
            "boolean_constant_formula",
            location,
            "TRUE()/FALSE() converted to Boolean",
            false,
        ));
    } else if formula.text.contains('[')
        || formula
            .text
            .as_bytes()
            .windows(4)
            .any(|part| part.eq_ignore_ascii_case(b"DDE("))
    {
        ledger.push(finding(
            FidelityCategory::UnsupportedSafeDisabled,
            "external_or_dde_formula",
            location,
            "External/DDE formula is not executed",
            true,
        ));
        source.value = SourceValue::Empty;
    } else if unsupported_formula_function(source.formula.as_deref().unwrap_or(&formula.text), true)
    {
        keep_cached_value(
            &mut source.value,
            &mut source.formula,
            location,
            ledger,
            None,
        );
    }
    scalar_lookup
}

/// A single referenced key and vertical return range cannot spill.
fn scalar_xlookup(cell: &Xml, formula: &Xml) -> Option<()> {
    if cell.attr("cm") != Some("1")
        || formula.attr("t") != Some("array")
        || formula.attr("ref") != cell.attr("r")
        || formula.attrs.len() != 2
    {
        return None;
    }
    let argument = named_call(&formula.text, "_xlfn.XLOOKUP")?;
    let lookup = lookup_call("XLOOKUP", argument)?;
    if lookup.if_missing.is_some_and(|fallback| {
        fallback.is_empty()
            || fallback.starts_with('{')
            || fallback.ends_with('#')
            || top_level_colon(fallback)
            || unsupported_formula_function(fallback, true)
    }) {
        return None;
    }
    cell_reference(qualified_a1_range(lookup.key).1)?;
    vertical_a1_range(qualified_a1_range(&lookup.keys).1)?;
    vertical_a1_range(qualified_a1_range(&lookup.results).1)?;
    Some(())
}

pub(super) fn export_formula_format_supported(cell: &SourceCell, format: NumberFormatKind) -> bool {
    formula_format_supported(format, matches!(cell.value, SourceValue::Date { .. }))
}

pub(super) fn validate_column_formats(sheet: &SourceSheet) -> Result<()> {
    for (index, column) in sheet.columns.iter().enumerate() {
        let Some(format) = &column.number_format else {
            continue;
        };
        format
            .validate_for(&FieldType::Number)
            .map_err(|error| InteropError::Invalid(error.to_string()))?;
        if sheet.rows.iter().any(|row| {
            row.get(index).is_none_or(|cell| {
                !matches!(cell.value, SourceValue::Empty | SourceValue::Number { .. })
            })
        }) {
            return fail("Column number format requires Number values");
        }
    }
    Ok(())
}

/// Cached XLSX errors by zero-based row and column, including the header.
pub(crate) type CachedErrors = BTreeMap<(usize, usize), CellFailureCode>;

pub(crate) struct XlsxProjection<'a> {
    pub(super) workbook: &'a SourceWorkbook,
    pub(super) errors: &'a [CachedErrors],
}

impl<'a> From<&'a SourceWorkbook> for XlsxProjection<'a> {
    fn from(workbook: &'a SourceWorkbook) -> Self {
        Self {
            workbook,
            errors: &[],
        }
    }
}

impl<'a> From<(&'a SourceWorkbook, &'a [CachedErrors])> for XlsxProjection<'a> {
    fn from((workbook, errors): (&'a SourceWorkbook, &'a [CachedErrors])) -> Self {
        Self { workbook, errors }
    }
}

pub(super) fn content(
    cell: &SourceCell,
    profile: OutputProfile,
    header: Option<usize>,
    error: Option<CellFailureCode>,
) -> (&'static str, String) {
    let formula = cell
        .formula
        .as_ref()
        .map(|text| {
            format!(
                "<f>{}</f>",
                escape(&future_ooxml_formula(text.trim_start_matches('='), true))
            )
        })
        .unwrap_or_default();
    if let Some(column) = header {
        return ("s", format!("<v>{column}</v>"));
    }
    if let Some(error) = error {
        return ("e", format!("{formula}<v>{}</v>", error.display()));
    }
    scalar(cell, profile, formula)
}

fn scalar(cell: &SourceCell, profile: OutputProfile, formula: String) -> (&'static str, String) {
    match &cell.value {
        SourceValue::Empty => ("n", formula),
        SourceValue::Text { value } if cell.formula.is_some() => {
            ("str", format!("{formula}<v>{}</v>", escape_xstring(value)))
        }
        SourceValue::Text { value } => (
            "inlineStr",
            format!(
                "{formula}<is><t xml:space=\"preserve\">{}</t></is>",
                escape_xstring(value)
            ),
        ),
        SourceValue::Number { value }
            if profile == OutputProfile::NativeTables && *value == 0.0 =>
        {
            ("n", format!("{formula}<v>0</v>"))
        }
        SourceValue::Number { value } => ("n", format!("{formula}<v>{value}</v>")),
        SourceValue::Boolean { value } => ("b", format!("{formula}<v>{}</v>", u8::from(*value))),
        SourceValue::Date { value } => ("d", format!("{formula}<v>{}</v>", escape(value))),
    }
}

pub(super) fn write_sheet_rows(
    xml: &mut String,
    sheet: &SourceSheet,
    profile: OutputProfile,
    style_keys: &[String],
    errors: Option<&CachedErrors>,
) -> Result<()> {
    let offset = sheet.layout.rows_above_header as usize;
    let footer = (!sheet.layout.export_footer.is_empty()).then_some(&sheet.layout.export_footer);
    if offset + sheet.rows.len() + usize::from(sheet.has_header) + usize::from(footer.is_some())
        > 1_048_576
    {
        return fail("XLSX rows exceed the worksheet boundary");
    }
    xml.push_str("<sheetData>");
    if let Some(title) = &sheet.layout.title {
        let text = escape_xstring(&title.text);
        let row = title.row;
        if row == 0 || row as usize > offset {
            return fail("XLSX title row is outside the leading rows");
        }
        write!(xml, "<row r=\"{row}\"><c r=\"A{row}\" s=\"0\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{text}</t></is></c></row>")
            .expect("worksheet XML sink is infallible");
    }
    let header = sheet
        .columns
        .iter()
        .map(|c| SourceCell {
            value: SourceValue::Text {
                value: c.name.clone(),
            },
            ..SourceCell::default()
        })
        .collect::<Vec<_>>();
    let rows = sheet
        .has_header
        .then_some(&header)
        .into_iter()
        .chain(&sheet.rows)
        .chain(footer);
    for (index, row) in rows.enumerate() {
        let number = index + 1 + offset;
        let hidden = index
            .checked_sub(usize::from(sheet.has_header))
            .is_some_and(|row| sheet.layout.hidden_rows.contains(&row));
        write!(
            xml,
            "<row r=\"{number}\"{}>",
            grid_visibility::hidden_xml(hidden)
        )
        .expect("worksheet XML sink is infallible");
        write_sheet_cells(
            xml,
            row,
            (index, number),
            (sheet, profile, style_keys),
            errors,
        )?;
        xml.push_str("</row>");
    }
    xml.push_str("</sheetData>");
    Ok(())
}

fn write_sheet_cells(
    xml: &mut String,
    row: &[SourceCell],
    (index, number): (usize, usize),
    (sheet, profile, style_keys): (&SourceSheet, OutputProfile, &[String]),
    errors: Option<&CachedErrors>,
) -> Result<()> {
    for (column, cell) in row.iter().enumerate() {
        let address = format!("{}{number}", column_name(column));
        let key = serde_json::to_string(&output_style(
            cell,
            sheet
                .columns
                .get(column)
                .and_then(|column| column.number_format.as_ref()),
        ))
        .map_err(|error| InteropError::Invalid(error.to_string()))?;
        let style = style_keys
            .iter()
            .position(|candidate| candidate == &key)
            .unwrap_or(0);
        let error = errors
            .and_then(|sheet| sheet.get(&(index, column)))
            .copied();
        let (kind, body) = content(cell, profile, None, error);
        write!(
            xml,
            "<c r=\"{address}\" s=\"{style}\" t=\"{kind}\">{body}</c>"
        )
        .expect("worksheet XML sink is infallible");
    }
    Ok(())
}

pub(crate) fn source_sheet_paths(
    parts: &BTreeMap<String, Vec<u8>>,
    working: bool,
) -> Result<Vec<String>> {
    let workbook = xml_part(parts, "xl/workbook.xml", "workbook", MAIN, working)?;
    let relationships = xml_part(
        parts,
        "xl/_rels/workbook.xml.rels",
        "Relationships",
        REL,
        working,
    )?;
    let rels = relationships
        .kids("Relationship")
        .map(|relationship| {
            (
                relationship
                    .attr("Id")
                    .expect("admitted relationship")
                    .to_owned(),
                relationship,
            )
        })
        .collect();
    workbook
        .child("sheets")
        .expect("admitted workbook")
        .kids("sheet")
        .map(|sheet| worksheet_path(sheet, &rels))
        .collect()
}

pub(crate) fn overwrite_scalar(
    value: SourceValue,
    location: &str,
) -> std::result::Result<(&'static str, String), FidelityFinding> {
    let checked = native_tables_compatibility(NativeTablesCheck::Cell(&value), location)?;
    if checked.precision_loss {
        return Err(finding(
            FidelityCategory::LossyOnExport,
            "native_tables_xlsx_precision_loss",
            location,
            "Excel may round this Number to 15 significant decimal digits.",
            true,
        ));
    }
    let cell = SourceCell {
        value,
        ..SourceCell::default()
    };
    Ok(content(&cell, OutputProfile::Shared, None, None))
}

pub(crate) fn nonplain_shared_strings(bytes: &[u8], working: bool) -> Result<Vec<bool>> {
    let strings = super::parse_xml_profile(bytes, working, Some("xl/sharedStrings.xml"))?;
    Ok(strings
        .kids("si")
        .map(|item| item.children.len() != 1 || item.child("t").is_none())
        .collect())
}
