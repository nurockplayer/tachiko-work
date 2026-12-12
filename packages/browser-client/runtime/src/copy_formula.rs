use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::{
    CollectionSpec, ColumnSpec, DesignerError, DesignerRequest, DesignerResponse, DesignerRuntime,
    Document, Entity, EntityId, Expression, FieldDefinition, FieldRef, FieldTarget, FieldType,
    Value, copy_index, copy_position, map_copy_references, require_copy_expression_numbers,
    require_copy_reference, tracker_error,
};

/// Copy one formula to a 1-based data position in its collection.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct PositionalFormulaCopy {
    pub collection: String,
    pub source: FieldTarget,
    pub row: usize,
    pub column: usize,
    pub fixed_references: Vec<FieldTarget>,
    pub relative_rows: bool,
    pub relative_columns: bool,
}

pub(super) fn dispatch(
    runtime: &mut DesignerRuntime,
    request: DesignerRequest,
) -> Result<DesignerResponse, DesignerError> {
    let publication = match request {
        DesignerRequest::CopyFormula {
            expected_revision,
            source,
            destinations,
            fixed_references,
            relative_rows,
            relative_columns,
        } => runtime.copy_formula(
            &expected_revision,
            &source,
            &destinations,
            &fixed_references,
            relative_rows,
            relative_columns,
        )?,
        DesignerRequest::CopyFormulaAt {
            expected_revision,
            copy,
        } => runtime.copy_formula_at(&expected_revision, &copy)?,
        _ => unreachable!("formula copy dispatch only receives copy requests"),
    };
    Ok(DesignerResponse::Published(publication))
}

pub(super) fn source_expression<'a>(
    document: &'a Document,
    source: &FieldRef,
) -> Result<&'a Expression, DesignerError> {
    let entity = document
        .entities
        .get(&source.entity)
        .ok_or_else(|| tracker_error("formula source entity is unavailable"))?;
    let Some(Value::Formula(expression)) = entity.fields.get(&source.field) else {
        return Err(tracker_error("formula copy requires a formula source"));
    };
    Ok(expression)
}

pub(super) fn positional_expression(
    document: &Document,
    spec: &CollectionSpec,
    copy: &PositionalFormulaCopy,
    added: &[FieldDefinition],
    rows: &[Entity],
) -> Result<(FieldRef, Expression), DesignerError> {
    let source = copy.source.as_field_ref();
    let expression = source_expression(document, &source)?;
    let existing_rows = spec.entities.len();
    let mut spec = spec.clone();
    spec.entities.extend(rows.iter().map(|row| row.id.clone()));
    spec.columns.extend(added.iter().map(ColumnSpec::from));
    let column = &spec.columns[copy.column - 1];
    if !matches!(column.field_type, FieldType::Number | FieldType::Auto) {
        return Err(tracker_error(
            "formula copy requires a Number or Auto target",
        ));
    }
    let position = (copy.row - 1, copy.column - 1);
    let target = FieldRef::new(spec.entities[position.0].clone(), column.id.clone());
    let shift = CopyShift::new(
        &spec,
        &source,
        expression,
        &copy.fixed_references,
        (copy.relative_rows, copy.relative_columns),
    )?;
    if column.field_type != FieldType::Number {
        // Auto destinations accept what the binder accepts.
        let copied = shift.translate(expression, &target, position, |_, _| Ok(()))?;
        return Ok((target, copied));
    }
    let check_reference = |reference: &FieldRef, numeric| {
        let Some(&row) = shift.rows.get(&reference.entity) else {
            return require_copy_reference(document, reference, numeric);
        };
        let entity = if row < existing_rows {
            &document.entities[&reference.entity]
        } else {
            &rows[row - existing_rows]
        };
        let field_type = spec
            .columns
            .iter()
            .find(|column| column.id == reference.field)
            .map(|column| &column.field_type);
        require_reference_value(
            field_type,
            entity.fields.get(&reference.field),
            numeric,
            true,
        )
    };
    let copied = shift.translate(expression, &target, position, check_reference)?;
    require_copy_expression_numbers(document, &target, &copied, check_reference)?;
    Ok((target, copied))
}

pub(super) fn require_reference_value(
    field_type: Option<&FieldType>,
    value: Option<&Value>,
    numeric: bool,
    allow_auto: bool,
) -> Result<(), DesignerError> {
    let numeric_field = field_type
        .is_some_and(|kind| *kind == FieldType::Number || (allow_auto && *kind == FieldType::Auto));
    let supported_value = matches!(value, None | Some(Value::Number(_) | Value::Formula(_)));
    if field_type.is_none() || (numeric && (!numeric_field || !supported_value)) {
        return Err(tracker_error(
            "formula copy requires declared, supported references",
        ));
    }
    Ok(())
}

