use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

use tachiko_formula_engine::{CellFailureCode, UnboundExpression, parse_expression};
use tachiko_workspace_engine::FieldType;

use super::{
    CellStyle, FidelityCategory, FidelityFinding, InteropError, MAIN, NativeTablesCheck,
    NumberFormatKind, OutputProfile, REL, Result, SourceCell, SourceSheet, SourceValue,
    SourceWorkbook, Xml, cell_reference, checked_number_format, column_name, criterion_cell,
    escape, escape_xstring, fail, finding, future_ooxml_formula, grid_visibility,
    is_general_format, keep_cached_value, lookup_call, named_call, native_tables_compatibility,
    output_style, same_plain_tree, top_level_colon, unsupported_formula_function, worksheet_path,
    xml_part,
};
use crate::interop_document::{
    formula_string_length, qualified_a1_range, quoted_sheet_name, vertical_a1_range,
};

fn external_or_dde(formula: &str) -> bool {
    formula
        .as_bytes()
        .windows(4)
        .any(|part| part.eq_ignore_ascii_case(b"DDE("))
        || (formula.contains('[') && !local_table_sum(formula) && external_reference(formula))
}

/// Only text literals can hide a bracket. A quoted sheet name can contain a
/// double quote, so consume it as one reference and check the path itself.
fn external_reference(mut formula: &str) -> bool {
    while let Some(index) = formula.find(['[', '\'', '"']) {
        formula = &formula[index..];
        let mut cursor = 0;
        match formula.as_bytes()[0] {
            b'"' => {
                let Some(length) = formula_string_length(formula) else {
                    return true;
                };
                cursor = length;
            }
            b'\'' => {
                if !quoted_sheet_name(formula, &mut cursor).is_ok_and(|name| !name.contains('[')) {
                    return true;
                }
            }
            _ => return true,
        }
        formula = &formula[cursor..];
    }
    false
}

/// Only live formulas need function-name normalization. Keep the source
/// spelling through defined-name validation for operator disclosures.
pub(super) fn import_formula(raw: &str) -> String {
    if unsupported_operator(raw, true) {
        raw.to_owned()
    } else {
        future_ooxml_formula(raw, false)
    }
}

pub(super) struct FormulaInspection {
    lookup_metadata: bool,
    pub(super) serial_dates: Vec<(usize, usize, usize)>,
}

impl FormulaInspection {
    pub(super) fn new(lookup_metadata: bool) -> Self {
        Self {
            lookup_metadata,
            serial_dates: Vec::new(),
        }
    }

    pub(super) fn inspect(
        &mut self,
        cell: &Xml,
        source: &mut SourceCell,
        (location, sheet, row, column): (&str, usize, usize, usize),
        ledger: &mut Vec<FidelityFinding>,
    ) -> bool {
        let used = inspect_formula(cell, source, location, ledger, self.lookup_metadata);
        if source.formula.is_some() && calculated_date_value(cell, source) {
            self.serial_dates.push((sheet, row, column));
        }
        used
    }
}

/// Defer serial dates until sheet bounds, headers and defined names are known.
pub(super) fn keep_serial_dates(
    sheets: &mut [SourceSheet],
    ledger: &mut Vec<FidelityFinding>,
    dates: Vec<(usize, usize, usize)>,
) {
    for (index, row, column) in dates {
        let sheet = &sheets[index];
        let Some(data_row) = data_row(sheet, row) else {
            continue;
        };
        let Some(formula) = sheet.rows[data_row][column].formula.as_deref() else {
            continue;
        };
        if date_needs_cache(formula, index, sheets) {
            let location = format!("{}!{}{}", sheet.name, column_name(column), row + 1);
            let cell = &mut sheets[index].rows[data_row][column];
            keep_cached_value(&mut cell.value, &mut cell.formula, &location, ledger, None);
        }
    }
}

fn data_row(sheet: &SourceSheet, row: usize) -> Option<usize> {
    row.checked_sub(sheet.layout.rows_above_header as usize + usize::from(sheet.has_header))
        .filter(|&index| index < sheet.rows.len())
}

/// Use the engine's AST for grouping, signs and function signatures. Only
/// unsupported arity is a cache decision on parse failure. Other errors,
/// including parser limits, remain with the authoritative import path.
fn date_needs_cache(formula: &str, current: usize, sheets: &[SourceSheet]) -> bool {
    let Some(source) = date_syntax(formula, current, sheets) else {
        return false;
    };
    match parse_expression(&source) {
        Ok(expression) => !matches!(expression, UnboundExpression::DateConstructor(_)),
        Err(error) => error.message.starts_with("invalid arity for "),
    }
}

