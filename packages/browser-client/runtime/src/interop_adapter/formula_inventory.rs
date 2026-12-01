use super::{call_argument, guarded_date_cell, split_arguments};

pub(super) fn guarded_date_call<'a>(
    name: &str,
    source: &'a str,
) -> Option<(Vec<(usize, &'a str)>, usize)> {
    matches!(name, "YEAR" | "MONTH" | "DAY" | "WEEKDAY" | "DAYS")
        .then(|| call_argument(source))
        .flatten()
        .and_then(|(argument, consumed)| split_arguments(argument).map(|parts| (parts, consumed)))
        .filter(|(parts, _)| {
            let date_count = if name == "DAYS" { 2 } else { 1 };
            parts
                .iter()
                .take(date_count)
                .any(|(_, part)| guarded_date_cell(part).is_some())
        })
}

pub(super) fn known_formula_function(name: &str, column_aggregates: bool) -> bool {
    matches!(
        name,
        "MIN"
            | "MAX"
            | "IF"
            | "AND"
            | "OR"
            | "NOT"
            | "IFERROR"
            | "YEAR"
            | "MONTH"
            | "DAY"
            | "WEEKDAY"
            | "DAYS"
            | "TEXT"
            | "DATE"
            | "ABS"
            | "ROUNDUP"
            | "ROUNDDOWN"
            | "ROUND"
            | "ISBLANK"
            | "TRUE"
            | "FALSE"
            | "VLOOKUP"
            | "XLOOKUP"
            | "INDEX"
            | "MATCH"
            | "IFNA"
    ) || (column_aggregates
        && matches!(
            name,
            "SUM"
                | "AVERAGE"
                | "COUNT"
                | "SUMIF"
                | "SUMIFS"
                | "AVERAGEIF"
                | "AVERAGEIFS"
                | "COUNTIF"
                | "COUNTIFS"
        ))
}
