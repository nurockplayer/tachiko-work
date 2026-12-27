use super::*;
use tachiko_semantic_core::FieldRef;

fn marked(value: &str, source: &str) -> Document {
    let mut doc = value_document(value);
    doc.retained_excel_formulas
        .insert(FieldRef::new("e", "f"), source.into());
    doc
}

fn delta(a: &Document, b: &Document) -> CanonicalSemanticDelta {
    canonical_delta(CANONICAL_SEMANTIC_DELTA_V2, a, b).unwrap()
}

#[test]
fn complete_cells_compare_both_sides_exactly_without_disclosing_sources() {
    let a = marked("x", "OLD_SENTINEL()");
    let b = marked("x", "é");
    let c = marked("x", "e\u{301}");
    let changed = marked("y", "é");
    let source_only = delta(&a, &b);
    let both = delta(&a, &changed);
    assert_eq!(both.facts().len(), 1);
    assert_eq!(both.facts()[0].ordering_key(), (4, vec!["e", "s", "f"], 1));
    assert_ne!(both.facts(), source_only.facts());
    assert_ne!(both.facts(), delta(&c, &changed).facts());
    assert_ne!(source_only.facts(), delta(&a, &c).facts());
    assert_eq!(format!("{b:#?}"), format!("{c:#?}"));
    assert_eq!(format!("{source_only:?}"), format!("{:?}", delta(&a, &c)));
    let empty = doc_with_schemas(&["s"]);
    for (left, right) in [
        (delta(&empty, &a), delta(&empty, &b)),
        (delta(&a, &empty), delta(&b, &empty)),
    ] {
        assert_eq!(left.facts().len(), 1);
        assert_ne!(left.facts(), right.facts());
        assert_eq!(format!("{left:#?}"), format!("{right:#?}"));
    }
}

#[test]
fn marked_membership_orders_both_schemas_and_other_owners() {
    let mut a = marked("x", "old");
    a.schemas = doc_with_schemas(&["s", "archive"]).schemas;
    let mut row = a.entities["e"].clone();
    row.id = "a".into();
    row.key = "a".into();
    a.entities.insert(row.id.clone(), row);
    let mut b = a.clone();
    b.entities.get_mut("e").unwrap().schema = "archive".into();
    b.retained_excel_formulas
        .insert(FieldRef::new("a", "f"), "new".into());
    let full = delta(&a, &b);
    assert_eq!(
        full.facts()
            .iter()
            .map(Fact::ordering_key)
            .collect::<Vec<_>>(),
        [
            (3, vec!["e"], 3),
            (4, vec!["a", "s", "f"], 1),
            (4, vec!["e", "archive", "f"], 0),
            (4, vec!["e", "s", "f"], 2),
        ]
    );
    assert_eq!(full, compare_scoped(&a, &b, &DiffScope::default()));
    b.retained_excel_formulas.remove(&FieldRef::new("e", "f"));
    let unmarked_destination = delta(&a, &b);
    assert_ne!(full.facts()[2], unmarked_destination.facts()[2]);
    assert_eq!(full.facts()[3], unmarked_destination.facts()[3]);
}

#[test]
fn invalid_sources_on_either_side_refuse_even_empty_scope() {
    let valid = value_document("x");
    let mut overlap = marked("x", "PRIVATE_SOURCE");
    overlap.set_authored_formula(&FieldRef::new("e", "f"), Some("A1".into()));
    let mut wrong_schema = marked("x", "PRIVATE_SOURCE");
    wrong_schema.schemas.get_mut("s").unwrap().fields.clear();
    let mut bound = marked("x", "PRIVATE_SOURCE");
    bound.entities.get_mut("e").unwrap().fields.insert(
        "f".into(),
        Value::Formula(Expression::TextLiteral("x".into())),
    );
    for invalid in [marked("x", ""), overlap, wrong_schema, bound] {
        for (a, b) in [(&invalid, &valid), (&valid, &invalid)] {
            let ca = calculate(a).unwrap();
            let cb = calculate(b).unwrap();
            let v2 = CANONICAL_SEMANTIC_DELTA_V2;
            for result in [
                canonical_delta(v2, a, b),
                canonical_delta_with_calculations(v2, a, b, &ca, &cb),
                canonical_delta_scoped(v2, a, b, &ca, &cb, &DiffScope::default()),
            ] {
                let error = result.unwrap_err();
                assert!(!format!("{error:?} {error}").contains("PRIVATE_SOURCE"));
            }
        }
    }
}
