use std::collections::BTreeMap;

use tachiko_semantic_core::{
    Document, Entity, EntityId, FieldConstraint, FieldDefinition, FieldId, FieldType, Number,
    Schema, SchemaId, Value,
};

use super::*;
use crate::merge;

fn number(value: f64) -> Number {
    Number::new(value).unwrap()
}

fn number_field(id: &str) -> FieldDefinition {
    FieldDefinition {
        id: id.into(),
        key: id.into(),
        display_name: None,
        number_format: None,
        date_format: None,
        field_type: FieldType::Number,
        required: false,
        constraint: FieldConstraint::None,
    }
}

fn basic_document() -> Document {
    let schema = Schema {
        headerless: false,
        field_order: None,
        id: "schema".into(),
        key: "items".into(),
        display_name: None,
        fields: BTreeMap::from([("value".into(), number_field("value"))]),
    };
    let entity = Entity {
        rank: None,
        id: EntityId::from("row"),
        key: "row".into(),
        schema: "schema".into(),
        fields: BTreeMap::from([("value".into(), Value::Number(number(1.0)))]),
    };
    Document {
        id: "doc".into(),
        title: "base".into(),
        schemas: BTreeMap::from([("schema".into(), schema)]),
        entities: BTreeMap::from([("row".into(), entity)]),
        authored_formulas: BTreeMap::new(),
        retained_excel_formulas: BTreeMap::new(),
        keyed_grouped_sum_definitions: BTreeMap::new(),
    }
}

fn range(max: f64) -> FieldConstraint {
    FieldConstraint::NumberInclusiveRange {
        min: number(0.0),
        max: number(max),
    }
}

#[test]
fn inherited_v1_one_sided_merge_and_conflict_facts_project_to_v2() {
    let base = basic_document();
    let mut left = base.clone();
    left.title = "left".into();
    let mut right = base.clone();
    right
        .entities
        .get_mut("row")
        .unwrap()
        .fields
        .insert("value".into(), Value::Number(number(2.0)));
    let MergeOutcomeV2::Merged(candidate) = merge_v2(&base, &left, &right) else {
        panic!("independent one-sided facts should merge");
    };
    assert_eq!(candidate.title, "left");
    assert_eq!(
        candidate.entities["row"].fields["value"],
        Value::Number(number(2.0))
    );

    let mut other = base.clone();
    other
        .entities
        .get_mut("row")
        .unwrap()
        .fields
        .insert("value".into(), Value::Number(number(3.0)));
    let MergeOutcomeV2::Conflicted(conflicts) = merge_v2(&base, &right, &other) else {
        panic!("divergent stored values should conflict");
    };
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].facet(), ConflictFacetV2::StoredValue);
    assert_eq!(conflicts[0].kind(), ConflictKind::ConcurrentChange);
    assert_eq!(conflicts[0].contract(), SEMANTIC_CONFLICT_V2);
}

#[test]
fn constraints_merge_unchanged_equal_one_sided_and_concurrent_atomically() {
    let base = basic_document();
    let mut left = base.clone();
    left.schemas
        .get_mut("schema")
        .unwrap()
        .fields
        .get_mut("value")
        .unwrap()
        .constraint = range(10.0);
    let mut right = base.clone();
    right
        .schemas
        .get_mut("schema")
        .unwrap()
        .fields
        .get_mut("value")
        .unwrap()
        .constraint = range(20.0);

    let MergeOutcomeV2::Merged(unchanged) = merge_v2(&base, &base, &base) else {
        panic!("unchanged state should merge");
    };
    assert_eq!(
        unchanged.schemas["schema"].fields["value"].constraint,
        FieldConstraint::None
    );
    for (ours, theirs) in [(&left, &base), (&base, &left), (&left, &left)] {
        let MergeOutcomeV2::Merged(candidate) = merge_v2(&base, ours, theirs) else {
            panic!("equal or one-sided constraint should merge");
        };
        assert_eq!(
            candidate.schemas["schema"].fields["value"].constraint,
            range(10.0)
        );
    }
    let MergeOutcomeV2::Conflicted(conflicts) = merge_v2(&base, &left, &right) else {
        panic!("different complete constraints should conflict");
    };
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].facet(), ConflictFacetV2::Constraint);
    assert_eq!(
        conflicts[0].base(),
        &ConflictFactV2::Present(MergeValueV2::Constraint(FieldConstraint::None))
    );
}

