# Specifications

Specifications describe implementable contracts, provisional baselines, and future design targets for Tachiko Work.

A file living in `docs/specs/` is **not automatically Accepted**. Read its explicit decision state together with [`../governance/knowledge-authority.md`](../governance/knowledge-authority.md) and the [`canonical reconciliation register`](../governance/canonical-reconciliation-register.md).

## Format and representation: read this first

The format documents have different roles. Do not treat similarly named files as parallel normative specifications.

| Document | Read it for | Current role |
| --- | --- | --- |
| [`ro-format-and-roproj-spec.md`](ro-format-and-roproj-spec.md) | Accepted `.roproj` source / `.ro` portable-artifact relationship and current implementation split | Accepted direction under ADR-0003 |
| [`storage-versioning-and-migration.md`](storage-versioning-and-migration.md) | Version namespaces, versioned DTO ownership, supported/unsupported behavior, migration architecture | Mixed: Accepted ADR-0017 invariants, `.roproj/v1` under ADR-0023, implemented bounded `.roproj/v2` definition persistence under ADR-0037/#331, and `.roproj/v3` storage codec/native canonical migration by #449, plus Provisional direct-JSON M02 mechanics |
| [`canonical-json-profile.md`](canonical-json-profile.md) | Deterministic JSON/Unicode/order/whitespace contract and explicit numeric boundary | Mixed: Accepted ADR-0017/ADR-0018 invariants and `.roproj/v1` profile under ADR-0023 plus version-specific direct-JSON resource mechanics |
| [`ro-format-v1.md`](ro-format-v1.md) | Exact deterministic direct `.ro` JSON behavior shipped by the v0.1 CLI | Immutable legacy compatibility / migration source |
| [`ro-format-v2.md`](ro-format-v2.md) | Current identity-aware direct `.ro` JSON DTO, canonical writer, Number/resource profile, and bound references | Mixed: Accepted ADR-0015/ADR-0017/ADR-0018 invariants plus Provisional M02 wire/resource mechanics |
| [`ro-format.md`](ro-format.md) | Compatibility/navigation entry point for older links | Non-normative navigation stub; follow the format documents above |
| [`roproj-format.md`](roproj-format.md) | Complete version-owned `.roproj/v1` DTO and wire contract | Accepted under ADR-0023; production pure codec implemented by #123 |
| [`roproj-layout-v1.md`](roproj-layout-v1.md) | Exact `.roproj/v1` canonical tree, sharding, path, and canonicalization contract | Accepted under ADR-0023; native materialize/validate/explicit canonicalize workflow implemented by #123 |
| [`roproj-format-v2.md`](roproj-format-v2.md) | Complete version-owned `.roproj/v2` DTO and keyed grouped-sum definition wire contract | Accepted under ADR-0037; bounded storage-owned codec and Designer save/reopen journey implemented by PR #331 |
| [`roproj-layout-v2.md`](roproj-layout-v2.md) | Exact `.roproj/v2` nineteen-file canonical tree and canonicalization contract | Accepted under ADR-0037; bounded storage-owned codec and Designer save/reopen journey implemented by PR #331 |
| [`roproj-format-v3.md`](roproj-format-v3.md) | Complete `.roproj/v3` DTO with two bounded field constraints and existing Date preservation | Accepted under ADR-0041; storage codec/native canonical migration implemented by #449, Designer selection/save separate |
| [`roproj-format-v4.md`](roproj-format-v4.md) | Additive expression DTOs over the frozen v3 tree | Accepted under ADR-0050 |
| [`format-freeze-vocabulary.md`](format-freeze-vocabulary.md) | Work 1.0 reader vocabulary and compatibility corpus for `.roproj/v3`, `direct-ro/v2` and portable package v1-over-v3 | #579 freeze inventory under ADR-0046; current reader snapshot with pending constructs tracked on #579 |
| [`roproj-layout-v3.md`](roproj-layout-v3.md) | Exact `.roproj/v3` nineteen-file tree and v2 placement/canonicalization rules | Accepted under ADR-0041; strict storage tree/native canonical host implemented by #449, Designer selection/save separate |
| [`portable-package-v1.md`](portable-package-v1.md) | First-public v1: exact 20-entry CORE ZIP32 envelope over canonical `.roproj/v3`, integrity, dispatch, limits, loss disclosure and conformance | Accepted under [ADR-0042](../decisions/ADR-0042-first-public-portable-package-over-roproj-v3.md); #519 implements the CORE package and refuses developmental packages; Sheet attachments and consumer qualification remain separate under #488. |
| [`runtime-export-v1.md`](runtime-export-v1.md) | Historical evaluated runtime JSON export contract | Frozen historical contract |
| [`runtime-export-v2.md`](runtime-export-v2.md) | Current stable-identity/normalized-Number evaluated runtime JSON export | Provisional implemented contract |
| [`imported-workbook-spreadsheet-export.md`](imported-workbook-spreadsheet-export.md) | Current headers, structural edits, history, metadata presentation, output limits and atomic refusals for imported CSV/XLSX | Issue #557 implementation contract under ADR-0027/ADR-0045; no storage change |
| [`native-tables-spreadsheet-export.md`](native-tables-spreadsheet-export.md) | Bounded native scalar CSV/XLSX output, naming, resource limits and fidelity exclusions | Issue #545 implementation contract under ADR-0027; separate from storage and imported-workbook exports |

