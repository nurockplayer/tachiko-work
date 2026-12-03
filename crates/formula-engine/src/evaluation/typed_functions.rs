use std::fmt::Write;

use super::{
    CalculatedValue, CalculationFailure, Date, days_from_civil, round_decimal, shift_date,
};

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

pub(super) fn date(year: f64, month: f64, day: f64) -> Result<Date, CalculationFailure> {
    let year = year.trunc();
    if !(0.0..10_000.0).contains(&year) {
        return Err(CalculationFailure::NonFiniteResult);
    }
    let year = if year < 1900.0 { year + 1900.0 } else { year };
    let months = month.trunc() - 1.0;
    let year = year + months.div_euclid(12.0);
    if !(1.0..10_000.0).contains(&year) {
        return Err(CalculationFailure::NonFiniteResult);
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Normalized year and month are integral and bounded"
    )]
    let first = Date::new(year as u16, (months.rem_euclid(12.0) + 1.0) as u8, 1)
        .map_err(|_| CalculationFailure::NonFiniteResult)?;
    shift_date(first, day.trunc() - 1.0)
}

pub(super) fn format(value: &CalculatedValue, pattern: &str) -> Result<String, CalculationFailure> {
    let mut output = String::new();
    let mut remaining = pattern;
    while let Some(first) = remaining.chars().next() {
        let consumed = match first {
            '"' => {
                let end = remaining[1..]
                    .find('"')
                    .ok_or(CalculationFailure::TypeMismatch)?
                    + 1;
                output.push_str(&remaining[1..end]);
                end + 1
            }
            '\\' => {
                let literal = remaining[1..]
                    .chars()
                    .next()
                    .ok_or(CalculationFailure::TypeMismatch)?;
                output.push(literal);
                1 + literal.len_utf8()
            }
            'd' | 'D' | 'm' | 'M' | 'y' | 'Y' => {
                let length = remaining
                    .bytes()
                    .take_while(|byte| byte.eq_ignore_ascii_case(&(first as u8)))
                    .count();
                date_token(&mut output, value, first.to_ascii_lowercase(), length)?;
                length
            }
            '0' | '#' | '%' => {
                let length = remaining
                    .bytes()
                    .take_while(|byte| matches!(byte, b'0' | b'#' | b',' | b'.' | b'%'))
                    .count();
                number_token(&mut output, value, &remaining[..length])?;
                length
            }
            ' ' | '/' | '-' | ':' | ',' | '.' | '(' | ')' | '+' | '$' => {
                output.push(first);
                first.len_utf8()
            }
            _ => return Err(CalculationFailure::TypeMismatch),
        };
        remaining = &remaining[consumed..];
    }
    Ok(output)
}

fn date_token(
    output: &mut String,
    value: &CalculatedValue,
    code: char,
    size: usize,
) -> Result<(), CalculationFailure> {
    let date = match value {
        CalculatedValue::Date(date) => *date,
        CalculatedValue::Number(number) => serial_date(number.get().floor())?,
        _ => return Err(CalculationFailure::TypeMismatch),
    };
    write_date_token(output, date, code, size)
}

fn write_date_token(
    output: &mut String,
    date: Date,
    code: char,
    size: usize,
) -> Result<(), CalculationFailure> {
    let month_name = MONTHS[usize::from(date.month()) - 1];
    let weekday =
        usize::try_from((days_from_civil(date) + 4).rem_euclid(7)).expect("weekday index");
    let day_name = WEEKDAYS[weekday];
    match (code, size) {
        ('y', 4) => write!(output, "{:04}", date.year()),
        ('y', 2) => write!(output, "{:02}", date.year() % 100),
        ('m', 1) => write!(output, "{}", date.month()),
        ('m', 2) => write!(output, "{:02}", date.month()),
        ('m', 3) => write!(output, "{}", &month_name[..3]),
        ('m', 4) => write!(output, "{month_name}"),
        ('d', 1) => write!(output, "{}", date.day()),
        ('d', 2) => write!(output, "{:02}", date.day()),
        ('d', 3) => write!(output, "{}", &day_name[..3]),
        ('d', 4) => write!(output, "{day_name}"),
        _ => return Err(CalculationFailure::TypeMismatch),
    }
    .expect("writing to a String cannot fail");
    Ok(())
}

fn serial_epoch() -> Date {
    Date::new(1899, 12, 31).expect("Excel date epoch")
}

