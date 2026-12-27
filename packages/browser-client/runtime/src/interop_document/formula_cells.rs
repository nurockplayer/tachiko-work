use tachiko_formula_engine::{CellFailureCode, FormulaBindError, RetainedCalculationState};
use tachiko_workspace_engine::{ColumnAggregateFunction, WorkspaceError};

use super::{
    A1Geometry, AddressIndex, BTreeMap, BTreeSet, ColumnRef, DesignerError, DesignerRuntime,
    Document, EntityId, ExportA1Maps, Expression, FidelityCategory, FidelityFinding, FieldId,
    FieldRef, FieldType, InteropMetadata, MAX_PROFILE_STRING_BYTES, OutputProfile,
    PendingImportFormula, SourceValue, SourceWorkbook, bind_import_formula, export_a1_maps,
    export_expression, import_formula_order, tracker_error,
};
use crate::FormulaCalculationOutcome;

const DELETED_REFERENCE: &str = CellFailureCode::Reference.display();
const FOOTER_RANGE_VALUE_ONLY: &str = "positional_range_footer_value_only";

#[derive(Default)]
pub(super) struct FormulaOutput {
    pub(super) compact_binary: bool,
    pub(super) present: BTreeSet<FieldRef>,
}

pub(crate) fn render_expression(
    expression: &Expression,
    owner: &FieldRef,
    addresses: &BTreeMap<FieldRef, super::ExportCell>,
    columns: &BTreeMap<super::ColumnRef, super::ExportColumn>,
) -> Result<String, DesignerError> {
    super::export_in(
        expression,
        owner,
        addresses,
        columns,
        &FormulaOutput {
            compact_binary: true,
            ..FormulaOutput::default()
        },
    )
}

/// The field a direct reference names, resolved against the formula's owner.
pub(super) fn direct_reference(argument: &Expression, owner: &FieldRef) -> Option<FieldRef> {
    match argument {
        Expression::Reference(reference) | Expression::AnchoredReference(reference) => {
            Some(reference.clone())
        }
        Expression::SameRowReference(field) | Expression::AnchoredSameRowReference(field) => {
            Some(FieldRef::new(owner.entity.clone(), field.clone()))
        }
        _ => None,
    }
}

/// The references known present in the else branch of `IF(condition, ...)`.
pub(super) fn guarded_present(
    condition: &Expression,
    owner: &FieldRef,
    present: &BTreeSet<FieldRef>,
) -> BTreeSet<FieldRef> {
    let mut present = present.clone();
    if let Expression::IsBlank(argument) = condition {
        present.extend(direct_reference(argument, owner));
    }
    present
}

pub(super) fn export_if(
    expression: &Expression,
    owner: &FieldRef,
    addresses: &BTreeMap<FieldRef, super::ExportCell>,
    columns: &BTreeMap<super::ColumnRef, super::ExportColumn>,
    output: &FormulaOutput,
) -> Result<String, DesignerError> {
    let Expression::If {
        condition,
        then_value,
        else_value,
    } = expression
    else {
        unreachable!("IF renderer called with a non-IF expression")
    };
    let guarded = FormulaOutput {
        compact_binary: output.compact_binary,
        present: guarded_present(condition, owner, &output.present),
    };
    Ok(format!(
        "IF({},{},{})",
        super::export_in(condition, owner, addresses, columns, output)?,
        super::export_in(then_value, owner, addresses, columns, output)?,
        super::export_in(else_value, owner, addresses, columns, &guarded)?,
    ))
}

pub(super) fn compact_binary(
    left: &Expression,
    operator: &str,
    right: &Expression,
    left_text: &str,
    right_text: &str,
) -> String {
    let precedence = match operator {
        "*" | "/" => 3,
        "+" | "-" => 2,
        _ => 1,
    };
    let left_text = if binary_precedence(left) < precedence
        || (precedence == 1 && binary_precedence(left) == 1)
    {
        format!("({left_text})")
    } else {
        left_text.to_owned()
    };
    // Equal-precedence operators parse left to right, so keep right-hand grouping.
    let right_text = if binary_precedence(right) <= precedence {
        format!("({right_text})")
    } else {
        right_text.to_owned()
    };
    format!("{left_text}{operator}{right_text}")
}

fn binary_precedence(expression: &Expression) -> u8 {
    match expression {
        Expression::Compare { .. } => 1,
        Expression::Add { .. } | Expression::Subtract { .. } => 2,
        Expression::Multiply { .. } | Expression::Divide { .. } => 3,
        _ => 4,
    }
}

