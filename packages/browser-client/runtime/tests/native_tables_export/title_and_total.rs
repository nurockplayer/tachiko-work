use super::{DesignerHost, HostReply, Json, NEXT, OCCURRENCE, export, xml};
use serde_json::json;

fn import(host: &mut DesignerHost, bytes: &[u8], types: &[&str], header_rows: &[u32]) -> Json {
    let reply = host.spreadsheet(
        &serde_json::to_vec(&json!({
            "type":"import", "format":"xlsx", "install":true, "occurrence_id":OCCURRENCE,
            "csv_options":{"delimiter":",", "header":true, "header_rows":header_rows},
            "selection":{"column_types":[types], "extra_columns":[[]]},
        }))
        .unwrap(),
        bytes,
    );
    let result: Json = serde_json::from_slice(&reply.reply).unwrap();
    assert_eq!(result["status"], "ok", "{result}");
    result["response"]["payload"].clone()
}

fn imported_xlsx(host: &mut DesignerHost, imported: &Json, revision: &str) -> String {
    let HostReply { reply, bytes } = host.spreadsheet(
        &serde_json::to_vec(&json!({
            "type":"export", "expected_revision":revision, "format":"xlsx",
            "metadata":imported["metadata"],
            "collection":imported["opened"]["bootstrap"]["default_collection"],
        }))
        .unwrap(),
        &[],
    );
    let result: Json = serde_json::from_slice(&reply).unwrap();
    assert_eq!(result["status"], "ok", "{result}");
    xml(&bytes.unwrap(), "xl/worksheets/sheet1.xml")
}

fn assert_cell(sheet: &str, address: &str, body: &str) {
    let cell = sheet
        .split_once(&format!("<c r=\"{address}\""))
        .unwrap_or_else(|| panic!("missing {address}: {sheet}"))
        .1;
    assert!(
        cell.split_once("</c>").unwrap().0.contains(body),
        "{address}: {sheet}"
    );
}

#[test]
fn travel_title_and_live_total_survive_xlsx_export_and_project_reopen() {
    let mut host = DesignerHost::new();
    let imported = import(
        &mut host,
        include_bytes!("../excel_samples/24-title-and-total.xlsx"),
        &["text", "number", "text"],
        &[],
    );
    let output = imported_xlsx(&mut host, &imported, "resident/0");
    assert_cell(&output, "A1", "November travel approvals");
    assert_cell(&output, "B3", ">Amount</t>");
    assert_cell(&output, "A6", ">Total</t>");
    assert_cell(&output, "B6", "<f>SUM(B4:B5)</f><v>62000</v>");

    let sheet = &imported["metadata"]["sheets"][0];
    let reply = host.request(&serde_json::to_vec(&json!({
        "type":"edit_cells", "expected_revision":"resident/0",
        "edits":[{
            "target":{"entity":sheet["rows"][0]["entity_id"], "field":sheet["columns"][1]["field_id"]},
            "input":{"kind":"number", "input":"36000"},
        }],
    })).unwrap());
    let result: Json = serde_json::from_slice(&reply).unwrap();
    assert_eq!(result["status"], "ok", "{result}");
    let output = imported_xlsx(&mut host, &imported, "resident/1");
    assert_cell(&output, "B6", "<f>SUM(B4:B5)</f><v>63000</v>");

    let project = host.export_project_v3(b"resident/1");
    let project_reply: Json = serde_json::from_slice(&project.reply).unwrap();
    assert_eq!(project_reply["status"], "ok", "{project_reply}");
    let mut reopened = DesignerHost::new();
    let opened: Json =
        serde_json::from_slice(&reopened.open_project(&project.bytes.unwrap(), NEXT.as_bytes()))
            .unwrap();
    assert_eq!(opened["status"], "ok", "{opened}");
    let collection = opened["response"]["payload"]["bootstrap"]["default_collection"]
        .as_str()
        .unwrap();
    let (reply, bytes) = export(&mut reopened, "resident/0", collection, "xlsx");
    assert_eq!(reply["status"], "ok", "{reply}");
    let output = xml(&bytes.unwrap(), "xl/worksheets/sheet1.xml");
    assert_cell(&output, "A1", "November travel approvals");
    assert_cell(&output, "B3", ">Amount</t>");
    assert_cell(&output, "B6", "<f>SUM(B4:B5)</f><v>63000</v>");
}

