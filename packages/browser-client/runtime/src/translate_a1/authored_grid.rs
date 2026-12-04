use std::collections::{BTreeMap, BTreeSet};

use tachiko_formula_engine::{bind_expression, parse_expression};
use tachiko_workspace_engine::{ColumnRef, Document, Expression, FieldRef, FieldType};

use super::{
    A1GeometryInput, A1RefusalCode, A1SheetGeometry, DesignerError, GridGeometry, refusal,
    validate_sheet,
};
use crate::interop_document::{
    ExportCell, ExportColumn, column_letters, criterion_type, excel_extremum, translate_a1_with,
};

pub(super) fn translate_grid_source<'a>(
    document: &Document,
    (collection, entity, field): (&str, &'a str, &str),
    input: &'a A1GeometryInput,
    text: &str,
) -> Result<(String, GridGeometry<'a>), DesignerError> {
    let current = A1SheetGeometry {
        collection_id: collection.to_owned(),
        header_row: input.header_row,
        rows: input.rows.clone(),
        columns: input.columns.clone(),
    };
    validate_sheet(&current, document)?;
    if !current.rows.iter().any(|row| row == entity)
        || !current.columns.iter().any(|id| id == field)
    {
        return Err(refusal(A1RefusalCode::InvalidGeometry));
    }
    let mut geometry = GridGeometry {
        sheets: vec![("", current)],
        owner: entity,
        auto_lookup_results: document.schemas[collection].fields[field].field_type
            == FieldType::Auto,
        notes: BTreeSet::new(),
        tokens: Vec::new(),
        conditional_span: None,
    };
    geometry.add_named_sheets(&input.sheets, document)?;
    let (source, _) = translate_a1_with(text, &mut geometry, 0, document).map_err(|error| {
        if matches!(error, DesignerError::A1Translation { .. }) {
            error
        } else {
            use crate::interop_document::A1Geometry;
            geometry.locate(error, 0, text.len())
        }
    })?;
    Ok((source, geometry))
}

fn bind_grid_source(document: &Document, target: &FieldRef, source: &str) -> Option<Expression> {
    let parsed = parse_expression(source).ok()?;
    bind_expression(document, target, &parsed).ok()
}

pub(crate) fn bound_grid_expression(
    document: &Document,
    (collection, target): (&str, &FieldRef),
    geometry: &A1GeometryInput,
    text: &str,
) -> Result<Expression, DesignerError> {
    let mismatch = || refusal(A1RefusalCode::AuthoredFormulaMismatch);
    let (source, grid) = translate_grid_source(
        document,
        (collection, target.entity.as_str(), target.field.as_str()),
        geometry,
        text,
    )?;
    let mut expression = bind_grid_source(document, target, &source).ok_or_else(mismatch)?;
    if grid
        .tokens
        .iter()
        .any(|(_, span)| matches!(&source[span.clone()], "min" | "max"))
    {
        expression = excel_extremum(expression, target, document).map_err(|_| mismatch())?;
    }
    Ok(expression)
}

type RenderAddresses = (
    BTreeMap<FieldRef, ExportCell>,
    BTreeMap<ColumnRef, ExportColumn>,
);

pub(super) fn render_grid(
    document: &Document,
    current: &A1SheetGeometry,
    sheets: &BTreeMap<String, A1SheetGeometry>,
) -> Result<RenderAddresses, DesignerError> {
    let mut addresses = BTreeMap::new();
    let mut columns = BTreeMap::new();
    let mut names = BTreeSet::new();
    for (name, grid) in std::iter::once(("", current))
        .chain(sheets.iter().map(|(name, grid)| (name.as_str(), grid)))
    {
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
    Ok((addresses, columns))
}
