use std::cmp::Ordering;
use std::collections::{BTreeMap, hash_map::DefaultHasher};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use super::{DocumentId, FieldId};

fn hash_of<T: Hash + ?Sized>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

#[test]
fn ids_serialize_and_deserialize_as_the_same_text() {
    for text in [
        "plain",
        "quote\" backslash\\ and tab\t",
        "newline\n line\u{1}",
        "欄位一 ❤ データ",
    ] {
        let expected = serde_json::to_string(text).expect("serialized text");
        let id = DocumentId::from(text);
        assert_eq!(serde_json::to_string(&id).expect("serialized id"), expected);

        let decoded: DocumentId = serde_json::from_str(&expected).expect("deserialized id");
        assert_eq!(decoded, id);
        assert_eq!(decoded.as_str(), text);
    }
}

#[test]
fn a_number_deserializes_into_an_id_with_the_text_error() {
    let text_error = serde_json::from_str::<String>("7").expect_err("number is not text");
    let id_error = serde_json::from_str::<DocumentId>("7").expect_err("number is not an id");
    assert_eq!(id_error.to_string(), text_error.to_string());
}

#[test]
fn clones_share_their_text_and_compare_like_it() {
    let id = FieldId::from("amount");
    let other = id.clone();
    assert!(Arc::ptr_eq(&id.0, &other.0));

    assert_eq!(id, other);
    assert_eq!(id, FieldId::from("amount"));
    assert_ne!(id, FieldId::from("total"));
    assert_eq!(id.cmp(&other), Ordering::Equal);
    assert_eq!(id.as_str().cmp("total"), id.cmp(&FieldId::from("total")));
    assert_eq!(hash_of(&id), hash_of(id.as_str()));
}

#[test]
fn a_btree_map_looks_up_ids_by_text() {
    let mut values = BTreeMap::new();
    values.insert(FieldId::from("amount"), 1);
    assert_eq!(values.get("amount"), Some(&1));
    assert_eq!(values.get("total"), None);
}
