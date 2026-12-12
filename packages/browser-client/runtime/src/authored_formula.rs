use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use tachiko_formula_engine::{bind_expression, parse_expression};
use tachiko_workspace_engine::{
    formula_operations::FormulaUpdateRequest, patch_lifecycle::FormulaUpdateCommand,
};

use super::translate_a1::{bound_grid_expression, refusal};
use super::{
    A1GeometryInput, A1RefusalCode, DesignerError, DesignerRuntime, Document, FieldRef,
    FieldTarget, HistoryAction, HistoryEntry, PREFLIGHT_OCCURRENCE, PatchLifecycle,
    PatchLifecycleError, ProposalId, PublicationProjection, ResidentSnapshot, SemanticCommand,
    SemanticPatchBody, SemanticRevision, SessionProfile, Value, WorkingAdmission,
    constraint_failure, designer_execute, designer_lifecycle, designer_preview,
    ensure_document_profile, formula_sources, tracker_error, value_command,
};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AuthoredFormulaInput {
    pub text: String,
    pub geometry: A1GeometryInput,
}

#[derive(Clone)]
#[cfg_attr(test, derive(Debug))]
pub(super) struct FormulaHistoryEdit {
    target: FieldTarget,
    source: String,
    authored_a1: Option<String>,
}

impl FormulaHistoryEdit {
    pub(super) fn approx_bytes(&self) -> usize {
        self.target.entity.len()
            + self.target.field.len()
            + self.source.len()
            + self.authored_a1.as_deref().map_or(0, str::len)
    }
}

impl DesignerRuntime {
    pub(super) fn record_edit(
        &mut self,
        expected: &str,
        forward: Vec<SemanticCommand>,
        mut inverse: Vec<SemanticCommand>,
    ) -> Result<PublicationProjection, DesignerError> {
        if forward.is_empty() {
            return Err(PatchLifecycleError::NoChange.into());
        }
        let publication = self.publish_with_authored_undo(&mut inverse, |runtime| {
            runtime.publish_commands(expected, &forward)
        })?;
        self.record_history_entry(HistoryEntry::new(
            HistoryAction::Commands(forward),
            HistoryAction::Commands(inverse),
        ));
        Ok(publication)
    }

    pub(super) fn publish_with_authored_undo(
        &mut self,
        inverse: &mut Vec<SemanticCommand>,
        publish: impl FnOnce(&mut Self) -> Result<PublicationProjection, DesignerError>,
    ) -> Result<PublicationProjection, DesignerError> {
        let document = self.session.document();
        let before = document
            .authored_formulas
            .iter()
            .flat_map(|(entity, records)| {
                records.iter().map(move |(field, text)| {
                    let Value::Formula(expression) = &document.entities[entity].fields[field]
                    else {
                        unreachable!("authored text belongs to a stored formula");
                    };
                    (
                        FieldRef::new(entity.clone(), field.clone()),
                        expression.clone(),
                        text.clone(),
                    )
                })
            })
            .collect::<Vec<_>>();
        let publication = publish(self)?;
        let document = self.session.document();
        for (field, expression, text) in before
            .into_iter()
            .filter(|(field, _, text)| document.authored_formula(field) != Some(text.as_str()))
        {
            let current = document
                .entities
                .get(&field.entity)
                .and_then(|entity| entity.fields.get(&field.field));
            // A spelling-only edit restores text without rewriting the same field value.
            inverse.retain(|command| {
                !matches!(command, SemanticCommand::SetFieldValue { field: target, value }
                    if target == &field && Some(value) == current)
            });
            inverse.push(SemanticCommand::restore_authored_formula(
                field, expression, text,
            ));
        }
        Ok(publication)
    }

    pub(super) fn replay_formula_update(
        &mut self,
        expected: &str,
        edit: &FormulaHistoryEdit,
    ) -> Result<PublicationProjection, DesignerError> {
        self.publish_formula_update(
            expected,
            &edit.target,
            (&edit.source, edit.authored_a1.as_deref()),
            None,
        )
        .map(|(publication, _)| publication)
    }

