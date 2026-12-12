use std::collections::BTreeMap;

use super::{
    A1GeometryInput, CalculationProjection, DesignerRequest, DesignerResponse, DesignerRuntime,
    FieldTarget, ImportFieldType, ImportSelection, NewTableColumnInput, PresentationStore,
    RenderA1FormulaInput, RowInitializer, RowPosition, ScalarEditInput, TranslateA1FormulaInput,
    import_workbook, open_project,
};
use crate::interop_adapter::{
    CellStyle, SourceCell, SourceColumn, SourceLayout, SourceSheet, SourceValue, SourceWorkbook,
    export_xlsx, import_xlsx,
};
use serde_json::json;
use tachiko_workspace_engine::{Expression, FieldRef, Value};

const OCCURRENCE: &str = "82991d93-bc14-43e1-a07e-af3386080175";

struct Grid {
    runtime: DesignerRuntime,
    collection: String,
}

impl Grid {
    fn new(rows: usize) -> Self {
        let columns = ["A", "B", "C", "D", "Result"].map(|name| NewTableColumnInput {
            name: name.into(),
            field_type: if name == "Result" { "auto" } else { "number" }.into(),
            required: false,
        });
        let mut document =
            DesignerRuntime::new_table_document(OCCURRENCE, "Grid", &columns).unwrap();
        document.schemas.values_mut().next().unwrap().headerless = true;
        let mut runtime = DesignerRuntime::from_document(document, OCCURRENCE).unwrap();
        let collection = runtime.collection_specs.keys().next().unwrap().clone();
        for _ in 0..rows {
            let revision = runtime.current_revision().to_owned();
            runtime
                .insert_row((None, 1), &revision, &collection, &[])
                .unwrap();
        }
        Self {
            runtime,
            collection,
        }
    }

    fn input(&self, text: &str) -> TranslateA1FormulaInput {
        let table = self.runtime.query_table(&self.collection).unwrap();
        let schema = &self.runtime.session.document().schemas[table.collection.id.as_str()];
        TranslateA1FormulaInput {
            expected_revision: self.runtime.current_revision().into(),
            collection_id: table.collection.id,
            row_entity_id: table.rows.last().unwrap().id.clone(),
            target_field_id: table.columns.last().unwrap().id.clone(),
            text: text.into(),
            geometry: A1GeometryInput {
                header_row: usize::from(!schema.headerless),
                rows: table.rows.into_iter().map(|row| row.id).collect(),
                columns: table.columns.into_iter().map(|column| column.id).collect(),
                sheets: BTreeMap::new(),
            },
        }
    }

    fn update(&mut self, source_a1: &str, authored: &str) -> Result<DesignerResponse, String> {
        let input = self.input(authored);
        let source = self
            .runtime
            .translate_a1_formula(&self.input(source_a1.trim_start_matches('=')))
            .unwrap()
            .source;
        let target = FieldTarget {
            entity: input.row_entity_id,
            field: input.target_field_id,
        };
        let revision = input.expected_revision;
        let request = serde_json::from_value::<DesignerRequest>(json!({
            "type": "formula_update",
            "expected_revision": revision,
            "target": target,
            "source": source,
            "authored": {"text": input.text, "geometry": input.geometry},
        }))
        .map_err(|error| error.to_string())?;
        self.runtime
            .handle(request)
            .map_err(|error| error.failure_projection(&revision).code)
    }

    fn editable(&self) -> String {
        let input = self.input("");
        let formula = self
            .runtime
            .render_a1_formula(&RenderA1FormulaInput {
                expected_revision: input.expected_revision,
                collection_id: input.collection_id,
                row_entity_id: input.row_entity_id,
                target_field_id: input.target_field_id,
                geometry: input.geometry,
            })
            .unwrap();
        format!("={}", formula.source)
    }

    fn history(&mut self, operation: &str) {
        let request = serde_json::from_value(json!({
            "type": operation, "expected_revision": self.runtime.current_revision(),
        }))
        .unwrap();
        self.runtime.handle(request).unwrap();
    }
}

