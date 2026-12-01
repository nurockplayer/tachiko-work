mod common;

use std::collections::BTreeMap;

use common::game_balance_document;
use tachiko_workspace_engine::{
    CalculationFailure, DiagnosticCode, Document, DocumentId, Entity, EntityId, EntityKey,
    Expression, FieldAddress, FieldConstraint, FieldDefinition, FieldId, FieldRef, FieldType,
    Number, Schema, SchemaId, SemanticSubject, Value, diagnostic_codes,
    formula_operations::FormulaCalculationOutcome,
    patch_lifecycle::{
        AuthorizationAction, AuthorizationDomainId, AuthorizationPolicyVersion, DocumentScopeId,
        ExecutionReceipt, ExecutionReceiptV2, Grant, GrantId, GrantRequirement, MutationClass,
        OperationFamily, PatchLifecycle, PatchLifecycleError, PolicyMeaningId, PrincipalId,
        PrincipalKind, ProposalId, ProposalRequest, ScopedSemanticSubject, SemanticApiContract,
        SemanticCommand, SemanticPatchBody, SemanticPublicationAuthority, SemanticPublicationError,
        SemanticRevision, SemanticScope, TrustedInstant,
    },
    rename_entity, rename_field,
    resident_session::{
        ResidentProjectionInvalidation, ResidentSnapshot, ResidentWorkspaceSession,
        TrustedPublicationTimeSource,
    },
    validation_report,
};

const NOW: TrustedInstant = TrustedInstant::new(10);

#[test]
fn borrowed_dependency_facts_are_direct_deduplicated_and_available_on_failure() {
    for failed in [false, true] {
        let mut document = game_balance_document("game", "Game");
        let damage = FieldRef::new("iron_sword", "damage");
        let interval = FieldRef::new("iron_sword", "attack_interval");
        let dps = FieldRef::new("iron_sword", "dps");
        let fields = &mut document.entities.get_mut("iron_sword").unwrap().fields;
        fields.insert(
            damage.field.clone(),
            Value::Formula(Expression::Reference(interval.clone())),
        );
        let repeated = Expression::Add {
            left: Box::new(Expression::Reference(damage.clone())),
            right: Box::new(Expression::Reference(damage.clone())),
        };
        fields.insert(
            dps.field.clone(),
            Value::Formula(if failed {
                Expression::Divide {
                    left: Box::new(repeated),
                    right: Box::new(Expression::Number(Number::new(0.0).unwrap())),
                }
            } else {
                repeated
            }),
        );
        let session = ResidentWorkspaceSession::new(document_scope_id(), document);
        let before = session.export_snapshot();
        let work = session.runtime_measurements();
        for _ in 0..3 {
            let damage_edges = session.direct_field_dependencies(&damage).unwrap();
            assert_eq!(damage_edges.iter().collect::<Vec<_>>(), vec![&interval]);
            let dps_edges = session.direct_field_dependencies(&dps).unwrap();
            assert_eq!(dps_edges.iter().collect::<Vec<_>>(), vec![&damage]);
            assert!(session.direct_field_dependencies(&interval).is_none());
        }
        assert_eq!(session.validation_report().value().is_valid(), !failed);
        assert_eq!(session.runtime_measurements(), work);
        assert_eq!(session.export_snapshot(), before);
    }
}

fn principal() -> PrincipalId {
    PrincipalId::from("human-editor")
}

fn document_scope_id() -> DocumentScopeId {
    DocumentScopeId::from("game-occurrence")
}

fn lifecycle() -> PatchLifecycle {
    provisioned(PatchLifecycle::new(
        AuthorizationDomainId::from("local-domain"),
        document_scope_id(),
        DocumentId::from("game"),
        SemanticApiContract::from("tachiko-sem-v1"),
        AuthorizationPolicyVersion::from("policy-v1"),
        PolicyMeaningId::from("policy-v1-meaning"),
    ))
}

fn v2_lifecycle() -> PatchLifecycle {
    provisioned(PatchLifecycle::new_v2(
        AuthorizationDomainId::from("local-domain"),
        document_scope_id(),
        DocumentId::from("game"),
        SemanticApiContract::from("tachiko-sem-v1"),
        AuthorizationPolicyVersion::from("policy-v1"),
        PolicyMeaningId::from("policy-v1-meaning"),
    ))
}

fn provisioned(mut lifecycle: PatchLifecycle) -> PatchLifecycle {
    lifecycle
        .register_principal(PrincipalId::from("authority"), PrincipalKind::Human)
        .unwrap();
    lifecycle
        .register_principal(principal(), PrincipalKind::Human)
        .unwrap();
    let scope = ScopedSemanticSubject::new(
        document_scope_id(),
        DocumentId::from("game"),
        SemanticScope::Document,
    );
    lifecycle
        .provision_grant(Grant::new(
            GrantId::from("human-editor-authority"),
            PrincipalId::from("authority"),
            principal(),
            vec![
                GrantRequirement::query(OperationFamily::SetFieldValue, scope.clone()),
                GrantRequirement::mutation(
                    AuthorizationAction::Propose,
                    OperationFamily::SetFieldValue,
                    MutationClass::Value,
                    scope.clone(),
                )
                .unwrap(),
                GrantRequirement::mutation(
                    AuthorizationAction::Execute,
                    OperationFamily::SetFieldValue,
                    MutationClass::Value,
                    scope,
                )
                .unwrap(),
            ],
            None,
        ))
        .unwrap();
    let scope = ScopedSemanticSubject::new(
        document_scope_id(),
        DocumentId::from("game"),
        SemanticScope::Document,
    );
    lifecycle
        .provision_grant(Grant::new(
            GrantId::from("human-editor-formula"),
            PrincipalId::from("authority"),
            principal(),
            vec![
                GrantRequirement::mutation(
                    AuthorizationAction::Propose,
                    OperationFamily::SetFieldValue,
                    MutationClass::Formula,
                    scope.clone(),
                )
                .unwrap(),
                GrantRequirement::mutation(
                    AuthorizationAction::Execute,
                    OperationFamily::SetFieldValue,
                    MutationClass::Formula,
                    scope,
                )
                .unwrap(),
            ],
            None,
        ))
        .unwrap();
    lifecycle
}

fn value(value: f64) -> Value {
    Value::Number(Number::new(value).unwrap())
}

fn body(value: f64) -> SemanticPatchBody {
    SemanticPatchBody::command(SemanticCommand::set_field_value(
        FieldRef::new("iron_sword", "damage"),
        self::value(value),
    ))
}

struct FixedTrustedTime {
    calls: usize,
}