#[test]
fn schema_field_target_order_is_unicode_prefix_stable_across_permutations() {
    let ids = ["\u{10000}", "aa", "\u{e000}", "a"];
    let mut base = basic_document();
    let fields = ids
        .iter()
        .map(|id| ((*id).into(), number_field(id)))
        .collect::<BTreeMap<FieldId, _>>();
    base.schemas.get_mut("schema").unwrap().fields = fields;
    let make_side = |reversed: bool, maximum: f64| {
        let mut side = base.clone();
        let mut order = ids.to_vec();
        if reversed {
            order.reverse();
        }
        for id in order {
            side.schemas
                .get_mut("schema")
                .unwrap()
                .fields
                .get_mut(id)
                .unwrap()
                .constraint = range(maximum);
        }
        side
    };
    let left = make_side(true, 10.0);
    let right = make_side(false, 20.0);
    let expected = ["a", "aa", "\u{e000}", "\u{10000}"];
    for _ in 0..3 {
        let MergeOutcomeV2::Conflicted(conflicts) = merge_v2(&base, &left, &right) else {
            panic!("each divergent constraint should conflict");
        };
        let observed = conflicts
            .iter()
            .map(|conflict| match conflict.target() {
                ConflictTarget::SchemaField { field, .. } => field.as_str(),
                target => panic!("unexpected target: {target:?}"),
            })
            .collect::<Vec<_>>();
        assert_eq!(observed, expected);
        assert_eq!(
            conflicts,
            match merge_v2(&base, &make_side(false, 10.0), &make_side(true, 20.0)) {
                MergeOutcomeV2::Conflicted(conflicts) => conflicts,
                _ => panic!("permuted inputs still conflict"),
            }
        );
    }
}

#[test]
fn schema_qualified_value_transition_preserves_unmaterialized_evidence() {
    let mut base = Document::empty("doc", "title");
    for id in ["old", "new"] {
        base.schemas.insert(
            id.into(),
            Schema {
                headerless: false,
                field_order: None,
                id: id.into(),
                key: id.into(),
                display_name: None,
                fields: BTreeMap::from([("f".into(), number_field("f"))]),
            },
        );
    }
    base.entities.insert(
        "entity".into(),
        Entity {
            rank: None,
            id: "entity".into(),
            key: "entity".into(),
            schema: "old".into(),
            fields: BTreeMap::new(),
        },
    );
    let mut left = base.clone();
    left.entities
        .get_mut("entity")
        .unwrap()
        .fields
        .insert("f".into(), Value::Number(number(4.0)));
    let mut right = base.clone();
    right.entities.get_mut("entity").unwrap().schema = "new".into();

    let MergeOutcomeV2::Merged(candidate) = merge_v2(&base, &left, &right) else {
        panic!("qualified one-sided value plus schema change should reconcile");
    };
    assert_eq!(candidate.entities["entity"].schema, SchemaId::from("new"));
    assert!(candidate.entities["entity"].fields.is_empty());
    let (_, unmaterialized) = candidate.into_parts();
    assert_eq!(unmaterialized.len(), 1);
    assert_eq!(unmaterialized[0].entity(), &EntityId::from("entity"));
    assert_eq!(unmaterialized[0].source_schema(), &SchemaId::from("old"));
    assert_eq!(unmaterialized[0].selected_schema(), &SchemaId::from("new"));
}

#[test]
fn frozen_v1_still_refuses_constraint_bearing_documents() {
    let base = basic_document();
    let mut constrained = base.clone();
    constrained
        .schemas
        .get_mut("schema")
        .unwrap()
        .fields
        .get_mut("value")
        .unwrap()
        .constraint = range(10.0);
    assert_eq!(
        merge(&constrained, &constrained, &constrained),
        MergeOutcome::UnsupportedFieldConstraintChange
    );
    assert!(matches!(
        merge_v2(&constrained, &constrained, &constrained),
        MergeOutcomeV2::Merged(_)
    ));
}

