use std::collections::BTreeMap;

use super::super::{
    AuthorizationAction, Document, DocumentScopeId, Entity, ExecutionReceiptV2, Expression,
    FieldConstraint, FieldDefinition, FieldRef, FieldType, Grant, GrantRequirement, MutationClass,
    Number, OperationFamily, PatchLifecycle, PatchLifecycleError, PrincipalKind, ProposalRequest,
    ResidentWorkspaceSession, Schema, ScopedSemanticSubject, SemanticCommand, SemanticPatchBody,
    SemanticPublicationAuthority, SemanticPublicationError, SemanticRevision, SemanticScope,
    TrustedInstant, V2ReceiptEvidence, Value,
};
use crate::planning_counters;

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

const FAMILY: OperationFamily = OperationFamily::SetFieldValue;

/// Text cells `f` and `g`, and formula cell `h` with an authored spelling.
fn sheet(sources: &[&str]) -> Document {
    let mut document = document();
    let schema = document.schemas.get_mut("s").unwrap();
    let mut field = schema.fields["f"].clone();
    for (id, field_type) in [("g", FieldType::Text), ("h", FieldType::Number)] {
        (field.id, field.key, field.field_type) = (id.into(), id.into(), field_type);
        schema.fields.insert(field.id.clone(), field.clone());
    }
    let row = document.entities.get_mut("e").unwrap();
    row.fields.insert("g".into(), Value::Text("old".into()));
    row.fields.insert("h".into(), formula(3.0));
    document.set_authored_formula(&FieldRef::new("e", "h"), Some("3".into()));
    for field in sources {
        let source = format!("PRIVATE_{field}()");
        let cell = FieldRef::new("e", *field);
        document.retained_excel_formulas.insert(cell, source);
    }
    document
}

fn formula(value: f64) -> Value {
    Value::Formula(Expression::Number(Number::new(value).unwrap()))
}

fn set(field: &str, value: Value) -> SemanticCommand {
    SemanticCommand::set_field_value(FieldRef::new("e", field), value)
}

fn text(field: &str, value: &str) -> SemanticCommand {
    set(field, Value::Text(value.into()))
}

fn net_zero(field: &str) -> [SemanticCommand; 2] {
    [text(field, "new"), text(field, "old")]
}

fn read(field: &str) -> GrantRequirement {
    let scope = ScopedSemanticSubject::new(
        "scope".into(),
        "doc".into(),
        SemanticScope::EntityField {
            entity: "e".into(),
            schema: "s".into(),
            field: field.into(),
        },
    );
    GrantRequirement::query(FAMILY, scope)
}

fn give(
    lifecycle: &mut PatchLifecycle,
    id: &str,
    requirements: Vec<GrantRequirement>,
    expires: Option<u64>,
) {
    let subject = id.split('-').next().unwrap();
    let expires = expires.map(TrustedInstant::new);
    lifecycle
        .provision_grant(Grant::new(
            id.into(),
            "editor".into(),
            subject.into(),
            requirements,
            expires,
        ))
        .unwrap();
}

/// An editor who may propose and a runner who may execute, both without Query.
fn blind_lifecycle() -> PatchLifecycle {
    let mut lifecycle = PatchLifecycle::new_v2(
        "domain".into(),
        "scope".into(),
        "doc".into(),
        "api".into(),
        "policy".into(),
        "meaning".into(),
    );
    for (principal, action) in [
        ("editor", AuthorizationAction::Propose),
        ("runner", AuthorizationAction::Execute),
    ] {
        lifecycle
            .register_principal(principal.into(), PrincipalKind::Human)
            .unwrap();
        let classes = [
            MutationClass::Value,
            MutationClass::Formula,
            MutationClass::Destructive,
        ];
        let rights = classes
            .map(|class| GrantRequirement::mutation(action, FAMILY, class, scope()).unwrap());
        give(&mut lifecycle, principal, rights.to_vec(), None);
    }
    lifecycle
}

fn issue(
    lifecycle: &mut PatchLifecycle,
    document: &Document,
    commands: &[SemanticCommand],
) -> Result<(), PatchLifecycleError> {
    let body = SemanticPatchBody::atomic_batch(commands.to_vec()).unwrap();
    let request = ProposalRequest::new("edit".into(), "r1".into(), body, "editor".into());
    let now = TrustedInstant::new(10);
    lifecycle
        .propose(&"scope".into(), document, &"r1".into(), request, now)
        .map(|_| ())
}

/// A host whose publication guard runs later than the execute call.
struct Host {
    document: Document,
    revision: SemanticRevision,
    guards: usize,
}

