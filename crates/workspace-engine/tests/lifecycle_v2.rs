mod common;

use std::collections::BTreeMap;

use common::game_balance_document;
use tachiko_diff_engine::CanonicalDirectFact;
use tachiko_workspace_engine::{
    Document, Entity, Expression, FieldConstraint, FieldDefinition, FieldRef, FieldType,
    KeyedGroupedSumDefinition, KeyedGroupedSumDefinitionId, KeyedGroupedSumOrdersBinding,
    KeyedGroupedSumProductsBinding, Number, Schema, Value,
    patch_lifecycle::{
        ApprovalId, ApprovalRequest, AuthorizationAction, AuthorizationDomainId,
        AuthorizationPolicyVersion, DisclosureRequirement, DocumentScopeId, Grant, GrantId,
        GrantRequirement, MutationClass, OperationFamily, PatchLifecycle, PatchLifecycleError,
        PolicyMeaningId, PrincipalId, PrincipalKind, ProposalId, ProposalRequest,
        ScopedSemanticSubject, SemanticApiContract, SemanticCommand, SemanticPatchBody,
        SemanticPublicationAuthority, SemanticPublicationError, SemanticRevision, SemanticScope,
        TrustedInstant, V2ReceiptEvidence,
    },
};

fn revision(value: &str) -> SemanticRevision {
    SemanticRevision::from(value)
}

fn scope() -> DocumentScopeId {
    DocumentScopeId::from("game-occurrence")
}

fn subject(semantic_scope: SemanticScope) -> ScopedSemanticSubject {
    ScopedSemanticSubject::new(scope(), "game".into(), semantic_scope)
}

fn lifecycle(v2: bool) -> PatchLifecycle {
    let args = (
        AuthorizationDomainId::from("domain"),
        scope(),
        "game".into(),
        SemanticApiContract::from("semantic-v1"),
        AuthorizationPolicyVersion::from("policy-v1"),
        PolicyMeaningId::from("meaning-v1"),
    );
    let mut lifecycle = if v2 {
        PatchLifecycle::new_v2(args.0, args.1, args.2, args.3, args.4, args.5)
    } else {
        PatchLifecycle::new(args.0, args.1, args.2, args.3, args.4, args.5)
    };
    for (principal, kind) in [
        ("editor", PrincipalKind::Human),
        ("runner", PrincipalKind::Human),
        ("reviewer", PrincipalKind::Human),
        ("agent", PrincipalKind::Delegated),
        ("authority", PrincipalKind::Human),
    ] {
        lifecycle
            .register_principal(principal.into(), kind)
            .unwrap();
    }
    lifecycle
}

fn grant(
    lifecycle: &mut PatchLifecycle,
    grant_id: &str,
    principal: &str,
    requirements: Vec<GrantRequirement>,
) {
    lifecycle
        .provision_grant(Grant::new(
            grant_id.into(),
            "authority".into(),
            principal.into(),
            requirements,
            None,
        ))
        .unwrap();
}

fn query(family: OperationFamily) -> GrantRequirement {
    GrantRequirement::query(family, subject(SemanticScope::Document))
}

fn write(
    action: AuthorizationAction,
    family: OperationFamily,
    class: MutationClass,
    semantic_scope: SemanticScope,
) -> GrantRequirement {
    GrantRequirement::mutation(action, family, class, subject(semantic_scope)).unwrap()
}

fn propose_body(
    lifecycle: &mut PatchLifecycle,
    document: &Document,
    id: &str,
    body: SemanticPatchBody,
) -> Result<ProposalId, PatchLifecycleError> {
    propose_body_at(lifecycle, document, "r1", id, body)
}

fn propose_body_at(
    lifecycle: &mut PatchLifecycle,
    document: &Document,
    base_revision: &str,
    id: &str,
    body: SemanticPatchBody,
) -> Result<ProposalId, PatchLifecycleError> {
    let id = ProposalId::from(id);
    lifecycle.propose(
        &scope(),
        document,
        &revision(base_revision),
        ProposalRequest::new(id.clone(), revision(base_revision), body, "editor".into()),
        TrustedInstant::new(10),
    )?;
    Ok(id)
}

struct Host {
    document: tachiko_workspace_engine::Document,
    revision: SemanticRevision,
    publications: usize,
}

impl SemanticPublicationAuthority for Host {
    fn current_snapshot(
        &self,
    ) -> (
        DocumentScopeId,
        &tachiko_workspace_engine::Document,
        SemanticRevision,
    ) {
        (scope(), &self.document, self.revision.clone())
    }