fn ordered_document(order: Option<Vec<&str>>) -> Document {
    let mut document = basic_document();
    let schema = document.schemas.get_mut("schema").unwrap();
    schema.fields.insert("other".into(), number_field("other"));
    schema.field_order = order.map(|ids| ids.into_iter().map(FieldId::from).collect());
    document
}

fn merged_order(outcome: MergeOutcomeV2) -> Option<Vec<FieldId>> {
    let MergeOutcomeV2::Merged(candidate) = outcome else {
        panic!("expected a conflict-free merge");
    };
    candidate.schemas["schema"].field_order.clone()
}

#[test]
fn field_order_one_sided_change_merges_and_equal_changes_merge() {
    let base = ordered_document(None);
    let reordered = ordered_document(Some(vec!["value", "other"]));
    assert_eq!(
        merged_order(merge_v2(&base, &reordered, &base)),
        Some(vec![FieldId::from("value"), FieldId::from("other")])
    );
    assert_eq!(
        merged_order(merge_v2(&base, &base, &reordered)),
        Some(vec![FieldId::from("value"), FieldId::from("other")])
    );
    assert_eq!(
        merged_order(merge_v2(&base, &reordered, &reordered)),
        Some(vec![FieldId::from("value"), FieldId::from("other")])
    );
}

#[test]
fn field_order_conflicting_changes_conflict() {
    let base = ordered_document(None);
    let left = ordered_document(Some(vec!["value", "other"]));
    let right = ordered_document(Some(vec!["other", "value"]));
    let MergeOutcomeV2::Conflicted(conflicts) = merge_v2(&base, &left, &right) else {
        panic!("expected a field-order conflict");
    };
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].facet(), ConflictFacetV2::FieldOrder);
}

#[test]
fn deleting_a_schema_conflicts_with_reordering_it() {
    let base = ordered_document(None);
    let reordered = ordered_document(Some(vec!["value", "other"]));
    let mut deleted = base.clone();
    deleted.schemas.remove("schema");
    deleted
        .entities
        .retain(|_, entity| entity.schema.as_str() != "schema");
    for (left, right) in [(&deleted, &reordered), (&reordered, &deleted)] {
        let MergeOutcomeV2::Conflicted(conflicts) = merge_v2(&base, left, right) else {
            panic!("expected a delete/reorder conflict");
        };
        assert!(
            conflicts
                .iter()
                .any(|conflict| conflict.facet() == ConflictFacetV2::FieldOrder)
        );
    }
}

#[test]
fn concurrent_schema_additions_report_differing_orders() {
    let mut base = ordered_document(None);
    base.schemas.remove("schema");
    base.entities
        .retain(|_, entity| entity.schema.as_str() != "schema");
    let left = ordered_document(Some(vec!["value", "other"]));
    let right = ordered_document(Some(vec!["other", "value"]));
    let MergeOutcomeV2::Conflicted(conflicts) = merge_v2(&base, &left, &right) else {
        panic!("expected a concurrent-addition conflict");
    };
    assert!(
        conflicts
            .iter()
            .any(|conflict| conflict.facet() == ConflictFacetV2::FieldOrder)
    );
}

#[test]
fn independent_additions_to_an_ordered_schema_merge() {
    let base = ordered_document(Some(vec!["value", "other"]));
    let mut left = base.clone();
    let mut right = base.clone();
    for (document, id) in [(&mut left, "left_added"), (&mut right, "right_added")] {
        let schema = document.schemas.get_mut("schema").unwrap();
        schema.fields.insert(id.into(), number_field(id));
        schema.normalize_field_order();
    }
    assert_eq!(
        merged_order(merge_v2(&base, &left, &right)),
        Some(
            ["value", "other", "left_added", "right_added"]
                .map(FieldId::from)
                .to_vec()
        )
    );
}

