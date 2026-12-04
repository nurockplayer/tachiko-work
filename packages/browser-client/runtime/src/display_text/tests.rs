use super::{cell_text, display_text, displayed_number, format_number, natural_cmp};
use crate::{CalculationProjection, StoredValueProjection, ViewValue};
use serde::Deserialize;
use std::cmp::Ordering;
use tachiko_workspace_engine::{Date, NumberFormat, NumberFormatKind};

#[derive(Deserialize)]
struct Case {
    /// The shortest round-trip spelling; `-0` keeps the negative zero.
    value: String,
    format: Option<NumberFormat>,
    expected: String,
}

#[derive(Deserialize)]
struct Corpus {
    cases: Vec<Case>,
}

#[test]
fn time_formats_render_day_fractions() {
    use tachiko_workspace_engine::TimeFormatPattern::{
        ClockMinutes, ClockSeconds, ElapsedMinutes, ElapsedSeconds, PaddedClockMinutes,
    };

    for (pattern, value, display) in [
        (PaddedClockMinutes, 0.375, "09:00"),
        (ClockMinutes, 1.375, "9:00"),
        (PaddedClockMinutes, 86399.6 / 86400.0, "00:00"),
        (ClockSeconds, 32430.0 / 86400.0, "09:00:30"),
        (ElapsedMinutes, 2415.0 / 1440.0, "40:15"),
        (ElapsedMinutes, -90.0 / 1440.0, "-1:30"),
        (ElapsedSeconds, 144_930.0 / 86400.0, "40:15:30"),
    ] {
        assert_eq!(
            format_number(
                value,
                Some(&crate::number_format_tests::time_format(pattern))
            ),
            display
        );
    }
}

#[test]
fn minute_time_formats_round_seconds_before_hiding_them() {
    use tachiko_workspace_engine::TimeFormatPattern::{
        ClockMinutes, ElapsedMinutes, ElapsedSeconds,
    };

    for (pattern, seconds, expected) in [
        (ClockMinutes, 3630.0, "1:00"),
        (ClockMinutes, 90_030.0, "1:00"),
        (ClockMinutes, 3599.6, "1:00"),
        (ElapsedMinutes, 3630.0, "1:00"),
        (ElapsedMinutes, 90_030.0, "25:00"),
        (ElapsedMinutes, 3599.6, "1:00"),
        (ElapsedMinutes, 89_999.6, "25:00"),
        (ElapsedMinutes, -0.1, "0:00"),
        (ElapsedMinutes, -59.4, "0:00"),
        (ElapsedSeconds, -0.1, "0:00:00"),
    ] {
        assert_eq!(
            format_number(
                seconds / 86400.0,
                Some(&crate::number_format_tests::time_format(pattern))
            ),
            expected,
            "{pattern:?} at {seconds} seconds"
        );
    }
}

#[test]
fn seven_date_formats_use_civil_components() {
    use tachiko_workspace_engine::DateFormat;
    let date = Date::new(2026, 11, 7).unwrap();
    for (format, expected) in [
        (DateFormat::Iso, "2026-11-07"),
        (DateFormat::Mdy, "11/7/2026"),
        (DateFormat::Dmy, "7/11/2026"),
        (DateFormat::YmdSlash, "2026/11/7"),
        (DateFormat::YmdCjk, "2026年11月7日"),
        (DateFormat::MonthDayYear, "Nov 7, 2026"),
        (DateFormat::DayMonthYear, "7 Nov 2026"),
    ] {
        assert_eq!(super::format_date(date, Some(&format)), expected);
    }
}

#[test]
fn a_calculation_decides_over_a_stored_number() {
    let stored = StoredValueProjection::Number { value: 1.0 };
    let value = CalculationProjection::Value {
        value: 2.0,
        result: None,
    };
    let failure = CalculationProjection::Failure {
        code: "division_by_zero".to_owned(),
        message: "division by zero".to_owned(),
    };
    let shown = |stored, calculated| {
        displayed_number(stored, calculated).map(|number| format_number(number, None))
    };
    assert_eq!(shown(Some(&stored), None), Some("1".to_owned()));
    assert_eq!(shown(Some(&stored), Some(&value)), Some("2".to_owned()));
    assert_eq!(shown(Some(&stored), Some(&failure)), None);
    assert_eq!(
        shown(Some(&stored), Some(&CalculationProjection::Unavailable)),
        None
    );
    assert_eq!(shown(None, None), None);
}