pub(super) fn copy_non_reference_token(
    source: &str,
    ch: char,
    cursor: &mut usize,
    output: &mut String,
    geometry: &impl A1Geometry,
) -> Result<bool, DesignerError> {
    let rest = &source[*cursor..];
    let deleted_reference = rest.starts_with(DELETED_REFERENCE);
    let length = if deleted_reference {
        DELETED_REFERENCE.len()
    } else if ch.is_ascii_digit() || ch == '.' {
        number_token_length(rest.as_bytes())
    } else if ch == '"' {
        formula_string_length(rest).ok_or_else(|| tracker_error("unterminated formula string"))?
    } else {
        geometry.operator(ch)?;
        ch.len_utf8()
    };
    output.push_str(&rest[..length]);
    *cursor += length;
    Ok(deleted_reference)
}

pub(crate) fn formula_string_length(source: &str) -> Option<usize> {
    let mut cursor = 1;
    loop {
        cursor += source[cursor..].find('"')? + 1;
        if source.as_bytes().get(cursor) != Some(&b'"') {
            return Some(cursor);
        }
        cursor += 1;
    }
}

// Keep the spelling of scientific notation through the shared formula parser.
fn number_token_length(bytes: &[u8]) -> usize {
    let mut end = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_digit() || **byte == b'.')
        .count();
    if matches!(bytes.get(end), Some(b'e' | b'E')) {
        end += 1;
        if matches!(bytes.get(end), Some(b'+' | b'-')) {
            end += 1;
        }
        end += bytes[end..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
    }
    end
}

pub(super) fn prepare_import(
    document: &mut Document,
    workbook: &SourceWorkbook,
    metadata: &InteropMetadata,
    pending: &BTreeMap<FieldRef, PendingImportFormula>,
    ledger: &mut Vec<FidelityFinding>,
) -> Result<(ExportA1Maps, Vec<FieldRef>), DesignerError> {
    let order = import_formula_order(pending, document)?;
    let referenced = formula_address_fields(pending);
    let errors =
        reference_error_cells(document, (workbook, metadata), pending, &order, &referenced)?;
    for (target, (_, _, (sheet, _, column))) in pending {
        if errors.contains(target) && number_column_to_auto(document, target) {
            ledger.push(FidelityFinding {
                category: FidelityCategory::Converted,
                code: "deleted_reference_column_auto".into(),
                location: format!("{}:column {}", metadata.sheets[*sheet].name, column + 1),
                message: "This column uses Auto so its live #REF! formulas and numeric values can be retained.".into(),
                blocking: false,
            });
        }
    }
    Ok((
        export_a1_maps(document, metadata, Some(&referenced), None),
        order,
    ))
}

fn formula_address_fields(
    pending: &BTreeMap<FieldRef, PendingImportFormula>,
) -> BTreeMap<EntityId, BTreeSet<FieldId>> {
    let mut referenced = BTreeMap::<EntityId, BTreeSet<FieldId>>::new();
    for (target, (_, references, _)) in pending {
        for reference in std::iter::once(target).chain(&references.cells) {
            referenced
                .entry(reference.entity.clone())
                .or_default()
                .insert(reference.field.clone());
        }
    }
    // Guards wrap existing references. Column ranges still cover every row.
    referenced
}

fn number_column_to_auto(document: &mut Document, target: &FieldRef) -> bool {
    let schema = &document.entities[&target.entity].schema;
    let field = document
        .schemas
        .get_mut(schema)
        .unwrap()
        .fields
        .get_mut(&target.field)
        .unwrap();
    if field.field_type == FieldType::Number {
        field.field_type = FieldType::Auto;
        return true;
    }
    false
}

