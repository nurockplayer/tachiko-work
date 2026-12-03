# Tachiko Work `.roproj/v3` wire DTO specification

Decision state: Accepted target under [ADR-0041](../decisions/ADR-0041-bounded-durable-field-constraints.md).

Native display-name amendment: [ADR-0043](../decisions/ADR-0043-native-display-names-separate-from-keys.md)
supersedes the unreleased v3 Schema/FieldDefinition shape and incompatible-version
rule only as specified below. Name support remains pending separate Guarded
implementation under #529; existing implementation statements describe the
pre-amendment codec.

Implementation state: The storage codec, exact canonical-tree admission,
semantic-core validation, and explicit v1/v2 conversion are implemented by #449.
Native read, publish, and migration are implemented for canonical directories.
Formula calculation admission, Designer selection/save, WASM integration, and
portable-package support are not implemented by this storage slice.

Editable-directory namespace: `.roproj`; format version: `3`

Physical tree authority: [`roproj-layout-v3.md`](roproj-layout-v3.md)

## Scope and closed boundary

This is the complete v3 DTO authority for the `.roproj` editable directory. V3
uses the exact v2 canonical tree and all v2 DTO rules except the bounded changes
listed here. The incorporated v2 sections are the closed-world/presence rules,
Common JSON rules, Stable ID tokens, Entity JSONL record, Value, Bound
Expression, definitions, decode/conversion/validation contract, and normative
byte rules in the accepted [v2 specification](roproj-format-v2.md), at the
ADR-0041 decision boundary. This incorporation is a fixed normative snapshot;
future edits to v2 do not alter v3. Except for the explicit pre-release
[ADR-0043](../decisions/ADR-0043-native-display-names-separate-from-keys.md)
supersession below, an incompatible change requires a new representation
version and Accepted authority. ADR-0043 selects no v4 or down-conversion.
[ADR-0046](../decisions/ADR-0046-pre-1-0-roproj-v3-revision-window.md) extends
that exception to a closed list of constructs until #579 freezes v3. None of them
is part of this contract until its own Accepted ADR amends this text.
The [Work 1.0 storage vocabulary](format-freeze-vocabulary.md) indexes the current
reader shapes, compatibility corpus and freeze boundary.