/// Reuse the name resolver's tokens. Give the parser a scalar reference for
/// each existing A1 cell, leaving actual identities and types to binding.
fn date_syntax(mut formula: &str, current: usize, sheets: &[SourceSheet]) -> Option<String> {
    if formula.len() > crate::MAX_PROFILE_STRING_BYTES {
        return None;
    }
    let mut source = String::with_capacity(formula.len());
    while !formula.is_empty() {
        let (token, rest) = formula.split_at(super::xlsx_defined_names::token_length(formula));
        if let Some((index, column, row)) = criterion_cell(token, current, sheets) {
            let sheet = &sheets[index];
            let row = data_row(sheet, row.checked_sub(1)?)?;
            sheet.rows[row].get(column)?;
            source.push_str("[.cell]");
        } else {
            source.push_str(token);
        }
        formula = rest;
    }
    Some(source)
}

/// Keeps Excel's value for formulas whose operators the grammar cannot read.
/// Runs after defined names resolve, which report their own percent refusals.
pub(super) fn keep_unsupported_operators(
    sheets: &mut [SourceSheet],
    ledger: &mut Vec<FidelityFinding>,
) {
    for sheet in sheets {
        let first_row = sheet.layout.rows_above_header as usize + usize::from(sheet.has_header) + 1;
        for (row, cells) in sheet.rows.iter_mut().enumerate() {
            let unsupported = cells.iter_mut().enumerate().filter(|(_, cell)| {
                cell.formula
                    .as_deref()
                    .is_some_and(|formula| unsupported_operator(formula, true))
            });
            for (column, cell) in unsupported {
                let location = format!("{}!{}{}", sheet.name, column_name(column), first_row + row);
                keep_cached_value(&mut cell.value, &mut cell.formula, &location, ledger, None);
            }
        }
    }
}

/// Whether the formula uses `&`, `^` or a percent sign the grammar cannot read.
/// Quoted text and sheet names are skipped.
pub(super) fn unsupported_operator(source: &str, check_percent: bool) -> bool {
    let mut quoted = None;
    source.char_indices().any(|(index, character)| {
        if let Some(open) = quoted {
            quoted = (character != open).then_some(open);
            return false;
        }
        match character {
            '\'' | '"' => quoted = Some(character),
            '&' | '^' => return true,
            '%' if check_percent => return !ends_with_number(&source[..index]),
            _ => {}
        }
        false
    })
}

/// `5%` is a literal the grammar reads; `A2%` and `(A2)%` are not.
fn ends_with_number(source: &str) -> bool {
    let operand = source
        .rsplit(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.' | '$')))
        .next()
        .unwrap_or_default();
    operand.starts_with(|c: char| c == '.' || c.is_ascii_digit())
}

/// Whether Excel calculated a value for a date-formatted cell. Tachiko does not
/// calculate dates, so the value is kept.
fn calculated_date(cell: &Xml, format: NumberFormatKind) -> bool {
    format == NumberFormatKind::Date
        && cell.attr("t") != Some("d")
        && cell.child("v").is_some_and(|value| !value.text.is_empty())
}

fn calculated_date_value(cell: &Xml, source: &SourceCell) -> bool {
    !matches!(source.value, SourceValue::Empty)
        && checked_number_format(&source.style).is_ok_and(|format| calculated_date(cell, format))
}

// A simple local table column can be retained as a cache without executing the formula.
fn local_table_sum(formula: &str) -> bool {
    let Some((function, argument)) = formula.split_once('(') else {
        return false;
    };
    let Some((table, column)) = argument.strip_suffix("])").and_then(|s| s.split_once('[')) else {
        return false;
    };
    function.eq_ignore_ascii_case("SUM")
        && table.starts_with(|ch: char| ch.is_ascii_alphabetic() || ch == '_')
        && table
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'_' | b'.'))
        && !column.is_empty()
        && !column.contains(['[', ']', '@', '#', '\''])
}

fn formula_format_supported(format: NumberFormatKind, date_cache: bool) -> bool {
    matches!(
        (format, date_cache),
        (NumberFormatKind::Number, _) | (NumberFormatKind::Date, true)
    )
}

pub(super) fn source_formula_format_supported(cell: &Xml, format: NumberFormatKind) -> bool {
    let date_cache = cell.attr("t") == Some("d") || calculated_date(cell, format);
    formula_format_supported(format, date_cache)
}

