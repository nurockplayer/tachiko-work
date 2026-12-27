//! Public parser compatibility for #1429.
use tachiko_merge_engine::{ConflictKind, SemanticConflictContract};

#[test]
fn parse_keeps_the_existing_wire_vocabulary_and_errors() {
    let contract = "tachiko.semantic-conflict/v1";
    assert_eq!(contract.parse(), Ok(SemanticConflictContract::V1));
    assert_eq!(
        SemanticConflictContract::try_from(contract),
        contract.parse()
    );
    for (token, kind) in [
        ("concurrent_addition", ConflictKind::ConcurrentAddition),
        ("delete_modify", ConflictKind::DeleteModify),
        ("concurrent_change", ConflictKind::ConcurrentChange),
    ] {
        assert_eq!(token.parse(), Ok(kind));
        assert_eq!(ConflictKind::try_from(token), token.parse());
    }
    for token in [
        "",
        "tachiko.semantic-conflict/v2",
        "tachiko.semantic-conflict/v1 ",
    ] {
        let error = SemanticConflictContract::try_from(token).unwrap_err();
        assert_eq!(token.parse::<SemanticConflictContract>(), Err(error));
    }
    for token in [
        "",
        "DELETE_MODIFY",
        " delete_modify",
        "positional_order_change",
    ] {
        let error = ConflictKind::try_from(token).unwrap_err();
        assert_eq!(token.parse::<ConflictKind>(), Err(error));
    }
}
