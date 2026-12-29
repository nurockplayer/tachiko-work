//! Delivery-agent coverage for #1438: projection, binding and refusals.
use super::*;
use tachiko_diff_engine::RetainedSourceStatus;
use tachiko_workspace_engine::{
    FieldAddress, WorkspaceError,
    resident_session::{ResidentWorkspaceSession, TrustedPublicationTimeSource},
    set_scalar, validate_field_value_suggestion,
};

const FAMILY: OperationFamily = OperationFamily::SetFieldValue;

fn cell(field: &str) -> FieldRef {
    FieldRef::new("iron_sword", field)
}

fn number(value: f64) -> Value {
    Value::Number(Number::new(value).unwrap())
}

fn marked(source: &str) -> Document {
    let mut document = game_balance_document("game", "Game");
    let weapons = document.schemas.get_mut("weapons").unwrap();
    weapons.fields.get_mut("price").unwrap().required = false;
    document.retained_excel_formulas = BTreeMap::from([
        (cell("damage"), source.to_owned()),
        (cell("price"), "PRIVATE_NEIGHBOR()".to_owned()),
    ]);
    document
}

fn same_value() -> SemanticCommand {
    SemanticCommand::set_field_value(cell("damage"), number(36.0))
}

fn writes(action: AuthorizationAction) -> [GrantRequirement; 2] {
    [MutationClass::Value, MutationClass::Destructive]
        .map(|class| write(action, FAMILY, class, SemanticScope::Document))
}

fn engine(v2: bool) -> PatchLifecycle {
    let mut engine = lifecycle(v2);
    for principal in ["editor", "agent", "reviewer"] {
        let mut requirements = vec![query(FAMILY)];
        requirements.extend(writes(AuthorizationAction::Propose));
        requirements.extend(writes(AuthorizationAction::Execute));
        if principal == "reviewer" {
            requirements.extend(writes(AuthorizationAction::Approve));
        }
        grant(&mut engine, principal, principal, requirements);
    }
    engine
}

fn propose_as(
    engine: &mut PatchLifecycle,
    document: &Document,
    originator: &str,
    command: SemanticCommand,
) -> Result<ProposalId, PatchLifecycleError> {
    let id = ProposalId::from("edit");
    let body = SemanticPatchBody::command(command);
    engine.propose(
        &scope(),
        document,
        &revision("r1"),
        ProposalRequest::new(id.clone(), revision("r1"), body, originator.into()),
        TrustedInstant::new(10),
    )?;
    Ok(id)
}

fn host(document: Document) -> Host {
    Host {
        document,
        revision: revision("r1"),
        publications: 0,
    }
}

/// Review and publish one edit, returning its visible delta and the new state.
fn publish(document: Document, command: SemanticCommand) -> (Vec<CanonicalDirectFact>, Document) {
    let mut engine = engine(true);
    let id = propose_as(&mut engine, &document, "editor", command).unwrap();
    let mut host = host(document);
    let now = TrustedInstant::new(10);
    let preview = engine
        .preview_v2(
            &scope(),
            &host.document,
            &host.revision,
            &id,
            &"editor".into(),
            now,
        )
        .unwrap();
    let receipt = engine
        .execute_v2(&id, None, &"editor".into(), &mut host, now)
        .unwrap();
    assert_eq!(receipt.delta().unwrap(), &preview.delta);
    assert_eq!(host.publications, 1);
    (preview.delta.facts().to_vec(), host.document)
}

#[test]
fn authorized_review_names_target_kind_and_removed_status() {
    let cases = [
        (same_value(), "damage", Some(36.0)),
        (
            SemanticCommand::set_field_value(cell("damage"), number(45.0)),
            "damage",
            Some(45.0),
        ),
        (
            SemanticCommand::UnsetField {
                field: cell("price"),
            },
            "price",
            None,
        ),
    ];
    for (command, target, result) in cases {
        let base = marked("PRIVATE_A()");
        let (facts, after) = publish(base.clone(), command);
        let [CanonicalDirectFact::WithRetainedExcel(fact)] = facts.as_slice() else {
            panic!("expected one marked fact");
        };
        let old = base.entities["iron_sword"].fields[target].clone();
        let (entity, schema, field) = ("iron_sword".into(), "weapons".into(), target.into());
        let expected = match result {
            Some(new) => CanonicalDirectFact::EntityFieldValueChanged {
                entity,
                schema,
                field,
                before: old,
                after: number(new),
            },
            None => CanonicalDirectFact::EntityFieldValueCleared {
                entity,
                schema,
                field,
                before: old,
            },
        };
        assert_eq!(fact.fact(), &expected);
        assert_eq!(
            fact.source_statuses(),
            BTreeMap::from([(target.into(), RetainedSourceStatus::Removed)])
        );
        let mut survivors = base.retained_excel_formulas;
        survivors.remove(&cell(target));
        assert_eq!(after.retained_excel_formulas, survivors);
    }
}

