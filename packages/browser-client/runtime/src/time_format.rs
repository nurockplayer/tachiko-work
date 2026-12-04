use tachiko_workspace_engine::{Number, NumberFormat, NumberFormatKind, TimeFormatPattern};

const SECONDS_PER_DAY: u32 = 86_400;
const SECONDS_PER_HOUR: u32 = 3_600;

pub(super) fn display(value: f64, pattern: TimeFormatPattern) -> String {
    let elapsed = pattern.is_elapsed();
    let fraction = if elapsed {
        value.abs().fract()
    } else {
        value.rem_euclid(1.0)
    };
    let show_seconds = matches!(
        pattern,
        TimeFormatPattern::ClockSeconds | TimeFormatPattern::ElapsedSeconds
    );
    let minimum = if show_seconds { 1 } else { 60 };
    // Round to whole seconds before omitting the seconds field.
    let rounded = (fraction * f64::from(SECONDS_PER_DAY)).round();
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "A rounded fraction of a day yields 0 to 86400 whole seconds."
    )]
    let seconds = rounded as u32;
    let hours = seconds / SECONDS_PER_HOUR;
    let minutes = seconds / 60 % 60;
    let hours = if elapsed {
        elapsed_hours(value.abs().trunc(), hours)
    } else if pattern == TimeFormatPattern::ClockMinutes {
        (hours % 24).to_string()
    } else {
        format!("{:02}", hours % 24)
    };
    let sign = if elapsed && value < 0.0 && (value <= -1.0 || seconds >= minimum) {
        "-"
    } else {
        ""
    };
    if show_seconds {
        format!("{sign}{hours}:{minutes:02}:{:02}", seconds % 60)
    } else {
        format!("{sign}{hours}:{minutes:02}")
    }
}

fn elapsed_hours(days: f64, mut carry: u32) -> String {
    // Multiply the integral days as decimal digits, so even large finite
    // Numbers retain their elapsed hour count without overflowing binary64.
    let days = format!("{days:.0}");
    let mut digits = Vec::with_capacity(days.len() + 2);
    for digit in days.bytes().rev() {
        let hours = u32::from(digit - b'0') * 24 + carry;
        digits.push(char::from_digit(hours % 10, 10).expect("a decimal digit"));
        carry = hours / 10;
    }
    carry
        .to_string()
        .chars()
        .filter(|_| carry != 0)
        .chain(digits.into_iter().rev())
        .collect()
}

pub(super) fn parse(input: &str, format: Option<&NumberFormat>) -> Option<Number> {
    let NumberFormatKind::Time { pattern } = format?.kind else {
        return None;
    };
    let input = input.trim();
    let (sign, input) = match input.strip_prefix('-') {
        Some(rest) if pattern.is_elapsed() => (-1.0, rest),
        _ => (1.0, input),
    };
    let (hours, rest) = input.split_once(':')?;
    if hours.is_empty() || !hours.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let hours = hours.parse::<f64>().ok()?;
    if !pattern.is_elapsed() && hours >= 24.0 {
        return None;
    }
    let (minutes, seconds) = rest.split_once(':').unwrap_or((rest, "00"));
    let second = f64::from(time_component(minutes)?) * 60.0 + f64::from(time_component(seconds)?);
    let total = hours * f64::from(SECONDS_PER_HOUR) + second;
    let days = if total.is_finite() {
        total / f64::from(SECONDS_PER_DAY)
    } else {
        hours / 24.0
    };
    Number::new(sign * days).ok()
}

fn time_component(input: &str) -> Option<u8> {
    let [tens @ b'0'..=b'5', ones @ b'0'..=b'9'] = input.as_bytes() else {
        return None;
    };
    Some((tens - b'0') * 10 + (ones - b'0'))
}
