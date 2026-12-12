use std::fmt::Write;
use std::io::{Cursor, Read};

use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

use super::{
    CapacityXmlCount, ImportOptions, InteropError, MAX_TEXT_CAPACITY_ROWS, OutputProfile,
    SourceColumn, SourceLayout, SourceValue, capacity_auxiliary_xml_reserve, capacity_header_bytes,
    capacity_header_limit, capacity_worksheet, column_name, export_xlsx, import_csv, import_xlsx,
    import_xlsx_source, max_physical_rows, output_profile, plain_tag, st_xstring,
    validate_text_capacity,
};
use crate::{CapacityExceeded, CapacityLimit};

fn capacity_xlsx_with_title(rows: usize, summary: bool) -> Vec<u8> {
    let mut xml = String::from(
        "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Title</t></is></c></row><row r=\"2\"/><row r=\"3\"><c r=\"A3\" t=\"inlineStr\"><is><t>Name</t></is></c><c r=\"B3\" t=\"inlineStr\"><is><t>Amount</t></is></c></row>",
    );
    for row in 4..=rows + 3 {
        write!(
            xml,
            "<row r=\"{row}\"><c r=\"A{row}\"><v>1</v></c><c r=\"B{row}\"><v>2</v></c></row>"
        )
        .unwrap();
    }
    if summary {
        let last = rows + 3;
        let total = last + 1;
        write!(xml, "<row r=\"{total}\"><c r=\"A{total}\" t=\"inlineStr\"><is><t>Total</t></is></c><c r=\"B{total}\"><f>SUM(B4:B{last})</f><v>0</v></c></row>").unwrap();
    }
    xml.push_str("</sheetData></worksheet>");
    xlsx_with_sheet(&xml)
}

fn xlsx_with_sheet(xml: &str) -> Vec<u8> {
    let workbook = import_csv(b"Name,Amount\n1,2\n", &ImportOptions::default()).unwrap();
    let template = super::export_xlsx_for_profile(&workbook, OutputProfile::TextCapacity).unwrap();
    let mut input = ZipArchive::new(Cursor::new(template)).unwrap();
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for index in 0..input.len() {
        let mut entry = input.by_index(index).unwrap();
        let name = entry.name().to_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        output.start_file(&name, options).unwrap();
        if name == "xl/worksheets/sheet1.xml" {
            std::io::Write::write_all(&mut output, xml.as_bytes()).unwrap();
        } else {
            std::io::Write::write_all(&mut output, &bytes).unwrap();
        }
    }
    output.finish().unwrap().into_inner()
}

#[test]
fn capacity_xlsx_title_and_blank_rows_do_not_count_as_data() {
    let workbook = import_xlsx(&capacity_xlsx_with_title(MAX_TEXT_CAPACITY_ROWS, false)).unwrap();
    assert_eq!(workbook.sheets[0].rows.len(), MAX_TEXT_CAPACITY_ROWS);
    assert_eq!(workbook.sheets[0].layout.rows_above_header, 2);
    assert!(
        workbook
            .ledger
            .iter()
            .any(|finding| finding.code == "rows_above_header_skipped")
    );
    assert_eq!(output_profile(&workbook), OutputProfile::TextCapacity);
    assert!(!workbook.ledger.iter().any(|finding| finding.blocking));
}

#[test]
fn capacity_xlsx_header_offset_refuses_exact_data_row_count() {
    let error =
        import_xlsx(&capacity_xlsx_with_title(MAX_TEXT_CAPACITY_ROWS + 1, false)).unwrap_err();
    assert_eq!(
        error,
        InteropError::Capacity(CapacityExceeded {
            limit: CapacityLimit::TableRows,
            maximum: MAX_TEXT_CAPACITY_ROWS,
            attempted: MAX_TEXT_CAPACITY_ROWS + 1,
            collection: Some("Imported table".into()),
        })
    );
}

