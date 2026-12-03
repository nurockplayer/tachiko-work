use super::{
    DesignerHost, Document, FieldType, Json, NEXT, Number, Value, add_table, export, field,
    host_for, request_json, xml,
};
use serde_json::json;

fn fixture(rows: usize, occupied: bool) -> DesignerHost {
    let mut document = Document::empty("auto-sum", "AutoSum");
    let number = |value| Some(Value::Number(Number::new(value).unwrap()));
    add_table(
        &mut document,
        "items",
        "items",
        "Items",
        vec![
            field("item", FieldType::Text, false),
            field("qty", FieldType::Number, false),
            field("rate", FieldType::Number, false),
            field("when", FieldType::Date, false),
        ],
        (1..=rows)
            .map(|row| match row {
                9 if occupied => vec![None, None, number(42.0)],
                9 => vec![],
                _ => vec![None, number(row as f64), number(10.0)],
            })
            .collect(),
    );
    add_table(
        &mut document,
        "other",
        "other",
        "Other",
        vec![field("qty", FieldType::Number, false)],
        vec![vec![number(5.0)]],
    );
    host_for(document)
}

fn sum_request(positions: impl IntoIterator<Item = usize>) -> Json {
    let rows = positions
        .into_iter()
        .map(|position| json!({"collection": "items", "position": position}))
        .collect::<Vec<_>>();
    json!({"type":"auto_sum", "expected_revision":"resident/0", "collection":"items",
        "fields":["qty", "rate"], "rows":rows})
}

fn table(host: &mut DesignerHost, revision: &str) -> Json {
    request_json(
        host,
        &json!({
            "type":"query_table", "collection":"items", "expected_revision":revision,
        }),
    )["response"]["payload"]
        .clone()
}

fn assert_totals(host: &mut DesignerHost, revision: &str, targets: &Json, qty: f64) {
    let reply = request_json(
        host,
        &json!({
            "type":"query_fields", "expected_revision":revision, "fields":targets,
        }),
    );
    let fields = &reply["response"]["payload"]["fields"];
    assert_eq!(fields[0]["calculated"]["value"].as_f64(), Some(qty));
    assert_eq!(fields[1]["calculated"]["value"].as_f64(), Some(80.0));
}

fn edit_qty(host: &mut DesignerHost, revision: &str) {
    request_json(
        host,
        &json!({
            "type":"edit_cells", "expected_revision":revision,
            "edits":[{"target":{"entity":"items-r001", "field":"qty"},
                "input":{"kind":"number", "input":"20"}}],
        }),
    );
}

