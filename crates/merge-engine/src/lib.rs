//! Semantic three-way merge for Tachiko Work documents.

mod conflict_facts;
mod conflict_v2;
mod entity_field_selection;
mod entity_merge;
mod schema_field_merge;
mod schema_merge;
mod v1_support;

pub use conflict_facts::{
    ConflictFact, EntitySubject, MergeValue, SchemaFieldSubject, SchemaSubject,
};
pub use conflict_v2::{
    ConflictFacetV2, ConflictFactV2, EntitySubjectV2, MergeConflictV2, MergeOutcomeV2,
    MergeValueV2, SEMANTIC_CONFLICT_V2, SchemaFieldSubjectV2, SchemaSubjectV2,
    UnsupportedTargetFacetV2, merge_v2,
};

use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
};

use tachiko_semantic_core::{
    Document, DocumentId, Entity, EntityId, FieldId, FieldRef, SchemaId, Value,
};

use entity_field_selection::{EntityFieldSelection, RetainedSource, StoredCell};
use entity_merge::merge_entities;
use schema_merge::merge_schemas;

pub const SEMANTIC_CONFLICT_V1: &str = "tachiko.semantic-conflict/v1";

#[derive(Clone, Debug, PartialEq)]
pub enum MergeOutcome {
    Merged(MergeCandidate),
    Conflicted(Vec<MergeConflict>),
    UnsupportedKeyedGroupedSumDefinitionChange,
    UnsupportedFieldConstraintChange,
    UnsupportedDisplayName,
    UnsupportedNumberFormat,
    UnsupportedFieldOrder,
    UnsupportedHeaderless,
    UnsupportedRowRank,
    UnsupportedAutoField,
    UnsupportedRetainedExcel,
}

/// Conflict-free structural result awaiting workspace finalization.
#[derive(Clone, Debug, PartialEq)]
pub struct MergeCandidate {
    document: Document,
    unmaterialized_fields: Vec<UnmaterializedStoredFact>,
}

impl MergeCandidate {
    /// Consume the candidate into its semantic state and finalization evidence.
    #[must_use]
    pub fn into_parts(self) -> (Document, Vec<UnmaterializedStoredFact>) {
        (self.document, self.unmaterialized_fields)
    }

    /// Stored facts that could not retain their schema-qualified target in the candidate state.
    #[must_use]
    pub fn unmaterialized_fields(&self) -> &[UnmaterializedStoredFact] {
        &self.unmaterialized_fields
    }
}

impl std::ops::Deref for MergeCandidate {
    type Target = Document;

    fn deref(&self) -> &Self::Target {
        &self.document
    }
}

/// A selected stored fact whose qualified target cannot be represented by the selected schema.
#[derive(Clone, Debug, PartialEq)]
pub struct UnmaterializedStoredFact {
    entity: EntityId,
    source_schema: SchemaId,
    selected_schema: SchemaId,
    field: FieldId,
    value: Value,
    source: Option<RetainedSource>,
}

impl UnmaterializedStoredFact {
    #[must_use]
    pub fn entity(&self) -> &EntityId {
        &self.entity
    }

    #[must_use]
    pub fn source_schema(&self) -> &SchemaId {
        &self.source_schema
    }

    #[must_use]
    pub fn selected_schema(&self) -> &SchemaId {
        &self.selected_schema
    }

    #[must_use]
    pub fn field(&self) -> &FieldId {
        &self.field
    }