#[test]
fn explicit_millionth_row_header_compacts_before_allocation() {
    // #819.1, #826 and #800.3 are one prefix-allocation regression.
    let options = ImportOptions {
        header_rows: vec![Some(1_000_000)],
        ..ImportOptions::default()
    };
    // This fails on main before the fixture can allocate a million rows.
    assert_eq!(max_physical_rows(10_000, &options, 0), 10_001);
    let mut xml = format!(
        "<worksheet xmlns=\"{}\"><sheetData><row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>Title</t></is></c></row>",
        super::MAIN
    );
    for row in [1_000_000, 1_000_001] {
        write!(xml, "<row r=\"{row}\">").unwrap();
        for column in 0..32 {
            let address = format!("{}{row}", column_name(column));
            if row == 1_000_000 {
                write!(
                    xml,
                    "<c r=\"{address}\" t=\"inlineStr\"><is><t>F{column}</t></is></c>"
                )
                .unwrap();
            } else {
                write!(xml, "<c r=\"{address}\"><f>UNKNOWN(1)</f><v>2</v></c>").unwrap();
            }
        }
        xml.push_str("</row>");
    }
    xml.push_str("</sheetData></worksheet>");
    let workbook = import_xlsx_source(&xlsx_with_sheet(&xml), &options, true).unwrap();
    let sheet = &workbook.sheets[0];
    assert_eq!(sheet.rows.len(), 1);
    assert_eq!(sheet.columns.len(), 32);
    assert_eq!(sheet.layout.rows_above_header, 999_999);
    assert!(
        workbook
            .ledger
            .iter()
            .any(|finding| finding.code == "unsupported_formula_kept_value"
                && finding.location == "Imported table!AF1000001")
    );
    assert!(!workbook.ledger.iter().any(|finding| finding.blocking));
}

#[test]
fn working_title_summary_import_and_refusal_use_data_rows() {
    // #819.2: titles, blank prefixes and excluded summaries are not data.
    for (summary, maximum) in [(false, 20_000), (true, 10_000)] {
        for explicit in [false, true] {
            let options = ImportOptions {
                header_rows: if explicit { vec![Some(3)] } else { Vec::new() },
                ..ImportOptions::default()
            };
            let workbook =
                import_xlsx_source(&capacity_xlsx_with_title(maximum, summary), &options, true)
                    .unwrap();
            assert_eq!(workbook.sheets[0].rows.len(), maximum);
            assert_eq!(workbook.sheets[0].layout.rows_above_header, 2);
            assert_eq!(workbook.sheets[0].layout.summary_row.is_some(), summary);
            assert!(!workbook.ledger.iter().any(|finding| finding.blocking));
            let attempted = maximum + 11;
            let overflow = capacity_xlsx_with_title(attempted, summary);
            let error = import_xlsx_source(&overflow, &options, true).unwrap_err();
            assert_eq!(
                error,
                InteropError::Capacity(CapacityExceeded {
                    limit: CapacityLimit::TableRows,
                    maximum,
                    attempted,
                    collection: Some("Imported table".into()),
                })
            );
        }
    }
}

#[test]
fn working_xlsx_formula_row_limit_ignores_explicit_title_rows() {
    let options = ImportOptions {
        header_rows: vec![Some(3)],
        ..ImportOptions::default()
    };
    let maximum = crate::capacity::WORKING_LIMITS.table_rows;
    let attempted = maximum + 1;
    let title = "<row r=\"1\"><c r=\"A1\"><f>1+1</f><v>2</v></c></row>";
    let header = "<row r=\"3\"><c r=\"A3\" t=\"inlineStr\"><is><t>Amount</t></is></c></row>";
    let mut xml = format!(
        "<worksheet xmlns=\"{}\"><sheetData>{title}{header}",
        super::MAIN
    );
    for row in 4..=attempted + 3 {
        write!(xml, "<row r=\"{row}\"><c r=\"A{row}\"><v>2</v></c></row>").unwrap();
    }
    xml.push_str("</sheetData></worksheet>");

    let workbook = import_xlsx_source(&xlsx_with_sheet(&xml), &options, true).unwrap();
    assert_eq!(workbook.sheets[0].rows.len(), attempted);
    assert_eq!(workbook.sheets[0].layout.rows_above_header, 2);
    assert!(!workbook.ledger.iter().any(|finding| finding.blocking));

    let xml = xml.replacen(
        "<c r=\"A4\"><v>2</v></c>",
        "<c r=\"A4\"><f>1+1</f><v>2</v></c>",
        1,
    );
    let error = import_xlsx_source(&xlsx_with_sheet(&xml), &options, true).unwrap_err();
    assert_eq!(
        error,
        InteropError::Capacity(CapacityExceeded {
            limit: CapacityLimit::TableRows,
            maximum,
            attempted,
            collection: Some("Imported table".into()),
        })
    );
}

