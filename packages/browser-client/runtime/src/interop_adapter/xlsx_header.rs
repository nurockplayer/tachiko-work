use super::{
    MAX_DETECTED_ROWS_ABOVE_HEADER, SourceCell, SourceValue, Xml, coordinate, present,
    title_or_blank,
};

pub(super) fn rows_above_header(
    rows: &[Vec<SourceCell>],
    width: usize,
    merges: Option<&Xml>,
) -> usize {
    if width < 2 {
        return 0;
    }
    let preview = &rows[..rows.len().min(MAX_DETECTED_ROWS_ABOVE_HEADER + 1)];
    let lead = title_block_header(preview, merges);
    if lead > 0 {
        return lead;
    }
    invoice_header(preview)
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
    if !title_or_blank(title) || !present(&title[0]) {
        return 0;
    }
    let Some(separator @ 1..=2) = body.iter().position(|row| !row.iter().any(present)) else {
        return 0;
    };
    let Some((header, records)) = body[separator + 1..].split_first() else {
        return 0;
    };
    if !text_header(header)
        || !body[..separator]
            .iter()
            .all(|row| metadata(row, header, records))
    {
        return 0;
    }
    separator + 2
}

fn metadata(row: &[SourceCell], header: &[SourceCell], records: &[Vec<SourceCell>]) -> bool {
    let label = &row[0];
    let value = &row[1];
    let SourceValue::Text { value: label_text } = &label.value else {
        return false;
    };
    if label.formula.is_some()
        || value.formula.is_some()
        || !present(value)
        || row[2..].iter().any(present)
    {
        return false;
    }
    let label = label_text.trim();
    if label
        .strip_suffix(':')
        .is_some_and(|label| !label.trim().is_empty())
    {
        return true;
    }
    unmarked_metadata(label, &value.value, header, records)
}

fn unmarked_metadata(
    label: &str,
    value: &SourceValue,
    header: &[SourceCell],
    records: &[Vec<SourceCell>],
) -> bool {
    let same_kind: fn(&SourceValue) -> bool = match label {
        label if label.eq_ignore_ascii_case("Date") => date_value,
        label if label.eq_ignore_ascii_case("Customer") => {
            |value| matches!(value, SourceValue::Text { .. })
        }
        _ => return false,
    };
    let mut values = records
        .iter()
        .map(|row| &row[1])
        .filter(|cell| present(cell));
    if let Some(first) = values.next() {
        return same_kind(value)
            && !same_kind(&first.value)
            && values.all(|cell| !same_kind(&cell.value));
    }

    // The invoice headers still distinguish the date when the last amount is cleared.
    label.eq_ignore_ascii_case("Date")
        && date_value(value)
        && matches!(header, [item, amount]
            if matches!(&item.value, SourceValue::Text { value } if value.trim().eq_ignore_ascii_case("Item"))
                && matches!(&amount.value, SourceValue::Text { value } if value.trim().eq_ignore_ascii_case("Amount")))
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