impl TrustedPublicationTimeSource for FixedTrustedTime {
    fn now(&mut self) -> TrustedInstant {
        self.calls += 1;
        TrustedInstant::new(11)
    }
}

fn execute_damage(
    session: &mut ResidentWorkspaceSession,
    proposal: &str,
    damage: f64,
) -> (ExecutionReceipt, ResidentProjectionInvalidation, usize) {
    let before = session.export_snapshot();
    let mut lifecycle = lifecycle();
    let proposal = ProposalId::from(proposal);
    lifecycle
        .propose(
            before.document_scope(),
            before.document(),
            before.revision(),
            ProposalRequest::new(
                proposal.clone(),
                before.revision().clone(),
                body(damage),
                principal(),
            ),
            NOW,
        )
        .unwrap();
    lifecycle
        .preview(
            before.document_scope(),
            before.document(),
            before.revision(),
            &proposal,
            &principal(),
            NOW,
        )
        .unwrap();
    let mut time = FixedTrustedTime { calls: 0 };
    let (receipt, invalidation) = {
        let mut publication = session.publication_authority(&mut time);
        let receipt = lifecycle
            .execute(&proposal, None, &principal(), &mut publication, NOW)
            .unwrap();
        let invalidation = publication
            .projection_invalidation_for(
                before.document_scope(),
                &receipt.base_revision,
                &receipt.resulting_revision,
            )
            .unwrap()
            .clone();
        (receipt, invalidation)
    };
    (receipt, invalidation, time.calls)
}

fn text_definition(id: &str, required: bool) -> FieldDefinition {
    FieldDefinition {
        id: id.into(),
        key: id.into(),
        display_name: None,
        number_format: None,
        date_format: None,
        field_type: FieldType::Text,
        required,
        constraint: FieldConstraint::None,
    }
}

fn number_definition(id: &str, required: bool) -> FieldDefinition {
    FieldDefinition {
        id: id.into(),
        key: id.into(),
        display_name: None,
        number_format: None,
        date_format: None,
        field_type: FieldType::Number,
        required,
        constraint: FieldConstraint::None,
    }
}

/// A flat document with `rows` entities and no formulas or diagnostics.
fn row_document(rows: usize) -> Document {
    let mut document = Document::empty("rows", "Rows");
    document.schemas.insert(
        SchemaId::from("rows"),
        Schema {
            headerless: false,
            field_order: None,
            id: "rows".into(),
            key: "rows".into(),
            display_name: None,
            fields: BTreeMap::from([
                ("name".into(), text_definition("name", false)),
                ("value".into(), number_definition("value", false)),
            ]),
        },
    );
    for index in 0..rows {
        let id = EntityId::from(format!("row-{index}"));
        document.entities.insert(
            id.clone(),
            Entity {
                rank: None,
                id: id.clone(),
                key: EntityKey::from(format!("row-{index}")),
                schema: SchemaId::from("rows"),
                fields: BTreeMap::from([
                    ("name".into(), Value::Text(format!("Row {index}"))),
                    ("value".into(), value(0.0)),
                ]),
            },
        );
    }
    document
}

/// One document with a formula field that can be made to fail by editing its
/// denominator.
fn formula_document() -> Document {
    let mut document = Document::empty("formulas", "Formulas");
    document.schemas.insert(
        SchemaId::from("weapons"),
        Schema {
            headerless: false,
            field_order: None,
            id: "weapons".into(),
            key: "weapons".into(),
            display_name: None,
            fields: BTreeMap::from([
                (
                    "attack_interval".into(),
                    number_definition("attack_interval", false),
                ),
                ("damage".into(), number_definition("damage", false)),
                ("dps".into(), number_definition("dps", false)),
            ]),
        },
    );
    document.entities.insert(
        EntityId::from("sword"),
        Entity {
            rank: None,
            id: "sword".into(),
            key: "sword".into(),
            schema: "weapons".into(),
            fields: BTreeMap::from([
                ("attack_interval".into(), value(2.0)),
                ("damage".into(), value(40.0)),
                (
                    "dps".into(),
                    Value::Formula(Expression::Divide {
                        left: Box::new(Expression::Reference(FieldRef::new("sword", "damage"))),
                        right: Box::new(Expression::Reference(FieldRef::new(
                            "sword",
                            "attack_interval",
                        ))),
                    }),
                ),
            ]),
        },
    );
    document
}

fn set_number(document: &mut Document, entity: &str, field: &str, number: f64) {
    document
        .entities
        .get_mut(&EntityId::from(entity))
        .unwrap()
        .fields
        .insert(FieldId::from(field), value(number));
}

fn publish_candidate(
    session: &mut ResidentWorkspaceSession,
    candidate: &Document,
) -> ResidentProjectionInvalidation {
    let snapshot = session.export_snapshot();
    let mut time = FixedTrustedTime { calls: 0 };
    let mut publication = session.publication_authority(&mut time);
    let resulting_revision = publication
        .publish_if_current(
            snapshot.document_scope(),
            snapshot.revision(),
            candidate,
            |_| Some(()),
        )
        .unwrap()
        .2;
    publication
        .projection_invalidation_for(
            snapshot.document_scope(),
            snapshot.revision(),
            &resulting_revision,
        )
        .unwrap()
        .clone()
}

#[test]
fn validation_query_is_revision_pinned_without_advancing_session() {
    let session = ResidentWorkspaceSession::new(
        DocumentScopeId::from("game-occurrence"),
        game_balance_document("game", "Game"),
    );
    let before = session.revision().clone();

    let query = session.validation_report();

    assert!(query.value().is_valid());
    assert_eq!(
        query.document_scope(),
        &DocumentScopeId::from("game-occurrence")
    );
    assert_eq!(query.revision(), &before);
    assert_eq!(session.revision(), &before);
}

#[test]
fn repeated_resident_queries_reuse_revision_scoped_oracles_and_rebuild_once_per_publication() {
    let mut session =
        ResidentWorkspaceSession::new(document_scope_id(), game_balance_document("game", "Game"));
    let initial_work = session.runtime_measurements();
    assert_eq!(initial_work.derived_state_rebuilds, 1);
    assert_eq!(initial_work.retained_before_state_reuses, 0);

    let damage = FieldRef::new("iron_sword", "damage");
    let dps = FieldRef::new("iron_sword", "dps");
    let initial_snapshot = session.export_snapshot();
    for _ in 0..3 {
        assert_eq!(
            session.validation_report().into_value(),
            validation_report(initial_snapshot.document())
        );
        session
            .query_fields(&[damage.clone(), dps.clone()])
            .unwrap();
        session.calculate_fields().unwrap();
    }
    assert_eq!(session.runtime_measurements(), initial_work);

    execute_damage(&mut session, "resident-retained-work", 45.0);

    let after_work = session.runtime_measurements();
    assert_eq!(after_work.derived_state_rebuilds, 2);
    assert_eq!(after_work.retained_before_state_reuses, 1);
    let after = session.export_snapshot();
    assert_eq!(
        session.validation_report().into_value(),
        validation_report(after.document())
    );
    assert_eq!(session.runtime_measurements(), after_work);
}

