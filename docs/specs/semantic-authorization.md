# Semantic Authorization and Approval Specification

Decision state: Accepted under
[ADR-0026](../decisions/ADR-0026-scoped-semantic-authorization-and-approval.md),
with receipt/retained-transition separation reconciled by
[ADR-0032](../decisions/ADR-0032-semantic-execution-and-transition-taxonomy.md),
reusable team-policy, administration, recovery, and audit boundaries constrained by
[ADR-0034](../decisions/ADR-0034-team-workspace-policy-and-recovery-boundary.md),
and the bounded desktop native trusted-host composition for delegated Human approval selected by
[ADR-0039](../decisions/ADR-0039-native-trusted-host-delegated-human-approval.md).

Implementation state: partially implemented by the provisional
`workspace-engine::patch_lifecycle` module under Issue #29. It provides one
trusted in-process lifecycle registry for domain-scoped principals, relational
Grants, trusted footprint derivation, disclosure-gated preview, exact finite
Human Approval, expiry/revocation/replay checks, transition-aware policy
binding, exclusive Approval reservation, atomic semantic publication/
consumption, verification, trusted receipts, and Query-reduced execution
responses for the current stable-ID field-value and FormulaUpdate Command
families and ordered AtomicBatch. Issue #30's provisional `ai-api` seam now
obtains identity/time only from trusted host context, requires this lifecycle to prove an active
Delegated occurrence, delegates typed Propose/Execute to it, returns disclosure-
safe stable codes, and rejects raw mutation and host effects. A Human session
principal is not an AI credential. Issue #93 now supplies the current internal
resident session, opaque monotonic revision, and guarded in-process state
installation through that existing publication seam. Concrete identity
provisioning, durable registry/receipt storage, public DTO/wire integrity,
broader cross-host concurrency, and transaction/recovery mechanics remain
unimplemented. Reusable team policy and administration are Accepted only at the
logical boundary defined by ADR-0034; no concrete policy/IAM runtime is
implemented. Current convenience `Suggestion` remains inert and is not a
SemanticPatch, Grant, Approval, execution credential, or public protocol.