    fn publish_if_current<A>(
        &mut self,
        expected_scope: &DocumentScopeId,
        expected_revision: &SemanticRevision,
        candidate: &tachiko_workspace_engine::Document,
        authorize: impl FnOnce(TrustedInstant) -> Option<A>,
    ) -> Result<
        (
            DocumentScopeId,
            &tachiko_workspace_engine::Document,
            SemanticRevision,
            A,
        ),
        SemanticPublicationError,
    > {
        self.publications += 1;
        if expected_scope != &scope() || expected_revision != &self.revision {
            return Err(SemanticPublicationError::Stale);
        }
        let authorization = authorize(TrustedInstant::new(11))
            .ok_or(SemanticPublicationError::AuthorizationDenied)?;
        if candidate == &self.document {
            return Err(SemanticPublicationError::NoChange);
        }
        self.document = candidate.clone();
        self.revision = revision(&format!("r{}", self.publications + 1));
        Ok((
            scope(),
            &self.document,
            self.revision.clone(),
            authorization,
        ))
    }
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "One constrained value edit ties query disclosures to the formula impacts preserved in the execution receipt."
)]
fn v2_value_edit_on_constrained_base_keeps_formula_impact_and_query_disclosure() {
    let mut document = game_balance_document("game", "Game");
    document
        .schemas
        .get_mut("weapons")
        .unwrap()
        .fields
        .get_mut("damage")
        .unwrap()
        .constraint = FieldConstraint::NumberInclusiveRange {
        min: Number::new(0.0).unwrap(),
        max: Number::new(50.0).unwrap(),
    };
    let mut lifecycle = PatchLifecycle::new_v2(
        AuthorizationDomainId::from("domain"),
        scope(),
        "game".into(),
        SemanticApiContract::from("semantic-v1"),
        AuthorizationPolicyVersion::from("policy-v1"),
        "meaning-v1".into(),
    );
    lifecycle
        .register_principal("editor".into(), PrincipalKind::Human)
        .unwrap();
    lifecycle
        .register_principal("authority".into(), PrincipalKind::Human)
        .unwrap();
    lifecycle
        .provision_grant(Grant::new(
            GrantId::from("editor-grant"),
            PrincipalId::from("authority"),
            PrincipalId::from("editor"),
            vec![
                GrantRequirement::query(
                    OperationFamily::SetFieldValue,
                    subject(SemanticScope::Document),
                ),
                GrantRequirement::mutation(
                    AuthorizationAction::Propose,
                    OperationFamily::SetFieldValue,
                    MutationClass::Value,
                    subject(SemanticScope::Document),
                )
                .unwrap(),
                GrantRequirement::mutation(
                    AuthorizationAction::Execute,
                    OperationFamily::SetFieldValue,
                    MutationClass::Value,
                    subject(SemanticScope::Document),
                )
                .unwrap(),
            ],
            None,
        ))
        .unwrap();

    let proposal_id = ProposalId::from("edit-damage");
    lifecycle
        .propose(
            &scope(),
            &document,
            &revision("r1"),
            ProposalRequest::new(
                proposal_id.clone(),
                revision("r1"),
                SemanticPatchBody::command(SemanticCommand::set_field_value(
                    FieldRef::new("iron_sword", "damage"),
                    Value::Number(Number::new(45.0).unwrap()),
                )),
                "editor".into(),
            ),
            TrustedInstant::new(10),
        )
        .unwrap();

    let preview = lifecycle
        .preview_v2(
            &scope(),
            &document,
            &revision("r1"),
            &proposal_id,
            &"editor".into(),
            TrustedInstant::new(10),
        )
        .unwrap();
    assert!(matches!(
        preview.delta.facts(),
        [CanonicalDirectFact::EntityFieldValueChanged { before, after, .. }]
            if before == &Value::Number(Number::new(36.0).unwrap())
                && after == &Value::Number(Number::new(45.0).unwrap())
    ));
    assert_eq!(preview.formula_impacts.len(), 1);
    assert_eq!(
        preview.formula_impacts[0].field,
        FieldRef::new("iron_sword", "dps")
    );
    assert_eq!(
        preview.formula_impacts[0].causes,
        [FieldRef::new("iron_sword", "damage")]
    );
    let query_disclosures = &preview.authorization_footprint.disclosure_requirements;
    for field in ["damage", "dps"] {
        assert!(query_disclosures.contains(&DisclosureRequirement {
            family: OperationFamily::SetFieldValue,
            scope: subject(SemanticScope::EntityField {
                entity: "iron_sword".into(),
                schema: "weapons".into(),
                field: field.into(),
            }),
        }));
    }

    let mut host = Host {
        document,
        revision: revision("r1"),
        publications: 0,
    };
    let receipt = lifecycle
        .execute_v2(
            &proposal_id,
            None,
            &"editor".into(),
            &mut host,
            TrustedInstant::new(10),
        )
        .unwrap();
    assert_eq!(receipt.formula_impacts, preview.formula_impacts);
    assert_eq!(receipt.delta().unwrap(), &preview.delta);
    assert_eq!(host.revision, revision("r2"));
    assert_eq!(
        host.document.entities["iron_sword"].fields["damage"],
        Value::Number(Number::new(45.0).unwrap())
    );
}

#[test]
fn execute_without_query_returns_redacted_receipt_but_keeps_full_trusted_evidence() {
    let document = game_balance_document("game", "Game");
    let mut lifecycle = lifecycle(true);
    let damage_scope = SemanticScope::SchemaField {
        schema: "weapons".into(),
        field: "damage".into(),
    };
    grant(
        &mut lifecycle,
        "editor-grant",
        "editor",
        vec![
            query(OperationFamily::SchemaFieldMutation),
            write(
                AuthorizationAction::Propose,
                OperationFamily::SchemaFieldMutation,
                MutationClass::Schema,
                damage_scope.clone(),
            ),
        ],
    );
    grant(
        &mut lifecycle,
        "runner-grant",
        "runner",
        vec![write(
            AuthorizationAction::Execute,
            OperationFamily::SchemaFieldMutation,
            MutationClass::Schema,
            damage_scope,
        )],
    );
    let proposal_id = propose_body(
        &mut lifecycle,
        &document,
        "redacted",
        SemanticPatchBody::command(SemanticCommand::SetFieldConstraint {
            schema: "weapons".into(),
            field: "damage".into(),
            constraint: FieldConstraint::NumberInclusiveRange {
                min: Number::new(0.0).unwrap(),
                max: Number::new(50.0).unwrap(),
            },
        }),
    )
    .unwrap();
    let mut host = Host {
        document,
        revision: revision("r1"),
        publications: 0,
    };

    let receipt = lifecycle
        .execute_v2(
            &proposal_id,
            None,
            &"runner".into(),
            &mut host,
            TrustedInstant::new(10),
        )
        .unwrap();

    assert!(matches!(receipt.evidence(), V2ReceiptEvidence::Redacted));
    assert!(matches!(
        receipt.delta(),
        Err(PatchLifecycleError::DisclosureDenied)
    ));
    assert_eq!(host.publications, 1);
    let trusted = &lifecycle.execution_receipts_v2()[0];
    assert!(matches!(
        trusted.evidence(),
        V2ReceiptEvidence::Disclosed(delta) if delta.facts().len() == 1
    ));
    assert_eq!(trusted.delta().unwrap().facts().len(), 1);
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "Both profile crossings verify the same invariant: preview and execution refuse without publication or receipts."
)]
fn wrong_profile_preview_and_execute_refuse_without_publication_or_fake_evidence() {
    let document = game_balance_document("game", "Game");
    let mut v2 = lifecycle(true);
    grant(
        &mut v2,
        "v2-editor",
        "editor",
        vec![
            query(OperationFamily::SchemaFieldMutation),
            write(
                AuthorizationAction::Propose,
                OperationFamily::SchemaFieldMutation,
                MutationClass::Schema,
                SemanticScope::Schema("weapons".into()),
            ),
            write(
                AuthorizationAction::Execute,
                OperationFamily::SchemaFieldMutation,
                MutationClass::Schema,
                SemanticScope::Schema("weapons".into()),
            ),
        ],
    );
    let v2_id = propose_body(
        &mut v2,
        &document,
        "v2-proposal",
        SemanticPatchBody::command(SemanticCommand::SetFieldConstraint {
            schema: "weapons".into(),
            field: "damage".into(),
            constraint: FieldConstraint::NumberInclusiveRange {
                min: Number::new(0.0).unwrap(),
                max: Number::new(50.0).unwrap(),
            },
        }),
    )
    .unwrap();
    let mut v2_host = Host {
        document: document.clone(),
        revision: revision("r1"),
        publications: 0,
    };
    assert!(matches!(
        v2.preview(
            &scope(),
            &document,
            &revision("r1"),
            &v2_id,
            &"editor".into(),
            TrustedInstant::new(10),
        ),
        Err(PatchLifecycleError::EvidenceProfileMismatch)
    ));
    assert!(matches!(
        v2.execute(
            &v2_id,
            None,
            &"editor".into(),
            &mut v2_host,
            TrustedInstant::new(10),
        ),
        Err(PatchLifecycleError::EvidenceProfileMismatch)
    ));
    assert_eq!(v2_host.publications, 0);
    assert_eq!(v2.execution_receipts(), []);
    assert_eq!(v2.execution_receipts_v2(), []);

    let mut v1 = lifecycle(false);
    grant(
        &mut v1,
        "v1-editor",
        "editor",
        vec![
            query(OperationFamily::SetFieldValue),
            write(
                AuthorizationAction::Propose,
                OperationFamily::SetFieldValue,
                MutationClass::Value,
                SemanticScope::Document,
            ),
            write(
                AuthorizationAction::Execute,
                OperationFamily::SetFieldValue,
                MutationClass::Value,
                SemanticScope::Document,
            ),
        ],
    );
    let v1_id = propose_body(
        &mut v1,
        &document,
        "v1-proposal",
        SemanticPatchBody::command(SemanticCommand::set_field_value(
            FieldRef::new("iron_sword", "damage"),
            Value::Number(Number::new(45.0).unwrap()),
        )),
    )
    .unwrap();
    let mut v1_host = Host {
        document: document.clone(),
        revision: revision("r1"),
        publications: 0,
    };
    assert!(matches!(
        v1.preview_v2(
            &scope(),
            &document,
            &revision("r1"),
            &v1_id,
            &"editor".into(),
            TrustedInstant::new(10),
        ),
        Err(PatchLifecycleError::EvidenceProfileMismatch)
    ));
    assert!(matches!(
        v1.execute_v2(
            &v1_id,
            None,
            &"editor".into(),
            &mut v1_host,
            TrustedInstant::new(10),
        ),
        Err(PatchLifecycleError::EvidenceProfileMismatch)
    ));
    assert_eq!(v1_host.publications, 0);
    assert_eq!(v1.execution_receipts(), []);
    assert_eq!(v1.execution_receipts_v2(), []);
}

