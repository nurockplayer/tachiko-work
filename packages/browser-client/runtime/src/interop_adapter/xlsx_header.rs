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
    // A full row could be a record. Stop there, or at any formula-bearing row.
    let Some(lead @ 1..) = rows
        .iter()
        .take(MAX_DETECTED_ROWS_ABOVE_HEADER + 1)
        .take_while(|row| row.iter().all(|cell| cell.formula.is_none()))
        .position(|row| row.iter().all(present))
    else {
        return 0;
    };
    let text_header = rows[lead]
        .iter()
        .all(|cell| matches!(&cell.value, SourceValue::Text { value } if !value.is_empty()));
    if !text_header || rows[lead - 1].iter().any(present) {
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
