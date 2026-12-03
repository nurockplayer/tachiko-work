use serde_json::json;
use tachiko_storage::{decode_portable_package_v1, decode_roproj_current};
use tachiko_workspace_engine::{
    CanonicalDirectFact, ConflictFacetV2, ConflictKind, FieldType, SEMANTIC_CONFLICT_V2,
    WorkspaceMergeOutcomeV2, canonical_delta, merge_documents_v2,
};

use super::{
    DesignerRuntime, Document, Json, Number, Value, assert_range, call, checked, fixture_document,
    geometry, numbered_rows, request, revision, rows, runtime, write_formula,
};

fn quantities(count: u32) -> Document {
    let mut document = fixture_document();
    numbered_rows(&mut document, count);
    for (index, value) in [5.0, 1.0, 4.0, 2.0, 3.0].into_iter().enumerate() {
        document
            .entities
            .get_mut(format!("r{}", index + 1).as_str())
            .unwrap()
            .fields
            .insert("qty".into(), Value::Number(Number::new(value).unwrap()));
    }
    document
}

fn sort_request() -> Json {
    json!({"type": "sort_table", "collection": "Items", "sort": [{"field": "qty", "direction": "asc"}]})
}

fn portable(current: Option<&DesignerRuntime>) -> Vec<u8> {
    current
        .unwrap()
        .export_portable_ro(&revision(current))
        .unwrap()
        .bytes
}

fn saved_document(current: Option<&DesignerRuntime>) -> Document {
    decode_roproj_current(
        decode_portable_package_v1(&portable(current))
            .unwrap()
            .tree(),
    )
    .unwrap()
}

#[test]
fn sort_publishes_once_recalculates_reopens_and_undoes() {
    for with_range in [false, true] {
        let mut current = Some(runtime(quantities(5)));
        let stored = rows(&mut current, &json!({}));
        let sorted = ["r2", "r4", "r5", "r3", "r1"];
        if with_range {
            write_formula(&mut current, "r1", "=SUM(B2:B4)", geometry(&stored));
            assert_range(&mut current, "SUM(B2:B4)", 10);
        }
        let before = if with_range { 1 } else { 0 };
        let publication = checked(&mut current, sort_request());
        assert_eq!(publication["base_revision"], format!("resident/{before}"));
        assert_eq!(
            publication["resulting_revision"],
            format!("resident/{}", before + 1)
        );
        assert_eq!(rows(&mut current, &json!({})), sorted);
        if with_range {
            assert_range(&mut current, "SUM(B2:B4)", 6);
        }

        let bytes = portable(current.as_ref());
        let package = decode_portable_package_v1(&bytes).unwrap();
        let manifest: Json = serde_json::from_slice(package.tree().files()[0].bytes()).unwrap();
        assert_eq!(manifest["format_version"], if with_range { 4 } else { 3 });
        let mut reopened = None;
        tachiko_designer_runtime::open_portable_ro(
            &mut reopened,
            &bytes,
            "00000000-0000-4000-8000-000000000980",
        )
        .unwrap();
        assert_eq!(rows(&mut reopened, &json!({})), sorted);
        if with_range {
            assert_range(&mut reopened, "SUM(B2:B4)", 6);
        }

        checked(&mut current, json!({"type": "undo"}));
        assert_eq!(rows(&mut current, &json!({})), stored);
        if with_range {
            assert_range(&mut current, "SUM(B2:B4)", 10);
        }
    }
}

#[test]
fn sort_with_filter_keeps_hidden_rows_in_their_slots_and_in_ranges() {
    let mut current = Some(runtime(quantities(5)));
    let stored = rows(&mut current, &json!({}));
    write_formula(&mut current, "r1", "=SUM(B2:B4)", geometry(&stored));
    let filters = json!([{"kind": "display_in", "field": "name", "values": ["r1", "r4", "r5"]}]);
    let mut sort = sort_request();
    sort["filters"] = filters.clone();
    checked(&mut current, sort);
    assert_eq!(
        rows(&mut current, &json!({"filters": filters})),
        ["r4", "r5", "r1"]
    );
    assert_eq!(
        rows(&mut current, &json!({})),
        ["r4", "r2", "r3", "r5", "r1"]
    );
    assert_range(&mut current, "SUM(B2:B4)", 7);
}

#[test]
fn sort_uses_view_key_order_with_blanks_last_and_stable_ties() {
    let mut document = quantities(6);
    document
        .schemas
        .get_mut("Items")
        .unwrap()
        .fields
        .get_mut("qty")
        .unwrap()
        .required = false;
    for id in ["r1", "r3", "r5"] {
        document.entities.get_mut(id).unwrap().fields.remove("qty");
    }
    document
        .entities
        .get_mut("r3")
        .unwrap()
        .fields
        .insert("price".into(), Value::Number(Number::new(1.0).unwrap()));
    let mut current = Some(runtime(document));
    let sort =
        json!([{"field": "qty", "direction": "desc"}, {"field": "price", "direction": "asc"}]);
    let before = revision(current.as_ref());
    let expected = ["r6", "r4", "r2", "r3", "r1", "r5"];
    assert_eq!(rows(&mut current, &json!({"sort": sort})), expected);
    assert_eq!(
        rows(&mut current, &json!({})),
        ["r1", "r2", "r3", "r4", "r5", "r6"]
    );
    assert_eq!(revision(current.as_ref()), before);
    checked(
        &mut current,
        json!({"type": "sort_table", "collection": "Items", "sort": sort}),
    );
    assert_eq!(rows(&mut current, &json!({})), expected);
}