#[test]
fn independent_field_removals_are_not_order_edits() {
    for order in [None, Some(vec!["value", "other"])] {
        let base = ordered_document(order);
        let mut left = base.clone();
        let mut right = base.clone();
        for (document, id) in [(&mut left, "value"), (&mut right, "other")] {
            let schema = document.schemas.get_mut("schema").unwrap();
            schema.fields.remove(id);
            schema.normalize_field_order();
            for entity in document.entities.values_mut() {
                entity.fields.remove(id);
            }
        }
        let outcome = merge_v2(&base, &left, &right);
        if let MergeOutcomeV2::Conflicted(conflicts) = &outcome {
            assert!(
                conflicts
                    .iter()
                    .all(|conflict| conflict.facet() != ConflictFacetV2::FieldOrder),
                "removals must not be reported as order edits"
            );
        }
    }
}

#[test]
fn a_one_sided_move_of_a_new_field_survives_the_merge() {
    let base = ordered_document(Some(vec!["value", "other"]));
    let mut right = base.clone();
    let schema = right.schemas.get_mut("schema").unwrap();
    schema.fields.insert("added".into(), number_field("added"));
    schema.field_order = Some(["added", "value", "other"].map(FieldId::from).to_vec());
    assert_eq!(
        merged_order(merge_v2(&base, &base, &right)),
        Some(["added", "value", "other"].map(FieldId::from).to_vec())
    );
}

#[test]
fn rank_merge_independent_equal_and_conflicting_changes() {
    use tachiko_semantic_core::{RowRank, compare_row_order};
    let mut base = basic_document();
    let mut second = base.entities["row"].clone();
    second.id = "second".into();
    second.key = "second".into();
    base.entities.insert(second.id.clone(), second);
    let mut left = base.clone();
    let mut right = base.clone();
    left.entities.get_mut("row").unwrap().rank = Some(RowRank::new("A").unwrap());
    right.entities.get_mut("second").unwrap().rank = Some(RowRank::new("A").unwrap());
    let MergeOutcomeV2::Merged(candidate) = merge_v2(&base, &left, &right) else {
        panic!("independent ranks must merge")
    };
    assert_eq!(candidate.entities["row"].rank, left.entities["row"].rank);
    assert_eq!(
        candidate.entities["second"].rank,
        right.entities["second"].rank
    );
    assert!(compare_row_order(&candidate.entities["row"], &candidate.entities["second"]).is_lt());
    assert!(compare_row_order(&left.entities["row"], &left.entities["second"]).is_lt());
    right = left.clone();
    let MergeOutcomeV2::Merged(candidate) = merge_v2(&base, &left, &right) else {
        panic!("equal rank changes must merge")
    };
    assert_eq!(candidate.entities["row"].rank, left.entities["row"].rank);
    right.entities.get_mut("row").unwrap().rank = Some(RowRank::new("B").unwrap());
    let MergeOutcomeV2::Conflicted(conflicts) = merge_v2(&base, &left, &right) else {
        panic!("unequal ranks must conflict")
    };
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].target(), &ConflictTarget::Entity("row".into()));
    assert_eq!(conflicts[0].facet(), ConflictFacetV2::Rank);
    assert_eq!(conflicts[0].kind(), ConflictKind::ConcurrentChange);
    assert_eq!(
        conflicts[0].base(),
        &ConflictFactV2::Present(MergeValueV2::Rank(None))
    );
    right = base.clone();
    right.entities.remove("row");
    for (l, r) in [(&left, &right), (&right, &left)] {
        let MergeOutcomeV2::Conflicted(conflicts) = merge_v2(&base, l, r) else {
            panic!("delete/rank change must conflict")
        };
        let conflict = &conflicts[0];
        assert_eq!(conflict.kind(), ConflictKind::DeleteModify);
        assert_eq!(conflict.facet(), ConflictFacetV2::Subject);
        let evidence = if l.entities.contains_key("row") {
            conflict.left()
        } else {
            conflict.right()
        };
        assert!(
            matches!(evidence, ConflictFactV2::Present(MergeValueV2::EntitySubject(subject))
            if subject.rank == left.entities["row"].rank)
        );
    }
    assert!(matches!(
        merge(&base, &left, &base),
        MergeOutcome::UnsupportedRowRank
    ));
}

mod retained_excel;
