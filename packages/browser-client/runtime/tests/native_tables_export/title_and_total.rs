use super::source_xlsx::{check_libreoffice, xml_entries};
use super::{DesignerHost, HostReply, Json, NEXT, OCCURRENCE, add_table, export, field, xml};
use serde_json::json;
use tachiko_storage::{encode_portable_package_v1, encode_roproj_v3_with_presentation, style_id};
use tachiko_workspace_engine::{
    CellStyle, Document, FieldType, FooterAggregate, Number, NumberFormat, NumberFormatKind,
    PresentationStore, TablePresentation, Value,
};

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
fn native_table_sum_footers_keep_currency_and_percent_formats_with_bold_data() {
    let columns = [
        ("amount", NumberFormatKind::Currency { code: "USD".into() }),
        ("rate", NumberFormatKind::Percent),
    ];
    let mut document = Document::empty("budget", "Budget");
    add_table(
        &mut document,
        "budget",
        "budget",
        "Budget",
        columns
            .into_iter()
            .map(|(id, kind)| {
                let mut definition = field(id, FieldType::Number, false);
                definition.number_format = Some(NumberFormat {
                    decimals: 2,
                    thousands_separator: id == "amount",
                    kind,
                });
                definition
            })
            .collect(),
        vec![vec![
            Some(Value::Number(Number::new(1234.5).unwrap())),
            Some(Value::Number(Number::new(0.25).unwrap())),
        ]],
    );
    let bold = CellStyle {
        bold: Some(true),
        ..CellStyle::default()
    };
    let bold_id = style_id(&bold).unwrap();
    let mut presentation = PresentationStore::default();
    presentation.styles.insert(bold_id.clone(), bold);
    presentation.tables.insert(
        "budget".into(),
        TablePresentation {
            column_styles: ["amount", "rate"]
                .into_iter()
                .map(|id| (id.into(), bold_id.clone()))
                .collect(),
            footer: ["amount", "rate"]
                .into_iter()
                .map(|id| (id.into(), FooterAggregate::Sum))
                .collect(),
            ..TablePresentation::default()
        },
    );
    let tree = encode_roproj_v3_with_presentation(&document, &presentation).unwrap();
    let project = encode_portable_package_v1(&tree).unwrap();
    let mut host = DesignerHost::new();
    let opened: Json =
        serde_json::from_slice(&host.open_portable_ro(&project, OCCURRENCE.as_bytes())).unwrap();
    assert_eq!(opened["status"], "ok", "{opened}");
    let (reply, bytes) = export(&mut host, "resident/0", "budget", "xlsx");
    assert_eq!(reply["status"], "ok", "{reply}");
    let bytes = bytes.unwrap();
    let styles = xml(&bytes, "xl/styles.xml");
    let (_, cell_formats) = styles.split_once("<cellXfs").unwrap();
    let (cell_formats, _) = cell_formats.split_once("</cellXfs>").unwrap();
    let xfs = xml_entries(
        format!("<cellXfs{cell_formats}</cellXfs>").as_bytes(),
        b"xf",
    );
    let formats = xml_entries(styles.as_bytes(), b"numFmt");
    let sheet = xml(&bytes, "xl/worksheets/sheet1.xml");
    let cells = xml_entries(sheet.as_bytes(), b"c");
    for (address, formula, expected) in [
        ("A3", "<f>SUM(A2:A2)</f>", r#""USD" #,##0.00"#),
        ("B3", "<f>SUM(B2:B2)</f>", "0.00%"),
    ] {
        assert_cell(&sheet, address, formula);
        let cell = cells.iter().find(|cell| cell["r"] == address).unwrap();
        let xf = &xfs[cell["s"].parse::<usize>().unwrap()];
        let format = formats.iter().find(|fmt| fmt["numFmtId"] == xf["numFmtId"]);
        assert_eq!(
            format.map(|fmt| fmt["formatCode"].as_str()),
            Some(expected),
            "{address}"
        );
    }
}

#[test]
fn empty_native_table_exports_recalculable_footer_aggregates() {
    let cases = [
        ("a-sum", FooterAggregate::Sum, "A2", "0", "0"),
        ("b-min", FooterAggregate::Minimum, "B2", "0", "0"),
        ("c-max", FooterAggregate::Maximum, "C2", "0", "0"),
        ("d-count", FooterAggregate::Count, "D2", "0", "0"),
        (
            "e-average",
            FooterAggregate::Average,
            "E2",
            "0/0",
            "#DIV/0!",
        ),
    ];
    let mut document = Document::empty("empty-footer", "Empty footer");
    add_table(
        &mut document,
        "items",
        "items",
        "Items",
        cases
            .iter()
            .map(|(id, ..)| field(id, FieldType::Number, false))
            .collect(),
        vec![],
    );
    let mut presentation = PresentationStore::default();
    presentation.tables.insert(
        "items".into(),
        TablePresentation {
            footer: cases
                .iter()
                .map(|(id, aggregate, ..)| ((*id).into(), *aggregate))
                .collect(),
            ..TablePresentation::default()
        },
    );
    let tree = encode_roproj_v3_with_presentation(&document, &presentation).unwrap();
    let project = encode_portable_package_v1(&tree).unwrap();
    let mut host = DesignerHost::new();
    let opened: Json =
        serde_json::from_slice(&host.open_portable_ro(&project, OCCURRENCE.as_bytes())).unwrap();
    assert_eq!(opened["status"], "ok", "{opened}");
    let (reply, bytes) = export(&mut host, "resident/0", "items", "xlsx");
    assert_eq!(reply["status"], "ok", "{reply}");
    let bytes = bytes.unwrap();
    let path = "xl/worksheets/sheet1.xml";
    let sheet = xml(&bytes, path);
    for (_, _, address, formula, value) in cases {
        assert_cell(&sheet, address, &format!("<f>{formula}</f><v>{value}</v>"));
    }
    if let Some(recalculated) = check_libreoffice(&bytes) {
        let sheet = xml(&recalculated, path);
        for (_, _, address, _, value) in cases {
            assert_cell(&sheet, address, &format!("<v>{value}</v>"));
        }
    }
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
