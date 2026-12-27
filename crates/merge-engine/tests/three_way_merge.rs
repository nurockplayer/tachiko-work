use std::collections::BTreeMap;

use tachiko_formula_engine::calculate;
use tachiko_merge_engine::{
    ConflictFacet, ConflictFact, ConflictKind, ConflictTarget, MergeOutcome, MergeOutcomeV2,
    MergeValue, SchemaFieldSubject, merge, merge_v2,
};
use tachiko_semantic_core::{
    Date, Document, DocumentId, Entity, EntityId, Expression, FieldDefinition, FieldId, FieldKey,
    FieldRef, FieldType, Number, Schema, SchemaId, SchemaKey, Value,
};

fn balance_document(damage: f64, attack_interval: f64) -> Document {
    Document {
        id: DocumentId::from("balance"),
        title: "Balance".to_owned(),
        schemas: BTreeMap::from([(
            SchemaId::from("weapon"),
            Schema {
                headerless: false,
                field_order: None,
                id: SchemaId::from("weapon"),
                key: SchemaKey::from("weapon"),
                display_name: None,
                fields: BTreeMap::from([
                    (FieldId::from("damage"), number_field("damage")),
                    (
                        FieldId::from("attack_interval"),
                        number_field("attack_interval"),
                    ),
                    (FieldId::from("dps"), number_field("dps")),
                ]),
            },
        )]),
        entities: BTreeMap::from([(
            EntityId::from("iron_sword"),
            Entity {
                rank: None,
                id: EntityId::from("iron_sword"),
                key: "iron_sword".into(),
                schema: SchemaId::from("weapon"),
                fields: BTreeMap::from([
                    (FieldId::from("damage"), number(damage)),
                    (FieldId::from("attack_interval"), number(attack_interval)),
                    (
                        FieldId::from("dps"),
                        Value::Formula(Expression::Divide {
                            left: Box::new(Expression::Reference(FieldRef::new(
                                "iron_sword",
                                "damage",
                            ))),
                            right: Box::new(Expression::Reference(FieldRef::new(
                                "iron_sword",
                                "attack_interval",
                            ))),
                        }),
                    ),
                ]),
            },
        )]),
        authored_formulas: BTreeMap::new(),
        retained_excel_formulas: BTreeMap::new(),
        keyed_grouped_sum_definitions: BTreeMap::new(),
    }
}

#[test]
fn identical_merge_preserves_authored_formula_text() {
    let mut document = balance_document(12.0, 2.0);
    document.set_authored_formula(
        &FieldRef::new("iron_sword", "dps"),
        Some("B2  /  A2".into()),
    );

    let MergeOutcome::Merged(candidate) = merge(&document, &document, &document) else {
        panic!("identical documents must merge");
    };
    assert_eq!(*candidate, document);
    let MergeOutcomeV2::Merged(candidate) = merge_v2(&document, &document, &document) else {
        panic!("identical documents must merge in v2");
    };
    assert_eq!(*candidate, document);
}

fn field(id: &str, field_type: FieldType, required: bool) -> FieldDefinition {
    FieldDefinition {
        id: FieldId::from(id),
        key: FieldKey::from(id),
        display_name: None,
        number_format: None,
        date_format: None,
        field_type,
        required,
        constraint: tachiko_semantic_core::FieldConstraint::None,
    }
}

fn number_field(id: &str) -> FieldDefinition {
    field(id, FieldType::Number, true)
}

fn optional_number_field(id: &str) -> FieldDefinition {
    field(id, FieldType::Number, false)
}

fn text_field(id: &str) -> FieldDefinition {
    field(id, FieldType::Text, false)
}

fn number(value: f64) -> Value {
    Value::Number(Number::new(value).unwrap())
}

fn expected(value: f64) -> Number {
    Number::new(value).unwrap()
}

fn with_bonus(mut document: Document) -> Document {
    document
        .schemas
        .get_mut("weapon")
        .unwrap()
        .fields
        .insert(FieldId::from("bonus"), optional_number_field("bonus"));
    document
        .entities
        .get_mut("iron_sword")
        .unwrap()
        .fields
        .insert(FieldId::from("bonus"), number(4.0));
    document
}

fn with_release_date(mut document: Document, value: &str) -> Document {
    document.schemas.get_mut("weapon").unwrap().fields.insert(
        FieldId::from("release_date"),
        field("release_date", FieldType::Date, false),
    );
    document
        .entities
        .get_mut("iron_sword")
        .unwrap()
        .fields
        .insert(
            FieldId::from("release_date"),
            Value::Date(value.parse::<Date>().unwrap()),
        );
    document
}

fn with_marker_schema(mut document: Document) -> Document {
    document.schemas.insert(
        SchemaId::from("marker"),
        Schema {
            headerless: false,
            field_order: None,
            id: SchemaId::from("marker"),
            key: SchemaKey::from("marker"),
            display_name: None,
            fields: BTreeMap::new(),
        },
    );
    document
}

fn marker_entity(id: &str) -> Entity {
    Entity {
        rank: None,
        id: EntityId::from(id),
        key: id.into(),
        schema: SchemaId::from("marker"),
        fields: BTreeMap::new(),
    }
}

#[test]
fn independent_fields_on_the_same_entity_merge() {
    let base = balance_document(36.0, 0.9);
    let ours = balance_document(45.0, 0.9);
    let theirs = balance_document(36.0, 0.8);

    let MergeOutcome::Merged(merged) = merge(&base, &ours, &theirs) else {
        panic!("independent edits should merge");
    };
    assert_eq!(merged.entities["iron_sword"].fields["damage"], number(45.0));
    assert_eq!(
        merged.entities["iron_sword"].fields["attack_interval"],
        number(0.8)
    );
    assert_eq!(
        calculate(&merged)
            .unwrap()
            .value(&FieldRef::new("iron_sword", "dps")),
        Some(expected(56.25))
    );
}

#[test]
fn key_rename_and_value_edit_merge_by_stable_identity() {
    let base = balance_document(36.0, 0.9);
    let mut ours = base.clone();
    ours.entities.get_mut("iron_sword").unwrap().key = "moonblade".into();
    let mut theirs = base.clone();
    theirs
        .entities
        .get_mut("iron_sword")
        .unwrap()
        .fields
        .insert(FieldId::from("damage"), number(45.0));

    let MergeOutcome::Merged(merged) = merge(&base, &ours, &theirs) else {
        panic!("a key rename and independent value edit should merge")
    };

    let entity = &merged.entities["iron_sword"];
    assert_eq!(entity.id, EntityId::from("iron_sword"));
    assert_eq!(entity.key.as_str(), "moonblade");
    assert_eq!(entity.fields["damage"], number(45.0));
    assert_eq!(
        entity.fields["dps"], base.entities["iron_sword"].fields["dps"],
        "bound formula identity must not be rewritten during a key merge"
    );
}