fn serial_date(serial: f64) -> Result<Date, CalculationFailure> {
    if serial < 1.0 || matches!(serial, 60.0) {
        return Err(CalculationFailure::TypeMismatch);
    }
    shift_date(serial_epoch(), serial - f64::from(u8::from(serial > 60.0)))
}

fn number_token(
    output: &mut String,
    value: &CalculatedValue,
    token: &str,
) -> Result<(), CalculationFailure> {
    let number = numeric_value(value)?;
    let percent = token.ends_with('%');
    let spec = token.strip_suffix('%').unwrap_or(token);
    let (group, digits) = match spec {
        "" | "0" => (false, 0),
        "0.00" => (false, 2),
        "#,##0" => (true, 0),
        "#,##0.00" => (true, 2),
        _ => return Err(CalculationFailure::TypeMismatch),
    };
    let scaled = if percent { number * 100.0 } else { number };
    if !scaled.is_finite() {
        return Err(CalculationFailure::NonFiniteResult);
    }
    let rounded = round_decimal(scaled, digits, None);
    let rounded = if rounded == 0.0 { 0.0 } else { rounded };
    let rendered = format!("{rounded:.digits$}");
    if group {
        push_grouped(output, &rendered);
    } else {
        output.push_str(&rendered);
    }
    if percent {
        output.push('%');
    }
    Ok(())
}

fn numeric_value(value: &CalculatedValue) -> Result<f64, CalculationFailure> {
    Ok(match value {
        CalculatedValue::Number(number) => number.get(),
        CalculatedValue::Date(date) => {
            let days = days_from_civil(*date) - days_from_civil(serial_epoch());
            f64::from(days + i32::from(days >= 60))
        }
        _ => return Err(CalculationFailure::TypeMismatch),
    })
}

fn push_grouped(output: &mut String, rendered: &str) {
    let whole = rendered.split('.').next().expect("formatted number");
    for (index, digit) in whole.bytes().enumerate() {
        if index > usize::from(whole.starts_with('-')) && (whole.len() - index) % 3 == 0 {
            output.push(',');
        }
        output.push(char::from(digit));
    }
    output.push_str(&rendered[whole.len()..]);
}

pub(super) fn add_subtract(
    left: CalculatedValue,
    right: CalculatedValue,
    subtract: bool,
) -> Result<CalculatedValue, CalculationFailure> {
    use super::number_result;
    match (left, right) {
        (CalculatedValue::Number(a), CalculatedValue::Number(b)) => number_result(if subtract {
            a.get() - b.get()
        } else {
            a.get() + b.get()
        })
        .map(CalculatedValue::Number),
        (CalculatedValue::Date(a), CalculatedValue::Date(b)) if subtract => {
            number_result(f64::from(days_from_civil(a) - days_from_civil(b)))
                .map(CalculatedValue::Number)
        }
        (CalculatedValue::Date(date), CalculatedValue::Number(days)) => {
            shift_date(date, if subtract { -days.get() } else { days.get() })
                .map(CalculatedValue::Date)
        }
        (CalculatedValue::Number(days), CalculatedValue::Date(date)) if !subtract => {
            shift_date(date, days.get()).map(CalculatedValue::Date)
        }
        _ => Err(CalculationFailure::TypeMismatch),
    }
}

impl<V: crate::ValueStore> super::Evaluation<'_, V> {
    pub(super) fn calculated_typed(
        &mut self,
        expression: &tachiko_semantic_core::Expression,
    ) -> Result<crate::CalculatedValue, crate::CalculationFailure> {
        use tachiko_semantic_core::Expression;
        match expression {
            Expression::TextLiteral(text) => Ok(CalculatedValue::Text(text.clone())),
            Expression::TextFormat {
                value,
                format: pattern,
            } => format(&self.calculated(value)?, pattern).map(CalculatedValue::Text),
            Expression::DateConstructor(arguments) => {
                let [year, month, day] = arguments.as_ref();
                date(
                    self.number(year)?.get(),
                    self.number(month)?.get(),
                    self.number(day)?.get(),
                )
                .map(CalculatedValue::Date)
            }
            Expression::RangeAggregate {
                function,
                column,
                first_row,
                last_row,
            } => self.range_aggregate(*function, column, *first_row, *last_row),
            _ => unreachable!("typed value expression"),
        }
    }
}
