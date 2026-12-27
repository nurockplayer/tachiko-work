use std::collections::BTreeMap;

use crate::interop_document::quoted_sheet_name;

use super::{
    FidelityCategory, FidelityFinding, SourceCell, SourceSheet, SourceValue, Xml, column_name,
    coordinate, finding, is_decimal, refuse_foreign_aggregates,
    xlsx_cells::{keep_serial_dates, keep_unsupported_operators, unsupported_operator},
};

type NameKey = (Option<usize>, String);

struct DefinedName {
    spelling: String,
    reference: Option<String>,
    used: bool,
}

pub(super) struct DefinedNames {
    definitions: BTreeMap<NameKey, DefinedName>,
    sheet_scopes: BTreeMap<String, usize>,
}

impl DefinedNames {
    pub(super) fn read(workbook: Xml<'_>) -> Self {
        let ns = workbook.ns;
        Self {
            definitions: workbook
                .children
                .into_iter()
                .filter(|node| node.ns == ns && node.name.as_str() == "definedNames")
                .flat_map(|node| node.children)
                .filter(|node| node.ns == ns && node.name.as_str() == "definedName")
                .filter_map(definition)
                .collect(),
            sheet_scopes: BTreeMap::new(),
        }
    }

    pub(super) fn finish_formulas(
        mut self,
        sheets: &mut [SourceSheet],
        ledger: &mut Vec<FidelityFinding>,
        serial_dates: Vec<super::xlsx_cells::SerialDate>,
    ) {
        if !self.definitions.is_empty() {
            self.sheet_scopes = sheets
                .iter()
                .enumerate()
                .map(|(index, sheet)| (sheet.name.to_ascii_lowercase(), index))
                .collect();
            for name in self.definitions.values_mut() {
                name.reference = name
                    .reference
                    .as_deref()
                    .and_then(|target| static_reference(target, sheets));
            }
            for (index, sheet) in sheets.iter_mut().enumerate() {
                resolve_sheet(sheet, index, &mut self, ledger);
            }
            ledger.extend(self.definitions.into_values().filter(|name| !name.used).map(|name| {
                finding(
                    FidelityCategory::UnsupportedSafeDisabled,
                    "defined_names",
                    &format!("xl/workbook.xml/definedNames/{}", name.spelling),
                    "Defined name is unused by imported data formulas. The original XLSX retains it.",
                    false,
                )
            }));
        }
        keep_unsupported_operators(sheets, ledger);
        keep_serial_dates(sheets, ledger, serial_dates);
        refuse_foreign_aggregates(sheets, ledger);
    }

    fn lookup(&mut self, token: &str, sheet: usize) -> Option<&mut DefinedName> {
        if let Some((qualifier, name)) = qualified_reference(token) {
            let scope = self.sheet_scopes.get(&qualifier.to_ascii_lowercase())?;
            return self
                .definitions
                .get_mut(&(Some(*scope), name.to_lowercase()));
        }
        let local = (Some(sheet), token.to_lowercase());
        if self.definitions.contains_key(&local) {
            self.definitions.get_mut(&local)
        } else {
            self.definitions.get_mut(&(None, local.1))
        }
    }
}

fn definition(node: Xml<'_>) -> Option<(NameKey, DefinedName)> {
    let spelling = node.attr("name")?.to_owned();
    let first = spelling.chars().next()?;
    if !(first.is_alphabetic() || "_\\".contains(first))
        || !spelling.chars().all(defined_name_character)
        || coordinate(&spelling).is_ok()
    {
        return None;
    }
    let scope = node.attr("localSheetId").map(str::parse).transpose().ok()?;
    let key = (scope, spelling.to_lowercase());
    let reference = node.children.is_empty().then(|| node.text.into_owned());
    Some((
        key,
        DefinedName {
            spelling,
            reference,
            used: false,
        },
    ))
}

fn static_reference(target: &str, sheets: &[SourceSheet]) -> Option<String> {
    let target = target.trim();
    let target = target.strip_prefix('=').unwrap_or(target);
    let (name, address) = qualified_reference(target)?;
    let sheet = sheets
        .iter()
        .find(|sheet| sheet.name.eq_ignore_ascii_case(&name))?;
    let (first, last) = address.split_once(':').unwrap_or((address, address));
    let start = absolute_cell(first)?;
    let end = absolute_cell(last)?;
    if !contains_reference(sheet, start, end) {
        return None;
    }
    Some(format!("'{}'!{address}", sheet.name.replace('\'', "''")))
}

fn qualified_reference(source: &str) -> Option<(String, &str)> {
    if source.starts_with('\'') {
        let mut cursor = 0;
        return Some((
            quoted_sheet_name(source, &mut cursor).ok()?,
            &source[cursor..],
        ));
    }
    let (name, address) = source.split_once('!')?;
    Some((name.to_owned(), address))
}

fn contains_reference(
    sheet: &SourceSheet,
    (top, left): (usize, usize),
    (bottom, right): (usize, usize),
) -> bool {
    let first_data = sheet.layout.rows_above_header as usize + usize::from(sheet.has_header);
    let data_rows = top >= first_data && top <= bottom && bottom - first_data < sheet.rows.len();
    let data_columns = left <= right && right < sheet.columns.len();
    (data_rows && data_columns)
        || ((top, left) == (bottom, right) && has_summary_cell(sheet, top, left))
}

fn has_summary_cell(sheet: &SourceSheet, row: usize, column: usize) -> bool {
    sheet.layout.summary_row.as_ref().is_some_and(|summary| {
        summary.row as usize == row + 1
            && summary
                .cells
                .iter()
                .any(|cell| cell.column as usize == column)
    })
}