/// Inspect the formula element and report whether it used the mapped array metadata.
fn inspect_formula(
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
    } else if external_or_dde(&formula.text) {
        ledger.push(finding(
            FidelityCategory::UnsupportedSafeDisabled,
            "external_or_dde_formula",
            location,
            "External/DDE formula is not executed",
            true,
        ));
        source.value = SourceValue::Empty;
    } else if local_table_sum(&formula.text)
        || unsupported_formula_function(source.formula.as_deref().unwrap_or(&formula.text), true)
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

pub(crate) const DEFAULT_STYLE_INDEX: usize = 0;

pub(crate) fn output_styles(workbook: &SourceWorkbook, profile: OutputProfile) -> Vec<CellStyle> {
    let mut styles = vec![CellStyle::default()];
    let rows = workbook
        .sheets
        .iter()
        .filter(|_| profile != OutputProfile::TextCapacity)
        .flat_map(|sheet| sheet.rows.iter().map(move |row| (sheet, row)));
    for (sheet, row) in rows {
        for (column, cell) in row.iter().enumerate() {
            let style = output_style(sheet, column, cell);
            if !styles.contains(&style) {
                styles.push(style);
            }
        }
    }
    styles
}

pub(crate) fn resolved_style_index(
    style: &CellStyle,
    (styles, default_style): (&[CellStyle], usize),
) -> usize {
    styles
        .iter()
        .position(|candidate| candidate == style)
        .unwrap_or(default_style)
}

pub(super) fn write_sheet_rows(
    xml: &mut String,
    sheet: &SourceSheet,
    profile: OutputProfile,
    (styles, default_style): (&[CellStyle], usize),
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
        write!(xml, "<row r=\"{row}\"><c r=\"A{row}\" s=\"{default_style}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{text}</t></is></c></row>")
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
            (sheet, profile, (styles, default_style)),
            errors,
        );
        xml.push_str("</row>");
    }
    xml.push_str("</sheetData>");
    Ok(())
}

pub(crate) fn added_worksheet_xml(
    sheet: &SourceSheet,
    profile: OutputProfile,
    errors: &CachedErrors,
    general_style: usize,
) -> Result<Vec<u8>> {
    let mut xml = format!("<worksheet xmlns=\"{MAIN}\">");
    grid_visibility::write_grid_columns(sheet, &mut xml)?;
    write_sheet_rows(&mut xml, sheet, profile, (&[], general_style), Some(errors))?;
    xml.push_str("</worksheet>");
    Ok(xml.into_bytes())
}

