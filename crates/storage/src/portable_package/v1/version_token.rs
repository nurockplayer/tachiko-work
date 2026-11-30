pub(super) fn is_lexical_positive_integer(token: &str) -> bool {
    !token.is_empty() && !token.starts_with('0') && token.bytes().all(|byte| byte.is_ascii_digit())
}