#[test]
fn constraint_write_requires_schema_class_even_when_other_classes_are_granted() {
    let document = game_balance_document("game", "Game");
    for granted_class in [
        MutationClass::Value,
        MutationClass::Formula,
        MutationClass::Structure,
    ] {
        let mut lifecycle = lifecycle(true);
        grant(
            &mut lifecycle,
            "non-schema-editor",
            "editor",
            vec![
                query(OperationFamily::SchemaFieldMutation),
                write(
                    AuthorizationAction::Propose,
                    OperationFamily::SchemaFieldMutation,
                    granted_class,
                    SemanticScope::Schema("weapons".into()),
                ),
            ],
        );
        let error = propose_body(
            &mut lifecycle,
            &document,
            "wrong-mutation-class",
            SemanticPatchBody::command(SemanticCommand::SetFieldConstraint {
                schema: "weapons".into(),
                field: "damage".into(),
                constraint: FieldConstraint::NumberInclusiveRange {
                    min: Number::new(0.0).unwrap(),
                    max: Number::new(50.0).unwrap(),
                },
            }),
        )
        .unwrap_err();
        assert!(matches!(
            error,
            PatchLifecycleError::InsufficientCapability {
                action: AuthorizationAction::Propose
            }
        ));
    }
}

fn keyed_definition_document() -> Document {
    fn schema(id: &str, fields: &[(&str, FieldType)]) -> Schema {
        Schema {
            headerless: false,
            field_order: None,
            id: id.into(),
            key: id.into(),
            display_name: None,
            fields: fields
                .iter()
                .map(|(field_id, field_type)| {
                    (
                        (*field_id).into(),
                        FieldDefinition {
                            id: (*field_id).into(),
                            key: (*field_id).into(),
                            display_name: None,
                            number_format: None,
                            date_format: None,
                            field_type: field_type.clone(),
                            required: true,
                            constraint: FieldConstraint::None,
                        },
                    )
                })
                .collect(),
        }
    }

    let mut document = Document::empty("game", "Grouped summary");
    document.schemas.insert(
        "orders".into(),
        schema(
            "orders",
            &[
                ("product-key", FieldType::Text),
                ("quantity", FieldType::Number),
            ],
        ),
    );
    document.schemas.insert(
        "products".into(),
        schema(
            "products",
            &[
                ("product-key", FieldType::Text),
                ("category", FieldType::Text),
                ("price", FieldType::Number),
            ],
        ),
    );
    let id = KeyedGroupedSumDefinitionId::from("summary");
    document.keyed_grouped_sum_definitions.insert(
        id.clone(),
        KeyedGroupedSumDefinition {
            id,
            orders: KeyedGroupedSumOrdersBinding {
                schema: "orders".into(),
                lookup_key_field: "product-key".into(),
                quantity_field: "quantity".into(),
            },
            products: KeyedGroupedSumProductsBinding {
                schema: "products".into(),
                key_field: "product-key".into(),
                category_field: "category".into(),
                price_field: "price".into(),
            },
        },
    );
    document
}

#[test]
fn formula_impact_query_covers_unchanged_calculation_operands() {
    let mut document = game_balance_document("game", "Game");
    document
        .schemas
        .get_mut("weapons")
        .unwrap()
        .fields
        .get_mut("damage")
        .unwrap()
        .constraint = FieldConstraint::NumberInclusiveRange {
        min: Number::new(0.0).unwrap(),
        max: Number::new(50.0).unwrap(),
    };

    let mut lifecycle = lifecycle(true);
    let family = OperationFamily::SetFieldValue;
    let value_scope = SemanticScope::Document;
    grant(
        &mut lifecycle,
        "narrow-impact-query",
        "editor",
        vec![
            GrantRequirement::query(
                family,
                subject(SemanticScope::EntityField {
                    entity: "iron_sword".into(),
                    schema: "weapons".into(),
                    field: "damage".into(),
                }),
            ),
            GrantRequirement::query(
                family,
                subject(SemanticScope::EntityField {
                    entity: "iron_sword".into(),
                    schema: "weapons".into(),
                    field: "dps".into(),
                }),
            ),
            write(
                AuthorizationAction::Propose,
                family,
                MutationClass::Value,
                value_scope.clone(),
            ),
            write(
                AuthorizationAction::Execute,
                family,
                MutationClass::Value,
                value_scope,
            ),
        ],
    );
    let proposal_id = propose_body(
        &mut lifecycle,
        &document,
        "formula-impact-dependency-review",
        SemanticPatchBody::command(SemanticCommand::set_field_value(
            FieldRef::new("iron_sword", "damage"),
            Value::Number(Number::new(45.0).unwrap()),
        )),
    )
    .unwrap();

    assert!(matches!(
        lifecycle.preview_v2(
            &scope(),
            &document,
            &revision("r1"),
            &proposal_id,
            &"editor".into(),
            TrustedInstant::new(10),
        ),
        Err(PatchLifecycleError::DisclosureDenied)
    ));
    grant(
        &mut lifecycle,
        "unchanged-operand-query",
        "editor",
        vec![GrantRequirement::query(
            family,
            subject(SemanticScope::EntityField {
                entity: "iron_sword".into(),
                schema: "weapons".into(),
                field: "attack_interval".into(),
            }),
        )],
    );
    let preview = lifecycle
        .preview_v2(
            &scope(),
            &document,
            &revision("r1"),
            &proposal_id,
            &"editor".into(),
            TrustedInstant::new(10),
        )
        .unwrap();
    assert_eq!(preview.formula_impacts.len(), 1);
    assert_eq!(
        preview.formula_impacts[0].field,
        FieldRef::new("iron_sword", "dps")
    );
}