    #[cfg(test)]
    pub(super) fn update_formula(
        &mut self,
        revision: &str,
        target: &FieldTarget,
        source: &str,
    ) -> Result<PublicationProjection, DesignerError> {
        self.edit_formula(revision, target, source, None)
    }

    pub(super) fn edit_formula(
        &mut self,
        expected_revision: &str,
        target: &FieldTarget,
        source: &str,
        authored: Option<&AuthoredFormulaInput>,
    ) -> Result<PublicationProjection, DesignerError> {
        let mut inverse = None;
        let source = source.strip_prefix('=').unwrap_or(source);
        let authored_a1 = authored
            .map(|input| self.admit_authored_formula(expected_revision, target, source, input))
            .transpose()?;
        let (publication, forward) = self.publish_formula_update(
            expected_revision,
            target,
            (source, authored_a1.as_deref()),
            Some(&mut inverse),
        )?;
        let inverse =
            inverse.ok_or_else(|| tracker_error("accepted formula inverse is unavailable"))?;
        self.record_history_entry(HistoryEntry::new(
            HistoryAction::FormulaUpdate(FormulaHistoryEdit {
                target: target.clone(),
                source: forward,
                authored_a1,
            }),
            inverse,
        ));
        Ok(publication)
    }

    fn formula_inverse_action(&self, target: &FieldTarget) -> Result<HistoryAction, DesignerError> {
        let field = target.as_field_ref();
        let snapshot = self.session.export_snapshot();
        let previous = snapshot
            .document()
            .entities
            .get(&field.entity)
            .ok_or_else(|| tracker_error("formula target is unavailable"))?
            .fields
            .get(&field.field);
        // A formula written into a blank cell undoes back to the blank cell.
        let Some(previous) = previous else {
            return Ok(HistoryAction::Commands(vec![value_command(&field, None)]));
        };
        match previous {
            value @ (Value::Number(_) | Value::Date(_) | Value::Text(_) | Value::Boolean(_)) => {
                Ok(HistoryAction::FormulaInverseRestore {
                    target: target.clone(),
                    value: value.clone(),
                })
            }
            Value::Formula(_) => Ok(HistoryAction::FormulaUpdate(FormulaHistoryEdit {
                target: target.clone(),
                authored_a1: snapshot
                    .document()
                    .authored_formula(&field)
                    .map(str::to_owned),
                source: self
                    .formula_sources
                    .get(&field)
                    .cloned()
                    .ok_or_else(|| tracker_error("previous formula source is unavailable"))?,
            })),
            Value::Reference(_) => Err(tracker_error(
                "formula authoring requires a scalar prior value",
            )),
        }
    }

    /// A formula whose result breaks its column's constraint, or a dependent
    /// field's, gets the same typed refusal as a scalar edit (#578).
    fn publish_formula_update(
        &mut self,
        expected_revision: &str,
        target: &FieldTarget,
        formula: (&str, Option<&str>),
        inverse: Option<&mut Option<HistoryAction>>,
    ) -> Result<(PublicationProjection, String), DesignerError> {
        self.publish_formula_update_unmapped(expected_revision, target, formula, inverse)
            .map_err(|error| match &error {
                DesignerError::Lifecycle(PatchLifecycleError::ValidationFailed { report }) => {
                    constraint_failure(
                        self.session.export_snapshot().document(),
                        &BTreeSet::new(),
                        report,
                    )
                    .unwrap_or(error)
                }
                _ => error,
            })
    }