The semantic model owns meaning. Physical formats are representations. ADR-0017 fixes the versioned storage boundary and canonical-representation invariants; ADR-0018 fixes the admitted-token binary64 conversion and spelling authority; ADR-0023 fixes the `.roproj/v1` physical and wire contract without making layout semantic identity. Issue #123 implements that production pure codec and the native explicit host workflow. [ADR-0042](../decisions/ADR-0042-first-public-portable-package-over-roproj-v3.md) supersedes ADR-0025's unreleased payload binding: first-public package/v1 carries canonical v3. #3 implements the superseded developmental binding; #519 implements the CORE replacement. Sheet attachments and consumer qualification remain separate under #488.

## Semantic API, core, schema, validation, formulas, and diff

| Document | Read it for |
| --- | --- |
| [`semantic-api.md`](semantic-api.md) | ADR-0020 first-class transport-neutral Semantic API, ADR-0024 SemanticPatch, ADR-0026 authorization/approval, ADR-0032 Execute-attempt/`NoChange`/revision-occurrence/optional-transition taxonomy, ADR-0034 document-local atomicity/cross-effect boundary, ADR-0035 rule that collaboration adds no mutation/publication vocabulary, ADR-0040's bounded field-evolution family, and ADR-0041's bounded constraint meaning; exact DTO/session/transport/history/collaboration/constraint command/API/wire mechanics remain Deferred |
| [`semantic-authorization.md`](semantic-authorization.md) | ADR-0026 principal, capability, stable-ID scope, trusted footprint, Grant, exact Human Approval, expiry/replay/revocation, and provenance, plus ADR-0034 trusted-host reusable-policy, Human-administration, and team-audit constraints |
| [`semantic-data-model.md`](semantic-data-model.md) | Semantic data-model contract and terminology |
| [`schema-system.md`](schema-system.md) | Durable schema declaration behavior, ADR-0040's bounded field evolution as amended by ADR-0045 (optional native Text/Number fields), ADR-0041's two closed durable constraints, and the boundary from runtime validation policy |
| [`validation-engine.md`](validation-engine.md) | ADR-0019 staged validation, ADR-0040/ADR-0045 field-evolution candidate checks, ADR-0041 constraint gates, candidate/finalization semantics, full-validation oracle, and operation gating |
| [`diagnostics-contract.md`](diagnostics-contract.md) | Semantic-ID-centered machine-readable diagnostic meaning and stability boundaries |
| [`formula-engine-spec.md`](formula-engine-spec.md) | Accepted bounded authoring and ADR-0018 stable-ID projection/rename, binary64, dependency, and recomputation contract; #32's Semantic API scenarios compose this same oracle without creating a second evaluator |
| [`formula-engine-r2-blank-semantics.md`](formula-engine-r2-blank-semantics.md) | R2 decision note: optional Number blanks read as zero in formulas without filling the stored cell; ISBLANK observes presence |
| [`bounded-keyed-lookup-and-grouped-sum.md`](bounded-keyed-lookup-and-grouped-sum.md) | ADR-0036's one saved live exact-Text keyed lookup and finite grouped-`SUM` target, including ADR-0037's `.roproj/v2` persistence target and independently specified pressure fixture; bounded storage codec and Designer save/reopen journey are implemented by #330/#331, while broader API/runtime/product shapes remain Deferred to separately Ready work |
| [`semantic-diff-spec.md`](semantic-diff-spec.md) | ADR-0030 canonical Semantic Delta v1 logical contract plus ADR-0041's constraint-aware Semantic Delta v2 logical extension, with closed direct-change vocabulary, stable targets, deterministic ordering, and separation from derived impact. V1 remains frozen. [ADR-0051 retained-source facts](semantic-diff-spec.md#retained-excel-sources-in-v2) are authority only. #450 implements the in-process v2 baseline. No new public DTO or wire contract is defined. |