impl Host {
    fn new(document: Document) -> Self {
        Self {
            document,
            revision: "r1".into(),
            guards: 0,
        }
    }

    fn run(
        &mut self,
        lifecycle: &mut PatchLifecycle,
    ) -> Result<ExecutionReceiptV2, PatchLifecycleError> {
        let now = TrustedInstant::new(10);
        lifecycle.execute_v2(&"edit".into(), None, &"runner".into(), self, now)
    }
}

impl SemanticPublicationAuthority for Host {
    fn current_snapshot(&self) -> (DocumentScopeId, &Document, SemanticRevision) {
        ("scope".into(), &self.document, self.revision.clone())
    }

    fn publish_if_current<A>(
        &mut self,
        _: &DocumentScopeId,
        _: &SemanticRevision,
        candidate: &Document,
        authorize: impl FnOnce(TrustedInstant) -> Option<A>,
    ) -> Result<(DocumentScopeId, &Document, SemanticRevision, A), SemanticPublicationError> {
        self.guards += 1;
        let authorization = authorize(TrustedInstant::new(20))
            .ok_or(SemanticPublicationError::AuthorizationDenied)?;
        if candidate == &self.document {
            return Err(SemanticPublicationError::NoChange);
        }
        self.document = candidate.clone();
        self.revision = "r2".into();
        let revision = self.revision.clone();
        Ok(("scope".into(), &self.document, revision, authorization))
    }
}

/// Execute twice and require the refusal an unmarked document would give.
fn assert_unpublished(mut lifecycle: PatchLifecycle, document: &Document) {
    let mut host = Host::new(document.clone());
    let history = lifecycle.proposal_history(&"edit".into()).unwrap().to_vec();
    for attempt in 1..=2 {
        assert!(matches!(
            host.run(&mut lifecycle),
            Err(PatchLifecycleError::AuthorizationDenied)
        ));
        assert_eq!(host.guards, attempt);
    }
    assert_eq!(&host.document, document);
    assert_eq!(lifecycle.execution_receipts_v2(), []);
    let after = lifecycle.proposal_history(&"edit".into()).unwrap();
    assert_eq!(after, history);
}

#[test]
fn a_blind_net_zero_batch_never_publishes() {
    let both = [net_zero("f"), net_zero("g")].concat();
    for sources in [&[][..], &["f"], &["g"], &["f", "g"]] {
        for editor_reads in [false, true] {
            let mut lifecycle = blind_lifecycle();
            if editor_reads {
                let query = GrantRequirement::query(FAMILY, scope());
                give(&mut lifecycle, "editor-read", vec![query], None);
            }
            let document = sheet(sources);
            issue(&mut lifecycle, &document, &both).unwrap();
            assert_unpublished(lifecycle, &document);
        }
    }
}

#[test]
fn a_blind_batch_with_another_effect_publishes_on_every_document() {
    let requests = [
        [&net_zero("f")[..], &[text("g", "new")]].concat(),
        // Rewriting a formula drops its authored spelling, a visible change.
        [
            &net_zero("f")[..],
            &[set("h", formula(4.0)), set("h", formula(3.0))],
        ]
        .concat(),
        vec![text("f", "new")],
    ];
    for sources in [&[][..], &["f"]] {
        for commands in &requests {
            let mut lifecycle = blind_lifecycle();
            let mut host = Host::new(sheet(sources));
            issue(&mut lifecycle, &host.document, commands).unwrap();
            let receipt = host.run(&mut lifecycle).unwrap();
            assert!(matches!(receipt.evidence(), V2ReceiptEvidence::Redacted));
            assert!(host.document.retained_excel_formulas.is_empty());
        }
    }
}

#[test]
fn query_on_one_removed_source_permits_its_publication() {
    let both = [net_zero("f"), net_zero("g")].concat();
    for (sources, published) in [(&["f", "g"][..], true), (&["g"], true), (&["f"], false)] {
        let mut lifecycle = blind_lifecycle();
        give(&mut lifecycle, "runner-read", vec![read("g")], None);
        let document = sheet(sources);
        issue(&mut lifecycle, &document, &both).unwrap();
        if published {
            let receipt = Host::new(document).run(&mut lifecycle).unwrap();
            assert!(matches!(receipt.evidence(), V2ReceiptEvidence::Redacted));
        } else {
            assert_unpublished(lifecycle, &document);
        }
    }
}