#[test]
fn selective_entity_query_returns_only_requested_stable_subjects() {
    let session =
        ResidentWorkspaceSession::new(document_scope_id(), game_balance_document("game", "Game"));
    let before = session.revision().clone();

    let query = session
        .query_entities(&[EntityId::from("iron_sword")])
        .unwrap();

    assert_eq!(query.document_scope(), &document_scope_id());
    assert_eq!(query.revision(), &before);
    assert_eq!(session.revision(), &before);
    assert_eq!(query.value().len(), 1);
    assert_eq!(query.value()[0].id, EntityId::from("iron_sword"));
    assert_eq!(query.value()[0].key, EntityKey::from("iron_sword"));
}

#[test]
fn field_query_keeps_semantic_formula_calculation_and_presentation_distinct() {
    let session =
        ResidentWorkspaceSession::new(document_scope_id(), game_balance_document("game", "Game"));
    let damage = FieldRef::new("iron_sword", "damage");
    let dps = FieldRef::new("iron_sword", "dps");

    let query = session
        .query_fields(&[dps.clone(), damage.clone()])
        .unwrap();

    assert_eq!(query.value().len(), 2);
    assert_eq!(query.value()[0].field, damage);
    assert_eq!(query.value()[1].field, dps);

    let stored = &query.value()[0];
    assert_eq!(stored.stored_value, Some(value(36.0)));
    assert_eq!(stored.formula_definition, None);
    assert_eq!(stored.calculated_value, None);
    assert_eq!(stored.diagnostics.as_slice(), []);
    assert_eq!(
        stored.presentation_address,
        FieldAddress::new("iron_sword", "damage")
    );

    let formula = &query.value()[1];
    assert_eq!(formula.stored_value, None);
    assert!(formula.formula_definition.is_some());
    assert_eq!(
        formula.calculated_value,
        Some(FormulaCalculationOutcome::Value(Number::new(40.0).unwrap()))
    );
    assert_eq!(formula.diagnostics.as_slice(), []);
    assert_eq!(
        formula.presentation_address,
        FieldAddress::new("iron_sword", "dps")
    );
}

#[test]
fn field_query_preserves_formula_failure_and_stable_subject_diagnostics() {
    let mut document = game_balance_document("game", "Game");
    document
        .entities
        .get_mut("iron_sword")
        .unwrap()
        .fields
        .insert("attack_interval".into(), value(0.0));
    let session = ResidentWorkspaceSession::new(document_scope_id(), document);
    let dps = FieldRef::new("iron_sword", "dps");

    let query = session.query_fields(std::slice::from_ref(&dps)).unwrap();
    let projection = &query.value()[0];

    assert_eq!(projection.field, dps);
    assert_eq!(projection.stored_value, None);
    assert!(projection.formula_definition.is_some());
    assert_eq!(
        projection.calculated_value,
        Some(FormulaCalculationOutcome::Failure(
            CalculationFailure::DivisionByZero
        ))
    );
    assert_eq!(projection.diagnostics.len(), 1);
    assert_eq!(
        projection.diagnostics[0].code,
        diagnostic_codes::FORMULA_DIVISION_BY_ZERO
    );
    assert_eq!(
        projection.diagnostics[0].subjects,
        [SemanticSubject::EntityField(FieldRef::new(
            "iron_sword",
            "dps"
        ))]
    );
}

#[test]
fn field_query_ignores_unrelated_ambiguous_presentation_keys() {
    let mut document = game_balance_document("game", "Game");
    document.entities.get_mut("tempered_blade").unwrap().key = "iron_sword".into();
    let session = ResidentWorkspaceSession::new(document_scope_id(), document);
    let damage = FieldRef::new("iron_sword", "damage");

    let query = session.query_fields(std::slice::from_ref(&damage)).unwrap();

    assert_eq!(query.value().len(), 1);
    assert_eq!(query.value()[0].field, damage);
    assert_eq!(
        query.value()[0].presentation_address,
        FieldAddress::new("iron_sword", "damage")
    );
}

#[test]
fn explicit_snapshot_is_detached_from_resident_state() {
    let session = ResidentWorkspaceSession::new(
        DocumentScopeId::from("game-occurrence"),
        game_balance_document("game", "Game"),
    );

    let snapshot = session.export_snapshot();
    assert_eq!(
        snapshot.document_scope(),
        &DocumentScopeId::from("game-occurrence")
    );
    assert_eq!(snapshot.revision(), session.revision());
    assert_eq!(snapshot.document().title, "Game");

    let mut detached = snapshot.into_document();
    detached.title = "Detached export".to_owned();

    assert_eq!(session.export_snapshot().document().title, "Game");
}

#[test]
fn successful_mutation_installs_once_and_advances_one_revision() {
    let mut session =
        ResidentWorkspaceSession::new(document_scope_id(), game_balance_document("game", "Game"));
    let before = session.export_snapshot();
    let (receipt, _, publication_time_calls) =
        execute_damage(&mut session, "resident-success", 45.0);

    let after = session.export_snapshot();
    assert_eq!(publication_time_calls, 1);
    assert_eq!(receipt.base_revision, *before.revision());
    assert_eq!(receipt.resulting_revision, *after.revision());
    assert_ne!(after.revision(), before.revision());
    assert_eq!(
        after.document().entities["iron_sword"].fields["damage"],
        value(45.0)
    );
}

#[test]
fn scalar_mutation_invalidates_changed_field_and_downstream_projection_at_new_revision() {
    let mut session =
        ResidentWorkspaceSession::new(document_scope_id(), game_balance_document("game", "Game"));
    let damage = FieldRef::new("iron_sword", "damage");
    let dps = FieldRef::new("iron_sword", "dps");
    let cached = session
        .query_fields(&[damage.clone(), dps.clone()])
        .unwrap();

    let (receipt, invalidation, _) = execute_damage(&mut session, "resident-invalidation", 45.0);

    assert_eq!(receipt.base_revision, invalidation.base_revision);
    assert_eq!(receipt.resulting_revision, invalidation.resulting_revision);
    assert_eq!(invalidation.document_scope, document_scope_id());
    assert_ne!(cached.revision(), &invalidation.resulting_revision);
    assert_eq!(invalidation.entities.as_slice(), []);
    assert_eq!(invalidation.fields, [damage]);
    assert_eq!(invalidation.affected_calculations, [dps]);
}