ADR-0020 makes the Headless Semantic API the mandatory first-party semantic
product boundary while keeping current Rust APIs, serde shapes, complete
operation catalogue, and transport mechanics replaceable. ADR-0024 defines one
immutable proposal occurrence around `Propose(Command | AtomicBatch)`, exact
Semantic API/base/change binding, and fail-closed stale meaning. ADR-0026 adds
the closed MVP authorization contract: domain-scoped Human/Delegated
principals, independent Query/Propose/Approve/Execute actions and operation
families, stable-ID document-local scopes, trusted relational authorization-
footprint derivation, Value/Formula/Structure/Schema/Destructive classes, exact
finite Human Approval for Delegated-origin or Delegated-authority publication,
replay/revocation rules, minimum provenance, and separation from host/external
effects. Issue #29 implements the current provisional workspace-engine
lifecycle/state/publication seam, and #30 adds the provisional provider-facing
instruction/data, trusted-context, bypass-denial, and host-effect-denial seam.
Issue #93 implements the current internal resident revision/session mechanics.
ADR-0022 accepts the resident shared Rust runtime,
no-second-canonical-client-model rule, host separation, explicit snapshot
boundaries, and native/WASM semantic parity while leaving public session,
cross-host concurrency, Worker/ABI, and persistence mechanics Deferred to
future host/transport implementation. Issue #94 implements the current internal
selective-query/projection-invalidation slice without stabilizing its public
shape; Issue #95 retains rebuildable full-oracle-equivalent runtime state.
ADR-0019 resolves the validation/diagnostics
architecture; formula binding/failure/numeric semantics remain governed by
ADR-0018; stable identity by ADR-0015; storage representation by ADR-0017.
ADR-0020's #32 amendment additionally accepts logical structured formula
reasoning, exact-snapshot read-only scenarios, and the typed formula-update
Command. Issue #144 implements their first Provisional provider-neutral
workspace/CLI slice; public wire/SDK and AI-facing mappings remain deferred.
ADR-0020's #33 amendment accepts the bounded typed semantic Analysis Query,
exact selected membership/Count/Number Min/Max and per-member Number
observations, same-definition two-context evaluation, reproducibility lineage,
and complete-or-denied aggregate disclosure. Sum/Mean, ranking/statistics,
general predicate ASTs, joins/UDFs, persisted analysis, analytics storage,
and public DTO/wire shapes remain Deferred or Provisional as marked in
`semantic-api.md`. Issue #150 implements the first Provisional provider-neutral
workspace/CLI slice without stabilizing those replaceable shapes.

## AI, security, and extensibility

| Document | Read it for |
| --- | --- |
| [`ai-agent-api.md`](ai-agent-api.md) | Implemented AI-facing read/explain/suggest adapter plus provisional typed Propose/Execute hostile boundary; #144 and #150 implement provider-neutral formula/scenario/formula-update and bounded Analysis Query workspace/CLI slices, while AI/public mappings remain deferred and current `Suggestion` remains neither SemanticPatch nor Approval |
| [`security-model.md`](security-model.md) | Security constraints and model |
| [`plugin-system.md`](plugin-system.md) | ADR-0028 game-engine host extension boundary; general plugin ABI/runtime/sandbox mechanics remain Deferred, while #134/#135 own narrower private/public policy |
| [`migration-framework.md`](migration-framework.md) | Progressive migration direction and future adapter framework |

Concrete AI mutation lifecycle and enforcement remain narrower implementation
work. ADR-0026 resolves #28's principal/capability/scope/Grant/Approval,
footprint, provenance, and structural exact-binding contract without selecting
canonical bytes, a digest profile, public DTOs, or enterprise IAM. #29 now
implements the provisional preview/apply lifecycle and Approval-state/atomic-
consumption seam; #30 implements the current provider-facing trusted-context,
prompt/data separation, bypass prevention, safe-code projection, and external-
effect denial seam; #93 supplies the internal semantic revision/session
mechanics. Public authentication and wire mapping remain deferred.
ADR-0019 allows deterministic read-only domain/extension validators to share
diagnostic semantics without deciding plugin runtime mechanics.

