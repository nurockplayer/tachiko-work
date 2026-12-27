//! Work #1436 acceptance through public merge outcomes.
use tachiko_merge_engine::{
    ConflictFacetV2, ConflictKind, MergeOutcome, MergeOutcomeV2, merge, merge_v2,
};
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

#[test]
fn one_sided_changes_and_identical_outcomes_retain_exact_pairs() {
    let base = row(Some(SOURCE));
    let removed = row(None);
    let revised = row(Some("PRIVATE_XL_CANARY+1"));
    let mut other = base.clone();
    other.title = "Updated".into();
    let mut both = revised.clone();
    both.title = other.title.clone();
    for (a, b, expected) in [
        (&removed, &base, &removed),
        (&base, &removed, &removed),
        (&revised, &revised, &revised),
        (&other, &revised, &both),
    ] {
        let MergeOutcomeV2::Merged(candidate) = merge_v2(&base, a, b) else {
            panic!("compatible changes must merge")
        };
        assert!(candidate.unmaterialized_fields().is_empty());
        assert_eq!(candidate.title, expected.title);
        assert_eq!(candidate.entities, expected.entities);
        assert_eq!(
            candidate.retained_excel_formulas,
            expected.retained_excel_formulas
        );
    }
}

#[test]
fn divergent_edits_do_not_splice_or_disclose_source_bodies() {
    let base = row(Some(SOURCE));
    let revised = row(Some("PRIVATE_XL_CANARY+1"));
    let mut changed = row(None);
    changed
        .entities
        .get_mut(&"row".into())
        .unwrap()
        .fields
        .insert("amount".into(), Value::Number(Number::new(55.0).unwrap()));
    let mut absent = row(None);
    absent.entities.clear();
    for (b, l, r, facet, kind) in [
        (
            &base,
            &revised,
            &changed,
            ConflictFacetV2::StoredValue,
            ConflictKind::ConcurrentChange,
        ),
        (
            &base,
            &absent,
            &revised,
            ConflictFacetV2::Subject,
            ConflictKind::DeleteModify,
        ),
        (
            &absent,
            &base,
            &revised,
            ConflictFacetV2::Subject,
            ConflictKind::ConcurrentAddition,
        ),
    ] {
        let MergeOutcomeV2::Conflicted(conflicts) = merge_v2(b, l, r) else {
            panic!("expected a coherent conflict")
        };
        assert_eq!(conflicts.len(), 1);
        let c = &conflicts[0];
        assert_eq!((c.facet(), c.kind()), (facet, kind));
        assert_ne!(c.left(), c.right());
        assert_ne!(c.base(), c.right());
        assert!(!format!("{c:?}").contains("PRIVATE_XL_CANARY"));
    }
}

#[test]
fn frozen_merge_keeps_refusing_marked_documents() {
    let plain = row(None);
    let marked = row(Some(SOURCE));
    assert!(matches!(
        merge(&plain, &plain, &marked),
        MergeOutcome::UnsupportedRetainedExcel
    ));
}