#[test]
fn frozen_v1_rejects_constraint_inside_keyed_definition_batch() {
    let document = keyed_definition_document();
    let mut lifecycle = lifecycle(false);
    grant(
        &mut lifecycle,
        "mixed-batch-editor",
        "editor",
        vec![
            query(OperationFamily::SchemaFieldMutation),
            query(OperationFamily::KeyedGroupedSumDefinition),
            write(
                AuthorizationAction::Propose,
                OperationFamily::SchemaFieldMutation,
                MutationClass::Schema,
                SemanticScope::Schema("orders".into()),
            ),
            write(
                AuthorizationAction::Propose,
                OperationFamily::KeyedGroupedSumDefinition,
                MutationClass::Structure,
                SemanticScope::Document,
            ),
            write(
                AuthorizationAction::Propose,
                OperationFamily::KeyedGroupedSumDefinition,
                MutationClass::Destructive,
                SemanticScope::Document,
            ),
        ],
    );
    let result = propose_body(
        &mut lifecycle,
        &document,
        "frozen-v1-mixed-batch",
        SemanticPatchBody::atomic_batch(vec![
            SemanticCommand::SetFieldConstraint {
                schema: "orders".into(),
                field: "quantity".into(),
                constraint: FieldConstraint::NumberInclusiveRange {
                    min: Number::new(0.0).unwrap(),
                    max: Number::new(10.0).unwrap(),
                },
            },
            SemanticCommand::RemoveKeyedGroupedSumDefinition {
                definition: "summary".into(),
            },
        ])
        .unwrap(),
    );
    assert!(
        result.is_err(),
        "frozen v1 must not issue a constraint batch"
    );
}

#[test]
fn frozen_v1_rejects_keyed_definition_edit_on_constrained_document() {
    let mut document = keyed_definition_document();
    document
        .schemas
        .get_mut("orders")
        .unwrap()
        .fields
        .get_mut("quantity")
        .unwrap()
        .constraint = FieldConstraint::NumberInclusiveRange {
        min: Number::new(0.0).unwrap(),
        max: Number::new(10.0).unwrap(),
    };
    let mut lifecycle = lifecycle(false);
    grant(
        &mut lifecycle,
        "keyed-editor",
        "editor",
        vec![
            query(OperationFamily::KeyedGroupedSumDefinition),
            write(
                AuthorizationAction::Propose,
                OperationFamily::KeyedGroupedSumDefinition,
                MutationClass::Structure,
                SemanticScope::Document,
            ),
            write(
                AuthorizationAction::Propose,
                OperationFamily::KeyedGroupedSumDefinition,
                MutationClass::Destructive,
                SemanticScope::Document,
            ),
        ],
    );
    let result = propose_body(
        &mut lifecycle,
        &document,
        "frozen-v1-constrained-keyed",
        SemanticPatchBody::command(SemanticCommand::RemoveKeyedGroupedSumDefinition {
            definition: "summary".into(),
        }),
    );
    assert!(
        result.is_err(),
        "frozen v1 must refuse a constrained base even without a constraint command"
    );
}

#[test]
fn v2_keyed_definition_change_is_admitted() {
    let document = keyed_definition_document();
    let mut lifecycle = lifecycle(true);
    grant(
        &mut lifecycle,
        "summary-editor",
        "editor",
        vec![
            query(OperationFamily::KeyedGroupedSumDefinition),
            write(
                AuthorizationAction::Propose,
                OperationFamily::KeyedGroupedSumDefinition,
                MutationClass::Structure,
                SemanticScope::Document,
            ),
            write(
                AuthorizationAction::Propose,
                OperationFamily::KeyedGroupedSumDefinition,
                MutationClass::Destructive,
                SemanticScope::Document,
            ),
        ],
    );
    let _proposal = propose_body(
        &mut lifecycle,
        &document,
        "remove-summary",
        SemanticPatchBody::command(SemanticCommand::RemoveKeyedGroupedSumDefinition {
            definition: "summary".into(),
        }),
    )
    .unwrap();
    assert_eq!(lifecycle.execution_receipts_v2(), []);
}