## Collaboration and history models

| Document | Read it for | Authority caution |
| --- | --- | --- |
| [`collaboration-model.md`](collaboration-model.md) | Current merge behavior, Accepted Semantic Conflict v1 evidence, ADR-0030 canonical delta evidence, ADR-0032 execution/transition taxonomy, ADR-0033 snapshot-first history profiles, ADR-0034 multi-document/partial-success boundary, and ADR-0035 causality/selective-convergence boundary | ADR-0011 merge behavior, ADR-0031 conflict evidence, ADR-0029 snapshot/history boundary, ADR-0030 direct-state evidence, ADR-0032 taxonomy, ADR-0033 bounded history/checkpoint guarantees, ADR-0034 team policy/recovery constraints, and ADR-0035 logical collaboration boundary are Accepted; concrete clocks, DTOs, transport/topology, named text/ordered convergent datatypes, libraries, compaction, and runtime implementation remain Deferred |
| [`conflict-resolution.md`](conflict-resolution.md) | Normative `tachiko.semantic-conflict/v1` logical contract plus ADR-0041's constraint-aware v2 logical extension: typed targets/facets, three structural conflict kinds, logical identity, canonical ordering, and separation from semantic finalization failure | V1 is Accepted under ADR-0031 and realized by #223 in the production merge/workspace boundary. V1 remains frozen. [ADR-0051 retained-source reconciliation](conflict-resolution.md#retained-excel-sources-in-v2) is authority only. #451 implements the explicitly selected in-process v2 merge preview. No new public DTO, codec, wire or SDK contract is defined. |
| [`operation-log-model.md`](operation-log-model.md) | Reconciled Command/attempt/revision/delta/receipt/optional-transition vocabulary plus ADR-0033 history profiles, ADR-0034 cross-effect recovery, and ADR-0035 causal-evidence separation | ADR-0029, ADR-0032, ADR-0033, ADR-0034, and ADR-0035 logical guarantees are Accepted; concrete DTO/wire/storage/causal/engine/adapter/coordinator mechanics remain Deferred to separately Ready work |
| [`event-sourcing-model.md`](event-sourcing-model.md) | Reconciled semantic-event meaning, bounded snapshot-first use of event-sourcing techniques, ADR-0034 forward recovery, and ADR-0035 causal-evidence separation | ADR-0029 rejects core event sourcing, ADR-0032 defines semantic event as optional retained publication evidence, ADR-0033 accepts only explicit retained-evidence or verified-tail techniques, ADR-0034 forbids false cross-effect rollback, and ADR-0035 keeps causal collaboration evidence non-authoritative; concrete implementation remains Deferred |

Do not infer that event sourcing, universal CRDT/OT, or a persisted operation
log are selected merely because design documents exist for them. ADR-0029
accepts complete current-state snapshots and optional non-authoritative history
as the governing boundary. ADR-0032 fixes the attempt/revision/optional-event
taxonomy and receipt separation. ADR-0033 fixes the bounded snapshot-only,
retained-evidence, and verified-tail profiles plus checkpoint, replay,
compaction, failure-recovery, commitment, and Git-association boundaries without
selecting production DTOs or mechanisms. ADR-0031 separately fixes the
structural conflict evidence contract. ADR-0035 fixes causality as optional
collaboration evidence, snapshot-rooted resynchronization, selective declared
convergence, ordinary semantic merge/authorization/validation for structured
meaning, and Git non-causal identity without selecting concrete collaboration
mechanics.

## Choosing the right source

When you need an answer:

1. Check the relevant Accepted ADR first.
2. Use this index to find the specification with the right role.
3. Read the specification's decision and implementation state.
4. Check the reconciliation register for mixed-state or supersession notes.
5. Use implementation/tests as evidence of current behavior, not automatic permanent authority.
6. If the required contract is still an Open Question, follow its Decision Issue instead of inventing a durable answer in implementation code.

When adding a new specification, prefer extending the most narrowly relevant existing contract over creating another similarly named parallel file.
