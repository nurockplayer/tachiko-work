use crate::{
    DesignerError, DesignerRuntime, PositionalFormulaCopy, PublicationProjection, SemanticCommand,
    table_error, tracker_error, value_command,
};

use super::{PasteCellPlan, PasteCommandContext, check_dimensions};
use crate::SchemaId;

impl DesignerRuntime {
    pub(crate) fn copy_formula_at(
        &mut self,
        expected: &str,
        copy: &PositionalFormulaCopy,
    ) -> Result<PublicationProjection, DesignerError> {
        self.check_revision(expected)?;
        let spec = self.collection_spec(&copy.collection)?;
        let (row, column) = (copy.row, copy.column);
        if row == 0 || column == 0 || !spec.native_table_rows {
            return Err(table_error(
                "positional copy requires 1-based positions in a native scalar table",
            ));
        }
        if row <= spec.entities.len() && column <= spec.columns.len() {
            return Err(table_error(
                "positional copy requires an unallocated destination",
            ));
        }
        if copy.fixed_references.len() > crate::MAX_FIELD_QUERY_TARGETS {
            return Err(tracker_error("formula copy range is empty or too large"));
        }
        check_dimensions(self.profile, &copy.collection, row, column)?;
        let document = self.session.document();
        let schema = &document.schemas[&SchemaId::from(spec.summary.id.clone())];
        let mut allocation = self.allocate_paste_positions(spec, document, row, column)?;
        let (target, expression) = crate::copy_formula::positional_expression(
            document,
            spec,
            copy,
            &allocation.columns,
            &allocation.rows,
        )?;
        let context = PasteCommandContext {
            document,
            schema,
            spec,
        };
        let restore = if let Some(row) = allocation.rows.last_mut() {
            row.fields
                .insert(target.field, crate::Value::Formula(expression));
            None
        } else {
            Some((target, expression))
        };
        let mut commands = PasteCellPlan::default().into_commands(
            context,
            &allocation.columns,
            allocation.rows,
            spec.entities.len(),
        )?;
        if let Some((target, expression)) = restore {
            commands.inverse.insert(0, value_command(&target, None));
            commands
                .forward
                .push(SemanticCommand::formula_restore(target, expression));
        }
        let publication = self.record_edit(expected, commands.forward, commands.inverse)?;
        self.row_serial = allocation.row_serial;
        Ok(publication)
    }
}