#[test]
fn global_formula_calculation_failure_blocks_constraint_tightening() {
    let mut document = game_balance_document("game", "Game");
    document
        .entities
        .get_mut("iron_sword")
        .unwrap()
        .fields
        .insert(
            "attack_interval".into(),
            Value::Number(Number::new(0.0).unwrap()),
        );
    let original = document.clone();
    let mut lifecycle = lifecycle(true);
    grant(
        &mut lifecycle,
        "constraint-editor",
        "editor",
        vec![
            query(OperationFamily::SchemaFieldMutation),
            write(
                AuthorizationAction::Propose,
                OperationFamily::SchemaFieldMutation,
                MutationClass::Schema,
                SemanticScope::Schema("weapons".into()),
            ),
        ],
    );

    let error = propose_body(
        &mut lifecycle,
        &document,
        "tighten-with-invalid-calculation",
        SemanticPatchBody::command(SemanticCommand::SetFieldConstraint {
            schema: "weapons".into(),
            field: "damage".into(),
            constraint: FieldConstraint::NumberInclusiveRange {
                min: Number::new(0.0).unwrap(),
                max: Number::new(50.0).unwrap(),
            },
        }),
    )
    .unwrap_err();

    assert!(matches!(
        error,
        PatchLifecycleError::ValidationFailed { .. }
    ));
    assert_eq!(document, original);
    assert_eq!(lifecycle.execution_receipts_v2(), []);
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "One constrained lifecycle compares complete preview and receipt facts through successive entity and schema publications."
)]
fn v2_entity_and_schema_commands_publish_complete_facts_on_constrained_base() {
    let mut document = game_balance_document("game", "Game");
    document
        .schemas
        .get_mut("weapons")
        .unwrap()
        .fields
        .get_mut("damage")
        .unwrap()
        .constraint = FieldConstraint::NumberInclusiveRange {
        min: Number::new(0.0).unwrap(),
        max: Number::new(50.0).unwrap(),
    };
    let mut lifecycle = lifecycle(true);
    let damage_scope = SemanticScope::SchemaField {
        schema: "weapons".into(),
        field: "damage".into(),
    };
    grant(
        &mut lifecycle,
        "ordinary-command-editor",
        "editor",
        vec![
            query(OperationFamily::AppendEntity),
            write(
                AuthorizationAction::Propose,
                OperationFamily::AppendEntity,
                MutationClass::Structure,
                SemanticScope::Schema("weapons".into()),
            ),
            write(
                AuthorizationAction::Propose,
                OperationFamily::AppendEntity,
                MutationClass::Formula,
                SemanticScope::Schema("weapons".into()),
            ),
            write(
                AuthorizationAction::Execute,
                OperationFamily::AppendEntity,
                MutationClass::Structure,
                SemanticScope::Schema("weapons".into()),
            ),
            write(
                AuthorizationAction::Execute,
                OperationFamily::AppendEntity,
                MutationClass::Formula,
                SemanticScope::Schema("weapons".into()),
            ),
            query(OperationFamily::SchemaFieldMutation),
            write(
                AuthorizationAction::Propose,
                OperationFamily::SchemaFieldMutation,
                MutationClass::Schema,
                damage_scope.clone(),
            ),
            write(
                AuthorizationAction::Execute,
                OperationFamily::SchemaFieldMutation,
                MutationClass::Schema,
                damage_scope,
            ),
        ],
    );
    let mut host = Host {
        document: document.clone(),
        revision: revision("r1"),
        publications: 0,
    };

    let mut appended = host.document.entities["iron_sword"].clone();
    appended.id = "steel_sword".into();
    appended.key = "steel_sword".into();
    appended.fields.insert(
        "dps".into(),
        Value::Formula(Expression::Reference(FieldRef::new(
            "steel_sword",
            "damage",
        ))),
    );
    let entity_id = propose_body_at(
        &mut lifecycle,
        &host.document,
        "r1",
        "append-steel-sword",
        SemanticPatchBody::command(SemanticCommand::AppendEntity { entity: appended }),
    )
    .unwrap();
    let entity_preview = lifecycle
        .preview_v2(
            &scope(),
            &host.document,
            &revision("r1"),
            &entity_id,
            &"editor".into(),
            TrustedInstant::new(10),
        )
        .unwrap();
    assert!(matches!(
        entity_preview.delta.facts(),
        [CanonicalDirectFact::EntityCreated { entity, definition }]
            if entity.as_str() == "steel_sword"
                && definition.schema.as_str() == "weapons"
                && definition.fields["damage"] == Value::Number(Number::new(36.0).unwrap())
    ));
    let entity_receipt = lifecycle
        .execute_v2(
            &entity_id,
            None,
            &"editor".into(),
            &mut host,
            TrustedInstant::new(10),
        )
        .unwrap();
    assert_eq!(entity_receipt.delta().unwrap(), &entity_preview.delta);
    assert!(host.document.entities.contains_key("steel_sword"));
    assert_eq!(host.revision, revision("r2"));

    let schema_id = propose_body_at(
        &mut lifecycle,
        &host.document,
        "r2",
        "rename-damage-field",
        SemanticPatchBody::command(SemanticCommand::RenameSchemaField {
            schema: "weapons".into(),
            field: "damage".into(),
            key: "power".into(),
        }),
    )
    .unwrap();
    let schema_preview = lifecycle
        .preview_v2(
            &scope(),
            &host.document,
            &revision("r2"),
            &schema_id,
            &"editor".into(),
            TrustedInstant::new(10),
        )
        .unwrap();
    assert!(matches!(
        schema_preview.delta.facts(),
        [CanonicalDirectFact::SchemaFieldKeyChanged { schema, field, before, after }]
            if schema.as_str() == "weapons" && field.as_str() == "damage"
                && before.as_str() == "damage" && after.as_str() == "power"
    ));
    let schema_receipt = lifecycle
        .execute_v2(
            &schema_id,
            None,
            &"editor".into(),
            &mut host,
            TrustedInstant::new(10),
        )
        .unwrap();
    assert_eq!(schema_receipt.delta().unwrap(), &schema_preview.delta);
    assert_eq!(host.revision, revision("r3"));
    assert_eq!(host.publications, 2);
    assert_eq!(
        host.document.schemas["weapons"].fields["damage"].constraint,
        FieldConstraint::NumberInclusiveRange {
            min: Number::new(0.0).unwrap(),
            max: Number::new(50.0).unwrap(),
        }
    );
    assert_eq!(
        host.document.schemas["weapons"].fields["damage"]
            .key
            .as_str(),
        "power"
    );
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "One atomic candidate ties stable per-instance ordering to stored values and calculated results before and after the change."
)]
fn constraint_review_tracks_candidate_values_formula_results_and_stable_order() {
    let mut document = game_balance_document("game", "Game");
    document.entities.insert(
        "a_item".into(),
        Entity {
            rank: None,
            id: "a_item".into(),
            key: "a_item".into(),
            schema: "weapons".into(),
            fields: {
                let mut fields = document.entities["iron_sword"].fields.clone();
                fields.insert("damage".into(), Value::Number(Number::new(5.0).unwrap()));
                fields
            },
        },
    );
    let mut formula_entity = document.entities["iron_sword"].clone();
    formula_entity.id = "formula_damage".into();
    formula_entity.key = "formula_damage".into();
    formula_entity.fields.insert(
        "damage".into(),
        Value::Formula(Expression::Reference(FieldRef::new("iron_sword", "damage"))),
    );
    document
        .entities
        .insert(formula_entity.id.clone(), formula_entity);
    document.entities.insert(
        "z_item".into(),
        Entity {
            rank: None,
            id: "z_item".into(),
            key: "z_item".into(),
            schema: "weapons".into(),
            fields: {
                let mut fields = document.entities["iron_sword"].fields.clone();
                fields.insert("damage".into(), Value::Number(Number::new(45.0).unwrap()));
                fields
            },
        },
    );
    let mut lifecycle = lifecycle(true);
    let damage_scope = SemanticScope::SchemaField {
        schema: "weapons".into(),
        field: "damage".into(),
    };
    grant(
        &mut lifecycle,
        "review-editor",
        "editor",
        vec![
            query(OperationFamily::SetFieldValue),
            query(OperationFamily::SchemaFieldMutation),
            write(
                AuthorizationAction::Propose,
                OperationFamily::SetFieldValue,
                MutationClass::Value,
                SemanticScope::Document,
            ),
            write(
                AuthorizationAction::Execute,
                OperationFamily::SetFieldValue,
                MutationClass::Value,
                SemanticScope::Document,
            ),
            write(
                AuthorizationAction::Propose,
                OperationFamily::SchemaFieldMutation,
                MutationClass::Schema,
                damage_scope.clone(),
            ),
            write(
                AuthorizationAction::Execute,
                OperationFamily::SchemaFieldMutation,
                MutationClass::Schema,
                damage_scope,
            ),
        ],
    );
    let body = SemanticPatchBody::atomic_batch(vec![
        SemanticCommand::set_field_value(
            FieldRef::new("iron_sword", "damage"),
            Value::Number(Number::new(40.0).unwrap()),
        ),
        SemanticCommand::SetFieldConstraint {
            schema: "weapons".into(),
            field: "damage".into(),
            constraint: FieldConstraint::NumberInclusiveRange {
                min: Number::new(0.0).unwrap(),
                max: Number::new(50.0).unwrap(),
            },
        },
    ])
    .unwrap();
    let proposal_id = propose_body(&mut lifecycle, &document, "candidate-review", body).unwrap();

    let preview = lifecycle
        .preview_v2(
            &scope(),
            &document,
            &revision("r1"),
            &proposal_id,
            &"editor".into(),
            TrustedInstant::new(10),
        )
        .unwrap();

    assert_eq!(preview.constraint_reviews.len(), 1);
    let review = &preview.constraint_reviews[0];
    let ordered = ["a_item", "formula_damage", "iron_sword", "z_item"];
    assert_eq!(
        review
            .before
            .iter()
            .map(|value| value.field.entity.as_str())
            .collect::<Vec<_>>(),
        ordered
    );
    assert_eq!(
        review
            .after
            .iter()
            .map(|value| value.field.entity.as_str())
            .collect::<Vec<_>>(),
        ordered
    );
    let before_formula = &review.before[1];
    let after_formula = &review.after[1];
    assert_eq!(
        before_formula.stored,
        Value::Formula(Expression::Reference(FieldRef::new("iron_sword", "damage")))
    );
    assert_eq!(
        before_formula.calculated_number,
        Some(Number::new(36.0).unwrap())
    );
    assert_eq!(after_formula.stored, before_formula.stored);
    assert_eq!(
        after_formula.calculated_number,
        Some(Number::new(40.0).unwrap())
    );
    assert_eq!(
        review.before[2].stored,
        Value::Number(Number::new(36.0).unwrap())
    );
    assert_eq!(
        review.after[2].stored,
        Value::Number(Number::new(40.0).unwrap())
    );
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "One constraint review compares refusal with direct query grants to successful disclosure after granting transitive dependencies."
)]
fn constraint_review_requires_transitive_formula_dependency_query() {
    let mut document = game_balance_document("game", "Game");
    let mut fields = document.schemas["weapons"].fields.clone();
    for field in ["middle", "secret"] {
        fields.insert(
            field.into(),
            FieldDefinition {
                id: field.into(),
                key: field.into(),
                display_name: None,
                number_format: None,
                date_format: None,
                field_type: FieldType::Number,
                required: false,
                constraint: FieldConstraint::None,
            },
        );
    }
    document.schemas.get_mut("weapons").unwrap().fields = fields;
    document
        .entities
        .get_mut("iron_sword")
        .unwrap()
        .fields
        .insert("secret".into(), Value::Number(Number::new(41.0).unwrap()));

    let mut intermediate = document.entities["iron_sword"].clone();
    intermediate.id = "intermediate".into();
    intermediate.key = "intermediate_item".into();
    intermediate.fields.insert(
        "middle".into(),
        Value::Formula(Expression::Reference(FieldRef::new("iron_sword", "secret"))),
    );
    document
        .entities
        .insert(intermediate.id.clone(), intermediate);

    let mut formula = document.entities["iron_sword"].clone();
    formula.id = "formula_review".into();
    formula.key = "formula_review_item".into();
    formula.fields.insert(
        "damage".into(),
        Value::Formula(Expression::Reference(FieldRef::new(
            "intermediate",
            "middle",
        ))),
    );
    document.entities.insert(formula.id.clone(), formula);

    let mut lifecycle = lifecycle(true);
    let target = SemanticScope::SchemaField {
        schema: "weapons".into(),
        field: "damage".into(),
    };
    grant(
        &mut lifecycle,
        "target-and-intermediate-query",
        "editor",
        vec![
            GrantRequirement::query(
                OperationFamily::SchemaFieldMutation,
                subject(target.clone()),
            ),
            GrantRequirement::query(
                OperationFamily::SchemaFieldMutation,
                subject(SemanticScope::EntityField {
                    entity: "intermediate".into(),
                    schema: "weapons".into(),
                    field: "middle".into(),
                }),
            ),
            write(
                AuthorizationAction::Propose,
                OperationFamily::SchemaFieldMutation,
                MutationClass::Schema,
                target.clone(),
            ),
            write(
                AuthorizationAction::Execute,
                OperationFamily::SchemaFieldMutation,
                MutationClass::Schema,
                target,
            ),
        ],
    );
    grant(
        &mut lifecycle,
        "proposal-read",
        "editor",
        vec![query(OperationFamily::SchemaFieldMutation)],
    );
    let proposal_id = propose_body(
        &mut lifecycle,
        &document,
        "transitive-constraint-review",
        SemanticPatchBody::command(SemanticCommand::SetFieldConstraint {
            schema: "weapons".into(),
            field: "damage".into(),
            constraint: FieldConstraint::NumberInclusiveRange {
                min: Number::new(0.0).unwrap(),
                max: Number::new(50.0).unwrap(),
            },
        }),
    )
    .unwrap();

    lifecycle
        .revoke_grant(&GrantId::from("proposal-read"))
        .unwrap();
    assert!(matches!(
        lifecycle.preview_v2(
            &scope(),
            &document,
            &revision("r1"),
            &proposal_id,
            &"editor".into(),
            TrustedInstant::new(10),
        ),
        Err(PatchLifecycleError::DisclosureDenied)
    ));
    grant(
        &mut lifecycle,
        "terminal-dependency-query",
        "editor",
        vec![GrantRequirement::query(
            OperationFamily::SchemaFieldMutation,
            subject(SemanticScope::EntityField {
                entity: "iron_sword".into(),
                schema: "weapons".into(),
                field: "secret".into(),
            }),
        )],
    );
    let preview = lifecycle
        .preview_v2(
            &scope(),
            &document,
            &revision("r1"),
            &proposal_id,
            &"editor".into(),
            TrustedInstant::new(10),
        )
        .unwrap();
    assert_eq!(
        preview.constraint_reviews[0]
            .before
            .iter()
            .find(|value| value.field == FieldRef::new("formula_review", "damage"))
            .unwrap()
            .calculated_number,
        Some(Number::new(41.0).unwrap()),
    );
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "One text constraint preview checks entity order and the absence of calculated numbers across the before and after evidence."
)]
fn text_constraint_review_marks_nonnumeric_instances_without_calculation() {
    let mut document = Document::empty("game", "Text constraints");
    document.schemas.insert(
        "items".into(),
        Schema {
            headerless: false,
            field_order: None,
            id: "items".into(),
            key: "items".into(),
            display_name: None,
            fields: [(
                "label".into(),
                FieldDefinition {
                    id: "label".into(),
                    key: "label".into(),
                    display_name: None,
                    number_format: None,
                    date_format: None,
                    field_type: FieldType::Text,
                    required: true,
                    constraint: FieldConstraint::None,
                },
            )]
            .into(),
        },
    );
    for (id, label) in [("z_item", "beta"), ("a_item", "alpha")] {
        document.entities.insert(
            id.into(),
            Entity {
                rank: None,
                id: id.into(),
                key: id.into(),
                schema: "items".into(),
                fields: [("label".into(), Value::Text(label.into()))].into(),
            },
        );
    }
    let mut lifecycle = lifecycle(true);
    let label_scope = SemanticScope::SchemaField {
        schema: "items".into(),
        field: "label".into(),
    };
    grant(
        &mut lifecycle,
        "text-review-editor",
        "editor",
        vec![
            query(OperationFamily::SchemaFieldMutation),
            write(
                AuthorizationAction::Propose,
                OperationFamily::SchemaFieldMutation,
                MutationClass::Schema,
                label_scope.clone(),
            ),
            write(
                AuthorizationAction::Execute,
                OperationFamily::SchemaFieldMutation,
                MutationClass::Schema,
                label_scope,
            ),
        ],
    );
    let proposal_id = propose_body(
        &mut lifecycle,
        &document,
        "text-review",
        SemanticPatchBody::command(SemanticCommand::SetFieldConstraint {
            schema: "items".into(),
            field: "label".into(),
            constraint: FieldConstraint::TextLiteralSet {
                values: vec!["alpha".into(), "beta".into()],
            },
        }),
    )
    .unwrap();

    let preview = lifecycle
        .preview_v2(
            &scope(),
            &document,
            &revision("r1"),
            &proposal_id,
            &"editor".into(),
            TrustedInstant::new(10),
        )
        .unwrap();

    let review = &preview.constraint_reviews[0];
    assert_eq!(
        review
            .before
            .iter()
            .map(|value| value.field.entity.as_str())
            .collect::<Vec<_>>(),
        ["a_item", "z_item"]
    );
    assert!(
        review
            .before
            .iter()
            .chain(&review.after)
            .all(|value| value.calculated_number.is_none())
    );
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "One lifecycle ties eligibility for review credit and approval to prior disclosure of the constraint evidence."
)]
fn constraint_review_requires_disclosure_before_review_credit() {
    let document = game_balance_document("game", "Game");
    let mut lifecycle = lifecycle(true);
    let damage_scope = SemanticScope::SchemaField {
        schema: "weapons".into(),
        field: "damage".into(),
    };
    grant(
        &mut lifecycle,
        "delegated-proposer",
        "agent",
        vec![
            query(OperationFamily::SchemaFieldMutation),
            write(
                AuthorizationAction::Propose,
                OperationFamily::SchemaFieldMutation,
                MutationClass::Schema,
                damage_scope.clone(),
            ),
        ],
    );
    grant(
        &mut lifecycle,
        "reviewer-disclosure-and-approval",
        "reviewer",
        vec![
            query(OperationFamily::SchemaFieldMutation),
            write(
                AuthorizationAction::Approve,
                OperationFamily::SchemaFieldMutation,
                MutationClass::Schema,
                damage_scope,
            ),
        ],
    );
    grant(
        &mut lifecycle,
        "editor-execution",
        "editor",
        vec![write(
            AuthorizationAction::Execute,
            OperationFamily::SchemaFieldMutation,
            MutationClass::Schema,
            SemanticScope::SchemaField {
                schema: "weapons".into(),
                field: "damage".into(),
            },
        )],
    );

    let proposal_id = ProposalId::from("delegated-constraint");
    lifecycle
        .propose(
            &scope(),
            &document,
            &revision("r1"),
            ProposalRequest::new(
                proposal_id.clone(),
                revision("r1"),
                SemanticPatchBody::command(SemanticCommand::SetFieldConstraint {
                    schema: "weapons".into(),
                    field: "damage".into(),
                    constraint: FieldConstraint::NumberInclusiveRange {
                        min: Number::new(0.0).unwrap(),
                        max: Number::new(50.0).unwrap(),
                    },
                }),
                "agent".into(),
            ),
            TrustedInstant::new(10),
        )
        .unwrap();

    let approval = |id: &str| {
        ApprovalRequest::new(
            ApprovalId::from(id),
            proposal_id.clone(),
            "reviewer".into(),
            "editor".into(),
            TrustedInstant::new(20),
        )
    };
    assert!(matches!(
        lifecycle.approve(
            &scope(),
            &document,
            &revision("r1"),
            approval("before-review"),
            TrustedInstant::new(10),
        ),
        Err(PatchLifecycleError::ReviewRequired)
    ));
    assert!(matches!(
        lifecycle.preview_v2(
            &scope(),
            &document,
            &revision("r1"),
            &proposal_id,
            &"runner".into(),
            TrustedInstant::new(10),
        ),
        Err(PatchLifecycleError::DisclosureDenied)
    ));
    assert!(matches!(
        lifecycle.approve(
            &scope(),
            &document,
            &revision("r1"),
            approval("after-refused-preview"),
            TrustedInstant::new(10),
        ),
        Err(PatchLifecycleError::ReviewRequired)
    ));

    let preview = lifecycle
        .preview_v2(
            &scope(),
            &document,
            &revision("r1"),
            &proposal_id,
            &"reviewer".into(),
            TrustedInstant::new(10),
        )
        .unwrap();
    assert_eq!(preview.constraint_reviews.len(), 1);
    lifecycle
        .approve(
            &scope(),
            &document,
            &revision("r1"),
            approval("after-review"),
            TrustedInstant::new(10),
        )
        .unwrap();
}