Decision issue: [#28](https://github.com/nurockplayer/tachiko-work/issues/28)

Related authority:
[ADR-0007](../decisions/ADR-0007-ai-semantic-interaction-model.md),
[ADR-0015](../decisions/ADR-0015-stable-semantic-identity.md),
[ADR-0019](../decisions/ADR-0019-staged-semantic-validation-and-diagnostics.md),
[ADR-0020](../decisions/ADR-0020-first-class-headless-semantic-api.md),
[ADR-0022](../decisions/ADR-0022-resident-semantic-runtime-and-host-boundary.md),
[ADR-0024](../decisions/ADR-0024-revision-pinned-semantic-patch.md),
[ADR-0032](../decisions/ADR-0032-semantic-execution-and-transition-taxonomy.md),
[ADR-0034](../decisions/ADR-0034-team-workspace-policy-and-recovery-boundary.md), and
[ADR-0039](../decisions/ADR-0039-native-trusted-host-delegated-human-approval.md).

## Purpose

Define the smallest provider-neutral contract needed to authorize semantic
Query, Propose, Approve, and Execute behavior and to require exact Human
approval for a proposal originated by or executed with Delegated authority.

This specification defines:

- opaque principals within one trusted authorization domain;
- independently grantable semantic actions, operation families, and mutation
  classes;
- a closed set of document-local stable-ID scope atoms;
- trusted relational derivation of operation-family, disclosure, and
  canonical-write requirements;
- exact approval binding without selecting digest or wire bytes;
- finite expiry, revocation, retry, and at-most-once successful publication;
- minimum proposal, approval, and execution provenance; and
- the boundary between semantic authorization and host/external effects.

It consumes ADR-0024 `SemanticPatch`, `ExactChangeBinding`, semantic-base, and
stale laws exactly. It does not restate or amend those laws, define another
mutation vocabulary, introduce a policy DSL, or freeze a public Rust/Serde/wire
DTO.

## Contract boundary

```text
trusted identity / authorization domain
              |
              v
authenticated Principal + live Grants
              |
              v
trusted derivation of operation family + disclosure/write scope + mutation classes
              |
              v
Query / Propose / Approve / Execute authorization
              |
              v
direct Human Execute OR immutable ADR-0024 SemanticPatch
                         + exact Human Approval when required
              |
              v
current evaluated context + authoritative semantic gate
              |
              v
common publication-boundary condition
              |
              v
atomic semantic publication
plus Approval consumption only for Approval-gated Execute
              |
              v
result revision + minimum provenance

separate host-effect domains beside this path:
storage / filesystem / browser persistence / network / Git / process / plugin
```

Semantic admissibility, operation gating, authorization, approval, and host
authority are independent. Passing one never satisfies another.

## Terminology

### Authorization domain

The trusted context in which Principal, Grant, and Approval identifiers are
resolved and registry state is authoritative. The exact host/session/account
mechanism and domain identifier encoding are Provisional.

### Principal

One non-reusable, non-reassignable occurrence of an accountable authorization
subject with one immutable authorization kind, resolved by the trusted identity
or host boundary within one authorization domain.

```text
PrincipalKind = Human | Delegated
```

`Delegated` includes agents, automation, services, plugins, and similar
non-human authorities. Provider, model, tool, prompt, confidence, and
self-reported metadata are provenance, not principal class or privilege.

### Grant

An immutable authorization issuance occurrence created through a trusted host
authorization authority for one subject principal. One or more live Grants may
combine to cover one complete semantic authorization requirement. Revocation
is terminal trusted registry state associated with the occurrence, not mutable
Grant content.

### Authorization footprint

The complete operation-family/disclosure-scope requirements and associated
operation-family/mutation-class/scope write requirements derived by the trusted
semantic/application authority for an operation and its relevant base/candidate
relationships. The requested action is authorization-check context, not a
member of that bound relation. Flattened operation-family, write-scope, and
mutation-class sets are summaries of the relation.

### Approval

An immutable Human authorization occurrence for one exact proposal occurrence,
exact ADR-0024 change/base, exact authorization context, and one authorized
executor. Mutable use/revocation state belongs to a trusted registry.

## Principal contract

1. A trusted identity/host/session boundary MUST supply the effective
   AuthorizationDomain and PrincipalId for every authorization-relevant
   request.
2. `(AuthorizationDomain, PrincipalId)` MUST identify exactly one principal
   occurrence, its authorization subject, and one immutable PrincipalKind. It
   MUST NOT be reused or reassigned to a different subject or kind.
3. The same PrincipalId MUST NOT be reclassified between Human and Delegated.
   Any such reclassification creates a new principal occurrence and MUST
   receive a new PrincipalId.
4. Deleting, disabling, transferring, recreating, or replacing an account MUST
   NOT reassign its PrincipalId. A replacement subject MUST receive a new
   PrincipalId.
5. Login names, email addresses, provider identifiers, aliases, and similar
   account attributes MUST NOT define principal equality or retarget existing
   Grants, Approval originator/executor bindings, Approval approver references,
   or provenance when reused. Those references remain attached only to the
   original principal occurrence and MUST NOT transfer to a replacement
   occurrence created for a different subject or kind.
6. PrincipalId is meaningful within one authorization domain. Every principal
   equality check MUST compare the complete `(AuthorizationDomain,
   PrincipalId)` occurrence; a client MUST NOT substitute an identifier from
   another domain, and same-spelled PrincipalIds in different domains are
   distinct occurrences.
7. A request payload, prompt, model response, document, import, or plugin result
   MUST NOT select or upgrade the effective principal or principal kind.
8. Proposer/originator, Human approver, and executor are separate recorded
   roles. A Human may occupy more than one role when policy permits; no
   mandatory four-eyes rule is introduced.
9. The Human approval required by this specification MUST be issued by a
   trusted Human principal. A Delegated principal cannot satisfy that role.
10. Disabled, missing, unauthenticated, or unresolvable principal occurrences
   fail closed; resolving a replacement subject under a reused account
   attribute does not reactivate the original occurrence.
11. A disabled principal occurrence MAY be re-enabled under the same
    PrincipalId only when the trusted boundary proves continuity of the same
    authorization subject and the same immutable PrincipalKind. Otherwise it
    MUST create a new occurrence with a new PrincipalId. Re-enable does not
    bypass independent Grant, Approval, or publication validity checks.
12. Accounts, login providers, directories, groups, organizations, and
   enterprise identity administration are outside this contract.

## Semantic capability contract

The minimum action dimensions are:

```text
Query(OperationFamily)
Propose(OperationFamily, MutationClass)
Execute(OperationFamily, MutationClass)
Approve(OperationFamily, MutationClass)
```

`OperationFamily` is an independent capability dimension derived by the
trusted Semantic API authority. Authority for one family MUST NOT authorize a
different family merely because action, mutation class, and semantic scope are
otherwise equal. Unknown or unclassified operation-family meaning fails
closed. Exact family identifiers and the complete family catalogue remain
Provisional.

Within one Semantic API compatibility context, each supported OperationFamily
identity MUST retain one immutable capability meaning. A published family
identity MUST NOT be reused, reassigned, or broadened to changed operation
meaning; assigning a formerly distinct operation to that family is a meaning
change. Changed family meaning requires a new family identity or separately
versioned compatibility occurrence. Existing Grants, Approval footprints, and
provenance remain attached only to the old meaning and MUST NOT transfer. If
the trusted boundary cannot prove that current classification retains the same
immutable meaning relied upon by authority, authorization fails closed. Exact
identifiers, catalogue representation, compatibility versioning, and migration
remain Provisional.

### Action meaning

- `Query` authorizes deterministic, non-publishing Semantic API reads for the
  covered disclosure scope.
- `Propose` authorizes non-publishing evaluation of typed Command or
  AtomicBatch meaning for the covered canonical-write scope and mutation
  classes. It may issue an immutable SemanticPatch.
- `Approve` authorizes a Human to issue or revoke one exact Approval for the
  covered canonical-write scope and mutation classes.
- `Execute` authorizes the named executor to request authoritative semantic
  publication for the covered canonical-write scope and mutation classes.

No action implies another. Query does not imply Propose. Propose does not imply
Execute. Approve does not imply Execute. Execute does not imply Approve.
Unknown actions fail closed.

ADR-0020 remains Execute meaning. This specification requires an exact
SemanticPatch for a Delegated-origin or Delegated-authority approval path; it
does not require an ordinary directly authenticated Human editing operation to
introduce a reviewable proposal when no policy requires one.

## Mutation-class contract

The closed MVP classes are:

```text
Value
Formula
Structure
Schema
Destructive
```

- `Value` covers stored non-formula typed values, including references.
- `Formula` covers formula definitions and formula-bearing transitions.
- `Structure` covers non-schema document/entity lifecycle, creation,
  duplication, rename, membership, and similar structure.
- `Schema` covers schema/field definition, type, requiredness, reference-target,
  and other schema meaning.
- `Destructive` covers removal of an existing semantic object or fact without
  a same-kind replacement, or another Stable command meaning explicitly
  classified as data-losing. It combines with another class.

Ordinary in-place replacement at one stable target is not automatically
Destructive merely because the previous value or definition changes.

Classification laws:

1. Every Stable mutation Command family MUST have a deterministic required
   class set under its Semantic API compatibility contract.
2. Classification follows typed command meaning, never prompt prose,
   provider/model metadata, confidence, rendered diff, or UI labels.
3. Classes are additive and non-hierarchical.
4. Scalar/reference update requires at least Value.
5. Formula update requires at least Formula.
6. Entity creation/rename/duplicate requires at least Structure.
7. Entity deletion requires at least Structure + Destructive.
8. Formula removal requires at least Formula + Destructive.
9. Schema/field deletion requires at least Schema + Destructive.
10. AtomicBatch requires the union of every member Command's classes.
11. Unknown, unsupported, or unclassified mutation meaning fails closed for
    Propose, Approve, and Execute.

The complete operation-to-class catalogue remains Provisional. Published
Stable mappings cannot change silently.

## Semantic scope contract

The closed MVP scope atoms are:

```text
Document(DocumentId)
Schema(SchemaId)
SchemaField(SchemaId, FieldId)
Entity(EntityId)
EntityField(EntityId, SchemaId, FieldId)
```

Every atom is interpreted within one document-local semantic context and MUST
be implicitly qualified by one trusted, non-reusable, non-reassignable
document-scope occurrence within its AuthorizationDomain. Scope equality and
containment MUST compare that complete occurrence qualifier as well as the atom
identity. ADR-0015 keeps semantic relationships document-local; neither a
matching DocumentId nor matching subordinate IDs in another imported or
migrated document establish authorization-scope equality.

Replacing or recreating the protected document MUST create a new document-
scope occurrence unless the trusted boundary proves continuity of the same
protected document occurrence. Existing Grants, Approval bindings, and
provenance remain attached only to the original occurrence and MUST NOT
transfer. If occurrence identity or continuity cannot be proven, authorization
fails closed.

The document-scope occurrence is authorization context, not a new semantic
DocumentId, project/workspace identity, or cross-document reference mechanism.
Its exact type name, identifier, registry, lifecycle, continuity-proof
mechanism, and source/wire representation remain Provisional host/security
implementation concerns.

Containment meaning:

- Document covers every semantic subject in that document.
- Schema covers its definition, fields, and entities/instances belonging to it
  in the relevant base or candidate.
- SchemaField covers the field definition and its entity-field instances.
- Entity covers the entity and its field instances, not its schema definition.
- EntityField covers one exact field instance qualified by both its EntityId
  and schema-scoped `(SchemaId, FieldId)` identity. Changing entity schema
  membership MUST NOT retarget an existing atom; the old atom stops matching
  and a new atom is required for the new membership.

A Grant MAY cover a finite union of atoms only through complete relational
bindings between its action/family/class dimensions and each atom. Scope atoms
MUST NOT be an independently crossed parallel list. Coverage is evaluated over
the relevant base and candidate. An operation moving or retargeting meaning
across containers requires coverage of both old and new sides.

Project, workspace, organization, tenant, branch, path, JSON Pointer, wildcard
string, tag, UI/storage/Git coordinate, natural-language predicate, and generic
scope expression are not supported.

## Trusted authorization-footprint derivation

Conceptually:

```text
AuthorizationFootprint
- DisclosureRequirements: (OperationFamily, DisclosureScopeAtom)
- AssociatedWriteRequirements: (OperationFamily, MutationClass, ScopeAtom)
- CanonicalWriteScope
- RequiredMutationClasses
```

`DisclosureRequirements` retains every required `(operation family,
disclosure scope)` pair. `AssociatedWriteRequirements` retains every required
`(operation family, mutation class, scope)` tuple. At a Query, Propose,
Approve, or Execute check, the requested action is combined with every
applicable tuple for coverage. Flattened operation-family sets,
`CanonicalWriteScope`, and `RequiredMutationClasses` are review/provenance
summaries of those relations, not independently unionable permission sets.
Exact representation remains Provisional.

Normative laws:

1. The trusted semantic/application authority MUST derive the footprint from
   typed operation meaning and relevant base/candidate relationships.
2. A client, model, prompt, or request-supplied footprint is untrusted and MUST
   NOT reduce the derived requirement.
3. Query authorization MUST retain each associated `(operation family,
   disclosure scope)` requirement and check Query with every pair.
4. Mutation authorization MUST retain each associated `(operation family,
   mutation class, scope)` requirement. The requested Propose, Approve, or
   Execute action MUST be checked with every tuple. Flattened operation-family,
   CanonicalWriteScope, and RequiredMutationClasses summaries are not coverage
   proof and not permission to form their Cartesian product.
5. Every retained OperationFamily identity MUST keep its immutable capability
   meaning. Catalogue reuse, reassignment, or broadening MUST NOT retarget an
   existing footprint or authority.
6. AtomicBatch uses the union of every member Command's associated tuples and
   preserves each member's operation-family association.
7. CanonicalWriteScope includes direct targets, generated IDs, created/deleted
   objects and their owning containers, explicit retargeting, and
   command-defined canonical side effects.
8. Purely derived recalculation, FormulaImpact, validation findings, and review
   projections are not canonical writes.
9. DisclosureScope includes semantic subjects revealed by Query results,
   preview, diff, dependencies, impact, diagnostics, explanations, and result
   projections.
10. If the complete requirement cannot be derived safely, authorization fails
   closed or requires broader explicit scope.

## Grant contract

Conceptually, without fixing source or wire fields:

```text
Grant
- GrantId
- AuthorizationDomain
- IssuerPrincipal
- SubjectPrincipal
- CoveredRequirements:
  - (Query, OperationFamily, DisclosureScopeAtom)
  - (Propose | Approve | Execute, OperationFamily, MutationClass, ScopeAtom)
- Validity
```

Normative laws:

1. `(AuthorizationDomain, GrantId)` MUST identify exactly one non-reusable
   issuance occurrence. Issuer, subject, complete CoveredRequirements bindings,
   and validity are immutable; changed content creates another occurrence with
   a new GrantId. Exact field/variant representation remains Provisional; the
   relational association does not.
2. Revocation state belongs to the trusted Grant registry. Revocation is
   terminal for that occurrence; restored or equivalent authority requires a
   new Grant occurrence and MUST NOT reactivate or reuse the old GrantId.
3. Grants may be issued only through a trusted host authorization authority,
   which may act on an explicitly authorized Human provisioning action or
   trusted host policy. Under the ADR-0034 reusable team-policy profile, trusted
   host policy MUST NOT independently issue a Grant: every issuance requires an
   explicitly authorized Human provisioning action. Human principal class alone
   grants no issuance power.
4. A Delegated principal MUST NOT self-grant, expand, or transitively delegate
   authority.
5. Authorization is allow-only and default-deny.
6. Each Query requirement MUST be covered as one complete `(Query, operation
   family, disclosure scope)` tuple by one same live Grant. For a requested
   mutation action, each derived `(action, operation family, mutation class,
   scope)` tuple MUST be covered by one complete binding inside one same live
   Grant. Multiple bindings in one Grant and different Grants MAY cover
   different associated requirements, but neither case permits independently
   unioning actions, operation families, classes, and scopes into crossed
   authority absent from a complete binding.
7. A Grant covers only its fixed subject in its AuthorizationDomain. A
   same-spelled GrantId from another domain or a Grant for another subject
   grants nothing to the effective principal.
8. Every OperationFamily referenced by a Grant retains its immutable capability
   meaning at issuance. Reusing or changing a catalogue identifier MUST NOT
   cause an old Grant to cover new or changed operation meaning.
9. Grant validity/revocation and subject state are checked whenever that Grant
   occurrence is relied upon. Immediately before Execute, authorizing Approve
   Grant references and sufficient current Execute Grants are rechecked.
10. Missing, expired, revoked, disabled, unsupported, or unresolvable authority
   grants nothing.
11. Approval cannot create, extend, restore, or replace Grant authority.
12. ADR-0007's current-MVP allowed read, analysis, explanation, and Propose
    behavior MUST be preserved through explicit trusted-host provisioning of
    sufficient Query and Propose Grants for supported flows. Those product
    defaults are not ambient AI authority or exceptions to default deny.

Exact Grant DTOs, identifiers, storage, administration, expiry/clock encoding,
and bootstrap remain Provisional.

## Reusable team policy and administration

ADR-0034 permits a trusted host to administer reusable policy only as a
selector or constraint over this specification's existing action,
OperationFamily, MutationClass, and document-local stable-ID scope
requirements.

Normative laws:

1. Reusable policy may select which already-required profile applies and may
   deny or add stricter conditions. It MUST NOT remove a tuple from the trusted
   `AuthorizationFootprint`, weaken complete Grant coverage, mint authority by
   itself, or replace applicable live Grants, exact Approval, trusted footprint
   derivation, effective-policy, or publication-boundary checks.
2. Policy MUST NOT create ambient session trust, provider/model privilege,
   transferable authority, delegated self-escalation, or another semantic scope
   model.
3. Team, project, workspace, organization, directory, group, path, branch, Git,
   storage, provider, model, login, and display-name facts MAY help the trusted
   host select policy. They MUST NOT become semantic identity or scope merely
   by naming or grouping a subject.
4. Policy and Grant administration require an explicitly authorized Human
   action at the trusted host boundary. Human PrincipalKind alone grants no
   administration power. A Delegated principal cannot self-grant, expand its
   authority, change effective policy, or transitively delegate
   administration. Trusted host policy MUST NOT independently issue a Grant
   under this team-policy profile.
5. Policy meaning and selection obey this specification's immutable-version
   and uninterrupted-selection laws. A transition away and back MUST NOT revive
   an older Approval.
6. Host policy MAY require a fresh explicit Human review gate for additional
   Human-originated schema, destructive, publication, permission, or
   administration actions. For semantic publication that gate composes with
   exact Approval; it MUST NOT redefine Approval as authority for non-semantic
   administration or waive Approval required for Delegated-origin or
   Delegated-authority semantic publication.
7. Separation of duties, quorum, multi-party approval, and approval chains are
   possible future versioned host-policy capabilities, not universal semantic-
   core requirements.
8. Additional administration, policy, review, coordination, and external-effect
   audit is evidence rather than mutation input, Approval, authorization,
   semantic publication, revision, retained-transition, or semantic-state
   authority. Retention, redaction, compaction, or loss MUST disclose gaps
   truthfully, MUST NOT manufacture any such fact, and MUST NOT replace the
   independently required minimum provenance below.

Exact policy/role catalogues, organization and tenancy models, IAM/SSO/SCIM,
administration DTOs/storage/UI, quorum workflows, audit profiles, and runtime
enforcement changes require separately Ready work.

## Disclosure and review contract

1. Propose authority does not imply Query authority.
2. Preview, diff, dependencies, impact, diagnostics, and explanations MUST NOT
   disclose subjects outside sufficient Query coverage; the trusted boundary
   denies or safely reduces the projection.
3. Approve authority alone MUST NOT disclose proposal content. The trusted
   boundary MAY verify exact proposal/Approval binding internally, but Human
   inspection requires sufficient Query coverage or a separately authorized,
   disclosure-safe approval projection limited to the exact evidence needed
   for that review. Without either disclosure authority, the content is not
   revealed and Approval MUST NOT complete.
4. Base values, candidate projections, diffs, dependencies, impact, and
   diagnostics shown during review still require Query coverage or a safely
   reduced approval projection.
5. Execute outcomes and denials MUST NOT disclose unauthorized semantic facts.
6. Exact redaction/projection DTOs and diagnostics belong to #29/#30; their
   replaceability does not weaken these disclosure laws.

## Approval policy for Delegated origin or authority

Exact Human Approval is required when either condition holds:

```text
proposal originator is Delegated
OR Execute uses Delegated authority
```

Query and Propose require Grants but no Approval.

For one proposal:

1. One Human approver must have live Approve authority covering every
   associated operation-family/mutation-class/scope write requirement.
2. Before Approval issuance, the trusted boundary MUST prove that Human review
   received the required proposal evidence through sufficient Query coverage or
   a separately authorized disclosure-safe approval projection under the
   disclosure contract. Approve authority and internal exact-binding
   verification are not substitutes.
3. Approval binds the named executor exactly. The trusted boundary checks that
   executor's live Execute authority immediately before publication, not as an
   issuance-time prerequisite.
4. Approval covers the exact whole Command or AtomicBatch.
5. Partial-batch approval and combining partial approvers are forbidden.
6. Quorum, approval chains, standing/reusable policies, and autonomous
   approval are not part of the MVP.
7. Approval cannot override stale base, semantic inapplicability, validation,
   or the authoritative gate.
8. A Human approver may also be the Human executor; no mandatory four-eyes rule
   is introduced.

## Approval binding contract

The Accepted logical binding is:

```text
ApprovalBinding(A) =
    AuthorizationDomain
  + ProposalId
  + ADR-0024 ExactChangeBinding(P)
  + OriginatorPrincipalId
  + ExecutorPrincipalId
  + complete AssociatedWriteRequirements
  + AuthorizationPolicyVersion
```

Approval additionally records:

```text
ApprovalId
HumanApproverPrincipalId
IssuedAt
finite ExpiresAt
Approve Grant references used at issuance
```

Normative laws:

1. ApprovalId identifies one occurrence and MUST NOT be reused.
2. Immutable Approval content MUST NOT change after issuance.
3. Approval binds one ProposalId. An identical ExactChangeBinding under another
   proposal occurrence requires another Approval.
4. The trusted boundary MUST structurally verify the retained immutable
   proposal and the complete ExactChangeBinding defined by ADR-0024.
5. Approval binds exact originator, executor, complete associated
   operation-family/mutation-class/scope write requirements, and authorization-
   policy version. Flattened operation-family, CanonicalWriteScope, and
   RequiredMutationClasses summaries MAY be retained for review or provenance
   but MUST NOT replace the bound relation. The Approval record separately
   identifies the trusted Human approver.
6. Disclosure scope is authorized independently and is not ApprovalBinding.
   Presentation or diagnostic projection changes do not redefine the approved
   semantic publication.
7. Rendered diff/prose, prompts, confidence, model/provider identity, UI
   coordinates, storage bytes/paths, and Git objects MUST NOT substitute for
   the binding.
8. A client-supplied Approval is untrusted. The authoritative boundary MUST
   verify it against trusted Approval and lifecycle state.
9. Approval MUST NOT become a transferable bearer credential.
10. Every OperationFamily in ApprovalBinding retains its immutable capability
    meaning. Catalogue reuse, reassignment, or broadening MUST NOT retarget an
    existing Approval to changed operation meaning.

The trusted authorization domain determines the effective authorization-policy
version governing each execution. Approval issuance MUST bind the version that
is effective at issuance. Approval-gated Execute MUST require the bound version
to equal the effective version governing execution, and that equality MUST
still hold at the publication boundary. The trusted boundary MUST also prove
uninterrupted continuity of that effective-policy selection from Approval
issuance through publication. Any intervening effective-policy transition
permanently makes the Approval unusable for execution, even if the bound
version later becomes effective again. Rollback does not revive Approval; the
proposal requires a new Approval issued under the newly effective selection.
Within one AuthorizationDomain, each authorization-policy version MUST identify
one immutable policy meaning and MUST NOT be reused or reassigned to changed
policy content. Changed policy meaning requires a new version and counts as an
effective-policy transition. An attempted in-place content change under the
same version, or inability to prove that version's immutable meaning, MUST fail
closed and MUST NOT preserve or revive Approval authority.
Direct Human Execute uses the effective current policy without fabricating an
Approval or historical policy binding. Exact version representation, policy
selection mechanism, migration, support-window behavior, and the epoch,
generation, history, or other representation used to prove uninterrupted
selection continuity remain Provisional. Policy bytes, canonicalization,
digest, registry, storage, and the mechanism used to prove immutable version
meaning are also Provisional.

### Authorizing Grant references

Approve Grant references used at issuance are immutable Approval evidence. A
reference resolves one exact non-reusable `(AuthorizationDomain, GrantId)`
occurrence and its fixed subject/content.

Immediately before Execute, the trusted boundary rederives the exact
authorization requirement and requires sufficient live Approve and Execute
Grants. Therefore:

- loss of effective Approve or Execute authority denies;
- each authorizing Approve Grant reference needed for issuance must remain
  valid and covering;
- an equivalent newly issued Approve Grant does not revive Approval after a
  referenced authorizing Grant expires or is revoked;
- the Execute Grant references used at publication are retained as provenance;
  and
- explicit Approval revocation permanently cancels the occurrence even if
  Grant authority later exists.

## Exact-change integrity boundary

Trusted structural equality with one retained immutable proposal record is
sufficient for this MVP. ProposalId alone is not content-integrity proof.

This specification does not select:

- canonical proposal or Approval bytes;
- a digest/hash algorithm or transcript;
- a commitment profile identifier;
- a signature, MAC, PKI, or key lifecycle;
- JSON/Serde, IPC, WASM, network, or SDK DTOs; or
- a portable/offline Approval token.

An Approval that crosses an untrusted boundary requires a separately Accepted
integrity-protected profile. An implementation MAY use an internal digest as a
Provisional optimization, but conformance rests on the logical structural
binding and trusted registry, not on any particular bytes or algorithm.

## Expiry, revocation, replay, retry, and stale behavior

The logical lifecycle is:

```text
Active -> Consumed | Revoked | Expired
```

### Expiry

- Every Approval MUST have finite expiry.
- Permanent Approval is invalid.
- Exact duration, maximum duration, time encoding, and trusted clock are
  Provisional host/security-profile choices.
- This specification recommends no concrete TTL.
- Unavailable or untrusted time fails closed.

### Revocation

- Active Approval MUST be revocable by its approver, a Grant issuer whose
  authority supported issuance, or the trusted authorization authority.
- Revocation is terminal and does not undo an already published transition.
- Missing revocation/use state fails closed.
- An ephemeral/session-bound Approval becomes unusable when its verifier state
  no longer exists.

### At-most-once successful publication

- Successful semantic publication and transition to Consumed MUST be atomic.
- One Approval can authorize at most one successful semantic publication.
- Failure before semantic publication MUST NOT consume Approval.
- A retry while Approval remains Active MUST repeat every current-base,
  identity, structural-binding, associated-write-requirement, principal, Grant,
  expiry, revocation, effective-policy-version, uninterrupted-policy-selection-
  continuity, immutable-policy-meaning, immutable-operation-family-meaning,
  semantic-precondition, validation, and gate check.
- A consumed ApprovalId MUST fail replay without publication.
- Concurrent attempts MUST NOT both publish successfully.
- Approval-gated Execute MUST satisfy the common Execute publication condition
  below and additionally condition semantic publication and Approval
  consumption on the bound originator and approver occurrences and their
  immutable PrincipalKinds still being proven, authorizing Approve Grant
  references, Approval state, and exact proposal/Approval/base binding still
  being valid.
- Revocation, expiry, principal disablement, Approval consumption, effective-
  policy change, any effective-policy transition since Approval issuance, loss
  of required occurrence or immutable-kind proof, attempted same-ID kind
  reclassification, or proposal-base invalidation racing with Approval-gated
  Execute MUST prevent publication. Returning to the bound policy version MUST
  NOT revive the Approval.
- If the trusted boundary cannot prove the complete common and Approval-specific
  conjunction at the publication boundary, it MUST fail closed and publish
  nothing.
- Issue #29 implements current exclusive in-process Approval reservation and
  consume-with-successful-publication coordination over a host-supplied
  compare-and-publish seam. The host invokes a fresh trusted-time lifecycle
  authorization callback inside the same exclusive publication guard
  immediately before returning a semantic no-publication result or installing
  the candidate, so principal, Approval, Grant, policy, expiry, and Query-result
  disclosure are rechecked at the actual boundary decision. On success, the
  host captures the exact installed document occurrence, immutable document,
  and resulting revision before releasing that guard; lifecycle verification
  uses that returned snapshot rather than rereading a mutable head that a later
  writer may already have advanced. A host omission safely reduces a
  Stale/Conflict result to authorization denial. A genuine post-install
  verification failure remains in trusted history/receipt state but is returned
  only when that fresh boundary Query decision permits the detail; otherwise
  the executor receives authorization denial. Issue #93 supplies the current
  in-process revision and guarded state installation; broader cross-host
  concurrency remains Deferred. ADR-0032 fixes the transition/receipt/event
  taxonomy, ADR-0033 fixes the snapshot-first logical history, checkpoint,
  replay, and retention boundaries, and ADR-0034 fixes cross-effect recovery
  without selecting a transaction coordinator. Concrete persistence and
  operational mechanics require separately Ready work.
- The current direct-Human path resolves the proposal originator's retained
  immutable PrincipalKind without making originator activity a common
  publication condition; the executor must remain an active Human with live
  Execute authority. Approval-gated execution continues to require its bound
  originator occurrence to remain active through publication.
- A host-proved no-publication conflict leaves Approval Active and records the
  current nonterminal `RetryableConflict` lifecycle evidence so a retry repeats
  every live authorization and semantic check. Terminal `Conflict` remains
  reserved for integrity or post-publication verification failures.
- If a failure leaves the trusted boundary unable to prove whether publication
  occurred, it MUST fail closed and MUST NOT permit retry until authoritative
  state is reconciled.

### Stale behavior

Stale behavior is exactly ADR-0024. A base mismatch is detected before
candidate construction against the changed base, publishes nothing, performs
no implicit rebase/merge/retarget/replay, and leaves the immutable proposal
unchanged. A stale or re-proposed patch requires another Approval. Later
semantic content equivalence does not revive the old base occurrence.

## Authorization algorithms

The steps below specify required logical checks, not a Rust API, DTO, database
transaction, or transport sequence.

### Authorize Query

```text
allow iff:
  authenticated Principal is active
  AND trusted authority derives complete operation-family/disclosure-scope
      requirements
  AND live Query Grants cover every complete requirement
```

### Authorize Propose

```text
allow iff:
  authenticated Principal is active
  AND trusted authorization domain selects an effective immutable
      authorization-policy version
  AND trusted authority derives associated operation-family + write-scope +
      mutation requirements under that policy
  AND live Propose Grants cover the complete requirement
  AND if documents with retained Excel sources do not support the request,
      live Query Grants cover the whole document for each of its families
  AND command/base are admissible under the Semantic API
```

The Query condition is a narrow exception to blind Propose. It applies whether
or not the document has such sources, so that a refusal cannot reveal them.
[ADR-0051](../decisions/ADR-0051-retained-excel-source-evidence.md#disclosure-boundary)
defines which requests it covers, under the Owner decision on
[#1438](https://github.com/nurockplayer/tachiko-work/issues/1438#issuecomment-8168033665).

On success, the trusted boundary records that selected effective policy version
with the proposal provenance together with the Propose Grant references and
AuthorizationFootprint. A client-supplied version is not authority. Unavailable
or unprovable effective policy meaning fails closed. The recorded version
identifies how Propose was authorized; it is not Approval, does not pin later
execution policy, and does not replace the independently selected effective
policy bound if Approval is later issued. Returned evidence is separately
filtered by the disclosure contract. Propose publishes nothing and does not
imply later Execute authority.

Issue #29's provisional registry assigns a non-reusable ProposalId only after
the base is current, the complete Command/AtomicBatch can be planned, and
Propose authority is proved over the derived write requirements. Stale or
unplannable pre-issuance attempts retain no ProposalRecord and reserve no ID;
an authorized proposal that later fails the authoritative validation gate keeps
its terminal failure record.

### Issue Approval

```text
allow iff:
  immutable proposal identity/content are structurally consistent
  AND proposal base is current
  AND trusted authority rederives associated operation-family + write-scope +
      mutation requirements
  AND approver is an authenticated Human occurrence whose immutable kind is
      proven
  AND live Approve Grants cover the complete requirement
  AND Human review received the required proposal evidence through sufficient
      Query coverage or a separately authorized disclosure-safe approval
      projection
  AND named executor occurrence is active and its immutable kind is proven
  AND trusted authorization domain selects the effective policy version
  AND finite expiry + that effective policy version are recorded
```

The trusted record captures ApprovalBinding and the authorizing Approve Grant
references used at issuance.

### Common Execute publication rule

Every Execute path, including directly authenticated Human Execute without a
SemanticPatch or Approval, MUST satisfy this common publication-boundary law:

```text
1. Authenticate an active effective executor as one complete
   `(AuthorizationDomain, PrincipalId)` occurrence and resolve that occurrence's
   immutable PrincipalKind. A direct Execute path without Approval requires
   Human.
2. Determine the effective authorization policy selected by the trusted
   authorization domain and rederive every associated operation-family/
   mutation-class/scope requirement from trusted typed meaning and relevant
   semantic relationships under that policy. Require every relied-upon
   OperationFamily identity to retain its immutable capability meaning.
3. Require sufficient live Execute Grants to cover every complete relational
   requirement.
4. Evaluate the candidate and authoritative gate against a known semantic
   context.
5. At the publication boundary, publish only while the same complete executor
   occurrence, including AuthorizationDomain, is still active and
   authenticated, its immutable PrincipalKind remains proven and matches the
   selected authorization path, sufficient live relational Execute Grant
   coverage from that domain still exists, the authorization-policy selection
   used for evaluation has remained continuously effective without an
   intervening transition, its version still identifies the same immutable
   policy meaning, the evaluated semantic context is still
   current (or an equivalent revision-safe condition holds), the authoritative
   gate result is still valid, and no unauthorized host/external effect is
   performed.
```

Execute-Grant revocation or expiry, executor disablement, effective-policy
change, relevant semantic state advance, gate invalidation, attempted same-ID
kind reclassification, loss of immutable-kind proof, or inability to prove the
complete conjunction MUST prevent publication. Direct Human Execute uses the
effective current policy without an Approval or historical policy binding.
Approval-gated Execute adds its proposal/Approval conditions to this common
law; it does not replace or weaken it. Issue #29 supplies current in-process
reservation/retry orchestration, and #93 supplies exclusive resident revision
comparison and state installation. Broader locking/transaction mechanics remain
Deferred.

### Authorize approval-gated Execute

```text
1. Load the trusted immutable proposal and Approval internally by opaque ID.
   Before re-evaluation, authorization, execution, or candidate construction
   against a changed base, compare the current semantic revision with the
   proposal base under ADR-0024. Retain the result without disclosing it. The
   trusted boundary MAY also detect Semantic API version support internally and
   retain that result without disclosing it.
2. Authenticate the caller as a complete `(AuthorizationDomain, PrincipalId)`
   occurrence and require exact equality with the Approval-bound executor
   occurrence, including the ApprovalBinding AuthorizationDomain. An
   unauthenticated, cross-domain, or otherwise unbound caller receives only a
   disclosure-safe authorization denial, regardless of either retained result.
3. Verify trusted immutable proposal identity/content, complete ADR-0024
   ExactChangeBinding, retained relational AuthorizationFootprint, and exact
   ApprovalBinding equality, including authorization domain, ProposalId,
   originator, executor, complete associated operation-family/mutation-class/
   scope requirements, and policy version. A missing, unrelated, mismatched,
   or unverifiable proposal receives the same disclosure-safe binding denial,
   regardless of either retained result.
4. Only after complete binding is proven, expose an unsupported Semantic API
   version. If the unsupported version prevents complete binding verification,
   step 3 returns binding denial instead. Determine the effective
   authorization-policy version selected by the trusted authorization domain
   and require the Approval-bound version to equal it; historical readability
   or support is insufficient. Require proof that no effective-policy
   transition has occurred since Approval issuance; a transition away and back
   to the bound version permanently makes this Approval unusable. Require the
   bound version still to identify its one immutable policy meaning; changed or
   unprovable meaning fails closed rather than preserving Approval authority.
5. Only after steps 2-4, expose the retained Stale outcome when the base did not
   match, before any candidate construction against the changed base. Stale
   details require sufficient Query authority.
6. For a current base, rederive associated operation-family,
   canonical-write-scope, and mutation-class requirements from typed meaning
   and require relational equality with the bound trusted footprint, including
   immutable meaning for every bound OperationFamily identity.
7. Recheck the complete AuthorizationDomain/PrincipalId originator, approver,
   and executor occurrences and their immutable PrincipalKinds, authorizing
   Approve Grant references, sufficient current live Execute Grants from the
   bound domain, Approval expiry, revocation, and use state.
8. Re-run authoritative semantic preconditions, validation/calculation, and
   operation gate.
9. At the publication boundary, satisfy the common Execute publication rule.
   Additionally require the Approval-bound authorization-policy version still
   to equal the effective policy governing execution and uninterrupted
   continuity of that effective-policy selection since Approval issuance, and
   require the bound version still to identify its same immutable policy
   meaning. Condition semantic publication and Approval consumption on the
   authenticated executor still equaling the complete Approval-bound executor
   occurrence, the bound originator and approver occurrences and their
   immutable PrincipalKinds
   still being proven, authorizing Approve Grant references, Approval state,
   and exact proposal/Approval/base binding still being valid. If any common
   or Approval-specific condition raced or cannot be proven valid, publish
   nothing.
10. When the complete condition holds, atomically publish all semantic state and
   mark Approval Consumed.
11. Return a disclosure-safe outcome, resulting revision on success, and
    minimum provenance.
```

The ADR-0024 comparison and version-support detection in step 1 are internal
checks, not authorization to disclose proposal state. After the executor and
complete ApprovalBinding checks, an unsupported version may be exposed and
`Stale` identifies only the bound proposal's status. Neither outcome may reveal
the current revision or other semantic facts without sufficient Query
authority. The #30 in-process AI adapter now collapses lifecycle outcomes into
disclosure-safe families, including proposal-identity collisions and unavailable
trusted context. Exact cross-transport failure precedence and broader side-
channel hardening remain later transport/security-profile work. An earlier
preview, rendered diff, client gate result, or model claim is not authority for
step 8 or publication under step 9.

## Minimum provenance contract

Provenance is machine-readable evidence outside canonical semantic Document
state.

### Proposal provenance

At minimum:

```text
AuthorizationDomain
ProposalId + ExactChangeBinding reference
OriginatorPrincipalId
Propose Grant references
AuthorizationFootprint
trusted effective AuthorizationPolicyVersion selected at proposal issuance
```

The proposal provenance version records issuance-time authorization only. It is
not a client choice, Approval binding, or historical execution-policy choice.

When available, retain structured agent/provider/model/tool/orchestrator
identity/version and correlation facts as opaque provenance. They never grant
privilege. Full prompts/conversations are not required.

### Approval provenance

At minimum:

```text
ApprovalId + ApprovalBinding
HumanApproverPrincipalId
Approve Grant references used at issuance
IssuedAt + ExpiresAt
revocation/use evidence
```

### Successful approval-gated execution provenance

At minimum:

```text
ProposalId + exact-binding reference
Originator, Approver, and Executor PrincipalIds
ApprovalId
Approve/Execute Grant references used at execution
issuance Grant references or durable reference to Approval
CanonicalWriteScope + RequiredMutationClasses
AuthorizationPolicyVersion
base semantic revision + resulting semantic revision
authoritative gate/report reference
Approval terminal state Consumed
agent/provider/model/tool facts at execution when known
```

### Direct Human execution provenance

A directly authenticated Human Execute that legitimately requires no proposal
or Approval MUST NOT fabricate:

- ProposalId or ExactChangeBinding;
- originator or approver roles that do not exist;
- ApprovalId or Approve Grant references; or
- Approval terminal state Consumed.

Such a receipt MAY retain executor identity, effective Execute Grant
references, the trusted AuthorizationFootprint and policy version, relevant
input and resulting revisions, and gate/result evidence. This permission does
not require a receipt or freeze its shape. Issue #29 now supplies a provisional
in-memory receipt; ADR-0032 fixes the public receipt/event distinction and
retained-transition taxonomy without defining concrete receipt DTOs.
[ADR-0033](../decisions/ADR-0033-snapshot-first-semantic-history-and-checkpoints.md)
fixes logical history profiles and retention boundaries; durable receipt/history
storage and concrete operations require separately Ready implementation work.

Additional Approval-gated provenance laws:

1. The immutable proposal or a durable lossless reference MUST survive; a
   digest alone would not explain what was approved.
2. Provider/model change does not alter authority when trusted principals and
   ApprovalBinding are unchanged, but changed execution facts are recorded when
   known.
3. Full prompts, hidden reasoning, credentials, secrets, and complete chat
   transcripts are not minimum provenance.
4. Provenance MUST NOT be written into `.roproj` merely to make it durable.
5. Event sourcing, a universal operation log, CRDT, or tamper-evident audit
   ledger is not required.
6. Issue #29's in-memory receipt is implementation evidence only. ADR-0032
   fixes the receipt/event distinction without defining a public DTO; durable
   storage, retention, redaction, and history UI remain Deferred to separately
   Ready implementation and later adapter work under ADR-0033.

## Semantic and external-effect separation

Semantic Grants and Approvals authorize only the Semantic API domain. They do
not authorize:

- filesystem or browser persistence access;
- `.roproj` or `.ro` materialization;
- network access;
- process or shell execution;
- Git commit, push, merge, or repository administration;
- plugin/connector invocation;
- deployment/publication;
- credentials/secrets access; or
- another host effect.

A host may materialize or externally publish an already-authorized semantic
result only under separate authority. External-effect capability vocabulary is
Deferred and is not invented by this specification.

A denied request MAY produce separately authorized security/audit evidence.
That recording is not semantic publication, does not consume Approval, and does
not authorize any requested host effect; #30 returns a stable host-effect denial
at the current AI boundary, while concrete durable denial logging remains later
audit-policy work.

## Failure meanings

A conforming client can distinguish, where applicable:

- principal unavailable/disabled or immutable kind unproven;
- capability missing;
- disclosure or write scope denied;
- mutation class denied/unknown;
- approval required/missing;
- approver not trusted Human;
- proposal occurrence or exact binding mismatch;
- authorization-domain, originator, approver, or executor mismatch;
- authorization-policy version unsupported or not the effective version;
- uninterrupted effective-policy-selection continuity unproven or lost;
- immutable authorization-policy-version meaning changed or unproven;
- immutable operation-family meaning changed or unproven;
- approval expired, revoked, consumed, or state unavailable;
- live Approve or Execute authority lost;
- stale proposal under ADR-0024;
- semantic admission/precondition/gate failure; and
- external effect denied.

Authorization outcomes remain separate from semantic `ValidationReport`,
representation failure, and host failure. Stable machine meaning is required.
#30 implements provisional Rust error families and stable in-process symbolic
codes; public DTOs, complete catalogues, transport tags, and messages remain
Provisional. A denial MUST NOT disclose semantic content outside authorized
disclosure scope.

## Required conformance scenarios

1. Query-only principal cannot Propose, Approve, or Execute.
2. Propose-only principal can issue an inert covered proposal but cannot
   Execute. Requests under the retained-source Query condition are refused.
3. Preview evidence outside Query scope is denied or safely reduced.
4. Fine-grained scope does not match a same-spelled subordinate ID in another
   DocumentId.
5. Moving/retargeting across containers requires old- and new-side coverage.
6. Covered ordinary Value proposal with exact Human Approval publishes once.
7. Value-only authority denies Formula mutation.
8. Non-destructive authority denies entity/schema/formula removal.
9. Changed target/value/formula/generated ID/base/body/order/contract requires
   another proposal and Approval under ADR-0024.
10. Identical ExactChangeBinding under another ProposalId cannot reuse Approval.
11. Any intervening semantic publication makes proposal/Approval stale.
12. Expired or explicitly revoked Approval denies without publication.
13. Expiry/revocation of an authorizing Approve Grant or loss of sufficient
    live Execute authority denies; an equivalent new Approve Grant does not
    revive Approval, while a different live Execute Grant set may satisfy the
    fresh executor-authority recheck and is retained as execution provenance.
14. A failed authoritative semantic gate publishes nothing and leaves Approval
    Active when no publication occurred.
15. A retry repeats every live authorization and semantic check.
16. Concurrent attempts cannot both publish; consumed Approval denies replay.
17. An uncertain publication outcome fails closed until reconciled.
18. Provider/model change with unchanged principals/binding affects provenance,
    not privilege.
19. Delegated self-approval denies.
20. Semantic authorization cannot grant filesystem/network/process/Git/plugin/
    deployment/persistence effects.
21. Mixed AtomicBatch requires the union of associated write requirements, one
    whole-batch Approval, and all-or-nothing publication.
22. Cross-pairing Formula authority for one field with Value authority for
    another cannot authorize either class on the other field, and exact
    Approval cannot flatten those pairs into independent scope/class sets.
23. A revoked Grant occurrence cannot be reactivated or have its GrantId
    reused; a newly issued equivalent Grant does not revive an Approval that
    references the revoked occurrence.
24. A same-spelled GrantId from another authorization domain, or a Grant for
    another subject, provides no coverage.
25. Delegated origin with a Human executor still requires Human Approval.
26. Human origin with a Delegated executor still requires Human Approval.
27. Substituting either the bound originator or bound executor denies.
28. Deleting, transferring, recreating, or replacing an account never
    reassigns its PrincipalId; a replacement subject receives a new PrincipalId
    and cannot inherit the original occurrence's Grants, Approval
    originator/executor bindings, or provenance through a reused login, email,
    provider identifier, or alias.
29. Revoking a required authorizing Approve Grant or relied-upon Execute Grant
    after the ordinary gate check but before publication prevents publication
    and Approval consumption.
30. Disabling any required principal after the ordinary gate check but before
    publication prevents publication and Approval consumption.
31. Concurrent Approval revocation, expiry, or consumption prevents another
    publication.
32. Any base revision change before publication prevents candidate installation
    and leaves the proposal stale.
33. An unauthenticated or wrong executor cannot distinguish current, stale,
    missing, or mismatched proposal state and receives only a disclosure-safe
    authorization denial.
34. A bound executor with a mismatched ProposalId or ApprovalBinding cannot
    probe another proposal through Stale; binding mismatch denies before stale
    disclosure.
35. Revoking or expiring relied-upon Execute authority after ordinary
    authorization/gating but before direct Human publication publishes nothing.
36. Disabling the directly authenticated Human executor before publication
    publishes nothing.
37. Relevant semantic state advance before direct Human publication prevents
    installation of a candidate evaluated against obsolete state.
38. Successful direct Human Execute does not manufacture proposal, originator,
    approver, Approval, Approve Grant, or Consumed provenance.
39. Successful Approval-gated Execute retains the complete proposal/Approval
    provenance above and consumes Approval atomically with publication.
40. Query authority for operation family A over one disclosure scope does not
    authorize Query family B over that same scope.
41. Execute authority for operation family A over one mutation class and scope
    does not authorize Execute family B over that same class and scope.
42. AtomicBatch retains each member's operation-family/mutation-class/scope
    associations; flattened family, class, or scope unions cannot synthesize a
    covered member tuple.
43. An Approval bound to policy V1 denies and requires a new Approval when V2
    is the effective execution policy, even if V1 remains readable or
    historically supported.
44. A change in the effective authorization policy between authorization/gate
    evaluation and publication prevents publication on every Execute path and,
    for Approval-gated Execute, also prevents Approval consumption.
45. Direct Human Execute uses the effective current policy without fabricating
    an Approval or historical policy binding.
46. A bound executor supplying a missing, unrelated, mismatched, or
    unverifiable proposal receives the same disclosure-safe binding denial
    regardless of internally detected Semantic API version support; only a
    completely verified proposal/Approval binding may expose an unsupported
    version.
47. After direct Human Execute authorization and gating, attempting to
    reclassify that same PrincipalId as Delegated before publication cannot
    satisfy the immutable-kind proof and publishes nothing; a Delegated
    replacement receives a new PrincipalId and requires the applicable
    Approval path.
48. A Delegated originator or executor cannot be reclassified under the same
    PrincipalId as Human to bypass Approval; a Human replacement is a new
    occurrence and does not retarget the proposal or Approval.
49. A replacement occurrence created for a changed PrincipalKind receives a
    new PrincipalId and inherits no Grant, Approval originator/executor binding,
    Approval approver reference, or provenance from the old occurrence.
50. A disabled occurrence may be validly re-enabled under the same PrincipalId
    only when the trusted boundary proves continuity of the same authorization
    subject and unchanged PrincipalKind; all independent live Grant, Approval,
    and publication checks still apply.
51. An authenticated caller in one AuthorizationDomain cannot satisfy an
    Approval-bound executor occurrence in another domain even when both domains
    contain the same-spelled PrincipalId. The complete occurrence equality must
    remain valid through publication, and Grants from one domain provide no
    authority in the other.
52. An Approval issued while policy V1 is effective becomes permanently
    unusable after V1 -> V2. A later V2 -> V1 rollback does not revive it; a new
    Approval issued after the rollback may authorize publication only if that
    effective-policy selection then remains uninterrupted through publication.
53. Changing policy meaning while retaining the V1 identifier cannot preserve
    V1 Approval authority. The changed meaning requires a new version and
    effective-policy transition; attempted same-version mutation or unprovable
    immutable meaning fails closed without publication.
54. A Grant and Approval footprint issued for operation family A cannot
    authorize a formerly distinct or changed operation later assigned to the
    same identifier. Changed family meaning requires a new identity or
    separately versioned compatibility occurrence; old authority does not
    transfer, and unprovable family meaning fails closed.
55. Proposal issuance selects the effective immutable authorization-policy
    version from the trusted AuthorizationDomain, evaluates Propose authority
    under it, and records it as proposal provenance. A client-supplied or
    unprovable version fails closed; the recorded version does not become
    Approval or execution authority.
56. A single Grant containing `Execute(Value)` for entity A and
    `Execute(Formula)` for entity B does not authorize Formula on A or Value on
    B. Each action/family/class/scope association remains one complete covered-
    requirement binding.
57. Approve authority alone reveals no changed typed value, reference, or other
    proposal content. Human review requires sufficient Query coverage or a
    separately authorized disclosure-safe approval projection; exact binding
    verification may remain internal.
58. A Grant covering `EntityField(E, SchemaA, F)` does not cover
    `EntityField(E, SchemaB, F)` after E changes schema membership, even when
    the two schema-scoped FieldIds have the same spelling. The membership change
    requires old/new-side authority, and later access under SchemaB requires a
    new covering Grant binding.
59. A Human with complete Approve authority but neither sufficient Query
    coverage nor a separately authorized disclosure-safe approval projection
    cannot inspect the proposal and cannot issue Approval. Internal exact-
    binding verification does not satisfy the Human review requirement.
60. Two unrelated legacy documents whose migration yields the same DocumentId
    and subordinate IDs retain distinct document-scope occurrences. A Grant,
    Approval binding, or provenance record for the first cannot match or
    transfer to the second; unprovable occurrence continuity fails closed.

## Stability classification

| Concept | State |
| --- | --- |
| Non-reusable, non-reassignable Principal occurrences within one trusted authorization domain | Accepted |
| Immutable PrincipalKind per occurrence; a Human/Delegated reclassification requires a new occurrence | Accepted |
| Human versus Delegated distinction for MVP policy | Accepted |
| Principal/domain encoding and authentication mechanism | Provisional host concern |
| Query, Propose, Approve, Execute non-implication | Accepted |
| Operation-family identity as an independent checked capability dimension | Accepted under ADR-0020/ADR-0026 |
| Immutable capability meaning for each supported operation-family identity within one Semantic API compatibility context; changed meaning receives a new identity or separately versioned compatibility occurrence and old authority does not transfer | Accepted under ADR-0020/ADR-0026 |
| Exact operation-family identifiers, catalogue representation, compatibility-occurrence/versioning mechanism, and migration | Provisional |
| Capability identifier strings and public representation | Provisional |
| Value, Formula, Structure, Schema, Destructive meanings | Accepted MVP contract |
| Complete Stable command-family mapping | Provisional; published mappings cannot change silently |
| Closed document-local stable-ID scope concepts and containment, qualified by a non-reusable, non-reassignable document-scope occurrence | Accepted MVP contract |
| Document-scope-occurrence type/identifier, registry, lifecycle, continuity-proof mechanism, and source/wire representation | Provisional host/security implementation concern |
| Project/workspace/org/tenant/predicate scope | Deferred |
| Trusted AuthorizationFootprint derivation | Accepted |
| Associated operation-family/mutation-class/scope coverage, combined with the requested action, without crossed-Grant or Approval unions | Accepted |
| Immutable, non-reusable, default-deny Grant occurrences with complete relational covered-requirement bindings and terminal revocation | Accepted |
| Grant registry/admin/DTO/clock representation | Provisional |
| Exact Human Approval for Delegated-origin or Delegated-authority publication | Accepted current MVP policy |
| ApprovalBinding fields in this specification | Accepted |
| Authorizing Approve Grant references remain valid and covering | Accepted |
| Fresh executor-authority recheck before Execute | Accepted |
| Approval-bound policy version equals the effective execution policy through publication, with uninterrupted selection continuity since issuance; any intervening transition permanently makes that Approval unusable | Accepted |
| Authorization-policy version identifies immutable policy meaning within one authorization domain; changed meaning requires a new version and effective-policy transition | Accepted |
| Policy-version representation, effective-policy selection mechanism, epoch/generation/history representation used to prove selection continuity, and policy bytes/canonicalization/digest/registry/storage/meaning-proof mechanism | Provisional |
| Structural equality with trusted immutable proposal | Accepted MVP profile |
| Canonical bytes, digest/hash/transcript/signature/MAC | Deferred |
| Approval is not transferable bearer authority | Accepted MVP profile |
| Portable/offline Approval protocol | Deferred |
| Finite expiry with no fixed TTL | Accepted law / Provisional value |
| Explicit revocation and fail-closed unverifiable state | Accepted |
| Common conditional publication-boundary safety for every Execute path | Accepted |
| At-most-once conditional publication and consumption while the complete publication-boundary authorization condition remains valid, plus replay denial | Accepted |
| Approval reservation/locking/atomic-consumption mechanics | #29 Provisional implementation |
| Concrete revision concurrency/state-installation mechanics | #93 Provisional implementation |
| Minimum proposal/approval/Approval-gated execution provenance without fabricated Approval facts on direct Human Execute | Accepted |
| Trusted effective-policy selection and provenance recording at proposal issuance without treating that record as Approval or execution authority | Accepted |
| Provenance store/retention/redaction/tamper evidence/UI | Provisional/Deferred |
| Provider/model as provenance rather than privilege | Accepted under ADR-0007 |
| Semantic/host-effect separation | Accepted under ADR-0007/ADR-0022 |
| External-effect capability vocabulary | Deferred |
| Roles/groups/ABAC/policy DSL/SSO/SCIM/tenancy | Deferred |
| Auto-approval, autonomous mutation, quorum/multi-party approval | Deferred |
| Reusable team policy as a trusted-host selector/stricter constraint over existing ADR-0026 authority without shrinking required footprint coverage; explicit Human authority for administration and team-profile Grant issuance; additional team audit as non-authoritative evidence | Accepted under ADR-0034 |
| Exact policy/role catalogue, organization/tenancy model, IAM/SSO/SCIM, quorum workflow, audit profile, and runtime administration mechanics | Deferred |
| Broader transaction/recovery and event sourcing/operation log/undo/history protocol | ADR-0034 fixes truthful cross-effect outcomes, forward reconciliation, and multi-document orchestration; ADR-0032 fixes history taxonomy and ADR-0033 fixes snapshot-first logical profiles while concrete mechanics remain Deferred to separately Ready work |
| Public Rust/Serde/wire authorization DTO | Deferred |

## Ownership boundaries

- ADR-0026 owns the authorization and Approval decision; this specification
  normatively elaborates that decision without amending it.
- ADR-0024/#27 own proposal occurrence, immutable contents,
  ExactChangeBinding, exact base, and stale behavior unchanged.
- ADR-0020 owns Query/Command/Propose/Execute and semantic publication
  atomicity.
- The trusted identity/host boundary owns Principal occurrence issuance and
  resolution and MUST preserve subject non-reassignment and immutable
  PrincipalKind continuity across its account lifecycle; exact
  account/provider and re-enable mechanisms remain Provisional.
- #29 owns the proposal/Approval lifecycle registry,
  reservation/consumption implementation, atomic apply/verify, receipts, and
  provenance persistence.
- #30 implements the current provider-facing trusted-context, instruction/data
  separation, bypass prevention, disclosure-safe code projection, host-effect
  denial, and security regression seam.
- #93 implements current internal resident session/revision/state-installation
  mechanics; broader cross-host concurrency remains Deferred.
- ADR-0034 owns the broader trusted-host team-policy, Human-administration,
  multi-document orchestration, cross-effect recovery, and team-audit boundary
  without selecting concrete mechanisms.
- ADR-0032 owns transition/receipt/event taxonomy; ADR-0033 owns snapshot-first
  history profiles, checkpoints, replay/compaction, undo, and retention
  boundaries under ADR-0029. Concrete persisted mechanics remain separately
  owned implementation work.
- `workspace-engine` remains shared semantic transition/gate authority;
  authorization must not exist only in `ai-api`, UI, or client convention.
- host/storage adapters remain separate effect authorities.

## Explicit non-goals

- enterprise RBAC administration, groups, organizations, tenants, SSO, SCIM;
- generic authorization, policy, or scope-expression language;
- reusable automatic approval or autonomous mutation;
- multi-party approval, quorum, escalation, or workflow chains;
- canonical approval bytes, SHA-256 profile, signature/MAC, or portable token;
- public Rust/Serde/JSON/IPC/WASM/network DTOs;
- external-effect capability design or plugin/network sandboxing;
- revision/session/concurrency implementation;
- approval UI or redaction DTO design;
- event sourcing, universal operation log, CRDT, undo, or rollback; or
- production implementation in this documentation decision.
