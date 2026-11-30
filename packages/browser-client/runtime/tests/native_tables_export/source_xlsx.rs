use std::{
    collections::BTreeMap,
    io::{Cursor, Read, Write},
    path::Path,
};

use serde_json::{Value, json};
use tachiko_designer_runtime::{
    host_bridge::{DesignerHost, HostReply},
    interop_adapter::{SourceSheet, SourceValue, import_xlsx},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

use super::OCCURRENCE;

const BUDGET: &[u8] = include_bytes!("fixtures/10-department-budget.xlsx");
const FIXTURES: [(&str, &[u8]); 4] = [
    (
        "01-sheet-invoice.xlsx",
        include_bytes!("fixtures/01-sheet-invoice.xlsx"),
    ),
    (
        "05-work-household.xlsx",
        include_bytes!("fixtures/05-work-household.xlsx"),
    ),
    ("10-department-budget.xlsx", BUDGET),
    ("19-hidden.xlsx", include_bytes!("fixtures/19-hidden.xlsx")),
];
const FIRST_SHEET: &str = "xl/worksheets/sheet1.xml";

fn ok(reply: &[u8]) -> Value {
    let wire: Value = serde_json::from_slice(reply).unwrap();
    assert_eq!(wire["status"], "ok", "{wire}");
    wire["response"]["payload"].clone()
}

fn send(host: &mut DesignerHost, request: &Value, bytes: &[u8]) -> HostReply {
    host.spreadsheet(&serde_json::to_vec(request).unwrap(), bytes)
}

fn column_type(sheet: &SourceSheet, column: usize) -> &'static str {
    let mut kind = None;
    for row in &sheet.rows {
        let cell = &row[column];
        let next = match &cell.value {
            SourceValue::Empty => continue,
            SourceValue::Number { .. } => "number",
            SourceValue::Boolean { .. } => "boolean",
            SourceValue::Date { .. } => "date",
            SourceValue::Text { value } if tachiko_workspace_engine::Date::parse(value).is_ok() => {
                "date"
            }
            SourceValue::Text { value } if plain_number(value) => "number",
            SourceValue::Text { .. } => return "text",
        };
        if kind.is_some_and(|kind| kind != next) {
            return "text";
        }
        kind = Some(next);
    }
    kind.unwrap_or("text")
}

fn plain_number(text: &str) -> bool {
    let (integer, decimal) = text
        .trim_start_matches('-')
        .split_once('.')
        .unwrap_or((text.trim_start_matches('-'), ""));
    let written = format!("{integer}{decimal}");
    if integer.is_empty()
        || (integer.starts_with('0') && integer.len() != 1)
        || !written.bytes().all(|byte| byte.is_ascii_digit())
        || written.trim_start_matches('0').len() > 15
    {
        return false;
    }
    let normalized = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text
    };
    text.parse::<f64>()
        .is_ok_and(|number| number.to_string() == normalized)
}

fn edit_and_save(original: &[u8]) -> (usize, String, HostReply) {
    let source = import_xlsx(original).unwrap();
    let types: Vec<Vec<_>> = source
        .sheets
        .iter()
        .map(|sheet| {
            (0..sheet.columns.len())
                .map(|index| column_type(sheet, index))
                .collect()
        })
        .collect();
    let extra_columns = vec![Vec::<Value>::new(); types.len()];
    let mut host = DesignerHost::new();
    let opened = ok(&send(
        &mut host,
        &json!({
            "type":"import", "format":"xlsx", "install":true, "occurrence_id":OCCURRENCE,
            "csv_options":{"delimiter":",", "header":true},
            "selection":{"column_types":types, "extra_columns":extra_columns}
        }),
        original,
    )
    .reply);
    let ids = &opened["metadata"]["sheets"][0];
    let (column, text) = source.sheets[0].rows[0]
        .iter()
        .enumerate()
        .find_map(|(column, cell)| match &cell.value {
            SourceValue::Text { value } if types[0][column] == "text" => {
                Some((column, format!("{value} [audit edit]")))
            }
            _ => None,
        })
        .unwrap();
    let edited = ok(&host.request(&serde_json::to_vec(&json!({
        "type":"edit_cells", "expected_revision":"resident/0",
        "edits":[{"target":{"entity":ids["rows"][0]["entity_id"], "field":ids["columns"][column]["field_id"]},
            "input":{"kind":"text","value":text}}]
    })).unwrap()));
    let expected = ok(&host.observe_occurrence());
    assert_eq!(expected["revision"], edited["resulting_revision"]);
    let reply = send(
        &mut host,
        &json!({"type":"export_xlsx_overwrite", "expected":expected}),
        &[],
    );
    (column, text, reply)
}