#[test]
fn global_calculation_failure_invalidates_independent_formula_projections() {
    let mut session =
        ResidentWorkspaceSession::new(document_scope_id(), game_balance_document("game", "Game"));
    let attack_interval = FieldRef::new("iron_sword", "attack_interval");
    let independent_formula = FieldRef::new("shop", "upgrade_cost");
    let before = session
        .query_fields(std::slice::from_ref(&independent_formula))
        .unwrap();
    assert_eq!(
        before.value()[0].calculated_value,
        Some(FormulaCalculationOutcome::Value(
            Number::new(200.0).unwrap()
        ))
    );

    let snapshot = session.export_snapshot();
    let mut candidate = snapshot.document().clone();
    candidate
        .entities
        .get_mut("iron_sword")
        .unwrap()
        .fields
        .insert(attack_interval.field.clone(), value(0.0));
    let mut time = FixedTrustedTime { calls: 0 };
    let invalidation = {
        let mut publication = session.publication_authority(&mut time);
        let resulting_revision = publication
            .publish_if_current(
                snapshot.document_scope(),
                snapshot.revision(),
                &candidate,
                |_| Some(()),
            )
            .unwrap()
            .2;
        publication
            .projection_invalidation_for(
                snapshot.document_scope(),
                snapshot.revision(),
                &resulting_revision,
            )
            .unwrap()
            .clone()
    };

    let after = session
        .query_fields(std::slice::from_ref(&independent_formula))
        .unwrap();
    assert_eq!(
        after.value()[0].calculated_value,
        Some(FormulaCalculationOutcome::Unavailable)
    );
    assert!(
        invalidation
            .affected_calculations
            .contains(&independent_formula)
    );
}

#[test]
fn target_removal_invalidates_fields_whose_reference_diagnostics_change() {
    let mut session =
        ResidentWorkspaceSession::new(document_scope_id(), game_balance_document("game", "Game"));
    let referencing_fields = [
        FieldRef::new("alric", "weapon"),
        FieldRef::new("tempered_blade", "grants_weapon"),
    ];
    let before = session.query_fields(&referencing_fields).unwrap();
    assert!(
        before
            .value()
            .iter()
            .all(|projection| projection.diagnostics.is_empty())
    );

    let snapshot = session.export_snapshot();
    let mut candidate = snapshot.document().clone();
    candidate.entities.remove("iron_sword");
    let mut time = FixedTrustedTime { calls: 0 };
    let invalidation = {
        let mut publication = session.publication_authority(&mut time);
        let resulting_revision = publication
            .publish_if_current(
                snapshot.document_scope(),
                snapshot.revision(),
                &candidate,
                |_| Some(()),
            )
            .unwrap()
            .2;
        publication
            .projection_invalidation_for(
                snapshot.document_scope(),
                snapshot.revision(),
                &resulting_revision,
            )
            .unwrap()
            .clone()
    };

    let after = session.query_fields(&referencing_fields).unwrap();
    assert!(after.value().iter().all(|projection| {
        projection
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == DiagnosticCode::MISSING_REFERENCE)
    }));
    assert!(
        referencing_fields
            .iter()
            .all(|field| invalidation.fields.contains(field))
    );
}

#[test]
fn revision_tag_deterministically_identifies_stale_cached_projection() {
    let mut session =
        ResidentWorkspaceSession::new(document_scope_id(), game_balance_document("game", "Game"));
    let damage = FieldRef::new("iron_sword", "damage");
    let cached = session.query_fields(std::slice::from_ref(&damage)).unwrap();

    execute_damage(&mut session, "resident-stale-projection", 45.0);
    let current = session.query_fields(std::slice::from_ref(&damage)).unwrap();

    assert!(cached.is_stale_against(current.document_scope(), current.revision()));
    assert!(!current.is_stale_against(current.document_scope(), current.revision()));
}

#[test]
fn equal_generation_from_a_different_document_occurrence_is_stale() {
    let left = ResidentWorkspaceSession::new(
        DocumentScopeId::from("left-occurrence"),
        game_balance_document("game", "Game"),
    );
    let right = ResidentWorkspaceSession::new(
        DocumentScopeId::from("right-occurrence"),
        game_balance_document("game", "Game"),
    );
    let damage = FieldRef::new("iron_sword", "damage");
    let left_query = left.query_fields(std::slice::from_ref(&damage)).unwrap();
    let right_snapshot = right.export_snapshot();

    assert_eq!(left.revision(), right.revision());
    assert!(left_query.is_stale_against(right_snapshot.document_scope(), right.revision()));
}

#[test]
fn rename_projection_preserves_stable_subject_and_changes_presentation_address() {
    let mut session =
        ResidentWorkspaceSession::new(document_scope_id(), game_balance_document("game", "Game"));
    let dps = FieldRef::new("iron_sword", "dps");
    let before = session.query_fields(std::slice::from_ref(&dps)).unwrap();
    let snapshot = session.export_snapshot();
    let candidate = rename_entity(snapshot.document(), "iron_sword", "moonblade")
        .unwrap()
        .document;
    let mut time = FixedTrustedTime { calls: 0 };

    let (resulting_revision, invalidation) = {
        let mut publication = session.publication_authority(&mut time);
        let resulting_revision = publication
            .publish_if_current(
                snapshot.document_scope(),
                snapshot.revision(),
                &candidate,
                |_| Some(()),
            )
            .unwrap()
            .2;
        assert!(
            publication
                .projection_invalidation_for(
                    &DocumentScopeId::from("other-occurrence"),
                    snapshot.revision(),
                    &resulting_revision,
                )
                .is_none()
        );
        let invalidation = publication
            .projection_invalidation_for(
                snapshot.document_scope(),
                snapshot.revision(),
                &resulting_revision,
            )
            .unwrap()
            .clone();
        (resulting_revision, invalidation)
    };
    let after = session.query_fields(std::slice::from_ref(&dps)).unwrap();

    assert_eq!(before.value()[0].field, dps);
    assert_eq!(after.value()[0].field, dps);
    assert_eq!(
        before.value()[0].presentation_address,
        FieldAddress::new("iron_sword", "dps")
    );
    assert_eq!(
        after.value()[0].presentation_address,
        FieldAddress::new("moonblade", "dps")
    );
    assert_eq!(invalidation.document_scope, *snapshot.document_scope());
    assert_eq!(invalidation.base_revision, *snapshot.revision());
    assert_eq!(invalidation.resulting_revision, resulting_revision);
    assert_eq!(invalidation.entities, [EntityId::from("iron_sword")]);
    assert_eq!(
        invalidation.fields,
        [
            FieldRef::new("iron_sword", "attack_interval"),
            FieldRef::new("iron_sword", "damage"),
            FieldRef::new("iron_sword", "dps"),
            FieldRef::new("iron_sword", "name"),
            FieldRef::new("iron_sword", "price"),
        ]
    );
    assert_eq!(invalidation.affected_calculations.as_slice(), []);
    assert!(before.is_stale_against(snapshot.document_scope(), &resulting_revision));
    assert_eq!(after.revision(), &resulting_revision);
}

