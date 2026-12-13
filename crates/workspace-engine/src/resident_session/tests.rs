use super::*;

#[test]
fn rank_only_changes_enter_scoped_evidence_and_invalidate_structure() {
    use tachiko_semantic_core::{Entity, RowRank, Schema};
    let mut before = Document::empty("doc", "Ranks");
    before.schemas.insert(
        "s".into(),
        Schema {
            headerless: false,
            id: "s".into(),
            key: "s".into(),
            display_name: None,
            field_order: None,
            fields: BTreeMap::new(),
        },
    );
    before.entities.insert(
        "row".into(),
        Entity {
            id: "row".into(),
            key: "row".into(),
            schema: "s".into(),
            rank: None,
            fields: BTreeMap::new(),
        },
    );
    assert!(crate::runtime_export(&before).is_ok());
    let mut after = before.clone();
    after.entities.get_mut("row").unwrap().rank = Some(RowRank::new("A").unwrap());
    let changes = projection_changes(&before, &after);
    assert_eq!(
        changes.diff_scope().entities,
        [EntityId::from("row")].into()
    );
    assert!(changes.unaddressable_calculation_change);
    assert!(matches!(
        crate::runtime_export(&after),
        Err(crate::WorkspaceError::UnsupportedRowRankRepresentation)
    ));
}

struct FixedTime;

impl TrustedPublicationTimeSource for FixedTime {
    fn now(&mut self) -> TrustedInstant {
        TrustedInstant::new(1)
    }
}

fn assert_empty_table_name_invalidation(schema_name: bool) {
    let mut before = Document::empty("document", "Names");
    let field = tachiko_semantic_core::FieldDefinition {
        id: "f".into(),
        key: "item".into(),
        display_name: None,
        number_format: None,
        date_format: None,
        field_type: tachiko_semantic_core::FieldType::Text,
        required: false,
        constraint: tachiko_semantic_core::FieldConstraint::None,
    };
    let schema = tachiko_semantic_core::Schema {
        headerless: false,
        field_order: None,
        id: "s".into(),
        key: "table".into(),
        display_name: None,
        fields: BTreeMap::from([(field.id.clone(), field)]),
    };
    before.schemas.insert(schema.id.clone(), schema);
    let mut after = before.clone();
    let schema = after.schemas.get_mut("s").unwrap();
    if schema_name {
        schema.display_name = Some("Table Name".into());
    } else {
        schema.fields.get_mut("f").unwrap().display_name = Some("Item Name".into());
    }
    let mut session = ResidentWorkspaceSession::new("occurrence".into(), before.clone());
    let mut time = FixedTime;
    let snapshot = session.export_snapshot();
    let mut publication = session.publication_authority(&mut time);
    publication
        .publish_if_current(
            snapshot.document_scope(),
            snapshot.revision(),
            &after,
            |_| Some(()),
        )
        .unwrap();
    let actual = publication.projection_invalidation.as_ref().unwrap();
    // Compare against the full no-change invalidation, including any independent
    // schema targets: entity-only lists cannot distinguish these empty tables.
    let mut control = ResidentWorkspaceSession::new("occurrence".into(), before.clone());
    let (unchanged, _) = projection_invalidation(
        &before,
        &mut control.retained,
        &before,
        actual.document_scope.clone(),
        actual.base_revision.clone(),
        actual.resulting_revision.clone(),
    );
    assert_ne!(
        actual, &unchanged,
        "label-only publication must invalidate presentation"
    );
    assert_eq!(
        actual.schemas,
        if schema_name {
            vec!["s".into()]
        } else {
            vec![]
        }
    );
    assert_eq!(
        actual.schema_fields,
        if schema_name {
            vec![]
        } else {
            vec![("s".into(), "f".into())]
        }
    );
    assert_eq!(actual.entities, []);
    assert_eq!(actual.fields, []);
    assert_eq!(actual.affected_calculations, []);
}

#[test]
fn empty_table_column_name_invalidates_presentation() {
    assert_empty_table_name_invalidation(false);
}

#[test]
fn schema_label_only_invalidates_presentation() {
    assert_empty_table_name_invalidation(true);
}

#[test]
fn no_change_clears_prior_invalidation_without_advancing_or_updating_derived_state() {
    let mut session = ResidentWorkspaceSession::new(
        DocumentScopeId::from("occurrence"),
        Document::empty("document", "Before"),
    );
    let before = session.export_snapshot();
    let mut candidate = before.document().clone();
    candidate.title = "After".to_owned();
    let mut time = FixedTime;
    let mut publication = session.publication_authority(&mut time);
    let (scope, installed, revision, ()) = publication
        .publish_if_current(
            before.document_scope(),
            before.revision(),
            &candidate,
            |_| Some(()),
        )
        .unwrap();
    let installed = Document::clone(installed);
    assert!(publication.projection_invalidation.is_some());
    let measurements = publication.session.measurements;
    let result = publication.publish_if_current(&scope, &revision, &installed, |_| Some(()));
    assert_eq!(result, Err(SemanticPublicationError::NoChange));
    assert!(publication.projection_invalidation.is_none());
    assert_eq!(publication.session.document, installed);
    assert_eq!(publication.session.revision, revision);
    assert_eq!(publication.session.measurements, measurements);
}

