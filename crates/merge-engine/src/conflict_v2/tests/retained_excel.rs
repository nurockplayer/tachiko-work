use tachiko_semantic_core::{Expression, FieldRef};

use super::*;

const BODY: &str = "PRIVATE_BODY(é)";

fn marked(body: &str) -> Document {
    let mut doc = basic_document();
    doc.retained_excel_formulas
        .insert(FieldRef::new("row", "value"), body.into());
    doc
}

fn candidate(base: &Document, left: &Document, right: &Document) -> MergeCandidate {
    let MergeOutcomeV2::Merged(result) = merge_v2(base, left, right) else {
        panic!("expected compatible complete facts");
    };
    result
}

fn conflicts(base: &Document, left: &Document, right: &Document) -> Vec<MergeConflictV2> {
    let MergeOutcomeV2::Conflicted(result) = merge_v2(base, left, right) else {
        panic!("expected divergent complete facts");
    };
    assert!(!format!("{result:#?}").contains("PRIVATE_BODY"));
    result
}

#[test]
fn admits_stored_scalar_tags_and_clears_the_whole_cell() {
    let mut empty = basic_document();
    empty
        .schemas
        .get_mut("schema")
        .unwrap()
        .fields
        .get_mut("value")
        .unwrap()
        .field_type = FieldType::Auto;
    empty.entities.get_mut("row").unwrap().fields.clear();
    for value in [
        Value::Number(number(10.0)),
        Value::Text("ten".into()),
        Value::Boolean(false),
        Value::Date("2026-12-28".parse().unwrap()),
    ] {
        let mut added = empty.clone();
        added
            .entities
            .get_mut("row")
            .unwrap()
            .fields
            .insert("value".into(), value);
        added
            .retained_excel_formulas
            .insert(FieldRef::new("row", "value"), BODY.into());
        assert_eq!(*candidate(&empty, &added, &empty), added);
        assert_eq!(*candidate(&added, &added, &empty), empty);
    }
}

#[test]
fn refuses_malformed_sources_and_invalid_siblings_before_comparison() {
    let valid = marked(BODY);
    let mut orphan = valid.clone();
    orphan.entities.clear();
    let mut overlap = valid.clone();
    overlap.set_authored_formula(&FieldRef::new("row", "value"), Some(BODY.into()));
    let mut wrong_schema = valid.clone();
    wrong_schema.entities.get_mut("row").unwrap().schema = "missing".into();
    let mut other = basic_document();
    other.id = "different".into();
    let invalid_value = |value| {
        let mut doc = valid.clone();
        doc.entities
            .get_mut("row")
            .unwrap()
            .fields
            .insert("value".into(), value);
        doc
    };
    for invalid in [
        marked(""),
        orphan,
        overlap,
        wrong_schema,
        other,
        invalid_value(Value::Reference("row".into())),
        invalid_value(Value::Formula(Expression::Number(number(1.0)))),
        invalid_value(Value::Text("wrong type".into())),
    ] {
        assert_eq!(
            merge_v2(&valid, &invalid, &marked("changed")),
            MergeOutcomeV2::UnsupportedRetainedExcel
        );
    }
}

#[test]
fn source_divergence_preserves_ordered_facts_and_unaffected_neighbors() {
    let mut base = marked(BODY);
    base.schemas
        .get_mut("schema")
        .unwrap()
        .fields
        .insert("a".into(), number_field("a"));
    let mut left = base.clone();
    left.entities
        .get_mut("row")
        .unwrap()
        .fields
        .insert("a".into(), Value::Number(number(2.0)));
    left.retained_excel_formulas
        .insert(FieldRef::new("row", "a"), BODY.into());
    let mut right = base.clone();
    right.retained_excel_formulas.insert(
        FieldRef::new("row", "value"),
        "PRIVATE_BODY(e\u{301})".into(),
    );
    let merged = candidate(&base, &left, &right);
    assert_eq!(merged.entities, left.entities);
    assert_eq!(
        merged.retained_excel_formulas[&FieldRef::new("row", "value")],
        "PRIVATE_BODY(e\u{301})"
    );
    assert_eq!(
        merged.retained_excel_formulas[&FieldRef::new("row", "a")],
        BODY
    );
    left.retained_excel_formulas
        .insert(FieldRef::new("row", "value"), format!("{BODY} "));
    right.entities = left.entities.clone();
    let ordered = conflicts(&base, &left, &right);
    assert_eq!(ordered.len(), 2);
    for (conflict, field, kind) in [
        (&ordered[0], "a", ConflictKind::ConcurrentAddition),
        (&ordered[1], "value", ConflictKind::ConcurrentChange),
    ] {
        assert_eq!(
            conflict.target(),
            &ConflictTarget::StoredEntityField {
                entity: "row".into(),
                schema: "schema".into(),
                field: field.into()
            }
        );
        assert_eq!(conflict.kind(), kind);
        assert_ne!(conflict.left(), conflict.right());
    }
    let reversed = conflicts(&base, &right, &left);
    assert_eq!(ordered[1].left(), reversed[1].right());
    assert_ne!(ordered[1].base(), ordered[1].right());
}