fn reference_error_cells<'a>(
    document: &Document,
    (workbook, metadata): (&SourceWorkbook, &InteropMetadata),
    pending: &BTreeMap<FieldRef, PendingImportFormula>,
    order: &'a [FieldRef],
    referenced: &BTreeMap<EntityId, BTreeSet<FieldId>>,
) -> Result<BTreeSet<&'a FieldRef>, DesignerError> {
    let candidates = formulas_with_deleted_references(order, pending, metadata);
    if candidates.is_empty() {
        return Ok(candidates);
    }

    // Auto allows the semantic evaluator to report a calculated cell error.
    // Only carry those evaluated #REF! results into the real import's column types.
    // A probe bind can fail because of the probe's own Auto types and leave a
    // stale value for its dependents, so re-probe with only the found #REF!
    // columns as Auto until the result matches the types the import will use.
    // A formula that names a deleted reference itself is never valid in a
    // Number column, so it stays Auto in every probe.
    let direct: BTreeSet<&FieldRef> = candidates
        .iter()
        .copied()
        .filter(|target| pending[*target].1.deleted_reference)
        .collect();
    let mut auto = candidates.clone();
    for _ in 0..=candidates.len() {
        let found = probe_reference_errors(
            document,
            (workbook, metadata),
            pending,
            order,
            referenced,
            &auto,
        )?;
        let found: BTreeSet<&FieldRef> = candidates
            .iter()
            .copied()
            .filter(|target| direct.contains(target) || found.contains(*target))
            .collect();
        if found == auto {
            return Ok(found);
        }
        auto = found;
    }
    Ok(auto)
}

fn probe_reference_errors(
    document: &Document,
    (workbook, metadata): (&SourceWorkbook, &InteropMetadata),
    pending: &BTreeMap<FieldRef, PendingImportFormula>,
    order: &[FieldRef],
    referenced: &BTreeMap<EntityId, BTreeSet<FieldId>>,
    auto: &BTreeSet<&FieldRef>,
) -> Result<BTreeSet<FieldRef>, DesignerError> {
    let mut probe = document.clone();
    for target in auto {
        number_column_to_auto(&mut probe, target);
    }
    let index = AddressIndex::build(&probe)
        .map_err(|error| tracker_error(&format!("workbook addresses do not resolve: {error}")))?;
    let maps = export_a1_maps(&probe, metadata, Some(referenced), None);
    let mut ledger = Vec::new();
    for target in order {
        let (source, _, (sheet, row, column)) = &pending[target];
        let sheet = &workbook.sheets[*sheet];
        let location = format!(
            "{}!{}{}",
            sheet.name,
            super::super::interop_adapter::column_name(*column),
            sheet.layout.rows_above_header as usize + usize::from(sheet.has_header) + row + 1
        );
        // Only the real import may refuse a workbook: a bind that fails here
        // can be caused by the probe's temporary Auto types alone.
        let _ = bind_import_formula(
            &mut probe,
            &index,
            target,
            source,
            &sheet.rows[*row][*column],
            &location,
            &maps,
            &mut ledger,
        );
    }
    let (calculation, _) = RetainedCalculationState::rebuild(&probe);
    Ok(order
        .iter()
        .filter(|target| {
            calculation
                .cell_failure(target)
                .is_some_and(|failure| failure.code == CellFailureCode::Reference)
        })
        .cloned()
        .collect())
}

fn formulas_with_deleted_references<'a>(
    order: &'a [FieldRef],
    pending: &BTreeMap<FieldRef, PendingImportFormula>,
    metadata: &InteropMetadata,
) -> BTreeSet<&'a FieldRef> {
    let mut cells = BTreeSet::new();
    let mut columns = BTreeSet::new();
    for target in order {
        let (_, references, (sheet, _, _)) = &pending[target];
        if references.deleted_reference
            || references
                .cells
                .iter()
                .any(|reference| cells.contains(reference))
            || references
                .columns
                .iter()
                .any(|column| columns.contains(column))
        {
            cells.insert(target);
            columns.insert(ColumnRef::new(
                metadata.sheets[*sheet].schema_id.clone(),
                target.field.clone(),
            ));
        }
    }
    cells
}

pub(super) type FormulaCell = (SourceValue, Option<String>, Option<CellFailureCode>);

pub(super) fn cached_type_mismatch(target: &FieldRef) -> DesignerError {
    WorkspaceError::FormulaBinding {
        field: target.clone(),
        source: Box::new(FormulaBindError::TypeMismatch {
            message: "formula cached value must match the selected column type".into(),
        }),
    }
    .into()
}

pub(crate) fn export_calculated_scalar(outcome: &FormulaCalculationOutcome) -> Option<SourceValue> {
    Some(match outcome {
        FormulaCalculationOutcome::Value(number) => SourceValue::Number {
            value: number.get(),
        },
        FormulaCalculationOutcome::Text(value) => SourceValue::Text {
            value: value.clone(),
        },
        FormulaCalculationOutcome::Boolean(value) => SourceValue::Boolean { value: *value },
        FormulaCalculationOutcome::Date(date) => SourceValue::Date {
            value: date.to_string(),
        },
        FormulaCalculationOutcome::CellFailure(_)
        | FormulaCalculationOutcome::Failure(_)
        | FormulaCalculationOutcome::Unavailable => return None,
    })
}

