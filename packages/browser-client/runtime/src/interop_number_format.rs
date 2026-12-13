//! Closed classification of retained spreadsheet number-format strings.
//! This does not render formats or select a sign/conditional section.

use crate::interop_adapter::{
    CellStyle, FidelityCategory, FidelityFinding, OutputProfile, SourceCell, SourceSheet,
    SourceValue, SourceWorkbook, column_name, output_style,
    xlsx_cells::{DEFAULT_STYLE_INDEX, output_styles, resolved_style_index},
};
use std::collections::BTreeMap;

use tachiko_workspace_engine::{
    NumberFormat, NumberFormatKind as StoredNumberFormatKind, TimeFormatPattern,
};

fn time_pattern(pattern: &str) -> Option<TimeFormatPattern> {
    [
        TimeFormatPattern::ClockMinutes,
        TimeFormatPattern::PaddedClockMinutes,
        TimeFormatPattern::ClockSeconds,
        TimeFormatPattern::ElapsedMinutes,
        TimeFormatPattern::ElapsedSeconds,
    ]
    .into_iter()
    .find(|time| pattern.eq_ignore_ascii_case(time.as_str()))
}

/// Convert only the exact numeric vocabulary emitted by Tachiko's native
/// XLSX writer. Other Excel patterns remain source-only and are disclosed.
pub(crate) fn from_excel(pattern: &str) -> Option<NumberFormat> {
    if let Some(pattern) = time_pattern(pattern) {
        return Some(NumberFormat {
            decimals: 0,
            kind: StoredNumberFormatKind::Time { pattern },
            thousands_separator: false,
        });
    }
    let (kind, numeric) = if let Some(rest) = pattern.strip_suffix('%') {
        (StoredNumberFormatKind::Percent, rest)
    } else if let Some(rest) = pattern.strip_prefix('"') {
        let end = rest.find("\" ")?;
        let code = &rest[..end];
        if code.len() != 3 || !code.bytes().all(|byte| byte.is_ascii_uppercase()) {
            return None;
        }
        (
            StoredNumberFormatKind::Currency {
                code: code.to_owned(),
            },
            &rest[end + 2..],
        )
    } else {
        (StoredNumberFormatKind::Plain, pattern)
    };
    let (thousands_separator, decimals) = numeric_part(numeric)?;
    Some(NumberFormat {
        decimals,
        kind,
        thousands_separator,
    })
}

/// The exact numeric vocabulary shared by stored and Excel-currency patterns:
/// `0` / `#,##0`, optionally `.` with one to ten zeros.
fn numeric_part(numeric: &str) -> Option<(bool, u8)> {
    let (thousands_separator, numeric) = if let Some(rest) = numeric.strip_prefix("#,##0") {
        (true, rest)
    } else {
        (false, numeric.strip_prefix('0')?)
    };
    let decimals = if numeric.is_empty() {
        0
    } else {
        let places = numeric.strip_prefix('.')?;
        if places.is_empty() || places.len() > 10 || !places.bytes().all(|byte| byte == b'0') {
            return None;
        }
        u8::try_from(places.len()).ok()?
    };
    Some((thousands_separator, decimals))
}

/// Map a single-section Excel currency pattern to the currency it names.
/// Ambiguous symbols (`¥`/`￥` without a locale) and amounts of unknown
/// identity stay unmapped rather than guessing.
pub(crate) fn from_excel_currency(pattern: &str) -> Option<NumberFormat> {
    if pattern.contains([';', '_', '*']) {
        return None;
    }
    [token_prefix(pattern), token_suffix(pattern)]
        .into_iter()
        .flatten()
        .find_map(|(code, numeric)| {
            let (thousands_separator, decimals) = numeric_part(numeric)?;
            Some(NumberFormat {
                decimals,
                kind: StoredNumberFormatKind::Currency {
                    code: code.to_owned(),
                },
                thousands_separator,
            })
        })
}

