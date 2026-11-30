use super::{DateFormat, from_excel, to_excel};
use crate::interop_number_format::{NumberFormatKind, classify};

#[test]
fn formats_round_trip_and_are_classified_as_dates() {
    for format in [
        DateFormat::Iso,
        DateFormat::Mdy,
        DateFormat::Dmy,
        DateFormat::YmdSlash,
        DateFormat::YmdCjk,
        DateFormat::MonthDayYear,
        DateFormat::DayMonthYear,
    ] {
        assert_eq!(from_excel(to_excel(format)), Some(format));
        assert_eq!(classify(Some(to_excel(format))), Ok(NumberFormatKind::Date));
    }
    assert_eq!(from_excel("[$-409]m/d/yyyy"), Some(DateFormat::Mdy));
    assert_eq!(from_excel("mm/dd/yyyy"), None);
    assert_eq!(from_excel("yyyy-mm-dd hh:mm"), None);
}