fn single_item_document() -> Document {
    let amount = FieldDefinition {
        id: "amount".into(),
        key: "amount".into(),
        display_name: None,
        field_type: FieldType::Number,
        required: true,
        constraint: FieldConstraint::None,
        number_format: None,
        date_format: None,
    };
    let mut document = Document::empty("game", "One column");
    document.schemas.insert(
        "items".into(),
        Schema {
            headerless: false,
            field_order: None,
            id: "items".into(),
            key: "items".into(),
            display_name: None,
            fields: BTreeMap::from([("amount".into(), amount)]),
        },
    );
    document.entities.insert(
        "item".into(),
        Entity {
            rank: None,
            id: "item".into(),
            key: "item".into(),
            schema: "items".into(),
            fields: BTreeMap::from([("amount".into(), Value::Number(Number::new(3.0).unwrap()))]),
        },
    );
    document
}

fn schema_field_editor(lifecycle: &mut PatchLifecycle) {
    let mut requirements = vec![query(OperationFamily::SchemaFieldMutation)];
    for action in [AuthorizationAction::Propose, AuthorizationAction::Execute] {
        for class in [
            MutationClass::Structure,
            MutationClass::Schema,
            MutationClass::Destructive,
        ] {
            for field in ["amount", "label"] {
                requirements.push(write(
                    action,
                    OperationFamily::SchemaFieldMutation,
                    class,
                    SemanticScope::SchemaField {
                        schema: "items".into(),
                        field: field.into(),
                    },
                ));
            }
        }
    }
    grant(lifecycle, "schema-field-editor", "editor", requirements);
}