    #[must_use]
    pub fn value(&self) -> &Value {
        &self.value
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MergeConflict {
    contract: SemanticConflictContract,
    document: DocumentId,
    target: ConflictTarget,
    facet: ConflictFacet,
    kind: ConflictKind,
    base: ConflictFact,
    left: ConflictFact,
    right: ConflictFact,
}

impl MergeConflict {
    fn new(
        coordinate: ConflictCoordinate<'_>,
        base: Option<MergeValue>,
        left: Option<MergeValue>,
        right: Option<MergeValue>,
    ) -> Self {
        assert!(
            coordinate.target.allows(coordinate.facet),
            "merge engine emitted an invalid target/facet pair"
        );
        let kind = ConflictKind::classify(base.as_ref(), left.as_ref(), right.as_ref())
            .expect("merge engine emitted facts that are not a Semantic Conflict v1 conflict");
        Self {
            contract: SemanticConflictContract::V1,
            document: coordinate.document.clone(),
            target: coordinate.target,
            facet: coordinate.facet,
            kind,
            base: ConflictFact::from(base),
            left: ConflictFact::from(left),
            right: ConflictFact::from(right),
        }
    }

    #[must_use]
    pub const fn contract(&self) -> SemanticConflictContract {
        self.contract
    }

    #[must_use]
    pub fn document(&self) -> &DocumentId {
        &self.document
    }

    #[must_use]
    pub fn target(&self) -> &ConflictTarget {
        &self.target
    }

    #[must_use]
    pub const fn facet(&self) -> ConflictFacet {
        self.facet
    }

    #[must_use]
    pub const fn kind(&self) -> ConflictKind {
        self.kind
    }

    #[must_use]
    pub fn base(&self) -> &ConflictFact {
        &self.base
    }

    #[must_use]
    pub fn left(&self) -> &ConflictFact {
        &self.left
    }

    #[must_use]
    pub fn right(&self) -> &ConflictFact {
        &self.right
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum SemanticConflictContract {
    V1,
}

impl SemanticConflictContract {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::V1 => SEMANTIC_CONFLICT_V1,
        }
    }
}

impl std::str::FromStr for SemanticConflictContract {
    type Err = UnsupportedConflictContract;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::try_from(value)
    }
}

impl TryFrom<&str> for SemanticConflictContract {
    type Error = UnsupportedConflictContract;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            SEMANTIC_CONFLICT_V1 => Ok(Self::V1),
            _ => Err(UnsupportedConflictContract(value.to_owned())),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnsupportedConflictContract(String);

impl std::fmt::Display for UnsupportedConflictContract {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "unsupported semantic conflict contract '{}'",
            self.0
        )
    }
}

impl std::error::Error for UnsupportedConflictContract {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ConflictTarget {
    Document(DocumentId),
    Schema(SchemaId),
    SchemaField {
        schema: SchemaId,
        field: FieldId,
    },
    Entity(EntityId),
    StoredEntityField {
        entity: EntityId,
        schema: SchemaId,
        field: FieldId,
    },
}

impl ConflictTarget {
    const fn subject_rank(&self) -> u8 {
        match self {
            Self::Document(_) => 0,
            Self::Schema(_) => 1,
            Self::SchemaField { .. } => 2,
            Self::Entity(_) => 3,
            Self::StoredEntityField { .. } => 4,
        }
    }

    fn canonical_cmp(&self, other: &Self) -> Ordering {
        self.subject_rank()
            .cmp(&other.subject_rank())
            .then_with(|| match (self, other) {
                (Self::Document(left), Self::Document(right)) => left.cmp(right),
                (Self::Schema(left), Self::Schema(right)) => left.cmp(right),
                (
                    Self::SchemaField {
                        schema: left_schema,
                        field: left_field,
                    },
                    Self::SchemaField {
                        schema: right_schema,
                        field: right_field,
                    },
                ) => (left_schema, left_field).cmp(&(right_schema, right_field)),
                (Self::Entity(left), Self::Entity(right)) => left.cmp(right),
                (
                    Self::StoredEntityField {
                        entity: left_entity,
                        schema: left_schema,
                        field: left_field,
                    },
                    Self::StoredEntityField {
                        entity: right_entity,
                        schema: right_schema,
                        field: right_field,
                    },
                ) => (left_entity, left_schema, left_field).cmp(&(
                    right_entity,
                    right_schema,
                    right_field,
                )),
                _ => Ordering::Equal,
            })
    }

    #[must_use]
    pub const fn allows(&self, facet: ConflictFacet) -> bool {
        facet.canonical_rank(self).is_some()
    }

