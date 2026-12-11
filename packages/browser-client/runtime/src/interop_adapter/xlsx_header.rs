use super::{
    CellStyle, ImportOptions, InteropError, MAX_DETECTED_ROWS_ABOVE_HEADER,
    MAX_NATIVE_TABLES_COLUMNS, Result, SourceCell, SourceSheet, SourceValue, Xml, cell_value,
    column_aggregate, coordinate, fail, numeric_column, present, summary_cells, title_or_blank,
};

pub(super) fn detect_header(
    options: &ImportOptions,
    rows: &[Vec<SourceCell>],
    width: usize,
    worksheet: &Xml,
) -> usize {
    if options.header {
        rows_above_header(rows, width, worksheet.child("mergeCells"))
    } else {
        0
    }
}

pub(super) fn take_header(
    options: &ImportOptions,
    rows: &mut Vec<Vec<SourceCell>>,
    width: usize,
) -> Vec<SourceCell> {
    if options.header {
        rows.remove(0)
    } else {
        (1..=width)
            .map(|column| SourceCell {
                value: SourceValue::Text {
                    value: format!("Column {column}"),
                },
                ..SourceCell::default()
            })
            .collect()
    }
}

pub(super) fn detect_summary(options: &ImportOptions) -> bool {
    options.header && !options.keep_summary_rows
}

pub(super) fn last_header_row(sheet: &SourceSheet) -> Option<usize> {
    Some(usize::try_from(sheet.layout.rows_above_header).ok()? + usize::from(sheet.has_header))
}

fn rows_above_header(rows: &[Vec<SourceCell>], width: usize, merges: Option<&Xml>) -> usize {
    if width < 2 {
        return 0;
    }
    let preview = &rows[..rows.len().min(MAX_DETECTED_ROWS_ABOVE_HEADER + 1)];
    let lead = invoice_header(preview);
    if lead > 0 {
        return lead;
    }
    title_block_header(preview, merges)
}

// Used only on the early refusal path. Inspect the complete source extent and
// exclusions with at most eleven preview rows and one row of cells in memory.
pub(super) fn xlsx_attempted_data_rows(
    (data, merges): (&Xml, Option<&Xml>),
    header: Option<u32>,
    cell_format: (&[CellStyle], &[Result<String>], bool),
    options: &ImportOptions,
) -> Result<usize> {
    let mut last = 0;
    let mut tail = None;
    let mut width = 0;
    let mut prefix = [None; MAX_DETECTED_ROWS_ABOVE_HEADER + 1];
    for row in data.kids("row") {
        let index = xlsx_row_index(row)?;
        if index >= last {
            last = index;
            tail = Some(row);
        }
        for cell in row.kids("c") {
            let (_, column) = coordinate(cell.attr("r").unwrap_or_default())?;
            width = width.max(column + 1);
        }
        if index <= prefix.len() {
            prefix[index - 1] = Some(row);
        }
    }
    // No capacity profile admits wider rows; avoid allocating an invalid width.
    if width > MAX_NATIVE_TABLES_COLUMNS {
        return fail("Worksheet exceeds the bounded column count");
    }
    let above = header.map_or_else(
        || {
            if options.header {
                refusal_rows_above_header(prefix, width, merges, cell_format)
            } else {
                Ok(0)
            }
        },
        |row| Ok(usize::try_from(row).unwrap_or(usize::MAX).saturating_sub(1)),
    )?;
    let attempted = last.saturating_sub(above + usize::from(options.header));
    if !detect_summary(options) || attempted < 2 {
        return Ok(attempted);
    }
    let tail = tail.expect("the bounded refusal path has an excess row");
    let summary = xlsx_refusal_has_summary(data, tail, above + 1, last, cell_format)?;
    Ok(attempted - usize::from(summary))
}

fn xlsx_refusal_has_summary(
    data: &Xml,
    tail: &Xml,
    header_row: usize,
    last: usize,
    (styles, shared, date1904): (&[CellStyle], &[Result<String>], bool),
) -> Result<bool> {
    // Refusal only needs cell values when the tail can be a live footer.
    if !tail.kids("c").any(|cell| {
        cell.child("f").is_some_and(|formula| {
            let (_, column) =
                coordinate(cell.attr("r").unwrap_or_default()).expect("validated cell coordinate");
            column_aggregate(&formula.text, column, header_row, last - 1, last).is_some()
        })
    }) {
        return Ok(false);
    }
    let tail = xlsx_layout_row(tail, styles, shared, date1904)?;
    let Some(summary) = summary_cells(&tail, header_row, last - 1, last, |_| true) else {
        return Ok(false);
    };
    let mut has_data = false;
    for row in data.kids("row") {
        let index = xlsx_row_index(row)?;
        if !(header_row + 1..last).contains(&index) {
            continue;
        }
        let cells = xlsx_layout_row(row, styles, shared, date1904)?;
        has_data |= cells.iter().any(present);
        if summary
            .iter()
            .any(|cell| !numeric_column(std::slice::from_ref(&cells), cell.column as usize))
        {
            return Ok(false);
        }
    }
    Ok(has_data)
}

fn xlsx_row_index(row: &Xml) -> Result<usize> {
    let index = row
        .attr("r")
        .unwrap_or_default()
        .parse::<usize>()
        .map_err(|_| InteropError::Invalid("Invalid row index".into()))?;
    if index == 0 || index > 1_048_576 {
        return fail("Invalid row index");
    }
    Ok(index)
}

