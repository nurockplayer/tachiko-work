use super::{IdGenerator, ImportIds, SemanticIdKind, import_id_width};

#[test]
fn ids_sort_in_serial_order_past_four_digits() {
    let mut ids = ImportIds {
        namespace: "n",
        serial: 0,
        width: import_id_width(10_001),
    };
    let generated: Vec<String> = (0..10_001)
        .map(|_| ids.generate(SemanticIdKind::Entity))
        .collect();
    assert!(generated.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(generated[0], "import_n_00001");
}

#[test]
fn a_small_import_keeps_its_four_digit_ids() {
    assert_eq!(import_id_width(1), 4);
    assert_eq!(import_id_width(9_999), 4);
    assert_eq!(import_id_width(10_000), 5);
    let mut ids = ImportIds {
        namespace: "n",
        serial: 0,
        width: import_id_width(9_999),
    };
    assert_eq!(ids.generate(SemanticIdKind::Entity), "import_n_0001");
}