#[test]
fn present_empty_text_is_not_blank_in_an_optional_column() {
    let empty = ViewValue::Text(String::new());
    assert_eq!(cell_text(Some(&empty), None, None, false), "\"\"");
    assert_eq!(cell_text(Some(&empty), None, None, true), "");
    assert_eq!(cell_text(None, None, None, false), "");
    assert_eq!(
        cell_text(Some(&ViewValue::Reference), None, None, false),
        ""
    );
}

#[test]
fn display_text_maps_each_value_kind() {
    let plain = NumberFormat {
        decimals: 2,
        kind: NumberFormatKind::Plain,
        thousands_separator: true,
    };
    assert_eq!(
        display_text(&ViewValue::Number(1234.5), Some(&plain), None),
        Some("1,234.50".to_owned())
    );
    assert_eq!(
        display_text(&ViewValue::Number(1234.5), None, None),
        Some("1234.5".to_owned())
    );
    assert_eq!(
        display_text(&ViewValue::Text("hello".to_owned()), None, None),
        Some("hello".to_owned())
    );
    assert_eq!(
        display_text(&ViewValue::Boolean(true), None, None),
        Some("true".to_owned())
    );
    assert_eq!(
        display_text(&ViewValue::Boolean(false), None, None),
        Some("false".to_owned())
    );
    let date = Date::parse("2026-01-02").expect("fixed Gregorian date");
    assert_eq!(
        display_text(&ViewValue::Date(date), Some(&plain), None),
        Some(date.to_string())
    );
    assert_eq!(
        display_text(&ViewValue::Reference, Some(&plain), None),
        None
    );
}

#[test]
fn natural_order_folds_case_and_compares_digit_runs_as_numbers() {
    assert_eq!(natural_cmp("Item 2", "Item 10"), Ordering::Less);
    assert_eq!(natural_cmp("Item 10", "Item 2"), Ordering::Greater);
    assert_eq!(natural_cmp("a", "B"), Ordering::Less);
    assert_eq!(natural_cmp("v10", "v9"), Ordering::Greater);
    // A folded tie falls back to the byte order of the originals.
    assert_eq!(natural_cmp("Apple", "apple"), Ordering::Less);
    assert_eq!(natural_cmp("007", "7"), Ordering::Less);
    assert_eq!(natural_cmp("7", "007"), Ordering::Greater);
    assert_eq!(natural_cmp("0005", "5"), Ordering::Less);
    // Long runs never parse to an integer: length decides before digits.
    let forty_nines = "9".repeat(40);
    let forty_ones = "1".repeat(40);
    assert_eq!(natural_cmp(&forty_nines, &forty_ones), Ordering::Greater);
    assert_eq!(
        natural_cmp(&forty_ones, &format!("1{}", "0".repeat(39))),
        Ordering::Greater
    );
}

/// The committed corpus is generated with Node's `Intl` by the adjacent
/// `.mjs`, so it is the authority for en-US behavior.
#[test]
fn golden_corpus_matches_sheet_display() {
    let corpus: Corpus = serde_json::from_str(include_str!(
        "../../tests/fixtures/display_text_corpus.json"
    ))
    .expect("the committed corpus is valid JSON");
    assert!(!corpus.cases.is_empty(), "the corpus has cases");
    let mut mismatches = Vec::new();
    for case in &corpus.cases {
        let value = case
            .value
            .parse::<f64>()
            .expect("corpus values are f64 spellings");
        let actual = format_number(value, case.format.as_ref());
        if actual != case.expected {
            mismatches.push(format!(
                "value {} with format {:?}: expected {:?}, got {:?}",
                case.value, case.format, case.expected, actual
            ));
            if mismatches.len() == 20 {
                break;
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} corpus mismatches:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
}