#[test]
fn a_write_elsewhere_keeps_every_marker_and_reports_no_status() {
    let base = marked("PRIVATE_A()");
    let target = FieldRef::new("tempered_blade", "price");
    let command = SemanticCommand::set_field_value(target, number(99.0));
    let (facts, after) = publish(base.clone(), command);
    assert!(matches!(
        facts.as_slice(),
        [CanonicalDirectFact::EntityFieldValueChanged { .. }]
    ));
    assert_eq!(after.retained_excel_formulas, base.retained_excel_formulas);
}

#[test]
fn an_unmarked_same_value_write_is_still_no_change() {
    let mut document = marked("PRIVATE_A()");
    document.retained_excel_formulas.remove(&cell("damage"));
    let result = propose_as(&mut engine(true), &document, "editor", same_value());
    assert!(matches!(
        result,
        Err(PatchLifecycleError::CommandRejected { source })
            if matches!(*source, WorkspaceError::NoChange { .. })
    ));
}

#[test]
fn proposing_without_query_does_not_reveal_a_source() {
    let mut plain = marked("PRIVATE_A()");
    plain.retained_excel_formulas.clear();
    for grants in [vec![], writes(AuthorizationAction::Propose).to_vec()] {
        for document in [&plain, &marked("PRIVATE_A()")] {
            let mut engine = lifecycle(true);
            if !grants.is_empty() {
                grant(&mut engine, "blind", "editor", grants.clone());
            }
            assert!(matches!(
                propose_as(&mut engine, document, "editor", same_value()),
                Err(PatchLifecycleError::DisclosureDenied)
            ));
        }
    }
}

#[test]
fn query_on_the_written_cell_is_enough_to_replace_its_source() {
    let mut engine = lifecycle(true);
    let damage = SemanticScope::EntityField {
        entity: "iron_sword".into(),
        schema: "weapons".into(),
        field: "damage".into(),
    };
    let mut requirements = vec![GrantRequirement::query(FAMILY, subject(damage))];
    requirements.extend(writes(AuthorizationAction::Propose));
    grant(&mut engine, "narrow", "editor", requirements);
    propose_as(&mut engine, &marked("PRIVATE_A()"), "editor", same_value()).unwrap();
}

#[test]
fn approval_cannot_move_to_another_source_with_the_same_status() {
    let now = TrustedInstant::new(10);
    let mut engine = engine(true);
    let original = marked("PRIVATE_A()");
    let swapped = marked("PRIVATE_LONGER_B()");
    let id = propose_as(&mut engine, &original, "agent", same_value()).unwrap();
    let r1 = revision("r1");
    let reviewer = PrincipalId::from("reviewer");
    let mismatch = |error| matches!(error, PatchLifecycleError::ApprovalBindingMismatch);

    let review = engine.preview_v2(&scope(), &swapped, &r1, &id, &reviewer, now);
    assert!(mismatch(review.unwrap_err()));
    engine
        .preview_v2(&scope(), &original, &r1, &id, &reviewer, now)
        .unwrap();
    let approval = ApprovalId::from("approval");
    let request = ApprovalRequest::new(
        approval.clone(),
        id.clone(),
        reviewer,
        "editor".into(),
        TrustedInstant::new(100),
    );
    let refused = engine.approve(&scope(), &swapped, &r1, request.clone(), now);
    assert!(mismatch(refused.unwrap_err()));
    engine
        .approve(&scope(), &original, &r1, request, now)
        .unwrap();

    let mut tampered = host(swapped);
    let refused = engine.execute_v2(&id, Some(&approval), &"editor".into(), &mut tampered, now);
    assert!(mismatch(refused.unwrap_err()));
    assert_eq!(tampered.publications, 0);
    assert_eq!(tampered.document.retained_excel_formulas.len(), 2);

    let mut current = host(original);
    engine
        .execute_v2(&id, Some(&approval), &"editor".into(), &mut current, now)
        .unwrap();
    assert_eq!(current.publications, 1);
}