fn absolute_cell(address: &str) -> Option<(usize, usize)> {
    let (column, row) = address.strip_prefix('$')?.split_once('$')?;
    if !column.bytes().all(|byte| byte.is_ascii_alphabetic()) || !is_decimal(row) {
        return None;
    }
    coordinate(&format!("{column}{row}")).ok()
}

fn resolve_sheet(
    sheet: &mut SourceSheet,
    index: usize,
    names: &mut DefinedNames,
    ledger: &mut Vec<FidelityFinding>,
) {
    let first_row = sheet.layout.rows_above_header as usize + usize::from(sheet.has_header) + 1;
    for (row, cells) in sheet.rows.iter_mut().enumerate() {
        for (column, cell) in cells.iter_mut().enumerate() {
            ledger.extend(resolve_cell(cell, index, names, || {
                format!("{}!{}{}", sheet.name, column_name(column), first_row + row)
            }));
        }
    }
}

fn resolve_cell(
    cell: &mut SourceCell,
    sheet: usize,
    names: &mut DefinedNames,
    location: impl FnOnce() -> String,
) -> Option<FidelityFinding> {
    let source = cell.formula.as_deref()?;
    let resolved = resolve_formula(source, sheet, names);
    // Keep the original expression for cache admission even if a name failed.
    // Percent refusals on names retain their own finding.
    if unsupported_operator(source, resolved.is_ok()) {
        return None;
    }
    match resolved {
        Ok(formula) => {
            cell.formula = Some(formula);
            None
        }
        Err(name) => {
            let retained = if matches!(cell.value, SourceValue::Empty) {
                "Excel supplied no cached value, so the cell is blank."
            } else {
                "Kept Excel's cached value without recalculation."
            };
            let message =
                format!("={source} uses the unrepresentable defined name {name}. {retained}");
            cell.formula = None;
            Some(finding(
                FidelityCategory::LossyOnExport,
                "defined_name_unrepresentable",
                &location(),
                &message,
                false,
            ))
        }
    }
}

fn resolve_formula<'a>(
    mut source: &'a str,
    sheet: usize,
    names: &mut DefinedNames,
) -> Result<String, &'a str> {
    let mut output = String::with_capacity(source.len());
    let mut context = RangeContext::default();
    while !source.is_empty() {
        let (token, rest) = source.split_at(token_length(source));
        if let Some(name) = names
            .lookup(token, sheet)
            .filter(|_| !rest.trim_start().starts_with('('))
        {
            name.used = true;
            let mut reference = name.reference.as_deref().ok_or(token)?;
            // The formula parser accepts a postfix percent on numeric literals only.
            if percent_applies(rest) {
                return Err(token);
            }
            if let Some((first, last)) = reference
                .rsplit_once(':')
                .filter(|_| !context.permits_range(rest))
            {
                let (_, address) = first.rsplit_once('!').ok_or(token)?;
                let start = absolute_cell(address).ok_or(token)?;
                let end = absolute_cell(last).ok_or(token)?;
                reference = (start == end).then_some(first).ok_or(token)?;
            }
            output.push_str(reference);
        } else {
            output.push_str(token);
        }
        context.record(token);
        source = rest;
    }
    Ok(output)
}

/// Whether a postfix percent follows the name or any group that encloses it.
fn percent_applies(rest: &str) -> bool {
    let mut depth = 0_usize;
    let mut quote = None;
    for (index, character) in rest.char_indices() {
        if let Some(open) = quote {
            quote = (character != open).then_some(open);
            continue;
        }
        match character {
            '\'' | '"' => quote = Some(character),
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            ')' if rest[index + 1..].trim_start().starts_with('%') => return true,
            _ => {}
        }
    }
    rest.trim_start().starts_with('%')
}

pub(super) fn token_length(source: &str) -> usize {
    let first = source.chars().next().expect("source has a token");
    let mut cursor = 0;
    if first == '\'' && quoted_sheet_name(source, &mut cursor).is_ok() {
        return cursor + reference_token_length(&source[cursor..]);
    }
    if matches!(first, '\'' | '"') {
        // Doubled quote escapes are consumed as adjacent quoted tokens.
        source[1..].find(first).map_or(source.len(), |end| end + 2)
    } else if reference_token(first) {
        reference_token_length(source)
    } else {
        first.len_utf8()
    }
}

fn reference_token_length(source: &str) -> usize {
    source.find(|c| !reference_token(c)).unwrap_or(source.len())
}

#[derive(Default)]
struct RangeContext<'a> {
    previous: &'a str,
    range_calls: Vec<bool>,
}

impl<'a> RangeContext<'a> {
    fn record(&mut self, token: &'a str) {
        if token.trim().is_empty() {
            return;
        }
        match token {
            "(" => self.range_calls.push(range_function(self.previous)),
            ")" => {
                self.range_calls.pop();
            }
            _ => {}
        }
        self.previous = token;
    }

    fn permits_range(&self, rest: &str) -> bool {
        matches!(self.previous, "(" | ",")
            && rest.trim_start().starts_with([')', ','])
            && self.range_calls.last() == Some(&true)
    }
}

fn range_function(name: &str) -> bool {
    matches!(
        name.to_ascii_uppercase().as_str(),
        "SUM"
            | "AVERAGE"
            | "COUNT"
            | "MIN"
            | "MAX"
            | "SUMIF"
            | "SUMIFS"
            | "AVERAGEIF"
            | "AVERAGEIFS"
            | "COUNTIF"
            | "COUNTIFS"
            | "VLOOKUP"
            | "XLOOKUP"
            | "INDEX"
            | "MATCH"
    )
}

fn reference_token(character: char) -> bool {
    defined_name_character(character) || "$!#?".contains(character)
}

fn defined_name_character(character: char) -> bool {
    character.is_alphanumeric() || "_.\\".contains(character)
}