#[test]
fn divergent_key_renames_conflict_on_the_same_stable_object() {
    let base = balance_document(36.0, 0.9);
    let mut ours = base.clone();
    ours.entities.get_mut("iron_sword").unwrap().key = "moonblade".into();
    let mut theirs = base.clone();
    theirs.entities.get_mut("iron_sword").unwrap().key = "sunblade".into();

    let MergeOutcome::Conflicted(conflicts) = merge(&base, &ours, &theirs) else {
        panic!("divergent key renames should conflict")
    };

    assert_eq!(conflicts.len(), 1);
    assert_eq!(
        conflicts[0].target(),
        &ConflictTarget::Entity("iron_sword".into())
    );
    assert_eq!(conflicts[0].facet(), ConflictFacet::Key);
    assert_eq!(conflicts[0].kind(), ConflictKind::ConcurrentChange);
    assert_eq!(
        conflicts[0].base(),
        &ConflictFact::Present(MergeValue::EntityKey("iron_sword".into()))
    );
    assert_eq!(
        conflicts[0].left(),
        &ConflictFact::Present(MergeValue::EntityKey("moonblade".into()))
    );
    assert_eq!(
        conflicts[0].right(),
        &ConflictFact::Present(MergeValue::EntityKey("sunblade".into()))
    );
}

#[test]
fn identical_two_sided_change_is_not_a_conflict() {
    let base = balance_document(36.0, 0.9);
    let ours = balance_document(45.0, 0.9);
    let theirs = ours.clone();

    assert!(matches!(
        merge(&base, &ours, &theirs),
        MergeOutcome::Merged(_)
    ));
}

#[test]
fn divergent_date_edits_are_typed_stored_value_conflicts() {
    let base = with_release_date(balance_document(36.0, 0.9), "2024-01-01");
    let ours = with_release_date(base.clone(), "2024-02-29");
    let theirs = with_release_date(base.clone(), "2025-01-01");

    let MergeOutcome::Conflicted(conflicts) = merge(&base, &ours, &theirs) else {
        panic!("divergent date edits should conflict")
    };

    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].facet(), ConflictFacet::StoredValue);
    assert_eq!(
        conflicts[0].target(),
        &ConflictTarget::StoredEntityField {
            entity: "iron_sword".into(),
            schema: "weapon".into(),
            field: "release_date".into(),
        }
    );
    assert_eq!(
        conflicts[0].base(),
        &ConflictFact::Present(MergeValue::FieldValue(Value::Date(
            "2024-01-01".parse().unwrap(),
        )))
    );
    assert_eq!(
        conflicts[0].left(),
        &ConflictFact::Present(MergeValue::FieldValue(Value::Date(
            "2024-02-29".parse().unwrap(),
        )))
    );
    assert_eq!(
        conflicts[0].right(),
        &ConflictFact::Present(MergeValue::FieldValue(Value::Date(
            "2025-01-01".parse().unwrap(),
        )))
    );
}

#[test]
fn one_sided_schema_addition_merges() {
    let base = balance_document(36.0, 0.9);
    let mut ours = base.clone();
    ours.schemas.insert(
        SchemaId::from("armor"),
        Schema {
            headerless: false,
            field_order: None,
            id: SchemaId::from("armor"),
            key: SchemaKey::from("armor"),
            display_name: None,
            fields: BTreeMap::new(),
        },
    );

    let MergeOutcome::Merged(merged) = merge(&base, &ours, &base) else {
        panic!("a one-sided schema addition should merge");
    };

    assert_eq!(merged.schemas["armor"].id, SchemaId::from("armor"));
}

#[test]
fn identical_two_sided_schema_addition_merges() {
    let base = balance_document(36.0, 0.9);
    let mut changed = base.clone();
    changed.schemas.insert(
        SchemaId::from("armor"),
        Schema {
            headerless: false,
            field_order: None,
            id: SchemaId::from("armor"),
            key: SchemaKey::from("armor"),
            display_name: None,
            fields: BTreeMap::new(),
        },
    );

    let MergeOutcome::Merged(merged) = merge(&base, &changed, &changed) else {
        panic!("an identical two-sided schema addition should merge");
    };

    assert_eq!(merged.schemas["armor"].id, SchemaId::from("armor"));
}

#[test]
fn independent_schema_additions_merge() {
    let base = balance_document(36.0, 0.9);
    let mut ours = base.clone();
    ours.schemas.insert(
        SchemaId::from("armor"),
        Schema {
            headerless: false,
            field_order: None,
            id: SchemaId::from("armor"),
            key: SchemaKey::from("armor"),
            display_name: None,
            fields: BTreeMap::new(),
        },
    );
    let mut theirs = base.clone();
    theirs.schemas.insert(
        SchemaId::from("potion"),
        Schema {
            headerless: false,
            field_order: None,
            id: SchemaId::from("potion"),
            key: SchemaKey::from("potion"),
            display_name: None,
            fields: BTreeMap::new(),
        },
    );

    let MergeOutcome::Merged(merged) = merge(&base, &ours, &theirs) else {
        panic!("independent schema additions should merge");
    };

    assert!(merged.schemas.contains_key("armor"));
    assert!(merged.schemas.contains_key("potion"));
}

#[test]
fn schema_deletion_merges_when_the_other_side_is_unchanged() {
    let base = with_marker_schema(balance_document(36.0, 0.9));
    let mut ours = base.clone();
    ours.schemas.remove("marker");

    let MergeOutcome::Merged(merged) = merge(&base, &ours, &base) else {
        panic!("a one-sided unused-schema deletion should merge");
    };

    assert!(!merged.schemas.contains_key("marker"));
}

#[test]
fn one_sided_schema_field_addition_merges() {
    let base = balance_document(36.0, 0.9);
    let mut ours = base.clone();
    ours.schemas
        .get_mut("weapon")
        .unwrap()
        .fields
        .insert(FieldId::from("weight"), optional_number_field("weight"));

    let MergeOutcome::Merged(merged) = merge(&base, &ours, &base) else {
        panic!("a one-sided schema field addition should merge");
    };

    assert_eq!(
        merged.schemas["weapon"].fields["weight"],
        optional_number_field("weight")
    );
}

