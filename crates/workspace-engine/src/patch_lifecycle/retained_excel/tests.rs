use std::collections::BTreeMap;

use super::super::{
    AuthorizationAction, Document, Entity, FieldConstraint, FieldDefinition, FieldRef, FieldType,
    Grant, GrantRequirement, MutationClass, OperationFamily, PatchLifecycle, PatchLifecycleError,
    PrincipalKind, ProposalRequest, ResidentWorkspaceSession, Schema, ScopedSemanticSubject,
    SemanticCommand, SemanticPatchBody, SemanticScope, TrustedInstant, Value,
};

fn document() -> Document {
    let mut document = Document::empty("doc", "Sheet");
    let field = FieldDefinition {
        id: "f".into(),
        key: "f".into(),
        display_name: None,
        number_format: None,
        date_format: None,
        field_type: FieldType::Text,
        required: false,
        constraint: FieldConstraint::None,
    };
    let schema = Schema {
        headerless: false,
        field_order: None,
        id: "s".into(),
        key: "s".into(),
        display_name: None,
        fields: BTreeMap::from([(field.id.clone(), field)]),
    };
    let entity = Entity {
        rank: None,
        id: "e".into(),
        key: "e".into(),
        schema: schema.id.clone(),
        fields: BTreeMap::from([("f".into(), Value::Text("old".into()))]),
    };
    document.schemas.insert(schema.id.clone(), schema);
    document.entities.insert(entity.id.clone(), entity);
    document
}

fn scope() -> ScopedSemanticSubject {
    ScopedSemanticSubject::new("scope".into(), "doc".into(), SemanticScope::Document)
}

fn grant(lifecycle: &mut PatchLifecycle, id: &str, requirement: GrantRequirement) {
    lifecycle
        .provision_grant(Grant::new(
            id.into(),
            "human".into(),
            "human".into(),
            vec![requirement],
            None,
        ))
        .unwrap();
}

fn propose_prepared(lifecycle: &mut PatchLifecycle) -> Result<(), PatchLifecycleError> {
    let session = ResidentWorkspaceSession::new("scope".into(), document());
    let body = SemanticPatchBody::command(SemanticCommand::set_field_value(
        FieldRef::new("e", "f"),
        Value::Text("new".into()),
    ));
    let prepared = lifecycle.plan_resident_commands(&session, &body).unwrap();
    let request = ProposalRequest::new(
        "edit".into(),
        session.revision().clone(),
        body,
        "human".into(),
    );
    lifecycle
        .propose_prepared_witnessed(
            &"scope".into(),
            &session.witness(),
            request,
            TrustedInstant::new(1),
            Some(prepared),
        )
        .map(|_| ())
}

/// A bound resident plan skips command planning, but not the Query rule.
#[test]
fn a_prepared_v1_proposal_requires_document_query() {
    let family = OperationFamily::SetFieldValue;
    for v2 in [false, true] {
        let new = if v2 {
            PatchLifecycle::new_v2
        } else {
            PatchLifecycle::new
        };
        let mut lifecycle = new(
            "domain".into(),
            "scope".into(),
            "doc".into(),
            "api".into(),
            "policy".into(),
            "meaning".into(),
        );
        lifecycle
            .register_principal("human".into(), PrincipalKind::Human)
            .unwrap();
        let propose = GrantRequirement::mutation(
            AuthorizationAction::Propose,
            family,
            MutationClass::Value,
            scope(),
        );
        grant(&mut lifecycle, "propose", propose.unwrap());
        if !v2 {
            assert!(matches!(
                propose_prepared(&mut lifecycle),
                Err(PatchLifecycleError::DisclosureDenied)
            ));
            assert!(lifecycle.proposal_history(&"edit".into()).is_err());
            let query = GrantRequirement::query(family, scope());
            grant(&mut lifecycle, "query", query);
        }
        propose_prepared(&mut lifecycle).unwrap();
    }
}
