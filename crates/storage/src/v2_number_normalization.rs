use serde_json::Number;

use super::FormatError;

pub(super) fn normalize_number(number: &mut Number) -> Result<(), FormatError> {
    let token = number.to_string();
    let parsed = token
        .parse::<f64>()
        .map_err(|_| FormatError::InvalidRepresentation {
            message: format!("number token '{token}' cannot be converted to binary64"),
            source: None,
        })?;
    if !parsed.is_finite() {
        return Err(FormatError::InvalidRepresentation {
            message: format!("number token '{token}' converts to a non-finite binary64 value"),
            source: None,
        });
    }
    let parsed = if parsed == 0.0 { 0.0 } else { parsed };
    *number = Number::from_f64(parsed).ok_or_else(|| FormatError::InvalidRepresentation {
        message: format!("number token '{token}' cannot be represented as finite binary64"),
        source: None,
    })?;
    Ok(())
}