#[test]
fn identical_two_sided_schema_field_addition_merges() {
    let base = balance_document(36.0, 0.9);
    let mut changed = base.clone();
    changed
        .schemas
        .get_mut("weapon")
        .unwrap()
        .fields
        .insert(FieldId::from("weight"), optional_number_field("weight"));

    let MergeOutcome::Merged(merged) = merge(&base, &changed, &changed) else {
        panic!("an identical two-sided schema field addition should merge");
    };

    assert_eq!(
        merged.schemas["weapon"].fields["weight"],
        optional_number_field("weight")
    );
}

#[test]
fn independent_schema_field_additions_merge() {
    let base = balance_document(36.0, 0.9);
    let mut ours = base.clone();
    ours.schemas
        .get_mut("weapon")
        .unwrap()
        .fields
        .insert(FieldId::from("bonus"), optional_number_field("bonus"));
    let mut theirs = base.clone();
    theirs
        .schemas
        .get_mut("weapon")
        .unwrap()
        .fields
        .insert(FieldId::from("weight"), optional_number_field("weight"));

    let MergeOutcome::Merged(merged) = merge(&base, &ours, &theirs) else {
        panic!("independent schema field additions should merge");
    };

    assert_eq!(
        merged.schemas["weapon"].fields["bonus"],
        optional_number_field("bonus")
    );
    assert_eq!(
        merged.schemas["weapon"].fields["weight"],
        optional_number_field("weight")
    );
}

#[test]
fn independent_existing_schema_field_definition_changes_merge() {
    let base = balance_document(36.0, 0.9);
    let mut ours = base.clone();
    ours.schemas
        .get_mut("weapon")
        .unwrap()
        .fields
        .insert(FieldId::from("damage"), optional_number_field("damage"));
    let mut theirs = base.clone();
    theirs.schemas.get_mut("weapon").unwrap().fields.insert(
        FieldId::from("attack_interval"),
        optional_number_field("attack_interval"),
    );

    let MergeOutcome::Merged(merged) = merge(&base, &ours, &theirs) else {
        panic!("independent schema field definition changes should merge");
    };

    assert!(!merged.schemas["weapon"].fields["damage"].required);
    assert!(!merged.schemas["weapon"].fields["attack_interval"].required);
}

#[test]
fn schema_field_deletion_merges_when_the_other_side_is_unchanged() {
    let mut base = balance_document(36.0, 0.9);
    base.schemas
        .get_mut("weapon")
        .unwrap()
        .fields
        .insert(FieldId::from("weight"), optional_number_field("weight"));
    let mut ours = base.clone();
    ours.schemas
        .get_mut("weapon")
        .unwrap()
        .fields
        .remove("weight");

    let MergeOutcome::Merged(merged) = merge(&base, &ours, &base) else {
        panic!("a one-sided unused schema field deletion should merge");
    };

    assert!(!merged.schemas["weapon"].fields.contains_key("weight"));
}

#[test]
fn one_sided_entity_addition_merges() {
    let base = with_marker_schema(balance_document(36.0, 0.9));
    let mut ours = base.clone();
    ours.entities
        .insert(EntityId::from("rare"), marker_entity("rare"));

    let MergeOutcome::Merged(merged) = merge(&base, &ours, &base) else {
        panic!("a one-sided entity addition should merge");
    };

    assert_eq!(merged.entities["rare"], marker_entity("rare"));
}

#[test]
fn identical_two_sided_entity_addition_merges() {
    let base = with_marker_schema(balance_document(36.0, 0.9));
    let mut changed = base.clone();
    changed
        .entities
        .insert(EntityId::from("rare"), marker_entity("rare"));

    let MergeOutcome::Merged(merged) = merge(&base, &changed, &changed) else {
        panic!("an identical two-sided entity addition should merge");
    };

    assert_eq!(merged.entities["rare"], marker_entity("rare"));
}

#[test]
fn independent_entity_additions_merge() {
    let base = with_marker_schema(balance_document(36.0, 0.9));
    let mut ours = base.clone();
    ours.entities
        .insert(EntityId::from("rare"), marker_entity("rare"));
    let mut theirs = base.clone();
    theirs
        .entities
        .insert(EntityId::from("legendary"), marker_entity("legendary"));

    let MergeOutcome::Merged(merged) = merge(&base, &ours, &theirs) else {
        panic!("independent entity additions should merge");
    };

    assert_eq!(merged.entities["rare"], marker_entity("rare"));
    assert_eq!(merged.entities["legendary"], marker_entity("legendary"));
}

#[test]
fn entity_deletion_merges_when_the_other_side_is_unchanged() {
    let base = balance_document(36.0, 0.9);
    let mut ours = base.clone();
    ours.entities.remove("iron_sword");

    let MergeOutcome::Merged(merged) = merge(&base, &ours, &base) else {
        panic!("a one-sided entity deletion should merge");
    };

    assert!(!merged.entities.contains_key("iron_sword"));
}

#[test]
fn one_sided_entity_field_addition_merges() {
    let mut base = balance_document(36.0, 0.9);
    base.schemas
        .get_mut("weapon")
        .unwrap()
        .fields
        .insert(FieldId::from("bonus"), optional_number_field("bonus"));
    let mut ours = base.clone();
    ours.entities
        .get_mut("iron_sword")
        .unwrap()
        .fields
        .insert(FieldId::from("bonus"), number(4.0));

    let MergeOutcome::Merged(merged) = merge(&base, &ours, &base) else {
        panic!("a one-sided entity field addition should merge");
    };

    assert_eq!(merged.entities["iron_sword"].fields["bonus"], number(4.0));
}

#[test]
fn identical_two_sided_entity_field_addition_merges() {
    let mut base = balance_document(36.0, 0.9);
    base.schemas
        .get_mut("weapon")
        .unwrap()
        .fields
        .insert(FieldId::from("bonus"), optional_number_field("bonus"));
    let mut changed = base.clone();
    changed
        .entities
        .get_mut("iron_sword")
        .unwrap()
        .fields
        .insert(FieldId::from("bonus"), number(4.0));

    let MergeOutcome::Merged(merged) = merge(&base, &changed, &changed) else {
        panic!("an identical two-sided entity field addition should merge");
    };

    assert_eq!(merged.entities["iron_sword"].fields["bonus"], number(4.0));
}

