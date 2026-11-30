use std::collections::BTreeSet;

use super::{
    DisclosureRequirement, Document, DocumentScopeId, EntityId, FieldId, FieldRef,
    NormalizedAnalysisDefinition, OperationFamily, PatchLifecycle, Value,
    analysis_entity_requirement, is_calculated_field,
};

#[derive(Clone, Copy)]
pub(super) struct CandidateDisclosure<'a> {
    pub(super) document_scope: &'a DocumentScopeId,
    pub(super) document: &'a Document,
    pub(super) definition: &'a NormalizedAnalysisDefinition,
    pub(super) document_requirement: &'a DisclosureRequirement,
    pub(super) entity_id: &'a EntityId,
}

pub(super) fn collect(
    lifecycle: &PatchLifecycle,
    candidate: CandidateDisclosure<'_>,
    requested_fields: &BTreeSet<FieldId>,
    requirements: &mut BTreeSet<DisclosureRequirement>,
    formula_roots: &mut Vec<FieldRef>,
) {
    let CandidateDisclosure {
        document_scope,
        document,
        definition,
        document_requirement,
        entity_id,
    } = candidate;
    let entity = &document.entities[entity_id];
    requirements.insert(analysis_entity_requirement(
        document_scope,
        document,
        entity_id,
        &entity.schema,
    ));
    for field in requested_fields {
        let target = FieldRef::new(entity_id.clone(), field.clone());
        requirements.insert(lifecycle.field_scope(document, &target).map_or_else(
            |_| document_requirement.clone(),
            |scope| DisclosureRequirement {
                family: OperationFamily::AnalysisQuery,
                scope,
            },
        ));
        if matches!(entity.fields.get(field), Some(Value::Formula(_)))
            && is_calculated_field(definition, field)
        {
            formula_roots.push(target);
        }
        if let Some(Value::Reference(reference)) = entity.fields.get(field) {
            let scope = document.entities.get(reference).map_or_else(
                || document_requirement.clone(),
                |referenced| {
                    analysis_entity_requirement(
                        document_scope,
                        document,
                        &referenced.id,
                        &referenced.schema,
                    )
                },
            );
            requirements.insert(scope);
        }
    }
}
