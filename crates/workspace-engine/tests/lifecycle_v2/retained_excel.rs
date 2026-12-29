//! Work #1438. Exercise the public proposal, review and execution boundary.
use super::*;

fn same_value(source: &str) -> (PatchLifecycle, Host, ProposalId) {
    let mut document = game_balance_document("game", "Game");
    let target = FieldRef::new("iron_sword", "damage");
    let value = document.entities["iron_sword"].fields["damage"].clone();
    assert_eq!(value, Value::Number(Number::new(36.0).unwrap()));
    document
        .retained_excel_formulas
        .insert(target.clone(), source.to_owned());
    document.retained_excel_formulas.insert(
        FieldRef::new("iron_sword", "price"),
        "PRIVATE_NEIGHBOR()".into(),
    );
    let mut engine = lifecycle(true);
    let family = OperationFamily::SetFieldValue;
    let permission = |action| {
        write(
            action,
            family,
            MutationClass::Value,
            SemanticScope::Document,
        )
    };
    grant(
        &mut engine,
        "editor-grant",
        "editor",
        vec![
            query(family),
            permission(AuthorizationAction::Propose),
            permission(AuthorizationAction::Execute),
        ],
    );
    grant(
        &mut engine,
        "runner-grant",
        "runner",
        vec![permission(AuthorizationAction::Execute)],
    );
    let proposal = propose_body(
        &mut engine,
        &document,
        "replace",
        SemanticPatchBody::command(SemanticCommand::set_field_value(target, value)),
    )
    .unwrap();
    (
        engine,
        Host {
            document,
            revision: revision("r1"),
            publications: 0,
        },
        proposal,
    )
}

#[test]
fn visible_evidence_is_identical_for_different_removed_bodies() {
    let run = |source| {
        let (mut engine, mut host, id) = same_value(source);
        let preview = engine
            .preview_v2(
                &scope(),
                &host.document,
                &host.revision,
                &id,
                &"editor".into(),
                TrustedInstant::new(10),
            )
            .unwrap();
        assert_eq!(preview.delta.facts().len(), 1);
        let receipt = engine
            .execute_v2(
                &id,
                None,
                &"editor".into(),
                &mut host,
                TrustedInstant::new(10),
            )
            .unwrap();
        assert_eq!(host.publications, 1);
        assert_eq!(host.revision, revision("r2"));
        assert_eq!(
            host.document.entities["iron_sword"].fields["damage"],
            Value::Number(Number::new(36.0).unwrap())
        );
        assert_eq!(
            host.document.retained_excel_formulas,
            BTreeMap::from([(
                FieldRef::new("iron_sword", "price"),
                "PRIVATE_NEIGHBOR()".to_owned()
            )])
        );
        assert_eq!(receipt.delta().unwrap(), &preview.delta);
        let visible = format!("{preview:?} {receipt:?}");
        assert!(!visible.contains("PRIVATE_"));
        (preview.delta, visible)
    };
    assert_eq!(run("PRIVATE_A()"), run("PRIVATE_LONGER_B()"));
}

#[test]
fn revoked_review_and_execution_without_query_never_reveal_evidence() {
    let (mut engine, mut host, id) = same_value("PRIVATE_A()");
    grant(
        &mut engine,
        "see",
        "reviewer",
        vec![query(OperationFamily::SetFieldValue)],
    );
    let view = |engine: &mut PatchLifecycle| {
        engine.preview_v2(
            &scope(),
            &host.document,
            &host.revision,
            &id,
            &"reviewer".into(),
            TrustedInstant::new(10),
        )
    };
    assert!(view(&mut engine).is_ok());
    engine.revoke_grant(&"see".into()).unwrap();
    assert!(matches!(
        view(&mut engine),
        Err(PatchLifecycleError::DisclosureDenied)
    ));
    let receipt = engine
        .execute_v2(
            &id,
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
    assert_eq!(host.document.retained_excel_formulas.len(), 1);
}

#[test]
fn a_blind_net_zero_batch_cannot_publish_a_hidden_source_removal() {
    let family = OperationFamily::SetFieldValue;
    let now = TrustedInstant::new(10);
    for marked in [false, true] {
        let mut document = game_balance_document("game", "Game");
        let target = FieldRef::new("iron_sword", "damage");
        if marked {
            document
                .retained_excel_formulas
                .insert(target.clone(), "PRIVATE_OLD()".into());
        }
        let mut engine = lifecycle(true);
        grant(
            &mut engine,
            "blind",
            "editor",
            [AuthorizationAction::Propose, AuthorizationAction::Execute]
                .map(|action| {
                    write(
                        action,
                        family,
                        MutationClass::Value,
                        SemanticScope::Document,
                    )
                })
                .to_vec(),
        );
        let batch = SemanticPatchBody::atomic_batch(
            [45.0, 36.0]
                .map(|number| {
                    SemanticCommand::set_field_value(
                        target.clone(),
                        Value::Number(Number::new(number).unwrap()),
                    )
                })
                .to_vec(),
        )
        .unwrap();
        let id = propose_body(&mut engine, &document, "blind-batch", batch).unwrap();
        let mut host = Host {
            document: document.clone(),
            revision: revision("r1"),
            publications: 0,
        };
        for _ in 0..2 {
            assert!(
                matches!(
                    engine.execute_v2(&id, None, &"editor".into(), &mut host, now),
                    Err(PatchLifecycleError::AuthorizationDenied)
                ),
                "marked={marked}"
            );
            assert_eq!(host.revision, revision("r1"));
            assert_eq!(host.document, document);
            assert!(engine.execution_receipts_v2().is_empty());
        }
    }
}
