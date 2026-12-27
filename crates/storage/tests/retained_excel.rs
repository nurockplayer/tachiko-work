//! Work #1426 storage acceptance through public byte and document boundaries.
use tachiko_storage::{
    CanonicalRoProjectV3 as Tree, decode_portable_package_v1, decode_roproj_current,
    encode_portable_package_v1, encode_roproj_current, encode_roproj_v3,
};

const LEGACY: &[u8] = include_bytes!("fixtures/format-freeze/portable-landed.ro");
const FIRST: &str = r#"{"entity":"row-formula-10","field":"d","text":" if( B2, \"原文\", 0 ) "}"#;
const SECOND: &str = r#"{"entity":"row-formula-12","field":"d","text":"B4+1"}"#;

fn with_sources(version: u8, records: &str) -> Result<Tree, String> {
    let package = decode_portable_package_v1(LEGACY).unwrap();
    let files = package
        .tree()
        .files()
        .iter()
        .map(|file| {
            let bytes = if file.path() == "manifest.json" {
                let old = std::str::from_utf8(file.bytes()).unwrap();
                let prefix = old.strip_suffix("\n}\n").unwrap().replace(
                    "\"format_version\": 3",
                    &format!("\"format_version\": {version}"),
                );
                format!("{prefix},\n  \"retained_excel_formulas\": [{records}]\n}}\n").into_bytes()
            } else {
                file.bytes().to_vec()
            };
            (file.path().to_owned(), bytes)
        })
        .collect();
    Tree::try_from_current_files_with_profile(files, |_| Ok::<_, ()>(()))
        .map(|(tree, _)| tree)
        .map_err(|e| format!("{e:?}"))
}

#[test]
fn scalar_sources_survive_exact_native_and_portable_round_trip() {
    let tree = with_sources(4, &format!("{FIRST},{SECOND}")).unwrap();
    let doc = decode_roproj_current(&tree).unwrap();
    assert_eq!(
        encode_roproj_current(&doc, &tree.presentation().unwrap()).unwrap(),
        tree
    );
    assert!(encode_roproj_v3(&doc).is_err());
    let bytes = encode_portable_package_v1(&tree).unwrap();
    assert_eq!(decode_portable_package_v1(&bytes).unwrap().tree(), &tree);
    let mut damaged = bytes;
    let offset = damaged.windows(4).position(|w| w == b"B4+1").unwrap();
    damaged[offset] = b'C';
    assert!(decode_portable_package_v1(&damaged).is_err());
}

#[test]
fn legacy_stays_byte_identical_and_cannot_claim_sources() {
    let package = decode_portable_package_v1(LEGACY).unwrap();
    assert_eq!(encode_portable_package_v1(package.tree()).unwrap(), LEGACY);
    assert!(with_sources(3, FIRST).is_err());
}

#[test]
fn reject_invalid_retained_records() {
    for bad in [
        String::new(),
        format!("{FIRST},{FIRST}"),
        format!("{SECOND},{FIRST}"),
        FIRST.replace("row-formula-10", "missing"),
        FIRST.replace("\"d\"", "\"missing\""),
        FIRST.replace("\"d\"", "\"f\""),
        SECOND.replace("B4+1", ""),
        SECOND.replace("B4+1", "B4+1\",\"unexpected\":\"x"),
    ] {
        assert!(with_sources(4, &bad).is_err(), "accepted {bad}");
    }
}

#[test]
fn retained_text_is_not_subject_to_the_authored_expression_limit() {
    let body = format!("  {}  ", "日本語".repeat(500));
    assert!(body.len() > 4096);
    let tree = with_sources(4, &SECOND.replace("B4+1", &body)).unwrap();
    let doc = decode_roproj_current(&tree).unwrap();
    assert_eq!(
        encode_roproj_current(&doc, &tree.presentation().unwrap()).unwrap(),
        tree
    );
}