/// One currency token at the start of `pattern`, followed by an optional
/// single space, and the remaining numeric part.
fn token_prefix(pattern: &str) -> Option<(&'static str, &str)> {
    let (code, rest) = if let Some(rest) = pattern.strip_prefix('"') {
        let end = rest.find('"')?;
        (currency_code(&rest[..end], None)?, &rest[end + 1..])
    } else if let Some(rest) = pattern.strip_prefix("[$") {
        let end = rest.find(']')?;
        if rest[..end].contains('[') {
            return None;
        }
        let (symbol, lcid) = split_currency_locale(&rest[..end]);
        (currency_code(symbol, lcid)?, &rest[end + 1..])
    } else {
        symbol_prefix(pattern.strip_prefix('\\').unwrap_or(pattern))?
    };
    Some((code, rest.strip_prefix(' ').unwrap_or(rest)))
}

fn symbol_prefix(pattern: &str) -> Option<(&'static str, &str)> {
    let symbol = pattern.chars().next()?;
    if !is_bare_currency_symbol(symbol) {
        return None;
    }
    Some((
        currency_code(&symbol.to_string(), None)?,
        &pattern[symbol.len_utf8()..],
    ))
}

/// One currency token at the end of `pattern`, preceded by an optional single
/// space, and the leading numeric part.
fn token_suffix(pattern: &str) -> Option<(&'static str, &str)> {
    if let Some(body) = pattern.strip_suffix(']') {
        let start = body.rfind("[$")?;
        let content = &body[start + 2..];
        if content.contains('[') {
            return None;
        }
        let (symbol, lcid) = split_currency_locale(content);
        Some((
            currency_code(symbol, lcid)?,
            without_one_space(&body[..start]),
        ))
    } else if let Some(body) = pattern.strip_suffix('"') {
        let start = body.rfind('"')?;
        Some((
            currency_code(&body[start + 1..], None)?,
            without_one_space(&body[..start]),
        ))
    } else {
        let (index, symbol) = pattern.char_indices().next_back()?;
        if !is_bare_currency_symbol(symbol) {
            return None;
        }
        let start = if pattern[..index].ends_with('\\') {
            index - 1
        } else {
            index
        };
        Some((
            currency_code(&symbol.to_string(), None)?,
            without_one_space(&pattern[..start]),
        ))
    }
}

fn without_one_space(text: &str) -> &str {
    text.strip_suffix(' ').unwrap_or(text)
}

fn is_bare_currency_symbol(symbol: char) -> bool {
    matches!(symbol, '$' | '€' | '£' | '¥' | '￥' | '₩' | '₹')
}

/// Split `$SYM-LCID` into its symbol and hexadecimal locale id.
fn split_currency_locale(content: &str) -> (&str, Option<&str>) {
    content
        .rsplit_once('-')
        .map_or((content, None), |(symbol, lcid)| (symbol, Some(lcid)))
}

/// The Issue's symbol tables, then the closed ISO-code list.
fn currency_code(symbol: &str, lcid: Option<&str>) -> Option<&'static str> {
    const LCID_CURRENCIES: [(&str, &str, &str); 8] = [
        ("$", "409", "USD"),
        ("$", "404", "TWD"),
        ("$", "C04", "HKD"),
        ("$", "1004", "SGD"),
        ("$", "C09", "AUD"),
        ("$", "1009", "CAD"),
        ("¥", "411", "JPY"),
        ("¥", "804", "CNY"),
    ];
    const LITERAL_CURRENCIES: [(&str, &str); 9] = [
        ("US$", "USD"),
        ("NT$", "TWD"),
        ("HK$", "HKD"),
        ("A$", "AUD"),
        ("C$", "CAD"),
        ("€", "EUR"),
        ("£", "GBP"),
        ("₩", "KRW"),
        ("₹", "INR"),
    ];

    match symbol {
        "$" if lcid.is_none() => Some("USD"),
        "$" | "¥" | "￥" => {
            let lcid = lcid?;
            let symbol = if symbol == "￥" { "¥" } else { symbol };
            LCID_CURRENCIES
                .into_iter()
                .find(|(currency_symbol, currency_lcid, _)| {
                    *currency_symbol == symbol && lcid.eq_ignore_ascii_case(currency_lcid)
                })
                .map(|(_, _, code)| code)
        }
        _ => LITERAL_CURRENCIES
            .into_iter()
            .find(|(literal, _)| *literal == symbol)
            .map(|(_, code)| code)
            .or_else(|| {
                crate::CURRENCY_CODES
                    .into_iter()
                    .find(|known| *known == symbol)
            }),
    }
}

