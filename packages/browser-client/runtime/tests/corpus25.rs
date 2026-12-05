//! Corpus 25 through the native runtime boundary, with a generated workbook.
#![cfg(not(target_arch = "wasm32"))]

use std::fmt::Write as _;
use std::io::{Cursor, Read, Write as _};

use serde_json::{Value, json};
use tachiko_designer_runtime::{
    host_bridge::{DesignerHost, HostReply},
    interop_adapter::{ImportOptions, export_xlsx, import_csv},
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const FIRST: &str = "00000000-0000-4000-8000-000000000025";
const SECOND: &str = "00000000-0000-4000-8000-000000000026";
const ROWS: u32 = 20_000;
const EDITS: [u32; 3] = [1, ROWS / 2, ROWS];

fn zone(row: u32) -> &'static str {
    ["East", "West", "North"][(row % 3) as usize]
}

fn worksheet(rows: u32, formula: bool) -> String {
    let mut xml = String::from(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
    );
    xml.push_str(r#"<row r="1"><c r="A1" t="inlineStr"><is><t>Record ID</t></is></c><c r="B1" t="inlineStr"><is><t>Units</t></is></c><c r="C1" t="inlineStr"><is><t>Zone</t></is></c></row>"#);
    for row in 1..=rows {
        let r = row + 1;
        let units = row % 401;
        let expression = if formula && row == rows {
            "<f>1+1</f>"
        } else {
            ""
        };
        write!(xml, r#"<row r="{r}"><c r="A{r}" t="inlineStr"><is><t>STK-{row:05}</t></is></c><c r="B{r}">{expression}<v>{units}</v></c><c r="C{r}" t="inlineStr"><is><t>{}</t></is></c></row>"#, zone(row)).unwrap();
    }
    xml.push_str("</sheetData></worksheet>");
    xml
}

fn xlsx(xml: &str) -> Vec<u8> {
    let mut template = import_csv(b"a,b,c\n1,2,3\n", &ImportOptions::default()).unwrap();
    template.sheets[0].name = "Transactions".into();
    let mut input = ZipArchive::new(Cursor::new(export_xlsx(&template).unwrap())).unwrap();
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for index in 0..input.len() {
        let mut entry = input.by_index(index).unwrap();
        output.start_file(entry.name(), options).unwrap();
        if entry.name() == "xl/worksheets/sheet1.xml" {
            output.write_all(xml.as_bytes()).unwrap();
        } else {
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            output.write_all(&bytes).unwrap();
        }
    }
    output.finish().unwrap().into_inner()
}

fn sheet(host: &mut DesignerHost, request: &Value, source: &[u8]) -> HostReply {
    host.spreadsheet(&serde_json::to_vec(request).unwrap(), source)
}

fn decode(reply: &[u8]) -> Value {
    serde_json::from_slice(reply).unwrap()
}

fn ok(reply: &[u8]) -> Value {
    let mut reply = decode(reply);
    assert_eq!(reply["status"], "ok", "{}", reply["error"]);
    reply["response"]["payload"].take()
}

fn inspect(host: &mut DesignerHost, source: &[u8], working: bool) -> Value {
    let mut request = json!({
        "type": "inspect", "format": "xlsx",
        "csv_options": {"delimiter": ",", "header": true},
    });
    if working {
        request["profile"] = json!("working_size");
    }
    decode(&sheet(host, &request, source).reply)
}

fn assert_capacity(reply: &Value, limit: &str, maximum: u32, attempted: u32, collection: &str) {
    assert_eq!(
        reply["error"]["code"], "capacity_exceeded",
        "{}",
        reply["error"]
    );
    assert_eq!(
        (
            &reply["error"]["limit"],
            &reply["error"]["maximum"],
            &reply["error"]["attempted"],
            &reply["error"]["collection"]
        ),
        (
            &json!(limit),
            &json!(maximum),
            &json!(attempted),
            &json!(collection)
        )
    );
}

fn ordinary_xml_refusal_is_typed() {
    let mut host = DesignerHost::new();
    let source = xlsx(&worksheet(ROWS, false));
    assert_capacity(
        &inspect(&mut host, &source, false),
        "xml_nodes",
        100_000,
        100_001,
        "xl/worksheets/sheet1.xml",
    );
}

fn working_size_rows_and_invalid_xml_refusals() {
    let mut host = DesignerHost::new();
    ok(&host.request(
        br#"{"type":"new_tracker","occurrence_id":"00000000-0000-4000-8000-000000000025"}"#,
    ));
    let before = host.observe_occurrence();
    let malformed = xlsx(&worksheet(1, false).replace("</sheetData>", "</wrong>"));
    let reply = inspect(&mut host, &malformed, false);
    assert_eq!(reply["error"]["code"], "invalid_project");
    assert_capacity(
        &inspect(&mut host, &xlsx(&worksheet(ROWS + 1, false)), true),
        "table_rows",
        ROWS,
        ROWS + 1,
        "Transactions",
    );
    assert_capacity(
        &inspect(&mut host, &xlsx(&worksheet(10_001, true)), true),
        "table_rows",
        10_000,
        10_001,
        "Transactions",
    );
    assert_eq!(host.observe_occurrence(), before);
}

fn import(host: &mut DesignerHost, source: &[u8]) -> Value {
    ok(&sheet(
        host,
        &json!({
            "type": "import", "format": "xlsx", "profile": "working_size",
            "csv_options": {"delimiter": ",", "header": true},
            "occurrence_id": FIRST, "install": true,
            "selection": {"column_types": [["text", "number", "text"]], "extra_columns": [[]]},
        }),
        source,
    )
    .reply)
}

fn command(host: &mut DesignerHost, request: &Value) -> Value {
    ok(&host.request(&serde_json::to_vec(request).unwrap()))
}

fn edit_units(host: &mut DesignerHost, collection: &Value, revision: &mut Value, row: u32) {
    let window = command(
        host,
        &json!({
            "type": "query_table_window", "expected_revision": revision,
            "collection": collection, "start": row - 1, "count": 1,
        }),
    );
    assert_eq!(window["total_rows"], ROWS);
    let change = command(
        host,
        &json!({
            "type": "edit_scalar", "expected_revision": revision,
            "target": window["rows"][0]["fields"][1]["target"],
            "input": {"kind": "number", "input": "999"},
        }),
    );
    *revision = change["resulting_revision"].clone();
    for action in ["undo", "redo"] {
        *revision = command(
            host,
            &json!({"type": action, "expected_revision": revision}),
        )["resulting_revision"]
            .clone();
        let window = command(
            host,
            &json!({
                "type": "query_table_window", "expected_revision": revision,
                "collection": collection, "start": row - 1, "count": 1,
            }),
        );
        let expected = if action == "undo" { row % 401 } else { 999 };
        assert_eq!(
            window["rows"][0]["fields"][1]["stored"]["value"].as_f64(),
            Some(f64::from(expected))
        );
    }
}

fn expected_units(row: u32) -> u32 {
    if EDITS.contains(&row) { 999 } else { row % 401 }
}

fn check_csv(bytes: &[u8]) {
    let mut lines = std::str::from_utf8(bytes).unwrap().lines();
    assert_eq!(lines.next(), Some("Record ID,Units,Zone"));
    for row in 1..=ROWS {
        assert_eq!(
            lines.next().unwrap(),
            format!("STK-{row:05},{},{}", expected_units(row), zone(row))
        );
    }
    assert_eq!(lines.next(), None);
}

fn check_xlsx(host: &mut DesignerHost, bytes: &[u8]) {
    let preview = inspect(host, bytes, true);
    assert_eq!(preview["status"], "ok", "{}", preview["error"]);
    let sheet = &preview["response"]["payload"]["sheets"][0];
    assert_eq!(sheet["name"], "Transactions");
    assert_eq!(sheet["columns"][0]["name"], "Record ID");
    assert_eq!(sheet["columns"][1]["name"], "Units");
    assert_eq!(sheet["columns"][2]["name"], "Zone");
    let rows = sheet["rows"].as_array().unwrap();
    assert_eq!(rows.len(), ROWS as usize);
    for (row, actual) in (1..=ROWS).zip(rows) {
        assert_eq!(actual.as_array().unwrap().len(), 3);
        for (cell, expected) in actual.as_array().unwrap().iter().zip([
            json!(format!("STK-{row:05}")),
            json!(f64::from(expected_units(row))),
            json!(zone(row)),
        ]) {
            assert_eq!(cell["value"]["value"], expected, "row {row}");
        }
    }
}

fn overwrite(host: &mut DesignerHost) -> HostReply {
    let expected = ok(&host.observe_occurrence());
    sheet(
        host,
        &json!({"type": "export_xlsx_overwrite", "expected": expected}),
        &[],
    )
}

fn assert_resident_row_limit(host: &mut DesignerHost, collection: &Value, revision: &Value) {
    let request = json!({
        "type": "insert_row", "expected_revision": revision, "collection": collection,
        "initializers": [],
    });
    let reply = decode(&host.request(&serde_json::to_vec(&request).unwrap()));
    assert_capacity(
        &reply,
        "table_rows",
        ROWS,
        ROWS + 1,
        collection.as_str().unwrap(),
    );
}

#[test]
fn corpus25_working_size_save_reopen_and_export() {
    ordinary_xml_refusal_is_typed();
    working_size_rows_and_invalid_xml_refusals();

    let mut host = DesignerHost::new();
    let source = xlsx(&worksheet(ROWS, false));
    let preview = inspect(&mut host, &source, true);
    assert_eq!(preview["status"], "ok", "{}", preview["error"]);
    drop(preview);
    let imported = import(&mut host, &source);
    let metadata = &imported["metadata"];
    let collection = &metadata["sheets"][0]["schema_id"];
    let mut revision = imported["opened"]["bootstrap"]["revision"].clone();
    assert_eq!(imported["opened"]["window"]["total_rows"], ROWS);
    for row in EDITS {
        edit_units(&mut host, collection, &mut revision, row);
    }

    let overwrite_result = overwrite(&mut host);
    ok(&overwrite_result.reply);
    check_xlsx(&mut host, &overwrite_result.bytes.unwrap());

    let saved = host.export_project_v3(revision.as_str().unwrap().as_bytes());
    ok(&saved.reply);
    drop(host);
    let mut reopened = DesignerHost::new();
    let opened = ok(&sheet(&mut reopened, &json!({
        "type": "open_project", "occurrence_id": SECOND, "metadata": metadata, "profile": "working_size",
    }), &saved.bytes.unwrap()).reply);
    assert_eq!(opened["window"]["total_rows"], ROWS);
    assert_resident_row_limit(&mut reopened, collection, &opened["bootstrap"]["revision"]);
    let refused = decode(&overwrite(&mut reopened).reply);
    assert_eq!(refused["error"]["code"], "xlsx_overwrite_refused");
    assert_eq!(
        refused["error"]["diagnostics"][0]["code"],
        "xlsx_source_unavailable"
    );

    for format in ["csv", "xlsx"] {
        let exported = sheet(
            &mut reopened,
            &json!({
                "type": "export", "expected_revision": opened["bootstrap"]["revision"],
                "metadata": metadata, "format": format, "collection": collection,
            }),
            &[],
        );
        ok(&exported.reply);
        let bytes = exported.bytes.unwrap();
        if format == "csv" {
            check_csv(&bytes);
        } else {
            check_xlsx(&mut reopened, &bytes);
        }
    }
}
