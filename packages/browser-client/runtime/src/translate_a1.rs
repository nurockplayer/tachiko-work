//! Read-only A1 authoring boundary over the import translator and formula admission.
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use tachiko_formula_engine::{bind_expression, parse_expression, project_expression};
use tachiko_workspace_engine::patch_lifecycle::{ProposalId, SemanticRevision, TrustedInstant};
use tachiko_workspace_engine::{
    ColumnRef, Document, Expression, FieldRef, FieldType, RangeAggregateFunction, Value,
};

use crate::interop_document::{
    A1ColumnMode, A1Geometry, ExportCell, ExportColumn, FormulaReferences, column_letters,
    criterion_type, excel_extremum, parse_a1_address, positional_aggregate_source,
    qualified_a1_range, render_expression, row_is_absolute, stored_a1_span, translate_a1_with,
    vertical_a1_range,
};
use crate::{
    DesignerError, DesignerRuntime, FormulaUpdateRequest, constraint_failure, designer_lifecycle,
    designer_preview,
};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct A1SheetGeometry {
    pub collection_id: String,
    /// 1-based header position; zero means row 1 is data in a headerless table.
    pub header_row: usize,
    pub rows: Vec<String>,
    pub columns: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct A1GeometryInput {
    pub header_row: usize,
    pub rows: Vec<String>,
    pub columns: Vec<String>,
    #[serde(default)]
    pub sheets: BTreeMap<String, A1SheetGeometry>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TranslateA1FormulaInput {
    pub expected_revision: String,
    pub collection_id: String,
    pub row_entity_id: String,
    pub target_field_id: String,
    pub text: String,
    pub geometry: A1GeometryInput,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RenderA1FormulaInput {
    pub expected_revision: String,
    pub collection_id: String,
    pub row_entity_id: String,
    pub target_field_id: String,
    pub geometry: A1GeometryInput,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct A1TokenSpan {
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum A1TranslationNote {
    RelativeCopySemanticsChanged,
    RangeTracksCollection,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum A1RefusalCode {
    UnknownSheet,
    OutOfBounds,
    HeaderReference,
    UnsupportedRange,
    UnsupportedCriterion,
    UnsupportedFunction,
    UnsupportedOperator,
    FormulaSyntax,
    FormulaTypeMismatch,
    FormulaCycle,
    InvalidGeometry,
    StaleRevision,
}

impl A1RefusalCode {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::UnknownSheet => "unknown_sheet",
            Self::OutOfBounds => "out_of_bounds",
            Self::HeaderReference => "header_reference",
            Self::UnsupportedRange => "unsupported_range",
            Self::UnsupportedCriterion => "unsupported_criterion",
            Self::UnsupportedFunction => "unsupported_function",
            Self::UnsupportedOperator => "unsupported_operator",
            Self::FormulaSyntax => "formula_syntax",
            Self::FormulaTypeMismatch => "formula_type_mismatch",
            Self::FormulaCycle => "formula_cycle",
            Self::InvalidGeometry => "invalid_geometry",
            Self::StaleRevision => "stale_revision",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct A1Translation {
    pub revision: String,
    pub source: String,
    pub notes: Vec<A1TranslationNote>,
}

fn refusal(code: A1RefusalCode) -> DesignerError {
    DesignerError::A1Translation {
        code,
        span: A1TokenSpan { start: 0, end: 0 },
    }
}

fn has_positional_lookup(expression: &Expression) -> bool {
    matches!(expression, Expression::Lookup { rows: Some(_), .. })
        || expression.children().into_iter().any(has_positional_lookup)
}

fn grid_address(address: &str) -> Result<(usize, usize), DesignerError> {
    parse_a1_address(address).map_err(|_| {
        let address = address.strip_prefix('$').unwrap_or(address);
        let letters = address.bytes().take_while(u8::is_ascii_alphabetic).count();
        let row = address[letters..]
            .strip_prefix('$')
            .unwrap_or(&address[letters..]);
        let code =
            if letters > 0 && !row.is_empty() && row.bytes().all(|byte| byte.is_ascii_digit()) {
                A1RefusalCode::OutOfBounds
            } else {
                A1RefusalCode::FormulaSyntax
            };
        refusal(code)
    })
}

fn validate_sheet(sheet: &A1SheetGeometry, document: &Document) -> Result<(), DesignerError> {
    let invalid = || refusal(A1RefusalCode::InvalidGeometry);
    let schema = document
        .schemas
        .get(sheet.collection_id.as_str())
        .ok_or_else(invalid)?;
    if (sheet.header_row == 0 && !schema.headerless)
        || sheet.header_row.checked_add(sheet.rows.len()).is_none()
        || sheet.columns.len() != schema.fields.len()
        || sheet.columns.iter().collect::<BTreeSet<_>>().len() != sheet.columns.len()
        || sheet.rows.iter().collect::<BTreeSet<_>>().len() != sheet.rows.len()
        || sheet
            .columns
            .iter()
            .any(|id| !schema.fields.contains_key(id.as_str()))
        || sheet.rows.iter().any(|id| {
            document
                .entities
                .get(id.as_str())
                .is_none_or(|entity| entity.schema != schema.id)
        })
    {
        return Err(invalid());
    }
    Ok(())
}

struct GridGeometry<'a> {
    sheets: Vec<(&'a str, A1SheetGeometry)>,
    owner: &'a str,
    auto_lookup_results: bool,
    notes: BTreeSet<A1TranslationNote>,
    tokens: Vec<(A1TokenSpan, std::ops::Range<usize>)>,
    /// The first conditional column's sheet and row span, for the same-rows rule.
    conditional_span: Option<(usize, usize, usize)>,
}

/// One vertical range argument, resolved against a grid.
struct GridColumn<'a, 'doc> {
    sheet: usize,
    first_row: usize,
    last_row: usize,
    field_id: &'a str,
    header_row: usize,
    stored_count: usize,
    schema_key: &'doc str,
    field_key: &'doc str,
    field_type: FieldType,
    rows: &'a [String],
}

impl GridColumn<'_, '_> {
    fn covers_column(&self) -> bool {
        self.stored_count != 0
            && (self.first_row == self.header_row
                || Some(self.first_row) == self.header_row.checked_sub(1))
            && self.last_row.checked_add(1) == self.header_row.checked_add(self.stored_count)
    }
}

impl<'a> GridGeometry<'a> {
    fn translate_text(&mut self, text: &str, document: &Document) -> Result<String, DesignerError> {
        translate_a1_with(text, self, 0, document)
            .map(|(source, _)| source)
            .map_err(|error| {
                if matches!(error, DesignerError::A1Translation { .. }) {
                    error
                } else {
                    self.locate(error, 0, text.len())
                }
            })
    }

    fn add_named_sheets(
        &mut self,
        sheets: &'a BTreeMap<String, A1SheetGeometry>,
        document: &Document,
    ) -> Result<(), DesignerError> {
        let mut names = BTreeSet::new();
        for (name, sheet) in sheets {
            if name.is_empty() || !names.insert(name.to_lowercase()) {
                return Err(refusal(A1RefusalCode::InvalidGeometry));
            }
            validate_sheet(sheet, document)?;
            self.sheets.push((name, sheet.clone()));
        }
        Ok(())
    }

    fn source_span(&self, position: usize) -> A1TokenSpan {
        self.tokens
            .iter()
            .find(|(_, output)| output.contains(&position))
            .or_else(|| self.tokens.last())
            .map_or(A1TokenSpan { start: 0, end: 0 }, |(span, _)| *span)
    }

    /// Resolve `argument` as one range covering exactly one whole data column.
    fn whole_column<'doc>(
        &self,
        argument: &str,
        current: usize,
        document: &'doc Document,
    ) -> Result<GridColumn<'_, 'doc>, DesignerError> {
        let column = self.vertical_column(argument, current, document)?;
        if column.stored_count != column.rows.len() || !column.covers_column() {
            return Err(refusal(A1RefusalCode::UnsupportedRange));
        }
        Ok(column)
    }

    fn vertical_column<'doc>(
        &self,
        argument: &str,
        current: usize,
        document: &'doc Document,
    ) -> Result<GridColumn<'_, 'doc>, DesignerError> {
        let invalid = || refusal(A1RefusalCode::UnsupportedRange);
        let (name, range) = qualified_a1_range(argument);
        let sheet = name
            .as_deref()
            .map_or(Ok(current), |name| self.sheet(name))?;
        let (column, first_row, last_row) = vertical_a1_range(range).ok_or_else(invalid)?;
        let grid = &self.sheets[sheet].1;
        let schema = document
            .schemas
            .get(grid.collection_id.as_str())
            .ok_or_else(invalid)?;
        let field_id = grid.columns.get(column).ok_or_else(invalid)?;
        let field = schema.fields.get(field_id.as_str()).ok_or_else(invalid)?;
        let stored_count = document
            .entities
            .values()
            .filter(|entity| entity.schema == schema.id)
            .count();
        Ok(GridColumn {
            sheet,
            first_row,
            last_row,
            field_id,
            header_row: grid.header_row,
            stored_count,
            schema_key: schema.key.as_str(),
            field_key: field.key.as_str(),
            field_type: field.field_type.clone(),
            rows: &grid.rows,
        })
    }
}

impl A1Geometry for GridGeometry<'_> {
    fn sheet(&self, name: &str) -> Result<usize, DesignerError> {
        self.sheets
            .iter()
            .position(|(label, _)| label.to_lowercase() == name.to_lowercase())
            .ok_or_else(|| refusal(A1RefusalCode::UnknownSheet))
    }

    fn cell(
        &mut self,
        sheet: usize,
        address: &str,
        document: &Document,
        references: &mut FormulaReferences,
    ) -> Result<String, DesignerError> {
        let (column, row) = grid_address(address)?;
        let grid = &self.sheets[sheet].1;
        if row < grid.header_row {
            return Err(refusal(A1RefusalCode::HeaderReference));
        }
        let entity_id = grid
            .rows
            .get(row - grid.header_row)
            .ok_or_else(|| refusal(A1RefusalCode::OutOfBounds))?;
        let field_id = grid
            .columns
            .get(column)
            .ok_or_else(|| refusal(A1RefusalCode::OutOfBounds))?;
        let entity = &document.entities[entity_id.as_str()];
        let field = &document.schemas[&entity.schema].fields[field_id.as_str()];
        let row_absolute = row_is_absolute(address);
        let same_row = grid.collection_id == self.sheets[0].1.collection_id
            && entity_id == self.owner
            && !row_absolute;
        if !same_row && !row_absolute {
            self.notes
                .insert(A1TranslationNote::RelativeCopySemanticsChanged);
        }
        references
            .cells
            .insert(FieldRef::new(entity_id.clone(), field_id.clone()));
        Ok(format!(
            "[{}.{}{}]",
            if same_row { "" } else { entity.key.as_str() },
            if address.starts_with('$') { "$" } else { "" },
            field.key.as_str()
        ))
    }

    fn aggregate(
        &mut self,
        argument: &str,
        current: usize,
        aggregate: RangeAggregateFunction,
        document: &Document,
        _references: &mut FormulaReferences,
    ) -> Result<String, DesignerError> {
        let column = self.vertical_column(argument, current, document)?;
        let address = format!("{}.{}", column.schema_key, column.field_key);
        let suffix = aggregate.suffix();
        if column.field_type == FieldType::Number && column.covers_column() {
            self.notes.insert(A1TranslationNote::RangeTracksCollection);
            let suffix = if aggregate == RangeAggregateFunction::Sum {
                "total"
            } else {
                suffix
            };
            return Ok(format!("[{address}:{suffix}]"));
        }
        if !matches!(column.field_type, FieldType::Number | FieldType::Auto) {
            return Err(refusal(A1RefusalCode::UnsupportedRange));
        }
        let span = stored_a1_span(column.first_row, column.last_row, column.header_row)
            .ok_or_else(|| refusal(A1RefusalCode::UnsupportedRange))?;
        Ok(positional_aggregate_source(&address, aggregate, span))
    }

    fn column(
        &mut self,
        argument: &str,
        current: usize,
        mode: A1ColumnMode,
        document: &Document,
        references: &mut FormulaReferences,
    ) -> Result<String, DesignerError> {
        let column = if mode.is_lookup() {
            self.vertical_column(argument, current, document)?
        } else {
            self.whole_column(argument, current, document)?
        };
        let auto_result = mode == A1ColumnMode::LookupResult
            && self.auto_lookup_results
            && column.field_type == FieldType::Auto;
        if mode.needs_number() && column.field_type != FieldType::Number && !auto_result {
            return Err(refusal(A1RefusalCode::UnsupportedRange));
        }
        let span = (column.sheet, column.first_row, column.last_row);
        if self.conditional_span.is_some_and(|first| first != span) {
            return Err(refusal(A1RefusalCode::UnsupportedRange));
        }
        if mode.is_lookup() && !column.covers_column() {
            let (first, last) =
                stored_a1_span(column.first_row, column.last_row, column.header_row)
                    .ok_or_else(|| refusal(A1RefusalCode::UnsupportedRange))?;
            let rendered = format!(
                "[{}.{}:column:{first}:{last}]",
                column.schema_key, column.field_key
            );
            self.conditional_span = Some(span);
            return Ok(rendered);
        }
        // Conditional column forms read data rows only.
        if column.last_row + 1 - column.first_row != column.stored_count {
            return Err(refusal(A1RefusalCode::UnsupportedRange));
        }
        for row in column.rows {
            references
                .cells
                .insert(FieldRef::new(row.clone(), column.field_id.to_owned()));
        }
        let rendered = format!("[{}.{}:column]", column.schema_key, column.field_key);
        self.conditional_span = Some(span);
        self.notes.insert(A1TranslationNote::RangeTracksCollection);
        Ok(rendered)
    }

    fn begin_conditional(&mut self) {
        self.conditional_span = None;
    }

    fn record_token(&mut self, start: usize, end: usize, output_start: usize, output_end: usize) {
        self.tokens
            .push((A1TokenSpan { start, end }, output_start..output_end));
    }
    fn unknown_function(&self) -> DesignerError {
        refusal(A1RefusalCode::UnsupportedFunction)
    }
    fn operator(&self, ch: char) -> Result<(), DesignerError> {
        if ch == ':' {
            return Err(refusal(A1RefusalCode::UnsupportedRange));
        }
        if matches!(ch, '&' | '^' | '@' | '#') {
            return Err(refusal(A1RefusalCode::UnsupportedOperator));
        }
        Ok(())
    }
    fn locate(&self, error: DesignerError, start: usize, end: usize) -> DesignerError {
        let code = if let DesignerError::A1Translation { code, .. } = error {
            code
        } else {
            A1RefusalCode::FormulaSyntax
        };
        DesignerError::A1Translation {
            code,
            span: A1TokenSpan { start, end },
        }
    }
}

impl DesignerRuntime {
    fn unchanged_positional_lookup(
        &self,
        input: &TranslateA1FormulaInput,
        document: &Document,
        target: &FieldRef,
    ) -> Result<Option<A1Translation>, DesignerError> {
        let expression = match document.entities[&target.entity].fields.get(&target.field) {
            Some(Value::Formula(expression)) if has_positional_lookup(expression) => expression,
            _ => return Ok(None),
        };
        // A finite span covering the current data renders the same as a whole column.
        let Ok(mut rendered) = self.render_a1_formula(&RenderA1FormulaInput {
            expected_revision: input.expected_revision.clone(),
            collection_id: input.collection_id.clone(),
            row_entity_id: input.row_entity_id.clone(),
            target_field_id: input.target_field_id.clone(),
            geometry: input.geometry.clone(),
        }) else {
            return Ok(None);
        };
        if rendered.source != input.text {
            return Ok(None);
        }
        rendered.source = project_expression(document, target, expression)
            .map_err(|_| refusal(A1RefusalCode::FormulaSyntax))?;
        Ok(Some(rendered))
    }

    /// Render a stored formula against the caller's revision-pinned grid geometry.
    ///
    /// # Errors
    /// Returns a refusal for stale or invalid geometry, a non-formula target,
    /// or a stored reference outside the supplied grid.
    #[allow(clippy::too_many_lines)] // Keep the revision-pinned reverse mapping together.
    pub fn render_a1_formula(
        &self,
        input: &RenderA1FormulaInput,
    ) -> Result<A1Translation, DesignerError> {
        if self.current_revision() != input.expected_revision {
            return Err(refusal(A1RefusalCode::StaleRevision));
        }
        let document = self.session.document();
        let current = A1SheetGeometry {
            collection_id: input.collection_id.clone(),
            header_row: input.geometry.header_row,
            rows: input.geometry.rows.clone(),
            columns: input.geometry.columns.clone(),
        };
        validate_sheet(&current, document)?;
        if !current.rows.contains(&input.row_entity_id)
            || !current.columns.contains(&input.target_field_id)
        {
            return Err(refusal(A1RefusalCode::InvalidGeometry));
        }
        let target = FieldRef::new(input.row_entity_id.clone(), input.target_field_id.clone());
        let Some(Value::Formula(expression)) =
            document.entities[&target.entity].fields.get(&target.field)
        else {
            return Err(refusal(A1RefusalCode::FormulaSyntax));
        };
        let mut addresses = BTreeMap::new();
        let mut columns = BTreeMap::new();
        let mut names = BTreeSet::new();
        for (name, grid) in std::iter::once(("", &current)).chain(
            input
                .geometry
                .sheets
                .iter()
                .map(|(name, grid)| (name.as_str(), grid)),
        ) {
            if !names.insert(name.to_lowercase()) {
                return Err(refusal(A1RefusalCode::InvalidGeometry));
            }
            validate_sheet(grid, document)?;
            let schema = &document.schemas[grid.collection_id.as_str()];
            let whole = document
                .entities
                .values()
                .filter(|entity| entity.schema == schema.id)
                .count()
                == grid.rows.len();
            let quoted = name.replace('\'', "''");
            for (column, field_id) in grid.columns.iter().enumerate() {
                let field = &schema.fields[field_id.as_str()];
                let letters = column_letters(column);
                columns
                    .entry(ColumnRef::new(grid.collection_id.clone(), field_id.clone()))
                    .or_insert_with(|| {
                        ExportColumn::for_grid(
                            &quoted,
                            &letters,
                            (grid.header_row, grid.rows.len() * usize::from(whole)),
                            Some(field.field_type.clone()),
                        )
                    });
                for (row, entity) in grid.rows.iter().enumerate() {
                    addresses
                        .entry(FieldRef::new(entity.clone(), field_id.clone()))
                        .or_insert_with(|| {
                            ExportCell::new(
                                quoted.clone(),
                                letters.clone(),
                                grid.header_row + row + 1,
                                criterion_type(
                                    Some(&field.field_type),
                                    document.entities[entity.as_str()]
                                        .fields
                                        .get(field_id.as_str()),
                                ),
                                !field.required,
                            )
                            .with_collection(&grid.collection_id)
                            .with_legacy_relative_column()
                        });
                }
            }
        }
        let source = render_expression(expression, &target, &addresses, &columns)
            .map_err(|_| refusal(A1RefusalCode::OutOfBounds))?;
        Ok(A1Translation {
            revision: self.current_revision().to_owned(),
            source,
            notes: Vec::new(),
        })
    }

    /// Translate explicit grid coordinates without changing the resident occurrence.
    ///
    /// # Errors
    /// Returns a typed, located refusal for invalid geometry, unsupported text,
    /// stale revisions, or failed formula admission.
    #[allow(clippy::too_many_lines)] // Keep the read-only admission sequence together.
    pub fn translate_a1_formula(
        &self,
        input: &TranslateA1FormulaInput,
    ) -> Result<A1Translation, DesignerError> {
        use A1RefusalCode::{FormulaSyntax, InvalidGeometry, StaleRevision};
        if self.current_revision() != input.expected_revision {
            return Err(refusal(StaleRevision));
        }
        let snapshot = self.session.export_snapshot();
        let document = snapshot.document();
        let current = A1SheetGeometry {
            collection_id: input.collection_id.clone(),
            header_row: input.geometry.header_row,
            rows: input.geometry.rows.clone(),
            columns: input.geometry.columns.clone(),
        };
        validate_sheet(&current, document)?;
        if !current.rows.contains(&input.row_entity_id)
            || !current.columns.contains(&input.target_field_id)
        {
            return Err(refusal(InvalidGeometry));
        }
        let mut geometry = GridGeometry {
            sheets: vec![("", current)],
            owner: &input.row_entity_id,
            auto_lookup_results: document.schemas[input.collection_id.as_str()].fields
                [input.target_field_id.as_str()]
            .field_type
                == FieldType::Auto,
            notes: BTreeSet::new(),
            tokens: Vec::new(),
            conditional_span: None,
        };
        geometry.add_named_sheets(&input.geometry.sheets, document)?;
        let source = geometry.translate_text(&input.text, document)?;
        let target = FieldRef::new(input.row_entity_id.clone(), input.target_field_id.clone());
        if let Some(unchanged) = self.unchanged_positional_lookup(input, document, &target)? {
            return Ok(unchanged);
        }
        let locate = |error: DesignerError| {
            let failure = error.failure_projection(self.current_revision());
            let nonnumeric_target = matches!(&error,
                DesignerError::Lifecycle(tachiko_workspace_engine::patch_lifecycle::PatchLifecycleError::CommandRejected { source })
                if matches!(source.as_ref(), tachiko_workspace_engine::WorkspaceError::NonNumericFormulaField { .. }));
            let code = match failure.code.as_str() {
                "formula_cycle" => A1RefusalCode::FormulaCycle,
                "formula_type_mismatch" => A1RefusalCode::FormulaTypeMismatch,
                _ if nonnumeric_target => A1RefusalCode::FormulaTypeMismatch,
                _ => FormulaSyntax,
            };
            let reference = failure
                .diagnostics
                .iter()
                .flat_map(|diagnostic| &diagnostic.facts)
                .find(|fact| fact.name == "reference")
                .map(|fact| format!("[{}]", fact.value));
            let position = reference
                .as_ref()
                .and_then(|reference| {
                    source.find(reference).or_else(|| {
                        let prefix = format!(
                            "[{}.",
                            document.entities[input.row_entity_id.as_str()].key.as_str()
                        );
                        reference
                            .strip_prefix(&prefix)
                            .and_then(|field| source.find(&format!("[.{field}")))
                    })
                })
                .or_else(|| {
                    failure
                        .diagnostics
                        .iter()
                        .flat_map(|diagnostic| &diagnostic.subjects)
                        .filter_map(|subject| {
                            let tachiko_workspace_engine::SemanticSubject::EntityField(reference) =
                                subject
                            else {
                                return None;
                            };
                            let entity = document.entities.get(&reference.entity)?;
                            let schema = document.schemas.get(&entity.schema)?;
                            let field = schema.fields.get(&reference.field)?;
                            let fixed = format!("[{}.{}]", entity.key.as_str(), field.key.as_str());
                            source
                                .find(&fixed)
                                .or_else(|| {
                                    if reference.entity.as_str() == input.row_entity_id {
                                        source.find(&format!("[.{}]", field.key.as_str()))
                                    } else {
                                        None
                                    }
                                })
                                .or_else(|| {
                                    let aggregate =
                                        format!("[{}.{}:", schema.key.as_str(), field.key.as_str());
                                    geometry
                                        .tokens
                                        .iter()
                                        .find(|(_, output)| {
                                            source[output.clone()].starts_with(&aggregate)
                                        })
                                        .map(|(_, output)| output.start)
                                })
                        })
                        .min()
                })
                .or_else(|| {
                    source.find(&format!(
                        "[.{}]",
                        document.schemas[input.collection_id.as_str()].fields
                            [input.target_field_id.as_str()]
                        .key
                        .as_str()
                    ))
                })
                .unwrap_or(0);
            DesignerError::A1Translation {
                code,
                span: geometry.source_span(position),
            }
        };
        let unbound = parse_expression(&source).map_err(|error| DesignerError::A1Translation {
            code: FormulaSyntax,
            span: geometry.source_span(error.position),
        })?;
        let expression = bind_expression(document, &target, &unbound).map_err(|error| {
            locate(
                tachiko_workspace_engine::WorkspaceError::FormulaBinding {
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
        let source = if let Some(position) = extremum_position {
            let guard_refusal = || DesignerError::A1Translation {
                code: FormulaSyntax,
                span: geometry.source_span(position),
            };
            let guarded =
                excel_extremum(expression, &target, document).map_err(|_| guard_refusal())?;
            project_expression(document, &target, &guarded).map_err(|_| guard_refusal())?
        } else {
            source.clone()
        };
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
                    SemanticRevision::from(input.expected_revision.clone()),
                    target,
                    &source,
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
            DesignerError::Lifecycle(
                tachiko_workspace_engine::patch_lifecycle::PatchLifecycleError::ValidationFailed {
                    report,
                },
            ) => constraint_failure(document, &BTreeSet::new(), report).unwrap_or(error),
            _ => error,
        });
        match preview {
            Ok(_)
            | Err(DesignerError::Lifecycle(
                tachiko_workspace_engine::patch_lifecycle::PatchLifecycleError::NoChange,
            )) => {}
            // The target column's value rule is judged when the update is committed, not here.
            Err(error)
                if error.failure_projection(self.current_revision()).code
                    == "field_constraint_violation" => {}
            Err(error) => return Err(locate(error)),
        }
        Ok(A1Translation {
            revision: self.current_revision().to_owned(),
            source,
            notes: geometry.notes.into_iter().collect(),
        })
    }
}
