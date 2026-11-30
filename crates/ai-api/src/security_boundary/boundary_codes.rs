use super::AiBoundaryCode;

pub const TRUSTED_CONTEXT_UNAVAILABLE: AiBoundaryCode =
    AiBoundaryCode("security.trusted_context_unavailable");
pub const RAW_MUTATION_DENIED: AiBoundaryCode = AiBoundaryCode("security.raw_mutation_denied");
pub const HOST_EFFECT_DENIED: AiBoundaryCode = AiBoundaryCode("security.host_effect_denied");
pub const AUTHORIZATION_DENIED: AiBoundaryCode = AiBoundaryCode("security.authorization_denied");
pub const APPROVAL_DENIED: AiBoundaryCode = AiBoundaryCode("security.approval_denied");
pub const PROPOSAL_REJECTED: AiBoundaryCode = AiBoundaryCode("semantic.proposal_rejected");
pub const NO_CHANGE: AiBoundaryCode = AiBoundaryCode("semantic.no_change");
pub const STALE: AiBoundaryCode = AiBoundaryCode("semantic.stale");
pub const SEMANTIC_GATE_REJECTED: AiBoundaryCode = AiBoundaryCode("semantic.gate_rejected");
pub const PUBLICATION_CONFLICT: AiBoundaryCode = AiBoundaryCode("semantic.publication_conflict");
pub const VERIFICATION_FAILED: AiBoundaryCode = AiBoundaryCode("semantic.verification_failed");