pub(crate) fn to_excel(format: &NumberFormat) -> String {
    let grouped = if format.thousands_separator {
        "#,##0"
    } else {
        "0"
    };
    let places = if format.decimals == 0 {
        String::new()
    } else {
        format!(".{}", "0".repeat(usize::from(format.decimals)))
    };
    let numeric = format!("{grouped}{places}");
    match &format.kind {
        StoredNumberFormatKind::Plain => numeric,
        StoredNumberFormatKind::Percent => format!("{numeric}%"),
        StoredNumberFormatKind::Currency { code } => format!("\"{code}\" {numeric}"),
        StoredNumberFormatKind::Time { pattern } => pattern.as_str().to_owned(),
    }
}

/// Excel's default 1900 date system shows `#####` for a negative time. The
/// exported value and elapsed format are unchanged, so this only discloses it.
/// One finding per workbook keeps the receipt bounded however many sheets,
/// columns or cells are affected.
pub(crate) fn negative_elapsed_findings(
    workbook: &SourceWorkbook,
    profile: OutputProfile,
) -> Vec<FidelityFinding> {
    let styles = workbook
        .sheets
        .iter()
        .any(|sheet| !sheet.layout.export_footer.is_empty())
        .then(|| output_styles(workbook, profile));
    let (mut first, mut cells, mut columns) = (None, 0, 0);
    for sheet in &workbook.sheets {
        let first_row = sheet.layout.rows_above_header as usize + usize::from(sheet.has_header) + 1;
        for (column, (row, count)) in negative_elapsed_columns(sheet, first_row, styles.as_deref())
        {
            first.get_or_insert_with(|| format!("{}!{}{row}", sheet.name, column_name(column)));
            (cells, columns) = (cells + count, columns + 1);
        }
    }
    first.into_iter().map(|location| FidelityFinding {
        category: FidelityCategory::NativeEquivalent,
        code: "xlsx_negative_elapsed_time".into(),
        location,
        message: format!("Excel shows ##### for {cells} negative elapsed-time cell(s) in {columns} column(s), the first at this location; the exported values and format are unchanged."),
        blocking: false,
    }).collect()
}

/// Per column: the first affected row and how many cells are affected.
fn negative_elapsed_columns(
    sheet: &SourceSheet,
    first_row: usize,
    styles: Option<&[CellStyle]>,
) -> BTreeMap<usize, (usize, usize)> {
    let mut columns = BTreeMap::new();
    let rows = sheet
        .rows
        .iter()
        .map(Vec::as_slice)
        .chain(std::iter::once(sheet.layout.export_footer.as_slice()));
    let cells = rows.enumerate().flat_map(|(offset, cells)| {
        cells
            .iter()
            .enumerate()
            .map(move |(column, cell)| (offset, column, cell))
    });
    for (offset, column, cell) in cells {
        let footer_styles = styles.filter(|_| offset == sheet.rows.len());
        if is_negative_elapsed(sheet, column, cell, footer_styles) {
            columns.entry(column).or_insert((first_row + offset, 0)).1 += 1;
        }
    }
    columns
}

fn is_negative_elapsed(
    sheet: &SourceSheet,
    column: usize,
    cell: &SourceCell,
    footer_styles: Option<&[CellStyle]>,
) -> bool {
    if !matches!(cell.value, SourceValue::Number { value } if value < 0.0) {
        return false;
    }
    let candidate = output_style(sheet, column, cell);
    let style = footer_styles.map_or(&candidate, |styles| {
        &styles[resolved_style_index(&candidate, (styles, DEFAULT_STYLE_INDEX))]
    });
    is_elapsed_format(style.number_format.as_deref())
}

pub(crate) fn is_elapsed_format(pattern: Option<&str>) -> bool {
    pattern
        .and_then(time_pattern)
        .is_some_and(TimeFormatPattern::is_elapsed)
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) enum NumberFormatKind {
    Number,
    Date,
    Time,
}