fn write_sheet_cells(
    xml: &mut String,
    row: &[SourceCell],
    (index, number): (usize, usize),
    (sheet, profile, styles): (&SourceSheet, OutputProfile, (&[CellStyle], usize)),
    errors: Option<&CachedErrors>,
) {
    for (column, cell) in row.iter().enumerate() {
        let address = format!("{}{number}", column_name(column));
        let style = resolved_style_index(&output_style(sheet, column, cell), styles);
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
}

/// Font, fill and border IDs of the workbook's Normal cell style.
pub(crate) type NormalStyleIds = [u32; 3];

const STYLE_ID_ATTRS: [&str; 3] = ["fontId", "fillId", "borderId"];

/// The cell format for cells of an added worksheet, and the Normal style IDs when that
/// format must first be appended to `cellXfs`.
pub(crate) fn added_worksheet_style(
    parts: &BTreeMap<String, Vec<u8>>,
    working: bool,
) -> Result<(usize, Option<NormalStyleIds>)> {
    if !parts.contains_key("xl/styles.xml") {
        return Ok((0, None));
    }
    let styles = xml_part(parts, "xl/styles.xml", "styleSheet", MAIN, working)?;
    let Some(table) = styles.child("cellXfs") else {
        return Ok((0, None));
    };
    let normal = normal_style_ids(&styles);
    let normal_components = matching_normal_components(&styles, normal);
    let formats: BTreeMap<_, _> = styles
        .child("numFmts")
        .into_iter()
        .flat_map(|formats| formats.kids("numFmt"))
        .filter_map(|fmt| {
            Some((
                fmt.attr("numFmtId")?.parse::<u32>().ok()?,
                fmt.attr("formatCode")?,
            ))
        })
        .collect();
    let general = |id: u32| {
        formats
            .get(&id)
            .map_or(id == 0, |code| is_general_format(code))
    };
    let xf_is_general = |xf: &Xml| {
        xf.attr("numFmtId")
            .unwrap_or("0")
            .parse()
            .is_ok_and(general)
    };
    if let Some(index) = table
        .kids("xf")
        .position(|xf| xf_is_general(xf) && xf_has_normal_formatting(xf, &normal_components))
    {
        return Ok((index, None));
    }
    let count = table.kids("xf").count();
    if count == 0 {
        return Ok((0, None));
    }
    if count + custom_named_style_count(&styles) >= 65_430 {
        return fail("The original XLSX has reached Excel's cell format limit.");
    }
    if table.children.len() != count
        || styles.kids("cellXfs").count() != 1
        || table
            .attr("count")
            .is_some_and(|value| value.parse() != Ok(count))
        || !general(0)
    {
        return fail("The original XLSX style table cannot be extended safely.");
    }
    Ok((count, Some(normal)))
}

fn style_ids(xf: Option<&Xml>) -> NormalStyleIds {
    STYLE_ID_ATTRS.map(|name| {
        xf.and_then(|xf| xf.attr(name))
            .and_then(|id| id.parse().ok())
            .unwrap_or(0)
    })
}

fn normal_style_ids(styles: &Xml) -> NormalStyleIds {
    let normal_index = styles
        .child("cellStyles")
        .and_then(|named| {
            named.kids("cellStyle").find(|style| {
                style
                    .attr("builtinId")
                    .is_some_and(|id| id.parse::<u32>() == Ok(0))
            })
        })
        .and_then(|style| style.attr("xfId")?.parse::<usize>().ok());
    let normal = styles.child("cellStyleXfs").and_then(|xfs| {
        normal_index
            .and_then(|index| xfs.kids("xf").nth(index))
            .or_else(|| xfs.kids("xf").next())
    });
    let mut ids = style_ids(normal);
    if let Some(xf) = normal {
        // In cellStyleXfs, omitted apply flags default to true.
        for (id, flag) in ids
            .iter_mut()
            .zip(["applyFont", "applyFill", "applyBorder"])
        {
            if matches!(xf.attr(flag).map(str::trim), Some("0" | "false")) {
                *id = 0;
            }
        }
    }
    ids
}

fn matching_normal_components(styles: &Xml, normal: NormalStyleIds) -> [BTreeSet<usize>; 3] {
    let components = [("fonts", "font"), ("fills", "fill"), ("borders", "border")];
    std::array::from_fn(|index| {
        let (table, element) = components[index];
        let table = styles.child(table);
        let id = normal[index] as usize;
        let expected = table.and_then(|table| table.kids(element).nth(id));
        // The writer can emit the same component at more than one index.
        table
            .into_iter()
            .flat_map(|table| table.kids(element))
            .enumerate()
            .filter_map(|(index, entry)| {
                expected
                    .is_some_and(|expected| same_plain_tree(entry, expected, &[MAIN]))
                    .then_some(index)
            })
            .chain([id])
            .collect()
    })
}

fn xf_has_normal_formatting(xf: &Xml, normal: &[BTreeSet<usize>; 3]) -> bool {
    style_ids(Some(xf))
        .into_iter()
        .zip(normal)
        .all(|(id, matches)| matches.contains(&(id as usize)))
        && xf.kids("alignment").all(is_default_alignment)
        && xf.child("protection").is_none()
}

fn is_default_alignment(alignment: &Xml) -> bool {
    alignment.children.is_empty()
        && alignment.text.trim().is_empty()
        && alignment.attrs.iter().all(|(key, value)| {
            let value = value.trim();
            match key.as_ref() {
                "horizontal" => value == "general",
                "vertical" => value == "bottom",
                "wrapText" | "shrinkToFit" | "justifyLastLine" => matches!(value, "0" | "false"),
                "textRotation" | "indent" | "relativeIndent" | "readingOrder" => value == "0",
                _ => false,
            }
        })
}

fn custom_named_style_count(styles: &Xml) -> usize {
    let builtins: BTreeSet<usize> = styles
        .child("cellStyles")
        .into_iter()
        .flat_map(|styles| styles.kids("cellStyle"))
        .filter(|style| style.attr("builtinId").is_some())
        .filter_map(|style| style.attr("xfId")?.parse().ok())
        .collect();
    styles
        .child("cellStyleXfs")
        .into_iter()
        .flat_map(|styles| styles.kids("xf"))
        .enumerate()
        .filter(|(index, _)| !builtins.contains(index))
        .count()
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
