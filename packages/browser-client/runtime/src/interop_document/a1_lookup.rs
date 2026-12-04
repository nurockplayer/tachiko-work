use super::{
    A1Geometry, DesignerError, Document, FormulaReferences, lookup_call, lookup_key,
    translate_a1_inner,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum A1ColumnMode {
    Scalar,
    Numeric,
    LookupKey,
    LookupResult,
}

impl A1ColumnMode {
    pub(super) fn conditional(numeric: bool) -> Self {
        if numeric { Self::Numeric } else { Self::Scalar }
    }

    pub(crate) fn is_lookup(self) -> bool {
        matches!(self, Self::LookupKey | Self::LookupResult)
    }

    pub(crate) fn needs_number(self) -> bool {
        matches!(self, Self::Numeric | Self::LookupResult)
    }
}

pub(super) fn translate_lookup_call(
    (name, argument): (&str, &str),
    current_sheet: usize,
    geometry: &mut impl A1Geometry,
    document: &Document,
    references: &mut FormulaReferences,
) -> Result<String, DesignerError> {
    let call = lookup_call(name, argument).ok_or_else(|| geometry.unknown_function())?;
    geometry.begin_conditional();
    let keys = geometry.column(
        &call.keys,
        current_sheet,
        A1ColumnMode::LookupKey,
        document,
        references,
    )?;
    let results = geometry.column(
        &call.results,
        current_sheet,
        A1ColumnMode::LookupResult,
        document,
        references,
    )?;
    if let Some(end) = &call.range_end {
        geometry.column(
            end,
            current_sheet,
            A1ColumnMode::LookupKey,
            document,
            &mut FormulaReferences::default(),
        )?;
    }
    let (key, nested) = translate_a1_inner(
        lookup_key(call.key).0,
        geometry,
        current_sheet,
        document,
        false,
    )?;
    references.extend(nested);
    let mut arguments = vec![key, keys, results];
    if let Some(fallback) = call.if_missing {
        let (fallback, nested) =
            translate_a1_inner(fallback, geometry, current_sheet, document, false)?;
        references.extend(nested);
        arguments.push(fallback);
    }
    Ok(format!("LOOKUP({})", arguments.join(",")))
}

pub(super) fn import_lookup_range(
    geometry: &mut super::ImportA1Geometry<'_>,
    (argument, current): (&str, usize),
    document: &Document,
    references: &mut FormulaReferences,
) -> Result<String, DesignerError> {
    let (sheet, column, first, last) =
        crate::interop_adapter::data_range_argument(argument, current, geometry.sources)
            .ok_or_else(|| {
                super::tracker_error("lookup requires a supported vertical data range")
            })?;
    let span = (sheet, first as usize, last as usize);
    if geometry.conditional_span.is_some_and(|other| other != span) {
        return Err(super::tracker_error(
            "lookup columns must cover the same rows",
        ));
    }
    geometry.conditional_span = Some(span);
    let source = &geometry.sources[sheet];
    let sheet = &geometry.metadata.sheets[sheet];
    let schema = &document.schemas[sheet.schema_id.as_str()];
    let field = &schema.fields[sheet.columns[column].field_id.as_str()];
    for (row, cells) in sheet
        .rows
        .iter()
        .zip(&source.rows)
        .take(last as usize)
        .skip(first as usize - 1)
    {
        if cells.get(column).is_some_and(|cell| cell.formula.is_some()) {
            references.cells.insert(super::FieldRef::new(
                row.entity_id.clone(),
                field.id.clone(),
            ));
        }
    }
    Ok(format!(
        "[{}.{}:column:{first}:{last}]",
        schema.key, field.key
    ))
}

use std::collections::BTreeMap;

use super::{
    ColumnRef, ExportCell, ExportColumn, Expression, FieldRef, FieldType, FormulaOutput,
    direct_reference, export_column_range, export_in,
};

pub(super) fn export_lookup(
    expression: &Expression,
    owner: &FieldRef,
    addresses: &BTreeMap<FieldRef, ExportCell>,
    columns: &BTreeMap<ColumnRef, ExportColumn>,
    output: &FormulaOutput,
) -> Result<String, DesignerError> {
    let Expression::Lookup {
        key,
        key_column,
        result_column,
        if_missing,
        rows,
    } = expression
    else {
        unreachable!("lookup rendering requires a LOOKUP expression")
    };
    let (keys, key_type) = export_lookup_range(key_column, columns, *rows, output.compact_binary)?;
    let (results, _) = export_lookup_range(result_column, columns, *rows, output.compact_binary)?;
    let mut key_text = export_in(key, owner, addresses, columns, output)?;
    let optional = direct_reference(key, owner)
        .filter(|reference| !output.present.contains(reference))
        .and_then(|reference| addresses.get(&reference))
        .is_some_and(|cell| cell.optional);
    if optional {
        key_text = format!("IF(ISBLANK({key_text}),1/0,{key_text})");
    }
    if key_type == Some(FieldType::Text) {
        key_text = format!(
            "SUBSTITUTE(SUBSTITUTE(SUBSTITUTE({key_text},\"~\",\"~~\"),\"*\",\"~*\"),\"?\",\"~?\")"
        );
    }
    let lookup = format!("INDEX({results},MATCH({key_text},{keys},0))");
    if let Some(fallback) = if_missing {
        Ok(format!(
            "IFNA({lookup},{})",
            export_in(fallback, owner, addresses, columns, output)?
        ))
    } else {
        Ok(lookup)
    }
}

fn export_lookup_range(
    column: &ColumnRef,
    columns: &BTreeMap<ColumnRef, ExportColumn>,
    rows: Option<(u32, u32)>,
    editable: bool,
) -> Result<(String, Option<FieldType>), DesignerError> {
    if let Some(rows) = rows {
        return columns
            .get(column)
            .ok_or_else(|| super::tracker_error("lookup range is outside the export mapping"))?
            .positional_lookup_range(rows, editable);
    }
    export_column_range(column, columns).map(|(range, kind)| (range.to_owned(), kind))
}

pub(super) fn cached_miss_recalculates(
    runtime: &crate::DesignerRuntime,
    target: &FieldRef,
    expression: &Expression,
    outcome: &crate::FormulaCalculationOutcome,
) -> Result<bool, DesignerError> {
    let Expression::Lookup {
        key_column,
        rows: Some((first, last)),
        ..
    } = expression
    else {
        return Ok(false);
    };
    let document = runtime.session.document();
    if !crate::native_tables_export::lookup_recalculates(expression, target, document, outcome) {
        return Ok(false);
    }
    // Excel can match a numeric key against a date serial. Typed key
    // columns cannot mix dates with numbers, so only Auto needs inspection.
    if document.schemas[&key_column.schema].fields[&key_column.field].field_type != FieldType::Auto
    {
        return Ok(true);
    }
    let collection = runtime
        .collections
        .iter()
        .find(|spec| spec.summary.id == key_column.schema.as_str())
        .expect("the lookup schema has a resident collection");
    let mut formulas = Vec::new();
    for id in collection
        .entities
        .iter()
        .take(*last as usize)
        .skip(*first as usize - 1)
    {
        match document.entities[id].fields.get(&key_column.field) {
            Some(super::Value::Date(_)) => return Ok(false),
            Some(super::Value::Formula(_)) => {
                formulas.push(FieldRef::new(id.clone(), key_column.field.clone()))
            }
            _ => {}
        }
    }
    let values = runtime.session.query_fields(&formulas)?;
    Ok(values.value().iter().all(|cell| {
        !matches!(
            cell.calculated_value,
            Some(crate::FormulaCalculationOutcome::Date(_))
        )
    }))
}