#[derive(Clone, Copy, PartialEq)]
enum Token {
    Number,
    Calendar,
    Month,
    ShortMonth,
    Hour,
    Second,
    Clock,
    Elapsed,
}

pub(crate) fn classify(pattern: Option<&str>) -> Result<NumberFormatKind, String> {
    inspect(pattern).map(|(kind, _)| kind)
}

/// One tokenizer supplies both classification and numeric condition inventory.
/// Digits in quoted display text, locale IDs and color IDs are not conditions.
pub(crate) fn inspect(pattern: Option<&str>) -> Result<(NumberFormatKind, Vec<String>), String> {
    let pattern = pattern.unwrap_or("");
    if pattern.is_empty() {
        return Ok((NumberFormatKind::Number, Vec::new()));
    }
    if pattern.len() > 4096 {
        return Err("Number format exceeds retained-style bound".into());
    }
    let mut conditions = Vec::new();
    let chars: Vec<char> = pattern.chars().collect();
    let mut sections = vec![Vec::new()];
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let token = match c {
            '"' => {
                i = literal_end(&chars, i + 1)?;
                None
            }
            '\\' | '_' | '*' => {
                i += 1;
                if i >= chars.len() {
                    return Err("Incomplete number-format escape/padding".into());
                }
                None
            }
            '[' => scan_bracket(&chars, &mut i, &mut conditions)?,
            ';' => {
                if sections.len() == 4 {
                    return Err("Number format exceeds four sections".into());
                }
                sections.push(Vec::new());
                None
            }
            '0' | '#' | '?' => Some(Token::Number),
            '@' | '.' | ',' | '/' | ':' | '%' | '+' | '-' | '(' | ')' | ' ' | '$' | '¥' | '￥'
            | '€' | '£' | '₩' | '₹' | '!' | '^' | '&' | '\'' | '~' | '{' | '}' | '=' | '<'
            | '>' => None,
            _ if c.is_ascii_alphabetic() => Some(alphabetic_token(
                &chars,
                &mut i,
                sections.last().and_then(|s| s.last()),
            )?),
            _ => return Err("Unknown number-format token".into()),
        };
        if let Some(token) = token {
            sections.last_mut().expect("one section").push(token);
        }
        i += 1;
    }
    uniform_kind(&sections, pattern).map(|kind| (kind, conditions))
}

fn alphabetic_token(
    chars: &[char],
    i: &mut usize,
    previous: Option<&Token>,
) -> Result<Token, String> {
    let rest = chars[*i..].iter().collect::<String>().to_ascii_lowercase();
    if rest.starts_with("general") {
        *i += 6;
        return Ok(Token::Number);
    }
    if rest.starts_with("am/pm") {
        *i += 4;
        return Ok(Token::Clock);
    }
    if rest.starts_with("a/p") {
        *i += 2;
        return Ok(Token::Clock);
    }
    let letter = chars[*i].to_ascii_lowercase();
    if letter == 'e' {
        if !matches!(chars.get(*i + 1), Some('+' | '-'))
            || !matches!(chars.get(*i + 2), Some('0' | '#' | '?'))
            || !matches!(previous, Some(Token::Number))
        {
            return Err("Unsupported scientific number-format token".into());
        }
        *i += 1;
        return Ok(Token::Number);
    }
    calendar_or_time_token(chars, i, letter)
}

fn calendar_or_time_token(chars: &[char], i: &mut usize, letter: char) -> Result<Token, String> {
    let start = *i;
    while chars
        .get(*i + 1)
        .is_some_and(|next| next.to_ascii_lowercase() == letter)
    {
        *i += 1;
    }
    let count = *i - start + 1;
    match (letter, count) {
        ('y' | 'd', 1..=4) => Ok(Token::Calendar),
        ('m', 1..=2) => Ok(Token::ShortMonth),
        ('m', 3..=5) => Ok(Token::Month),
        ('h', 1..=2) => Ok(Token::Hour),
        ('s', 1..=2) => Ok(Token::Second),
        _ => Err("Unknown number-format token".into()),
    }
}

fn scan_bracket(
    chars: &[char],
    i: &mut usize,
    conditions: &mut Vec<String>,
) -> Result<Option<Token>, String> {
    let start = *i + 1;
    *i = bracket_end(chars, start)?;
    bracket(&chars[start..*i].iter().collect::<String>(), conditions)
}

