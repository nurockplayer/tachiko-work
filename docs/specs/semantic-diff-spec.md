# Semantic Diff Specification

Decision state: The logical canonical Semantic Delta v1 contract is Accepted
under [ADR-0030](../decisions/ADR-0030-canonical-semantic-delta.md). The
constraint-aware Semantic Delta v2 profile is Accepted under
[ADR-0041](../decisions/ADR-0041-bounded-durable-field-constraints.md), as
recorded by [Issue #391](https://github.com/nurockplayer/tachiko-work/issues/391).
V1 remains frozen. The in-process Rust diff engine implements the v2 direct-fact
profile under #450. It does not define a public DTO, serialization or transport
mapping, or application opt-in. #448 implements the shared constraint model
and validation plus fail-closed frozen-boundary refusal for the Provisional
baseline. Stable-ID continuity and bound-formula comparison follow
[ADR-0015](../decisions/ADR-0015-stable-semantic-identity.md) and
[ADR-0018](../decisions/ADR-0018-bound-formulas-and-deterministic-binary64.md).
The current `diff-engine::diff()` Rust surface and rendered output remain an
implemented Provisional baseline rather than the protocol DTO.

Authority: [ADR-0030](../decisions/ADR-0030-canonical-semantic-delta.md) for
v1 and [ADR-0041](../decisions/ADR-0041-bounded-durable-field-constraints.md)
for the constraint extension, as amended by
[ADR-0043](../decisions/ADR-0043-native-display-names-separate-from-keys.md)
for names and [ADR-0044](../decisions/ADR-0044-saved-definition-facts-in-semantic-delta-conflict-v2.md)
for saved-definition facts, realized in-process by [#533](https://github.com/nurockplayer/tachiko-work/issues/533).
Frozen v1 continues to refuse definition-changing deltas.
[ADR-0051](../decisions/ADR-0051-retained-excel-source-evidence.md)
amends v2 stored-value evidence for [#1433](https://github.com/nurockplayer/tachiko-work/issues/1433)
as authority only.

Decision issues: [#45](https://github.com/nurockplayer/tachiko-work/issues/45)
for v1 and [#391](https://github.com/nurockplayer/tachiko-work/issues/391) for
the constraint extension; [#525](https://github.com/nurockplayer/tachiko-work/issues/525)
for names and [#531](https://github.com/nurockplayer/tachiko-work/issues/531)
for saved-definition evidence.

## Problem

Traditional spreadsheet diff compares files. Humans and independent tools need
to understand semantic change without treating representation paths as meaning.

## Goal

Tachiko Work provides deterministic direct-state semantic evidence instead of
raw text changes or another mutation language.

## Canonical Semantic Delta v1

The logical contract identifier is exactly `tachiko.semantic-delta/v1`.

A canonical delta has three logical parts:

- the contract identifier;
- the continuing `DocumentId` that scopes the comparison; and
- the canonically ordered sequence of direct change facts.

This is a logical DTO contract. It does not select Rust or Serde layout, JSON or
protobuf bytes, IPC, WASM ABI, network transport, or public SDK spelling.

### Admission and equality

Inputs A and B MUST be admitted semantic `Document` states interpreted under
the same supported semantic contract. Their `DocumentId` values MUST be equal.
A consumer MUST reject a different-Document comparison as not being a canonical
revision delta; it MUST NOT emit a document-ID-change fact.

Canonical delta equality consists of the supported contract identifier, the
scope `DocumentId`, and the canonical direct-fact sequence. Runtime revision
occurrences and provenance are not part of this equality. An empty sequence is
the canonical delta for equal direct semantic state under the same scope and
contract.

### Stable targets

Every fact uses a closed typed target:

| Subject | Logical target |
| --- | --- |
| Document | `DocumentId` |
| Schema | `SchemaId` |
| Schema field | `(SchemaId, FieldId)` |
| Entity | `EntityId` |
| Stored entity field | `(EntityId, SchemaId, FieldId)` |

Targets never use `.roproj` paths, JSON Pointers, serialized positions, human
keys, presentation coordinates, or Git identifiers. The `SchemaId` in a stored
entity-field target is the schema applicable to that field occurrence in the
compared state.

### Closed direct-change vocabulary

The v1 change kinds and their complete payload meaning are:

| Subject rank | Change rank | Change kind | Required direct payload |
| ---: | ---: | --- | --- |
| 0 | 0 | `document_title_changed` | `before` and `after` title |
| 1 | 0 | `schema_created` | complete schema definition: key and all `(FieldId, field definition)` entries |
| 1 | 1 | `schema_deleted` | complete prior schema definition: key and all `(FieldId, field definition)` entries |
| 1 | 2 | `schema_key_changed` | `before` and `after` schema key |
| 2 | 0 | `schema_field_created` | complete field definition: key, field type, and requiredness |
| 2 | 1 | `schema_field_deleted` | complete prior field definition: key, field type, and requiredness |
| 2 | 2 | `schema_field_key_changed` | `before` and `after` field key |
| 2 | 3 | `schema_field_type_changed` | `before` and `after` field type |
| 2 | 4 | `schema_field_requiredness_changed` | `before` and `after` requiredness |
| 3 | 0 | `entity_created` | complete entity state: key, `SchemaId`, and all `(FieldId, typed stored value)` entries |
| 3 | 1 | `entity_deleted` | complete prior entity state: key, `SchemaId`, and all `(FieldId, typed stored value)` entries |
| 3 | 2 | `entity_key_changed` | `before` and `after` entity key |
| 3 | 3 | `entity_schema_changed` | `before` and `after` `SchemaId` |
| 4 | 0 | `entity_field_value_created` | typed `after` stored value |
| 4 | 1 | `entity_field_value_changed` | typed `before` and `after` stored values |
| 4 | 2 | `entity_field_value_cleared` | typed `before` stored value |

The target carries the subject's stable ID, so complete definitions do not
repeat an independently mutable ID property. A field definition's field type
includes any typed stable target it owns, such as the `SchemaId` of a Reference
field. Stored values preserve their admitted semantic type; formulas compare as
bound semantic expressions, not authoring text.

This vocabulary is closed. A normative consumer that does not support the
contract identifier or any encountered change kind MUST fail closed rather than
skip or guess it.

### Non-overlap and continuity rules

- Schema creation or deletion emits exactly one complete schema fact and no
  child schema-field facts for that schema.
- Entity creation or deletion emits exactly one complete entity fact and no
  stored entity-field facts for that entity.
- For a continuing schema field, key, type, and requiredness are independent
  direct properties. Emit one fact for each changed property; do not also emit a
  whole-definition change.
- For a continuing stable subject, mutable key changes preserve continuity and
  MUST NOT become delete/create pairs.
- Replacement under a different stable ID is deletion plus creation. Stable IDs
  themselves are never mutable facts.
- For a continuing entity that changes schema, emit
  `entity_schema_changed`. Compare stored values using schema-qualified targets.
  The same `FieldId` text under the old and new `SchemaId` denotes two targets,
  so an applicable old value clears and an applicable new value creates rather
  than becoming one cross-schema value change.
- Emit no duplicate fact with the same logical target and change kind.

### Canonical ordering

Sort the direct facts lexicographically by this logical tuple:

```text
(subject rank, typed target IDs, change rank)
```

Typed target IDs appear in the tuple in the order shown in the stable-target
table. For every typed stable ID, `tachiko.semantic-delta/v1` compares the exact
logical identifier Unicode scalar sequence lexicographically by scalar value,
with shorter equal-prefix sequences first and with no normalization, case
folding, locale, or interpretation of identifier contents. This one order is
part of the v1 logical contract and is independent of transport or storage
encoding. Complete schema and entity definitions order their field entries by
the same `FieldId` rule.

No other value participates in ordering. In particular, ordering MUST NOT use
filesystem paths, serialized member order, locale, mutable human keys,
insertion or hash iteration order, Git coordinates, or runtime occurrence
order. Canonical ordering carries no execution semantics.

### Direct facts versus derived evidence

Only stored/direct semantic state belongs in the canonical sequence. The
following are separate derived review, analysis, or observation evidence:

- calculated formula results and formula impact;
- dependency causes;
- validation diagnostics or gate outcomes;
- risk or conflict classification;
- localization and rendered prose;
- runtime before/after revision occurrences;
- author, timestamp, approval, source label, or Git provenance.

An outer host or review record may bind such evidence to a canonical delta.
Those fields do not change canonical delta equality. The current
`diff-engine::SemanticChange::FormulaImpact` variant is useful implementation
evidence but is not a v1 direct change kind.

Before-values are comparison evidence. They are not authorization,
optimistic-concurrency predicates, JSON Patch `test` operations, or an
`apply_if` language. Exact-base stale protection remains owned by
[ADR-0024](../decisions/ADR-0024-revision-pinned-semantic-patch.md).

## Canonical Semantic Delta v2 (constraint-aware profile)

The logical contract identifier is exactly `tachiko.semantic-delta/v2`. This
logical extension is Accepted under
[ADR-0041](../decisions/ADR-0041-bounded-durable-field-constraints.md), as
recorded by [Issue #391](https://github.com/nurockplayer/tachiko-work/issues/391).
The v2 profile retains the complete v1 contract: same-Document admission,
stable typed subjects, direct-state-only evidence, parent suppression, continuity,
non-overlap, unsupported-contract failure, and canonical tuple ordering. The
frozen v1 contract is not amended or reinterpreted.

V2 complete schema and field-definition payloads include the complete tagged
`constraint` value, including `{"type":"none"}`. For a continuing schema
field, constraint is an independent direct property after requiredness. The
closed schema-field change ranks are:

| Subject rank | Change rank | Change kind |
| ---: | ---: | --- |
| 2 | 0 | `schema_field_created` |
| 2 | 1 | `schema_field_deleted` |
| 2 | 2 | `schema_field_key_changed` |
| 2 | 3 | `schema_field_type_changed` |
| 2 | 4 | `schema_field_requiredness_changed` |
| 2 | 5 | `schema_field_constraint_changed` |

A constraint change emits exactly one atomic `schema_field_constraint_changed`
fact with typed `before` and `after` tagged constraints. It is never omitted,
collapsed into an empty delta, or represented as whole-field replacement. The
constraint fact uses the stable `(SchemaId, FieldId)` target and the same direct
fact/equality/order laws as v1. A consumer that does not support v2, the target,
or the fact kind fails closed before producing evidence. V2 does not define a
transport, SDK, patch/apply operation, or public implementation DTO. #450
implements an in-process Rust evidence type selected explicitly by the v2
contract string; it adds no public wire or application opt-in. The frozen
Provisional `diff()` surface retains #448's fail-closed constraint refusal.
Application comparison/publication opt-in remains scoped to #454.

## Native display-name v2 amendment — ADR-0043

[ADR-0043](../decisions/ADR-0043-native-display-names-separate-from-keys.md)
explicitly supersedes the current pre-release v2 closed vocabulary with these
additional direct facts. Frozen v1 is unchanged and MUST refuse name-bearing
state rather than drop its meaning. #450's implementation predates this
amendment; #529 realization is separate Guarded work.

| Subject rank | Change rank | Change kind | Required direct payload |
| ---: | ---: | --- | --- |
| 1 | 3 | `schema_display_name_changed` | `before` and `after` optional stored name |
| 2 | 6 | `schema_field_display_name_changed` | `before` and `after` optional stored name |

For a continuing subject, `before` and `after` are PRESENT typed optional-name
facts whose value is "no stored name" or the exact admitted Unicode string.
Outer fact absence is reserved for a missing Schema/FieldDefinition subject,
never an existing nameless subject. "No stored name" and a stored string equal
to key fallback are distinct values. The display-name change facet covers set
(no stored name to string), clear (string to no stored name), and change (one
stored string to another); an unchanged optional-name value emits no name fact.
Complete schema/field create/delete payloads include optional names;
parent suppression and stable-target ordering still apply. All existing v2
ranks, including constraint change rank 5, stay fixed. A label-only rename
emits its own fact, never an empty delta, key-change fact, whole-definition
replacement, or delete/create pair. Names do not identify subjects. Unsupported
contracts/facts fail closed. This logical amendment selects no public wire/SDK
shape and changes no mutation, approval, or history authority.

## Saved-definition v2 amendment — ADR-0044

[ADR-0044](../decisions/ADR-0044-saved-definition-facts-in-semantic-delta-conflict-v2.md)
appends one typed target family, KeyedGroupedSumDefinitionId scoped by the
continuing DocumentId, at subject rank 5 after stored entity fields. All prior
subject/change ranks, name/constraint facts, same-Document admission, direct
equality, and ordering laws remain fixed. Frozen v1 has no definition facts and
continues to refuse definition changes.

| Subject rank | Change rank | Change kind | Required direct payload |
| ---: | ---: | --- | --- |
| 5 | 0 | `keyed_grouped_sum_definition_created` | complete typed `after` definition |
| 5 | 1 | `keyed_grouped_sum_definition_deleted` | complete typed `before` definition |
| 5 | 2 | `keyed_grouped_sum_definition_changed` | complete typed `before` and `after` definitions |

The payload is exactly ADR-0036/0037's Orders (schema, lookup-key field,
quantity field) and Products (schema, key field, category field, price field)
typed stable bindings. The fixed operation belongs to the sole family, not a
mutable parameter. The target carries the ID; evaluated groups, caches,
diagnostics, dependency/currentness evidence, names, and provenance are absent
from definition payloads. Equality compares all seven role bindings exactly.

Compare the union of definition IDs: create is absent/PRESENT, delete is
PRESENT/absent, change has two unequal PRESENT complete payloads, and equal
payloads emit nothing. Outer absence means only a missing definition subject,
consistent with ADR-0043's PRESENT optional-name treatment of existing nameless
schemas/fields. No optional bindings or definition names are introduced.
In-place edits emit one atomic definition change, with no per-binding child
facts. Different-ID replacement emits deletion plus creation. Bound-subject
key/name edits alone emit no definition fact. Definitions are document-owned;
schema/entity parent suppression does not suppress their separate facts.

Fact identity is `(contract, DocumentId, typed target, change kind, canonical
before fact, canonical after fact)`; the target/kind coordinate is unique
within one delta. Sort by `(5, KeyedGroupedSumDefinitionId, change rank)` using
the existing exact Unicode scalar ID order. Bindings, keys, labels, paths,
insertion order, and evaluated output never order facts. All inputs must pass
existing admission, definition-ID/binding/role validation, and semantic/formula
gates. Unsupported facts or required meaning fail the whole request, never
return partial or empty evidence for a definition change.

Issue #533 implements engine and publication realization in-process.
Named and already admitted constrained v2 occurrences support the existing
definition commands like nameless v1 occurrences, with complete direct evidence.
The v1 definition-only empty receipt projection is not a v1 definition delta.
Constraint admission (#452), general command/batch gates, mutation/approval,
storage, and public wire/SDK authority remain unchanged. Definition-changing
conflict v2 stays refused by lead decision; any future extension uses one atomic complete-definition facet.

## Human-readable projection

Traditional diff:

```diff
- goblin,180,18,1.4
+ goblin,210,21,1.4
```

Semantic projection:

```text
Goblin

HP
180 -> 210 (+16.7%)

Attack
18 -> 21 (+16.7%)
```

Rendered summaries may use current keys, percentages, localization, and
calculated impact. They are projections, not canonical machine evidence.

## Relationship to SemanticPatch and history

For an ADR-0024 SemanticPatch, semantic delta is derived review evidence from
the bound semantic base to the candidate produced by the exact typed Command or
ordered AtomicBatch.

Semantic delta is not:

- the proposal's operation vocabulary or occurrence identity;
- `ExactChangeBinding` or a substitute for the bound Command/AtomicBatch;
- an approval, authorization, precondition, or gate decision;
- a `.roproj`, JSON Pointer, storage-path, or Git-byte mutation program; or
- retained history, an event, or replay input.

Rendered summaries MUST NOT be used as the exact change to which approval or
execution binds. A stale proposal is not implicitly rebased by computing a new
delta; re-proposal against a new base creates a new proposal identity and new
derived evidence. Current state and complete snapshots remain authoritative
under [ADR-0029](../decisions/ADR-0029-current-state-authority-and-optional-history.md).

## Git integration

Semantic delta can inform pull requests, reviews, merge decisions, release
notes, and AI summaries. Git identity and coordinates remain outer provenance,
not semantic targets or canonical delta equality.

## Implementation status and follow-up

The current Provisional `diff-engine::diff()` demonstrates typed state
comparison, deterministic ID iteration, stable rename continuity, and a
distinction between stored change and formula impact. The separately selected
`canonical_delta` in-process API implements the v2 logical facts; neither Rust
surface is a public wire DTO or transport contract.

Saved-definition facts under ADR-0044 are implemented in-process by #533,
including complete v2 publication evidence for the existing definition commands
on named and already admitted constrained occurrences. V1 remains frozen and
its definition-only publication bypass remains distinct from canonical delta
evidence. Definition-changing conflict v2 still refuses the whole request.

Tracking issue: concrete public DTO or transport mapping remains future queued
work. Application opt-in is scoped to [#454](https://github.com/nurockplayer/tachiko-work/issues/454).
[Issue #46](https://github.com/nurockplayer/tachiko-work/issues/46)
may consume canonical delta as merge/conflict evidence without treating it as
an apply language.
[ADR-0032](../decisions/ADR-0032-semantic-execution-and-transition-taxonomy.md)
consumes canonical delta as retained-transition evidence without turning it
into an event or apply language.
[ADR-0033](../decisions/ADR-0033-snapshot-first-semantic-history-and-checkpoints.md)
keeps delta as evidence rather than replay input while fixing bounded optional
history and Git-association guarantees.
[ADR-0035](../decisions/ADR-0035-collaboration-causality-and-selective-convergence-boundary.md)
fixes causality/selective-convergence boundaries without making delta causal or
convergent mutation input; concrete implementations remain future queued work.

## Principle

Git stores changes. Tachiko Work explains meaning.

## Row-rank v2 amendment — ADR-0048

Rank storage and in-process v2 history are implemented independently of the
still-pending positional expressions. Complete entity create/delete payloads
include `rank: Option<RowRank>`; absence is a direct unranked fact. A continuing
entity emits `entity_rank_changed` with `EntityId`, the after-state `SchemaId`,
and complete `before` / `after` optional ranks. Entity parent suppression still
applies: a create/delete payload contains rank without a duplicate rank fact.

The in-process `SetEntityRank` command sets or clears the exact optional rank,
with `SetEntityRank` operation-family Structure authority scoped to the entity
and document Query disclosure. Positional insertion publishes these commands
and the new entity together; one inverse removes the new entity and restores
all previous optional ranks, including absence. Redo replays exact forward
facts. First insertion and any rebalance retain every changed rank in v2
evidence. The frozen v1 lifecycle refuses rank-bearing candidates.

The new fact sorts at `(3, EntityId, 4)`, after entity schema changes and before
stored-field facts. Existing ordering slots stay fixed. Scoped canonical v2
comparison retains rank-only edits. Frozen v1 diff refuses any ranked input;
its DTOs and wire vocabulary stay unchanged.

Human-facing v2 projections group changed row ranks by table, with a row count
per table. Expansion uses the existing complete `CanonicalSemanticDelta::facts()`
API. No new public rendering API or CLI flag is introduced. Canonical facts are
never collapsed; grouping is presentation only.

## Retained Excel sources in v2

Under [ADR-0051](../decisions/ADR-0051-retained-excel-source-evidence.md),
`tachiko.semantic-delta/v2` compares the union of stored targets
`(EntityId, SchemaId, FieldId)` within one continuing DocumentId. Resolve each
entry against its own state's entity schema. The closed internal cell facts are

- **absent** when the qualified entry does not exist, including membership
  under another schema,
- **present** with the existing typed stored value and no source, or
- **present** with an admitted Number, Text, Boolean or Date scalar (including
  those tags in Auto) and its exact nonempty decoded retained Excel body.

Use [v4 admission](roproj-format-v4.md#retained-excel-formulas) on every
input. Reject orphan, duplicate, wrong-schema, bound Formula, Reference and
authored-formula overlaps. Never infer a source from an equal value, address
or finding. Value equality is unchanged. Source presence and the entire
Unicode scalar sequence must match, including case and whitespace, without
normalization or a display prefix. Never parse, evaluate or rebase the body.

For continuing entities use exactly these subject-rank 4 facts. Each present
payload is the complete cell above. Equal states emit nothing.

| Before | After | Change rank and kind | Payload |
| --- | --- | --- | --- |
| absent | present | 0 `entity_field_value_created` | after |
| present | unequal present | 1 `entity_field_value_changed` | before and after |
| present | absent | 2 `entity_field_value_cleared` | before |

Emit one fact even if both components change. No independent source fact
exists. Preserve identity by contract, DocumentId, target, kind and exact
before/after facts. Sort by `(4, EntityId, SchemaId, FieldId, change rank)`
in the existing Unicode scalar ID order. A continuing entity changing schema
emits `entity_schema_changed`, clears the old qualified entries and creates
the new ones even for identical FieldId text. Entity
create/delete instead embeds all complete entries in FieldId order alongside
key, schema and optional rank, suppressing child facts. Schema definitions
never own cell sources. All other ranks and suppression rules stand.

The [reassignment command](roproj-format-v4.md#capture-edits-and-history)
must create unmarked entries. Moving `row_1` from `orders` to `archive`
with the same `total` clears (10, A) under `orders` and creates unmarked
10 under `archive`. Authorized Undo clears the archive entry and creates
(10, A) under `orders`. Redo repeats the forward facts. Full and scoped
comparison report the exact entries in each admitted snapshot, including a
marked destination if present. Never infer command provenance, reject an
inverse or manufacture source removal from the schema difference alone.

Scoped comparison must include every differing owner, including source-only
changes and both sides of membership changes. It must agree with full
comparison for complete scope. If completeness is unknown, compare in full
or refuse. Empty scope cannot bypass admission. Frozen v1 and consumers
unable to preserve marked facts must refuse the entire marked comparison,
even for unchanged sources. Never downgrade to scalar-only or partial evidence.
Apply [status-only disclosure](../decisions/ADR-0051-retained-excel-source-evidence.md#disclosure-boundary)
before any ordinary review.

### Lifecycle examples

For `(row_1, orders, total)`, let A be `B2*C2` and B be `B2 * C2`.
A dash means a present unmarked value's absent source.

| Before | Event and after | Required evidence and authorized source status |
| --- | --- | --- |
| absent | import (10, A) into a continuing row | created, added |
| (10, A) | compare to (10, B) | changed, changed |
| (10, A) | type or paste 10 → (10, –) | changed, removed |
| (10, –) | Undo that write → (10, A) | changed, added. Redo restores (10, –) |
| (10, A) | convert to Text → ("10", –) | changed, removed alongside field type change |
| (10, A) | clear optional value → absent | cleared, removed |
| (10, A) | delete row | one complete entity deletion, removed |

Manual 10 → 55 → 10 stays unmarked after the first write. Copying the
scalar never transfers A. Inserting a different row, reordering within the
schema or filtering preserves A on its original qualified target.
Failed or cancelled commands change neither
component. Recovery restores only the last confirmed pair, never a source
matched by scalar equality. Undo and Redo restore complete revision state,
including deleted rows and sources, without executing the body.