    /// Check that a direct facet is valid for this closed target family.
    ///
    /// # Errors
    ///
    /// Returns a typed compatibility error for an unsupported pairing.
    pub fn validate_facet(&self, facet: ConflictFacet) -> Result<(), UnsupportedTargetFacet> {
        if self.allows(facet) {
            Ok(())
        } else {
            Err(UnsupportedTargetFacet {
                target: self.clone(),
                facet,
            })
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnsupportedTargetFacet {
    pub target: ConflictTarget,
    pub facet: ConflictFacet,
}

impl std::fmt::Display for UnsupportedTargetFacet {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "unsupported semantic conflict target/facet pairing: {:?} / {:?}",
            self.target, self.facet
        )
    }
}

impl std::error::Error for UnsupportedTargetFacet {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConflictFacet {
    Subject,
    Title,
    Key,
    FieldType,
    Requiredness,
    Schema,
    StoredValue,
}

impl ConflictFacet {
    const fn canonical_rank(self, target: &ConflictTarget) -> Option<u8> {
        match (target, self) {
            (ConflictTarget::Document(_), Self::Title)
            | (
                ConflictTarget::Schema(_)
                | ConflictTarget::SchemaField { .. }
                | ConflictTarget::Entity(_),
                Self::Subject,
            )
            | (ConflictTarget::StoredEntityField { .. }, Self::StoredValue) => Some(0),
            (
                ConflictTarget::Schema(_)
                | ConflictTarget::SchemaField { .. }
                | ConflictTarget::Entity(_),
                Self::Key,
            ) => Some(1),
            (ConflictTarget::SchemaField { .. }, Self::FieldType)
            | (ConflictTarget::Entity(_), Self::Schema) => Some(2),
            (ConflictTarget::SchemaField { .. }, Self::Requiredness) => Some(3),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConflictKind {
    ConcurrentAddition,
    DeleteModify,
    ConcurrentChange,
    PositionalOrderChange,
}

impl ConflictKind {
    const fn canonical_rank(self) -> u8 {
        match self {
            Self::ConcurrentAddition => 0,
            Self::DeleteModify => 1,
            Self::ConcurrentChange => 2,
            Self::PositionalOrderChange => 3,
        }
    }

    fn classify(
        base: Option<&MergeValue>,
        left: Option<&MergeValue>,
        right: Option<&MergeValue>,
    ) -> Option<Self> {
        match (base, left, right) {
            (None, Some(_), Some(_)) => Some(Self::ConcurrentAddition),
            (Some(_), None, Some(_)) | (Some(_), Some(_), None) => Some(Self::DeleteModify),
            (Some(_), Some(_), Some(_)) => Some(Self::ConcurrentChange),
            _ => None,
        }
    }
}

impl std::str::FromStr for ConflictKind {
    type Err = UnsupportedConflictKind;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::try_from(value)
    }
}

impl TryFrom<&str> for ConflictKind {
    type Error = UnsupportedConflictKind;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "concurrent_addition" => Ok(Self::ConcurrentAddition),
            "delete_modify" => Ok(Self::DeleteModify),
            "concurrent_change" => Ok(Self::ConcurrentChange),
            _ => Err(UnsupportedConflictKind(value.to_owned())),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnsupportedConflictKind(String);

impl std::fmt::Display for UnsupportedConflictKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "unsupported semantic conflict kind '{}'", self.0)
    }
}

impl std::error::Error for UnsupportedConflictKind {}

/// Merge semantic changes from `ours` and `theirs` against their common `base`.
///
/// This engine owns model-level reconciliation only. Workspace-engine applies
/// semantic validation and operation-specific gates to inputs and candidates.
#[must_use]
pub fn merge(base: &Document, ours: &Document, theirs: &Document) -> MergeOutcome {
    if [base, ours, theirs]
        .iter()
        .any(|document| document.has_headerless_schemas())
    {
        return MergeOutcome::UnsupportedHeaderless;
    }
    if [base, ours, theirs]
        .iter()
        .any(|document| document.has_auto_fields())
    {
        return MergeOutcome::UnsupportedAutoField;
    }
    if let Some(refusal) = v1_support::first_refusal(base, ours, theirs) {
        return refusal;
    }
    merge_supported(base, ours, theirs)
}

fn merge_supported(base: &Document, ours: &Document, theirs: &Document) -> MergeOutcome {
    let mut conflicts = Vec::new();
    let mut unmaterialized_fields = Vec::new();
    let title = merge_scalar(
        ConflictCoordinate::new(
            &base.id,
            ConflictTarget::Document(base.id.clone()),
            ConflictFacet::Title,
        ),
        ThreeWay::new(&base.title, &ours.title, &theirs.title),
        |title| MergeValue::DocumentTitle(title.clone()),
        &mut conflicts,
    );
    let schemas = merge_schemas(
        &base.id,
        &base.schemas,
        &ours.schemas,
        &theirs.schemas,
        &mut conflicts,
    );
    let mut retained_excel_formulas = BTreeMap::new();
    let entities = merge_entities(
        ThreeWay::new(base, ours, theirs),
        &mut FieldMergeEvidence {
            unmaterialized_fields: &mut unmaterialized_fields,
            retained_excel_formulas: &mut retained_excel_formulas,
            conflicts: &mut conflicts,
        },
    );

    if !conflicts.is_empty() {
        conflicts.sort_by(|left, right| {
            left.target
                .canonical_cmp(&right.target)
                .then_with(|| {
                    left.facet
                        .canonical_rank(&left.target)
                        .unwrap_or(u8::MAX)
                        .cmp(&right.facet.canonical_rank(&right.target).unwrap_or(u8::MAX))
                })
                .then_with(|| left.kind.canonical_rank().cmp(&right.kind.canonical_rank()))
        });
        return MergeOutcome::Conflicted(conflicts);
    }

    let (Some(title), Some(schemas), Some(entities)) = (title, schemas, entities) else {
        unreachable!("missing merge selection must have produced a conflict")
    };
    let authored_formulas = merge_authored_formulas(ThreeWay::new(base, ours, theirs), &entities);
    MergeOutcome::Merged(MergeCandidate {
        document: Document {
            id: base.id.clone(),
            title,
            schemas,
            entities,
            authored_formulas,
            retained_excel_formulas,
            keyed_grouped_sum_definitions: base.keyed_grouped_sum_definitions.clone(),
        },
        unmaterialized_fields,
    })
}

fn merge_authored_formulas(
    inputs: ThreeWay<&Document>,
    entities: &BTreeMap<EntityId, Entity>,
) -> BTreeMap<EntityId, BTreeMap<FieldId, String>> {
    let ThreeWay { base, ours, theirs } = inputs;
    let targets: BTreeSet<_> = [base, ours, theirs]
        .into_iter()
        .flat_map(|document| &document.authored_formulas)
        .flat_map(|(entity, texts)| texts.keys().map(move |field| (entity, field)))
        .collect();
    let mut merged = BTreeMap::<_, BTreeMap<_, _>>::new();
    for (entity_id, field) in targets {
        let Some(entity) = entities.get(entity_id) else {
            continue;
        };
        let Some(value @ Value::Formula(_)) = entity.fields.get(field) else {
            continue;
        };
        let original = matching_authored_text(base, entity, field, value);
        let left = matching_authored_text(ours, entity, field, value);
        let right = matching_authored_text(theirs, entity, field, value);
        // Concurrent presentation edits keep a spelling independently of side order.
        if let Some(text) =
            choose(&original, &left, &right).unwrap_or_else(|| left.into_iter().chain(right).min())
        {
            merged
                .entry(entity_id.clone())
                .or_default()
                .insert(field.clone(), text.clone());
        }
    }
    merged
}

fn matching_authored_text<'a>(
    document: &'a Document,
    entity: &Entity,
    field: &FieldId,
    value: &Value,
) -> Option<&'a String> {
    let source = document.entities.get(&entity.id)?;
    let text = document.authored_formulas.get(&entity.id)?.get(field)?;
    (source.schema == entity.schema && source.fields.get(field) == Some(value)).then_some(text)
}

struct FieldMergeEvidence<'evidence> {
    retained_excel_formulas: &'evidence mut BTreeMap<FieldRef, String>,
    unmaterialized_fields: &'evidence mut Vec<UnmaterializedStoredFact>,
    conflicts: &'evidence mut Vec<MergeConflict>,
}