fn amount_definition(document: &Document) -> FieldDefinition {
    document.schemas["items"].fields["amount"].clone()
}

#[test]
fn v2_batch_replacing_a_field_definition_under_one_id_publishes_as_a_type_change() {
    let document = single_item_document();
    let before = amount_definition(&document);
    let mut after = before.clone();
    after.field_type = FieldType::Text;
    let mut lifecycle = lifecycle(true);
    schema_field_editor(&mut lifecycle);
    let mut host = Host {
        document: document.clone(),
        revision: revision("r1"),
        publications: 0,
    };

    let body = SemanticPatchBody::atomic_batch(vec![
        SemanticCommand::RemoveSchemaField {
            schema: "items".into(),
            field: before,
            values: BTreeMap::from([("item".into(), Value::Number(Number::new(3.0).unwrap()))]),
        },
        SemanticCommand::AppendSchemaField {
            schema: "items".into(),
            field: after,
            values: BTreeMap::from([("item".into(), Value::Text("3".into()))]),
        },
    ])
    .unwrap();
    let id = propose_body(&mut lifecycle, &host.document, "replace-amount", body).unwrap();
    let preview = lifecycle
        .preview_v2(
            &scope(),
            &host.document,
            &revision("r1"),
            &id,
            &"editor".into(),
            TrustedInstant::new(10),
        )
        .unwrap();
    assert!(preview.delta.facts().iter().any(|fact| matches!(
        fact,
        CanonicalDirectFact::SchemaFieldTypeChanged { schema, field, before: was, after: now }
            if schema.as_str() == "items"
                && field.as_str() == "amount"
                && *was == FieldType::Number
                && *now == FieldType::Text
    )));

    let receipt = lifecycle
        .execute_v2(
            &id,
            None,
            &"editor".into(),
            &mut host,
            TrustedInstant::new(10),
        )
        .unwrap();
    assert_eq!(receipt.delta().unwrap(), &preview.delta);
    assert_eq!(host.publications, 1);
    assert_eq!(host.revision, revision("r2"));
    assert_eq!(
        host.document.schemas["items"].fields["amount"].field_type,
        FieldType::Text
    );
    assert_eq!(
        host.document.entities["item"].fields["amount"],
        Value::Text("3".into())
    );
}