#[test]
fn complete_parents_compare_private_bodies_and_suppress_children() {
    let mut absent = basic_document();
    absent.entities.clear();
    let base = marked(BODY);
    let revised = marked(&format!("{BODY} "));
    assert_eq!(*candidate(&absent, &base, &base), base);
    let added = conflicts(&absent, &base, &revised);
    let deleted = conflicts(&base, &absent, &revised);
    assert_eq!((added.len(), deleted.len()), (1, 1));
    assert_eq!(added[0].facet(), ConflictFacetV2::Subject);
    assert_ne!(added[0].left(), added[0].right());
    assert_eq!(added[0].right(), deleted[0].right());
    assert_ne!(
        deleted[0].right(),
        conflicts(&base, &absent, &marked("PRIVATE_BODY(x)"))[0].right()
    );
}

#[test]
fn simultaneous_value_and_source_changes_use_one_observed_outcome() {
    let base = marked(BODY);
    let mut changed = marked("PRIVATE_BODY(B)");
    changed
        .entities
        .get_mut("row")
        .unwrap()
        .fields
        .insert("value".into(), Value::Number(number(42.0)));
    assert_eq!(*candidate(&base, &base, &changed), changed);
    let other = marked("PRIVATE_BODY(C)");
    let result = conflicts(&base, &changed, &other);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].kind(), ConflictKind::ConcurrentChange);
    assert_ne!(
        result[0].left(),
        conflicts(&base, &basic_document(), &other)[0].left()
    );
}

#[test]
fn move_and_old_schema_addition_keep_namesakes_distinct() {
    let mut base = basic_document();
    let mut archive = base.schemas["schema"].clone();
    archive.id = "archive".into();
    archive.key = "archive".into();
    base.schemas.insert(archive.id.clone(), archive);
    let mut old = base.clone();
    old.retained_excel_formulas = marked(BODY).retained_excel_formulas;
    let mut moved = base.clone();
    moved.entities.get_mut("row").unwrap().schema = "archive".into();
    moved.retained_excel_formulas = marked("destination").retained_excel_formulas;
    assert_eq!(*candidate(&old, &moved, &old), moved);
    let mut revised = old.clone();
    revised.retained_excel_formulas = marked(&format!("{BODY} ")).retained_excel_formulas;
    let deleted = conflicts(&old, &revised, &moved);
    assert_eq!(deleted.len(), 1);
    assert_eq!(deleted[0].kind(), ConflictKind::DeleteModify);
    assert_eq!(deleted[0].right(), &ConflictFactV2::Absent);
    base.entities.get_mut("row").unwrap().fields.clear();
    let a = candidate(&base, &old, &moved);
    let b = candidate(&base, &moved, &revised);
    assert_eq!(*a, moved);
    assert_eq!(*b, moved);
    assert_ne!(a.unmaterialized_fields(), b.unmaterialized_fields());
    assert_eq!(format!("{a:?}"), format!("{b:?}"));
}

#[test]
fn positional_retained_facts_follow_the_formula_target_schema() {
    use tachiko_semantic_core::{ColumnRef, RangeAggregateFunction, RowRank};

    let mut base = basic_document();
    let mut archive = base.schemas["schema"].clone();
    archive.id = "archive".into();
    archive.key = "archive".into();
    base.schemas.insert(archive.id.clone(), archive);
    let mut item = base.entities["row"].clone();
    item.id = "item".into();
    item.key = "item".into();
    base.entities.insert(item.id.clone(), item);

    let mut edited = base.clone();
    let row = edited.entities.get_mut("row").unwrap();
    row.schema = "archive".into();
    let formula = Value::Formula(Expression::RangeAggregate {
        function: RangeAggregateFunction::Sum,
        column: ColumnRef::new("schema", "value"),
        first_row: 1,
        last_row: 2,
    });
    row.fields.insert("value".into(), formula.clone());
    let mut reordered = base.clone();
    reordered.entities.get_mut("item").unwrap().rank = Some(RowRank::new("A").unwrap());
    reordered.retained_excel_formulas = marked(BODY).retained_excel_formulas;
    let positional = |side: &Document| {
        conflicts(&base, &edited, side)
            .into_iter()
            .find(|c| c.kind() == ConflictKind::PositionalOrderChange)
            .unwrap()
    };
    let moved = positional(&reordered);
    assert_eq!(moved.base(), &ConflictFactV2::Absent);
    assert_eq!(moved.right(), &ConflictFactV2::Absent);
    assert_eq!(
        moved.left(),
        &ConflictFactV2::Present(MergeValueV2::FieldValue(formula))
    );

    reordered.entities.get_mut("row").unwrap().schema = "archive".into();
    let same_schema = positional(&reordered);
    assert_eq!(same_schema.base(), &ConflictFactV2::Absent);
    assert_ne!(same_schema.right(), &ConflictFactV2::Absent);
    reordered.retained_excel_formulas = marked("PRIVATE_BODY(second)").retained_excel_formulas;
    assert_ne!(same_schema.right(), positional(&reordered).right());
}
