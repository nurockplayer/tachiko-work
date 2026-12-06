use serde_json::json;

use super::{
    DesignerRuntime, Document, Json, Number, Value, auto_total_document, call, fixture_document,
    request,
};

#[path = "stored_sort.rs"]
mod stored_sort;

fn runtime(document: Document) -> DesignerRuntime {
    DesignerRuntime::from_document(document, "00000000-0000-4000-8000-000000000979").unwrap()
}

fn revision(runtime: Option<&DesignerRuntime>) -> String {
    runtime.unwrap().observe_occurrence().revision
}

fn checked(runtime: &mut Option<DesignerRuntime>, mut req: Json) -> Json {
    req["expected_revision"] = revision(runtime.as_ref()).into();
    let reply = call(runtime, &req);
    assert_eq!(reply["status"], "ok", "{req}: {reply}");
    reply["response"]["payload"].clone()
}

fn numbered_rows(document: &mut Document, count: u32) {
    for index in 1..=count {
        let id = format!("r{index}");
        let mut row = document.entities["r1"].clone();
        row.id = id.as_str().into();
        row.key = id.as_str().into();
        row.fields.insert("name".into(), Value::Text(id.clone()));
        row.fields.insert(
            "qty".into(),
            Value::Number(Number::new(f64::from(index)).unwrap()),
        );
        document.entities.insert(id.into(), row);
    }
}

fn geometry(rows: &[String]) -> Json {
    json!({"header_row": 1, "rows": rows, "columns": ["name", "qty", "price", "total"]})
}

fn write_formula(runtime: &mut Option<DesignerRuntime>, row: &str, text: &str, geometry: Json) {
    let mut req = request(text.strip_prefix('=').unwrap());
    req["row_entity_id"] = row.into();
    req["geometry"] = geometry;
    let translated = checked(runtime, req);
    checked(
        runtime,
        json!({
            "type": "formula_update", "target": {"entity": row, "field": "total"}, "source": translated["source"],
        }),
    );
}

fn field_value(runtime: &mut Option<DesignerRuntime>, row: &str) -> Json {
    checked(
        runtime,
        json!({
            "type": "query_fields", "fields": [{"entity": row, "field": "total"}],
        }),
    )["fields"][0]["calculated"]
        .clone()
}

fn render(runtime: &mut Option<DesignerRuntime>, row: &str, rows: &[String]) -> Json {
    checked(
        runtime,
        json!({
            "type": "render_a1_formula", "collection_id": "Items", "row_entity_id": row,
            "target_field_id": "total", "geometry": geometry(rows),
        }),
    )["source"]
        .clone()
}

fn rows(runtime: &mut Option<DesignerRuntime>, view: &Json) -> Vec<String> {
    checked(runtime, json!({
        "type": "query_table_window", "collection": "Items", "start": 0, "count": 16, "view": view,
    }))["rows"].as_array().unwrap().iter().map(|row| row["id"].as_str().unwrap().to_owned()).collect()
}

fn edit_qty(runtime: &mut Option<DesignerRuntime>, row: &str, value: &str) {
    checked(
        runtime,
        json!({
            "type": "edit_cells", "edits": [{
                "target": {"entity": row, "field": "qty"}, "input": {"kind": "number", "input": value},
            }],
        }),
    );
}

#[test]
fn empty_positional_ranges_follow_excel() {
    let mut document = auto_total_document();
    numbered_rows(&mut document, 4);
    document
        .schemas
        .get_mut("Items")
        .unwrap()
        .fields
        .get_mut("qty")
        .unwrap()
        .required = false;
    for row in ["r1", "r2", "r3"] {
        document.entities.get_mut(row).unwrap().fields.remove("qty");
    }
    let mut runtime = Some(runtime(document));
    let stored = rows(&mut runtime, &json!({}));
    for formula in ["MIN(B2:B4)", "MAX(B2:B4)", "SUM(B2:B4)", "COUNT(B2:B4)"] {
        write_formula(
            &mut runtime,
            "r4",
            &format!("={formula}"),
            geometry(&stored),
        );
        assert_eq!(field_value(&mut runtime, "r4")["value"].as_f64(), Some(0.0));
    }
    write_formula(&mut runtime, "r4", "=AVERAGE(B2:B4)", geometry(&stored));
    assert_eq!(
        field_value(&mut runtime, "r4"),
        json!({"status": "failure", "code": "division_by_zero", "message": "#DIV/0!"})
    );
}