#[test]
fn a_stale_revision_never_publishes() {
    let mut engine = engine(true);
    let document = marked("PRIVATE_A()");
    let id = propose_as(&mut engine, &document, "editor", same_value()).unwrap();
    let mut host = host(document);
    host.revision = revision("r2");
    let now = TrustedInstant::new(10);
    assert!(matches!(
        engine.execute_v2(&id, None, &"editor".into(), &mut host, now),
        Err(PatchLifecycleError::Stale)
    ));
    assert_eq!(host.publications, 0);
    assert_eq!(host.document.retained_excel_formulas.len(), 2);
}

fn unsupported<T>(result: Result<T, PatchLifecycleError>) -> bool {
    matches!(
        result,
        Err(PatchLifecycleError::CommandRejected { source })
            if matches!(*source, WorkspaceError::UnsupportedRetainedExcel)
    )
}

#[test]
fn v1_and_other_commands_still_refuse_marked_documents() {
    let document = marked("PRIVATE_A()");
    assert!(unsupported(propose_as(
        &mut engine(false),
        &document,
        "editor",
        same_value()
    )));
    let headerless = SemanticCommand::SetSchemaHeaderless {
        schema: "weapons".into(),
        headerless: true,
    };
    let mut engine = engine(true);
    let schema_query = vec![query(OperationFamily::SchemaFieldMutation)];
    grant(&mut engine, "schema", "editor", schema_query);
    let batch = SemanticPatchBody::atomic_batch(vec![same_value(), headerless]).unwrap();
    assert!(unsupported(propose_body(
        &mut engine,
        &document,
        "batch",
        batch
    )));
}

struct Clock;

impl TrustedPublicationTimeSource for Clock {
    fn now(&mut self) -> TrustedInstant {
        TrustedInstant::new(11)
    }
}

#[test]
fn direct_and_resident_paths_still_refuse_marked_documents() {
    let document = marked("PRIVATE_A()");
    let entity = document.entities["iron_sword"].key.clone();
    let address = FieldAddress::new(entity, "damage");
    assert!(set_scalar(&document, &address, "45").is_err());
    assert!(matches!(
        validate_field_value_suggestion(&document, cell("damage"), number(36.0)),
        Err(WorkspaceError::NoChange { .. })
    ));

    let mut engine = engine(true);
    let mut session = ResidentWorkspaceSession::new(scope(), document);
    let body = SemanticPatchBody::command(same_value());
    assert!(matches!(
        engine.plan_resident_commands(&session, &body),
        Err(WorkspaceError::UnsupportedRetainedExcel)
    ));
    let now = TrustedInstant::new(10);
    let r = session.revision().clone();
    let request = ProposalRequest::new("edit".into(), r.clone(), body, "editor".into());
    engine
        .propose(&scope(), session.document(), &r, request, now)
        .unwrap();
    let published = engine.execute_v2(
        &"edit".into(),
        None,
        &"editor".into(),
        &mut session.publication_authority(&mut Clock),
        now,
    );
    assert!(matches!(published, Err(PatchLifecycleError::Conflict)));
    assert_eq!(session.revision(), &r);
    assert_eq!(session.document().retained_excel_formulas.len(), 2);
}

fn headerless() -> SemanticCommand {
    SemanticCommand::SetSchemaHeaderless {
        schema: "weapons".into(),
        headerless: true,
    }
}

fn unmarked() -> Document {
    let mut document = marked("PRIVATE_A()");
    document.retained_excel_formulas.clear();
    document
}

fn propose_with(
    v2: bool,
    grants: &[GrantRequirement],
    document: &Document,
    commands: &[SemanticCommand],
) -> Result<ProposalId, PatchLifecycleError> {
    let mut engine = lifecycle(v2);
    if !grants.is_empty() {
        grant(&mut engine, "restricted", "editor", grants.to_vec());
    }
    let body = SemanticPatchBody::atomic_batch(commands.to_vec()).unwrap();
    propose_body(&mut engine, document, "edit", body)
}