pub(super) fn export_formula_cell(
    runtime: &DesignerRuntime,
    expression: &Expression,
    target: &FieldRef,
    maps: &ExportA1Maps,
    (profile, values_only, ledger): (OutputProfile, bool, &mut Vec<FidelityFinding>),
) -> Result<FormulaCell, DesignerError> {
    let result = runtime.session.query_fields(std::slice::from_ref(target))?;
    let rendered = (!values_only)
        .then(|| export_expression(expression, target, &maps.0, &maps.1))
        .transpose();
    let footer_value_only = matches!(&rendered,
        Err(DesignerError::ImportedSpreadsheetExport { finding })
            if finding.code == FOOTER_RANGE_VALUE_ONLY);
    let (value, error) = match result.value()[0].calculated_value.as_ref() {
        Some(outcome @ FormulaCalculationOutcome::CellFailure(failure))
            if !values_only
                && (failure.code == CellFailureCode::Reference
                    || footer_value_only
                    || super::a1_lookup::cached_miss_recalculates(
                        runtime, target, expression, outcome,
                    )?) =>
        {
            (SourceValue::Empty, Some(failure.code))
        }
        outcome => (
            outcome.and_then(export_calculated_scalar).ok_or_else(|| {
                tracker_error("formula export requires a complete authoritative scalar result")
            })?,
            None,
        ),
    };
    let formula = match rendered {
        Err(DesignerError::ImportedSpreadsheetExport { finding }) if footer_value_only => {
            ledger.push(finding);
            None
        }
        result => result?,
    };
    if let Some(formula) = formula
        .as_ref()
        .filter(|text| text.len() > MAX_PROFILE_STRING_BYTES)
    {
        return Err(if profile == OutputProfile::WorkingSize {
            DesignerError::ProjectionTooLarge {
                actual: formula.len(),
                maximum: MAX_PROFILE_STRING_BYTES,
            }
        } else {
            tracker_error("export formula exceeds the bounded reimport authoring profile")
        });
    }
    Ok((value, formula, error))
}

fn excel_string_literal(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}

pub(super) fn translatable_function(name: &str) -> bool {
    matches!(
        name,
        "MIN"
            | "MAX"
            | "IF"
            | "AND"
            | "OR"
            | "NOT"
            | "ROUND"
            | "IFERROR"
            | "YEAR"
            | "MONTH"
            | "DAY"
            | "WEEKDAY"
            | "DAYS"
            | "ABS"
            | "ROUNDUP"
            | "ROUNDDOWN"
            | "ISBLANK"
            | "TEXT"
            | "DATE"
    )
}
pub(super) fn export_typed(
    expression: &Expression,
    owner: &FieldRef,
    addresses: &BTreeMap<FieldRef, super::ExportCell>,
    columns: &BTreeMap<super::ColumnRef, super::ExportColumn>,
    output: &super::FormulaOutput,
) -> Result<String, DesignerError> {
    use super::{export_date_argument, export_function, export_in};
    match expression {
        Expression::IsBlank(reference) => Ok(format!(
            "ISBLANK({})",
            export_in(reference, owner, addresses, columns, output)?
        )),
        Expression::RangeAggregate { .. } => render_positional_range(
            expression,
            addresses.get(owner),
            columns,
            output.compact_binary,
        ),
        Expression::DatePart { part, operand } => Ok(format!(
            "{}({})",
            part.as_str().to_ascii_uppercase(),
            export_date_argument(operand, owner, addresses, columns, output)?
        )),
        Expression::Weekday {
            operand,
            return_type,
        } => {
            let operand = export_date_argument(operand, owner, addresses, columns, output)?;
            if *return_type == 1 {
                Ok(format!("WEEKDAY({operand})"))
            } else {
                Ok(format!("WEEKDAY({operand},{return_type})"))
            }
        }
        Expression::Days { end, start } => Ok(format!(
            "DAYS({},{})",
            export_date_argument(end, owner, addresses, columns, output)?,
            export_date_argument(start, owner, addresses, columns, output)?
        )),
        Expression::TextLiteral(text) => Ok(excel_string_literal(text)),
        Expression::TextFormat { value, format } => Ok(format!(
            "TEXT({},{})",
            export_in(value, owner, addresses, columns, output)?,
            excel_string_literal(format),
        )),
        Expression::DateConstructor(arguments) => export_function(
            "DATE",
            arguments.as_ref(),
            owner,
            addresses,
            columns,
            output,
        ),
        _ => unreachable!("typed formula node"),
    }
}

