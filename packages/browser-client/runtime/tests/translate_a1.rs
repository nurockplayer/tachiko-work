use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use tachiko_designer_runtime::{DesignerRuntime, process_wire_request};
use tachiko_workspace_engine::{
    Date, Document, Entity, Expression, FieldConstraint, FieldDefinition, FieldRef, FieldType,
    Number, Schema, Value,
};

fn fixture_document() -> Document {
    let mut doc = Document::empty("translate", "Translate");
    for (schema, fields, rows) in [
        (
            "Items",
            vec![
                ("name", FieldType::Text),
                ("qty", FieldType::Number),
                ("price", FieldType::Number),
                ("total", FieldType::Number),
            ],
            vec!["r1", "r2", "r3"],
        ),
        ("Other", vec![("x", FieldType::Number)], vec!["o1"]),
    ] {
        let definitions = fields
            .iter()
            .map(|(name, kind)| {
                (
                    (*name).into(),
                    FieldDefinition {
                        id: (*name).into(),
                        key: (*name).into(),
                        display_name: None,
                        number_format: None,
                        date_format: None,
                        field_type: kind.clone(),
                        required: true,
                        constraint: tachiko_workspace_engine::FieldConstraint::None,
                    },
                )
            })
            .collect();
        doc.schemas.insert(
            schema.into(),
            Schema {
                headerless: false,
                id: schema.into(),
                key: schema.to_ascii_lowercase().into(),
                display_name: Some(schema.into()),
                field_order: None,
                fields: definitions,
            },
        );
        for row in rows {
            let values = fields
                .iter()
                .map(|(name, kind)| {
                    (
                        (*name).into(),
                        if *kind == FieldType::Text {
                            Value::Text("x".into())
                        } else {
                            Value::Number(Number::new(2.0).unwrap())
                        },
                    )
                })
                .collect::<BTreeMap<_, _>>();
            doc.entities.insert(
                row.into(),
                Entity {
                    rank: None,
                    id: row.into(),
                    key: row.into(),
                    schema: schema.into(),
                    fields: values,
                },
            );
        }
    }
    doc
}

fn fixture() -> DesignerRuntime {
    DesignerRuntime::from_document(fixture_document(), "00000000-0000-4000-8000-000000000000")
        .unwrap()
}