fn merge_entity_fields(
    inputs: ThreeWay<&Document>,
    entity_id: &EntityId,
    selected_schema: Option<&SchemaId>,
    entities: ThreeWay<&Entity>,
    evidence: &mut FieldMergeEvidence<'_>,
) -> Option<BTreeMap<FieldId, Value>> {
    let ThreeWay { base, ours, theirs } = entities;
    let field_targets: BTreeSet<_> = base
        .fields
        .keys()
        .map(|field| (base.schema.clone(), field.clone()))
        .chain(
            ours.fields
                .keys()
                .map(|field| (ours.schema.clone(), field.clone())),
        )
        .chain(
            theirs
                .fields
                .keys()
                .map(|field| (theirs.schema.clone(), field.clone())),
        )
        .collect();
    let mut fields = BTreeMap::new();
    let mut complete = selected_schema.is_some();

    for (schema_id, field_id) in field_targets {
        let cell = |doc| StoredCell::at(doc, entity_id, &schema_id, &field_id);
        match merge_optional(
            ConflictCoordinate::new(
                &inputs.base.id,
                ConflictTarget::StoredEntityField {
                    entity: entity_id.clone(),
                    schema: schema_id.clone(),
                    field: field_id.clone(),
                },
                ConflictFacet::StoredValue,
            ),
            ThreeWay::new(
                cell(inputs.base).as_ref(),
                cell(inputs.ours).as_ref(),
                cell(inputs.theirs).as_ref(),
            ),
            |field| MergeValue::FieldValue(field.value.clone()),
            evidence.conflicts,
        ) {
            OptionalChoice::Chosen(Some(field)) => {
                let Some(selected_schema) = selected_schema else {
                    continue;
                };
                if selected_schema == &schema_id {
                    field.materialize(entity_id, field_id, &mut fields, evidence);
                } else {
                    let selection = EntityFieldSelection::new(entity_id, selected_schema);
                    evidence
                        .unmaterialized_fields
                        .push(selection.unmaterialized_fact(schema_id, field_id, field));
                }
            }
            OptionalChoice::Chosen(None) => {}
            OptionalChoice::Conflict => complete = false,
        }
    }

    complete.then_some(fields)
}