#[test]
fn typed_range_publishes_and_renders_through_the_wire() {
    let mut document = fixture_document();
    numbered_rows(&mut document, 5);
    let mut runtime = Some(runtime(document));
    let stored = rows(&mut runtime, &json!({}));
    write_formula(&mut runtime, "r1", "=SUM(B2:B4)", geometry(&stored));
    write_formula(&mut runtime, "r2", "=AVERAGE(B3:B6)", geometry(&stored));
    assert_eq!(field_value(&mut runtime, "r1")["value"].as_f64(), Some(6.0));
    assert_eq!(field_value(&mut runtime, "r2")["value"].as_f64(), Some(3.5));
    assert_eq!(render(&mut runtime, "r1", &stored), "SUM(B2:B4)");

    edit_qty(&mut runtime, "r2", "10");
    assert_eq!(
        field_value(&mut runtime, "r1")["value"].as_f64(),
        Some(14.0)
    );
    edit_qty(&mut runtime, "r5", "50");
    assert_eq!(
        field_value(&mut runtime, "r1")["value"].as_f64(),
        Some(14.0)
    );
    assert_eq!(
        field_value(&mut runtime, "r2")["value"].as_f64(),
        Some(16.75)
    );
    checked(&mut runtime, json!({"type": "undo"}));
    assert_eq!(field_value(&mut runtime, "r2")["value"].as_f64(), Some(5.5));

    let view = rows(
        &mut runtime,
        &json!({
            "sort": [{"field":"name","direction":"desc"}],
            "filters": [{"kind":"display_in","field":"name","values":["r1","r3","r4","r5"]}]
        }),
    );
    assert_eq!(view, ["r5", "r4", "r3", "r1"]);
    assert_eq!(
        field_value(&mut runtime, "r1")["value"].as_f64(),
        Some(14.0)
    );
    assert_eq!(render(&mut runtime, "r1", &view), "SUM(B2:B4)");

    let mut cycle = request("SUM(B2:B4)");
    cycle["expected_revision"] = revision(runtime.as_ref()).into();
    cycle["target_field_id"] = "qty".into();
    cycle["geometry"] = geometry(&stored);
    super::refused(&mut runtime, &cycle, "formula_cycle");
    assert_eq!(
        field_value(&mut runtime, "r1")["value"].as_f64(),
        Some(14.0)
    );

    let current = revision(runtime.as_ref());
    let saved = runtime
        .as_ref()
        .unwrap()
        .export_project_v3(&current)
        .unwrap();
    let mut reopened = None;
    tachiko_designer_runtime::open_project(
        &mut reopened,
        &saved.bytes,
        "00000000-0000-4000-8000-000000000980",
    )
    .unwrap();
    assert_eq!(render(&mut reopened, "r1", &stored), "SUM(B2:B4)");
    edit_qty(&mut reopened, "r2", "2");
    assert_eq!(
        field_value(&mut reopened, "r1")["value"].as_f64(),
        Some(6.0)
    );
}

fn insert(runtime: &mut Option<DesignerRuntime>, before: Option<&str>, number: &str) {
    let mut request = json!({
        "type": "insert_row", "collection": "Items",
        "initializers": [
            {"field": "name", "input": {"kind":"text","value":""}},
            {"field": "qty", "input": {"kind":"number","input":number}},
            {"field": "price", "input": {"kind":"number","input":"0"}},
            {"field": "total", "input": {"kind":"number","input":"0"}},
        ],
    });
    if let Some(before) = before {
        request["position"] = json!({"before": before});
    }
    checked(runtime, request);
}

#[test]
fn recommitting_a_whole_column_lookup_keeps_appended_rows_visible() {
    assert_lookup_recommit(
        "LOOKUP(999,[items.qty:column],[items.price:column],42)",
        47.0,
    );
}

#[test]
fn recommitting_a_full_height_positional_lookup_excludes_appended_rows() {
    assert_lookup_recommit(
        "LOOKUP(999,[items.qty:column:1:3],[items.price:column:1:3],42)",
        42.0,
    );
}

fn assert_lookup_recommit(source: &str, expected: f64) {
    let mut runtime = Some(runtime(fixture_document()));
    checked(
        &mut runtime,
        json!({
            "type": "formula_update", "target": {"entity": "r2", "field": "total"},
            "source": source,
        }),
    );
    let stored = rows(&mut runtime, &json!({}));
    let displayed = render(&mut runtime, "r2", &stored);
    let mut translate = request(displayed.as_str().unwrap());
    translate["geometry"] = geometry(&stored);
    let translated = checked(&mut runtime, translate);
    let prior = revision(runtime.as_ref());
    let recommit = call(
        &mut runtime,
        &json!({
            "type": "formula_update", "expected_revision": prior,
            "target": {"entity": "r2", "field": "total"}, "source": translated["source"],
        }),
    );

    checked(
        &mut runtime,
        json!({
            "type": "insert_row", "collection": "Items",
            "initializers": [
                {"field": "name", "input": {"kind": "text", "value": ""}},
                {"field": "qty", "input": {"kind": "number", "input": "999"}},
                {"field": "price", "input": {"kind": "number", "input": "47"}},
                {"field": "total", "input": {"kind": "number", "input": "0"}},
            ],
        }),
    );
    assert_eq!(
        field_value(&mut runtime, "r2")["value"].as_f64(),
        Some(expected)
    );
    assert_eq!(recommit["error"]["code"], "no_change", "{recommit}");
}

