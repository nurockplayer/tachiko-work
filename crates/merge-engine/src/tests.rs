use super::{ConflictKind, SemanticConflictContract};

#[test]
fn unsupported_conflict_tokens_keep_their_error_text() {
    assert_eq!(
        "tachiko.semantic-conflict/v2"
            .parse::<SemanticConflictContract>()
            .unwrap_err()
            .to_string(),
        "unsupported semantic conflict contract 'tachiko.semantic-conflict/v2'"
    );
    assert_eq!(
        "positional_order_change"
            .parse::<ConflictKind>()
            .unwrap_err()
            .to_string(),
        "unsupported semantic conflict kind 'positional_order_change'"
    );
}

#[test]
fn conflict_kind_ranks_match_semantic_conflict_v1() {
    assert_eq!(ConflictKind::ConcurrentAddition.canonical_rank(), 0);
    assert_eq!(ConflictKind::DeleteModify.canonical_rank(), 1);
    assert_eq!(ConflictKind::ConcurrentChange.canonical_rank(), 2);
}