fn column_anchor_copy(
    header_row: usize,
    text: &str,
    expected_display: Option<&str>,
    destination_row: &str,
) -> (String, Vec<Json>) {
    let mut document = fixture_document();
    let schema = document.schemas.get_mut("Items").unwrap();
    schema.headerless = header_row == 0;
    schema.field_order = Some(["qty", "price", "total", "name"].map(Into::into).to_vec());
    schema.fields.get_mut("price").unwrap().key = "adjustment".into();
    document.entities.get_mut("r1").unwrap().key = "row_0001".into();
    let mut runtime = Some(
        DesignerRuntime::from_document(document, "00000000-0000-4000-8000-000000000921").unwrap(),
    );
    let geometry = json!({
        "header_row": header_row,
        "rows": ["r1", "r2", "r3"],
        "columns": ["qty", "price", "total", "name"]
    });
    let source_cell = json!({"entity": "r1", "field": "price"});
    let destination = json!({"entity": destination_row, "field": "total"});
    let a1_request = json!({
        "type": "translate_a1_formula",
        "expected_revision": "resident/0",
        "collection_id": "Items",
        "row_entity_id": "r1",
        "target_field_id": "price",
        "text": text,
        "geometry": geometry
    });
    let translated = call(&mut runtime, &a1_request);
    assert_eq!(translated["status"], "ok", "{translated}");
    let source = translated["response"]["payload"]["source"]
        .as_str()
        .unwrap();
    let updated = call(
        &mut runtime,
        &json!({
            "type": "formula_update",
            "expected_revision": "resident/0",
            "target": source_cell,
            "source": source
        }),
    );
    assert_eq!(updated["status"], "ok", "{updated}");
    if let Some(display) = expected_display {
        let mut render = a1_request;
        render["type"] = "render_a1_formula".into();
        render["expected_revision"] = "resident/1".into();
        render.as_object_mut().unwrap().remove("text");
        let rendered = call(&mut runtime, &render);
        assert_eq!(rendered["status"], "ok", "{rendered}");
        assert_eq!(rendered["response"]["payload"]["source"], display);
    }
    let copied = call(
        &mut runtime,
        &json!({
            "type": "copy_formula",
            "expected_revision": "resident/1",
            "source": source_cell,
            "destinations": [destination],
            "fixed_references": [],
            "relative_rows": false,
            "relative_columns": true
        }),
    );
    assert_eq!(copied["status"], "ok", "{copied}");
    let explanation = call(
        &mut runtime,
        &json!({
            "type": "explain_field",
            "expected_revision": "resident/2",
            "target": destination
        }),
    );
    assert_eq!(explanation["status"], "ok", "{explanation}");
    let dependencies = explanation["response"]["payload"]["direct_dependencies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|dependency| dependency["target"].clone())
        .collect();
    (source.to_owned(), dependencies)
}

#[test]
fn a1_column_anchor_issue_921_sideways_copy() {
    let (_, dependencies) = column_anchor_copy(1, "A2+$A$2", None, "r1");
    assert_eq!(
        dependencies,
        [
            json!({"entity": "r1", "field": "price"}),
            json!({"entity": "r1", "field": "qty"}),
        ]
    );
}

#[test]
fn a1_column_anchor_four_combinations_in_both_geometries() {
    for header_row in [0, 1] {
        let row = header_row + 1;
        let mut sources = Vec::new();
        for (text, entity, field) in [
            (format!("A{row}"), "r2", "price"),
            (format!("$A{row}"), "r2", "qty"),
            (format!("A${row}"), "r1", "price"),
            (format!("$A${row}"), "r1", "qty"),
        ] {
            let (source, dependencies) = column_anchor_copy(header_row, &text, Some(&text), "r2");
            assert_eq!(
                dependencies,
                [json!({"entity": entity, "field": field})],
                "{text}"
            );
            assert!(!sources.contains(&source), "{text} reuses {source}");
            sources.push(source);
        }
    }
}

#[test]
fn headerless_and_headered_a1_cells_and_ranges_translate_and_render() {
    for (headerless, header_row) in [(true, 0), (false, 1)] {
        for (text, source, display) in [
            (
                format!("A{}", header_row + 1),
                "[r1.qty]",
                format!("A${}", header_row + 1),
            ),
            (
                format!("A{}", header_row + 2),
                "[.qty]",
                format!("A{}", header_row + 2),
            ),
            (
                format!("SUM(A{}:A{})", header_row + 1, header_row + 3),
                "[items.qty:total]",
                format!("SUM($A${}:$A${})", header_row + 1, header_row + 3),
            ),
        ] {
            let mut document = fixture_document();
            document.schemas.get_mut("Items").unwrap().headerless = headerless;
            let mut runtime = Some(
                DesignerRuntime::from_document(document, "00000000-0000-4000-8000-000000000936")
                    .unwrap(),
            );
            let mut translation = request(&text);
            translation["geometry"]["header_row"] = header_row.into();
            translation["geometry"]["columns"] =
                serde_json::from_str(r#"["qty","name","price","total"]"#).unwrap();
            let translated = call(&mut runtime, &translation);
            assert_eq!(translated["status"], "ok", "{translated}");
            assert_eq!(translated["response"]["payload"]["source"], source);
            let updated = call(&mut runtime, &serde_json::from_str(&format!(
                r#"{{"type":"formula_update","expected_revision":"resident/0","target":{{"entity":"r2","field":"total"}},"source":{}}}"#,
                serde_json::to_string(source).unwrap(),
            )).unwrap());
            assert_eq!(updated["status"], "ok", "{updated}");
            let revision = updated["response"]["payload"]["resulting_revision"].clone();
            let mut render: Json = serde_json::from_str(r#"{"type":"render_a1_formula","expected_revision":"resident/1","collection_id":"Items","row_entity_id":"r2","target_field_id":"total","geometry":{}}"#).unwrap();
            render["expected_revision"] = revision.clone();
            render["geometry"] = translation["geometry"].clone();
            let rendered = call(&mut runtime, &render);
            assert_eq!(rendered["status"], "ok", "{rendered}");
            assert_eq!(rendered["response"]["payload"]["source"], display);
            assert_eq!(rendered["response"]["payload"]["revision"], revision);
            translation["expected_revision"] = revision.clone();
            translation["text"] = display.into();
            let rebound = call(&mut runtime, &translation);
            assert_eq!(rebound["status"], "ok", "{rebound}");
            assert_eq!(rebound["response"]["payload"]["source"], source);
            let mut stale = render;
            stale["expected_revision"] = "resident/0".into();
            refused(&mut runtime, &stale, "stale_revision");
            let mut outside = translation;
            outside["type"] = "render_a1_formula".into();
            outside.as_object_mut().unwrap().remove("text");
            outside["geometry"]["rows"] = serde_json::from_str(r#"["r2","r3"]"#).unwrap();
            if source != "[.qty]" {
                refused(&mut runtime, &outside, "out_of_bounds");
            }
        }
    }
}

#[test]
fn render_a1_lookup_guards_optional_text_and_number_keys() {
    for (field, cell, column, text_key) in [("name", "A3", "A", true), ("qty", "B3", "B", false)] {
        let mut document = fixture_document();
        document
            .schemas
            .get_mut("Items")
            .unwrap()
            .fields
            .get_mut(field)
            .unwrap()
            .required = false;
        for (row, number) in [("r1", 1.0), ("r2", 2.0), ("r3", 3.0)] {
            let value = if text_key {
                Value::Text(row.into())
            } else {
                Value::Number(Number::new(number).unwrap())
            };
            document
                .entities
                .get_mut(row)
                .unwrap()
                .fields
                .insert(field.into(), value);
        }
        let mut runtime = Some(
            DesignerRuntime::from_document(document, "00000000-0000-4000-8000-000000000000")
                .unwrap(),
        );
        let source = format!("LOOKUP([.{field}],[items.{field}:column],[items.price:column],42)");
        let mut update: Json = serde_json::from_str(
            r#"{"type":"formula_update","expected_revision":"resident/0","target":{"entity":"r2","field":"total"},"source":""}"#,
        ).unwrap();
        update["source"] = source.clone().into();
        let updated = call(&mut runtime, &update);
        assert_eq!(updated["status"], "ok", "{updated}");
        let revision = updated["response"]["payload"]["resulting_revision"].clone();
        let mut render = request("");
        render["type"] = "render_a1_formula".into();
        render["expected_revision"] = revision.clone();
        render.as_object_mut().unwrap().remove("text");
        let rendered = call(&mut runtime, &render);
        assert_eq!(rendered["status"], "ok", "{rendered}");
        let guard = format!("IF(ISBLANK({cell}),1/0,{cell})");
        let key = if text_key {
            format!(
                "SUBSTITUTE(SUBSTITUTE(SUBSTITUTE({guard},\"~\",\"~~\"),\"*\",\"~*\"),\"?\",\"~?\")"
            )
        } else {
            guard
        };
        assert_eq!(
            rendered["response"]["payload"]["source"],
            format!("IFNA(INDEX($C$2:$C$4,MATCH({key},${column}$2:${column}$4,0)),42)"),
        );
        let mut translation = request(rendered["response"]["payload"]["source"].as_str().unwrap());
        translation["expected_revision"] = revision;
        let rebound = call(&mut runtime, &translation);
        assert_eq!(rebound["status"], "ok", "{rebound}");
        assert_eq!(rebound["response"]["payload"]["source"], source);
    }
}

#[test]
fn headerless_cross_sheet_a1_starts_at_row_one() {
    let mut document = fixture_document();
    document.schemas.get_mut("Items").unwrap().headerless = true;
    document.schemas.get_mut("Other").unwrap().headerless = true;
    let mut runtime = Some(
        DesignerRuntime::from_document(document, "00000000-0000-4000-8000-000000000936").unwrap(),
    );
    let mut input = request("Other!A1");
    input["geometry"]["header_row"] = 0.into();
    input["geometry"]["sheets"] = serde_json::from_str(
        r#"{"Other":{"collection_id":"Other","header_row":0,"rows":["o1"],"columns":["x"]}}"#,
    )
    .unwrap();
    let translated = call(&mut runtime, &input);
    assert_eq!(translated["status"], "ok", "{translated}");
    assert_eq!(translated["response"]["payload"]["source"], "[o1.x]");
    let updated = call(&mut runtime, &serde_json::from_str(
        r#"{"type":"formula_update","expected_revision":"resident/0","target":{"entity":"r2","field":"total"},"source":"[o1.x]"}"#,
    ).unwrap());
    assert_eq!(updated["status"], "ok", "{updated}");
    input["type"] = "render_a1_formula".into();
    input["expected_revision"] = updated["response"]["payload"]["resulting_revision"].clone();
    input.as_object_mut().unwrap().remove("text");
    let rendered = call(&mut runtime, &input);
    assert_eq!(rendered["status"], "ok", "{rendered}");
    assert_eq!(rendered["response"]["payload"]["source"], "'Other'!$A$1");
    assert_eq!(rendered["response"]["payload"]["origin"], "generated");
}

#[test]
fn blank_workbook_render_reports_authored_origin_through_history_and_column_move() {
    let mut runtime = None;
    call_ok(
        &mut runtime,
        json!({"type": "new_blank_workbook", "profile": "working_size",
            "occurrence_id": "00000000-0000-4000-8000-000000000937"}),
    );
    for (column, input) in [(1, "5"), (2, "=A1*2")] {
        call_ok(
            &mut runtime,
            json!({"type": "write_cell_at", "collection": "sheet", "row": 1, "column": column,
                "input": {"kind": "auto", "input": input}}),
        );
    }
    let table = call_ok(
        &mut runtime,
        json!({"type": "query_table_window", "collection": "sheet", "start": 0, "count": 1}),
    );
    let collection = &table["collection"]["id"];
    let row = &table["rows"][0]["id"];
    let a = &table["columns"][0]["id"];
    let b = &table["columns"][1]["id"];
    let geometry = json!({"header_row": 0, "rows": [row], "columns": [a, b]});
    let update = |runtime: &mut _, text: &str| {
        let translated = call_ok(
            runtime,
            json!({
                "type": "translate_a1_formula", "collection_id": collection, "row_entity_id": row,
                "target_field_id": b, "text": text.strip_prefix('=').unwrap(), "geometry": geometry,
            }),
        );
        call_ok(
            runtime,
            json!({
                "type": "formula_update", "target": {"entity": row, "field": b},
                "source": translated["source"], "authored": {"text": text, "geometry": geometry},
            }),
        );
    };
    let render = |runtime: &mut _, geometry: &Json| {
        call_ok(
            runtime,
            json!({
                "type": "render_a1_formula", "collection_id": collection, "row_entity_id": row,
                "target_field_id": b, "geometry": geometry,
            }),
        )
    };
    let original = render(&mut runtime, &geometry);
    update(&mut runtime, "=A1*3");
    call_ok(&mut runtime, json!({"type": "undo"}));
    let undone = render(&mut runtime, &geometry);
    call_ok(&mut runtime, json!({"type": "redo"}));
    let redone = render(&mut runtime, &geometry);
    call_ok(
        &mut runtime,
        json!({"type": "move_column", "collection": collection, "field": a, "to_index": 1}),
    );
    let moved = render(
        &mut runtime,
        &json!({"header_row": 0, "rows": [row], "columns": [b, a]}),
    );
    assert_eq!(original["source"], "A1*2");
    assert_eq!(undone["source"], "A1*2");
    assert_eq!(redone["source"], "A1*3");
    assert_eq!(moved["source"], "B1*3");
    assert_eq!(
        [original, undone, redone, moved].map(|payload| payload["origin"].clone()),
        ["authored", "authored", "authored", "generated"].map(Json::from),
    );
}

fn call_ok(runtime: &mut Option<DesignerRuntime>, mut request: Json) -> Json {
    if let Some(current) = runtime.as_ref() {
        request["expected_revision"] = current.observe_occurrence().revision.into();
    }
    let reply = call(runtime, &request);
    assert_eq!(reply["status"], "ok", "{request}: {reply}");
    reply["response"]["payload"].clone()
}

fn request(text: &str) -> Json {
    let mut request: Json = serde_json::from_str(r#"{"type":"translate_a1_formula","expected_revision":"resident/0","collection_id":"Items","row_entity_id":"r2","target_field_id":"total","text":"","geometry":{"header_row":1,"rows":["r1","r2","r3"],"columns":["name","qty","price","total"]}}"#).unwrap();
    request["text"] = text.into();
    request
}
fn call(runtime: &mut Option<DesignerRuntime>, request: &Json) -> Json {
    serde_json::from_slice(&process_wire_request(
        runtime,
        &serde_json::to_vec(request).unwrap(),
    ))
    .unwrap()
}
fn ok(runtime: &mut Option<DesignerRuntime>, text: &str, source: &str, notes: &[&str]) {
    let reply = call(runtime, &request(text));
    assert_eq!(reply["status"], "ok", "{text}: {reply}");
    assert_eq!(reply["response"]["payload"]["source"], source);
    assert_eq!(
        reply["response"]["payload"]["notes"],
        serde_json::to_value(notes).unwrap()
    );
}
fn refused(runtime: &mut Option<DesignerRuntime>, request: &Json, code: &str) {
    let reply = call(runtime, request);
    assert_eq!(reply["status"], "error", "{reply}");
    assert_eq!(reply["error"]["code"], code, "{reply}");
    assert!(reply["error"]["span"].is_object(), "{reply}");
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "Preserve the Steward's ordered 20-case acceptance table."
)]
fn translate_a1_steward_acceptance() {
    let mut rt = Some(fixture());
    ok(&mut rt, "B3*C3", "[.qty]*[.price]", &[]);
    ok(
        &mut rt,
        "B2*C3",
        "[r1.qty]*[.price]",
        &["relative_copy_semantics_changed"],
    );
    ok(&mut rt, "B$3*C3", "[r2.qty]*[.price]", &[]);
    ok(&mut rt, "$B3*C3", "[.$qty]*[.price]", &[]);
    ok(&mut rt, "$B$3*C3", "[r2.$qty]*[.price]", &[]);
    for text in ["SUM(B2:B4)", "SUM(B1:B4)"] {
        ok(
            &mut rt,
            text,
            "[items.qty:total]",
            &["range_tracks_collection"],
        );
    }
    ok(
        &mut rt,
        "AVERAGE(C2:C4)",
        "[items.price:average]",
        &["range_tracks_collection"],
    );
    ok(
        &mut rt,
        "COUNT(B2:B4)",
        "[items.qty:count]",
        &["range_tracks_collection"],
    );
    ok(&mut rt, "SUM(B2:B3)", "[items.qty:sum:1:2]", &[]);
    ok(
        &mut rt,
        "MIN(B2:B4)",
        "[items.qty:min]",
        &["range_tracks_collection"],
    );
    let mut filtered = request("SUM(B2:B3)");
    filtered["row_entity_id"] = "r1".into();
    filtered["geometry"]["rows"] = serde_json::from_str(r#"["r1","r3"]"#).unwrap();
    let translated = call(&mut rt, &filtered);
    assert_eq!(
        translated["response"]["payload"]["source"], "[items.qty:sum:1:2]",
        "{translated}"
    );
    filtered["text"] = "B3*2".into();
    let reply = call(&mut rt, &filtered);
    assert_eq!(
        reply["response"]["payload"]["source"], "[r3.qty]*2",
        "{reply}"
    );
    assert_eq!(
        reply["response"]["payload"]["notes"][0],
        "relative_copy_semantics_changed"
    );
    for (text, code) in [
        ("A3&\"x\"", "unsupported_operator"),
        ("VLOOKUP(B3,A2:D4,2)", "unsupported_function"),
        ("B1*2", "header_reference"),
        ("B9*2", "out_of_bounds"),
        ("Z3*2", "out_of_bounds"),
        ("Other!A2", "unknown_sheet"),
        ("A3*2", "formula_type_mismatch"),
        ("D3*2", "formula_cycle"),
    ] {
        refused(&mut rt, &request(text), code);
    }
    let mut cross = request("Other!A2");
    cross["geometry"]["sheets"] = serde_json::from_str(
        r#"{"Other":{"collection_id":"Other","header_row":1,"rows":["o1"],"columns":["x"]}}"#,
    )
    .unwrap();
    let reply = call(&mut rt, &cross);
    assert_eq!(reply["response"]["payload"]["source"], "[o1.x]", "{reply}");
    ok(&mut rt, "B3*10%", "[.qty]*10%", &[]);
    for geometry in [
        r#"{"header_row":1,"rows":["r1","r1","r3"],"columns":["name","qty","price","total"]}"#,
        r#"{"header_row":1,"rows":["r1","r2","r3"],"columns":["name","qty","price","missing"]}"#,
        r#"{"header_row":1,"rows":["r1","o1","r3"],"columns":["name","qty","price","total"]}"#,
    ] {
        let mut bad = request("B3");
        bad["geometry"] = serde_json::from_str(geometry).unwrap();
        refused(&mut rt, &bad, "invalid_geometry");
    }
    let mut stale = request("B3");
    stale["expected_revision"] = "resident/older".into();
    refused(&mut rt, &stale, "stale_revision");
    let before = rt
        .as_ref()
        .unwrap()
        .export_project_v3("resident/0")
        .unwrap()
        .bytes;
    let a = call(&mut rt, &request("B3*C3"));
    let b = call(&mut rt, &request("B3*C3"));
    assert_eq!(a, b);
    assert_eq!(
        before,
        rt.as_ref()
            .unwrap()
            .export_project_v3("resident/0")
            .unwrap()
            .bytes
    );
}

#[test]
fn translate_a1_geometry_and_spans() {
    let mut rt = Some(fixture());
    for (text, code, start, end) in [
        ("2+B9", "out_of_bounds", 2, 4),
        ("2+A3", "formula_type_mismatch", 2, 4),
        ("2+D3", "formula_cycle", 2, 4),
        ("1+SUM(D2:D4)", "formula_cycle", 2, 12),
        ("1+AVERAGE(D2:D4)", "formula_cycle", 2, 16),
        ("1+COUNT(D2:D4)", "formula_cycle", 2, 14),
        ("B3&2", "unsupported_operator", 2, 3),
        ("BOGUS(B3)", "unsupported_function", 0, 5),
        ("B3+)", "formula_syntax", 3, 4),
    ] {
        let reply = call(&mut rt, &request(text));
        assert_eq!(reply["error"]["code"], code, "{reply}");
        assert_eq!(reply["error"]["span"]["start"], start, "{reply}");
        assert_eq!(reply["error"]["span"]["end"], end, "{reply}");
    }
    for geometry in [
        r#"{"header_row":0,"rows":["r1","r2","r3"],"columns":["name","qty","price","total"]}"#,
        r#"{"header_row":1,"rows":["r1","r2","r3"],"columns":["name","qty","price"]}"#,
        r#"{"header_row":1,"rows":["r1","r2","r3"],"columns":["name","qty","price","qty"]}"#,
        r#"{"header_row":1,"rows":["missing","r2","r3"],"columns":["name","qty","price","total"]}"#,
    ] {
        let mut bad = request("B3");
        bad["geometry"] = serde_json::from_str(geometry).unwrap();
        refused(&mut rt, &bad, "invalid_geometry");
    }
    let mut bad = request("B3");
    bad["target_field_id"] = "missing".into();
    refused(&mut rt, &bad, "invalid_geometry");
    bad = request("B3");
    bad["row_entity_id"] = "o1".into();
    refused(&mut rt, &bad, "invalid_geometry");
    bad = request("B3");
    bad["geometry"]["sheets"] = serde_json::from_str(r#"{"Other":{"collection_id":"Other","header_row":1,"rows":["o1"],"columns":["x"]},"other":{"collection_id":"Other","header_row":1,"rows":["o1"],"columns":["x"]}}"#).unwrap();
    refused(&mut rt, &bad, "invalid_geometry");
}

#[test]
fn translate_a1_engine_functions_and_numeric_syntax() {
    let mut rt = Some(fixture());
    for (text, source) in [
        (
            "IF(AND(B3>0,NOT(C3=0)),ROUND(B3/C3,2),0)",
            "if(and([.qty]>0,not([.price]=0)),round([.qty]/[.price],2),0)",
        ),
        (
            "IF(OR(B3<>0,C3<=2),1,0)",
            "if(or([.qty]<>0,[.price]<=2),1,0)",
        ),
        ("IF(ISBLANK(A3),0,1)", "if(isblank([.name]),0,1)"),
        ("(B3+1.2e-3)*-2", "([.qty]+1.2e-3)*-2"),
    ] {
        ok(&mut rt, text, source, &[]);
    }
    for text in ["MIN(B3,C3)", "MAX(B3,C3)"] {
        let reply = call(&mut rt, &request(text));
        assert_eq!(reply["status"], "ok", "{reply}");
        assert!(
            reply["response"]["payload"]["source"]
                .as_str()
                .unwrap()
                .contains("[.qty]")
        );
    }
    for (text, code) in [
        ("B3+", "formula_syntax"),
        ("=B3", "formula_syntax"),
        ("SUM(A2:A4)", "unsupported_range"),
    ] {
        refused(&mut rt, &request(text), code);
    }
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn translate_a1_native_host_dispatch() {
    let rt = fixture();
    let project = rt.export_project_v3("resident/0").unwrap();
    let mut host = tachiko_designer_runtime::host_bridge::DesignerHost::new();
    let opened: Json = serde_json::from_slice(
        &host.open_project(&project.bytes, b"00000000-0000-4000-8000-000000000001"),
    )
    .unwrap();
    assert_eq!(opened["status"], "ok", "{opened}");
    for (text, expected) in [
        ("B3*C3", Ok("[.qty]*[.price]")),
        ("SUM(B2:B3)", Ok("[items.qty:sum:1:2]")),
        ("SUM(B2:C3)", Err("unsupported_range")),
    ] {
        let reply: Json =
            serde_json::from_slice(&host.request(&serde_json::to_vec(&request(text)).unwrap()))
                .unwrap();
        match expected {
            Ok(source) => assert_eq!(reply["response"]["payload"]["source"], source, "{reply}"),
            Err(code) => assert_eq!(reply["error"]["code"], code, "{reply}"),
        }
    }
}

#[test]
fn translate_a1_existing_formula_and_indirect_cycle() {
    let mut rt = Some(fixture());
    let update: Json = serde_json::from_str(r#"{"type":"formula_update","expected_revision":"resident/0","target":{"entity":"r2","field":"qty"},"source":"[.total]*2"}"#).unwrap();
    let reply = call(&mut rt, &update);
    assert_eq!(reply["status"], "ok", "{reply}");
    let revision = reply["response"]["payload"]["resulting_revision"].clone();
    let mut cycle = request("2+B3");
    cycle["expected_revision"] = revision.clone();
    let reply = call(&mut rt, &cycle);
    assert_eq!(reply["error"]["code"], "formula_cycle", "{reply}");
    assert_eq!(reply["error"]["span"]["start"], 2, "{reply}");
    let mut existing = request("D3*2");
    existing["target_field_id"] = "qty".into();
    existing["expected_revision"] = revision;
    let reply = call(&mut rt, &existing);
    assert_eq!(reply["status"], "ok", "{reply}");
    assert_eq!(reply["response"]["payload"]["source"], "[.total]*2");
    refused(&mut rt, &request("B3"), "stale_revision");
}

#[test]
fn translate_a1_qualified_current_collection_keeps_relative_row() {
    let mut rt = Some(fixture());
    for (text, source) in [("Items!B3", "[.qty]"), ("Items!$B$3", "[r2.$qty]")] {
        let mut input = request(text);
        input["geometry"]["sheets"] = serde_json::from_str(
            r#"{"Items":{"collection_id":"Items","header_row":1,"rows":["r1","r2","r3"],"columns":["name","qty","price","total"]}}"#,
        )
        .unwrap();
        let reply = call(&mut rt, &input);
        assert_eq!(reply["status"], "ok", "{text}: {reply}");
        assert_eq!(reply["response"]["payload"]["source"], source, "{text}");
        assert_eq!(
            reply["response"]["payload"]["notes"],
            serde_json::from_str::<Json>("[]").unwrap(),
            "{text}"
        );
    }
}

#[test]
fn translate_a1_scalar_extremum_preserves_excel_blank_semantics() {
    for (text, price) in [
        ("MIN(B3,C3)", 2.0),
        ("MAX(B3,C3)", 2.0),
        ("MIN (B3,C3)", 2.0),
        ("MAX (B3,C3)", -2.0),
        ("mIn \t(B3,C3)", 2.0),
        ("mAx \t(B3,C3)", -2.0),
    ] {
        let mut document = fixture_document();
        document
            .schemas
            .get_mut("Items")
            .unwrap()
            .fields
            .get_mut("qty")
            .unwrap()
            .required = false;
        document
            .entities
            .get_mut("r2")
            .unwrap()
            .fields
            .remove("qty");
        document
            .entities
            .get_mut("r2")
            .unwrap()
            .fields
            .insert("price".into(), Value::Number(Number::new(price).unwrap()));
        let mut rt = Some(
            DesignerRuntime::from_document(document, "00000000-0000-4000-8000-000000000000")
                .unwrap(),
        );
        let translated = call(&mut rt, &request(text));
        assert_eq!(translated["status"], "ok", "{translated}");
        let source = translated["response"]["payload"]["source"].clone();
        assert!(
            source
                .as_str()
                .unwrap()
                .to_ascii_lowercase()
                .contains("isblank"),
            "{source}"
        );
        let mut update: Json = serde_json::from_str(r#"{"type":"formula_update","expected_revision":"resident/0","target":{"entity":"r2","field":"total"},"source":""}"#).unwrap();
        update["source"] = source;
        let reply = call(&mut rt, &update);
        assert_eq!(reply["status"], "ok", "{reply}");
        let mut query: Json = serde_json::from_str(r#"{"type":"query_fields","expected_revision":"","fields":[{"entity":"r2","field":"total"}]}"#).unwrap();
        query["expected_revision"] = reply["response"]["payload"]["resulting_revision"].clone();
        let reply = call(&mut rt, &query);
        assert_eq!(
            reply["response"]["payload"]["fields"][0]["calculated"]["value"].as_f64(),
            Some(price),
            "{reply}"
        );
    }
}

#[test]
fn translate_a1_review_coordinate_operator_and_unicode_regressions() {
    let mut rt = Some(fixture());
    for text in [
        "B0*2",
        "B18446744073709551616*2",
        "ZZZZZZZZZZZZZZZZZZZZZZ3*2",
    ] {
        refused(&mut rt, &request(text), "out_of_bounds");
        let reply = call(&mut rt, &request(text));
        assert_eq!(reply["error"]["span"]["start"], 0, "{reply}");
        assert_eq!(
            usize::try_from(reply["error"]["span"]["end"].as_u64().unwrap()).unwrap(),
            text.find('*').unwrap()
        );
    }
    refused(&mut rt, &request("B$z*2"), "formula_syntax");
    for text in ["B3^2", "B3#", "B3@2"] {
        let reply = call(&mut rt, &request(text));
        assert_eq!(reply["error"]["code"], "unsupported_operator", "{reply}");
        assert_eq!(reply["error"]["span"]["start"], 2, "{reply}");
        assert_eq!(reply["error"]["span"]["end"], 3, "{reply}");
    }
    let mut cross = request("'été'!A2");
    cross["geometry"]["sheets"] = serde_json::from_str(
        r#"{"Été":{"collection_id":"Other","header_row":1,"rows":["o1"],"columns":["x"]}}"#,
    )
    .unwrap();
    let reply = call(&mut rt, &cross);
    assert_eq!(reply["response"]["payload"]["source"], "[o1.x]", "{reply}");
    cross["geometry"]["sheets"]["été"] = cross["geometry"]["sheets"]["Été"].clone();
    refused(&mut rt, &cross, "invalid_geometry");
}

#[test]
fn translate_a1_review_guard_expansion_has_source_token_span() {
    let mut document = fixture_document();
    for field in ["qty", "price"] {
        document
            .schemas
            .get_mut("Items")
            .unwrap()
            .fields
            .get_mut(field)
            .unwrap()
            .required = false;
    }
    let mut rt = Some(
        DesignerRuntime::from_document(document, "00000000-0000-4000-8000-000000000000").unwrap(),
    );
    let text = format!("1+{}", vec!["MIN(B3,C3)"; 30].join("+"));
    let reply = call(&mut rt, &request(&text));
    assert_eq!(reply["error"]["code"], "formula_syntax", "{reply}");
    assert_eq!(reply["error"]["span"]["start"], 2, "{reply}");
    assert_eq!(reply["error"]["span"]["end"], 5, "{reply}");
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "Preserve the brief's ordered conditional-call table."
)]
fn translate_a1_conditional_aggregates_translate_whole_columns() {
    let mut rt = Some(fixture());
    for (text, source) in [
        (
            "SUMIF(B2:B4,B3,C2:C4)",
            "SUMIF([items.qty:column],[.qty],[items.price:column])",
        ),
        (
            "sumif(B2:B4,B3,C2:C4)",
            "SUMIF([items.qty:column],[.qty],[items.price:column])",
        ),
        (
            "SUMIF($B$2:$B$4,$B$3,$C$2:$C$4)",
            "SUMIF([items.qty:column],[r2.$qty],[items.price:column])",
        ),
        (
            "SUMIF(B2:B4,B$3,C2:C4)",
            "SUMIF([items.qty:column],[r2.qty],[items.price:column])",
        ),
        (
            "SUMIF(B2:B4,\">=5\",C2:C4)",
            "SUMIF([items.qty:column],\">=5\",[items.price:column])",
        ),
        (
            "SUMIF(B2:B4,\"\",C2:C4)",
            "SUMIF([items.qty:column],\"\",[items.price:column])",
        ),
        ("SUMIF(B2:B4,\">=5\")", "SUMIF([items.qty:column],\">=5\")"),
        (
            "COUNTIF(B2:B4,\"<>\")",
            "COUNTIF([items.qty:column],\"<>\")",
        ),
        ("COUNTIF(B2:B4,5)", "COUNTIF([items.qty:column],5)"),
        (
            "SUMIFS(C2:C4,A2:A4,B3)",
            "SUMIFS([items.price:column],[items.name:column],[.qty])",
        ),
        (
            "AVERAGEIF(C2:C4,B3,B2:B4)",
            "AVERAGEIF([items.price:column],[.qty],[items.qty:column])",
        ),
        (
            "AVERAGEIFS(C2:C4,B2:B4,\"2\")",
            "AVERAGEIFS([items.price:column],[items.qty:column],\"2\")",
        ),
        (
            "SUMIFS(C2:C4,A2:A4,\"5\")",
            "SUMIFS([items.price:column],[items.name:column],\"5\")",
        ),
        (
            "COUNTIFS(A2:A4,B3,C2:C4,\"<>\")",
            "COUNTIFS([items.name:column],[.qty],[items.price:column],\"<>\")",
        ),
        (
            "IF(SUMIF(B2:B4,B3,C2:C4)>0,1,2)",
            "if(SUMIF([items.qty:column],[.qty],[items.price:column])>0,1,2)",
        ),
    ] {
        ok(&mut rt, text, source, &["range_tracks_collection"]);
    }
    let mut cross = request("SUMIFS(Other!A2:A2,Other!A2:A2,B3)");
    cross["geometry"]["sheets"] = serde_json::from_str(
        r#"{"Other":{"collection_id":"Other","header_row":1,"rows":["o1"],"columns":["x"]}}"#,
    )
    .unwrap();
    let reply = call(&mut rt, &cross);
    assert_eq!(
        reply["response"]["payload"]["source"], "SUMIFS([other.x:column],[other.x:column],[.qty])",
        "{reply}"
    );
    assert_eq!(
        reply["response"]["payload"]["notes"],
        serde_json::from_str::<Json>(r#"["range_tracks_collection"]"#).unwrap(),
        "{reply}"
    );
    for (text, code) in [
        ("SUMIF(B2:B4,\"Food\",C2:C4)", "unsupported_criterion"),
        ("SUMIF(B2:B3,B3,C2:C4)", "unsupported_range"),
        ("SUMIF(B2:B4,B3,C1:C4)", "unsupported_range"),
        ("SUMIF(B1:B4,B3,C1:C4)", "unsupported_range"),
        // A criterion is a number or one cell, the forms XLSX carries.
        ("COUNTIF(B2:B4,MIN(B3,5))", "unsupported_criterion"),
        ("COUNTIF(B2:B4,B3*2)", "unsupported_criterion"),
        ("SUMIF(B2:B4)", "unsupported_function"),
        ("SUMIFS(C2:C4,A2:A4)", "unsupported_function"),
        (
            format!("COUNTIFS({})", ["B2:B4,5"; 17].join(",")).as_str(),
            "unsupported_function",
        ),
    ] {
        refused(&mut rt, &request(text), code);
    }
    refused(
        &mut rt,
        &cross_with_other(&cross, "SUMIFS(B2:B4,Other!A2:A2,B3)"),
        "unsupported_range",
    );
}

fn cross_with_other(base: &Json, text: &str) -> Json {
    let mut request = request(text);
    request["geometry"]["sheets"] = base["geometry"]["sheets"].clone();
    request
}

#[test]
fn translate_a1_conditional_criterion_spans_and_date_rules() {
    let mut rt = Some(fixture());
    for (text, code, start, end) in [
        (
            "SUMIF(B2:B4,\"Food\",C2:C4)",
            "unsupported_criterion",
            12,
            18,
        ),
        (
            "1+SUMIF(B2:B4,\"Food\",C2:C4)",
            "unsupported_criterion",
            14,
            20,
        ),
        (
            "SUMIF(B2:B4,\">\"&B3,C2:C4)",
            "unsupported_operator",
            15,
            16,
        ),
        ("1+COUNTIF(B2:B4,B3*2)", "unsupported_criterion", 16, 20),
    ] {
        let reply = call(&mut rt, &request(text));
        assert_eq!(reply["error"]["code"], code, "{text}: {reply}");
        assert_eq!(reply["error"]["span"]["start"], start, "{text}: {reply}");
        assert_eq!(reply["error"]["span"]["end"], end, "{text}: {reply}");
    }
}

fn date_runtime() -> DesignerRuntime {
    let document = date_document();
    DesignerRuntime::from_document(document, "00000000-0000-4000-8000-000000000000").unwrap()
}

fn date_document() -> Document {
    let mut document = fixture_document();
    let schema = document.schemas.get_mut("Items").unwrap();
    schema.fields.insert(
        "when".into(),
        FieldDefinition {
            id: "when".into(),
            key: "when".into(),
            display_name: None,
            number_format: None,
            date_format: None,
            field_type: FieldType::Date,
            required: true,
            constraint: FieldConstraint::None,
        },
    );
    for row in ["r1", "r2", "r3"] {
        document.entities.get_mut(row).unwrap().fields.insert(
            "when".into(),
            Value::Date(Date::parse("2026-09-05").unwrap()),
        );
    }
    document
}

fn date_request(text: &str) -> Json {
    let mut request = request(text);
    request["geometry"]["columns"] =
        serde_json::from_str(r#"["name","qty","price","total","when"]"#).unwrap();
    request
}

#[test]
fn translate_a1_date_functions() {
    let mut rt = Some(date_runtime());
    for (text, expected) in [
        ("YEAR(E2)", "year([r1.when])"),
        (
            "YEAR( if ( isblank ( E2 ) , na ( ) , e2 ) )",
            "year([r1.when])",
        ),
        ("WEEKDAY(E2,2)", "weekday([r1.when],2)"),
        ("DAYS(E2,E3)", "days([r1.when],[.when])"),
    ] {
        let reply = call(&mut rt, &date_request(text));
        assert_eq!(reply["status"], "ok", "{text}: {reply}");
        assert_eq!(reply["response"]["payload"]["source"], expected);
    }
    refused(&mut rt, &date_request("TODAY()"), "unsupported_function");
    refused(&mut rt, &date_request("NA()"), "unsupported_function");
}

#[test]
fn translate_a1_conditional_number_criteria_cannot_test_a_date_column() {
    let mut rt = Some(date_runtime());
    for (text, start, end) in [
        ("SUMIF(E2:E4,5,B2:B4)", 12, 13),
        ("SUMIF(E2:E4,B2,B2:B4)", 12, 14),
    ] {
        let reply = call(&mut rt, &date_request(text));
        assert_eq!(reply["error"]["code"], "formula_type_mismatch", "{reply}");
        assert_eq!(reply["error"]["span"]["start"], start, "{reply}");
        assert_eq!(reply["error"]["span"]["end"], end, "{reply}");
    }
    // A Text cell counts by its content: Excel compares this with date serials.
    let mut document = date_document();
    document
        .entities
        .get_mut("r1")
        .unwrap()
        .fields
        .insert("name".into(), Value::Text(">=45000".into()));
    let mut text_cell = Some(
        DesignerRuntime::from_document(document, "00000000-0000-4000-8000-000000000000").unwrap(),
    );
    let reply = call(&mut text_cell, &date_request("COUNTIF(E2:E4,A2)"));
    assert_eq!(reply["error"]["code"], "formula_type_mismatch", "{reply}");
    // Excel matches a Date cell with a number's serial; Tachiko doesn't.
    let reply = call(&mut rt, &date_request("COUNTIF(B2:B4,E2)"));
    assert_eq!(reply["error"]["code"], "formula_type_mismatch", "{reply}");
    // Text that isn't an exact date refuses, since Excel reads more spellings.
    let reply = call(&mut rt, &date_request("SUMIF(E2:E4,A2,B2:B4)"));
    assert_eq!(reply["error"]["code"], "formula_type_mismatch", "{reply}");
    let reply = call(&mut rt, &date_request("COUNTIF(E2:E4,\"\")"));
    assert_eq!(reply["status"], "ok", "{reply}");
    let mut document = date_document();
    document
        .entities
        .get_mut("r1")
        .unwrap()
        .fields
        .insert("name".into(), Value::Text("2026-09-05".into()));
    let mut date_text = Some(
        DesignerRuntime::from_document(document, "00000000-0000-4000-8000-000000000000").unwrap(),
    );
    let reply = call(&mut date_text, &date_request("SUMIF(E2:E4,A2,B2:B4)"));
    assert_eq!(reply["status"], "ok", "{reply}");
    assert_eq!(
        reply["response"]["payload"]["source"],
        "SUMIF([items.when:column],[r1.name],[items.qty:column])"
    );
}

#[test]
fn translate_a1_leaves_column_rules_to_the_commit() {
    let mut document = fixture_document();
    let constraint = tachiko_workspace_engine::FieldConstraint::NumberInclusiveRange {
        min: Number::new(1.0).unwrap(),
        max: Number::new(5.0).unwrap(),
    };
    document
        .schemas
        .get_mut("Items")
        .unwrap()
        .fields
        .get_mut("total")
        .unwrap()
        .constraint = constraint;
    let mut rt = Some(
        DesignerRuntime::from_document(document, "00000000-0000-4000-8000-000000000000").unwrap(),
    );
    // A valid formula outside the rule is translated; the rule is judged at commit.
    ok(&mut rt, "2*3", "2*3", &[]);
    ok(&mut rt, "2+1", "2+1", &[]);
    refused(&mut rt, &request("D3*2"), "formula_cycle");
    refused(&mut rt, &request("2*"), "formula_syntax");
    let update: Json = serde_json::from_str(r#"{"type":"formula_update","expected_revision":"resident/0","target":{"entity":"r2","field":"total"},"source":"2*3"}"#).unwrap();
    let reply = call(&mut rt, &update);
    assert_eq!(reply["status"], "error", "{reply}");
    assert_eq!(
        reply["error"]["code"], "field_constraint_violation",
        "{reply}"
    );
}

#[test]
fn translate_a1_absolute_and_directed_rounding() {
    let mut rt = Some(fixture());
    ok(
        &mut rt,
        "ROUNDUP(B2*1.1,2)",
        "roundup([r1.qty]*1.1,2)",
        &["relative_copy_semantics_changed"],
    );
    ok(
        &mut rt,
        "ABS(C2)",
        "abs([r1.price])",
        &["relative_copy_semantics_changed"],
    );
}

#[test]
fn translate_a1_iferror() {
    let mut rt = Some(fixture());
    ok(
        &mut rt,
        "IFERROR(B2/C2,0)",
        "iferror([r1.qty]/[r1.price],0)",
        &["relative_copy_semantics_changed"],
    );
}

#[test]
fn translate_a1_lookup_spellings_share_one_node() {
    let mut rt = Some(fixture());
    for text in [
        "VLOOKUP(A3,A2:C4,3,FALSE)",
        "VLOOKUP(A3,$A$2:$C$4,3,0)",
        "vlookup(A3,A2:C4,3,false)",
        "XLOOKUP(A3,A2:A4,C2:C4)",
        "INDEX(C2:C4,MATCH(A3,A2:A4,0))",
    ] {
        ok(
            &mut rt,
            text,
            "LOOKUP([.name],[items.name:column],[items.price:column])",
            &["range_tracks_collection"],
        );
    }
    ok(
        &mut rt,
        "VLOOKUP(A3,A2:C3,3,FALSE)",
        "LOOKUP([.name],[items.name:column:1:2],[items.price:column:1:2])",
        &[],
    );
    ok(
        &mut rt,
        "XLOOKUP(A3,A2:A4,C2:C4,0)",
        "LOOKUP([.name],[items.name:column],[items.price:column],0)",
        &["range_tracks_collection"],
    );
    ok(
        &mut rt,
        "XLOOKUP(B3+0,B2:B4,C2:C4,1/0)",
        "LOOKUP([.qty]+0,[items.qty:column],[items.price:column],1/0)",
        &["range_tracks_collection"],
    );
    // The entire rectangle must exist even when the selected column is earlier.
    ok(
        &mut rt,
        "VLOOKUP(B3,B2:D4,2,FALSE)",
        "LOOKUP([.qty],[items.qty:column],[items.price:column])",
        &["range_tracks_collection"],
    );
    ok(
        &mut rt,
        "VLOOKUP(2,B2:C4,1,FALSE)",
        "LOOKUP(2,[items.qty:column],[items.qty:column])",
        &["range_tracks_collection"],
    );
}

#[test]
fn auto_lookup_miss_publishes_and_propagates_after_reopen() {
    let mut document = fixture_document();
    let schema = document.schemas.get_mut("Items").unwrap();
    for id in ["qty", "price", "total"] {
        let field = schema.fields.get_mut(id).unwrap();
        field.field_type = FieldType::Auto;
        field.required = false;
    }
    document.entities.get_mut("r3").unwrap().fields.insert(
        "total".into(),
        Value::Formula(tachiko_workspace_engine::Expression::Reference(
            tachiko_workspace_engine::FieldRef::new("r2", "total"),
        )),
    );
    let mut runtime = Some(
        DesignerRuntime::from_document(document, "00000000-0000-4000-8000-000000000979").unwrap(),
    );
    let translated = call(&mut runtime, &request("VLOOKUP(999,B2:C4,2,FALSE)"));
    assert_eq!(translated["status"], "ok", "{translated}");
    let source = &translated["response"]["payload"]["source"];
    let updated = call(
        &mut runtime,
        &json!({
            "type": "formula_update", "expected_revision": "resident/0",
            "target": {"entity": "r2", "field": "total"}, "source": source,
        }),
    );
    assert_eq!(updated["status"], "ok", "{updated}");
    let revision = "resident/1";
    assert_eq!(
        updated["response"]["payload"]["resulting_revision"],
        revision
    );
    let actual = lookup_results(&mut runtime, revision);
    for field in actual.as_array().unwrap() {
        assert!(field["formula"].is_object(), "{field}");
        assert_eq!(
            field["calculated"],
            json!({
                "status": "failure", "code": "lookup_missing_key", "message": "#N/A"
            })
        );
    }
    let saved = runtime
        .as_ref()
        .unwrap()
        .export_project_v3(revision)
        .unwrap();
    let mut reopened = None;
    let opened = tachiko_designer_runtime::open_project(
        &mut reopened,
        &saved.bytes,
        "00000000-0000-4000-8000-000000000980",
    )
    .unwrap();
    assert_eq!(
        lookup_results(&mut reopened, &opened.bootstrap.revision),
        actual
    );

    let undone = call(
        &mut runtime,
        &json!({"type": "undo", "expected_revision": revision}),
    );
    assert_eq!(undone["status"], "ok", "{undone}");
    let after_undo = lookup_results(&mut runtime, "resident/2");
    assert_eq!(after_undo[0]["stored"]["value"].as_f64(), Some(2.0));
    assert_eq!(after_undo[1]["calculated"]["value"].as_f64(), Some(2.0));
}

fn lookup_results(runtime: &mut Option<DesignerRuntime>, revision: &str) -> Json {
    let result = call(
        runtime,
        &json!({
            "type": "query_fields", "expected_revision": revision,
            "fields": [{"entity": "r2", "field": "total"}, {"entity": "r3", "field": "total"}],
        }),
    );
    assert_eq!(result["status"], "ok", "{result}");
    result["response"]["payload"]["fields"].clone()
}

#[test]
fn auto_lookup_propagates_failed_key_column_cell() {
    let mut document = auto_lookup_key_fixture();
    document.entities.get_mut("r1").unwrap().fields.insert(
        "qty".into(),
        Value::Formula(Expression::Divide {
            left: Box::new(Expression::Number(Number::new(1.0).unwrap())),
            right: Box::new(Expression::Number(Number::default())),
        }),
    );

    let calculated = commit_auto_lookup(document, "VLOOKUP(2,B2:C4,2,FALSE)");
    assert_eq!(
        calculated,
        json!({"status": "failure", "code": "division_by_zero", "message": "#DIV/0!"})
    );
}

#[test]
fn auto_lookup_matches_calculated_text_key() {
    let mut document = auto_lookup_key_fixture();
    let matching_row = document.entities.get_mut("r1").unwrap();
    matching_row
        .fields
        .insert("qty".into(), Value::Text("needle".into()));
    matching_row
        .fields
        .insert("price".into(), Value::Number(Number::new(47.0).unwrap()));
    document.entities.get_mut("r2").unwrap().fields.insert(
        "name".into(),
        Value::Formula(Expression::Reference(FieldRef::new("r1", "qty"))),
    );

    let calculated = commit_auto_lookup(document, "VLOOKUP(A3,B2:C4,2,FALSE)");
    assert_eq!(calculated["value"].as_f64(), Some(47.0), "{calculated}");
}

fn auto_lookup_key_fixture() -> Document {
    let mut document = fixture_document();
    let schema = document.schemas.get_mut("Items").unwrap();
    for id in ["name", "qty", "total"] {
        let field = schema.fields.get_mut(id).unwrap();
        field.field_type = FieldType::Auto;
        field.required = false;
    }
    document
}

fn commit_auto_lookup(document: Document, formula: &str) -> Json {
    let mut runtime = Some(
        DesignerRuntime::from_document(document, "00000000-0000-4000-8000-000000000979").unwrap(),
    );
    let translated = call(&mut runtime, &request(formula));
    assert_eq!(translated["status"], "ok", "{translated}");
    let updated = call(
        &mut runtime,
        &json!({
            "type": "formula_update", "expected_revision": "resident/0",
            "target": {"entity": "r2", "field": "total"},
            "source": translated["response"]["payload"]["source"],
        }),
    );
    assert_eq!(updated["status"], "ok", "{updated}");
    let revision = updated["response"]["payload"]["resulting_revision"]
        .as_str()
        .unwrap();
    lookup_results(&mut runtime, revision)[0]["calculated"].clone()
}

#[test]
fn translate_a1_lookup_refuses_unsupported_shapes() {
    let mut rt = Some(fixture());
    for text in [
        "VLOOKUP(A3,A2:C4,3,TRUE)",
        "VLOOKUP(A3,A2:C4,3)",
        "VLOOKUP(A3,A2:C4,0,FALSE)",
        "VLOOKUP(A3,A2:C4,4,FALSE)",
        "VLOOKUP(A3,A2:C4,3.0,FALSE)",
        "VLOOKUP(A3,A2:C4,3,FALSE())",
        "MATCH(A3,A2:A4,1)",
        "INDEX(C2:C4,2)",
        "INDEX(C2:C4,MATCH(A3,A2:A4,1))",
        "XLOOKUP(A3,A2:A4,C2:C4,0,0)",
        "IFNA(B3,0)",
    ] {
        refused(&mut rt, &request(text), "unsupported_function");
    }
    for text in [
        "VLOOKUP(A3,A2:E3,3,FALSE)",
        "VLOOKUP(A3,A1:C4,3,FALSE)",
        "VLOOKUP(A3,A2:E4,3,FALSE)",
        "XLOOKUP(A3,A2:A3,C2:C4)",
        "INDEX(C2:C4,MATCH(A3,A2:A3,0))",
    ] {
        refused(&mut rt, &request(text), "unsupported_range");
    }
}

#[test]
fn translate_a1_lookup_recognizes_only_exported_key_wrappers() {
    let mut rt = Some(fixture());
    let escaped = |key| {
        format!("SUBSTITUTE(SUBSTITUTE(SUBSTITUTE({key},\"~\",\"~~\"),\"*\",\"~*\"),\"?\",\"~?\")")
    };
    for key in [
        "A3".to_owned(),
        "IF(ISBLANK(A3),1/0,A3)".to_owned(),
        escaped("A3"),
        escaped("IF(ISBLANK(A3),1/0,A3)"),
    ] {
        ok(
            &mut rt,
            &format!("IFNA(INDEX(C2:C4,MATCH({key},A2:A4,0)),0)"),
            "LOOKUP([.name],[items.name:column],[items.price:column],0)",
            &["range_tracks_collection"],
        );
    }
    // A different substitution is a function, not an export wrapper.
    refused(
        &mut rt,
        &request("INDEX(C2:C4,MATCH(SUBSTITUTE(A3,\"*\",\"x\"),A2:A4,0))"),
        "unsupported_function",
    );
}

#[test]
fn translate_a1_blank_guarded_lookup_key_keeps_failure_outside_ifna() {
    let mut document = fixture_document();
    document
        .schemas
        .get_mut("Items")
        .unwrap()
        .fields
        .get_mut("name")
        .unwrap()
        .required = false;
    document
        .entities
        .get_mut("r2")
        .unwrap()
        .fields
        .remove("name");
    let mut rt = Some(
        DesignerRuntime::from_document(document, "00000000-0000-4000-8000-000000000000").unwrap(),
    );
    ok(
        &mut rt,
        "IFERROR(IFNA(INDEX(C2:C4,MATCH(IF(ISBLANK(A3),1/0,A3),A2:A4,0)),42),7)",
        "iferror(LOOKUP([.name],[items.name:column],[items.price:column],42),7)",
        &["range_tracks_collection"],
    );
}

#[test]
fn deleted_row_references_persist_propagate_and_undo() {
    let mut document = auto_total_document();
    document.entities.get_mut("r2").unwrap().fields.insert(
        "total".into(),
        Value::Formula(Expression::Add {
            left: Box::new(Expression::Reference(FieldRef::new("r1", "qty"))),
            right: Box::new(Expression::AnchoredReference(FieldRef::new("r1", "price"))),
        }),
    );
    document.entities.get_mut("r3").unwrap().fields.insert(
        "total".into(),
        Value::Formula(Expression::Reference(FieldRef::new("r2", "total"))),
    );
    let mut runtime = Some(
        DesignerRuntime::from_document(document, "00000000-0000-4000-8000-000000000979").unwrap(),
    );
    let before = lookup_results(&mut runtime, "resident/0");
    let original = runtime
        .as_ref()
        .unwrap()
        .export_project_v3("resident/0")
        .unwrap()
        .bytes;
    delete_item_row(&mut runtime, "r1");
    let after = lookup_results(&mut runtime, "resident/1");
    assert_eq!(after[0]["formula"]["source"], "(#REF! + #REF!)");
    for field in after.as_array().unwrap() {
        assert_eq!(
            field["calculated"],
            json!({
                "status": "failure", "code": "reference", "message": "#REF!"
            })
        );
    }
    let saved = runtime
        .as_ref()
        .unwrap()
        .export_project_v3("resident/1")
        .unwrap();
    let mut reopened = None;
    let opened = tachiko_designer_runtime::open_project(
        &mut reopened,
        &saved.bytes,
        "00000000-0000-4000-8000-000000000980",
    )
    .unwrap();
    assert_eq!(
        lookup_results(&mut reopened, &opened.bootstrap.revision),
        after
    );

    let undone = call(
        &mut runtime,
        &json!({"type": "undo", "expected_revision": "resident/1"}),
    );
    assert_eq!(undone["status"], "ok", "{undone}");
    assert_eq!(lookup_results(&mut runtime, "resident/2"), before);
    assert_eq!(
        runtime
            .as_ref()
            .unwrap()
            .export_project_v3("resident/2")
            .unwrap()
            .bytes,
        original
    );
}

#[test]
fn deleting_an_interior_row_shrinks_a_whole_column_sum() {
    let mut document = auto_total_document();
    document.entities.get_mut("r3").unwrap().fields.insert(
        "total".into(),
        Value::Formula(Expression::ColumnTotal(
            tachiko_workspace_engine::ColumnRef::new("Items", "qty"),
        )),
    );
    let mut runtime = Some(
        DesignerRuntime::from_document(document, "00000000-0000-4000-8000-000000000979").unwrap(),
    );
    assert_eq!(
        lookup_results(&mut runtime, "resident/0")[1]["calculated"]["value"].as_f64(),
        Some(6.0)
    );
    delete_item_row(&mut runtime, "r2");
    let result = call(
        &mut runtime,
        &json!({
            "type": "query_fields", "expected_revision": "resident/1",
            "fields": [{"entity": "r3", "field": "total"}],
        }),
    );
    assert_eq!(
        result["response"]["payload"]["fields"][0]["calculated"]["value"].as_f64(),
        Some(4.0),
        "{result}"
    );
}

#[test]
fn deleting_a_text_lookup_key_persists_reference_error_until_undo() {
    let mut document = auto_total_document();
    document.entities.get_mut("r2").unwrap().fields.insert(
        "total".into(),
        Value::Formula(Expression::Lookup {
            rows: None,
            key: Box::new(Expression::Reference(FieldRef::new("r1", "name"))),
            key_column: tachiko_workspace_engine::ColumnRef::new("Items", "name"),
            result_column: tachiko_workspace_engine::ColumnRef::new("Items", "price"),
            if_missing: None,
        }),
    );
    let mut runtime = Some(
        DesignerRuntime::from_document(document, "00000000-0000-4000-8000-000000000979").unwrap(),
    );
    let before = lookup_results(&mut runtime, "resident/0")[0]["calculated"].clone();
    assert_eq!(before["value"].as_f64(), Some(2.0));

    delete_item_row(&mut runtime, "r1");
    let expected = json!({"status": "failure", "code": "reference", "message": "#REF!"});
    assert_eq!(
        lookup_results(&mut runtime, "resident/1")[0]["calculated"],
        expected
    );
    let saved = runtime
        .as_ref()
        .unwrap()
        .export_project_v3("resident/1")
        .unwrap();
    let mut reopened = None;
    let opened = tachiko_designer_runtime::open_project(
        &mut reopened,
        &saved.bytes,
        "00000000-0000-4000-8000-000000000980",
    )
    .unwrap();
    assert_eq!(
        lookup_results(&mut reopened, &opened.bootstrap.revision)[0]["calculated"],
        expected
    );

    let undone = call(
        &mut runtime,
        &json!({"type": "undo", "expected_revision": "resident/1"}),
    );
    assert_eq!(undone["status"], "ok", "{undone}");
    assert_eq!(
        lookup_results(&mut runtime, "resident/2")[0]["calculated"],
        before
    );
}

fn delete_item_row(runtime: &mut Option<DesignerRuntime>, row: &str) {
    let removed = call(
        runtime,
        &json!({
            "type": "remove_table_rows", "expected_revision": "resident/0",
            "collection": "Items", "entities": [row],
        }),
    );
    assert_eq!(removed["status"], "ok", "{removed}");
    assert_eq!(
        removed["response"]["payload"]["resulting_revision"],
        "resident/1"
    );
}

fn auto_total_document() -> Document {
    let mut document = fixture_document();
    let total = document
        .schemas
        .get_mut("Items")
        .unwrap()
        .fields
        .get_mut("total")
        .unwrap();
    total.field_type = FieldType::Auto;
    total.required = false;
    document
}

#[path = "translate_a1/positional.rs"]
mod positional;