fn assert_range(runtime: &mut Option<DesignerRuntime>, text: &str, value: u32) {
    let stored = rows(runtime, &json!({}));
    assert_eq!(render(runtime, "r1", &stored), text);
    assert_eq!(
        field_value(runtime, "r1")["value"].as_f64(),
        Some(f64::from(value))
    );
}

#[test]
fn rows_join_a_range_that_extends_past_the_table() {
    for (before, formula) in [(None, "SUM(B2:B10)"), (Some("r3"), "SUM(B2:B11)")] {
        let mut document = fixture_document();
        numbered_rows(&mut document, 5);
        for id in ["r1", "r2", "r3", "r4", "r5"] {
            document.entities.get_mut(id).unwrap().rank =
                Some(tachiko_workspace_engine::RowRank::new(id).unwrap());
        }
        let mut current = Some(runtime(document));
        let stored = rows(&mut current, &json!({}));
        write_formula(&mut current, "r1", "=SUM(B2:B10)", geometry(&stored));
        assert_range(&mut current, "SUM(B2:B10)", 15);

        insert(&mut current, before, "7");
        assert_range(&mut current, formula, 22);
        if before.is_none() {
            let saved = current
                .as_ref()
                .unwrap()
                .export_project_v3(&revision(current.as_ref()))
                .unwrap();
            let mut reopened = None;
            tachiko_designer_runtime::open_project(
                &mut reopened,
                &saved.bytes,
                "00000000-0000-4000-8000-000000000980",
            )
            .unwrap();
            assert_range(&mut reopened, formula, 22);
        }
        checked(&mut current, json!({"type": "undo"}));
        assert_range(&mut current, "SUM(B2:B10)", 15);
    }
}

#[test]
fn row_changes_rewrite_bounds_atomically_and_undo_restores_them() {
    let mut document = fixture_document();
    numbered_rows(&mut document, 3);
    let mut runtime = Some(runtime(document));
    let stored = rows(&mut runtime, &json!({}));
    write_formula(&mut runtime, "r1", "=SUM(B3:B4)", geometry(&stored));
    insert(&mut runtime, None, "100");
    assert_range(&mut runtime, "SUM(B3:B4)", 5);
    insert(&mut runtime, Some("r2"), "50");
    assert_range(&mut runtime, "SUM(B4:B5)", 5);
    insert(&mut runtime, Some("r3"), "10");
    assert_range(&mut runtime, "SUM(B4:B6)", 15);
    let stored = rows(&mut runtime, &json!({}));
    checked(
        &mut runtime,
        json!({
            "type": "remove_table_rows", "collection": "Items", "entities": [&stored[1], "r2"],
        }),
    );
    assert_range(&mut runtime, "SUM(B3:B4)", 13);
    checked(&mut runtime, json!({"type": "undo"}));
    assert_range(&mut runtime, "SUM(B4:B6)", 15);
}

#[test]
fn deleting_an_entire_range_obeys_destination_type() {
    for (document, auto) in [(fixture_document(), false), (auto_total_document(), true)] {
        let mut runtime = Some(runtime(document));
        let stored = rows(&mut runtime, &json!({}));
        write_formula(&mut runtime, "r1", "=SUM(B3:B4)", geometry(&stored));
        let prior = revision(runtime.as_ref());
        let reply = call(
            &mut runtime,
            &json!({
                "type":"remove_table_rows","expected_revision":prior,"collection":"Items","entities":["r2","r3"],
            }),
        );
        if auto {
            assert_eq!(reply["status"], "ok", "{reply}");
            assert_eq!(field_value(&mut runtime, "r1")["message"], "#REF!");
            assert_eq!(render(&mut runtime, "r1", &["r1".to_owned()]), "#REF!");
            checked(&mut runtime, json!({"type": "undo"}));
        } else {
            assert_eq!(reply["status"], "error", "{reply}");
            assert_eq!(revision(runtime.as_ref()), prior);
            assert_eq!(rows(&mut runtime, &json!({})), stored);
        }
        assert_range(&mut runtime, "SUM(B3:B4)", 4);
    }
}

