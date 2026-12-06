use super::{
    CellStyle, MAX_DETECTED_ROWS_ABOVE_HEADER, Result, SourceCell, SourceValue, Xml, coordinate,
    present, title_or_blank, xlsx_layout_row, xlsx_row_index,
};

pub(super) fn rows_above_header(
    rows: &[Vec<SourceCell>],
    width: usize,
    merges: Option<&Xml>,
    later_conflict: impl Fn(fn(&SourceValue) -> bool) -> Result<bool>,
) -> Result<usize> {
    if width < 2 {
        return Ok(0);
    }
    let preview = &rows[..rows.len().min(MAX_DETECTED_ROWS_ABOVE_HEADER + 1)];
    let lead = title_block_header(preview, merges);
    if lead > 0 {
        return Ok(lead);
    }
    invoice_header(rows, &later_conflict)
}

pub(super) fn refusal_rows_above_header(
    preview: &[Vec<SourceCell>],
    (data, merges): (&Xml, Option<&Xml>),
    (styles, shared, date1904): (&[CellStyle], &[Result<String>], bool),
) -> Result<usize> {
    rows_above_header(
        preview,
        preview.first().map_or(0, Vec::len),
        merges,
        |same_kind| {
            for row in data.kids("row") {
                if xlsx_row_index(row)? > preview.len() {
                    let cells = xlsx_layout_row(row, styles, shared, date1904)?;
                    if cells
                        .get(1)
                        .is_some_and(|cell| present(cell) && same_kind(&cell.value))
                    {
                        return Ok(true);
                    }
                }
            }
            Ok(false)
        },
    )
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

fn invoice_header(
    rows: &[Vec<SourceCell>],
    later_conflict: &impl Fn(fn(&SourceValue) -> bool) -> Result<bool>,
) -> Result<usize> {
    let Some((title, body)) = rows.split_first() else {
        return Ok(0);
    };
    if !title_or_blank(title) || !present(&title[0]) {
        return Ok(0);
    }
    let Some(separator @ 1..=2) = body.iter().take(3).position(|row| !row.iter().any(present))
    else {
        return Ok(0);
    };
    let Some((header, records)) = body[separator + 1..].split_first() else {
        return Ok(0);
    };
    if !text_header(header) {
        return Ok(0);
    }
    for row in &body[..separator] {
        if !metadata(row, records, later_conflict)? {
            return Ok(0);
        }
    }
    Ok(separator + 2)
}

fn metadata(
    row: &[SourceCell],
    records: &[Vec<SourceCell>],
    later_conflict: &impl Fn(fn(&SourceValue) -> bool) -> Result<bool>,
) -> Result<bool> {
    let label = &row[0];
    let value = &row[1];
    let SourceValue::Text { value: label_text } = &label.value else {
        return Ok(false);
    };
    if label.formula.is_some()
        || value.formula.is_some()
        || !present(value)
        || row[2..].iter().any(present)
    {
        return Ok(false);
    }
    let label = label_text.trim();
    if label
        .strip_suffix(':')
        .is_some_and(|label| !label.trim().is_empty())
    {
        return Ok(true);
    }
    unmarked_metadata(label, &value.value, records, later_conflict)
}

fn unmarked_metadata(
    label: &str,
    value: &SourceValue,
    records: &[Vec<SourceCell>],
    later_conflict: &impl Fn(fn(&SourceValue) -> bool) -> Result<bool>,
) -> Result<bool> {
    let same_kind: fn(&SourceValue) -> bool = match label {
        label if label.eq_ignore_ascii_case("Date") => date_value,
        label if label.eq_ignore_ascii_case("Customer") => {
            |value| matches!(value, SourceValue::Text { .. })
        }
        _ => return Ok(false),
    };
    // Clearing record cells cannot make a recognized metadata pair ambiguous.
    Ok(same_kind(value)
        && records
            .iter()
            .map(|row| &row[1])
            .filter(|cell| present(cell))
            .all(|cell| !same_kind(&cell.value))
        && !later_conflict(same_kind)?)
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
