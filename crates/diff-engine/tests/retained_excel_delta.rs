//! Steward acceptance for #1434. Exercise only public evidence boundaries.
use tachiko_diff_engine::{
    CANONICAL_SEMANTIC_DELTA_V2 as V2, CanonicalSemanticDelta, DiffError, DiffScope,
    canonical_delta, canonical_delta_scoped, canonical_delta_with_calculations, diff,
};
use tachiko_formula_engine::calculate;
use tachiko_semantic_core::{
    Document, Entity, FieldConstraint, FieldDefinition, FieldRef, FieldType, Number, Schema, Value,
};

const SOURCE: &str = "IF(A2,PRIVATE_XL_CANARY,42)";

fn row(source: Option<&str>) -> Document {
    let mut d = Document::empty("doc", "Orders");
    let field = FieldDefinition {
        id: "amount".into(),
        key: "amount".into(),
        display_name: None,
        number_format: None,
        date_format: None,
        field_type: FieldType::Number,
        required: false,
        constraint: FieldConstraint::None,
    };
    let schema = Schema {
        headerless: false,
        field_order: None,
        id: "orders".into(),
        key: "orders".into(),
        display_name: None,
        fields: [(field.id.clone(), field)].into(),
    };
    let entity = Entity {
        rank: None,
        id: "row".into(),
        key: "row".into(),
        schema: schema.id.clone(),
        fields: [("amount".into(), Value::Number(Number::new(42.0).unwrap()))].into(),
    };
    d.schemas.insert(schema.id.clone(), schema);
    d.entities.insert(entity.id.clone(), entity);
    if let Some(text) = source {
        d.retained_excel_formulas
            .insert(FieldRef::new("row", "amount"), text.into());
    }
    d
}

fn evidence(a: &Document, b: &Document) -> CanonicalSemanticDelta {
    let full = canonical_delta(V2, a, b).unwrap();
    let ca = calculate(a).unwrap();
    let cb = calculate(b).unwrap();
    let scope = DiffScope {
        entities: ["row".into()].into(),
        ..DiffScope::default()
    };
    assert_eq!(
        canonical_delta_with_calculations(V2, a, b, &ca, &cb).unwrap(),
        full
    );
    assert_eq!(
        canonical_delta_scoped(V2, a, b, &ca, &cb, &scope).unwrap(),
        full
    );
    assert!(!format!("{full:?}").contains("PRIVATE_XL_CANARY"));
    full
}

#[test]
fn identical_result_does_not_hide_a_source_transition() {
    let plain = row(None);
    let marked = row(Some(SOURCE));
    let changed = row(Some(&format!("{SOURCE} ")));
    assert!(evidence(&marked, &marked).facts().is_empty());
    let added = evidence(&plain, &marked);
    let removed = evidence(&marked, &plain);
    let revised = evidence(&marked, &changed);
    for delta in [&added, &removed, &revised] {
        assert_eq!(delta.facts().len(), 1);
    }
    assert_ne!(added, removed);
    assert_ne!(added, revised);
    assert_ne!(removed, revised);
}

#[test]
fn whole_row_changes_do_not_duplicate_or_lose_retained_state() {
    let marked = row(Some(SOURCE));
    let plain = row(None);
    let mut empty = plain.clone();
    empty.entities.clear();
    for (a, b, control) in [
        (&empty, &marked, evidence(&empty, &plain)),
        (&marked, &empty, evidence(&plain, &empty)),
    ] {
        let delta = evidence(a, b);
        assert_eq!(delta.facts().len(), 1);
        assert_ne!(delta, control);
    }
}

#[test]
fn unsupported_comparison_cannot_silently_drop_provenance() {
    let marked = row(Some(SOURCE));
    let plain = row(None);
    assert!(matches!(
        diff(&marked, &plain),
        Err(DiffError::UnsupportedRetainedExcel)
    ));
    assert!(canonical_delta("tachiko.semantic-delta/v1", &plain, &marked).is_err());
}

#[test]
fn marked_document_diagnostics_do_not_print_formula_bodies() {
    assert!(!format!("{:?}", row(Some(SOURCE))).contains("PRIVATE_XL_CANARY"));
}

#[test]
fn invalid_source_is_refused_even_outside_the_scoped_targets() {
    let plain = row(None);
    let mut orphan = plain.clone();
    orphan
        .retained_excel_formulas
        .insert(FieldRef::new("gone", "amount"), SOURCE.into());
    let ca = calculate(&plain).unwrap();
    let cb = calculate(&orphan).unwrap();
    for result in [
        canonical_delta(V2, &plain, &orphan),
        canonical_delta_scoped(V2, &plain, &orphan, &ca, &cb, &DiffScope::default()),
    ] {
        let error = result.unwrap_err();
        assert!(!format!("{error:?} {error}").contains("PRIVATE_XL_CANARY"));
    }
}