fn parts(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut zip = ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|index| {
            let mut entry = zip.by_index(index).unwrap();
            let mut contents = Vec::new();
            entry.read_to_end(&mut contents).unwrap();
            (entry.name().to_owned(), contents)
        })
        .collect()
}

fn check_saved(original: &[u8], column: usize, text: String, saved: HostReply) {
    let receipt = ok(&saved.reply);
    let output = saved.bytes.unwrap();
    let mut expected = import_xlsx(original).unwrap().sheets;
    expected[0].rows[0][column].value = SourceValue::Text { value: text };
    assert_eq!(import_xlsx(&output).unwrap().sheets, expected);

    let before = parts(original);
    let after = parts(&output);
    assert!(before.keys().eq(after.keys()));
    assert_ne!(before[FIRST_SHEET], after[FIRST_SHEET]);
    for (path, original) in before
        .iter()
        .filter(|(path, _)| path.as_str() != FIRST_SHEET)
    {
        if after[path] != *original {
            assert!(
                receipt["ledger"].as_array().unwrap().iter().any(|finding| {
                    finding["location"] == path.as_str() && finding["blocking"] == false
                }),
                "unreported part change: {path}"
            );
        }
    }
    assert_eq!(before["[Content_Types].xml"], after["[Content_Types].xml"]);
}

#[test]
fn xlsx_overwrite_preserves_ordinary_source_packages() {
    for (name, original) in FIXTURES {
        let (column, text, saved) = edit_and_save(original);
        println!("{name}");
        check_saved(original, column, text, saved);
    }
}

#[test]
fn xlsx_overwrite_refuses_edit_that_flattens_rich_text() {
    let mut original = parts(BUDGET);
    let xml = String::from_utf8(original.remove(FIRST_SHEET).unwrap()).unwrap();
    let plain = "<t>Facilities</t>";
    assert!(xml.contains(plain));
    original.insert(
        FIRST_SHEET.into(),
        xml.replace(
            plain,
            "<r><rPr><b/></rPr><t>Facil</t></r><r><t>ities</t></r>",
        )
        .into_bytes(),
    );
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (path, bytes) in original {
        zip.start_file(path, SimpleFileOptions::default()).unwrap();
        zip.write_all(&bytes).unwrap();
    }
    let (_, _, saved) = edit_and_save(&zip.finish().unwrap().into_inner());
    assert!(saved.bytes.is_none());
    let wire: Value = serde_json::from_slice(&saved.reply).unwrap();
    assert_eq!(wire["error"]["code"], "xlsx_overwrite_refused", "{wire}");
    assert_eq!(
        wire["error"]["diagnostics"][0]["code"], "xlsx_rich_text_flattened",
        "{wire}"
    );
    assert_eq!(
        wire["error"]["diagnostics"][0]["path"], "Budget!A2",
        "{wire}"
    );
}

#[test]
#[ignore = "requires the Sheet XLSX audit corpus"]
fn xlsx_overwrite_audit_corpus() {
    let directory =
        std::env::var_os("WORK_XLSX_AUDIT_CORPUS").expect("Sheet audit corpus directory");
    let mut saved_count = 0;
    for name in [
        "01-sheet-invoice",
        "02-sheet-save",
        "03-sheet-messy",
        "04-sheet-merged-note",
        "05-work-household",
        "06-travel-expenses",
        "08-work-two-sheets",
        "09-work-cross-sheet",
        "10-department-budget",
        "15-validation",
        "16-conditional-format",
        "17-table",
        "18-frozen",
        "19-hidden",
        "22-pivot-like",
        "24-title-and-total",
    ] {
        let original = std::fs::read(Path::new(&directory).join(format!("{name}.xlsx"))).unwrap();
        let (column, text, saved) = edit_and_save(&original);
        if saved.bytes.is_some() {
            check_saved(&original, column, text, saved);
            saved_count += 1;
            println!("{name}.xlsx saved");
        } else {
            println!(
                "{name}.xlsx refused {}",
                String::from_utf8(saved.reply).unwrap()
            );
        }
    }
    println!("Corpus saved {saved_count}/16");
}