pub(super) fn xlsx_layout_row(
    row: &Xml,
    styles: &[CellStyle],
    shared: &[Result<String>],
    date1904: bool,
) -> Result<Vec<SourceCell>> {
    let mut cells = Vec::new();
    for cell in row.kids("c") {
        let (_, column) = coordinate(cell.attr("r").unwrap_or_default())?;
        if column >= MAX_NATIVE_TABLES_COLUMNS {
            return fail("Worksheet exceeds the bounded column count");
        }
        let index = cell
            .attr("s")
            .unwrap_or("0")
            .parse::<usize>()
            .map_err(|_| InteropError::Invalid("Invalid cell style".into()))?;
        let style = styles
            .get(index)
            .ok_or_else(|| InteropError::Invalid("Cell style index out of bounds".into()))?;
        let formula = cell.child("f").map(|formula| formula.text.to_string());
        let mut value = cell_value(cell, shared, style, date1904)?;
        if formula.as_deref().is_some_and(|source| {
            source.eq_ignore_ascii_case("TRUE()") || source.eq_ignore_ascii_case("FALSE()")
        }) {
            value = SourceValue::Boolean {
                value: formula.as_deref() == Some("TRUE()"),
            };
        }
        cells.resize(cells.len().max(column + 1), SourceCell::default());
        cells[column] = SourceCell {
            value,
            formula,
            style: style.clone(),
        };
    }
    Ok(cells)
}

fn refusal_rows_above_header(
    prefix: [Option<&Xml>; MAX_DETECTED_ROWS_ABOVE_HEADER + 1],
    width: usize,
    merges: Option<&Xml>,
    (styles, shared, date1904): (&[CellStyle], &[Result<String>], bool),
) -> Result<usize> {
    let mut preview = Vec::new();
    for row in prefix {
        let mut cells = row.map_or_else(
            || Ok(Vec::new()),
            |row| xlsx_layout_row(row, styles, shared, date1904),
        )?;
        cells.resize(width, SourceCell::default());
        preview.push(cells);
        let lead = rows_above_header(&preview, width, merges);
        if lead > 0 {
            return Ok(lead);
        }
    }
    Ok(0)
}

fn title_block_header(rows: &[Vec<SourceCell>], merges: Option<&Xml>) -> usize {
    // A full row could be a record. Stop there, or at any formula-bearing row.
    let Some(lead @ 1..) = rows
        .iter()
        .take_while(|row| row.iter().all(|cell| cell.formula.is_none()))
        .position(|row| row.iter().all(present))
    else {
        return 0;
    };
    if !text_header(&rows[lead]) || rows[lead - 1].iter().any(present) {
        return 0;
    }
    let mut title_rows = rows[..lead]
        .iter()
        .enumerate()
        .filter(|(_, row)| row.iter().any(present));
    // Keep single-title layouts. Multiple populated rows need a merge on each row.
    let single_title = title_rows.clone().count() == 1;
    if !title_rows.all(|(index, row)| {
        (single_title && title_or_blank(row)) || merged_title(row, index, merges)
    }) {
        return 0;
    }
    lead
}

fn text_header(row: &[SourceCell]) -> bool {
    row.iter().all(|cell| {
        cell.formula.is_none()
            && matches!(&cell.value, SourceValue::Text { value } if !value.is_empty())
    })
}

fn invoice_header(rows: &[Vec<SourceCell>]) -> usize {
    let Some((title, body)) = rows.split_first() else {
        return 0;
    };
    if !title_or_blank(title) || !title.first().is_some_and(present) {
        return 0;
    }
    let Some(separator @ 1..=2) = body.iter().take(3).position(|row| !row.iter().any(present))
    else {
        return 0;
    };
    let Some(header) = body.get(separator + 1) else {
        return 0;
    };
    let width = header.iter().rposition(present).map_or(0, |last| last + 1);
    if width >= 2
        && text_header(&header[..width])
        && body[..separator].iter().all(|row| metadata(row, width))
    {
        return separator + 2;
    }
    0
}

fn metadata(row: &[SourceCell], header_width: usize) -> bool {
    let [label, value, rest @ ..] = row else {
        return false;
    };
    let SourceValue::Text { value: label_text } = &label.value else {
        return false;
    };
    if label.formula.is_some()
        || value.formula.is_some()
        || !present(value)
        || rest.iter().any(present)
    {
        return false;
    }
    let label = label_text.trim();
    label
        .strip_suffix(':')
        .is_some_and(|label| !label.trim().is_empty())
        || (label.eq_ignore_ascii_case("Date") && date_value(&value.value))
        // Two text columns also fit an ordinary Customer/Company table.
        || (header_width >= 3
            && label.eq_ignore_ascii_case("Customer")
            && matches!(value.value, SourceValue::Text { .. }))
}

fn date_value(value: &SourceValue) -> bool {
    match value {
        SourceValue::Date { .. } => true,
        SourceValue::Text { value } => tachiko_workspace_engine::Date::parse(value).is_ok(),
        _ => false,
    }
}

// A merged text label in column A may have a single date outside its merge.
fn merged_title(row: &[SourceCell], index: usize, merges: Option<&Xml>) -> bool {
    let last = row.iter().rposition(present).expect("populated title row");
    let boundary = if matches!(row[last].value, SourceValue::Date { .. }) {
        last
    } else {
        row.len()
    };
    let label = &row[..boundary];
    label.first().is_some_and(present)
        && title_or_blank(label)
        && merges
            .into_iter()
            .flat_map(|merges| merges.kids("mergeCell"))
            .filter_map(|merge| merge.attr("ref")?.split_once(':'))
            .any(|(start, end)| {
                coordinate(start).ok() == Some((index, 0))
                    && coordinate(end)
                        .is_ok_and(|(row, column)| row == index && (1..boundary).contains(&column))
            })
}