#[test]
fn independent_entity_field_additions_merge() {
    let mut base = balance_document(36.0, 0.9);
    base.schemas.get_mut("weapon").unwrap().fields.extend([
        (FieldId::from("bonus"), optional_number_field("bonus")),
        (FieldId::from("weight"), optional_number_field("weight")),
    ]);
    let mut ours = base.clone();
    ours.entities
        .get_mut("iron_sword")
        .unwrap()
        .fields
        .insert(FieldId::from("bonus"), number(4.0));
    let mut theirs = base.clone();
    theirs
        .entities
        .get_mut("iron_sword")
        .unwrap()
        .fields
        .insert(FieldId::from("weight"), number(8.0));

    let MergeOutcome::Merged(merged) = merge(&base, &ours, &theirs) else {
        panic!("independent entity field additions should merge");
    };

    assert_eq!(merged.entities["iron_sword"].fields["bonus"], number(4.0));
    assert_eq!(merged.entities["iron_sword"].fields["weight"], number(8.0));
}

#[test]
fn entity_field_deletion_merges_when_the_other_side_is_unchanged() {
    let base = with_bonus(balance_document(36.0, 0.9));
    let mut ours = base.clone();
    ours.entities
        .get_mut("iron_sword")
        .unwrap()
        .fields
        .remove("bonus");

    let MergeOutcome::Merged(merged) = merge(&base, &ours, &base) else {
        panic!("a one-sided entity field deletion should merge");
    };

    assert!(!merged.entities["iron_sword"].fields.contains_key("bonus"));
}

#[test]
fn entity_schema_membership_change_merges_when_the_other_side_is_unchanged() {
    let mut base = balance_document(36.0, 0.9);
    let mut alternate = base.schemas["weapon"].clone();
    alternate.id = SchemaId::from("alternate_weapon");
    alternate.key = SchemaKey::from("alternate_weapon");
    base.schemas
        .insert(SchemaId::from("alternate_weapon"), alternate);
    let mut ours = base.clone();
    ours.entities.get_mut("iron_sword").unwrap().schema = SchemaId::from("alternate_weapon");

    let MergeOutcome::Merged(merged) = merge(&base, &ours, &base) else {
        panic!("a one-sided entity schema-membership change should merge");
    };

    assert_eq!(
        merged.entities["iron_sword"].schema,
        SchemaId::from("alternate_weapon")
    );
}

#[test]
fn schema_change_preserves_unmaterialized_old_schema_field_evidence() {
    let mut base = balance_document(36.0, 0.9);
    base.schemas
        .get_mut("weapon")
        .unwrap()
        .fields
        .insert(FieldId::from("bonus"), optional_number_field("bonus"));
    let mut alternate = base.schemas["weapon"].clone();
    alternate.id = SchemaId::from("alternate_weapon");
    alternate.key = SchemaKey::from("alternate_weapon");
    base.schemas
        .insert(SchemaId::from("alternate_weapon"), alternate);

    let mut ours = base.clone();
    ours.entities.get_mut("iron_sword").unwrap().schema = SchemaId::from("alternate_weapon");
    let mut theirs = base.clone();
    theirs
        .entities
        .get_mut("iron_sword")
        .unwrap()
        .fields
        .insert(FieldId::from("bonus"), number(4.0));

    let MergeOutcome::Merged(candidate) = merge(&base, &ours, &theirs) else {
        panic!("qualified one-sided field addition should structurally reconcile");
    };

    assert!(
        !candidate.entities["iron_sword"]
            .fields
            .contains_key("bonus")
    );
    let [fact] = candidate.unmaterialized_fields() else {
        panic!("the selected old-schema field fact must be retained for finalization")
    };
    assert_eq!(fact.entity(), &EntityId::from("iron_sword"));
    assert_eq!(fact.source_schema(), &SchemaId::from("weapon"));
    assert_eq!(fact.selected_schema(), &SchemaId::from("alternate_weapon"));
    assert_eq!(fact.field(), &FieldId::from("bonus"));
    assert_eq!(fact.value(), &number(4.0));
}

#[test]
fn same_field_divergence_returns_the_typed_conflict_payload() {
    let base = balance_document(36.0, 0.9);
    let ours = balance_document(45.0, 0.9);
    let theirs = balance_document(50.0, 0.9);

    let MergeOutcome::Conflicted(conflicts) = merge(&base, &ours, &theirs) else {
        panic!("different edits to the same field should conflict");
    };

    assert_eq!(conflicts.len(), 1);
    assert_eq!(
        conflicts[0].target(),
        &ConflictTarget::StoredEntityField {
            entity: "iron_sword".into(),
            schema: "weapon".into(),
            field: "damage".into(),
        }
    );
    assert_eq!(conflicts[0].facet(), ConflictFacet::StoredValue);
    assert_eq!(conflicts[0].kind(), ConflictKind::ConcurrentChange);
    assert_eq!(
        conflicts[0].base(),
        &ConflictFact::Present(MergeValue::FieldValue(number(36.0)))
    );
    assert_eq!(
        conflicts[0].left(),
        &ConflictFact::Present(MergeValue::FieldValue(number(45.0)))
    );
    assert_eq!(
        conflicts[0].right(),
        &ConflictFact::Present(MergeValue::FieldValue(number(50.0)))
    );
}

#[test]
fn delete_versus_modify_returns_the_optional_entry_conflict_payload() {
    let base = with_bonus(balance_document(36.0, 0.9));
    let mut ours = base.clone();
    ours.entities
        .get_mut("iron_sword")
        .unwrap()
        .fields
        .remove("bonus");
    let mut theirs = base.clone();
    theirs
        .entities
        .get_mut("iron_sword")
        .unwrap()
        .fields
        .insert(FieldId::from("bonus"), number(8.0));

    let MergeOutcome::Conflicted(conflicts) = merge(&base, &ours, &theirs) else {
        panic!("a deletion and an edit to the same field should conflict");
    };

    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].kind(), ConflictKind::DeleteModify);
    assert_eq!(
        conflicts[0].base(),
        &ConflictFact::Present(MergeValue::FieldValue(number(4.0)))
    );
    assert_eq!(conflicts[0].left(), &ConflictFact::Absent);
    assert_eq!(
        conflicts[0].right(),
        &ConflictFact::Present(MergeValue::FieldValue(number(8.0)))
    );
}

