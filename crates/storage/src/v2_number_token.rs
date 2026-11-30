pub(super) fn quoted_string_end(bytes: &[u8], start: usize) -> usize {
    let mut index = start + 1;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index = (index + 2).min(bytes.len()),
            b'"' => return index + 1,
            _ => index += 1,
        }
    }
    index
}

pub(super) fn number_token_end(bytes: &[u8], start: usize) -> usize {
    let mut index = start + 1;
    while index < bytes.len()
        && matches!(bytes[index], b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
    {
        index += 1;
    }
    index
}