#[test]
fn presentation_publication_preserves_semantic_state() {
    let mut session = ResidentWorkspaceSession::new(
        DocumentScopeId::from("occurrence"),
        Document::empty("document", "Before"),
    );
    let before = session.export_snapshot();
    let retained = session.retained.clone();
    let measurements = session.measurements;
    let mut time = FixedTime;
    let mut publication = session.publication_authority(&mut time);
    let (revision, ()) = publication
        .publish_presentation_if_current(before.document_scope(), before.revision(), |_| Some(()))
        .unwrap();
    assert_eq!(revision, revision_for(1));
    assert_eq!(publication.session.document, *before.document());
    assert_eq!(publication.session.retained, retained);
    assert_eq!(publication.session.measurements, measurements);
    assert!(publication.projection_invalidation.is_none());
    let mut candidate = before.document().clone();
    candidate.title = "After".to_owned();
    assert!(
        publication
            .publish_if_current(before.document_scope(), &revision, &candidate, |_| Some(()))
            .is_ok()
    );
}

#[test]
fn presentation_publication_refusals_preserve_snapshot() {
    let mut session = ResidentWorkspaceSession::new(
        DocumentScopeId::from("occurrence"),
        Document::empty("document", "Before"),
    );
    let before = session.export_snapshot();
    let mut time = FixedTime;
    for (scope, revision, authorized, expected) in [
        (
            DocumentScopeId::from("other"),
            before.revision().clone(),
            true,
            SemanticPublicationError::DocumentScopeMismatch,
        ),
        (
            before.document_scope().clone(),
            revision_for(1),
            true,
            SemanticPublicationError::Stale,
        ),
        (
            before.document_scope().clone(),
            before.revision().clone(),
            false,
            SemanticPublicationError::AuthorizationDenied,
        ),
    ] {
        let result = session
            .publication_authority(&mut time)
            .publish_presentation_if_current(&scope, &revision, |_| authorized.then_some(()));
        assert_eq!(result, Err(expected));
        assert_eq!(session.export_snapshot(), before);
    }
    session.generation = u64::MAX;
    session.revision = revision_for(u64::MAX);
    let before = session.export_snapshot();
    let result = session
        .publication_authority(&mut time)
        .publish_presentation_if_current(before.document_scope(), before.revision(), |_| Some(()));
    assert_eq!(result, Err(SemanticPublicationError::Conflict));
    assert_eq!(session.export_snapshot(), before);
}

#[test]
fn revision_exhaustion_fails_closed_without_installing_candidate() {
    let mut session = ResidentWorkspaceSession::new(
        DocumentScopeId::from("occurrence"),
        Document::empty("document", "Before"),
    );
    session.generation = u64::MAX;
    session.revision = revision_for(u64::MAX);
    let before = session.export_snapshot();
    let mut candidate = before.document().clone();
    candidate.title = "Must not install".to_owned();
    let mut time = FixedTime;

    let error = session
        .publication_authority(&mut time)
        .publish_if_current(
            before.document_scope(),
            before.revision(),
            &candidate,
            |_| Some(()),
        )
        .unwrap_err();

    assert_eq!(error, SemanticPublicationError::Conflict);
    assert_eq!(session.export_snapshot(), before);
}

#[test]
fn owned_publication_preserves_guard_refusals_and_callback_order() {
    for case in 0..6 {
        let mut session = ResidentWorkspaceSession::new(
            "occurrence".into(),
            Document::empty("document", "Before"),
        );
        if case == 5 {
            session.generation = u64::MAX;
            session.revision = revision_for(u64::MAX);
        }
        let before = session.export_snapshot();
        let mut candidate = before.document().clone();
        if case != 4 {
            candidate.title = "After".to_owned();
        }
        if case == 3 {
            candidate.id = "other-document".into();
        }
        let installation = session.prepare_evaluation(candidate).into_installable();
        let scope = if case == 0 {
            "wrong".into()
        } else {
            before.document_scope().clone()
        };
        let revision = if case == 2 {
            "stale".into()
        } else {
            before.revision().clone()
        };
        let mut calls = 0;
        let mut time = FixedTime;
        let mut publication = session.publication_authority(&mut time);
        let result = publication.publish_owned_if_current(&scope, &revision, installation, |_| {
            calls += 1;
            if case == 1 { None } else { Some(()) }
        });
        let Err(error) = result else {
            panic!("case {case} unexpectedly published");
        };
        let expected = match case {
            0 => SemanticPublicationError::DocumentScopeMismatch,
            1 => SemanticPublicationError::AuthorizationDenied,
            2 => SemanticPublicationError::Stale,
            4 => SemanticPublicationError::NoChange,
            _ => SemanticPublicationError::Conflict,
        };
        assert_eq!(error, expected, "case {case}");
        assert_eq!(calls, usize::from(case != 0));
        assert_eq!(session.export_snapshot(), before);
    }
}