pub(super) struct CopyShift<'a> {
    spec: &'a CollectionSpec,
    rows: BTreeMap<&'a EntityId, usize>,
    source: &'a FieldRef,
    position: (usize, usize),
    fixed: BTreeSet<FieldRef>,
    relative: (bool, bool),
}

impl<'a> CopyShift<'a> {
    pub(super) fn new(
        spec: &'a CollectionSpec,
        source: &'a FieldRef,
        expression: &Expression,
        fixed_references: &[FieldTarget],
        relative: (bool, bool),
    ) -> Result<Self, DesignerError> {
        let mut rows = BTreeMap::new();
        for (index, entity) in spec.entities.iter().enumerate() {
            rows.entry(entity).or_insert(index);
        }
        let position = copy_position(spec, &rows, source)?;
        let fixed = fixed_references
            .iter()
            .map(FieldTarget::as_field_ref)
            .collect::<BTreeSet<_>>();
        let mut references = BTreeSet::new();
        map_copy_references(
            &mut expression.clone(),
            &mut |reference, _, _| {
                references.insert(reference.clone());
                Ok(())
            },
            &mut |_, _| Ok(()),
        )?;
        if fixed.len() != fixed_references.len() || !fixed.is_subset(&references) {
            return Err(tracker_error(
                "fixed references must be unique source dependencies",
            ));
        }
        Ok(Self {
            spec,
            rows,
            source,
            position,
            fixed,
            relative,
        })
    }

    pub(super) fn allocated_expression(
        &self,
        document: &Document,
        expression: &Expression,
        target: &FieldRef,
    ) -> Result<Expression, DesignerError> {
        let position = self.position(target)?;
        if self.spec.columns[position.1].field_type == FieldType::Auto {
            return self.translate(expression, target, position, |_, _| Ok(()));
        }
        require_copy_reference(document, target, true)?;
        let check_reference =
            |reference: &FieldRef, numeric| require_copy_reference(document, reference, numeric);
        let copied = self.translate(expression, target, position, check_reference)?;
        require_copy_expression_numbers(document, target, &copied, check_reference)?;
        Ok(copied)
    }

    fn position(&self, target: &FieldRef) -> Result<(usize, usize), DesignerError> {
        copy_position(self.spec, &self.rows, target)
    }

    fn translate(
        &self,
        expression: &Expression,
        target: &FieldRef,
        (row, column): (usize, usize),
        check_reference: impl Fn(&FieldRef, bool) -> Result<(), DesignerError>,
    ) -> Result<Expression, DesignerError> {
        let mut copied = expression.clone();
        map_copy_references(
            &mut copied,
            &mut |reference, numeric, anchored| {
                if !self.fixed.contains(reference) && self.rows.contains_key(&reference.entity) {
                    let (reference_row, reference_column) = self.position(reference)?;
                    let shifted_row =
                        copy_index(reference_row, self.position.0, row, self.relative.0)?;
                    let shifted_column = copy_index(
                        reference_column,
                        self.position.1,
                        column,
                        self.relative.1 && !anchored,
                    )?;
                    *reference = FieldRef::new(
                        self.spec
                            .entities
                            .get(shifted_row)
                            .cloned()
                            .ok_or_else(|| {
                                tracker_error("relative reference row is outside the collection")
                            })?,
                        self.spec
                            .columns
                            .get(shifted_column)
                            .map(|column| column.id.clone())
                            .ok_or_else(|| {
                                tracker_error("relative reference column is outside the collection")
                            })?,
                    );
                }
                check_reference(reference, numeric)
            },
            &mut |field, anchored| self.shift_same_row(field, anchored, target, column),
        )?;
        Ok(copied)
    }

    fn shift_same_row(
        &self,
        field: &mut crate::FieldId,
        anchored: bool,
        target: &FieldRef,
        column: usize,
    ) -> Result<(), DesignerError> {
        if self.relative.1 && !anchored {
            let reference = FieldRef::new(self.source.entity.clone(), field.clone());
            let (_, reference_column) = self.position(&reference)?;
            let outside = || {
                tracker_error(&format!(
                    "relative reference {}.{} from {}.{} to {}.{} is outside the collection",
                    self.source.entity,
                    field,
                    self.source.entity,
                    self.source.field,
                    target.entity,
                    target.field,
                ))
            };
            let shifted = copy_index(reference_column, self.position.1, column, true)
                .map_err(|_| outside())?;
            *field = self
                .spec
                .columns
                .get(shifted)
                .ok_or_else(outside)?
                .id
                .clone();
        }
        Ok(())
    }
}