#[test]
fn finite_exact_lookup_spellings_bind_and_calculate() {
    let mut document = auto_total_document();
    numbered_rows(&mut document, 3);
    let mut runtime = Some(runtime(document));
    let stored = rows(&mut runtime, &json!({}));
    for (entity, formula) in [
        ("r1", "=VLOOKUP(2,B2:C3,2,FALSE)"),
        ("r2", "=XLOOKUP(2,B2:B3,C2:C3)"),
        ("r3", "=INDEX(C2:C3,MATCH(2,B2:B3,0))"),
    ] {
        write_formula(&mut runtime, entity, formula, geometry(&stored));
        assert_eq!(
            field_value(&mut runtime, entity)["value"].as_f64(),
            Some(2.0)
        );
        assert_eq!(
            render(&mut runtime, entity, &stored),
            "INDEX($C$2:$C$3,MATCH(2,$B$2:$B$3,0))"
        );
    }
}

fn assert_lookup_span(
    runtime: &mut Option<DesignerRuntime>,
    (first, last): (u32, u32),
    value: &Json,
) {
    let stored = rows(runtime, &json!({}));
    assert_eq!(
        render(runtime, "r1", &stored),
        format!("INDEX($C${first}:$C${last},MATCH(999,$B${first}:$B${last},0))")
    );
    assert_eq!(&field_value(runtime, "r1"), value);
}

#[test]
fn finite_exact_lookup_follows_row_edits_and_undo() {
    let mut document = auto_total_document();
    numbered_rows(&mut document, 4);
    let mut runtime = Some(runtime(document));
    let stored = rows(&mut runtime, &json!({}));
    let miss = json!({"status": "failure", "code": "lookup_missing_key", "message": "#N/A"});
    write_formula(
        &mut runtime,
        "r1",
        "=VLOOKUP(999,B2:C4,2,FALSE)",
        geometry(&stored),
    );
    insert(&mut runtime, None, "999");
    assert_lookup_span(&mut runtime, (2, 4), &miss);
    insert(&mut runtime, Some("r1"), "999");
    assert_lookup_span(&mut runtime, (3, 5), &miss);
    insert(&mut runtime, Some("r2"), "999");
    let hit = field_value(&mut runtime, "r1");
    assert_eq!(hit["value"].as_f64(), Some(0.0));
    assert_lookup_span(&mut runtime, (3, 6), &hit);

    let stored = rows(&mut runtime, &json!({}));
    checked(
        &mut runtime,
        json!({"type": "remove_table_rows", "collection": "Items", "entities": [&stored[2]]}),
    );
    assert_lookup_span(&mut runtime, (3, 5), &miss);
    checked(&mut runtime, json!({"type": "undo"}));
    assert_lookup_span(&mut runtime, (3, 6), &hit);
    checked(&mut runtime, json!({"type": "undo"}));
    checked(&mut runtime, json!({"type": "undo"}));
    assert_lookup_span(&mut runtime, (2, 4), &miss);
}

#[test]
fn finite_exact_lookup_requires_v4_and_reopens() {
    let mut document = fixture_document();
    for schema in document.schemas.values_mut() {
        schema.display_name = None;
    }
    assert!(tachiko_storage::to_canonical_string(&document).is_ok());
    numbered_rows(&mut document, 4);
    let mut runtime = Some(self::runtime(document.clone()));
    let stored = rows(&mut runtime, &json!({}));
    let mut req = request("VLOOKUP(2,B2:C4,2,FALSE)");
    req["geometry"] = geometry(&stored);
    let reply = checked(&mut runtime, req);
    let source = reply["source"].as_str().unwrap();
    let owner = tachiko_workspace_engine::FieldRef::new("r2", "total");
    let expression = tachiko_formula_engine::bind_expression(
        &document,
        &owner,
        &tachiko_formula_engine::parse_expression(source).unwrap(),
    )
    .unwrap();
    document
        .entities
        .get_mut("r2")
        .unwrap()
        .fields
        .insert("total".into(), Value::Formula(expression));
    assert!(matches!(
        tachiko_storage::encode_roproj_v3(&document),
        Err(tachiko_storage::FormatError::InvalidRoProjectRepresentation { .. })
    ));
    assert!(matches!(
        tachiko_storage::to_canonical_string(&document),
        Err(tachiko_storage::FormatError::InvalidRepresentation { .. })
    ));

    let mut runtime = Some(self::runtime(document));
    let saved = runtime
        .as_ref()
        .unwrap()
        .export_project_v3("resident/0")
        .unwrap();
    let expected = render(&mut runtime, "r2", &stored);
    tachiko_designer_runtime::open_project(
        &mut runtime,
        &saved.bytes,
        "00000000-0000-4000-8000-000000000980",
    )
    .unwrap();
    assert_eq!(render(&mut runtime, "r2", &stored), expected);
    assert_eq!(field_value(&mut runtime, "r2")["value"].as_f64(), Some(2.0));
}