#[test]
fn field_rename_invalidates_schema_bound_presentations_without_recomputing_dependents() {
    let mut session =
        ResidentWorkspaceSession::new(document_scope_id(), game_balance_document("game", "Game"));
    let damage = FieldRef::new("iron_sword", "damage");
    let snapshot = session.export_snapshot();
    let candidate = rename_field(snapshot.document(), "weapons", "damage", "power")
        .unwrap()
        .document;
    let mut time = FixedTrustedTime { calls: 0 };

    let (resulting_revision, invalidation) = {
        let mut publication = session.publication_authority(&mut time);
        let resulting_revision = publication
            .publish_if_current(
                snapshot.document_scope(),
                snapshot.revision(),
                &candidate,
                |_| Some(()),
            )
            .unwrap()
            .2;
        let invalidation = publication
            .projection_invalidation_for(
                snapshot.document_scope(),
                snapshot.revision(),
                &resulting_revision,
            )
            .unwrap()
            .clone();
        (resulting_revision, invalidation)
    };
    let after = session.query_fields(std::slice::from_ref(&damage)).unwrap();

    assert_eq!(invalidation.document_scope, *snapshot.document_scope());
    assert_eq!(invalidation.base_revision, *snapshot.revision());
    assert_eq!(invalidation.resulting_revision, resulting_revision);
    assert_eq!(invalidation.entities.as_slice(), []);
    assert_eq!(invalidation.fields, [damage]);
    assert_eq!(invalidation.affected_calculations.as_slice(), []);
    assert_eq!(
        after.value()[0].presentation_address,
        FieldAddress::new("iron_sword", "power")
    );
}

#[test]
fn invalidation_follows_transitive_graph_when_calculated_outputs_do_not_change() {
    let damage = FieldRef::new("iron_sword", "damage");
    let dps = FieldRef::new("iron_sword", "dps");
    let matches = FieldRef::new("shop", "matches_for_sword");
    let mut document = game_balance_document("game", "Game");
    document
        .entities
        .get_mut("iron_sword")
        .unwrap()
        .fields
        .insert(
            "dps".into(),
            Value::Formula(Expression::Multiply {
                left: Box::new(Expression::Reference(damage.clone())),
                right: Box::new(Expression::Number(Number::new(0.0).unwrap())),
            }),
        );
    document.entities.get_mut("shop").unwrap().fields.insert(
        "matches_for_sword".into(),
        Value::Formula(Expression::Add {
            left: Box::new(Expression::Reference(dps.clone())),
            right: Box::new(Expression::Number(Number::new(1.0).unwrap())),
        }),
    );
    let mut session = ResidentWorkspaceSession::new(document_scope_id(), document);

    let (receipt, invalidation, _) = execute_damage(&mut session, "resident-equal-output", 45.0);

    assert_eq!(receipt.formula_impacts.as_slice(), []);
    assert_eq!(invalidation.fields, [damage]);
    assert_eq!(invalidation.affected_calculations, [dps, matches]);
}

#[test]
fn repeated_commands_produce_deterministic_state_revision_and_receipt() {
    let document = game_balance_document("game", "Game");
    let mut left = ResidentWorkspaceSession::new(document_scope_id(), document.clone());
    let mut right = ResidentWorkspaceSession::new(document_scope_id(), document);

    let left_result = execute_damage(&mut left, "resident-repeat", 45.0);
    let right_result = execute_damage(&mut right, "resident-repeat", 45.0);

    assert_eq!(left_result, right_result);
    assert_eq!(left.export_snapshot(), right.export_snapshot());
}

#[test]
fn stale_expected_revision_rejects_without_installing_candidate() {
    let mut session =
        ResidentWorkspaceSession::new(document_scope_id(), game_balance_document("game", "Game"));
    let before = session.export_snapshot();
    let mut candidate = before.document().clone();
    candidate.title = "Must not install".to_owned();
    let mut time = FixedTrustedTime { calls: 0 };

    let error = {
        let mut publication = session.publication_authority(&mut time);
        publication
            .publish_if_current(
                before.document_scope(),
                &SemanticRevision::from("stale-revision"),
                &candidate,
                |_| Some(()),
            )
            .unwrap_err()
    };

    assert_eq!(error, SemanticPublicationError::Stale);
    assert_eq!(time.calls, 1);
    assert_eq!(session.export_snapshot(), before);
}

#[test]
fn replaced_document_occurrence_rejects_before_authorization_or_installation() {
    let mut session =
        ResidentWorkspaceSession::new(document_scope_id(), game_balance_document("game", "Game"));
    let before = session.export_snapshot();
    let mut candidate = before.document().clone();
    candidate.title = "Must not install".to_owned();
    let mut time = FixedTrustedTime { calls: 0 };

    let error = {
        let mut publication = session.publication_authority(&mut time);
        publication
            .publish_if_current(
                &DocumentScopeId::from("replacement-occurrence"),
                before.revision(),
                &candidate,
                |_| Some(()),
            )
            .unwrap_err()
    };

    assert_eq!(error, SemanticPublicationError::DocumentScopeMismatch);
    assert_eq!(time.calls, 0);
    assert_eq!(session.export_snapshot(), before);
}

#[test]
fn candidate_cannot_replace_the_resident_document_identity() {
    let mut session =
        ResidentWorkspaceSession::new(document_scope_id(), game_balance_document("game", "Game"));
    let before = session.export_snapshot();
    let mut candidate = before.document().clone();
    candidate.id = DocumentId::from("replacement-document");
    let mut time = FixedTrustedTime { calls: 0 };

    let error = {
        let mut publication = session.publication_authority(&mut time);
        publication
            .publish_if_current(
                before.document_scope(),
                before.revision(),
                &candidate,
                |_| Some(()),
            )
            .unwrap_err()
    };

    assert_eq!(error, SemanticPublicationError::Conflict);
    assert_eq!(time.calls, 1);
    assert_eq!(session.export_snapshot(), before);
}

