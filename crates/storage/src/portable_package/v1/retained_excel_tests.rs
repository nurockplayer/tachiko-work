use super::*;
use crate::{decode_roproj_current, encode_roproj_current, roproj_version_for};

const LEGACY: &[u8] = include_bytes!("../../../tests/fixtures/format-freeze/portable-landed.ro");
const VALID: &str = r#"[{"entity":"row-input","field":"a","text":"  A1  "}]"#;

fn files(records: &str) -> Vec<(String, Vec<u8>)> {
    let mut files = decode(LEGACY)
        .unwrap()
        .tree()
        .files()
        .iter()
        .map(|file| (file.path().to_owned(), file.bytes().to_vec()))
        .collect::<Vec<_>>();
    let old = std::str::from_utf8(&files[0].1).unwrap();
    let prefix = old
        .strip_suffix("\n}\n")
        .unwrap()
        .replace("\"format_version\": 3", "\"format_version\": 4");
    files[0].1 = format!("{prefix},\n  \"retained_excel_formulas\": {records}\n}}\n").into_bytes();
    files
}

fn admit(records: &str) -> Result<CanonicalRoProjectV3, FormatError> {
    CanonicalRoProjectV3::try_from_files_with_definition_error(files(records), |_| unreachable!())
}

#[test]
fn retained_excel_targets_stored_literals_only() {
    for field in ["a", "b", "d", "n", "t"] {
        let tree = admit(&VALID.replace("\"a\"", &format!("\"{field}\""))).unwrap();
        let doc = decode_roproj_current(&tree).unwrap();
        assert_eq!(roproj_version_for(&doc), 4);
        assert_eq!(
            encode_roproj_current(&doc.clone(), &tree.presentation().unwrap()).unwrap(),
            tree
        );
    }
    for (entity, field) in [
        ("row-input", "r"),
        ("row-formula-10", "f"),
        ("row-formula-10", "n"),
    ] {
        let records = VALID
            .replace("row-input", entity)
            .replace("\"a\"", &format!("\"{field}\""));
        assert!(matches!(
            admit(&records),
            Err(FormatError::InvalidRoProjectRepresentation { .. })
        ));
    }
}

#[test]
fn retained_excel_requires_exact_wire_records() {
    admit(VALID).unwrap();
    for bad in [
        "null",
        r#"[{"entity":"","field":"a","text":"x"}]"#,
        r#"[{"entity":"row-input","field":null,"text":"x"}]"#,
        r#"[{"entity":"row-input","field":"a"}]"#,
        r#"[{"entity":"row-input","field":"a","text":"x","text":"x"}]"#,
        r#"[{"field":"a","entity":"row-input","text":"x"}]"#,
        r#"[{"entity":"row-input", "field":"a","text":"x"}]"#,
    ] {
        assert!(admit(bad).is_err(), "accepted {bad}");
    }
}

fn package(files: &[(String, Vec<u8>)], root: [u8; 32], version: u32) -> Vec<u8> {
    let manifest = render_manifest(&root, version);
    let mut entries = vec![Entry {
        name: PACKAGE_PATHS[0],
        body: manifest.as_bytes(),
    }];
    entries.extend(files.iter().enumerate().map(|(i, (_, body))| {
        Entry {
            name: PACKAGE_PATHS
                .get(i + 1)
                .copied()
                .unwrap_or(PACKAGE_PRESENTATION_PATH),
            body,
        }
    }));
    build_zip(&entries).unwrap()
}

#[test]
fn retained_excel_checks_root_domain_version_and_rehashed_target() {
    let valid = files(VALID);
    let root = payload_root_from_files(&valid, 4);
    decode(&package(&valid, root, 4)).unwrap();
    let wrong_domain = payload_root_from_files(&valid, 3);
    let invalid = files(&VALID.replace("\"a\"", "\"r\""));
    for bytes in [package(&valid, wrong_domain, 4), package(&invalid, root, 4)] {
        assert!(matches!(
            decode(&bytes),
            Err(FormatError::PortablePackage(
                PortablePackageError::IntegrityMismatch
            ))
        ));
    }
    assert!(matches!(
        decode(&package(&valid, wrong_domain, 3)),
        Err(FormatError::PortablePackage(
            PortablePackageError::PayloadManifestMismatch
        ))
    ));
    assert!(matches!(
        decode(&package(&invalid, payload_root_from_files(&invalid, 4), 4)),
        Err(FormatError::PortablePackage(
            PortablePackageError::NonCanonicalPayload { .. }
        ))
    ));
}