Under that window and before [#579](https://github.com/nurockplayer/tachiko-work/issues/579),
the [ADR-0049 cell-style amendment](../decisions/ADR-0049-stored-presentation.md#2-cell-styles)
allows `"fill":false` for a cell-bound palette style in `presentation.jsonl`.
The [v3 layout](roproj-layout-v3.md#presentation-member--adr-0049) specifies
the binding and canonical byte rules. Older v3 readers reject this value.

The records below enumerate the v3 additions to the incorporated v2 shapes.
The inherited requiredness, ID ordering, definition rules and canonical
JSON/JSONL rules apply throughout. Unknown members, null placeholders, sidecars
and alternate aliases are refused.

## Imported workbook companion — #869

Import metadata is not a v3 DTO or tree member. ADR-0042 §5 excludes the
client-held mapping/fidelity ledger from CORE packages, and ADR-0046's closed
revision list does not admit an import-metadata entry. Neither the v3 tree nor
portable-package entry vocabulary changes for #869.

The browser kit instead returns an optional `import_metadata` companion beside
project export bytes when the occurrence has an imported workbook mapping.
Hosts persist it separately and supply it to imported-project open. The supplied
mapping is authoritative and passes the existing identity, profile and export
closure validation; the package supplies none. Omitting it retains existing
CORE-only open behavior. Exporting an untouched import or reopening and exporting
a previously saved CORE package preserves its exact canonical/package bytes.

## Manifest and tree envelope

`manifest.json` has fixed member order `format`, `format_version`, `document`,
then `collection_order` when present:

```json
{
  "format": "tachiko.roproj",
  "format_version": 3,
  "document": {
    "id": "opaque-document-id",
    "title": "Balance"
  }
}
```

`format` is exactly `tachiko.roproj`; `format_version` is the lexical JSON
integer `3`; `document` has fixed member order `id`, `title`. Version dispatch
happens before any other file or record is decoded. A missing, malformed,
unsupported, or non-lexical version fails closed.

`collection_order` is a Work-owned worksheet presentation order. When present,
it is a JSON array of stable Schema IDs and lists every schema exactly once.
The writer emits this member only for a permutation that differs from ascending
collection-key order. Absence gives that native default and preserves existing
canonical bytes. Imported sessions continue to use their source order from the
import companion until a worksheet move. A companion supplied with an explicit
saved order must list worksheets in that order. Pre-amendment strict v3 readers
refuse manifests containing this member. This compatibility break is accepted
for files that carry a custom order.

## Schema and field definition

`schemas.json` is the v2 array of Schema records, ordered by stable Schema ID.
A Schema has fixed member order `id`, `key`, `display_name` when present,
`headerless` when present, `field_order` when present and `fields`. Fields are
ordered by stable Field ID. V3's complete FieldDefinition
has fixed member order `id`, `key`, `display_name` when present, `field_type`,
`required`, `constraint`, `number_format` when present and `date_format` when present.
Display-name placement follows
[ADR-0043](../decisions/ADR-0043-native-display-names-separate-from-keys.md):

```json
{
  "id": "field-damage",
  "key": "damage",
  "field_type": {"type": "number"},
  "required": false,
  "constraint": {"type": "number_inclusive_range", "min": 1, "max": 5}
}
```

All five existing field members are required, non-null, and emitted, including
`required:false` and `{"type":"none"}`. Schema `id`, `key`, and `fields`
remain required. Field IDs are unique within the owning schema.

### Native display names — ADR-0043 amendment

Both Schema and FieldDefinition admit optional `display_name` as a string.
Canonical absence MUST omit the member entirely; `null`, another type,
unknown members, and duplicate members fail closed. A present member MUST
occur immediately after `key` in canonical bytes. The example above is the
unchanged nameless form. This named schema example shows both member orders:

```json
{
  "id": "schema-expenses",
  "key": "table_1",
  "display_name": "My Expenses",
  "fields": [
    {
      "id": "field-item",
      "key": "column_1",
      "display_name": "Item Name",
      "field_type": {"type": "text"},
      "required": true,
      "constraint": {"type": "none"}
    }
  ]
}
```

Authoring trims leading/trailing whitespace from the frozen ADR-0043 section 3 set (Unicode `White_Space`; U+FEFF is not trimmed); stored names MUST already
be trimmed, nonempty, free of forbidden scalars (General_Category `Cc`, `Zl` or `Zp`; ADR-0043 section 3), and at
most 4,096 UTF-8 bytes before JSON escaping. Decoding MUST reject invalid
spelling rather than trim or repair it. Preserve the remaining Unicode scalar
sequence exactly, without normalization, case folding, or width folding.
Effective name is `display_name` when present, otherwise `key`. Effective
schema names MUST be unique within the Document and effective field names
within their Schema by exact comparison after trimming, under shared Rust
validation. `Item` and `item` are distinct; `" 項目 "` authors as `"項目"`.
Document title, keys, IDs, values, formulas, constraints, and definitions are
unchanged. Display names never identify paths or relationship targets.

The one replacement strict reader accepts valid nameless v3 bytes. Older
binaries refuse name-bearing trees and packages; no compatibility with those
binaries is claimed. Existing valid nameless fixtures MUST remain byte-identical.
The separate #529 implementation MUST add an independent named fixture with
exact bytes and round-trip evidence; this authority PR creates no fixture.

### Optional Schema field order (R4a)

Schema admits an optional `field_order` array of field IDs after
`display_name` and before `fields`. It is omitted when the schema has no
explicit order. Decode requires an exact permutation of the schema's fields;
anything else fails admission. See the
[semantic declaration](semantic-data-model.md#per-schema-field-order-r4a).

### Headerless schema (#899)

Schema admits optional `headerless:true` after `display_name` and before
`field_order` and `fields`. Absence means false and is canonical omission;
explicit false, null, a non-Boolean or an unknown member MUST be refused.
Headerless schemas may contain no fields and no entities. Stored row 1 is data,
including text that looks like a heading. This is semantic state under
[ADR-0046](../decisions/ADR-0046-pre-1-0-roproj-v3-revision-window.md#headerless-schema-amendment-899),
with independent v2 delta/merge meaning and frozen-writer refusal. Generated
`Column A` labels are stored display names under ADR-0043.

First-row header promotion (#924) uses these existing members: the consumed
entity is removed, admitted headings become field `display_name` values, and
`headerless` is omitted again. Field IDs, keys, types and surviving entity
values remain unchanged. No persisted member or format version is added.

### Optional Number display format (R3)

FieldDefinition admits optional non-null `number_format`, after `constraint`.
Its members are `decimals`, `kind`, `thousands_separator`, in that order. The
closed object and `kind` union follow the
[semantic declaration](semantic-data-model.md#per-column-number-display-format-r3).
Canonical output uses ordinary two-space JSON indentation. Unknown/missing
members, malformed kinds, pairing with a type other than Number (or Auto, under
[ADR-0047](../decisions/ADR-0047-auto-columns-tagged-results-and-cell-failures.md)),
decimals outside 0..=10, and malformed currency identifiers fail admission. Omitted formats stay omitted;
there is no default format materialized into an older document. Consequently
all previously canonical format-free trees and package hashes remain exact.

### Optional Date display format — ADR-0049

FieldDefinition admits optional `date_format`, after `number_format`, on Date
fields, with the value `iso`, `mdy`, `dmy`, `ymd_slash`, `ymd_cjk`,
`month_day_year` or `day_month_year`. Omission preserves existing bytes and
hashes. ADR-0049 also specifies Auto column date formats, which still fail
semantic admission. Per-cell date formats use the presentation member.

### FieldType

The complete v3 tag set is `auto`, `number`, `text`, `boolean`, `date`, and
`reference`. Scalar shapes have the sole member `type`; a reference has the
incorporated v2 member order `type`, `schema`:

```json
{"type":"auto"}
{"type":"number"}
{"type":"text"}
{"type":"boolean"}
{"type":"date"}
{"type":"reference","schema":"opaque-target-schema-id"}
```

`date` is the existing date-only proleptic Gregorian scalar. Its canonical
value is `YYYY-MM-DD`, year 0001 through 9999 inclusive, with no time, timezone,
epoch, DateTime, or date arithmetic meaning.

### Constraint

The complete closed union and member orders are:

```json
{"type":"none"}
{"type":"text_literal_set","values":["alpha","beta"]}
{"type":"number_inclusive_range","min":1,"max":5}
```

`none` has only `type`. `text_literal_set` has fixed member order `type`,
`values`; `values` is nonempty and contains 1–256 distinct strings, each at
most 1024 UTF-8 bytes, with aggregate decoded UTF-8 length at most 65536 bytes
before JSON escaping. Values are sorted by unsigned UTF-8 bytes. Empty strings
are valid. Duplicate values, noncanonical order, normalization, folding,
trimming, or repair are invalid.

`number_inclusive_range` has fixed member order `type`, `min`, `max`. Both
members are finite Accepted binary64 values with normalized zero, and
`min <= max`. NaN and infinity are invalid. Constraint pairing is intrinsic:
Text accepts `none` or `text_literal_set`, Number accepts `none` or
`number_inclusive_range`, and Auto/Boolean/Date/Reference accept only `none`.

Unknown constraint tags or members, missing members, nulls, duplicate object
members, or a mismatched constraint/type pair fail closed. An authoring writer
may sort an admitted literal set into canonical unsigned UTF-8 order, while a
decoder rejects duplicate or noncanonical input without repairing it.

### Auto field type and tagged literals — ADR-0047

Implementation state: Auto scalar fields and their tagged Number, Text, Boolean
and Date values are implemented (#887). #949 admits existing bound formulas in
Auto fields. Auto fields are always optional and unconstrained. The new bound
literals and host input below remain pending. Frozen direct-ro/v2,
roproj/v1 and v2, and semantic delta/conflict v1 writers refuse Auto fields;
semantic delta/conflict v2 preserve the tag.

[ADR-0047](../decisions/ADR-0047-auto-columns-tagged-results-and-cell-failures.md)
adds the FieldType tag `auto`, whose sole member is `type`. An Auto field has
`required: false` and constraint `none`; anything else fails admission. Its entity
values can be Number, Text, Boolean, Date or Formula. A Reference fails
admission. Formulas use the existing tagged bound Formula encoding. Readers
recalculate results and per-cell errors on reopen. Optional `number_format`
applies to Number results and values.

Bound Expression gains three literals, in the existing `op` and `args` form:
`{"op":"text","args":"..."}`, `{"op":"boolean","args":true}` and
`{"op":"date","args":"YYYY-MM-DD"}`. It also gains the host input
`{"op":"today","args":{}}`. A document using none of these keeps its exact canonical
bytes.

### Row rank and positional references — ADR-0048

Implementation state: optional row rank storage and in-process v2 history are
implemented. Designer admits ranked documents: table rows, bounded windows,
locate, Find, view ties, rectangular paste, relative formula copy and native
XLSX/CSV exports follow stored row order. Positions are one-based in that order;
whole, selected and grouped totals still fold canonical EntityId order.
Imported, Tracker and Budget exports use stored order when any collection row
has a rank, keeping styles on entity identities and deriving formula addresses
from the reordered rows. Collections without ranks retain their existing export
presentation order and bytes, including reversed Tracker presentation.
TextCapacity imported-metadata rows must cover every collection row identity
and match stored order (`compare_row_order`). Without ranks this is the existing
EntityId order, so reordered metadata remains refused; with ranks, EntityId order
is refused when it differs from stored order.
Positional `insert_row` assigns ranks to all existing rows on the first insert
in an unranked table, then allocates between neighbours. Equal neighbour ranks
or the 64-byte allocation limit rebalance the table within that same command.
Beginning/end and the ranked/unranked boundary follow the same stored order.
In a collection with any ranked row, append and paste-created rows allocate
ranks after the last stored row, rebalancing when necessary. In an entirely
unranked collection, append and paste-created rows never write ranks; existing
EntityId order and save/export bytes remain unchanged even when a new ID sorts
before an existing row. Only explicit positional insertion ranks an unranked table. Undo restores exact previous optional ranks and
removes the inserted entities; Redo reapplies the recorded forward facts.
Positional range expressions require [v4](roproj-format-v4.md). Position-read
expressions remain pending. The v3 reader recognizes the deleted-reference marker below.

[ADR-0048](../decisions/ADR-0048-stored-row-order-and-positional-ranges.md) adds an
optional Entity member `rank`, after `schema` and before `fields`, omitted when
absent. It matches `[0-9A-Za-z]{1,64}` and doesn't end in `0`; anything else fails
admission, including explicit `null`, empty strings, invalid alphabet, trailing
`0`, and ranks longer than 64 bytes. Physical records and shards remain ordered
and selected by EntityId; format version stays v3 with no migration edge.
Unranked canonical trees, packages and pinned acceptance seeds keep their bytes.
Direct-ro/v2 and roproj/v1/v2 writers refuse ranked state with a typed error.
V2 delta records complete rank payloads and a before/after entity-rank fact at
ordering slot `(3, EntityId, 4)`; v2 merge uses an entity `rank` facet at rank 3.
See [semantic diff](semantic-diff-spec.md#row-rank-v2-amendment--adr-0048) and
[conflict resolution](conflict-resolution.md#row-rank-v2-amendment--adr-0048).

These are the ADR-0048 expression forms. V3 admits `deleted_reference` only:

```json
{"op":"range_aggregate","args":{"function":"sum","schema":"...","field":"...","first_row":1,"last_row":8}}
{"op":"position_read","args":{"schema":"...","field":"...","row":5}}
{"op":"deleted_reference","args":{}}
```

`function` is `sum`, `average`, `count`, `min` or `max`. Rows are integers from 1 to
1,048,576 and `first_row <= last_row`. A document using none of these keeps its exact
canonical bytes.

## Entity values and formulas

The Entity JSONL record has fixed member order `id`, `key`, `schema`, `rank`
when present and `fields`, with the incorporated v2 stable-ID field map and
canonical shard rules.
The v3 Value tag set is the incorporated v2 set plus `date`:

```json
{"kind":"date","value":"2024-02-29"}
```

Date values must be valid proleptic Gregorian dates from `0001-01-01` through
`9999-12-31`, in exact zero-padded `YYYY-MM-DD` form. This preserves the
existing direct-ro/v2 Date meaning and introduces no new formula operator or
Date constraint. Existing number, text, boolean, reference, and formula values
retain their v2 shapes and semantics. Keyed-grouped-sum definitions are unchanged and
remain version-owned by the incorporated v2 sections.

The Bound Expression vocabulary is the incorporated v2 set plus the operators the
pre-1.0 window has added. The v3 codec (`ExpressionV3`) implements exactly these, in
the `op` and `args` form:

| `op` | `args` |
|---|---|
| `number` | A Number |
| `reference` | `entity`, `field` |
| `same_row_reference` | A field ID, read on the row of the formula's owner |
| `anchored_reference` | `entity`, `field`, preserving the column anchor |
| `anchored_same_row_reference` | A field ID, preserving the column anchor |
| `deleted_reference` | An empty object |
| `column_total` | `schema`, `field` |
| `column_aggregate` | `function`, `column` |
| `column_conditional` | `aggregate`, optional `values`, `criteria` |
| `lookup` | `key`, `key_column`, `result_column`, optional `if_missing` |
| `add`, `subtract`, `multiply`, `divide`, `minimum`, `maximum` | `left`, `right` |
| `compare` | `operator`, `left`, `right` |
| `if` | `condition`, `then_value`, `else_value` |
| `if_error` | `value`, `fallback` |
| `and`, `or` | An array of Expressions |
| `not`, `is_blank`, `abs` | One Expression |
| `round` | `value`, `digits` (integer precision in `0..=10`) |
| `round_up`, `round_down` | `value`, `digits` (integer precision in `0..=10`) |
| `date_part` | `part` (`year`, `month`, or `day`), `operand` |
| `weekday` | `operand`, `return_type` (integer `1`, `2`, or `3`) |
| `days` | `end`, `start` |

Date functions take bound field references, including anchored forms and the
deleted-reference marker. Live targets must be Date fields. Frozen
`.roproj/v1/v2` and direct `.ro/v2` cannot represent these date operations.

A `column` is an object with `schema` and `field`. `column_aggregate`'s `function` is
`average`, `count`, `minimum` or `maximum`. `compare`'s and a criterion's `operator` is
`=`, `<>`, `<`, `<=`, `>` or `>=`. `column_conditional`'s `aggregate` is `sum`, `average`
or `count`; `values` is a column; and each `criteria` element has members `column`,
`operator` and optional `value`, an Expression, in that order. Members appear in the
order shown here.

`lookup` stores `key` as an Expression, both columns as `{schema, field}`,
and `if_missing` as an Expression only when present. Its canonical argument
order is `key`, `key_column`, `result_column`, `if_missing`. Explicit null,
missing required members and extra members are refused. Matching, typing and
lazy fallback follow [exact lookup](formula-engine-spec.md#exact-lookup).
Frozen `.roproj/v1`, `.roproj/v2` and direct `.ro/v2` refuse this node.

The strict reader accepts only the listed operation shapes and members. It rejects
unknown members, invalid digit precisions, and wrong argument shapes without repair.
Canonical expression bytes use compact operation objects, for example
`{"op":"round_up","args":{"value":{"op":"number","args":1.25},"digits":2}}`.
The expression forms marked pending in the ADR-0047 and ADR-0048 sections
remain outside this table until their implementing slices land.

An optional stored value remains absent from the entity `fields` object; no
constraint creates a null placeholder. A present value must match its field
type and satisfy its constraint. Requiredness remains a separate field member.
A Number formula is checked against `number_inclusive_range` only after a
successful complete calculation; failed/unavailable calculation suppresses
that dependent range check and reports the existing calculation outcome.

## Canonical bytes and layout reference

V3 uses the incorporated v2 canonical JSON profile: UTF-8 without BOM, decoded
Unicode preserved without normalization, duplicate names rejected after decode,
fixed member order, two-space pretty JSON with one final LF for manifest,
schemas, and definitions, compact one-record JSONL with one LF for nonempty
shards, and zero-byte empty shards. Collections use unsigned UTF-8 stable-ID
order; text constraint values use the same order. The exact nineteen-file tree
and SHA-256 first-hex-nibble entity placement are in
[`roproj-layout-v3.md`](roproj-layout-v3.md).

## Decode, migration, and semantic admission

A v3 reader dispatches from the manifest, rejects unsupported/unknown structure,
decodes the exact ordered nineteen-file tree, checks display-name spelling and
effective-name uniqueness, checks constraint pairing and
parameter limits, checks Date syntax/range, and runs the shared semantic-core
declaration, relationship, direct-value, and formula-structure oracle. It never
sorts or repairs malformed input. Complete formula evaluation and calculated
result-range enforcement remain at the workspace/application admission gate;
the storage codec does not claim that gate. A writer emits v3 only from a
storage-validated semantic state and the native host writes a complete canonical
candidate atomically to an absent destination.

Explicit v2→v3 migration preserves stable IDs, keys, types, requiredness, values,
formulas, definitions, and document meaning, adding `none` to every field and
leaving `display_name` absent (key fallback, with no inferred label). It
must decode, admit, convert, validate, canonicalize, and prepare the complete
candidate before publication. V1 uses the existing explicit v1→v2 edge first.
[ADR-0042](../decisions/ADR-0042-first-public-portable-package-over-roproj-v3.md) separately redefines first-public portable-package/v1 over
this exact v3 tree; [the package spec](portable-package-v1.md) rejects older
payload versions without implicit migration or down-conversion. Existing Date
projects held in the private `TWDPROJ2` host envelope
(whose payload is direct-ro/v2) enter v3 only through an explicit user-selected
conversion/export; ordinary private read/save does not silently change format.
The private-project conversion path remains separately owned application work.

Under [ADR-0043](../decisions/ADR-0043-native-display-names-separate-from-keys.md),
named native projects explicitly select revised v3. Matching canonical-tree,
existing v3 opaque-project transfer, and package exports MUST preserve names.
Older representation writers MUST refuse name-bearing semantic state rather
than strip names. No down-conversion or automatic upgrade is authorized.

## Explicitly outside v3

This contract does not alter `.roproj/v1`, `.roproj/v2`, direct-ro/v2,
or frozen semantic delta/conflict v1. The separately governed
[portable-package/v1](portable-package-v1.md) under
[ADR-0042](../decisions/ADR-0042-first-public-portable-package-over-roproj-v3.md)
consumes the revised v3 payload under the explicit
[ADR-0043](../decisions/ADR-0043-native-display-names-separate-from-keys.md)
amendment, without changing its container rules. This contract does not define
portable-package/v2, a public API/SDK/transport, a ConstraintId, a generic
constraint DSL, UI enforcement, automatic upgrades, or implementation status.