#[test]
fn different_concurrent_field_additions_return_the_typed_conflict_payload() {
    let base = balance_document(36.0, 0.9);
    let mut ours = base.clone();
    ours.schemas
        .get_mut("weapon")
        .unwrap()
        .fields
        .insert(FieldId::from("weight"), optional_number_field("weight"));
    let mut theirs = base.clone();
    theirs
        .schemas
        .get_mut("weapon")
        .unwrap()
        .fields
        .insert(FieldId::from("weight"), text_field("weight"));

    let MergeOutcome::Conflicted(conflicts) = merge(&base, &ours, &theirs) else {
        panic!("different concurrent additions should conflict");
    };

    assert_eq!(conflicts.len(), 1);
    assert_eq!(
        conflicts[0].target(),
        &ConflictTarget::SchemaField {
            schema: "weapon".into(),
            field: "weight".into(),
        }
    );
    assert_eq!(conflicts[0].facet(), ConflictFacet::Subject);
    assert_eq!(conflicts[0].kind(), ConflictKind::ConcurrentAddition);
    assert_eq!(conflicts[0].base(), &ConflictFact::Absent);
    assert_eq!(
        conflicts[0].left(),
        &ConflictFact::Present(MergeValue::SchemaFieldSubject(SchemaFieldSubject::from(
            &optional_number_field("weight")
        )))
    );
    assert_eq!(
        conflicts[0].right(),
        &ConflictFact::Present(MergeValue::SchemaFieldSubject(SchemaFieldSubject::from(
            &text_field("weight")
        )))
    );
}

#[test]
fn conflicts_are_returned_in_semantic_target_order() {
    let base = balance_document(36.0, 0.9);
    let ours = balance_document(45.0, 0.8);
    let theirs = balance_document(50.0, 0.7);

    let MergeOutcome::Conflicted(conflicts) = merge(&base, &ours, &theirs) else {
        panic!("two divergent fields should conflict");
    };

    assert_eq!(
        conflicts
            .iter()
            .map(MergeConflictObservation::from)
            .collect::<Vec<_>>(),
        [
            MergeConflictObservation("attack_interval"),
            MergeConflictObservation("damage"),
        ]
    );
}

#[derive(Debug, Eq, PartialEq)]
struct MergeConflictObservation<'a>(&'a str);

impl<'a> From<&'a tachiko_merge_engine::MergeConflict> for MergeConflictObservation<'a> {
    fn from(conflict: &'a tachiko_merge_engine::MergeConflict) -> Self {
        let ConflictTarget::StoredEntityField { field, .. } = conflict.target() else {
            panic!("expected stored field target")
        };
        Self(field.as_str())
    }
}

#[test]
fn v2_reports_a_positional_formula_change_against_row_order_changes() {
    use tachiko_merge_engine::{MergeOutcomeV2, merge_v2};
    use tachiko_semantic_core::{ColumnRef, RangeAggregateFunction, RowRank};

    let base = balance_document(8.0, 2.0);
    let mut reordered = base.clone();
    let rank = RowRank::new("A").unwrap();
    reordered.entities.get_mut("iron_sword").unwrap().rank = Some(rank.clone());
    let mut edited = base.clone();
    edited
        .entities
        .get_mut("iron_sword")
        .unwrap()
        .fields
        .insert(
            "dps".into(),
            Value::Formula(Expression::RangeAggregate {
                function: RangeAggregateFunction::Sum,
                column: ColumnRef::new("weapon", "damage"),
                first_row: 1,
                last_row: 2,
            }),
        );
    for (left, right) in [(&reordered, &edited), (&edited, &reordered)] {
        let MergeOutcomeV2::Conflicted(conflicts) = merge_v2(&base, left, right) else {
            panic!("a row-order change must conflict with a concurrent positional range");
        };
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].kind(), ConflictKind::PositionalOrderChange);
    }

    edited.entities.get_mut("iron_sword").unwrap().rank = Some(rank);
    assert!(matches!(
        merge_v2(&base, &reordered, &edited),
        MergeOutcomeV2::Merged(candidate) if *candidate == edited
    ));
}

#[test]
fn v2_conflicts_when_a_finite_range_aggregate_edit_adds_a_duplicate() {
    use tachiko_semantic_core::{ColumnRef, RangeAggregateFunction, RowRank};

    let sum = Expression::RangeAggregate {
        function: RangeAggregateFunction::Sum,
        column: ColumnRef::new("weapon", "damage"),
        first_row: 1,
        last_row: 2,
    };
    let mut base = ranked_lookup_document();
    write_lookup_test_formula(&mut base, sum.clone());

    let mut reordered = base.clone();
    reordered.entities.get_mut("spear").unwrap().rank = Some(RowRank::new("1").unwrap());
    let mut edited = base.clone();
    write_lookup_test_formula(
        &mut edited,
        Expression::Add {
            left: Box::new(sum.clone()),
            right: Box::new(sum),
        },
    );
    let target = FieldRef::new("iron_sword", "dps");
    assert_eq!(
        calculate(&edited).unwrap().value(&target),
        Some(expected(406.0))
    );

    let conflicts = match merge_v2(&base, &reordered, &edited) {
        MergeOutcomeV2::Conflicted(conflicts) => conflicts,
        MergeOutcomeV2::Merged(candidate) => panic!(
            "expected a positional conflict, but the merged formula evaluates to {:?}",
            calculate(&candidate).unwrap().value(&target)
        ),
        _ => panic!("expected a positional conflict"),
    };
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].kind(), ConflictKind::PositionalOrderChange);
}

#[test]
fn v2_conflicts_when_schema_and_rank_changes_combine_inside_a_lookup_span() {
    use tachiko_semantic_core::{ColumnRef, RowRank};

    let mut base = ranked_lookup_document();
    let mut reserve = base.schemas["weapon"].clone();
    reserve.id = "reserve".into();
    reserve.key = "reserve".into();
    base.schemas.insert(reserve.id.clone(), reserve);
    let bow = base.entities.get_mut("bow").unwrap();
    bow.schema = "reserve".into();
    bow.fields.insert("damage".into(), number(101.0));
    let lookup = |key| Expression::Lookup {
        key: Box::new(Expression::Number(expected(key))),
        key_column: ColumnRef::new("weapon", "damage"),
        result_column: ColumnRef::new("weapon", "attack_interval"),
        if_missing: None,
        rows: Some((1, 3)),
    };
    write_lookup_test_formula(&mut base, lookup(102.0));

    let mut edited = base.clone();
    edited.entities.get_mut("bow").unwrap().schema = "weapon".into();
    write_lookup_test_formula(&mut edited, lookup(101.0));
    let mut reordered = base.clone();
    reordered.entities.get_mut("bow").unwrap().rank = Some(RowRank::new("1").unwrap());

    let target = FieldRef::new("iron_sword", "dps");
    assert_eq!(
        calculate(&edited).unwrap().value(&target),
        Some(expected(10.0))
    );
    let conflicts = match merge_v2(&base, &edited, &reordered) {
        MergeOutcomeV2::Conflicted(conflicts) => conflicts,
        MergeOutcomeV2::Merged(merged) => panic!(
            "expected a positional conflict, but the merged lookup evaluates to {:?}",
            calculate(&merged).unwrap().value(&target)
        ),
        outcome => panic!("expected a positional conflict: {outcome:?}"),
    };
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].kind(), ConflictKind::PositionalOrderChange);
}

