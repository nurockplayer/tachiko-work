use super::future_ooxml_formula;

#[test]
fn converts_only_future_function_tokens() {
    for name in ["DAYS", "XLOOKUP", "IFNA"] {
        let display = format!("{name}(B2,A2)");
        let ooxml = format!("_xlfn.{display}");
        assert_eq!(future_ooxml_formula(&ooxml, false), display);
        assert_eq!(future_ooxml_formula(&display, true), ooxml);
        assert_eq!(
            future_ooxml_formula(&ooxml.to_ascii_lowercase(), false),
            format!("{name}(b2,a2)")
        );
        assert_eq!(future_ooxml_formula(&ooxml, true), ooxml);
        let spaced = format!("{name} (B2,A2)");
        assert_eq!(
            future_ooxml_formula(&spaced, true),
            format!("_xlfn.{spaced}")
        );
        for text in [
            format!("'{name}(x'!A1"),
            format!("\"{name}(\""),
            format!("MY{name}(A1)"),
            format!("{name}!A1"),
            format!("'{name}''(x'!A1"),
            format!("\"a\"\"{name}(\""),
        ] {
            assert_eq!(future_ooxml_formula(&text, false), text);
            assert_eq!(future_ooxml_formula(&text, true), text);
        }
    }
    let nested = "IFNA(INDEX(C2:C4,MATCH(A2,A2:A4,0)),DAYS(B2,A2))";
    let xml = "_xlfn.IFNA(INDEX(C2:C4,MATCH(A2,A2:A4,0)),_xlfn.DAYS(B2,A2))";
    assert_eq!(future_ooxml_formula(nested, true), xml);
    assert_eq!(future_ooxml_formula(xml, false), nested);
    assert_eq!(
        future_ooxml_formula("_xlfn.OTHER(A1)", false),
        "_xlfn.OTHER(A1)"
    );
}