#[test]
fn sort_that_moves_a_formula_into_its_own_range_refuses_atomically() {
    let mut document = quantities(6);
    let qty = document
        .schemas
        .get_mut("Items")
        .unwrap()
        .fields
        .get_mut("qty")
        .unwrap();
    qty.field_type = FieldType::Auto;
    qty.required = false;
    let mut current = Some(runtime(document));
    let stored = rows(&mut current, &json!({}));
    let mut translate = request("SUM(B2:B6)");
    translate["row_entity_id"] = "r6".into();
    translate["target_field_id"] = "qty".into();
    translate["geometry"] = geometry(&stored);
    let translated = checked(&mut current, translate);
    checked(
        &mut current,
        json!({"type": "formula_update", "target": {"entity": "r6", "field": "qty"}, "source": translated["source"]}),
    );
    let query = json!({"type": "query_fields", "fields": [{"entity": "r6", "field": "qty"}]});
    assert_eq!(
        checked(&mut current, query.clone())["fields"][0]["calculated"]["value"].as_f64(),
        Some(15.0)
    );
    let before = revision(current.as_ref());
    let saved = portable(current.as_ref());
    let mut sort = sort_request();
    sort["expected_revision"] = before.clone().into();
    sort["sort"][0]["direction"] = "desc".into();
    let reply = call(&mut current, &sort);
    assert_eq!(reply["error"]["code"], "formula_cycle", "{reply}");
    assert_eq!(revision(current.as_ref()), before);
    assert_eq!(rows(&mut current, &json!({})), stored);
    assert_eq!(portable(current.as_ref()), saved);
    assert_eq!(
        checked(&mut current, query)["fields"][0]["calculated"]["value"].as_f64(),
        Some(15.0)
    );
}

#[test]
fn sort_delta_is_rank_only_and_conflicts_with_a_concurrent_range_edit() {
    let mut current = Some(runtime(quantities(5)));
    let stored = rows(&mut current, &json!({}));
    write_formula(&mut current, "r1", "=SUM(B2:B4)", geometry(&stored));
    let base = saved_document(current.as_ref());
    checked(&mut current, sort_request());
    let sorted = saved_document(current.as_ref());
    let delta = canonical_delta("tachiko.semantic-delta/v2", &base, &sorted).unwrap();
    assert_eq!(delta.facts().len(), 5);
    assert!(
        delta
            .facts()
            .iter()
            .all(|fact| matches!(fact, CanonicalDirectFact::EntityRankChanged { .. }))
    );

    let mut current = Some(runtime(base.clone()));
    write_formula(&mut current, "r1", "=SUM(B2:B5)", geometry(&stored));
    let edited = saved_document(current.as_ref());
    for (left, right) in [(&sorted, &edited), (&edited, &sorted)] {
        let WorkspaceMergeOutcomeV2::Conflicted(conflicts) =
            merge_documents_v2(SEMANTIC_CONFLICT_V2, &base, left, right).unwrap()
        else {
            panic!("stored sort and positional range edit must conflict");
        };
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].kind(), ConflictKind::PositionalOrderChange);
    }
}

#[test]
fn divergent_stored_sorts_conflict_on_row_rank() {
    let mut current = Some(runtime(quantities(5)));
    checked(
        &mut current,
        json!({"type": "sort_table", "collection": "Items", "sort": [{"field": "name", "direction": "asc"}]}),
    );
    let base = saved_document(current.as_ref());
    let mut ascending = Some(runtime(base.clone()));
    let mut descending = Some(runtime(base.clone()));
    let mut descending_sort = sort_request();
    descending_sort["sort"][0]["direction"] = "desc".into();
    checked(&mut ascending, sort_request());
    checked(&mut descending, descending_sort);
    assert_eq!(
        rows(&mut ascending, &json!({})),
        ["r2", "r4", "r5", "r3", "r1"]
    );
    assert_eq!(
        rows(&mut descending, &json!({})),
        ["r1", "r3", "r5", "r4", "r2"]
    );

    let left = saved_document(ascending.as_ref());
    let right = saved_document(descending.as_ref());
    let WorkspaceMergeOutcomeV2::Conflicted(conflicts) =
        merge_documents_v2(SEMANTIC_CONFLICT_V2, &base, &left, &right).unwrap()
    else {
        panic!(
            "divergent stored sorts must conflict when they assign unequal ranks to the same row"
        );
    };
    assert!(conflicts.iter().any(|conflict| {
        conflict.kind() == ConflictKind::ConcurrentChange
            && conflict.facet() == ConflictFacetV2::Rank
    }));
}
