use std::collections::BTreeMap;

use tachiko_semantic_core::{ColumnRef, CriterionKey, Value};

use super::ColumnCache;
use crate::evaluation::lookup_tests::lookup_fixture;

#[test]
fn single_lookup_index_leaves_text_key_pool_empty() {
    let mut document = lookup_fixture(1, None);
    document
        .entities
        .get_mut("row-0000")
        .unwrap()
        .fields
        .insert("key".into(), Value::Text("First".into()));
    let column = ColumnRef::new("table", "key");
    let mut cache = ColumnCache::default();
    let (index, error) = cache.lookup_index(&document, &BTreeMap::new(), &column, Some((1, 1)));
    assert!(error.is_none());
    assert!(index.get(&CriterionKey::Text("first".into())).is_some());
    assert!(cache.lookup_text_keys.is_empty());
}

#[test]
fn overlapping_finite_lookup_spans_share_text_keys() {
    let mut document = lookup_fixture(3, None);
    for (row, key) in [
        ("row-0000", "First"),
        ("row-0001", "Shared"),
        ("row-0002", "Last"),
    ] {
        document
            .entities
            .get_mut(row)
            .unwrap()
            .fields
            .insert("key".into(), Value::Text(key.into()));
    }
    let column = ColumnRef::new("table", "key");
    let values = BTreeMap::new();
    let mut cache = ColumnCache::default();
    let mut text_pointer = |rows| {
        let (index, error) = cache.lookup_index(&document, &values, &column, Some(rows));
        assert!(error.is_none());
        let (text, _) = index.text.get_key_value("shared").unwrap();
        text.as_ptr()
    };
    assert_eq!(text_pointer((1, 2)), text_pointer((2, 3)));
}