    fn publish_formula_update_unmapped(
        &mut self,
        expected_revision: &str,
        target: &FieldTarget,
        (source, authored_a1): (&str, Option<&str>),
        inverse: Option<&mut Option<HistoryAction>>,
    ) -> Result<(PublicationProjection, String), DesignerError> {
        let snapshot = self.session.export_snapshot();
        // This app-private human request owns its complete lifecycle. Keep
        // admitted-but-unpublishable candidates and finished proposal evidence
        // request-local rather than retaining them in the resident session.
        let mut lifecycle = designer_lifecycle(
            snapshot.document_scope(),
            snapshot.document(),
            &self.principal,
        )?;
        let proposal_id = self.next_proposal_id()?;
        lifecycle.propose_formula_update(
            snapshot.document_scope(),
            snapshot.document(),
            snapshot.revision(),
            FormulaUpdateRequest::new(
                proposal_id.clone(),
                SemanticRevision::from(expected_revision.to_owned()),
                target.as_field_ref(),
                source,
                self.principal.clone(),
            )
            .with_authored_a1(authored_a1.map(str::to_owned)),
            self.clock.tick(),
        )?;
        let proposal = designer_preview(
            &mut lifecycle,
            snapshot.document_scope(),
            snapshot.document(),
            snapshot.revision(),
            &proposal_id,
            &self.principal,
            self.clock.tick(),
        )?;
        // Use the admitted bound command from this exact authorized preview.
        // The full open-time profile must pass before publication, including
        // formula count, aggregate strings and every bounded projection.
        let SemanticPatchBody::Command(SemanticCommand::FormulaUpdate(command)) =
            proposal.exact_change().body()
        else {
            return Err(tracker_error(
                "formula proposal did not contain one admitted formula command",
            ));
        };
        if let Some(inverse) = inverse {
            *inverse = Some(self.formula_inverse_action(target)?);
        }
        let (working_admission, forward) =
            self.preflight_admitted_formula(snapshot.document(), command)?;
        let publication = self.execute_formula_update(
            &snapshot,
            &mut lifecycle,
            &proposal_id,
            working_admission,
        )?;
        Ok((publication, forward))
    }

    pub(super) fn execute_formula_update(
        &mut self,
        snapshot: &ResidentSnapshot,
        lifecycle: &mut PatchLifecycle,
        proposal_id: &ProposalId,
        working_admission: Option<WorkingAdmission>,
    ) -> Result<PublicationProjection, DesignerError> {
        let invalidation = {
            let execute_now = self.clock.tick();
            let mut publication = self.session.publication_authority(&mut self.clock);
            let receipt = designer_execute(
                lifecycle,
                proposal_id,
                &self.principal,
                &mut publication,
                execute_now,
            )?;
            publication
                .projection_invalidation_for(
                    snapshot.document_scope(),
                    &receipt.base_revision,
                    &receipt.resulting_revision,
                )
                .ok_or(DesignerError::MissingInvalidation)?
                .clone()
        };
        self.refresh_structure();
        if let Some(admission) = working_admission {
            self.working_admission = Some(admission);
        }
        if let Ok(sources) = self.session.formula_source_projections() {
            self.formula_sources = sources;
        }
        Ok(self.published_projection(&invalidation))
    }

    fn preflight_admitted_formula(
        &self,
        document: &Document,
        command: &FormulaUpdateCommand,
    ) -> Result<(Option<WorkingAdmission>, String), DesignerError> {
        let mut candidate = document.clone();
        let entity = candidate
            .entities
            .get_mut(&command.target().entity)
            .ok_or_else(|| tracker_error("admitted formula target is unavailable"))?;
        entity.fields.insert(
            command.target().field.clone(),
            Value::Formula(command.expression().clone()),
        );
        candidate.set_authored_formula(command.target(), command.authored_a1().map(str::to_owned));
        let forward = formula_sources(&candidate)?
            .get(command.target())
            .cloned()
            .ok_or_else(|| tracker_error("accepted formula source is unavailable"))?;
        let working_admission = self.preflight_formula_candidate(candidate)?;
        Ok((working_admission, forward))
    }