#[test]
fn publication_authorization_denial_leaves_state_and_revision_unchanged() {
    let mut session =
        ResidentWorkspaceSession::new(document_scope_id(), game_balance_document("game", "Game"));
    let before = session.export_snapshot();
    let mut candidate = before.document().clone();
    candidate.title = "Must not install".to_owned();
    let mut time = FixedTrustedTime { calls: 0 };

    let error = {
        let mut publication = session.publication_authority(&mut time);
        publication
            .publish_if_current(
                before.document_scope(),
                before.revision(),
                &candidate,
                |_| None::<()>,
            )
            .unwrap_err()
    };

    assert_eq!(error, SemanticPublicationError::AuthorizationDenied);
    assert_eq!(time.calls, 1);
    assert_eq!(session.export_snapshot(), before);
}

#[test]
fn failed_calculation_query_leaves_state_and_revision_unchanged() {
    let mut document = game_balance_document("game", "Game");
    document
        .entities
        .get_mut("iron_sword")
        .unwrap()
        .fields
        .insert("attack_interval".into(), value(0.0));
    let session = ResidentWorkspaceSession::new(document_scope_id(), document);
    let before = session.export_snapshot();

    assert!(session.calculate_fields().is_err());

    assert_eq!(session.export_snapshot(), before);
}

#[test]
fn validation_rejected_mutation_leaves_state_and_revision_unchanged() {
    let session =
        ResidentWorkspaceSession::new(document_scope_id(), game_balance_document("game", "Game"));
    let before = session.export_snapshot();
    let mut lifecycle = lifecycle();

    let error = lifecycle
        .propose(
            before.document_scope(),
            before.document(),
            before.revision(),
            ProposalRequest::new(
                ProposalId::from("resident-invalid"),
                before.revision().clone(),
                SemanticPatchBody::command(SemanticCommand::set_field_value(
                    FieldRef::new("iron_sword", "attack_interval"),
                    value(0.0),
                )),
                principal(),
            ),
            NOW,
        )
        .unwrap_err();

    assert!(matches!(
        error,
        PatchLifecycleError::ValidationFailed { .. }
    ));
    assert_eq!(session.export_snapshot(), before);
}

#[test]
fn rejected_command_leaves_state_and_revision_unchanged() {
    let session =
        ResidentWorkspaceSession::new(document_scope_id(), game_balance_document("game", "Game"));
    let before = session.export_snapshot();
    let mut lifecycle = lifecycle();

    let error = lifecycle
        .propose(
            before.document_scope(),
            before.document(),
            before.revision(),
            ProposalRequest::new(
                ProposalId::from("resident-rejected"),
                before.revision().clone(),
                SemanticPatchBody::command(SemanticCommand::set_field_value(
                    FieldRef::new("missing-entity", "damage"),
                    value(45.0),
                )),
                principal(),
            ),
            NOW,
        )
        .unwrap_err();

    assert!(matches!(error, PatchLifecycleError::CommandRejected { .. }));
    assert_eq!(session.export_snapshot(), before);
}

#[test]
fn equal_candidate_still_requires_occurrence_authorization_and_current_revision() {
    for case in ["occurrence", "authorization", "revision", "equal"] {
        let mut session = ResidentWorkspaceSession::new(
            document_scope_id(),
            game_balance_document("game", "Game"),
        );
        let before = session.export_snapshot();
        let mut time = FixedTrustedTime { calls: 0 };
        let scope = if case == "occurrence" {
            DocumentScopeId::from("other")
        } else {
            before.document_scope().clone()
        };
        let revision = if case == "revision" {
            SemanticRevision::from("stale")
        } else {
            before.revision().clone()
        };
        let result = {
            let mut publication = session.publication_authority(&mut time);
            publication
                .publish_if_current(&scope, &revision, before.document(), |_| {
                    (case != "authorization").then_some(())
                })
                .map(|_| ())
        };
        let expected = match case {
            "occurrence" => SemanticPublicationError::DocumentScopeMismatch,
            "authorization" => SemanticPublicationError::AuthorizationDenied,
            "revision" => SemanticPublicationError::Stale,
            _ => SemanticPublicationError::NoChange,
        };
        assert_eq!(result.unwrap_err(), expected);
        assert_eq!(time.calls, usize::from(case != "occurrence"));
        assert_eq!(session.export_snapshot(), before);
    }
}

#[test]
fn inverse_commands_in_separate_executions_are_two_real_publications() {
    let mut session =
        ResidentWorkspaceSession::new(document_scope_id(), game_balance_document("game", "Game"));
    let before = session.export_snapshot();
    let (first, _, _) = execute_damage(&mut session, "forward", 45.0);
    let (second, _, _) = execute_damage(&mut session, "inverse", 36.0);
    assert!(first.verified && second.verified);
    assert_eq!(first.resulting_revision, second.base_revision);
    assert_ne!(first.base_revision, first.resulting_revision);
    assert_ne!(second.base_revision, second.resulting_revision);
    let after = session.export_snapshot();
    assert_eq!(after.document(), before.document());
    assert_ne!(after.revision(), before.revision());
}

#[test]
fn scalar_edit_invalidates_only_the_edited_field() {
    let mut session = ResidentWorkspaceSession::new(document_scope_id(), row_document(3));
    let mut candidate = session.export_snapshot().document().clone();
    set_number(&mut candidate, "row-1", "value", 7.0);

    let invalidation = publish_candidate(&mut session, &candidate);

    assert_eq!(invalidation.schemas, []);
    assert_eq!(invalidation.schema_fields, []);
    assert_eq!(invalidation.entities, []);
    assert_eq!(invalidation.fields, [FieldRef::new("row-1", "value")]);
    assert_eq!(invalidation.affected_calculations, []);
}

#[cfg(feature = "capacity-instrumentation")]
fn scalar_edit_publication_work(rows: usize) -> (u64, u64) {
    let mut session = ResidentWorkspaceSession::new(document_scope_id(), row_document(rows));
    let mut candidate = session.export_snapshot().document().clone();
    set_number(&mut candidate, "row-1", "value", 7.0);
    let before = tachiko_workspace_engine::instrumentation::counters();
    publish_candidate(&mut session, &candidate);
    let after = tachiko_workspace_engine::instrumentation::counters();
    (
        after.publication_entities_inspected - before.publication_entities_inspected,
        after.publication_field_slots_enumerated - before.publication_field_slots_enumerated,
    )
}

#[test]
#[cfg(feature = "capacity-instrumentation")]
#[ignore = "reads process-global counters; run with --ignored --test-threads=1"]
fn unscoped_scalar_publication_compares_all_rows_but_enumerates_only_changed_row_fields() {
    // Each entity equality check can compare field values, including unchanged
    // rows. Only the changed row's two slots and the schema's two definitions
    // reach the explicit field enumeration counted by the second value.
    assert_eq!(scalar_edit_publication_work(3), (3, 4));
    assert_eq!(scalar_edit_publication_work(300), (300, 4));
}