#[test]
fn totals_render_recalculate_reopen_and_export() {
    let mut host = fixture(9, false);
    let reply = request_json(&mut host, &sum_request(1..=8));
    let result = &reply["response"]["payload"];
    assert_eq!(result["publication"]["base_revision"], "resident/0");
    assert_eq!(result["publication"]["resulting_revision"], "resident/1");
    let targets = &result["targets"];
    assert_eq!(
        targets,
        &json!([
            {"entity":"items-r008", "field":"qty"}, {"entity":"items-r008", "field":"rate"},
        ])
    );
    assert_totals(&mut host, "resident/1", targets, 36.0);
    let table = table(&mut host, "resident/1");
    let rows: Vec<_> = table["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| &r["id"])
        .collect();
    for (field, text) in [("qty", "=SUM(B2:B9)"), ("rate", "=SUM(C2:C9)")] {
        let rendered = request_json(
            &mut host,
            &json!({
                "type":"render_a1_formula", "expected_revision":"resident/1", "collection_id":"items",
                "row_entity_id":"items-r008", "target_field_id":field,
                "geometry":{"header_row":1, "rows":rows, "columns":["item","qty","rate","when"]},
            }),
        );
        let source = rendered["response"]["payload"]["source"].as_str().unwrap();
        assert_eq!(format!("={source}"), text);
    }
    edit_qty(&mut host, "resident/1");
    assert_totals(&mut host, "resident/2", targets, 54.0);
    let saved = host.export_portable_ro(b"resident/2");
    let bytes = saved
        .bytes
        .unwrap_or_else(|| panic!("{}", String::from_utf8_lossy(&saved.reply)));
    let opened: Json =
        serde_json::from_slice(&host.open_portable_ro(&bytes, NEXT.as_bytes())).unwrap();
    assert_eq!(opened["status"], "ok", "{opened}");
    assert_totals(&mut host, "resident/0", targets, 54.0);
    request_json(
        &mut host,
        &json!({
            "type":"edit_cells", "expected_revision":"resident/0",
            "edits":[{"target":{"entity":"items-r001", "field":"qty"},
                "input":{"kind":"number", "input":"30"}}],
        }),
    );
    assert_totals(&mut host, "resident/1", targets, 64.0);
    let (reply, bytes) = export(&mut host, "resident/1", "items", "xlsx");
    assert_eq!(reply["status"], "ok", "{reply}");
    let sheet = xml(&bytes.unwrap(), "xl/worksheets/sheet1.xml");
    for (address, body) in [
        ("B10", "<f>SUM(B2:B9)</f><v>64</v>"),
        ("C10", "<f>SUM(C2:C9)</f><v>80</v>"),
    ] {
        let (_, cell) = sheet.split_once(&format!("<c r=\"{address}\"")).unwrap();
        assert!(cell.split_once("</c>").unwrap().0.contains(body), "{cell}");
    }
}

#[test]
fn one_undo_restores_existing_or_new_destination() {
    for count in [8, 9] {
        let mut host = fixture(count, false);
        let before = table(&mut host, "resident/0");
        let reply = request_json(&mut host, &sum_request(1..=8));
        let result = &reply["response"]["payload"];
        assert_eq!(result["publication"]["resulting_revision"], "resident/1");
        let after = table(&mut host, "resident/1");
        assert_eq!(after["rows"].as_array().unwrap().len(), 9);
        assert_eq!(after["rows"][8]["id"], result["targets"][0]["entity"]);
        assert_eq!(after["rows"][8]["id"], result["targets"][1]["entity"]);
        assert_totals(&mut host, "resident/1", &result["targets"], 36.0);
        request_json(
            &mut host,
            &json!({"type":"undo", "expected_revision":"resident/1"}),
        );
        assert_eq!(table(&mut host, "resident/2")["rows"], before["rows"]);
    }
}

fn assert_refusal(host: &mut DesignerHost, request: Json, code: &str) -> Json {
    let before = table(host, "resident/0");
    let reply: Json =
        serde_json::from_slice(&host.request(&serde_json::to_vec(&request).unwrap())).unwrap();
    assert_eq!(reply["status"], "error", "{reply}");
    let error = &reply["error"];
    assert_eq!(error["code"], code, "{reply}");
    assert_eq!(error["current_revision"], "resident/0");
    assert_eq!(table(host, "resident/0"), before);
    error.clone()
}

#[test]
fn refusals_leave_revision_and_grid_unchanged() {
    let mut host = fixture(9, true);
    let mut stale = sum_request(1..=8);
    stale["expected_revision"] = "resident/1".into();
    assert_refusal(&mut host, stale, "stale_revision");
    let mut cross_table = sum_request(1..=8);
    cross_table["rows"][1] = json!({"collection":"other", "position":1});
    assert_refusal(&mut host, cross_table, "auto_sum_cross_table");
    assert_refusal(&mut host, sum_request([1, 3]), "auto_sum_non_contiguous");
    for field in ["item", "when"] {
        let mut request = sum_request(1..=8);
        request["fields"][1] = field.into();
        assert_refusal(&mut host, request, "auto_sum_unsupported_column");
    }
    assert_refusal(
        &mut host,
        sum_request(1..=8),
        "auto_sum_destination_occupied",
    );

    let mut full = fixture(128, false);
    let capacity = assert_refusal(&mut full, sum_request(121..=128), "capacity_exceeded");
    assert_eq!(capacity["limit"], "table_rows");
    assert_eq!(capacity["maximum"], 128);
    assert_eq!(capacity["attempted"], 129);
}