#[test]
fn a_denied_proposal_does_not_depend_on_hidden_sources() {
    let schema = |id: &str| SemanticScope::Schema(id.into());
    let mutation = OperationFamily::SchemaFieldMutation;
    let propose = AuthorizationAction::Propose;
    let restricted = [
        vec![],
        vec![write(
            propose,
            mutation,
            MutationClass::Schema,
            schema("items"),
        )],
        writes(propose).to_vec(),
        vec![GrantRequirement::query(
            mutation,
            subject(schema("weapons")),
        )],
        vec![query(FAMILY)],
    ];
    let rank = SemanticCommand::SetEntityRank {
        entity: "shop".into(),
        rank: None,
    };
    let changed = SemanticCommand::set_field_value(cell("damage"), number(45.0));
    let requests = [
        vec![headerless()],
        vec![rank],
        vec![changed, headerless()],
        vec![same_value(), headerless()],
    ];
    for v2 in [true, false] {
        for grants in &restricted {
            for commands in &requests {
                let [with, without] = [marked("PRIVATE_A()"), unmarked()].map(|document| {
                    let result = propose_with(v2, grants, &document, commands);
                    format!("{:?}", result.unwrap_err())
                });
                assert_eq!(with, without, "v2={v2} {grants:?} {commands:?}");
            }
        }
        assert!(matches!(
            propose_with(v2, &[], &marked("PRIVATE_A()"), &[headerless()]),
            Err(PatchLifecycleError::InsufficientCapability {
                action: AuthorizationAction::Propose
            })
        ));
    }
}

#[test]
fn unsupported_proposals_require_document_query_before_issuance() {
    let schema = OperationFamily::SchemaFieldMutation;
    let propose = AuthorizationAction::Propose;
    let value = SemanticCommand::set_field_value(cell("damage"), number(45.0));
    for v2 in [false, true] {
        let mut requests = vec![vec![headerless()], vec![value.clone(), headerless()]];
        if !v2 {
            requests.push(vec![value.clone()]);
        }
        for commands in requests {
            let mut rights = writes(propose).to_vec();
            rights.push(write(
                propose,
                schema,
                MutationClass::Schema,
                SemanticScope::Document,
            ));
            let mut incomplete = vec![
                vec![],
                vec![GrantRequirement::query(
                    schema,
                    subject(SemanticScope::Schema("weapons".into())),
                )],
            ];
            if commands.len() > 1 {
                incomplete.extend([vec![query(FAMILY)], vec![query(schema)]]);
            }
            for document in [unmarked(), marked("PRIVATE_A()")] {
                for queries in &incomplete {
                    let mut engine = lifecycle(v2);
                    let mut grants = rights.clone();
                    grants.extend(queries.clone());
                    grant(&mut engine, "restricted", "editor", grants);
                    let body = SemanticPatchBody::atomic_batch(commands.clone()).unwrap();
                    assert!(
                        matches!(
                            propose_body(&mut engine, &document, "edit", body.clone()),
                            Err(PatchLifecycleError::DisclosureDenied)
                        ),
                        "v2={v2} {commands:?} {queries:?}"
                    );
                    assert!(engine.proposal_history(&"edit".into()).is_err());
                    grant(
                        &mut engine,
                        "full",
                        "editor",
                        vec![query(FAMILY), query(schema)],
                    );
                    let retry = propose_body(&mut engine, &document, "edit", body);
                    if !document.retained_excel_formulas.is_empty() {
                        assert!(unsupported(retry));
                    } else if !v2 && commands.contains(&headerless()) {
                        // Query cannot add headerless support to the frozen v1 diff.
                        assert!(
                            matches!(retry, Err(PatchLifecycleError::CommandRejected { source })
                            if matches!(*source, WorkspaceError::Diff(tachiko_diff_engine::DiffError::UnsupportedHeaderless)))
                        );
                    } else {
                        retry.unwrap();
                    }
                }
            }
        }
    }
}

#[test]
fn v2_cell_proposals_still_work_without_query() {
    for document in [unmarked(), marked("PRIVATE_A()")] {
        let commands = [
            SemanticCommand::set_field_value(cell("damage"), number(45.0)),
            SemanticCommand::UnsetField {
                field: cell("price"),
            },
        ];
        let grants = writes(AuthorizationAction::Propose);
        for command in &commands {
            propose_with(true, &grants, &document, std::slice::from_ref(command)).unwrap();
        }
        propose_with(true, &grants, &document, &commands).unwrap();
    }
}