#[test]
fn entity_key_change_invalidates_the_whole_renamed_entity() {
    let mut session = ResidentWorkspaceSession::new(document_scope_id(), row_document(3));
    let mut candidate = session.export_snapshot().document().clone();
    candidate
        .entities
        .get_mut(&EntityId::from("row-2"))
        .unwrap()
        .key = EntityKey::from("row-two");

    let invalidation = publish_candidate(&mut session, &candidate);

    assert_eq!(invalidation.schemas, []);
    assert_eq!(invalidation.schema_fields, []);
    assert_eq!(invalidation.entities, [EntityId::from("row-2")]);
    assert_eq!(
        invalidation.fields,
        [
            FieldRef::new("row-2", "name"),
            FieldRef::new("row-2", "value")
        ]
    );
    assert_eq!(invalidation.affected_calculations, []);
}

#[test]
fn appended_entity_invalidates_its_whole_row() {
    let mut session = ResidentWorkspaceSession::new(document_scope_id(), row_document(3));
    let mut candidate = session.export_snapshot().document().clone();
    candidate.entities.insert(
        EntityId::from("row-new"),
        Entity {
            rank: None,
            id: "row-new".into(),
            key: "row-new".into(),
            schema: SchemaId::from("rows"),
            fields: BTreeMap::from([
                ("name".into(), Value::Text("New".into())),
                ("value".into(), value(0.0)),
            ]),
        },
    );

    let invalidation = publish_candidate(&mut session, &candidate);

    assert_eq!(invalidation.schemas, []);
    assert_eq!(invalidation.schema_fields, []);
    assert_eq!(invalidation.entities, [EntityId::from("row-new")]);
    assert_eq!(
        invalidation.fields,
        [
            FieldRef::new("row-new", "name"),
            FieldRef::new("row-new", "value")
        ]
    );
    assert_eq!(invalidation.affected_calculations, []);
}

#[test]
fn removed_entity_invalidates_its_whole_row() {
    let mut session = ResidentWorkspaceSession::new(document_scope_id(), row_document(3));
    let mut candidate = session.export_snapshot().document().clone();
    candidate.entities.remove(&EntityId::from("row-2"));

    let invalidation = publish_candidate(&mut session, &candidate);

    assert_eq!(invalidation.schemas, []);
    assert_eq!(invalidation.schema_fields, []);
    assert_eq!(invalidation.entities, [EntityId::from("row-2")]);
    assert_eq!(
        invalidation.fields,
        [
            FieldRef::new("row-2", "name"),
            FieldRef::new("row-2", "value")
        ]
    );
    assert_eq!(invalidation.affected_calculations, []);
}

#[test]
fn schema_required_flip_invalidates_that_field_on_every_row() {
    let mut session = ResidentWorkspaceSession::new(document_scope_id(), row_document(3));
    let mut candidate = session.export_snapshot().document().clone();
    candidate
        .schemas
        .get_mut(&SchemaId::from("rows"))
        .unwrap()
        .fields
        .get_mut(&FieldId::from("value"))
        .unwrap()
        .required = true;

    let invalidation = publish_candidate(&mut session, &candidate);

    assert_eq!(invalidation.schemas, []);
    assert_eq!(
        invalidation.schema_fields,
        [(SchemaId::from("rows"), FieldId::from("value"))]
    );
    assert_eq!(invalidation.entities, []);
    assert_eq!(
        invalidation.fields,
        [
            FieldRef::new("row-0", "value"),
            FieldRef::new("row-1", "value"),
            FieldRef::new("row-2", "value")
        ]
    );
    assert_eq!(invalidation.affected_calculations, []);
}

#[test]
fn formula_failure_and_recovery_invalidate_the_formula_field_through_diagnostics() {
    let dps = FieldRef::new("sword", "dps");
    let interval = FieldRef::new("sword", "attack_interval");
    let mut session = ResidentWorkspaceSession::new(document_scope_id(), formula_document());

    let mut failing = session.export_snapshot().document().clone();
    set_number(&mut failing, "sword", "attack_interval", 0.0);
    let gained = publish_candidate(&mut session, &failing);
    // The edit itself only touched the interval; dps enters through the
    // diagnostic that the failing formula gained.
    assert_eq!(gained.fields, [interval.clone(), dps.clone()]);
    assert!(gained.affected_calculations.contains(&dps));

    let mut fixed = session.export_snapshot().document().clone();
    set_number(&mut fixed, "sword", "attack_interval", 2.0);
    let lost = publish_candidate(&mut session, &fixed);
    // dps is not edited here; it enters because its diagnostic disappeared.
    assert_eq!(lost.fields, [interval, dps.clone()]);
    assert!(lost.affected_calculations.contains(&dps));
}

fn run_edit(
    session: &mut ResidentWorkspaceSession,
    lifecycle: &mut PatchLifecycle,
    id: &str,
    body: SemanticPatchBody,
) -> Result<ExecutionReceipt, PatchLifecycleError> {
    let before = session.export_snapshot();
    let proposal = ProposalId::from(id);
    lifecycle.propose(
        before.document_scope(),
        before.document(),
        before.revision(),
        ProposalRequest::new(
            proposal.clone(),
            before.revision().clone(),
            body,
            principal(),
        ),
        NOW,
    )?;
    lifecycle.preview(
        before.document_scope(),
        before.document(),
        before.revision(),
        &proposal,
        &principal(),
        NOW,
    )?;
    let mut time = FixedTrustedTime { calls: 0 };
    let mut publication = session.publication_authority(&mut time);
    lifecycle.execute(&proposal, None, &principal(), &mut publication, NOW)
}

fn run_edit_v2(
    session: &mut ResidentWorkspaceSession,
    lifecycle: &mut PatchLifecycle,
    id: &str,
    body: SemanticPatchBody,
) -> Result<ExecutionReceiptV2, PatchLifecycleError> {
    let before = session.export_snapshot();
    let proposal = ProposalId::from(id);
    lifecycle.propose(
        before.document_scope(),
        before.document(),
        before.revision(),
        ProposalRequest::new(
            proposal.clone(),
            before.revision().clone(),
            body,
            principal(),
        ),
        NOW,
    )?;
    lifecycle.preview_v2(
        before.document_scope(),
        before.document(),
        before.revision(),
        &proposal,
        &principal(),
        NOW,
    )?;
    let mut time = FixedTrustedTime { calls: 0 };
    let mut publication = session.publication_authority(&mut time);
    lifecycle.execute_v2(&proposal, None, &principal(), &mut publication, NOW)
}