    pub(super) fn preflight_formula_candidate(
        &self,
        candidate: Document,
    ) -> Result<Option<WorkingAdmission>, DesignerError> {
        if !self.presentation.is_empty() {
            self.preflight_presentation(
                &candidate,
                &self.presentation,
                self.imported.as_ref().map(|state| &state.metadata),
            )?;
        }
        match self.profile {
            // Working size never rebuilds the occurrence; it re-proves only its
            // own document bounds against the exact candidate.
            SessionProfile::WorkingSize => {
                ensure_document_profile(&candidate, SessionProfile::WorkingSize)?;
                self.ensure_working_saved_bytes_for(&candidate)?;
                return Self::measure_working_admission(&candidate).map(Some);
            }
            SessionProfile::TextCapacity | SessionProfile::Ordinary if self.opened_from_v3 => {
                Self::from_document_profile_with_opened(
                    candidate,
                    PREFLIGHT_OCCURRENCE,
                    self.profile,
                )?;
            }
            SessionProfile::TextCapacity | SessionProfile::Ordinary => {
                Self::from_document_profile(candidate, PREFLIGHT_OCCURRENCE, self.profile)?;
            }
        }
        Ok(None)
    }

    fn admit_authored_formula(
        &self,
        revision: &str,
        target: &FieldTarget,
        source: &str,
        input: &AuthoredFormulaInput,
    ) -> Result<String, DesignerError> {
        self.check_revision(revision)?;
        let document = self.session.document();
        let target = target.as_field_ref();
        let mismatch = || refusal(A1RefusalCode::AuthoredFormulaMismatch);
        let collection = &document
            .entities
            .get(&target.entity)
            .ok_or_else(|| refusal(A1RefusalCode::InvalidGeometry))?
            .schema;
        let text = input.text.strip_prefix('=').unwrap_or(&input.text);
        if text.len() > 4096 {
            return Err(mismatch());
        }
        let expression = bound_grid_expression(
            document,
            (collection.as_str(), &target),
            &input.geometry,
            text,
        )?;
        let expected = self
            .unchanged_positional_lookup(document, &target, &input.geometry, text)
            .unwrap_or(&expression);
        let normalized = normalize_authored_text(text);
        let source_matches = parse_expression(source)
            .ok()
            .and_then(|parsed| bind_expression(document, &target, &parsed).ok())
            .is_some_and(|bound| &bound == expected);
        if !source_matches {
            return Err(mismatch());
        }
        Ok(normalized)
    }
}

/// Capitalize function tokens and remove padding just inside parentheses.
/// Preserve sheet names and string literals, including doubled quote escapes.
fn normalize_authored_text(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut quote = None;
    let mut cursor = 0;
    while let Some(ch) = text[cursor..].chars().next() {
        let start = cursor;
        cursor += ch.len_utf8();
        match ch {
            next if quote.is_some() || matches!(next, '\'' | '"') => {
                update_quote(&mut quote, next);
                output.push(next);
            }
            next if next.is_ascii_alphabetic() || next == '_' => {
                cursor = identifier_end(text, cursor);
                write_identifier(&mut output, text, start, cursor);
            }
            next if !is_inner_padding(text, start, next) => output.push(next),
            _ => {}
        }
    }
    output
}

fn update_quote(quote: &mut Option<char>, ch: char) {
    match *quote {
        Some(open) if ch == open => *quote = None,
        None => *quote = Some(ch),
        _ => {}
    }
}

fn write_identifier(output: &mut String, text: &str, start: usize, end: usize) {
    let name = &text[start..end];
    if text[end..].trim_start().starts_with('(') {
        output.push_str(&name.to_ascii_uppercase());
    } else {
        output.push_str(name);
    }
}

fn identifier_end(text: &str, mut cursor: usize) -> usize {
    while let Some(ch) = text[cursor..].chars().next() {
        if !(ch.is_alphanumeric() || "_$!.".contains(ch)) {
            break;
        }
        cursor += ch.len_utf8();
    }
    cursor
}

fn is_inner_padding(text: &str, at: usize, ch: char) -> bool {
    ch.is_ascii_whitespace()
        && (text[..at].trim_end().ends_with('(') || text[at..].trim_start().starts_with(')'))
}
