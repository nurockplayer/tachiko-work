use std::collections::{BTreeMap, BTreeSet};

use tachiko_formula_engine::{
    CanonicalAuthoringProjectionError, ExpressionComplexityError, FormulaBindError,
    UnboundExpression, bind_expression, extract_dependencies, parse_expression, project_expression,
    project_expression_with_index,
};
use tachiko_semantic_core::{
    AddressIndex, Document, DocumentId, Entity, EntityId, EntityKey, Expression, FieldAddress,
    FieldDefinition, FieldId, FieldKey, FieldRef, FieldType, Number, Schema, SchemaId, SchemaKey,
    Value,
};

fn document() -> Document {
    let schema_id = SchemaId::from("schema-stable");
    let damage_id = FieldId::from("damage-stable");
    let dps_id = FieldId::from("dps-stable");
    let entity_id = EntityId::from("entity-stable");
    Document {
        id: DocumentId::from("document-stable"),
        title: "Balance".to_owned(),
        schemas: BTreeMap::from([(
            schema_id.clone(),
            Schema {
                headerless: false,
                field_order: None,
                id: schema_id.clone(),
                key: SchemaKey::from("weapon"),
                display_name: None,
                fields: BTreeMap::from([
                    (
                        damage_id.clone(),
                        FieldDefinition {
                            id: damage_id.clone(),
                            key: FieldKey::from("damage"),
                            display_name: None,
                            number_format: None,
                            date_format: None,
                            field_type: FieldType::Number,
                            required: true,
                            constraint: tachiko_semantic_core::FieldConstraint::None,
                        },
                    ),
                    (
                        dps_id.clone(),
                        FieldDefinition {
                            id: dps_id.clone(),
                            key: FieldKey::from("dps"),
                            display_name: None,
                            number_format: None,
                            date_format: None,
                            field_type: FieldType::Number,
                            required: true,
                            constraint: tachiko_semantic_core::FieldConstraint::None,
                        },
                    ),
                ]),
            },
        )]),
        entities: BTreeMap::from([(
            entity_id.clone(),
            Entity {
                rank: None,
                id: entity_id,
                key: EntityKey::from("iron_sword"),
                schema: schema_id,
                fields: BTreeMap::from([
                    (damage_id, Value::Number(Number::new(50.0).unwrap())),
                    (dps_id, Value::Number(Number::new(50.0).unwrap())),
                ]),
            },
        )]),
        authored_formulas: BTreeMap::new(),
        retained_excel_formulas: BTreeMap::new(),
        keyed_grouped_sum_definitions: BTreeMap::new(),
    }
}

#[test]
fn authoring_addresses_bind_once_to_stable_ids() {
    let document = document();
    let unbound = parse_expression("[iron_sword.damage] + 5").unwrap();

    let owner = FieldRef::new("entity-stable", "dps-stable");
    let bound = bind_expression(&document, &owner, &unbound).unwrap();

    let reference = FieldRef::new("entity-stable", "damage-stable");
    assert_eq!(
        bound,
        Expression::Add {
            left: Box::new(Expression::Reference(reference.clone())),
            right: Box::new(Expression::Number(Number::new(5.0).unwrap())),
        }
    );
    assert_eq!(
        extract_dependencies(&document, &owner, &bound),
        BTreeSet::from([reference])
    );
}

#[test]
fn addresses_that_resolve_to_non_numeric_fields_are_rejected_exactly() {
    let mut document = document();
    document
        .schemas
        .get_mut("schema-stable")
        .unwrap()
        .fields
        .get_mut("damage-stable")
        .unwrap()
        .field_type = FieldType::Text;
    document
        .entities
        .get_mut("entity-stable")
        .unwrap()
        .fields
        .insert(
            FieldId::from("damage-stable"),
            Value::Text("not a number".to_owned()),
        );

    let owner = FieldRef::new("entity-stable", "dps-stable");
    let error = bind_expression(
        &document,
        &owner,
        &parse_expression("[iron_sword.damage]").unwrap(),
    )
    .unwrap_err();

    assert_eq!(
        error,
        FormulaBindError::NonNumericTarget {
            address: FieldAddress::new("iron_sword", "damage"),
            reference: FieldRef::new("entity-stable", "damage-stable"),
        }
    );
}