#[test]
fn raw_csv_inspection_defers_capacity_output_until_explicit_number_selection() {
    use crate::{ImportFieldType, ImportSelection, StoredValueProjection, import_workbook};

    assert_eq!(capacity_header_limit(2), 39);
    assert_eq!(capacity_header_limit(16), 208);
    assert_eq!(capacity_auxiliary_xml_reserve(16), 1_434);
    let wide_headers = super::SourceSheet {
        name: "Capacity".into(),
        has_header: true,
        columns: (0..16)
            .map(|index| SourceColumn {
                name: format!("h{index}"),
                width: None,
                number_format: None,
            })
            .collect(),
        rows: Vec::new(),
        layout: SourceLayout::default(),
    };
    assert_eq!(capacity_header_bytes(&wide_headers), 55);
    let mut csv = String::from("label,amount\n");
    for row in 0..129 {
        writeln!(csv, "row{row},{}", if row == 0 { "-13.25" } else { "42.5" }).unwrap();
    }
    let source = import_csv(csv.as_bytes(), &ImportOptions::default()).unwrap();
    assert!(super::text_capacity_shape(&source));
    assert_eq!(
        source.sheets[0].rows[0][1].value,
        SourceValue::Text {
            value: "-13.25".into()
        }
    );
    assert!(validate_text_capacity(&source).is_err());

    let selection = ImportSelection {
        column_types: vec![vec![ImportFieldType::Text, ImportFieldType::Number]],
        extra_columns: vec![Vec::new()],
    };
    let (runtime, imported) =
        import_workbook(&source, &selection, "00000000-0000-4000-8000-000000000507").unwrap();
    assert_eq!(imported.opened.table.columns[1].field_type, "number");
    assert_eq!(
        imported.opened.table.rows[0].fields[1].stored,
        Some(StoredValueProjection::Number { value: -13.25 })
    );
    let workbook = runtime
        .export_workbook(&runtime.observe_occurrence().revision, &imported.metadata)
        .unwrap();
    let reopened = import_xlsx(&export_xlsx(&workbook).unwrap()).unwrap();
    assert_eq!(
        reopened.sheets[0].rows[0][1].value,
        SourceValue::Number { value: -13.25 }
    );

    let text_selection = ImportSelection {
        column_types: vec![vec![ImportFieldType::Text; 2]],
        extra_columns: vec![Vec::new()],
    };
    assert!(
        import_workbook(
            &source,
            &text_selection,
            "00000000-0000-4000-8000-000000000508"
        )
        .is_err()
    );
}

#[test]
fn unsafe_capacity_text_requires_a_finite_number_for_the_whole_column() {
    for invalid in ["-1+2", "inf", "not-a-number"] {
        let mut csv = String::from("label,amount\nrow0,-1\n");
        writeln!(csv, "row1,{invalid}\nrow2,2").unwrap();
        for _ in 0..126 {
            writeln!(csv, "row,2").unwrap();
        }
        assert!(import_csv(csv.as_bytes(), &ImportOptions::default()).is_err());
    }
}

#[test]
fn raw_token_grammar_and_shared_writer_count_agree() {
    for (raw, expected) in [
        ("a p=\"x\"q=\"y\"", false),
        ("a p=\"x<y\"", false),
        ("1:a", false),
        ("a:b:c", false),
        ("a p=\"x&amp;y\"", true),
        ("a\tp = 'x' q = \"y\" ", true),
    ] {
        assert_eq!(plain_tag(raw.as_bytes(), true), expected, "{raw}");
    }
    for (text, expected) in [
        ("_x000D_", true),
        ("_x00af_", true),
        ("_X000D_", false),
        ("_x000G_", false),
    ] {
        assert_eq!(st_xstring(text), expected);
    }
    let mut workbook = import_csv(b"a,b,c\none,two,three\n", &ImportOptions::default()).unwrap();
    workbook.sheets[0].rows[0][0].value = SourceValue::Text {
        value: "&<>\"'\r\n雪".into(),
    };
    workbook.sheets[0].rows[0][1].value = SourceValue::Empty;
    for value in [
        "plain雪\t\n",
        "&",
        "<",
        ">",
        "\"",
        "'",
        "\r",
        "_x0041_",
        "_x005F_x0041_",
        "_x0041_x0042_",
    ] {
        workbook.sheets[0].rows[0][0].value = SourceValue::Text {
            value: value.into(),
        };
        let reopened = import_xlsx(&export_xlsx(&workbook).unwrap()).unwrap();
        assert_eq!(
            reopened.sheets[0].rows[0][0].value,
            workbook.sheets[0].rows[0][0].value
        );
    }
    workbook.sheets[0].rows[0][0].value = SourceValue::Text {
        value: "&<>\"'\r\n雪".into(),
    };
    let row = workbook.sheets[0].rows[0].clone();
    for rows in [0, 8, 9, 98, 99, 998, 999, 8406] {
        workbook.sheets[0].rows = vec![row.clone(); rows];
        let mut output = String::new();
        let mut count = CapacityXmlCount(0);
        capacity_worksheet(&workbook.sheets[0], &mut output);
        capacity_worksheet(&workbook.sheets[0], &mut count);
        assert_eq!(count.0, output.len(), "{rows}");
    }
}