/// Imports a three-row grid whose last Result cell holds `formula`, checks the
/// lookup stays bounded to rows 1..=3, and recommits the unchanged formula.
fn recommit_imported_lookup(
    formula: &str,
    cached: f64,
) -> (Grid, (TranslateA1FormulaInput, FieldRef)) {
    let number = |value, formula: Option<&str>| SourceCell {
        value: SourceValue::Number { value },
        style: CellStyle::default(),
        formula: formula.map(str::to_owned),
    };
    let workbook = SourceWorkbook {
        sheets: vec![SourceSheet {
            name: "Grid".into(),
            has_header: true,
            columns: ["Key", "Price", "Result"]
                .map(|name| SourceColumn {
                    name: name.into(),
                    width: None,
                    number_format: None,
                })
                .to_vec(),
            rows: vec![
                vec![number(1.0, None), number(10.0, None), number(0.0, None)],
                vec![number(2.0, None), number(20.0, None), number(0.0, None)],
                vec![
                    number(3.0, None),
                    number(30.0, None),
                    number(cached, Some(formula)),
                ],
            ],
            layout: SourceLayout::default(),
        }],
        ledger: vec![],
    };
    let source = import_xlsx(&export_xlsx(&workbook).unwrap()).unwrap();
    let selection = ImportSelection {
        column_types: vec![vec![ImportFieldType::Number; 3]],
        extra_columns: vec![vec![]],
    };
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let mut grid = Grid {
        runtime,
        collection: imported.opened.table.collection.key,
    };
    let input = grid.input("");
    let target = FieldRef::new(input.row_entity_id.clone(), input.target_field_id.clone());
    let document = grid.runtime.session.document();
    let stored = document.entities[&target.entity].fields[&target.field].clone();
    assert!(matches!(
        stored,
        Value::Formula(Expression::Lookup {
            rows: Some((1, 3)),
            ..
        })
    ));
    let displayed = grid.editable();

    grid.update(&displayed, &displayed).unwrap();

    let document = grid.runtime.session.document();
    assert_eq!(
        document.entities[&target.entity].fields[&target.field],
        stored
    );
    assert_eq!(
        document.authored_formula(&target),
        displayed.strip_prefix('=')
    );
    (grid, (input, target))
}

#[test]
fn authored_recommit_keeps_an_imported_full_height_lookup_finite() {
    recommit_imported_lookup("=VLOOKUP(2,A2:B4,2,FALSE)", 20.0);
}

#[test]
fn authored_recommit_keeps_an_imported_xlookup_fallback_finite() {
    let (mut grid, (input, target)) =
        recommit_imported_lookup("=XLOOKUP(999,A2:A4,B2:B4,42)", 42.0);
    let revision = grid.runtime.current_revision().to_owned();
    grid.runtime
        .insert_row(
            (None, 1),
            &revision,
            &grid.collection,
            &[
                RowInitializer {
                    field: input.geometry.columns[0].clone(),
                    input: ScalarEditInput::Number {
                        input: "999".into(),
                    },
                },
                RowInitializer {
                    field: input.geometry.columns[1].clone(),
                    input: ScalarEditInput::Number { input: "47".into() },
                },
            ],
        )
        .unwrap();
    let field = FieldTarget {
        entity: target.entity.to_string(),
        field: target.field.to_string(),
    };
    let query = grid
        .runtime
        .query_fields(grid.runtime.current_revision(), &[field])
        .unwrap();
    assert!(matches!(
        query.fields[0].calculated,
        Some(CalculationProjection::Value { value: 42.0, .. })
    ));
}

#[test]
fn authored_formula_edit_and_reopen() {
    for (typed, expected) in [
        ("=VLOOKUP(999,A1:B3,2,FALSE)", "=VLOOKUP(999,A1:B3,2,FALSE)"),
        ("=C2+D2", "=C2+D2"),
        ("=SUM(B2:B4)", "=SUM(B2:B4)"),
        ("=A2*2", "=A2*2"),
        ("=sum( B2:B4 )", "=SUM(B2:B4)"),
    ] {
        let mut grid = Grid::new(if typed.starts_with("=VLOOKUP") { 3 } else { 4 });
        grid.update(typed, typed).unwrap();
        assert_eq!(grid.editable(), expected);
        let export = grid
            .runtime
            .export_project_v3(grid.runtime.current_revision())
            .unwrap();
        let mut reopened = None;
        open_project(&mut reopened, &export.bytes, OCCURRENCE).unwrap();
        assert_eq!(
            Grid {
                runtime: reopened.unwrap(),
                collection: grid.collection.clone()
            }
            .editable(),
            expected
        );
    }
}

#[test]
fn authored_formula_spelling_history_and_refusal() {
    let mut grid = Grid::new(4);
    grid.update("=A2*2", "=A2*2").unwrap();
    let before = grid.runtime.current_revision().to_owned();
    grid.update("=A2*2", "=A2 * 2").unwrap();
    assert_ne!(grid.runtime.current_revision(), before);
    assert_eq!(grid.editable(), "=A2 * 2");
    grid.history("undo");
    assert_eq!(grid.editable(), "=A2*2");
    grid.history("redo");
    assert_eq!(grid.editable(), "=A2 * 2");
    let before = grid.runtime.current_revision().to_owned();
    assert_eq!(
        grid.update("=A2*2", "=A3*2").unwrap_err(),
        "authored_formula_mismatch"
    );
    assert_eq!(grid.runtime.current_revision(), before);
    assert_eq!(grid.editable(), "=A2 * 2");
}

