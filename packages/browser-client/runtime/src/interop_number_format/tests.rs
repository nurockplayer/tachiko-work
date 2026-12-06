use super::{NumberFormatKind::*, classify};

#[test]
fn stored_formats_round_trip_only_exact_xlsx_codes() {
    use tachiko_workspace_engine::NumberFormat;

    for format in [
        NumberFormat {
            decimals: 2,
            kind: tachiko_workspace_engine::NumberFormatKind::Plain,
            thousands_separator: true,
        },
        NumberFormat {
            decimals: 0,
            kind: tachiko_workspace_engine::NumberFormatKind::Percent,
            thousands_separator: false,
        },
        NumberFormat {
            decimals: 3,
            kind: tachiko_workspace_engine::NumberFormatKind::Currency { code: "JPY".into() },
            thousands_separator: true,
        },
    ] {
        let code = super::to_excel(&format);
        assert_eq!(super::from_excel(&code), Some(format));
    }
    for unsupported in [
        "General",
        "0.##",
        "0.00;[Red]-0.00",
        "$#,##0.00",
        "\"usd\" 0.00",
    ] {
        assert_eq!(super::from_excel(unsupported), None, "{unsupported}");
    }
}

#[test]
fn excel_currency_patterns_map_to_their_named_currency() {
    use tachiko_workspace_engine::NumberFormat;

    fn currency(code: &str, decimals: u8, thousands_separator: bool) -> NumberFormat {
        NumberFormat {
            decimals,
            kind: tachiko_workspace_engine::NumberFormatKind::Currency { code: code.into() },
            thousands_separator,
        }
    }

    for (pattern, expected) in [
        (r##""$"#,##0.00"##, currency("USD", 2, true)),
        ("$#,##0.00", currency("USD", 2, true)),
        (r"\$0", currency("USD", 0, false)),
        ("[$$-409]#,##0", currency("USD", 0, true)),
        ("[$NT$-404]#,##0", currency("TWD", 0, true)),
        ("[$$-404]0.00", currency("TWD", 2, false)),
        ("[$¥-411]#,##0", currency("JPY", 0, true)),
        ("[$¥-804]0.00", currency("CNY", 2, false)),
        ("#,##0.00 [$€-1]", currency("EUR", 2, true)),
        ("#,##0.00 €", currency("EUR", 2, true)),
        ("£#,##0", currency("GBP", 0, true)),
        (r#""TWD" #,##0"#, currency("TWD", 0, true)),
        (r#"#,##0 "EUR""#, currency("EUR", 0, true)),
        ("[$USD] 0.00", currency("USD", 2, false)),
    ] {
        assert_eq!(
            super::from_excel_currency(pattern),
            Some(expected),
            "{pattern}"
        );
    }
    for pattern in [
        "¥#,##0",
        "[$$-411]0",
        r##""$"#,##0.00_);("$"#,##0.00)"##,
        "[Red]$0",
        "$0.##",
        "$0.00E+00",
        r#""SKU" 0"#,
        "$",
        "0",
        "$$0",
    ] {
        assert_eq!(super::from_excel_currency(pattern), None, "{pattern}");
    }
    // Every bare symbol the mapper accepts must also pass classification,
    // or the cell is rejected before column inference sees it.
    for pattern in ["$0", "€0", "£0", "¥0", "￥0", "₩0", "₹0"] {
        assert_eq!(
            super::classify(Some(pattern)),
            Ok(super::NumberFormatKind::Number),
            "{pattern}"
        );
    }
}

#[test]
fn xlsx_column_format_uses_display_code_and_csv_keeps_raw_number() {
    use crate::interop_adapter::{
        SourceCell, SourceColumn, SourceLayout, SourceSheet, SourceValue, SourceWorkbook,
        export_csv, export_xlsx, import_xlsx,
    };
    use tachiko_workspace_engine::NumberFormat;

    let format = NumberFormat {
        decimals: 2,
        kind: tachiko_workspace_engine::NumberFormatKind::Percent,
        thousands_separator: true,
    };
    let workbook = SourceWorkbook {
        sheets: vec![SourceSheet {
            name: "Numbers".into(),
            has_header: true,
            columns: vec![SourceColumn {
                name: "Rate".into(),
                width: None,
                number_format: Some(format.clone()),
            }],
            rows: vec![vec![SourceCell {
                value: SourceValue::Number { value: 0.125 },
                ..SourceCell::default()
            }]],
            layout: SourceLayout::default(),
        }],
        ledger: Vec::new(),
    };
    let csv = String::from_utf8(export_csv(&workbook.sheets[0]).unwrap()).unwrap();
    assert_eq!(csv, "Rate\r\n0.125\r\n");
    let imported = import_xlsx(&export_xlsx(&workbook).unwrap()).unwrap();
    assert_eq!(imported.sheets[0].columns[0].number_format, Some(format));
    assert_eq!(
        imported.sheets[0].rows[0][0].style.number_format.as_deref(),
        Some("#,##0.00%")
    );
}

#[test]
fn calendar_months_and_contextual_minutes() {
    for pattern in [
        "m",
        "mm",
        "mmm",
        "mmmm",
        "mmmmm",
        "[$-411]mm",
        "m/d/yy",
        "d-mmm-yy",
        "d-mmm",
        "mmm-yy",
        "yyyy-mm-dd",
        "m/d/yy h:mm",
        "hh mmm",
        "h:mm m",
    ] {
        assert_eq!(classify(Some(pattern)), Ok(Date), "{pattern}");
    }
    for pattern in [
        "h:mm:ss",
        "h:mm AM/PM",
        "h:mm:ss AM/PM",
        "mm:ss",
        "h\"hours\" mm",
        "mm\\:ss",
        "[m]",
        "[ss]",
        "yyyy-mm-dd [h]",
        "[m] yyyy-mm-dd",
    ] {
        assert_eq!(classify(Some(pattern)), Ok(Time), "{pattern}");
    }
}

#[test]
fn supported_numeric_literals_and_brackets() {
    for pattern in [
        "General",
        "h:mm",
        "[h]:mm",
        "0.00E+00",
        "##0.0E-0",
        "# ?/?",
        "#,##0 ;(#,##0)",
        "#,##0 ;[Red](#,##0)",
        "#,##0.00;(#,##0.00)",
        "#,##0.00;[Red](#,##0.00)",
        "@",
        "0;0%",
        "[$¥-411]0;[$$-409]0",
        "[$USD-411]0",
        "[$-411]0",
        "[$€-407]0",
        "[>=1]0;[Red]0",
        "[Color56]0",
        "0_);(0)",
        "0* ;0",
        "0\\;;0",
        "0\";date yyyy h\"",
        "0\\m",
        "0\"a\\\"%\\\"b\"",
    ] {
        assert_eq!(classify(Some(pattern)), Ok(Number), "{pattern}");
    }
    assert_eq!(classify(None), Ok(Number));
}

#[test]
fn sections_are_uniform_and_text_section_is_not_numeric() {
    for pattern in ["yyyy;mm;dd;@", "mm;yyyy;dd;\"text\"@"] {
        assert_eq!(classify(Some(pattern)), Ok(Date));
    }
    assert_eq!(classify(Some("0;0;0;@%")), Ok(Number));
    for pattern in [
        "0;yyyy",
        "yyyy;0",
        "yyyy;yyyy;0",
        "0;0;mm",
        "h;yyyy",
        "yyyy;h",
        "0;;;;",
        "0;0;0;@;@",
    ] {
        assert!(classify(Some(pattern)).is_err(), "{pattern}");
    }
}

#[test]
fn currency_text_is_retained_without_inventing_identity() {
    for pattern in [
        "[$CAD-409]0",
        "[$AUD-C09]0",
        "[$CNY-804]0",
        "[$R$-416]0",
        "[$CAD]0",
        "[$CAD-409]0;[$JPY-411]0",
        "[$-411]0",
    ] {
        assert_eq!(classify(Some(pattern)), Ok(Number), "{pattern}");
    }
}

#[test]
fn malformed_unknown_and_oversized_formats_fail_closed() {
    for pattern in [
        "banana",
        "ggge",
        "rrrr",
        "unsupported_builtin_23",
        "[DBNum1]0",
        "[unknown]0",
        "[Color57]0",
        "[>=oops]0",
        "[$CAD-xyz]0",
        "[$CAD;USD-409]0",
        "[$CAD_USD-409]0",
        "[$CAD\\USD-409]0",
        "[$CAD\n-409]0",
        "[$-xyz]0",
        "[Red",
        "[[Red]]0",
        "0]",
        "0\\",
        "0_",
        "0*",
        "0\"no end",
        "0E",
        "0E+",
        "eeee",
        "hhhh",
        "mmmmmm",
    ] {
        assert!(classify(Some(pattern)).is_err(), "{pattern}");
    }
    assert!(classify(Some(&"0".repeat(4097))).is_err());
    assert_eq!(classify(Some(&"0".repeat(4096))), Ok(Number));
}