#[test]
fn v2_conflicts_on_finite_lookup_row_order_changes() {
    use tachiko_merge_engine::{ConflictFacetV2, ConflictFactV2, MergeValueV2};
    use tachiko_semantic_core::{ColumnRef, RowRank};

    let mut base = balance_document(8.0, 2.0);
    let sword = base.entities.get_mut("iron_sword").unwrap();
    sword.rank = Some(RowRank::new("A").unwrap());
    let sword = sword.clone();
    let row = |id: &str, rank: &str| Entity {
        id: id.into(),
        key: id.into(),
        rank: Some(RowRank::new(rank).unwrap()),
        ..sword.clone()
    };
    base.entities.insert("axe".into(), row("axe", "C"));
    base.entities.insert("spear".into(), row("spear", "E"));
    let mut inserted = base.clone();
    inserted.entities.insert("bow".into(), row("bow", "B"));
    let mut deleted = base.clone();
    deleted.entities.remove("axe");
    let mut reranked = base.clone();
    reranked.entities.get_mut("axe").unwrap().rank = Some(RowRank::new("F").unwrap());

    let write_lookup = |document: &mut Document, key, rows| {
        let value = Value::Formula(Expression::Lookup {
            key: Box::new(Expression::Number(Number::new(key).unwrap())),
            key_column: ColumnRef::new("weapon", "damage"),
            result_column: ColumnRef::new("weapon", "attack_interval"),
            if_missing: None,
            rows,
        });
        document
            .entities
            .get_mut("iron_sword")
            .unwrap()
            .fields
            .insert("dps".into(), value.clone());
        value
    };

    for (case, mut order) in [
        ("insert", inserted),
        ("delete", deleted),
        ("re-rank", reranked),
    ] {
        let mut base = base.clone();
        if case == "re-rank" {
            write_lookup(&mut base, 4.0, Some((1, 2)));
            write_lookup(&mut order, 4.0, Some((1, 2)));
        }
        let mut edited = base.clone();
        write_lookup(&mut edited, 8.0, None);
        let mut expected = order.clone();
        write_lookup(&mut expected, 8.0, None);
        assert!(
            matches!(
                merge_v2(&base, &order, &edited),
                MergeOutcomeV2::Merged(candidate) if *candidate == expected
            ),
            "whole-column lookup during {case}"
        );

        let finite = write_lookup(&mut edited, 8.0, Some((1, 2)));
        let MergeOutcomeV2::Conflicted(conflicts) = merge_v2(&base, &order, &edited) else {
            panic!("finite lookup must conflict with row {case}");
        };
        assert_eq!(conflicts.len(), 1);
        let conflict = &conflicts[0];
        assert_eq!(conflict.kind(), ConflictKind::PositionalOrderChange);
        assert_eq!(conflict.facet(), ConflictFacetV2::StoredValue);
        assert_eq!(
            conflict.target(),
            &ConflictTarget::StoredEntityField {
                entity: "iron_sword".into(),
                schema: "weapon".into(),
                field: "dps".into(),
            }
        );
        assert_eq!(conflict.left(), conflict.base());
        assert_eq!(
            conflict.right(),
            &ConflictFactV2::Present(MergeValueV2::FieldValue(finite))
        );
    }
}

#[test]
fn v2_conflicts_when_a_finite_lookup_edit_adds_a_duplicate() {
    use tachiko_semantic_core::{ColumnRef, RowRank};

    let mut base = balance_document(101.0, 10.0);
    let first = base.entities.get_mut("iron_sword").unwrap();
    first.rank = Some(RowRank::new("A").unwrap());
    let mut rows = Vec::new();
    for (id, rank, key, rate) in [("axe", "B", 102.0, 4.0), ("spear", "C", 101.0, 20.0)] {
        let mut row = first.clone();
        row.id = id.into();
        row.key = id.into();
        row.rank = Some(RowRank::new(rank).unwrap());
        row.fields.insert("damage".into(), number(key));
        row.fields.insert("attack_interval".into(), number(rate));
        rows.push((row.id.clone(), row));
    }
    base.entities.extend(rows);

    let term = |factor, key| {
        Box::new(Expression::Multiply {
            left: Box::new(Expression::Number(expected(factor))),
            right: Box::new(Expression::Lookup {
                key: Box::new(Expression::Number(expected(key))),
                key_column: ColumnRef::new("weapon", "damage"),
                result_column: ColumnRef::new("weapon", "attack_interval"),
                if_missing: None,
                rows: Some((1, 2)),
            }),
        })
    };
    let write_formula = |document: &mut Document, second_key| {
        document
            .entities
            .get_mut("iron_sword")
            .unwrap()
            .fields
            .insert(
                "dps".into(),
                Value::Formula(Expression::Add {
                    left: term(2.0, 101.0),
                    right: term(3.0, second_key),
                }),
            );
    };
    write_formula(&mut base, 102.0);

    let mut reordered = base.clone();
    reordered.entities.get_mut("iron_sword").unwrap().rank = Some(RowRank::new("D").unwrap());
    let mut edited = base.clone();
    write_formula(&mut edited, 101.0);
    let target = FieldRef::new("iron_sword", "dps");
    assert_eq!(
        calculate(&edited).unwrap().value(&target),
        Some(expected(50.0))
    );

    let conflicts = match merge_v2(&base, &reordered, &edited) {
        MergeOutcomeV2::Conflicted(conflicts) => conflicts,
        MergeOutcomeV2::Merged(candidate) => panic!(
            "expected a positional conflict, but the merged formula evaluates to {:?}",
            calculate(&candidate).unwrap().value(&target)
        ),
        _ => panic!("expected a positional conflict"),
    };
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].kind(), ConflictKind::PositionalOrderChange);
}