#[test]
fn authored_formula_drops_on_row_insert() {
    let mut grid = Grid::new(4);
    grid.update("=A2*2", "=A2*2").unwrap();
    let input = grid.input("");
    let before = RowPosition::Before(input.geometry.rows[0].as_str().into());
    grid.runtime
        .insert_row(
            (Some(&before), 1),
            &input.expected_revision,
            &grid.collection,
            &[],
        )
        .unwrap();
    assert_ne!(grid.editable(), "=A2*2");
    assert!(tachiko_storage::encode_roproj_v3(grid.runtime.session.document()).is_ok());
}

#[test]
fn authored_formula_clear_undo_and_redo() {
    let mut grid = Grid::new(4);
    let authored = "=A2  *  2";
    grid.update(authored, authored).unwrap();
    let before = grid.runtime.session.document().clone();
    let revision = grid.runtime.current_revision().to_owned();
    grid.runtime
        .write_cell_at(&revision, &grid.collection, 4, 5, &ScalarEditInput::Clear)
        .unwrap();
    let cleared = grid.runtime.session.document().clone();
    assert!(cleared.authored_formulas.is_empty());
    grid.history("undo");
    assert_eq!(grid.runtime.session.document(), &before);
    assert_eq!(grid.editable(), authored);
    grid.history("redo");
    assert_eq!(grid.runtime.session.document(), &cleared);
}

#[test]
fn authored_formula_row_insert_undo_and_redo() {
    let mut grid = Grid::new(4);
    let authored = "=A2  *  2";
    grid.update(authored, authored).unwrap();
    let document = grid.runtime.session.document().clone();
    let input = grid.input("");
    let before = RowPosition::Before(input.geometry.rows[0].as_str().into());
    grid.runtime
        .insert_row(
            (Some(&before), 1),
            &input.expected_revision,
            &grid.collection,
            &[],
        )
        .unwrap();
    assert!(grid.runtime.session.document().authored_formulas.is_empty());
    grid.history("undo");
    assert_eq!(grid.runtime.session.document(), &document);
    assert_eq!(grid.editable(), authored);
    grid.history("redo");
    assert!(grid.runtime.session.document().authored_formulas.is_empty());
}

#[test]
fn authored_formula_table_delete_undo_and_redo() {
    let mut grid = Grid::new(4);
    let revision = grid.runtime.current_revision().to_owned();
    grid.runtime
        .add_table(
            &revision,
            "Other",
            &[NewTableColumnInput {
                name: "Value".into(),
                field_type: "number".into(),
                required: false,
            }],
        )
        .unwrap();
    let authored = "=A2  *  2";
    grid.update(authored, authored).unwrap();
    let before = grid.runtime.session.document().clone();
    let revision = grid.runtime.current_revision().to_owned();
    grid.runtime
        .delete_table(&revision, &grid.collection)
        .unwrap();
    let deleted = grid.runtime.session.document().clone();
    assert!(deleted.authored_formulas.is_empty());
    grid.history("undo");
    assert_eq!(grid.editable(), authored);
    assert_eq!(grid.runtime.session.document(), &before);
    grid.history("redo");
    assert_eq!(grid.runtime.session.document(), &deleted);
}

#[test]
fn authored_formula_project_format_window() {
    use tachiko_storage::{
        decode_roproj_current, decode_roproj_v3, encode_roproj_current, encode_roproj_v3,
        to_canonical_string,
    };
    let mut grid = Grid::new(4);
    let empty_store = PresentationStore::default();
    let document = grid.runtime.session.document();
    let legacy = encode_roproj_v3(document).unwrap();
    assert_eq!(
        encode_roproj_current(document, &empty_store).unwrap(),
        legacy
    );
    assert_eq!(decode_roproj_v3(&legacy).unwrap(), *document);

    grid.update("=A2*2", "=A2*2").unwrap();
    let document = grid.runtime.session.document();
    let current = encode_roproj_current(document, &empty_store).unwrap();
    let manifest = std::str::from_utf8(current.file("manifest.json").unwrap()).unwrap();
    assert!(manifest.contains(r#""format_version": 4"#));
    assert_eq!(decode_roproj_current(&current).unwrap(), *document);
    for error in [
        encode_roproj_v3(document).unwrap_err(),
        to_canonical_string(document).unwrap_err(),
    ] {
        assert!(matches!(
            error,
            tachiko_storage::FormatError::UnsupportedAuthoredFormula
        ));
    }
}