#[test]
fn title_spacer_and_live_total_survive_portable_ro_roundtrip_and_reimport() {
    let mut host = DesignerHost::new();
    let types = ["text", "number", "text"];
    let imported = import(
        &mut host,
        include_bytes!("../excel_samples/24-title-and-total.xlsx"),
        &types,
        &[],
    );
    let project = host.export_portable_ro(b"resident/0");
    let saved = project
        .bytes
        .unwrap_or_else(|| panic!("{}", String::from_utf8_lossy(&project.reply)));
    assert!(xml(&saved, "package.json").contains("\"payload_format_version\": 4"));
    let mut reopened = DesignerHost::new();
    let opened: Json =
        serde_json::from_slice(&reopened.open_portable_ro(&saved, NEXT.as_bytes())).unwrap();
    assert_eq!(opened["status"], "ok", "{opened}");
    let collection = opened["response"]["payload"]["bootstrap"]["default_collection"]
        .as_str()
        .unwrap();
    let (reply, bytes) = export(&mut reopened, "resident/0", collection, "xlsx");
    assert_eq!(reply["status"], "ok", "{reply}");
    let bytes = bytes.unwrap();
    let sheet = xml(&bytes, "xl/worksheets/sheet1.xml");
    assert_cell(&sheet, "A1", "November travel approvals");
    assert_cell(&sheet, "B3", ">Amount</t>");
    for address in ["A2", "B2", "C2"] {
        assert!(!sheet.contains(&format!("<c r=\"{address}\"")), "{sheet}");
    }
    assert_cell(&sheet, "A6", ">Total</t>");
    assert_cell(&sheet, "B6", "<f>SUM(B4:B5)</f><v>62000</v>");

    let reimported = import(&mut DesignerHost::new(), &bytes, &types, &[]);
    assert_eq!(table_contents(&reimported), table_contents(&imported));
}

fn table_contents(imported: &Json) -> (Vec<Json>, Vec<Vec<Json>>) {
    let table = &imported["opened"]["table"];
    let columns = table["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|column| json!([column["display_name"], column["field_type"]]))
        .collect();
    let rows = table["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            row["fields"]
                .as_array()
                .unwrap()
                .iter()
                .map(|field| json!([field["stored"], field["calculated"]]))
                .collect()
        })
        .collect();
    (columns, rows)
}

#[test]
fn invoice_keeps_formula_cells_and_live_total_in_source_rows() {
    let mut host = DesignerHost::new();
    let imported = import(
        &mut host,
        include_bytes!("../excel_samples/01-sheet-invoice.xlsx"),
        &["text", "number", "number", "number"],
        &[],
    );
    let output = imported_xlsx(&mut host, &imported, "resident/0");
    assert_cell(&output, "D4", "<f>(B4*C4)</f><v>35</v>");
    assert_cell(&output, "A9", ">Total</t>");
    assert_cell(&output, "D9", "<f>SUM(D4:D8)</f><v>197.9</v>");
}

#[test]
fn quotation_uses_explicit_row_four_and_exports_its_live_total() {
    let mut host = DesignerHost::new();
    let imported = import(
        &mut host,
        include_bytes!("../excel_samples/11-見積書.xlsx"),
        &["text", "number", "number", "number", "number"],
        &[4],
    );
    let output = imported_xlsx(&mut host, &imported, "resident/0");
    assert_cell(&output, "A1", ">見積書</t>");
    assert_cell(&output, "A4", ">品目</t>");
    assert_cell(&output, "E7", "<f>SUM(E5:E6)</f><v>36000</v>");
}
