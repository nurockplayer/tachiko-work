use std::collections::BTreeSet;

use crate::Document;
use crate::patch_lifecycle::{
    DisclosureRequirement, DocumentScopeId, FormulaUpdateCommand, OperationFamily, PatchLifecycle,
};

use super::document_requirement;

impl PatchLifecycle {
    pub(super) fn update_disclosure_requirements(
        &self,
        document_scope: &DocumentScopeId,
        document: &Document,
        command: &FormulaUpdateCommand,
    ) -> BTreeSet<DisclosureRequirement> {
        let mut disclosure = BTreeSet::new();
        for field in std::iter::once(command.target()).chain(command.references()) {
            disclosure.insert(
                self.field_requirement(document, OperationFamily::FormulaUpdate, field)
                    .unwrap_or_else(|_| {
                        document_requirement(
                            document_scope,
                            document,
                            OperationFamily::FormulaUpdate,
                        )
                    }),
            );
        }
        disclosure
    }
}
