use super::{FormatError, invalid_representation, utf8};

pub(super) fn collect_records(
    path: &str,
    bytes: &[u8],
    records: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), FormatError> {
    if bytes.is_empty() {
        return Ok(());
    }
    let source = utf8(path, bytes)?;
    let lines =
        source
            .strip_suffix('\n')
            .ok_or_else(|| FormatError::InvalidRoProjectRepresentation {
                message: format!("nonempty entity input '{path}' must end with one LF"),
            })?;
    for (index, record) in lines.split('\n').enumerate() {
        if record.is_empty() {
            return invalid_representation(format!(
                "entity input '{path}' contains a blank JSONL record"
            ));
        }
        records.push((format!("{path}:{}", index + 1), record.as_bytes().to_vec()));
    }
    Ok(())
}
