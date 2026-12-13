use std::collections::BTreeSet;

use tachiko_formula_engine::{bind_expression, parse_expression, project_expression};
use tachiko_workspace_engine::formula_operations::FormulaUpdateRequest;
use tachiko_workspace_engine::patch_lifecycle::{
    PatchLifecycleError, ProposalId, SemanticRevision, TrustedInstant,
};
use tachiko_workspace_engine::resident_session::ResidentSnapshot;
use tachiko_workspace_engine::{FieldRef, WorkspaceError};

use super::{A1RefusalCode::FormulaSyntax, TranslationErrorLocator};
use crate::interop_document::excel_extremum;
use crate::{
    DesignerError, DesignerRuntime, constraint_failure, designer_lifecycle, designer_preview,
};

pub(super) fn bind_and_guard(
    locator: TranslationErrorLocator<'_, '_>,
    target: &FieldRef,
    revision: &str,
) -> Result<String, DesignerError> {
    let TranslationErrorLocator {
        document,
        source,
        geometry,
        ..
    } = locator;
    let locate = |error| locator.locate(&error, revision);
    let unbound = parse_expression(source).map_err(|error| DesignerError::A1Translation {
        code: FormulaSyntax,
        span: geometry.source_span(error.position),
    })?;
    let expression = bind_expression(document, target, &unbound).map_err(|error| {
        locate(
            WorkspaceError::FormulaBinding {
                field: target.clone(),
                source: Box::new(error),
            }
            .into(),
        )
    })?;
    // Apply precisely the import's Excel blank-reference guard to scalar MIN/MAX.
    let extremum_position = geometry.tokens.iter().find_map(|(_, output)| {
        matches!(&source[output.clone()], "min" | "max").then_some(output.start)
    });
    if let Some(position) = extremum_position {
        let guard_refusal = || DesignerError::A1Translation {
            code: FormulaSyntax,
            span: geometry.source_span(position),
        };
        let guarded = excel_extremum(expression, target, document).map_err(|_| guard_refusal())?;
        project_expression(document, target, &guarded).map_err(|_| guard_refusal())
    } else {
        Ok(source.to_owned())
    }
}

impl DesignerRuntime {
    pub(super) fn preview_translation(
        &self,
        snapshot: &ResidentSnapshot,
        locator: TranslationErrorLocator<'_, '_>,
        target: FieldRef,
        source: &str,
    ) -> Result<(), DesignerError> {
        let document = snapshot.document();
        let locate = |error| locator.locate(&error, self.current_revision());
        // Request-local proposal identity and time never advance the resident counters.
        let mut lifecycle =
            designer_lifecycle(snapshot.document_scope(), document, &self.principal)
                .map_err(locate)?;
        let proposal = ProposalId::from("translate-a1/dry-run");
        let preview = lifecycle
            .propose_formula_update(
                snapshot.document_scope(),
                document,
                snapshot.revision(),
                FormulaUpdateRequest::new(
                    proposal.clone(),
                    SemanticRevision::from(locator.input.expected_revision.clone()),
                    target,
                    source,
                    self.principal.clone(),
                ),
                TrustedInstant::new(1),
            )
            .map_err(DesignerError::from)
            .and_then(|_| {
                designer_preview(
                    &mut lifecycle,
                    snapshot.document_scope(),
                    snapshot.document(),
                    snapshot.revision(),
                    &proposal,
                    &self.principal,
                    TrustedInstant::new(2),
                )
            });
        // Name a preview's constraint refusal the way the commit does, so it is not
        // mistaken for a syntax failure below.
        let preview = preview.map_err(|error| match &error {
            DesignerError::Lifecycle(PatchLifecycleError::ValidationFailed { report }) => {
                constraint_failure(document, &BTreeSet::new(), report).unwrap_or(error)
            }
            _ => error,
        });
        match preview {
            Ok(_) | Err(DesignerError::Lifecycle(PatchLifecycleError::NoChange)) => Ok(()),
            // The target column's value rule is judged when the update is committed, not here.
            Err(error)
                if error.failure_projection(self.current_revision()).code
                    == "field_constraint_violation" =>
            {
                Ok(())
            }
            Err(error) => Err(locate(error)),
        }
    }
}
