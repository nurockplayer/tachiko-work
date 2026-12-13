use std::{
    collections::BTreeMap,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
};

use serde_json::{Value, json};
use tachiko_designer_runtime::{
    host_bridge::{DesignerHost, HostReply},
    interop_adapter::{
        ImportOptions, SourceCell, SourceSheet, SourceValue, SourceWorkbook, export_xlsx,
        import_csv, import_xlsx, import_xlsx_with,
    },
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

use super::{OCCURRENCE, xml};

#[path = "../support/invoice_metadata.rs"]
mod invoice_metadata;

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
const NOTES_AND_CHART: [(&[u8], &[&str]); 2] = [
    (
        include_bytes!("fixtures/20-notes-links.xlsx"),
        &[
            "xl/comments/comment1.xml",
            "xl/drawings/commentsDrawing1.vml",
        ],
    ),
    (
        include_bytes!("fixtures/21-chart.xlsx"),
        &[
            "xl/drawings/drawing1.xml",
            "xl/drawings/_rels/drawing1.xml.rels",
            "xl/charts/chart1.xml",
        ],
    ),
];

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

fn open(
    original: &[u8],
    source: &[SourceSheet],
    keep_summary_rows: bool,
) -> (DesignerHost, Value, Vec<Vec<&'static str>>) {
    let types: Vec<Vec<_>> = source
        .iter()
        .map(|sheet| {
            (0..sheet.columns.len())
                .map(|index| column_type(sheet, index))
                .collect()
        })
        .collect();
    let extra_columns = vec![Vec::<Value>::new(); types.len()];
    let selection = json!({"column_types":types, "extra_columns":extra_columns});
    let (host, opened) = open_with_selection(original, keep_summary_rows, &selection);
    (host, opened, types)
}

fn open_with_selection(
    original: &[u8],
    keep_summary_rows: bool,
    selection: &Value,
) -> (DesignerHost, Value) {
    let mut host = DesignerHost::new();
    let opened = ok(&send(
        &mut host,
        &json!({
            "type":"import", "format":"xlsx", "install":true, "occurrence_id":OCCURRENCE,
            "csv_options":{"delimiter":",", "header":true, "keep_summary_rows":keep_summary_rows},
            "selection":selection
        }),
        original,
    )
    .reply);
    (host, opened)
}

fn edit_and_save(original: &[u8]) -> (usize, String, HostReply) {
    let source = import_xlsx(original).unwrap();
    let (mut host, opened, types) = open(original, &source.sheets, false);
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
    let reply = edit_existing_and_save(&mut host, ids, column, &text);
    (column, text, reply)
}

fn edit_existing_and_save(
    host: &mut DesignerHost,
    ids: &Value,
    column: usize,
    text: &str,
) -> HostReply {
    let edited = ok(&host.request(&serde_json::to_vec(&json!({
        "type":"edit_cells", "expected_revision":"resident/0",
        "edits":[{"target":{"entity":ids["rows"][0]["entity_id"], "field":ids["columns"][column]["field_id"]},
            "input":{"kind":"text","value":text}}]
    })).unwrap()));
    let expected = ok(&host.observe_occurrence());
    assert_eq!(expected["revision"], edited["resulting_revision"]);
    send(
        host,
        &json!({"type":"export_xlsx_overwrite", "expected":expected}),
        &[],
    )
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

fn add_sheet(host: &mut DesignerHost, name: &str) -> Value {
    ok(&host.request(
        &serde_json::to_vec(&json!({
            "type":"add_table", "expected_revision":"resident/0", "name":name,
            "columns":[{"name":"Total", "field_type":"number", "required":false}]
        }))
        .unwrap(),
    ))
}

fn overwrite(host: &mut DesignerHost) -> HostReply {
    let expected = ok(&host.observe_occurrence());
    send(
        host,
        &json!({"type":"export_xlsx_overwrite", "expected":expected}),
        &[],
    )
}

fn insert_total(host: &mut DesignerHost, added: &Value) -> Value {
    let sheet = added["publication"]["import_metadata"]["sheets"]
        .as_array()
        .unwrap()
        .last()
        .unwrap();
    ok(&host.request(
        &serde_json::to_vec(&json!({
            "type":"insert_row", "expected_revision":added["publication"]["resulting_revision"],
            "collection":added["collection"]["id"],
            "initializers":[{"field":sheet["columns"][0]["field_id"],
                "input":{"kind":"number","input":"42"}}]
        }))
        .unwrap(),
    ))
}

#[test]
fn xlsx_overwrite_added_sheet_reuses_visually_normal_format() {
    let original = include_bytes!("fixtures/n24-original.xlsx");
    let mut host = DesignerHost::new();
    let opened = ok(&send(
        &mut host,
        &json!({
            "type":"import", "format":"xlsx", "install":true, "occurrence_id":OCCURRENCE,
            "csv_options":{"delimiter":",", "header":false},
            "selection":{"column_types":[["text","text","date"]], "extra_columns":[[]]}
        }),
        original,
    )
    .reply);
    let sheet = &opened["metadata"]["sheets"][0];
    let edited = ok(&host.request(
        &serde_json::to_vec(&json!({
            "type":"edit_cells", "expected_revision":"resident/0",
            "edits":[{
                "target":{"entity":sheet["rows"][0]["entity_id"], "field":sheet["columns"][0]["field_id"]},
                "input":{"kind":"text","value":"Edited XLSX"}
            }]
        }))
        .unwrap(),
    ));
    ok(&host.request(
        &serde_json::to_vec(&json!({
            "type":"add_table", "expected_revision":edited["resulting_revision"], "name":"Summary",
            "columns":[{"name":"Total", "field_type":"number", "required":false}]
        }))
        .unwrap(),
    ));
    let saved = overwrite(&mut host);
    ok(&saved.reply);
    let before = parts(original);
    let after = parts(&saved.bytes.unwrap());
    assert!(String::from_utf8_lossy(&after[FIRST_SHEET]).contains("Edited XLSX"));
    assert_added_sheet_registration(&after, "xl/worksheets/sheet2.xml");
    for path in ["_rels/.rels", "docProps/custom.xml", "xl/styles.xml"] {
        assert!(after[path] == before[path], "{path} changed");
    }
}

#[test]
fn xlsx_overwrite_added_sheet_preserves_original_parts() {
    let original = import_xlsx(BUDGET).unwrap();
    let (mut host, _, _) = open(BUDGET, &original.sheets, false);
    let added = add_sheet(&mut host, "Summary");
    insert_total(&mut host, &added);
    let saved = overwrite(&mut host);
    ok(&saved.reply);
    let bytes = saved.bytes.unwrap();
    let reopened = import_xlsx(&bytes).unwrap();
    let (summary, originals) = reopened.sheets.split_last().unwrap();
    assert_eq!(originals, original.sheets);
    assert_eq!(summary.name, "Summary");
    assert_eq!(summary.columns[0].name, "Total");
    assert_eq!(
        summary.rows[0][0].value,
        SourceValue::Number { value: 42.0 }
    );
    let before = parts(BUDGET);
    let after = parts(&bytes);
    let changed = [
        "[Content_Types].xml",
        "xl/_rels/workbook.xml.rels",
        "xl/workbook.xml",
    ];
    for (path, source) in &before {
        assert_eq!(
            after[path] != *source,
            changed.contains(&path.as_str()),
            "{path}"
        );
    }
    let added_parts: Vec<_> = after
        .keys()
        .filter(|path| !before.contains_key(*path))
        .collect();
    assert_eq!(added_parts.len(), 1);
    assert_added_sheet_registration(&after, added_parts[0]);
    drop(check_libreoffice(&bytes));
}

pub(super) fn check_libreoffice(bytes: &[u8]) -> Option<Vec<u8>> {
    use std::{fs, io::ErrorKind, process::Command};

    match Command::new("soffice").arg("--version").output() {
        Err(error) if error.kind() == ErrorKind::NotFound => return None,
        output => assert!(output.unwrap().status.success()),
    }
    let thread = std::thread::current();
    let dir = std::env::temp_dir().join(format!(
        "tachiko-{}-{}",
        std::process::id(),
        thread.name().unwrap()
    ));
    fs::create_dir_all(dir.join("converted")).unwrap();
    let source = dir.join("saved.xlsx");
    fs::write(&source, bytes).unwrap();
    let result = Command::new("soffice")
        .arg(format!(
            "-env:UserInstallation=file://{}/profile",
            dir.display()
        ))
        .args(["--headless", "--convert-to", "xlsx", "--outdir"])
        .arg(dir.join("converted"))
        .arg(source)
        .output()
        .unwrap();
    let converted = fs::read(dir.join("converted/saved.xlsx"));
    fs::remove_dir_all(dir).unwrap();
    assert!(result.status.success(), "{result:?}");
    let converted = converted.unwrap();
    assert!(!converted.is_empty(), "{result:?}");
    Some(converted)
}

fn date_default_source(count: usize) -> Vec<u8> {
    let mut source = parts(BUDGET);
    let styles = source.get_mut("xl/styles.xml").unwrap();
    let xml = std::str::from_utf8(styles).unwrap();
    let (before, cells) = xml.split_once("<cellXfs count=\"5\">").unwrap();
    let (xfs, after) = cells.split_once("</cellXfs>").unwrap();
    *styles = format!(
        "{before}<cellXfs count=\"{count}\">{}{}</cellXfs>{after}",
        xfs.replacen("numFmtId=\"0\"", "numFmtId=\"164\"", 2),
        "<xf numFmtId=\"164\"/>".repeat(count - 5)
    )
    .into_bytes();
    pack(source)
}

#[test]
fn xlsx_overwrite_added_sheet_keeps_numbers_with_a_date_default() {
    let bytes = date_default_source(5);
    let original = import_xlsx(&bytes).unwrap();
    let (mut host, _, _) = open(&bytes, &original.sheets, false);
    let added = add_sheet(&mut host, "Summary");
    let inserted = insert_total(&mut host, &added);
    let sheet = added["publication"]["import_metadata"]["sheets"]
        .as_array()
        .unwrap()
        .last()
        .unwrap();
    ok(&host.request(
        &serde_json::to_vec(&json!({
            "type":"insert_row", "expected_revision":inserted["resulting_revision"],
            "collection":added["collection"]["id"],
            "initializers":[{"field":sheet["columns"][0]["field_id"],
                "input":{"kind":"number","input":"3.5"}}]
        }))
        .unwrap(),
    ));
    let saved = overwrite(&mut host);
    ok(&saved.reply);
    let bytes_saved = saved.bytes.unwrap();
    let reopened = import_xlsx(&bytes_saved).unwrap();
    let (summary, originals) = reopened.sheets.split_last().unwrap();
    assert_eq!(originals, original.sheets);
    let values: Vec<_> = summary
        .rows
        .iter()
        .map(|row| row[0].value.clone())
        .collect();
    assert_eq!(values.len(), 2);
    assert!(
        values.contains(&SourceValue::Number { value: 42.0 }),
        "{values:?}"
    );
    assert!(
        values.contains(&SourceValue::Number { value: 3.5 }),
        "{values:?}"
    );
    let before = parts(&bytes);
    let after = parts(&bytes_saved);
    for (path, original) in &before {
        if ![
            "[Content_Types].xml",
            "xl/workbook.xml",
            "xl/_rels/workbook.xml.rels",
            "xl/styles.xml",
        ]
        .contains(&path.as_str())
        {
            assert_eq!(&after[path], original, "{path}");
        }
    }
    let styles = &after["xl/styles.xml"];
    let xfs = xml_entries(styles, b"cellXfs");
    let formats = xml_entries(styles, b"xf");
    let original_formats = xml_entries(&before["xl/styles.xml"], b"xf");
    assert_eq!(xfs[0]["count"].parse::<usize>().unwrap(), formats.len() - 1);
    assert!(formats.starts_with(&original_formats));
    drop(check_libreoffice(&bytes_saved));
}

#[test]
fn xlsx_overwrite_added_sheet_skips_a_styled_general_format() {
    let mut source = parts(BUDGET);
    let styles = source.get_mut("xl/styles.xml").unwrap();
    let xml = std::str::from_utf8(styles).unwrap();
    let (before, table) = xml.split_once("<cellXfs").unwrap();
    *styles = format!(
        "{before}<cellXfs{}",
        table.replacen("numFmtId=\"0\"", "numFmtId=\"164\"", 1)
    )
    .into_bytes();
    let bytes = pack(source.clone());
    let original = import_xlsx(&bytes).unwrap();
    let (mut host, _, _) = open(&bytes, &original.sheets, false);
    let added = add_sheet(&mut host, "Summary");
    insert_total(&mut host, &added);
    let saved = overwrite(&mut host);
    ok(&saved.reply);
    let bytes = saved.bytes.unwrap();
    let reopened = import_xlsx(&bytes).unwrap();
    let (summary, originals) = reopened.sheets.split_last().unwrap();
    assert_eq!(originals, original.sheets);
    assert_eq!(
        summary.rows[0][0].value,
        SourceValue::Number { value: 42.0 }
    );

    let after = parts(&bytes);
    let original_xfs = table_for_cell_formats(&source["xl/styles.xml"]);
    let saved_xfs = table_for_cell_formats(&after["xl/styles.xml"]);
    let appended = saved_xfs.strip_prefix(original_xfs).unwrap();
    let appended_formats = xml_entries(appended.as_bytes(), b"xf");
    assert_eq!(
        appended_formats.len(),
        1,
        "expected one new plain General xf"
    );
    let plain = &appended_formats[0];
    for attribute in ["numFmtId", "fontId", "fillId", "borderId"] {
        assert_eq!(plain[attribute], "0");
    }
    assert_eq!(
        xml_entries(appended.as_bytes(), b"alignment"),
        [] as [BTreeMap<String, String>; 0]
    );
    assert_eq!(
        xml_entries(appended.as_bytes(), b"protection"),
        [] as [BTreeMap<String, String>; 0]
    );
    let (_, sheet) = after
        .iter()
        .find(|(path, _)| !source.contains_key(*path))
        .unwrap();
    let appended_index = xml_entries(original_xfs.as_bytes(), b"xf").len();
    for cell in xml_entries(sheet, b"c") {
        assert_eq!(cell["s"].parse::<usize>().unwrap(), appended_index);
    }
}

#[test]
fn xlsx_overwrite_added_sheet_uses_the_normal_style_font() {
    // The Normal cell style points at font 1, so the font-0 General xf is not plain.
    let mut source = parts(BUDGET);
    let styles = source.get_mut("xl/styles.xml").unwrap();
    let xml = std::str::from_utf8(styles).unwrap();
    let (before, normal) = xml.split_once("<cellStyleXfs").unwrap();
    *styles = format!(
        "{before}<cellStyleXfs{}",
        normal.replacen("fontId=\"0\"", "fontId=\"1\"", 1)
    )
    .into_bytes();
    let bytes = pack(source.clone());
    let original = import_xlsx(&bytes).unwrap();
    let (mut host, _, _) = open(&bytes, &original.sheets, false);
    let added = add_sheet(&mut host, "Summary");
    insert_total(&mut host, &added);
    let saved = overwrite(&mut host);
    ok(&saved.reply);
    let bytes = saved.bytes.unwrap();

    let after = parts(&bytes);
    let original_xfs = table_for_cell_formats(&source["xl/styles.xml"]);
    let saved_xfs = table_for_cell_formats(&after["xl/styles.xml"]);
    let appended = saved_xfs.strip_prefix(original_xfs).unwrap();
    let appended_formats = xml_entries(appended.as_bytes(), b"xf");
    assert_eq!(
        appended_formats.len(),
        1,
        "expected one new Normal-style xf"
    );
    let plain = &appended_formats[0];
    // cellStyleXfs is optional, so the appended xf never names a base style record.
    assert!(!plain.contains_key("xfId"), "appended xf must not set xfId");
    for (attribute, value) in [
        ("numFmtId", "0"),
        ("fontId", "1"),
        ("fillId", "0"),
        ("borderId", "0"),
    ] {
        assert_eq!(plain[attribute], value, "{attribute}");
    }
    let (_, sheet) = after
        .iter()
        .find(|(path, _)| !source.contains_key(*path))
        .unwrap();
    let appended_index = xml_entries(original_xfs.as_bytes(), b"xf").len();
    for cell in xml_entries(sheet, b"c") {
        assert_eq!(cell["s"].parse::<usize>().unwrap(), appended_index);
    }
}

#[test]
fn xlsx_overwrite_added_sheet_uses_normal_builtin_and_preserves_fallbacks() {
    let source = parts(BUDGET);
    let styles = std::str::from_utf8(&source["xl/styles.xml"]).unwrap();
    let original_base = concat!(
        r#"<cellStyleXfs count="1">"#,
        r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" />"#,
        "</cellStyleXfs>"
    );
    let original_named = r#"<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0" hidden="0" /></cellStyles>"#;
    let base_formats = concat!(
        r#"<cellStyleXfs count="2">"#,
        r#"<xf numFmtId="0" fontId="1" fillId="2" borderId="0"/>"#,
        r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="1"/>"#,
        "</cellStyleXfs>"
    );
    let heading = r#"<cellStyle name="Heading" xfId="0"/>"#;
    let normal = r#"<cellStyle name="Normal" xfId="1" builtinId="0"/>"#;
    let named = format!(r#"<cellStyles count="2">{heading}{normal}</cellStyles>"#);
    let heading_only = format!(r#"<cellStyles count="1">{heading}</cellStyles>"#);
    let template = styles
        .replace(r#"<borders count="1">"#, r#"<borders count="2">"#)
        .replace(
            "</borders>",
            r#"<border><bottom style="thin"/></border></borders>"#,
        )
        .replace(original_base, base_formats);
    for (name, styles, expected) in [
        (
            "Normal at index 1",
            template.replace(original_named, &named),
            ["0", "0", "1"],
        ),
        (
            "no named styles",
            template.replace(original_named, ""),
            ["1", "2", "0"],
        ),
        (
            "no Normal builtin",
            template.replace(original_named, &heading_only),
            ["1", "2", "0"],
        ),
        (
            "no base formats",
            template
                .replace(base_formats, "")
                .replace(original_named, "")
                .replace(r#" xfId="0""#, ""),
            ["0", "0", "0"],
        ),
    ] {
        assert_added_sheet_style(source.clone(), styles, expected, name);
    }
}

#[test]
fn xlsx_overwrite_added_sheet_honors_normal_style_apply_flags() {
    let source = parts(BUDGET);
    let styles = std::str::from_utf8(&source["xl/styles.xml"]).unwrap();
    let original = r#"<xf numFmtId="0" fontId="0" fillId="0" borderId="0" />"#;
    let (before, base_formats) = styles.split_once("<cellStyleXfs").unwrap();
    let before = before
        .replace(r#"<borders count="1">"#, r#"<borders count="2">"#)
        .replace(
            "</borders>",
            r#"<border><bottom style="thin"/></border></borders>"#,
        );
    for (flags, expected) in [
        (
            r#"applyFont="0" applyFill="false" applyBorder="0""#,
            ["0", "0", "0"],
        ),
        (
            r#"applyFont="1" applyFill="true" applyBorder="1""#,
            ["1", "2", "1"],
        ),
    ] {
        let normal = format!(r#"<xf numFmtId="0" fontId="1" fillId="2" borderId="1" {flags}/>"#);
        let styles = format!(
            "{before}<cellStyleXfs{}",
            base_formats.replacen(original, &normal, 1)
        );
        assert_added_sheet_style(source.clone(), styles, expected, flags);
    }
}

fn assert_added_sheet_style(
    mut source: BTreeMap<String, Vec<u8>>,
    styles: String,
    expected: [&str; 3],
    case: &str,
) {
    source.insert("xl/styles.xml".into(), styles.into_bytes());
    let bytes = pack(source.clone());
    let original = import_xlsx(&bytes).unwrap();
    let (mut host, _, _) = open(&bytes, &original.sheets, false);
    let added = add_sheet(&mut host, "Summary");
    insert_total(&mut host, &added);
    let saved = overwrite(&mut host);
    ok(&saved.reply);
    let bytes = saved.bytes.unwrap();
    let reopened = import_xlsx(&bytes).unwrap();
    let summary = reopened.sheets.last().unwrap();
    assert_eq!(
        summary.rows[0][0].value,
        SourceValue::Number { value: 42.0 }
    );

    let after = parts(&bytes);
    let formats = xml_entries(
        table_for_cell_formats(&after["xl/styles.xml"]).as_bytes(),
        b"xf",
    );
    let (_, sheet) = after
        .iter()
        .find(|(path, _)| !source.contains_key(*path))
        .unwrap();
    for cell in xml_entries(sheet, b"c") {
        let style = cell.get("s").map_or(0, |id| id.parse::<usize>().unwrap());
        let xf = &formats[style];
        assert_eq!(
            ["fontId", "fillId", "borderId"].map(|attribute| xf[attribute].as_str()),
            expected,
            "{case}"
        );
    }
}

fn table_for_cell_formats(styles: &[u8]) -> &str {
    let xml = std::str::from_utf8(styles).unwrap();
    let (_, table) = xml.split_once("<cellXfs").unwrap();
    let (_, entries) = table.split_once('>').unwrap();
    entries.split_once("</cellXfs>").unwrap().0
}

#[test]
fn xlsx_overwrite_added_sheet_refuses_when_the_style_table_is_full() {
    let bytes = date_default_source(65_430);
    let original = import_xlsx(&bytes).unwrap();
    let (mut host, _, _) = open(&bytes, &original.sheets, false);
    let added = add_sheet(&mut host, "Summary");
    insert_total(&mut host, &added);
    let saved = overwrite(&mut host);
    assert_added_sheet_refusal(&saved, "xlsx_source_added_sheet_styles");
    let wire: Value = serde_json::from_slice(&saved.reply).unwrap();
    assert!(
        wire["error"]["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("Save a copy")
    );
}

#[test]
fn xlsx_overwrite_added_sheet_refuses_caseless_collision() {
    let mut source = parts(BUDGET);
    let workbook = source.get_mut("xl/workbook.xml").unwrap();
    *workbook = String::from_utf8_lossy(workbook)
        .replace("Budget", "Budgetß")
        .into_bytes();
    let bytes = pack(source);
    let original = import_xlsx(&bytes).unwrap();
    let (mut host, _, _) = open(&bytes, &original.sheets, false);
    add_sheet(&mut host, "BudgetSS");
    assert_added_sheet_refusal(&overwrite(&mut host), "xlsx_source_added_sheet_name");
}

#[test]
fn xlsx_overwrite_added_sheet_refuses_formula_into_unmapped_source_sheet() {
    let original = import_xlsx(BUDGET).unwrap();
    let (mut host, opened, _) = open(BUDGET, &original.sheets, false);
    let added = add_sheet(&mut host, "Summary");
    let inserted = insert_total(&mut host, &added);
    let sheet = &added["publication"]["import_metadata"]["sheets"][1];
    let source = &opened["opened"]["table"];
    let schema = source["collection"]["key"].as_str().unwrap();
    let column = source["columns"][1]["key"].as_str().unwrap();
    ok(&host.request(
        &serde_json::to_vec(&json!({
            "type":"formula_update", "expected_revision":inserted["resulting_revision"],
            "target":{"entity":inserted["entities"][0],"field":sheet["columns"][0]["field_id"]},
            "source":format!("[{schema}.{column}:total]")
        }))
        .unwrap(),
    ));
    assert_added_sheet_refusal(
        &overwrite(&mut host),
        "xlsx_source_added_sheet_unrepresentable",
    );
}

fn assert_added_sheet_refusal(saved: &HostReply, code: &str) {
    let wire: Value = serde_json::from_slice(&saved.reply).unwrap();
    assert_eq!(wire["status"], "error", "{wire}");
    assert_eq!(wire["error"]["code"], "xlsx_overwrite_refused", "{wire}");
    assert_eq!(wire["error"]["diagnostics"][0]["code"], code, "{wire}");
    assert!(saved.bytes.is_none());
}

fn assert_added_sheet_registration(parts: &BTreeMap<String, Vec<u8>>, path: &str) {
    let sheets = xml_entries(&parts["xl/workbook.xml"], b"sheet");
    let relationships = xml_entries(&parts["xl/_rels/workbook.xml.rels"], b"Relationship");
    let overrides = xml_entries(&parts["[Content_Types].xml"], b"Override");
    for (entries, key) in [
        (&sheets, "sheetId"),
        (&sheets, "r:id"),
        (&relationships, "Id"),
    ] {
        let ids: std::collections::BTreeSet<_> = entries.iter().map(|entry| &entry[key]).collect();
        assert_eq!(ids.len(), entries.len(), "{key}");
    }
    let new_sheet = sheets.last().unwrap();
    assert_eq!(new_sheet["name"], "Summary");
    let relationship = relationships
        .iter()
        .find(|rel| rel["Id"] == new_sheet["r:id"])
        .unwrap();
    assert_eq!(relationship["Target"], path.strip_prefix("xl/").unwrap());
    assert!(relationship["Type"].ends_with("/worksheet"));
    assert!(overrides.iter().any(|entry| {
        entry["PartName"] == format!("/{path}")
            && entry["ContentType"]
                == "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"
    }));
    assert!(
        xml_entries(&parts[path], b"c")
            .iter()
            .any(|cell| cell["t"] == "inlineStr")
    );
}

pub(super) fn xml_entries(bytes: &[u8], local: &[u8]) -> Vec<BTreeMap<String, String>> {
    use quick_xml::{Reader, events::Event};
    let mut reader = Reader::from_reader(bytes);
    let mut entries = Vec::new();
    loop {
        match reader.read_event().unwrap() {
            Event::Start(tag) | Event::Empty(tag) if tag.local_name().as_ref() == local => {
                entries.push(
                    tag.attributes()
                        .map(|attribute| {
                            let attribute = attribute.unwrap();
                            (
                                String::from_utf8(attribute.key.as_ref().to_vec()).unwrap(),
                                attribute.unescape_value().unwrap().into_owned(),
                            )
                        })
                        .collect(),
                );
            }
            Event::Eof => return entries,
            _ => {}
        }
    }
}

fn check_saved(original: &[u8], column: usize, text: String, saved: HostReply) {
    let receipt = ok(&saved.reply);
    let output = saved.bytes.unwrap();
    let mut expected = import_xlsx(original).unwrap().sheets;
    expected[0].rows[0][column].value = SourceValue::Text { value: text };
    assert_eq!(import_xlsx(&output).unwrap().sheets, expected);
    check_untouched_parts(original, &output, &receipt);
}

fn check_untouched_parts(original: &[u8], output: &[u8], receipt: &Value) {
    let before = parts(original);
    let after = parts(output);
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
fn title_blocks_keep_the_live_total_and_source_layout() {
    for original in [
        include_bytes!("../excel_samples/11-見積書.xlsx").as_slice(),
        include_bytes!("../excel_samples/12-請求書.xlsx").as_slice(),
    ] {
        let source = import_xlsx(original).unwrap();
        let (mut host, opened, _) = open(original, &source.sheets, false);
        let exported = send(
            &mut host,
            &json!({
                "type":"export", "expected_revision":"resident/0", "format":"xlsx",
                "metadata":opened["metadata"],
                "collection":opened["opened"]["bootstrap"]["default_collection"],
            }),
            &[],
        );
        ok(&exported.reply);
        assert!(
            xml(&exported.bytes.unwrap(), FIRST_SHEET).contains("<f>SUM(E5:E6)</f><v>36000</v>")
        );

        let ids = &opened["metadata"]["sheets"][0];
        let saved = edit_existing_and_save(&mut host, ids, 0, "Updated item");
        ok(&saved.reply);
        let output = saved.bytes.unwrap();
        let before = xml(original, FIRST_SHEET);
        let after = xml(&output, FIRST_SHEET);
        let (before_title, before_item) = before.split_once(r#"<c r="A5""#).unwrap();
        let (after_title, after_item) = after.split_once(r#"<c r="A5""#).unwrap();
        assert_eq!(before_title, after_title);
        let (edited, remainder) = after_item.split_once("</c>").unwrap();
        assert!(edited.contains("Updated item"));
        assert_eq!(remainder, before_item.split_once("</c>").unwrap().1);
        assert_eq!(
            xml(original, "xl/styles.xml"),
            xml(&output, "xl/styles.xml")
        );
    }
}

#[test]
fn invoice_metadata_is_disclosed_on_prepare_and_preserved_on_save() {
    for (_, lead, original) in invoice_metadata::invoices() {
        let source = import_xlsx(&original).unwrap();
        let (mut host, opened, _) = open(&original, &source.sheets, false);
        let prepared = send(
            &mut host,
            &json!({
                "type":"export", "expected_revision":"resident/0", "format":"xlsx",
                "metadata":opened["metadata"],
                "collection":opened["opened"]["bootstrap"]["default_collection"],
            }),
            &[],
        );
        let receipt = ok(&prepared.reply);
        assert!(receipt["ledger"].as_array().unwrap().iter().any(|finding| {
            finding["code"] == "rows_above_header_skipped"
                && finding["location"] == format!("Invoice!1:{lead}")
                && finding["blocking"] == false
        }));
        let prepared = prepared.bytes.unwrap();
        let worksheet = xml(&prepared, FIRST_SHEET);
        for row in 2..lead {
            assert!(!worksheet.contains(&format!(r#"<c r="B{row}""#)));
        }
        let output = import_xlsx(&prepared).unwrap();
        assert_eq!(output.sheets[0].layout.title, source.sheets[0].layout.title);
        assert_eq!(output.sheets[0].rows, source.sheets[0].rows);

        let ids = &opened["metadata"]["sheets"][0];
        let saved = edit_existing_and_save(&mut host, ids, 0, "Updated item");
        let edited = format!(r#"<c r="A{}""#, lead + 2);
        let after = xml(saved.bytes.as_ref().unwrap(), FIRST_SHEET);
        let before = xml(&original, FIRST_SHEET);
        assert_eq!(
            before.split_once(&edited).unwrap().0,
            after.split_once(&edited).unwrap().0
        );
        check_saved(&original, 0, "Updated item".into(), saved);
    }
}

#[test]
fn invoice_reopens_after_clearing_data_columns() {
    for (columns, lead, original) in invoice_metadata::invoices() {
        let source = import_xlsx(&original).unwrap();
        let width = columns.len();
        let cases = (0..width)
            .map(|column| column..column + 1)
            .chain((width > 2).then_some(1..width));
        for cleared in cases {
            let (mut host, opened, _) = open(&original, &source.sheets, false);
            let ids = &opened["metadata"]["sheets"][0];
            let mut expected_rows = invoice_metadata::records(width);
            let mut edits = Vec::new();
            for (row, cells) in expected_rows.iter_mut().enumerate() {
                for column in cleared.clone() {
                    cells[column] = SourceCell::default();
                    edits.push(json!({
                        "target": {"entity":ids["rows"][row]["entity_id"], "field":ids["columns"][column]["field_id"]},
                        "input": {"kind":"clear"}
                    }));
                }
            }
            ok(&host.request(
                &serde_json::to_vec(&json!({
                    "type":"edit_cells", "expected_revision":"resident/0", "edits":edits
                }))
                .unwrap(),
            ));
            let expected = ok(&host.observe_occurrence());
            let saved = send(
                &mut host,
                &json!({"type":"export_xlsx_overwrite", "expected":expected}),
                &[],
            );
            ok(&saved.reply);

            let reopened = import_xlsx(&saved.bytes.unwrap()).unwrap();
            let case = &columns[cleared];
            assert!(
                reopened.ledger.iter().all(|finding| !finding.blocking),
                "cleared {case:?}: {:?}",
                reopened.ledger
            );
            let sheet = &reopened.sheets[0];
            assert_eq!(
                sheet.layout.rows_above_header,
                u32::try_from(lead).unwrap(),
                "{case:?}"
            );
            assert_eq!(
                sheet
                    .columns
                    .iter()
                    .map(|column| column.name.as_str())
                    .collect::<Vec<_>>(),
                columns,
                "{case:?}"
            );
            assert_eq!(sheet.rows, expected_rows, "{case:?}");
        }
    }
}

#[test]
fn invoice_reopens_after_clearing_its_last_amount() {
    use invoice_metadata::{number, text, xlsx};

    let original = xlsx(
        2,
        vec![
            vec![text("Invoice title")],
            vec![text("Date"), text("2026-12-04")],
            vec![],
            vec![text("Item"), text("Amount")],
            vec![text("Paper"), number(12.0)],
        ],
    );
    let source = import_xlsx(&original).unwrap();
    let (mut host, opened, _) = open(&original, &source.sheets, false);
    let ids = &opened["metadata"]["sheets"][0];
    ok(&host.request(&serde_json::to_vec(&json!({
        "type":"edit_cells", "expected_revision":"resident/0",
        "edits":[{"target":{"entity":ids["rows"][0]["entity_id"], "field":ids["columns"][1]["field_id"]},
            "input":{"kind":"clear"}}]
    })).unwrap()));
    let expected = ok(&host.observe_occurrence());
    let saved = send(
        &mut host,
        &json!({"type":"export_xlsx_overwrite", "expected":expected}),
        &[],
    );
    ok(&saved.reply);

    let reopened = import_xlsx(&saved.bytes.unwrap()).unwrap();
    assert!(
        reopened.ledger.iter().all(|finding| !finding.blocking),
        "{:?}",
        reopened.ledger
    );
    let sheet = &reopened.sheets[0];
    assert_eq!(sheet.layout.rows_above_header, 3);
    assert_eq!(sheet.rows, [vec![text("Paper"), SourceCell::default()]]);
}

#[test]
fn xlsx_overwrite_keeps_note_and_chart_parts_byte_intact() {
    for (original, _) in NOTES_AND_CHART {
        let (column, text, saved) = edit_and_save(original);
        let output = saved
            .bytes
            .as_ref()
            .expect("Save in place returned no XLSX");
        let before = parts(original);
        let after = parts(output);
        for (path, bytes) in before
            .iter()
            .filter(|(path, _)| path.as_str() != FIRST_SHEET)
        {
            assert_eq!(&after[path], bytes, "{path}");
        }
        let before_sheet = std::str::from_utf8(&before[FIRST_SHEET]).unwrap();
        let after_sheet = std::str::from_utf8(&after[FIRST_SHEET]).unwrap();
        assert_eq!(
            before_sheet.split_once("</sheetData>").unwrap().1,
            after_sheet.split_once("</sheetData>").unwrap().1
        );
        check_saved(original, column, text, saved);
    }
}

#[test]
fn prepare_xlsx_discloses_omitted_notes_and_chart_drawings() {
    for (original, source_parts) in NOTES_AND_CHART {
        let source = import_xlsx(original).unwrap();
        let (mut host, opened, _) = open(original, &source.sheets, false);
        let prepared = send(
            &mut host,
            &json!({
                "type":"export", "expected_revision":"resident/0", "format":"xlsx",
                "metadata":opened["metadata"], "collection":"sheet_1"
            }),
            &[],
        );
        let receipt = ok(&prepared.reply);
        let ledger = receipt["ledger"].as_array().unwrap();
        let output = parts(&prepared.bytes.unwrap());
        for path in source_parts {
            assert!(!output.contains_key(*path));
            assert!(
                ledger.iter().any(|finding| {
                    finding["location"] == *path && finding["blocking"] == false
                }),
                "missing export disclosure for {path}"
            );
        }
    }
}

#[test]
fn prepare_xlsx_discloses_negative_elapsed_time() {
    let mut source = import_csv(
        b"Elapsed,Plain\n-1.25,-1.25\n1.25,1.25\n",
        &ImportOptions::default(),
    )
    .unwrap();
    let sheet = &mut source.sheets[0];
    sheet.name = "Timesheet".into();
    for (row, value) in sheet.rows.iter_mut().zip([-1.25, 1.25]) {
        for cell in row.iter_mut() {
            cell.value = SourceValue::Number { value };
        }
        row[0].style.number_format = Some("[h]:mm".into());
    }
    let original = export_xlsx(&source).unwrap();
    let imported = import_xlsx(&original).unwrap();
    let (mut host, opened, _) = open(&original, &imported.sheets, false);
    let prepared = send(
        &mut host,
        &json!({
            "type":"export", "expected_revision":"resident/0", "format":"xlsx",
            "metadata":opened["metadata"], "collection":"sheet_1"
        }),
        &[],
    );
    let receipt = ok(&prepared.reply);
    let findings: Vec<_> = receipt["ledger"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|finding| finding["message"].as_str().unwrap().contains("#####"))
        .collect();
    assert_eq!(findings.len(), 1, "{receipt}");
    assert_eq!(findings[0]["location"], "Timesheet!A2");
    assert_eq!(findings[0]["blocking"], false);
    assert!(findings[0]["message"].as_str().unwrap().contains("Excel"));

    let exported = import_xlsx(&prepared.bytes.unwrap()).unwrap();
    let negative = &exported.sheets[0].rows[0][0];
    assert_eq!(negative.value, SourceValue::Number { value: -1.25 });
    assert_eq!(negative.style.number_format.as_deref(), Some("[h]:mm"));
}

fn prepare_elapsed_ledger(source: &SourceWorkbook) -> Vec<Value> {
    let original = export_xlsx(source).unwrap();
    let imported = import_xlsx(&original).unwrap();
    let (mut host, opened, _) = open(&original, &imported.sheets, false);
    let prepared = send(
        &mut host,
        &json!({
            "type":"export", "expected_revision":"resident/0", "format":"xlsx",
            "metadata":opened["metadata"], "collection":"sheet_1"
        }),
        &[],
    );
    let receipt = ok(&prepared.reply);
    assert!(prepared.bytes.is_some(), "{receipt}");
    receipt["ledger"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|finding| finding["message"].as_str().unwrap().contains("#####"))
        .cloned()
        .collect()
}

#[test]
fn prepare_xlsx_bounds_negative_elapsed_disclosure_to_one_finding() {
    // Small enough to open in the ordinary profile; many cells per column.
    let mut csv = String::from("A,B,C,D,E,F,G,H\n");
    for _ in 0..12 {
        csv.push_str("-1.25,-1.25,-1.25,-1.25,-1.25,-1.25,-1.25,-1.25\n");
    }
    let mut source = import_csv(csv.as_bytes(), &ImportOptions::default()).unwrap();
    let sheet = &mut source.sheets[0];
    sheet.name = "Timesheet".into();
    for row in &mut sheet.rows {
        for cell in row.iter_mut() {
            cell.value = SourceValue::Number { value: -1.25 };
            cell.style.number_format = Some("[h]:mm".into());
        }
    }
    let findings = prepare_elapsed_ledger(&source);
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0]["location"], "Timesheet!A2");
    let message = findings[0]["message"].as_str().unwrap();
    assert!(
        message.contains("96 negative") && message.contains("8 column"),
        "{message}"
    );
}

fn elapsed_footer_source(bold_rows: [bool; 2]) -> SourceWorkbook {
    let mut source = import_csv(b"Item,Time\na,-0.5\nb,-0.5\n", &ImportOptions::default()).unwrap();
    let sheet = &mut source.sheets[0];
    sheet.name = "Timesheet".into();
    for (row, bold) in sheet.rows.iter_mut().zip(bold_rows) {
        row[1].value = SourceValue::Number { value: -0.5 };
        row[1].style.number_format = Some("[h]:mm".into());
        row[1].style.bold = bold;
    }
    let total = |value, formula: Option<&str>| SourceCell {
        value,
        formula: formula.map(Into::into),
        ..SourceCell::default()
    };
    let mut footer = vec![
        total(
            SourceValue::Text {
                value: "Total".into(),
            },
            None,
        ),
        total(SourceValue::Number { value: -1.0 }, Some("SUM(B2:B3)")),
    ];
    footer[1].style.number_format = Some("[h]:mm".into());
    sheet.rows.push(footer);
    source
}

#[test]
fn prepare_xlsx_discloses_negative_elapsed_generated_footer() {
    let source = elapsed_footer_source([true, false]);
    let original = export_xlsx(&source).unwrap();
    assert!(
        import_xlsx(&original).unwrap().sheets[0]
            .layout
            .summary_row
            .is_some()
    );
    let findings = prepare_elapsed_ledger(&source);
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0]["location"], "Timesheet!B2");
    assert!(
        findings[0]["message"]
            .as_str()
            .unwrap()
            .contains("3 negative")
    );
}

#[test]
fn prepare_xlsx_omits_negative_elapsed_footer_written_as_general() {
    let source = elapsed_footer_source([true, true]);
    let findings = prepare_elapsed_ledger(&source);
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0]["location"], "Timesheet!B2");
    let message = findings[0]["message"].as_str().unwrap();
    assert!(message.contains("2 negative"), "{message}");
}

#[test]
fn prepare_xlsx_keeps_count_footer_general_under_percent_column() {
    let mut source = import_csv(b"Item,Rate\na,0.25\nb,0.5\n", &ImportOptions::default()).unwrap();
    let sheet = &mut source.sheets[0];
    sheet.name = "Rates".into();
    for (row, value) in sheet.rows.iter_mut().zip([0.25, 0.5]) {
        row[1].value = SourceValue::Number { value };
        row[1].style.number_format = Some("0.00%".into());
        row[1].style.bold = true;
    }
    let total = |value, formula: Option<&str>| SourceCell {
        value,
        formula: formula.map(Into::into),
        ..SourceCell::default()
    };
    sheet.rows.push(vec![
        total(
            SourceValue::Text {
                value: "Total".into(),
            },
            None,
        ),
        total(SourceValue::Number { value: 2.0 }, Some("COUNT(B2:B3)")),
    ]);
    let original = export_xlsx(&source).unwrap();
    let imported = import_xlsx(&original).unwrap();
    assert!(imported.sheets[0].layout.summary_row.is_some());
    let (mut host, opened, _) = open(&original, &imported.sheets, false);
    let prepared = send(
        &mut host,
        &json!({
            "type":"export", "expected_revision":"resident/0", "format":"xlsx",
            "metadata":opened["metadata"], "collection":"sheet_1"
        }),
        &[],
    );
    ok(&prepared.reply);
    let parts = parts(prepared.bytes.as_deref().unwrap());
    let styles = String::from_utf8(parts["xl/styles.xml"].clone()).unwrap();
    let (_, cell_formats) = styles.split_once("<cellXfs").unwrap();
    let (cell_formats, _) = cell_formats.split_once("</cellXfs>").unwrap();
    let xfs = xml_entries(
        format!("<cellXfs{cell_formats}</cellXfs>").as_bytes(),
        b"xf",
    );
    let sheet = &parts[FIRST_SHEET];
    let cells = xml_entries(sheet, b"c");
    let footer = cells.iter().find(|cell| cell["r"] == "B4").unwrap();
    let xf = &xfs[footer["s"].parse::<usize>().unwrap()];
    assert_eq!(xf["numFmtId"], "0", "{styles}");
}

#[test]
fn xlsx_overwrite_refuses_imported_scalar_conversion() {
    let mut original = parts(BUDGET);
    let xml = String::from_utf8(original.remove(FIRST_SHEET).unwrap()).unwrap();
    let number = r#"<c r="C2" s="2" t="n"><v>143294</v></c>"#;
    assert!(xml.contains(number));
    original.insert(
        FIRST_SHEET.into(),
        xml.replace(
            number,
            r#"<c r="C2" t="inlineStr"><is><t>143294</t></is></c>"#,
        )
        .into_bytes(),
    );
    let (_, _, saved) = edit_and_save(&pack(original));
    assert_import_changes_refused(&saved, "Budget!C2");
}

#[test]
fn xlsx_overwrite_refuses_imported_extra_column() {
    let (mut host, opened) = open_with_selection(
        BUDGET,
        false,
        &json!({
            "column_types":[["text","number","number","number","date"]],
            "extra_columns":[[{"name":"Notes","field_type":"text"}]]
        }),
    );
    let ids = &opened["metadata"]["sheets"][0];
    assert_eq!(ids["columns"][5]["name"], "Notes");
    let saved = edit_existing_and_save(&mut host, ids, 0, "Changed facilities");
    assert_import_changes_refused(&saved, "Budget");
}

fn assert_import_changes_refused(saved: &HostReply, path: &str) {
    let wire: Value = serde_json::from_slice(&saved.reply).unwrap();
    assert!(saved.bytes.is_none(), "overwrite returned bytes: {wire}");
    assert_eq!(wire["error"]["code"], "xlsx_overwrite_refused", "{wire}");
    let diagnostic = &wire["error"]["diagnostics"][0];
    assert_eq!(diagnostic["code"], "xlsx_source_import_changed", "{wire}");
    assert_eq!(diagnostic["path"], path, "{wire}");
    assert!(
        diagnostic["message"]
            .as_str()
            .unwrap()
            .contains("Save a copy")
    );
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
    let (_, _, saved) = edit_and_save(&pack(original));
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

fn pack(parts: BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (path, bytes) in parts {
        zip.start_file(path, SimpleFileOptions::default()).unwrap();
        zip.write_all(&bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

const SCORE_FORMULA: &str = r#"IF(E2>81,"high","low")"#;

fn contacts(extra_cells: &str, footer: &str) -> Vec<u8> {
    let mut members = parts(BUDGET);
    let book = std::str::from_utf8(&members["xl/workbook.xml"]).unwrap();
    members.insert(
        "xl/workbook.xml".into(),
        book.replace("Budget", "Contacts").into_bytes(),
    );
    let xml = format!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<dimension ref="A1:E7"/><sheetData>
<row r="1"><c r="A1" t="inlineStr"><is><t>Name</t></is></c><c r="B1" t="inlineStr"><is><t>Note</t></is></c><c r="C1" t="inlineStr"><is><t>Units</t></is></c><c r="D1" t="inlineStr"><is><t>Result</t></is></c><c r="E1" t="inlineStr"><is><t>Score</t></is></c></row>
<row r="2"><c r="C2"><v>2</v></c>{extra_cells}<c r="E2"><v>80</v></c></row>
<row r="3"><c r="E3"><v>81</v></c></row>
<row r="4"><c r="E4"><v>82</v></c></row>
<row r="5"><c r="E5"><v>83</v></c></row>
<row r="6"><c r="E6" t="str"><f>{SCORE_FORMULA}</f><v>low</v></c></row>
{footer}</sheetData></worksheet>"#
    );
    members.insert(FIRST_SHEET.into(), xml.into_bytes());
    pack(members)
}

fn open_contacts(bytes: &[u8], result_type: &str, score_type: &str) -> (DesignerHost, Value) {
    open_with_selection(
        bytes,
        false,
        &json!({
            "column_types":[["text","text","number",result_type,score_type]],
            "extra_columns":[[]]
        }),
    )
}

fn contacts_cell(table: &Value, row: usize, column: usize) -> &Value {
    let field = &table["columns"][column]["id"];
    table["rows"][row]["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|cell| cell["target"]["field"] == *field)
        .unwrap()
}

fn edit_contact(host: &mut DesignerHost, opened: &Value, row: usize, column: usize, input: &Value) {
    let ids = &opened["metadata"]["sheets"][0];
    ok(&host.request(
        &serde_json::to_vec(&json!({
            "type":"edit_cells", "expected_revision":"resident/0",
            "edits":[{"target":{"entity":ids["rows"][row]["entity_id"], "field":ids["columns"][column]["field_id"]},"input":input}]
        }))
        .unwrap(),
    ));
}

#[test]
fn xlsx_mixed_auto_keeps_live_score_and_overwrites_blank_cell() {
    let original = contacts("", "");
    let source = import_xlsx(&original).unwrap();
    assert_eq!(column_type(&source.sheets[0], 4), "text");
    let (mut host, opened) = open_contacts(&original, "text", "auto");
    let table = &opened["opened"]["table"];
    for (row, score) in [80.0, 81.0, 82.0, 83.0].into_iter().enumerate() {
        assert_eq!(
            contacts_cell(table, row, 4)["stored"],
            json!({"kind":"number","value":score})
        );
    }
    let score = contacts_cell(table, 4, 4);
    assert!(score["formula"]["source"].is_string());
    assert_eq!(
        score["calculated"]["result"],
        json!({"kind":"text","value":"low"})
    );

    edit_contact(
        &mut host,
        &opened,
        4,
        1,
        &json!({"kind":"text","value":"B6 found"}),
    );
    let expected = ok(&host.observe_occurrence());
    let saved = send(
        &mut host,
        &json!({"type":"export_xlsx_overwrite","expected":expected}),
        &[],
    );
    ok(&saved.reply);
    let bytes = saved.bytes.unwrap();
    let (mut host, reopened) = open_contacts(&bytes, "text", "auto");
    let mut expected = source.sheets;
    expected[0].rows[4][1].value = SourceValue::Text {
        value: "B6 found".into(),
    };
    assert_eq!(import_xlsx(&bytes).unwrap().sheets, expected);

    edit_contact(
        &mut host,
        &reopened,
        0,
        4,
        &json!({"kind":"number","input":"90"}),
    );
    let table = ok(&host.request(br#"{"type":"query_table","collection":"sheet_1"}"#));
    assert_eq!(
        contacts_cell(&table, 4, 4)["calculated"]["result"],
        json!({"kind":"text","value":"high"})
    );

    let (mut host, explicit) = open_contacts(&original, "text", "text");
    let saved = edit_existing_and_save(
        &mut host,
        &explicit["metadata"]["sheets"][0],
        1,
        "Explicit Text",
    );
    assert_import_changes_refused(&saved, "Contacts!E2");
}

#[test]
fn xlsx_mixed_auto_keeps_legacy_formula_without_cache() {
    let original = contacts(r#"<c r="D2"><f>IF(C2>=2,E2,"Retail")</f></c>"#, "");
    let (_, opened) = open_contacts(&original, "text", "auto");
    assert!(
        opened["ledger"]
            .as_array()
            .unwrap()
            .iter()
            .all(|finding| { finding["code"] != "xlsx_auto_promotion_round_trip_failed" })
    );
    let table = &opened["opened"]["table"];
    assert_eq!(
        contacts_cell(table, 0, 4)["stored"],
        json!({"kind":"text","value":"80"})
    );
    let dependent = contacts_cell(table, 0, 3);
    assert!(dependent["formula"]["source"].is_string());
    assert_eq!(
        dependent["calculated"]["result"],
        json!({"kind":"text","value":"80"})
    );
}

#[test]
fn xlsx_mixed_auto_keeps_full_column_countif_live() {
    let original = contacts(r#"<c r="D2"><f>COUNTIF(E2:E6,">81")</f><v>2</v></c>"#, "");
    let (_, opened) = open_contacts(&original, "number", "auto");
    let table = &opened["opened"]["table"];
    assert_eq!(contacts_cell(table, 0, 4)["stored"]["kind"], "number");
    let count = contacts_cell(table, 0, 3);
    assert!(count["formula"]["source"].is_string());
    assert_eq!(count["calculated"]["value"], 2.0);
}

#[test]
fn xlsx_mixed_auto_keeps_recognized_footer() {
    let original = contacts(
        "",
        r#"<row r="7"><c r="A7" t="inlineStr"><is><t>Total</t></is></c><c r="C7"><f>SUM(C2:C6)</f><v>2</v></c></row>"#,
    );
    assert!(
        import_xlsx(&original).unwrap().sheets[0]
            .layout
            .summary_row
            .is_some()
    );
    let (mut host, opened) = open_contacts(&original, "text", "auto");
    assert_eq!(
        contacts_cell(&opened["opened"]["table"], 0, 4)["stored"]["kind"],
        "number"
    );
    let reply = send(
        &mut host,
        &json!({"type":"export","expected_revision":"resident/0","metadata":opened["metadata"],"format":"xlsx","collection":"sheet_1"}),
        &[],
    );
    ok(&reply.reply);
    let reopened = import_xlsx(&reply.bytes.unwrap()).unwrap();
    assert_eq!(
        reopened.sheets[0]
            .layout
            .summary_row
            .as_ref()
            .unwrap()
            .cells[0]
            .column,
        2
    );
}

fn budget_with_blank(original: &[u8]) -> Vec<u8> {
    let mut members = parts(original);
    let xml = std::str::from_utf8(&members[FIRST_SHEET]).unwrap();
    let blanked = xml.replace(r#"<c r="B3" s="2" t="n"><v>540000</v></c>"#, "");
    assert_ne!(blanked, xml);
    members.insert(FIRST_SHEET.into(), blanked.into_bytes());
    pack(members)
}

fn invoice_without_summary(original: &[u8]) -> Vec<u8> {
    let mut members = parts(original);
    let xml = std::str::from_utf8(&members[FIRST_SHEET]).unwrap();
    let data_row = xml.replace(">SUM(D4:D8)</f><v>197.9</v>", ">D8</f><v>30</v>");
    assert_ne!(data_row, xml);
    members.insert(FIRST_SHEET.into(), data_row.into_bytes());
    pack(members)
}

fn edit_blank_append_and_clear(
    host: &mut DesignerHost,
    ids: &Value,
    rows: (usize, usize),
    column: usize,
) -> HostReply {
    let field = &ids["columns"][1]["field_id"];
    let edited = ok(&host.request(&serde_json::to_vec(&json!({
        "type":"edit_cells", "expected_revision":"resident/0",
        "edits":[
            {"target":{"entity":ids["rows"][rows.0]["entity_id"], "field":field},
             "input":{"kind":"number","input":"123"}},
            {"target":{"entity":ids["rows"][rows.1]["entity_id"], "field":ids["columns"][column]["field_id"]},
             "input":{"kind":"clear"}}
        ]
    })).unwrap()));
    append_and_save(host, field, &edited["resulting_revision"])
}

fn append_and_save(host: &mut DesignerHost, field: &Value, revision: &Value) -> HostReply {
    let appended = ok(&host.request(
        &serde_json::to_vec(&json!({
            "type":"insert_row", "expected_revision":revision, "collection":"sheet_1",
            "initializers":[{"field":field, "input":{"kind":"number","input":"456"}}]
        }))
        .unwrap(),
    ));
    let expected = ok(&host.observe_occurrence());
    assert_eq!(expected["revision"], appended["resulting_revision"]);
    send(
        host,
        &json!({"type":"export_xlsx_overwrite", "expected":expected}),
        &[],
    )
}

const TABLE_PART: &str = "xl/tables/table1.xml";

fn budget_with_table() -> Vec<u8> {
    let mut members = parts(&budget_with_table_without_totals());
    let table = std::str::from_utf8(&members[TABLE_PART])
        .unwrap()
        .replace(
            "totalsRowShown=\"0\"",
            "totalsRowShown=\"1\" totalsRowCount=\"1\"",
        )
        .replace(
            r#"<autoFilter ref="A1:E4"/>"#,
            r#"<autoFilter ref="A1:E3"/>"#,
        );
    members.insert(TABLE_PART.into(), table.into_bytes());
    pack(members)
}

fn budget_with_table_without_totals() -> Vec<u8> {
    let mut members = parts(BUDGET);
    let worksheet = std::str::from_utf8(&members[FIRST_SHEET]).unwrap().replace(
        "</worksheet>",
        r#"<tableParts count="1"><tablePart xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId1"/></tableParts></worksheet>"#,
    );
    let types = std::str::from_utf8(&members["[Content_Types].xml"]).unwrap().replace(
        "</Types>",
        r#"<Override PartName="/xl/tables/table1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml"/></Types>"#,
    );
    members.insert(FIRST_SHEET.into(), worksheet.into_bytes());
    members.insert("[Content_Types].xml".into(), types.into_bytes());
    members.insert("xl/worksheets/_rels/sheet1.xml.rels".into(), br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/table" Target="../tables/table1.xml"/></Relationships>"#.to_vec());
    members.insert(TABLE_PART.into(), br#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="BudgetTable" displayName="BudgetTable" ref="A1:E4" totalsRowShown="0">
<autoFilter ref="A1:E4"/><tableColumns count="5"><tableColumn id="1" name="Cost centre"/><tableColumn id="2" name="Budget"/><tableColumn id="3" name="Spent"/><tableColumn id="4" name="Used"/><tableColumn id="5" name="Review"/></tableColumns></table>"#.to_vec());
    pack(members)
}

#[test]
fn xlsx_overwrite_refuses_table_append_but_saves_cell_edits() {
    let original = budget_with_table();
    let (column, text, saved) = edit_and_save(&original);
    let mut before = parts(&original);
    let mut after = parts(saved.bytes.as_deref().unwrap());
    before.remove(FIRST_SHEET).unwrap();
    after.remove(FIRST_SHEET).unwrap();
    assert_eq!(before, after);
    check_saved(&original, column, text, saved);

    let source = import_xlsx(&original).unwrap();
    let (mut host, opened, _) = open(&original, &source.sheets, false);
    let field = &opened["metadata"]["sheets"][0]["columns"][1]["field_id"];
    let saved = append_and_save(&mut host, field, &json!("resident/0"));
    let wire: Value = serde_json::from_slice(&saved.reply).unwrap();
    assert_eq!(saved.bytes.as_deref().map(<[u8]>::len), None, "{wire}");
    assert_eq!(wire["error"]["code"], "xlsx_overwrite_refused", "{wire}");
    let diagnostic = &wire["error"]["diagnostics"][0];
    assert_eq!(diagnostic["code"], "xlsx_source_table_append", "{wire}");
    assert_eq!(diagnostic["path"], source.sheets[0].name);
    assert!(
        diagnostic["message"]
            .as_str()
            .unwrap()
            .contains("Save a copy")
    );
}

#[test]
fn xlsx_overwrite_extends_table_on_append() {
    let mut members = parts(&budget_with_table_without_totals());
    let worksheet = std::str::from_utf8(&members[FIRST_SHEET])
        .unwrap()
        .replace(r#"ref="A1:E4""#, r#"ref="A1:F4""#)
        .replacen(
            "</row>",
            r#"<c r="F1" t="inlineStr"><is><t>Total budget</t></is></c></row>"#,
            1,
        )
        .replace(
            "</row></sheetData>",
            r#"<c r="F4"><f>SUM(BudgetTable[Budget])</f><v>820000</v></c></row></sheetData>"#,
        );
    members.insert(FIRST_SHEET.into(), worksheet.into_bytes());
    let workbook = std::str::from_utf8(&members["xl/workbook.xml"])
        .unwrap()
        .replace(r#" fullCalcOnLoad="1""#, "");
    members.insert("xl/workbook.xml".into(), workbook.into_bytes());
    let original = pack(members.clone());

    let source = import_xlsx(&original).unwrap();
    let (mut host, opened, _) = open(&original, &source.sheets, false);
    let field = &opened["metadata"]["sheets"][0]["columns"][1]["field_id"];
    let saved = append_and_save(&mut host, field, &json!("resident/0"));
    ok(&saved.reply);
    let bytes = saved.bytes.unwrap();
    let reopened = import_xlsx(&bytes).unwrap();
    assert_eq!(
        reopened.sheets[0].rows[3][1].value,
        SourceValue::Number { value: 456.0 }
    );
    assert!(!reopened.ledger.iter().any(|entry| entry.blocking));
    let mut after = parts(&bytes);
    let worksheet = std::str::from_utf8(&after[FIRST_SHEET]).unwrap();
    assert!(worksheet.contains("<f>SUM(BudgetTable[Budget])</f>"));
    let table = after.remove(TABLE_PART).unwrap();
    let table = std::str::from_utf8(&table).unwrap();
    let expected = std::str::from_utf8(&members.remove(TABLE_PART).unwrap())
        .unwrap()
        .replace(r#"ref="A1:E4""#, r#"ref="A1:E5""#);
    assert_eq!(table, expected);
    members.remove(FIRST_SHEET).unwrap();
    after.remove(FIRST_SHEET).unwrap();
    assert_eq!(members, after);
}

#[test]
fn xlsx_overwrite_table_append_and_other_sheet_edit_recalculate_workbook() {
    check_multisheet_table_append(false);
}

#[test]
fn xlsx_overwrite_two_table_appends_recalculate_workbook() {
    check_multisheet_table_append(true);
}

fn check_multisheet_table_append(second_table: bool) {
    let original = workbook_with_second_sheet(second_table);
    let source = import_xlsx(&original).unwrap();
    let (mut host, opened, _) = open(&original, &source.sheets, false);
    let second = &opened["metadata"]["sheets"][1];
    let field = &second["columns"][1]["field_id"];
    let request = if second_table {
        json!({"type":"insert_row", "expected_revision":"resident/0", "collection":"sheet_2",
            "initializers":[{"field":field, "input":{"kind":"number","input":"789"}}]})
    } else {
        json!({"type":"edit_cells", "expected_revision":"resident/0", "edits":[
            {"target":{"entity":second["rows"][0]["entity_id"],"field":field},
             "input":{"kind":"number","input":"789"}}
        ]})
    };
    let changed = ok(&host.request(&serde_json::to_vec(&request).unwrap()));
    let first_field = &opened["metadata"]["sheets"][0]["columns"][1]["field_id"];
    let saved = append_and_save(&mut host, first_field, &changed["resulting_revision"]);
    ok(&saved.reply);
    let bytes = saved.bytes.unwrap();
    let reopened = import_xlsx(&bytes).unwrap();
    assert_eq!(
        reopened.sheets[0].rows[3][1].value,
        SourceValue::Number { value: 456.0 }
    );
    let second_row = if second_table { 3 } else { 0 };
    assert_eq!(
        reopened.sheets[1].rows[second_row][1].value,
        SourceValue::Number { value: 789.0 }
    );
    let saved_parts = parts(&bytes);
    let workbook = std::str::from_utf8(&saved_parts["xl/workbook.xml"]).unwrap();
    assert!(
        workbook.contains(r#"<calcPr calcId="124519" fullCalcOnLoad="1""#),
        "{workbook}"
    );
    let first_table = std::str::from_utf8(&saved_parts[TABLE_PART]).unwrap();
    assert_eq!(first_table.matches(r#"ref="A1:E5""#).count(), 2);
    if second_table {
        let table = std::str::from_utf8(&saved_parts["xl/tables/table2.xml"]).unwrap();
        assert_eq!(table.matches(r#"ref="A1:E5""#).count(), 2);
    }
}

fn workbook_with_second_sheet(second_table: bool) -> Vec<u8> {
    let mut members = parts(&budget_with_table_without_totals());
    let workbook = std::str::from_utf8(&members["xl/workbook.xml"])
        .unwrap()
        .replace(r#" fullCalcOnLoad="1""#, "")
        .replace(
            "</sheets>",
            r#"<sheet name="Forecast" sheetId="2" r:id="rId4"/></sheets>"#,
        );
    members.insert("xl/workbook.xml".into(), workbook.into_bytes());
    let rels = std::str::from_utf8(&members["xl/_rels/workbook.xml.rels"]).unwrap().replace(
        "</Relationships>",
        r#"<Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/></Relationships>"#,
    );
    members.insert("xl/_rels/workbook.xml.rels".into(), rels.into_bytes());
    let mut worksheet = std::str::from_utf8(&members[FIRST_SHEET]).unwrap().replace(
        "<v>0.7164700000000001</v>",
        "<f>C2/B2</f><v>0.7164700000000001</v>",
    );
    let mut types = std::str::from_utf8(&members["[Content_Types].xml"]).unwrap().replace(
        "</Types>",
        r#"<Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#,
    );
    if second_table {
        let table = std::str::from_utf8(&members[TABLE_PART])
            .unwrap()
            .replacen(r#"id="1""#, r#"id="2""#, 1)
            .replace("BudgetTable", "ForecastTable");
        members.insert("xl/tables/table2.xml".into(), table.into_bytes());
        let rels = std::str::from_utf8(&members["xl/worksheets/_rels/sheet1.xml.rels"])
            .unwrap()
            .replace("table1.xml", "table2.xml");
        members.insert(
            "xl/worksheets/_rels/sheet2.xml.rels".into(),
            rels.into_bytes(),
        );
        types = types.replace(
            "</Types>",
            r#"<Override PartName="/xl/tables/table2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml"/></Types>"#,
        );
    } else {
        worksheet.truncate(worksheet.find("<tableParts").unwrap());
        worksheet.push_str("</worksheet>");
    }
    members.insert("xl/worksheets/sheet2.xml".into(), worksheet.into_bytes());
    members.insert("[Content_Types].xml".into(), types.into_bytes());
    pack(members)
}

#[test]
fn xlsx_overwrite_refuses_append_after_manual_table_summary() {
    check_table_append_refused(
        FIRST_SHEET,
        "<v>80000</v>",
        "<f>SUM(B2:B3)</f><v>740000</v>",
        "xlsx_source_summary_append",
    );
}

#[test]
fn xlsx_overwrite_refuses_append_to_calculated_table_column() {
    check_table_append_refused(
        TABLE_PART,
        r#"<tableColumn id="4" name="Used"/>"#,
        r#"<tableColumn id="4" name="Used"><calculatedColumnFormula>[@Spent]/[@Budget]</calculatedColumnFormula></tableColumn>"#,
        "xlsx_source_table_append",
    );
}

#[test]
fn xlsx_overwrite_refuses_append_to_sorted_table() {
    check_table_append_refused(
        TABLE_PART,
        "<tableColumns",
        r#"<sortState ref="A2:E4"><sortCondition ref="B2:B4"/></sortState><tableColumns"#,
        "xlsx_source_table_append",
    );
}

#[test]
fn xlsx_overwrite_refuses_append_with_invalid_merge_range() {
    check_table_append_refused(
        FIRST_SHEET,
        "<pageMargins",
        r#"<mergeCells count="1"><mergeCell ref="F4:broken"/></mergeCells><pageMargins"#,
        "xlsx_source_table_append",
    );
}

fn check_table_append_refused(part: &str, from: &str, to: &str, code: &str) {
    let mut members = parts(&budget_with_table_without_totals());
    let xml = std::str::from_utf8(&members[part]).unwrap();
    let changed = xml.replace(from, to);
    assert_ne!(changed, xml);
    members.insert(part.into(), changed.into_bytes());
    let original = pack(members);
    let source = import_xlsx_with(
        &original,
        &ImportOptions {
            keep_summary_rows: true,
            ..ImportOptions::default()
        },
    )
    .unwrap();
    let (mut host, opened, _) = open(&original, &source.sheets, true);
    let field = &opened["metadata"]["sheets"][0]["columns"][1]["field_id"];
    let saved = append_and_save(&mut host, field, &json!("resident/0"));
    let wire: Value = serde_json::from_slice(&saved.reply).unwrap();
    assert_eq!(wire["error"]["code"], "xlsx_overwrite_refused", "{wire}");
    assert!(saved.bytes.is_none(), "{wire}");
    assert_eq!(wire["error"]["diagnostics"][0]["code"], code, "{wire}");
}

#[test]
fn xlsx_overwrite_refuses_table_append_after_gap() {
    let mut members = parts(&budget_with_table_without_totals());
    let worksheet = std::str::from_utf8(&members[FIRST_SHEET])
        .unwrap()
        .replace("</sheetData>", r#"<row r="5"/></sheetData>"#);
    members.insert(FIRST_SHEET.into(), worksheet.into_bytes());
    let original = pack(members);
    let source = import_xlsx(&original).unwrap();
    let (mut host, opened, _) = open(&original, &source.sheets, false);
    let field = &opened["metadata"]["sheets"][0]["columns"][1]["field_id"];
    let saved = append_and_save(&mut host, field, &json!("resident/0"));
    let wire: Value = serde_json::from_slice(&saved.reply).unwrap();
    assert!(saved.bytes.is_none(), "{wire}");
    assert_eq!(wire["error"]["code"], "xlsx_overwrite_refused", "{wire}");
    assert_eq!(
        wire["error"]["diagnostics"][0]["code"], "xlsx_source_table_append",
        "{wire}"
    );
}

#[test]
fn xlsx_overwrite_refuses_append_below_summary() {
    let original = FIXTURES[0].1;
    for keep_summary_rows in [false, true] {
        let options = ImportOptions {
            keep_summary_rows,
            ..ImportOptions::default()
        };
        let source = import_xlsx_with(original, &options).unwrap();
        assert_eq!(
            source.sheets[0].layout.summary_row.is_some(),
            !keep_summary_rows
        );
        check_summary_append_refusal(original, &source.sheets, keep_summary_rows);
    }
}

#[test]
fn xlsx_overwrite_refuses_append_below_summary_with_formatted_blank_row() {
    let mut members = parts(FIXTURES[0].1);
    let xml = std::str::from_utf8(&members[FIRST_SHEET]).unwrap();
    let formatted = xml.replace(
        "</sheetData>",
        r#"<row r="10"><c r="D10" s="2"/></row></sheetData>"#,
    );
    assert_ne!(formatted, xml);
    members.insert(FIRST_SHEET.into(), formatted.into_bytes());
    let original = pack(members);
    let options = ImportOptions {
        keep_summary_rows: true,
        ..ImportOptions::default()
    };
    let source = import_xlsx_with(&original, &options).unwrap();
    check_summary_append_refusal(&original, &source.sheets, true);
}

fn check_summary_append_refusal(original: &[u8], sheets: &[SourceSheet], keep_summary_rows: bool) {
    let (mut host, opened, _) = open(original, sheets, keep_summary_rows);
    let field = &opened["metadata"]["sheets"][0]["columns"][1]["field_id"];
    let saved = append_and_save(&mut host, field, &json!("resident/0"));
    let wire: Value = serde_json::from_slice(&saved.reply).unwrap();
    assert_eq!(wire["error"]["code"], "xlsx_overwrite_refused", "{wire}");
    assert!(saved.bytes.is_none(), "{wire}");
    let diagnostic = &wire["error"]["diagnostics"][0];
    assert_eq!(diagnostic["code"], "xlsx_source_summary_append", "{wire}");
    assert_eq!(diagnostic["path"], format!("{}!9:9", sheets[0].name));
}

fn check_sparse_edits(name: &str, original: &[u8]) {
    let budget = name == "10-department-budget";
    let (filled, cleared, clear_column) = if budget { (1, 0, 0) } else { (5, 1, 2) };
    let options = ImportOptions {
        keep_summary_rows: !budget,
        ..ImportOptions::default()
    };
    let source = import_xlsx_with(original, &options).unwrap();
    let (mut host, opened, _) = open(original, &source.sheets, options.keep_summary_rows);
    assert_eq!(source.sheets[0].rows[filled][1].value, SourceValue::Empty);
    assert_ne!(
        source.sheets[0].rows[cleared][clear_column].value,
        SourceValue::Empty
    );
    let saved = edit_blank_append_and_clear(
        &mut host,
        &opened["metadata"]["sheets"][0],
        (filled, cleared),
        clear_column,
    );
    let receipt = ok(&saved.reply);
    let output = saved.bytes.unwrap();
    let reopened = import_xlsx_with(&output, &options).unwrap();
    let rows = &reopened.sheets[0].rows;
    assert_eq!(rows.len(), source.sheets[0].rows.len() + 1);
    assert_eq!(rows[filled][1].value, SourceValue::Number { value: 123.0 });
    assert_eq!(
        rows.last().unwrap()[1].value,
        SourceValue::Number { value: 456.0 }
    );
    assert_eq!(rows[cleared][clear_column].value, SourceValue::Empty);
    check_untouched_parts(original, &output, &receipt);
    let before = parts(original);
    let after = parts(&output);
    for (path, bytes) in &before {
        if path != FIRST_SHEET && (budget || path != "xl/workbook.xml") {
            assert_eq!(&after[path], bytes, "{path}");
        }
    }
    let xml = std::str::from_utf8(&before[FIRST_SHEET]).unwrap();
    let expected = if budget {
        xml.replace("A1:E4", "A1:E5")
            .replace(
                r#"<c r="A2" t="inlineStr"><is><t>Facilities</t></is></c>"#,
                "",
            )
            .replace(r#"<c r="C3""#, r#"<c r="B3" t="n"><v>123</v></c><c r="C3""#)
            .replace(
                "</sheetData>",
                r#"<row r="5"><c r="B5" t="n"><v>456</v></c></row></sheetData>"#,
            )
    } else {
        xml.replace("A1:D9", "A1:D10")
            .replace(
                r#"<c r="C5" s="2" t="n"><v>48</v></c>"#,
                r#"<c r="C5" s="2"/>"#,
            )
            .replace(r#"<c r="D9""#, r#"<c r="B9" t="n"><v>123</v></c><c r="D9""#)
            .replace(
                "</sheetData>",
                r#"<row r="10"><c r="B10" t="n"><v>456</v></c></row></sheetData>"#,
            )
    };
    assert_eq!(after[FIRST_SHEET], expected.as_bytes());
}

fn audit_workbook_path(directory: Option<&Path>, name: &str) -> PathBuf {
    if let Some(directory) = directory {
        return directory.join(format!("{name}.xlsx"));
    }
    let runtime = Path::new(env!("CARGO_MANIFEST_DIR"));
    match name {
        "08-work-two-sheets" => runtime.join("../tests/fixtures/interop/ordinary-two-sheet.xlsx"),
        "09-work-cross-sheet" => runtime.join("../tests/fixtures/interop/reference-two-sheet.xlsx"),
        // The Sheet cases use the public fixtures from tachiko-sheet at 30b4d65.
        _ => runtime.join(format!("tests/native_tables_export/fixtures/{name}.xlsx")),
    }
}

#[test]
#[ignore = "runs the full XLSX overwrite audit corpus"]
fn xlsx_overwrite_audit_corpus() {
    let directory = std::env::var_os("WORK_XLSX_AUDIT_CORPUS").map(PathBuf::from);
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
        let path = audit_workbook_path(directory.as_deref(), name);
        let original = std::fs::read(&path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        match name {
            "10-department-budget" => check_sparse_edits(name, &budget_with_blank(&original)),
            "01-sheet-invoice" => check_sparse_edits(name, &invoice_without_summary(&original)),
            _ => {}
        }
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