pub(crate) fn qualified_a1_range(argument: &str) -> (Option<String>, &str) {
    let argument = argument.trim();
    match argument.rsplit_once('!') {
        Some((name, range)) => {
            let name = name
                .strip_prefix('\'')
                .and_then(|name| name.strip_suffix('\''))
                .unwrap_or(name);
            (Some(name.replace("''", "'")), range)
        }
        None => (None, argument),
    }
}

pub(crate) fn vertical_a1_range(range: &str) -> Option<(usize, usize, usize)> {
    let (first, last) = range.split_once(':')?;
    let (column, first) = super::parse_a1_address(first.trim()).ok()?;
    let (last_column, last) = super::parse_a1_address(last.trim()).ok()?;
    (column == last_column).then_some((column, first, last))
}

pub(crate) fn stored_a1_span(first: usize, last: usize, header: usize) -> Option<(u32, u32)> {
    let position = |row: usize| u32::try_from(row.checked_sub(header)?.checked_add(1)?).ok();
    let (first, last) = (position(first)?, position(last)?);
    tachiko_workspace_engine::valid_row_span(first, last).then_some((first, last))
}

pub(crate) fn positional_aggregate_source(
    address: &str,
    function: tachiko_workspace_engine::RangeAggregateFunction,
    (first, last): (u32, u32),
) -> String {
    let suffix = function.suffix();
    format!("[{address}:{suffix}:{first}:{last}]")
}

pub(super) fn import_positional_aggregate(
    geometry: &super::ImportA1Geometry<'_>,
    (argument, current, aggregate): (
        &str,
        usize,
        tachiko_workspace_engine::RangeAggregateFunction,
    ),
    document: &Document,
    references: &mut super::FormulaReferences,
) -> Result<String, DesignerError> {
    let (column, first, last) =
        crate::interop_adapter::positional_range_argument(argument, current, geometry.sources)
            .ok_or_else(|| tracker_error("aggregate requires a supported vertical data range"))?;
    let source = &geometry.sources[current];
    let sheet = &geometry.metadata.sheets[current];
    let schema = &document.schemas[sheet.schema_id.as_str()];
    let field = &schema.fields[sheet.columns[column].field_id.as_str()];
    // The import ordering pass only needs dependencies that are themselves formulas.
    let rows = sheet.rows.iter().zip(&source.rows);
    for (row, cells) in rows.take(last as usize).skip(first as usize - 1) {
        if cells.get(column).is_some_and(|cell| cell.formula.is_some()) {
            references
                .cells
                .insert(FieldRef::new(row.entity_id.clone(), field.id.clone()));
        }
    }
    let address = format!("{}.{}", schema.key, field.key);
    Ok(positional_aggregate_source(
        &address,
        aggregate,
        (first, last),
    ))
}

pub(super) fn aggregate_call<'a>(
    name: &str,
    source: &'a str,
) -> Result<
    Option<(
        tachiko_workspace_engine::RangeAggregateFunction,
        &'a str,
        usize,
    )>,
    DesignerError,
> {
    use tachiko_workspace_engine::RangeAggregateFunction as Function;
    let Some(function) = Function::from_name(name) else {
        return Ok(None);
    };
    let extremum = matches!(function, Function::Min | Function::Max);
    if !source.starts_with('(') {
        return Ok(None);
    }
    let (argument, consumed) = super::call_argument(source)
        .ok_or_else(|| tracker_error("unterminated source formula call"))?;
    Ok((!extremum || a1_range_argument(argument)).then_some((function, argument, consumed)))
}

fn a1_range_argument(argument: &str) -> bool {
    let range = argument
        .rsplit_once('!')
        .map_or(argument, |(_, range)| range);
    range.split_once(':').is_some_and(|(first, last)| {
        super::parse_a1_address(first.trim()).is_ok()
            && super::parse_a1_address(last.trim()).is_ok()
    })
}