#[test]
fn projection_uses_current_keys_without_rewriting_bound_ast() {
    let mut document = document();
    let owner = FieldRef::new("entity-stable", "dps-stable");
    let bound = bind_expression(
        &document,
        &owner,
        &parse_expression("[iron_sword.damage] + 5").unwrap(),
    )
    .unwrap();
    let before = bound.clone();

    document.entities.get_mut("entity-stable").unwrap().key = EntityKey::from("moonblade");
    document
        .schemas
        .get_mut("schema-stable")
        .unwrap()
        .fields
        .get_mut("damage-stable")
        .unwrap()
        .key = FieldKey::from("power");

    assert_eq!(
        project_expression(&document, &owner, &bound).unwrap(),
        "([moonblade.power] + 5)"
    );
    assert_eq!(bound, before);
}

#[test]
fn indexed_projection_matches_the_rebuilt_index() {
    let document = document();
    let owner = FieldRef::new("entity-stable", "dps-stable");
    let bound = bind_expression(
        &document,
        &owner,
        &parse_expression("[.damage] + [iron_sword.damage] + [weapon.damage:total]").unwrap(),
    )
    .unwrap();
    let index = AddressIndex::build(&document).unwrap();
    let rebuilt = project_expression(&document, &owner, &bound).unwrap();

    assert_eq!(
        project_expression_with_index(&document, &index, &owner, &bound).unwrap(),
        rebuilt
    );

    let missing = Expression::Reference(FieldRef::new("entity-missing", "damage-stable"));
    assert_eq!(
        project_expression_with_index(&document, &index, &owner, &missing),
        project_expression(&document, &owner, &missing)
    );
    assert!(matches!(
        project_expression_with_index(&document, &index, &owner, &missing),
        Err(CanonicalAuthoringProjectionError::UnresolvableBoundReferences { .. })
    ));
}

#[test]
fn projection_fails_with_stable_targets_instead_of_retargeting_reused_keys() {
    let mut document = document();
    let target = FieldRef::new("entity-stable", "damage-stable");
    let expression = Expression::Reference(target.clone());
    document.entities.remove("entity-stable");
    document.entities.insert(
        EntityId::from("replacement-stable"),
        Entity {
            rank: None,
            id: EntityId::from("replacement-stable"),
            key: EntityKey::from("iron_sword"),
            schema: SchemaId::from("schema-stable"),
            fields: BTreeMap::new(),
        },
    );

    let owner = FieldRef::new("entity-stable", "dps-stable");
    let error = project_expression(&document, &owner, &expression).unwrap_err();

    assert_eq!(
        error,
        CanonicalAuthoringProjectionError::UnresolvableBoundReferences {
            targets: BTreeSet::from([target]),
        }
    );
}

#[test]
fn directly_supplied_unbound_expressions_are_bounded_before_recursive_binding() {
    let mut expression = UnboundExpression::Number(Number::new(1.0).unwrap());
    for _ in 0..64 {
        expression = UnboundExpression::Add {
            left: Box::new(expression),
            right: Box::new(UnboundExpression::Number(Number::new(1.0).unwrap())),
        };
    }

    assert_eq!(
        bind_expression(
            &document(),
            &FieldRef::new("entity-stable", "dps-stable"),
            &expression,
        )
        .unwrap_err(),
        FormulaBindError::Complexity(ExpressionComplexityError::DepthLimit)
    );
}

#[test]
fn incoherent_field_store_returns_a_typed_binding_error_without_panicking() {
    let mut document = document();
    let schema = document.schemas.get_mut("schema-stable").unwrap();
    let mut definition = schema.fields.remove("damage-stable").unwrap();
    definition.id = FieldId::from("different-nested-id");
    schema
        .fields
        .insert(FieldId::from("damage-stable"), definition);
    let unbound = parse_expression("[iron_sword.damage]").unwrap();

    let owner = FieldRef::new("entity-stable", "dps-stable");
    let result = std::panic::catch_unwind(|| bind_expression(&document, &owner, &unbound))
        .expect("binding malformed input must not panic");

    assert!(matches!(result, Err(FormulaBindError::Index { .. })));
}