#[test]
fn v2_conflicts_on_finite_lookup_edits_against_reordered_span() {
    use tachiko_semantic_core::{ColumnRef, RowRank};

    let mut base = balance_document(101.0, 10.0);
    let first = base.entities.get_mut("iron_sword").unwrap();
    first.rank = Some(RowRank::new("A").unwrap());
    let mut rows = Vec::new();
    for (id, rank, key, rate) in [("axe", "B", 102.0, 4.0), ("spear", "C", 101.0, 20.0)] {
        let mut row = first.clone();
        row.id = id.into();
        row.key = id.into();
        row.rank = Some(RowRank::new(rank).unwrap());
        row.fields.insert("damage".into(), number(key));
        row.fields.insert("attack_interval".into(), number(rate));
        rows.push((row.id.clone(), row));
    }
    base.entities.extend(rows);

    let term = |factor, key| {
        Box::new(Expression::Multiply {
            left: Box::new(Expression::Number(expected(factor))),
            right: Box::new(Expression::Lookup {
                key: Box::new(Expression::Number(expected(key))),
                key_column: ColumnRef::new("weapon", "damage"),
                result_column: ColumnRef::new("weapon", "attack_interval"),
                if_missing: None,
                rows: Some((1, 2)),
            }),
        })
    };
    let write_formula = |document: &mut Document, factor, left_key, right_key| {
        document
            .entities
            .get_mut("iron_sword")
            .unwrap()
            .fields
            .insert(
                "dps".into(),
                Value::Formula(Expression::Add {
                    left: term(factor, left_key),
                    right: term(3.0, right_key),
                }),
            );
    };
    write_formula(&mut base, 2.0, 101.0, 102.0);
    let mut reordered = base.clone();
    reordered.entities.get_mut("iron_sword").unwrap().rank = Some(RowRank::new("D").unwrap());
    let target = FieldRef::new("iron_sword", "dps");

    // Lookup identity is not tracked across edits: even a coefficient-only edit conflicts
    // with a reorder inside the lookup span (#1347 lead decision).
    let mut edited = base.clone();
    write_formula(&mut edited, 4.0, 101.0, 102.0);
    let MergeOutcomeV2::Conflicted(conflicts) = merge_v2(&base, &reordered, &edited) else {
        panic!("an edit to a formula reading a reordered finite span must conflict");
    };
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].kind(), ConflictKind::PositionalOrderChange);

    write_formula(&mut edited, 2.0, 102.0, 101.0);
    assert_eq!(
        calculate(&edited).unwrap().value(&target),
        Some(expected(38.0))
    );
    let conflicts = match merge_v2(&base, &reordered, &edited) {
        MergeOutcomeV2::Conflicted(conflicts) => conflicts,
        MergeOutcomeV2::Merged(merged) => panic!(
            "expected a positional conflict, but the merged formula evaluates to {:?}",
            calculate(&merged).unwrap().value(&target)
        ),
        _ => panic!("expected a positional conflict"),
    };
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].kind(), ConflictKind::PositionalOrderChange);
}

fn ranked_lookup_document() -> Document {
    use tachiko_semantic_core::RowRank;

    let mut document = balance_document(101.0, 10.0);
    let first = document.entities.get_mut("iron_sword").unwrap();
    first.rank = Some(RowRank::new("A").unwrap());
    let mut rows = Vec::new();
    for (id, rank, key, rate) in [
        ("axe", "B", 102.0, 4.0),
        ("spear", "C", 101.0, 20.0),
        ("bow", "D", 103.0, 8.0),
    ] {
        let mut row = first.clone();
        row.id = id.into();
        row.key = id.into();
        row.rank = Some(RowRank::new(rank).unwrap());
        row.fields.insert("damage".into(), number(key));
        row.fields.insert("attack_interval".into(), number(rate));
        rows.push((row.id.clone(), row));
    }
    document.entities.extend(rows);
    document
}

fn finite_rate_lookup(key: f64) -> Expression {
    use tachiko_semantic_core::ColumnRef;

    Expression::Lookup {
        key: Box::new(Expression::Number(expected(key))),
        key_column: ColumnRef::new("weapon", "damage"),
        result_column: ColumnRef::new("weapon", "attack_interval"),
        if_missing: None,
        rows: Some((1, 2)),
    }
}

fn write_lookup_test_formula(document: &mut Document, formula: Expression) {
    document
        .entities
        .get_mut("iron_sword")
        .unwrap()
        .fields
        .insert("dps".into(), Value::Formula(formula));
}

#[test]
fn v2_merges_lookup_after_removing_arithmetic_wrapper() {
    use tachiko_semantic_core::RowRank;

    let mut base = ranked_lookup_document();
    write_lookup_test_formula(
        &mut base,
        Expression::Multiply {
            left: Box::new(Expression::Number(expected(2.0))),
            right: Box::new(finite_rate_lookup(101.0)),
        },
    );

    let mut reordered = base.clone();
    reordered.entities.get_mut("spear").unwrap().rank = Some(RowRank::new("D").unwrap());
    reordered.entities.get_mut("bow").unwrap().rank = Some(RowRank::new("C").unwrap());
    let mut edited = base.clone();
    write_lookup_test_formula(&mut edited, finite_rate_lookup(101.0));

    let outcome = merge_v2(&base, &reordered, &edited);
    let MergeOutcomeV2::Merged(merged) = outcome else {
        panic!("removing the coefficient must merge with the row swap: {outcome:?}");
    };
    assert_eq!(
        calculate(&merged)
            .unwrap()
            .value(&FieldRef::new("iron_sword", "dps")),
        Some(expected(10.0))
    );
}

#[test]
fn v2_conflicts_when_finite_lookups_shift_between_countifs_columns() {
    use tachiko_semantic_core::{
        ColumnCriterion, ColumnRef, ComparisonOperator, ConditionalAggregate, RowRank,
    };

    let mut base = ranked_lookup_document();
    let schema = base.schemas.get_mut("weapon").unwrap();
    for column in ["a", "b", "c"] {
        schema
            .fields
            .insert(column.into(), optional_number_field(column));
    }
    let matching_row = base.entities.get_mut("axe").unwrap();
    matching_row.fields.insert("b".into(), number(10.0));
    matching_row.fields.insert("c".into(), number(4.0));

    let countifs = |keys: [Option<f64>; 3]| Expression::ColumnConditional {
        aggregate: Box::new(ConditionalAggregate::Count),
        criteria: ["a", "b", "c"]
            .into_iter()
            .zip(keys)
            .map(|(column, key)| ColumnCriterion {
                column: ColumnRef::new("weapon", column),
                operator: ComparisonOperator::Equal,
                value: key.map(|key| Box::new(finite_rate_lookup(key))),
            })
            .collect(),
    };
    write_lookup_test_formula(&mut base, countifs([Some(101.0), Some(102.0), None]));

    let mut reordered = base.clone();
    reordered.entities.get_mut("iron_sword").unwrap().rank = Some(RowRank::new("E").unwrap());
    let mut edited = base.clone();
    write_lookup_test_formula(&mut edited, countifs([None, Some(101.0), Some(102.0)]));
    let target = FieldRef::new("iron_sword", "dps");
    assert_eq!(
        calculate(&edited).unwrap().value(&target),
        Some(expected(1.0))
    );

    let conflicts = match merge_v2(&base, &reordered, &edited) {
        MergeOutcomeV2::Conflicted(conflicts) => conflicts,
        MergeOutcomeV2::Merged(merged) => panic!(
            "expected a positional conflict, but the merged count is {:?}",
            calculate(&merged).unwrap().value(&target)
        ),
        _ => panic!("expected a positional conflict"),
    };
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].kind(), ConflictKind::PositionalOrderChange);
}