#[test]
fn v2_batch_removing_one_field_and_appending_another_keeps_its_existing_admission() {
    let document = single_item_document();
    let before = amount_definition(&document);
    let added = FieldDefinition {
        id: "label".into(),
        key: "label".into(),
        display_name: None,
        field_type: FieldType::Text,
        required: true,
        constraint: FieldConstraint::None,
        number_format: None,
        date_format: None,
    };
    let mut lifecycle = lifecycle(true);
    schema_field_editor(&mut lifecycle);
    let mut host = Host {
        document: document.clone(),
        revision: revision("r1"),
        publications: 0,
    };

    let body = SemanticPatchBody::atomic_batch(vec![
        SemanticCommand::RemoveSchemaField {
            schema: "items".into(),
            field: before,
            values: BTreeMap::from([("item".into(), Value::Number(Number::new(3.0).unwrap()))]),
        },
        SemanticCommand::AppendSchemaField {
            schema: "items".into(),
            field: added,
            values: BTreeMap::from([("item".into(), Value::Text("sword".into()))]),
        },
    ])
    .unwrap();
    let id = propose_body(
        &mut lifecycle,
        &host.document,
        "swap-amount-for-label",
        body,
    )
    .unwrap();
    let preview = lifecycle
        .preview_v2(
            &scope(),
            &host.document,
            &revision("r1"),
            &id,
            &"editor".into(),
            TrustedInstant::new(10),
        )
        .unwrap();
    assert!(preview.delta.facts().iter().any(|fact| matches!(
        fact,
        CanonicalDirectFact::SchemaFieldDeleted { schema, field, .. }
            if schema.as_str() == "items" && field.as_str() == "amount"
    )));
    assert!(preview.delta.facts().iter().any(|fact| matches!(
        fact,
        CanonicalDirectFact::SchemaFieldCreated { schema, field, .. }
            if schema.as_str() == "items" && field.as_str() == "label"
    )));
    assert!(
        !preview
            .delta
            .facts()
            .iter()
            .any(|fact| matches!(fact, CanonicalDirectFact::SchemaFieldTypeChanged { .. }))
    );

    let receipt = lifecycle
        .execute_v2(
            &id,
            None,
            &"editor".into(),
            &mut host,
            TrustedInstant::new(10),
        )
        .unwrap();
    assert_eq!(receipt.delta().unwrap(), &preview.delta);
    assert_eq!(host.publications, 1);
    assert_eq!(host.revision, revision("r2"));
    assert!(!host.document.schemas["items"].fields.contains_key("amount"));
    assert_eq!(
        host.document.schemas["items"].fields["label"].field_type,
        FieldType::Text
    );
    assert_eq!(
        host.document.entities["item"].fields["label"],
        Value::Text("sword".into())
    );
}

#[path = "lifecycle_v2/retained_excel.rs"]
mod retained_excel;

#[path = "lifecycle_v2/retained_excel_delivery.rs"]
mod retained_excel_delivery;
