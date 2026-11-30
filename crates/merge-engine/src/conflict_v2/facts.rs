use tachiko_semantic_core::DocumentId;

use super::{ConflictFacetV2, ConflictTarget, MergeConflictV2, MergeValueV2, classify};

pub(super) struct ConflictFactsV2 {
    pub(super) base: Option<MergeValueV2>,
    pub(super) left: Option<MergeValueV2>,
    pub(super) right: Option<MergeValueV2>,
}

impl MergeConflictV2 {
    pub(super) fn new(
        document: &DocumentId,
        target: ConflictTarget,
        facet: ConflictFacetV2,
        facts: ConflictFactsV2,
    ) -> Self {
        assert!(facet.validate_target(&target).is_ok());
        let ConflictFactsV2 { base, left, right } = facts;
        let kind = classify(base.as_ref(), left.as_ref(), right.as_ref())
            .expect("merge v2 emitted facts that do not form a structural conflict");
        Self {
            document: document.clone(),
            target,
            facet,
            kind,
            base: base.into(),
            left: left.into(),
            right: right.into(),
        }
    }
}