fn swap_rows_outside_lookup_span(base: &Document) -> Document {
    use tachiko_semantic_core::RowRank;

    let mut reordered = base.clone();
    reordered.entities.get_mut("spear").unwrap().rank = Some(RowRank::new("D").unwrap());
    reordered.entities.get_mut("bow").unwrap().rank = Some(RowRank::new("C").unwrap());
    reordered
}

#[test]
fn v2_conflicts_when_lookup_moves_to_the_denominator_against_an_in_span_reorder() {
    use tachiko_semantic_core::RowRank;

    let mut base = ranked_lookup_document();
    let divide = |left, right| Expression::Divide {
        left: Box::new(left),
        right: Box::new(right),
    };
    write_lookup_test_formula(
        &mut base,
        divide(
            Expression::Number(expected(100.0)),
            finite_rate_lookup(101.0),
        ),
    );
    // Moving spear (101 → 20) into rows 1-2 ahead of iron_sword changes the lookup to 20.
    let mut reordered = base.clone();
    reordered.entities.get_mut("spear").unwrap().rank = Some(RowRank::new("1").unwrap());
    let mut edited = base.clone();
    write_lookup_test_formula(
        &mut edited,
        divide(
            finite_rate_lookup(101.0),
            Expression::Number(expected(100.0)),
        ),
    );
    let target = FieldRef::new("iron_sword", "dps");

    let conflicts = match merge_v2(&base, &reordered, &edited) {
        MergeOutcomeV2::Conflicted(conflicts) => conflicts,
        MergeOutcomeV2::Merged(merged) => panic!(
            "expected a positional conflict, but the merged formula evaluates to {:?}",
            calculate(&merged).unwrap().value(&target)
        ),
        _ => panic!("expected a positional conflict"),
    };
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].kind(), ConflictKind::PositionalOrderChange);
}

#[test]
fn v2_merges_multiplier_reference_edit_with_a_reorder_outside_the_span() {
    let mut base = ranked_lookup_document();
    let multiply = |right| Expression::Multiply {
        left: Box::new(finite_rate_lookup(101.0)),
        right: Box::new(right),
    };
    write_lookup_test_formula(&mut base, multiply(Expression::Number(expected(2.0))));
    let reordered = swap_rows_outside_lookup_span(&base);
    let mut edited = base.clone();
    write_lookup_test_formula(
        &mut edited,
        multiply(Expression::Reference(FieldRef::new("axe", "damage"))),
    );

    let outcome = merge_v2(&base, &reordered, &edited);
    let MergeOutcomeV2::Merged(merged) = outcome else {
        panic!("a reorder outside the lookup span must merge: {outcome:?}");
    };
    assert_eq!(
        calculate(&merged)
            .unwrap()
            .value(&FieldRef::new("iron_sword", "dps")),
        Some(expected(1020.0))
    );
}

#[test]
fn v2_merges_added_blank_countifs_criterion_with_a_reorder_outside_the_span() {
    use tachiko_semantic_core::{
        ColumnCriterion, ColumnRef, ComparisonOperator, ConditionalAggregate,
    };

    let mut base = ranked_lookup_document();
    let schema = base.schemas.get_mut("weapon").unwrap();
    for column in ["a", "b"] {
        schema
            .fields
            .insert(column.into(), optional_number_field(column));
    }
    let criterion = |column, value: Option<Expression>| ColumnCriterion {
        column: ColumnRef::new("weapon", column),
        operator: ComparisonOperator::Equal,
        value: value.map(Box::new),
    };
    let countifs = |criteria| Expression::ColumnConditional {
        aggregate: Box::new(ConditionalAggregate::Count),
        criteria,
    };
    write_lookup_test_formula(
        &mut base,
        countifs(vec![criterion("a", Some(finite_rate_lookup(101.0)))]),
    );
    let reordered = swap_rows_outside_lookup_span(&base);
    let mut edited = base.clone();
    write_lookup_test_formula(
        &mut edited,
        countifs(vec![
            criterion("b", None),
            criterion("a", Some(finite_rate_lookup(101.0))),
        ]),
    );

    let outcome = merge_v2(&base, &reordered, &edited);
    assert!(
        matches!(outcome, MergeOutcomeV2::Merged(_)),
        "a reorder outside the lookup span must merge: {outcome:?}"
    );
}

#[test]
fn v2_conflicts_when_both_branches_reorders_combine_inside_the_span() {
    use tachiko_semantic_core::RowRank;

    let mut base = ranked_lookup_document();
    base.entities
        .get_mut("bow")
        .unwrap()
        .fields
        .insert("damage".into(), number(101.0));
    write_lookup_test_formula(&mut base, finite_rate_lookup(102.0));
    // Moving bow ahead of spear leaves this branch's rows 1-2 unchanged.
    let mut reordered = base.clone();
    reordered.entities.get_mut("bow").unwrap().rank = Some(RowRank::new("Bz").unwrap());
    // The formula branch moves iron_sword last, so it reads axe and spear (101 → 20).
    let mut edited = base.clone();
    edited.entities.get_mut("iron_sword").unwrap().rank = Some(RowRank::new("E").unwrap());
    write_lookup_test_formula(&mut edited, finite_rate_lookup(101.0));
    let target = FieldRef::new("iron_sword", "dps");
    assert_eq!(
        calculate(&edited).unwrap().value(&target),
        Some(expected(20.0))
    );

    let conflicts = match merge_v2(&base, &reordered, &edited) {
        MergeOutcomeV2::Conflicted(conflicts) => conflicts,
        MergeOutcomeV2::Merged(merged) => panic!(
            "expected a positional conflict, but the merged lookup evaluates to {:?}",
            calculate(&merged).unwrap().value(&target)
        ),
        _ => panic!("expected a positional conflict"),
    };
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].kind(), ConflictKind::PositionalOrderChange);
}