fn bracket_end(chars: &[char], mut i: usize) -> Result<usize, String> {
    while i < chars.len() && chars[i] != ']' {
        if chars[i] == '[' {
            return Err("Nested number-format bracket".into());
        }
        i += 1;
    }
    if i == chars.len() {
        return Err("Incomplete number-format bracket".into());
    }
    Ok(i)
}

fn literal_end(chars: &[char], mut i: usize) -> Result<usize, String> {
    while i < chars.len() && chars[i] != '"' {
        if chars[i] == '\\' {
            i += 1;
        }
        i += 1;
    }
    if i >= chars.len() {
        return Err("Incomplete number-format literal".into());
    }
    Ok(i)
}

fn uniform_kind(sections: &[Vec<Token>], pattern: &str) -> Result<NumberFormatKind, String> {
    // The bounded Work time vocabulary presents numeric day fractions.
    if time_pattern(pattern).is_some() {
        return Ok(NumberFormatKind::Number);
    }
    let first = section_kind(&sections[0]);
    if sections
        .iter()
        .take(3)
        .skip(1)
        .any(|s| section_kind(s) != first)
    {
        return Err("Mixed numeric number-format section types are unsupported".into());
    }
    Ok(first)
}

fn section_kind(tokens: &[Token]) -> NumberFormatKind {
    if tokens.contains(&Token::Elapsed) {
        return NumberFormatKind::Time;
    }
    let calendar = tokens.iter().enumerate().any(|(i, token)| {
        matches!(token, Token::Calendar | Token::Month)
            || (*token == Token::ShortMonth
                && i.checked_sub(1).and_then(|p| tokens.get(p)) != Some(&Token::Hour)
                && tokens.get(i + 1) != Some(&Token::Second))
    });
    if calendar {
        NumberFormatKind::Date
    } else if tokens.iter().any(|t| {
        matches!(
            t,
            Token::Hour | Token::Second | Token::Clock | Token::ShortMonth
        )
    }) {
        NumberFormatKind::Time
    } else {
        NumberFormatKind::Number
    }
}

fn bracket(content: &str, conditions: &mut Vec<String>) -> Result<Option<Token>, String> {
    let lower = content.to_ascii_lowercase();
    if matches!(lower.as_str(), "h" | "hh" | "m" | "mm" | "s" | "ss") {
        return Ok(Some(Token::Elapsed));
    }
    if matches!(
        lower.as_str(),
        "black" | "blue" | "cyan" | "green" | "magenta" | "red" | "white" | "yellow"
    ) || lower
        .strip_prefix("color")
        .and_then(|v| v.parse::<u8>().ok())
        .is_some_and(|n| (1..=56).contains(&n))
    {
        return Ok(None);
    }
    if let Some(value) = ["<=", ">=", "<>", "=", "<", ">"]
        .iter()
        .find_map(|op| lower.strip_prefix(op))
    {
        if valid_condition_operand(value) {
            conditions.push(value.to_owned());
            return Ok(None);
        }
    }
    if content.strip_prefix('$').is_some_and(is_literal_currency) {
        return Ok(None);
    }
    Err("Unknown number-format bracket".into())
}

fn valid_condition_operand(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'+' | b'-' | b'.' | b'e'))
        && value.parse::<f64>().is_ok_and(f64::is_finite)
}

fn is_literal_currency(currency: &str) -> bool {
    let (symbol, locale) = currency
        .rsplit_once('-')
        .map_or((currency, None), |(a, b)| (a, Some(b)));
    // Currency text is retained presentation, not a currency identity.
    // The enclosing style bound also bounds this uninterpreted component.
    let literal_symbol = symbol
        .chars()
        .all(|c| !c.is_control() && !matches!(c, '[' | ']' | '"' | '\\' | ';' | '_' | '*' | '-'));
    let known_locale = locale
        .is_none_or(|v| !v.is_empty() && v.len() <= 8 && v.bytes().all(|b| b.is_ascii_hexdigit()));
    literal_symbol && known_locale && (!symbol.is_empty() || locale.is_some())
}

#[cfg(test)]
mod tests;