struct ConflictCoordinate<'document> {
    document: &'document DocumentId,
    target: ConflictTarget,
    facet: ConflictFacet,
}

impl<'document> ConflictCoordinate<'document> {
    fn new(document: &'document DocumentId, target: ConflictTarget, facet: ConflictFacet) -> Self {
        Self {
            document,
            target,
            facet,
        }
    }
}

#[derive(Clone, Copy)]
struct ThreeWay<T> {
    base: T,
    ours: T,
    theirs: T,
}

impl<T> ThreeWay<T> {
    fn new(base: T, ours: T, theirs: T) -> Self {
        Self { base, ours, theirs }
    }
}

fn merge_scalar<T: Clone + PartialEq>(
    coordinate: ConflictCoordinate<'_>,
    inputs: ThreeWay<&T>,
    value: impl Fn(&T) -> MergeValue,
    conflicts: &mut Vec<MergeConflict>,
) -> Option<T> {
    let ThreeWay { base, ours, theirs } = inputs;
    let selected = choose(base, ours, theirs);
    if selected.is_none() {
        conflicts.push(MergeConflict::new(
            coordinate,
            Some(value(base)),
            Some(value(ours)),
            Some(value(theirs)),
        ));
    }
    selected
}

fn merge_optional<T: Clone + PartialEq>(
    coordinate: ConflictCoordinate<'_>,
    inputs: ThreeWay<Option<&T>>,
    value: impl Fn(&T) -> MergeValue,
    conflicts: &mut Vec<MergeConflict>,
) -> OptionalChoice<T> {
    let ThreeWay { base, ours, theirs } = inputs;
    let selected = choose_optional(base, ours, theirs);
    if matches!(selected, OptionalChoice::Conflict) {
        conflicts.push(MergeConflict::new(
            coordinate,
            base.map(&value),
            ours.map(&value),
            theirs.map(value),
        ));
    }
    selected
}

fn choose<T: Clone + PartialEq>(base: &T, ours: &T, theirs: &T) -> Option<T> {
    if ours == theirs {
        Some(ours.clone())
    } else if ours == base {
        Some(theirs.clone())
    } else if theirs == base {
        Some(ours.clone())
    } else {
        None
    }
}

fn choose_optional<T: Clone + PartialEq>(
    base: Option<&T>,
    ours: Option<&T>,
    theirs: Option<&T>,
) -> OptionalChoice<T> {
    if ours == theirs {
        OptionalChoice::Chosen(ours.cloned())
    } else if ours == base {
        OptionalChoice::Chosen(theirs.cloned())
    } else if theirs == base {
        OptionalChoice::Chosen(ours.cloned())
    } else {
        OptionalChoice::Conflict
    }
}

enum OptionalChoice<T> {
    Chosen(Option<T>),
    Conflict,
}

#[cfg(test)]
mod tests;