/// The incremental retained calculation must equal a full calculation of the
/// installed document for every requested field.
fn assert_calculations_agree(session: &ResidentWorkspaceSession, fields: &[FieldRef]) {
    let live = session.query_fields(fields).unwrap();
    let fresh =
        ResidentWorkspaceSession::new(session.document_scope().clone(), session.document().clone());
    let full = fresh.query_fields(fields).unwrap();
    for (live, full) in live.value().iter().zip(full.value()) {
        assert_eq!(live.field, full.field);
        assert_eq!(live.stored_value, full.stored_value, "{}", live.field);
        assert_eq!(
            live.calculated_value, full.calculated_value,
            "{}",
            live.field
        );
        assert_eq!(live.diagnostics, full.diagnostics, "{}", live.field);
    }
}

#[test]
fn an_edit_publishes_the_same_result_through_the_borrowed_publication_seam() {
    let damage = FieldRef::new("iron_sword", "damage");
    let dps = FieldRef::new("iron_sword", "dps");
    let original = game_balance_document("game", "Game");
    let mut session = ResidentWorkspaceSession::new(document_scope_id(), original.clone());
    let initial = session.export_snapshot();
    let mut lifecycle = lifecycle();

    // A value edit installs the new value and leaves the retained calculation
    // equal to a full calculation of the installed document.
    let receipt = run_edit(&mut session, &mut lifecycle, "value-edit", body(45.0)).unwrap();
    assert!(receipt.verified);
    assert_eq!(receipt.base_revision, *initial.revision());
    let after_value = session.export_snapshot();
    assert_eq!(after_value.revision(), &receipt.resulting_revision);
    assert_ne!(after_value.revision(), initial.revision());
    assert_eq!(
        after_value.document().entities[&EntityId::from("iron_sword")].fields
            [&FieldId::from("damage")],
        value(45.0)
    );
    assert_calculations_agree(&session, &[damage.clone(), dps.clone()]);

    // A formula edit publishes the formula itself and its calculated value.
    let formula = Expression::Add {
        left: Box::new(Expression::Reference(damage.clone())),
        right: Box::new(Expression::Reference(damage.clone())),
    };
    let formula_receipt = run_edit(
        &mut session,
        &mut lifecycle,
        "formula-edit",
        SemanticPatchBody::command(SemanticCommand::set_field_value(
            dps.clone(),
            Value::Formula(formula),
        )),
    )
    .unwrap();
    assert!(formula_receipt.verified);
    assert_eq!(formula_receipt.base_revision, receipt.resulting_revision);
    let after_formula = session.export_snapshot();
    assert_eq!(
        after_formula.revision(),
        &formula_receipt.resulting_revision
    );
    let query = session.query_fields(std::slice::from_ref(&dps)).unwrap();
    assert_eq!(query.value()[0].stored_value, None);
    assert!(query.value()[0].formula_definition.is_some());
    assert_eq!(
        query.value()[0].calculated_value,
        Some(FormulaCalculationOutcome::Value(Number::new(90.0).unwrap()))
    );
    assert_calculations_agree(&session, &[damage.clone(), dps.clone()]);

    assert_stale_edit_refused(&mut session, &mut lifecycle, &initial, &after_formula);
    assert_inverse_publications_restore_document(
        &mut session,
        &mut lifecycle,
        initial.document(),
        &damage,
        &dps,
    );
    assert_v2_publication(original, initial.revision(), &[damage, dps]);
}

fn assert_stale_edit_refused(
    session: &mut ResidentWorkspaceSession,
    lifecycle: &mut PatchLifecycle,
    initial: &ResidentSnapshot,
    after_formula: &ResidentSnapshot,
) {
    let refused = ProposalId::from("refused-edit");
    lifecycle
        .propose(
            initial.document_scope(),
            initial.document(),
            initial.revision(),
            ProposalRequest::new(
                refused.clone(),
                initial.revision().clone(),
                body(99.0),
                principal(),
            ),
            NOW,
        )
        .unwrap();
    lifecycle
        .preview(
            initial.document_scope(),
            initial.document(),
            initial.revision(),
            &refused,
            &principal(),
            NOW,
        )
        .unwrap();
    let mut time = FixedTrustedTime { calls: 0 };
    let error = {
        let mut publication = session.publication_authority(&mut time);
        lifecycle
            .execute(&refused, None, &principal(), &mut publication, NOW)
            .unwrap_err()
    };
    assert!(matches!(error, PatchLifecycleError::Stale), "{error:?}");
    let refused_state = session.export_snapshot();
    assert_eq!(&refused_state, after_formula);
}

fn assert_inverse_publications_restore_document(
    session: &mut ResidentWorkspaceSession,
    lifecycle: &mut PatchLifecycle,
    original: &Document,
    damage: &FieldRef,
    dps: &FieldRef,
) {
    let original_dps = Expression::Divide {
        left: Box::new(Expression::Reference(damage.clone())),
        right: Box::new(Expression::Reference(FieldRef::new(
            "iron_sword",
            "attack_interval",
        ))),
    };
    let undo_formula = run_edit(
        session,
        lifecycle,
        "undo-formula",
        SemanticPatchBody::command(SemanticCommand::set_field_value(
            dps.clone(),
            Value::Formula(original_dps),
        )),
    )
    .unwrap();
    assert!(undo_formula.verified);
    let undo_value = run_edit(session, lifecycle, "undo-value", body(36.0)).unwrap();
    assert!(undo_value.verified);
    let after_undo = session.export_snapshot();
    assert_eq!(after_undo.document(), original);
    assert_calculations_agree(session, &[damage.clone(), dps.clone()]);
}

fn assert_v2_publication(
    original: Document,
    initial_revision: &SemanticRevision,
    fields: &[FieldRef],
) {
    let mut v2_session = ResidentWorkspaceSession::new(document_scope_id(), original);
    let mut v2 = v2_lifecycle();
    let v2_receipt = run_edit_v2(&mut v2_session, &mut v2, "value-edit-v2", body(45.0)).unwrap();
    assert!(v2_receipt.verified);
    assert_eq!(v2_receipt.base_revision, *initial_revision);
    let v2_after = v2_session.export_snapshot();
    assert_eq!(v2_after.revision(), &v2_receipt.resulting_revision);
    assert_eq!(
        v2_after.document().entities[&EntityId::from("iron_sword")].fields
            [&FieldId::from("damage")],
        value(45.0)
    );
    assert_calculations_agree(&v2_session, fields);
}