#[test]
fn query_is_checked_when_the_publication_guard_runs() {
    // The execute call is at 10 and the guard at 20.
    for (expires, published) in [(15, false), (25, true)] {
        let mut lifecycle = blind_lifecycle();
        give(
            &mut lifecycle,
            "runner-read",
            vec![read("f")],
            Some(expires),
        );
        let document = sheet(&["f"]);
        issue(&mut lifecycle, &document, &net_zero("f")).unwrap();
        if published {
            Host::new(document).run(&mut lifecycle).unwrap();
        } else {
            assert_unpublished(lifecycle, &document);
        }
    }
    let mut lifecycle = blind_lifecycle();
    give(&mut lifecycle, "runner-read", vec![read("f")], None);
    let document = sheet(&["f"]);
    issue(&mut lifecycle, &document, &net_zero("f")).unwrap();
    lifecycle.revoke_grant(&"runner-read".into()).unwrap();
    assert_unpublished(lifecycle, &document);
}

#[test]
fn an_explicit_same_value_edit_by_a_reader_publishes_for_a_blind_runner() {
    let mut lifecycle = blind_lifecycle();
    give(&mut lifecycle, "editor-read", vec![read("f")], None);
    let mut host = Host::new(sheet(&["f"]));
    issue(&mut lifecycle, &host.document, &[text("f", "old")]).unwrap();
    let receipt = host.run(&mut lifecycle).unwrap();
    assert!(matches!(receipt.evidence(), V2ReceiptEvidence::Redacted));
}

#[test]
fn a_denied_unsupported_request_plans_the_same_way_with_or_without_sources() {
    let headerless = SemanticCommand::SetSchemaHeaderless {
        schema: "s".into(),
        headerless: true,
    };
    for commands in [
        vec![headerless.clone()],
        vec![text("f", "new"), headerless.clone()],
        vec![text("f", "old"), headerless],
        vec![text("f", "old")],
    ] {
        let [plain, marked] = [&[][..], &["f"]].map(|sources| {
            let mut lifecycle = blind_lifecycle();
            let document = sheet(sources);
            planning_counters::reset();
            let error = issue(&mut lifecycle, &document, &commands).unwrap_err();
            (format!("{error:?}"), planning_counters::counts())
        });
        assert_eq!(plain, marked);
        assert_eq!(plain.1.0, 1);
    }
}

#[test]
fn a_hidden_same_value_write_stops_planning_where_it_stands() {
    let headerless = SemanticCommand::SetSchemaHeaderless {
        schema: "s".into(),
        headerless: true,
    };
    // A changed value needs the structure preflight; a formula also the index.
    let same = text("f", "old");
    let changed = text("g", "new");
    let indexed = set("h", formula(4.0));
    let first = vec![same.clone(), changed.clone(), indexed.clone()];
    let mixed = vec![same.clone(), indexed.clone(), headerless.clone()];
    let last = vec![changed, same, indexed, headerless];
    // Clones, structure preflights and address-index builds.
    for (queries, commands, counts) in [
        (vec![], &first, (1, 0, 0)),
        (vec![read("g")], &first, (1, 0, 0)),
        (vec![read("g"), read("h")], &first, (1, 0, 0)),
        (vec![], &mixed, (1, 0, 0)),
        (vec![read("f")], &mixed, (1, 0, 0)),
        (vec![read("g")], &last, (1, 1, 0)),
    ] {
        for sources in [&[][..], &["f"], &["f", "g"]] {
            let mut lifecycle = blind_lifecycle();
            if !queries.is_empty() {
                give(&mut lifecycle, "editor-read", queries.clone(), None);
            }
            let document = sheet(sources);
            planning_counters::reset();
            assert!(matches!(
                issue(&mut lifecycle, &document, commands),
                Err(PatchLifecycleError::DisclosureDenied)
            ));
            assert_eq!(
                planning_counters::counts(),
                counts,
                "{sources:?} {queries:?} {commands:?}"
            );
            assert!(lifecycle.proposal_history(&"edit".into()).is_err());
        }
    }
}

#[test]
fn query_on_the_equal_cell_lets_the_rest_of_the_batch_continue() {
    let mut lifecycle = blind_lifecycle();
    give(&mut lifecycle, "editor-read", vec![read("f")], None);
    let mut host = Host::new(sheet(&["f"]));
    let commands = [text("f", "old"), text("g", "new"), set("h", formula(4.0))];
    issue(&mut lifecycle, &host.document, &commands).unwrap();
    host.run(&mut lifecycle).unwrap();
    assert!(host.document.retained_excel_formulas.is_empty());
}
