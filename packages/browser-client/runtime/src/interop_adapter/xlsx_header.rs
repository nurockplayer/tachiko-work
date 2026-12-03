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
    if !rows[..lead]
        .iter()
        .enumerate()
        .all(|(index, row)| title_or_blank(row) || dated_title(row, index, merges))
    {
        return 0;
    }
    lead
}

// A merged text label in column A may have a single date outside its merge.
fn dated_title(row: &[SourceCell], index: usize, merges: Option<&Xml>) -> bool {
    let Some((date_column, date)) = row.iter().enumerate().rfind(|(_, cell)| present(cell)) else {
        return false;
    };
    let label = &row[..date_column];
    matches!(date.value, SourceValue::Date { .. })
        && label.first().is_some_and(present)
        && title_or_blank(label)
        && merges
            .into_iter()
            .flat_map(|merges| merges.kids("mergeCell"))
            .filter_map(|merge| merge.attr("ref")?.split_once(':'))
            .any(|(start, end)| {
                coordinate(start).ok() == Some((index, 0))
                    && coordinate(end).is_ok_and(|(row, column)| {
                        row == index && (1..date_column).contains(&column)
                    })
            })
}