fn render_positional_range(
    expression: &Expression,
    owner: Option<&super::ExportCell>,
    columns: &BTreeMap<super::ColumnRef, ExportColumn>,
    editable: bool,
) -> Result<String, DesignerError> {
    let Expression::RangeAggregate {
        function,
        column,
        first_row,
        last_row,
    } = expression
    else {
        unreachable!("positional range renderer called with a different formula")
    };
    if !editable && owner.map(|cell| cell.collection.as_str()) != Some(column.schema.as_str()) {
        return Err(tracker_error(
            "XLSX positional ranges must read the same worksheet",
        ));
    }
    let column = columns
        .get(column)
        .ok_or_else(|| tracker_error("positional range is outside the export mapping"))?;
    let (prefix, letters, _) = &column.a1;
    let (first, mut last) = column.worksheet_rows((*first_row, *last_row));
    if !editable && last > tachiko_workspace_engine::MAX_STORED_ROW as usize {
        return Err(tracker_error("positional range exceeds the XLSX row limit"));
    }
    if let Some(footer) = column
        .footer_row
        .filter(|row| !editable && (first..=last).contains(row))
    {
        if first == footer {
            return Err(DesignerError::ImportedSpreadsheetExport {
                finding: FidelityFinding {
                    category: FidelityCategory::LossyOnExport,
                    code: FOOTER_RANGE_VALUE_ONLY.into(),
                    location: owner.expect("XLSX positional range has a mapped owner").absolute(),
                    message: "The range starts on an exported presentation footer and contains no data rows. The formula exports as its Work result.".into(),
                    blocking: false,
                },
            });
        }
        last = footer - 1;
    }
    let prefix = if editable { prefix.as_str() } else { "" };
    Ok(format!(
        "{}({prefix}{letters}{first}:{letters}{last})",
        function.suffix().to_ascii_uppercase(),
    ))
}

pub(super) fn export_column_aggregate(
    function: ColumnAggregateFunction,
    column: &super::ColumnRef,
    columns: &BTreeMap<super::ColumnRef, ExportColumn>,
    editable: bool,
) -> Result<String, DesignerError> {
    let name = match function {
        ColumnAggregateFunction::Average => "AVERAGE",
        ColumnAggregateFunction::Count => "COUNT",
        // Excel's range MIN/MAX is 0 over an all-blank column where Tachiko's
        // fails, and import refuses it, so neither exports.
        ColumnAggregateFunction::Minimum if editable => "MIN",
        ColumnAggregateFunction::Maximum if editable => "MAX",
        ColumnAggregateFunction::Minimum | ColumnAggregateFunction::Maximum => {
            return Err(tracker_error(
                "column minimum and maximum are outside the export mapping",
            ));
        }
    };
    super::export_column(name, column, columns)
}

/// One exported column's whole range, with the declared type a conditional
/// criterion needs.
#[derive(Clone)]
pub(crate) struct ExportColumn {
    pub(super) range: String,
    pub(super) field_type: Option<FieldType>,
    a1: (String, String, usize),
    footer_row: Option<usize>,
}

impl ExportColumn {
    fn worksheet_rows(&self, (first, last): (u32, u32)) -> (usize, usize) {
        let header = self.a1.2;
        (header + first as usize, header + last as usize)
    }

    pub(super) fn positional_lookup_range(
        &self,
        rows: (u32, u32),
        editable: bool,
    ) -> Result<(String, Option<FieldType>), DesignerError> {
        let (prefix, letters, _) = &self.a1;
        let (first, last) = self.worksheet_rows(rows);
        if !editable
            && (last > tachiko_workspace_engine::MAX_STORED_ROW as usize
                || self
                    .footer_row
                    .is_some_and(|row| (first..=last).contains(&row)))
        {
            return Err(tracker_error(
                "lookup range is outside the exported worksheet data",
            ));
        }
        Ok((
            format!("{prefix}${letters}${first}:${letters}${last}"),
            self.field_type.clone(),
        ))
    }

    pub(crate) fn for_grid(
        quoted_sheet: &str,
        letters: &str,
        (header_row, whole_rows): (usize, usize),
        field_type: Option<FieldType>,
    ) -> Self {
        let prefix = if quoted_sheet.is_empty() {
            String::new()
        } else {
            format!("'{quoted_sheet}'!")
        };
        let range = if whole_rows == 0 {
            String::new()
        } else {
            format!(
                "{prefix}${letters}${}:${letters}${}",
                header_row + 1,
                header_row + whole_rows,
            )
        };
        Self {
            range,
            field_type,
            a1: (prefix, letters.to_owned(), header_row),
            footer_row: None,
        }
    }

    pub(crate) fn with_footer(mut self, data_rows: usize, has_footer: bool) -> Self {
        self.footer_row = has_footer.then_some(self.a1.2 + data_rows + 1);
        self
    }
}
