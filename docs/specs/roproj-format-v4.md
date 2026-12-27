# .roproj/v4 DTO delta

[ADR-0050](../decisions/ADR-0050-additive-roproj-v4-window.md) authorizes
this additive representation. The [v3 contract](roproj-format-v3.md)
defines the inherited DTOs, tree layout, canonical member order and bounds.
The manifest uses `"format_version": 4`. These expression discriminators
are added. Members are required and written in the order shown.

| `op` | `args` | Meaning |
|---|---|---|
| `text_literal` | JSON string | Text, including doubled Excel quotes decoded to one quote. |
| `text_format` | `{"value": <expression>, "format": <string>}` | Format a Number or Date with the supported spreadsheet format codes. |
| `date_constructor` | `[<year>, <month>, <day>]` | Compute a Gregorian Date from three numeric expressions. |
| `range_aggregate` | `{"function": <function>, "schema": <schema ID>, "field": <field ID>, "first_row": <integer>, "last_row": <integer>}` | Evaluate a vertical span in stored row order. |

The [#814 lead decision](https://github.com/nurockplayer/tachiko-work/issues/814#issuecomment-7359743958)
adds the [ADR-0048](../decisions/ADR-0048-stored-row-order-and-positional-ranges.md)
range aggregate. Its function is `sum`, `average`, `count`, `min` or `max`.
Both positions are inclusive and one-based, with
`1 <= first_row <= last_row <= 1048576`. The field must exist in the named
schema and be declared Number or Auto. Positions beyond the current row count
read as blank. Strict admission rejects unknown, duplicate or missing members,
invalid function names, invalid bounds and unresolved schema or field IDs.
Row positions are durable; formula text, resolved dependency cells and results
are derived.

The existing `lookup` discriminator gains the optional `rows` member under
[Work #1133](https://github.com/nurockplayer/tachiko-work/issues/1133). Write
it after `result_column` and before `if_missing`. Its value is a two-element
array `[first_row, last_row]` with the same inclusive bounds as
`range_aggregate`. Both lookup columns read that span of one schema. The
first matching key in stored row order selects the corresponding result.
Omission keeps the whole-column lookup representation and calculation.
V3 rejects a lookup containing `rows`.

The inherited expression bounds apply to all new expression operands. V3
rejects these discriminators. Current readers admit both versions through
manifest-first dispatch. Current writers emit v3 when the tree has no v4
construct. The semantic migration is identity.

Supported `TEXT` date codes are `yyyy`, `yy`, `m`, `mm`, `mmm`,
`mmmm`, `d`, `dd`, `ddd`, and `dddd`. Date names use English and
the tokens are case-insensitive. Numeric patterns support `0`, `0.00`,
`#,##0`, `#,##0.00` and percentage. Quoted and backslash-escaped
literals are kept in the result. `DATE` normalizes out-of-range month
and day arguments and uses the 1900 offset for year arguments from 0 to
1899. Dates use Work's Gregorian calendar.

## XLSX source layout

The [#1194 lead decision](https://github.com/nurockplayer/tachiko-work/issues/1194#issuecomment-7319552426)
adds an optional `xlsx_source_layout` member to a `table` record in
`presentation.jsonl`. It follows the inherited members. Its object has these
members in canonical order:

| Member | Meaning |
| --- | --- |
| `header_row` | Required one-based worksheet row. Rows before it are blank except for the recognized title. |
| `title_row` | One-based row of the stored `title`, required when the table has a title and omitted otherwise. It precedes `header_row`. |
| `total_row` | Original one-based row of the live `footer`, required when the table has a footer and omitted otherwise. At least one data row separates it from the header. |
| `headers` | Nonempty map from stable field IDs in this table to the original, nonempty and unique header labels. Keys are in ascending order. |

Row numbers are integers from 1 through 1,048,576. At least one row precedes
the header or a Total row is present. Strict admission rejects unknown or
duplicate members, nulls, invalid row positions, and foreign field IDs.
The writer prunes headers for deleted fields. The footer follows the current
data rows after row edits. An explicit field display name takes precedence
over its source label on XLSX export.

The runtime derives this member from an XLSX import with rows above the header
or a recognized live Total. It changes presentation only. Omission preserves
the previous export behavior. A v3 manifest cannot carry the member.

## Clock and elapsed Number formats

The optional `number_format` object on a Number or Auto field or presentation
style adds this kind:

```json
{"decimals":0,"kind":{"type":"time","pattern":"hh:mm"},"thousands_separator":false}
```

The five patterns are `h:mm`, `hh:mm`, `hh:mm:ss`, `[h]:mm`, and
`[h]:mm:ss`. Member order is canonical as shown. Strict admission rejects
unknown patterns, unknown or missing members, nonzero decimals, and a
thousands separator. The time kind in any field or stored style requires v4.
Frozen v3 and direct `.ro/v2` reject the time kind. Existing Number formats
retain their canonical bytes.

Values and formula results remain Numbers in days. Display rounds to the
nearest minute or second. Clock hours wrap at 24, with two hour digits when
the pattern starts with `hh`. Elapsed hours can exceed 24 and negative elapsed
values display with a minus sign. Excel's 1900 date system can show `#####`
for negative time values. This difference is an XLSX fidelity finding for the
interop follow-up.

In time-formatted cells, entry accepts hour and two-digit minute components,
with optional two-digit seconds. Clock input accepts hours 0–23. Elapsed input
allows larger hours and an optional leading minus sign. A cell's format
overrides its column format for both entry and display.

## Portable package

The portable package uses `payload_format_version: 4` for this tree and
substitutes `tachiko.roproj/v4` in the payload hash domain. Its ZIP profile
and path list are inherited. V3 payloads retain their v3 hash domain and bytes.

## Authored A1 formula text

The optional `authored_formulas` manifest member follows `collection_order`
when that member exists. Its value is a nonempty compact JSON array of records
with the members `entity`, `field` and `text` in that order. Records are
strictly ordered by entity ID, then field ID. Each pair identifies a stored
formula cell. The text is its editable A1 body, without the leading `=`, and
contains at most 4,096 UTF-8 bytes.

The bound expression continues to determine calculation and dependencies.
The edit command accepts text only when it binds to that expression in the
revision-pinned grid. Work capitalizes function names and trims padding just
inside parentheses. Microsoft documents automatic function-name
capitalization in [Using functions and nested functions in Excel formulas](https://support.microsoft.com/en-us/excel/using-functions-and-nested-functions-in-excel-formulas).

Work may return a derived A1 rendering when the editable text is absent or
does not bind in the requested geometry. Structural edits that affect
referenced addresses or positional range membership remove the record in the
same revision. Undo of a cell clear, row insertion, or table deletion restores
the prior record. A v3 document opens with no authored records. Writers emit
v3 when no v4 construct is needed. Frozen v3 and direct-ro/v2 writers refuse
authored records with an unsupported-authored-formula error.

## Retained Excel formulas

Accepted on merge under [ADR-0050](../decisions/ADR-0050-additive-roproj-v4-window.md#retained-excel-formulas)
and the [#1426 decision](https://github.com/nurockplayer/tachiko-work/issues/1426#issuecomment-8125364745).
This contract specifies a target. Production requires separate Ready issues
with executable acceptance seeds for storage and integrity, import and history,
then the runtime API and reviewed kit before [Sheet #773](https://github.com/nurockplayer/tachiko-sheet/issues/773).

### Canonical representation and admission

The optional last member of `manifest.json` is `retained_excel_formulas`,
after `authored_formulas` if present. Omit it for zero records. The value is
a nonempty compact array in the pretty manifest, with the inherited final LF.
For an `orders` schema declaring Number field `total` and entity `row_1` of
that schema storing `{"kind":"number","value":10}` at `total`, the canonical
manifest with no other optional members is

```json
{
  "format": "tachiko.roproj",
  "format_version": 4,
  "document": {
    "id": "book",
    "title": "Orders"
  },
  "retained_excel_formulas": [{"entity":"row_1","field":"total","text":"IF(B2=\"\",\"\",B2*C2)"}]
}
```

Each record has exactly three required string members in the order shown.
`entity` and `field` are nonempty opaque EntityId and FieldId tokens. Sort
strictly by decoded unsigned UTF-8 bytes of entity ID, then field ID.
Reject nulls, empty arrays, missing, duplicate or extra members, malformed IDs,
empty text, duplicate pairs and noncanonical order. Never repair input.

Resolve the complete tree before publishing. The entity must exist and its
own schema must declare the field. Its `fields` map must contain a valid
stored Number, Text, Boolean or Date matching that declaration, including
those literal tags in Auto. A field found only on another schema, an absent
optional value, a Reference, a Formula even with a scalar result, or a pair
also in `authored_formulas` invalidates the entire tree. For example, moving
`total` to another schema or replacing the example's 10 with a bound formula
returning 10 while leaving the record in place must fail admission.

The record itself marks the editable scalar. Its `text` is the nonempty
decoded XLSX formula body before normalization, with no UI-added `=`.
Preserve case, whitespace, punctuation, quotes and Unicode exactly. Display
one prefixed `=` and the body as read-only plain text. This is a document
claim with no guarantee of authenticity or correctness. Never parse or bind
it as an expression, follow references, add dependencies, evaluate it or
emit an XLSX formula from it. Store no second result.

Apply existing host and [package bounds](portable-package-v1.md#bounds-and-untrusted-input).
Check counts, byte sizes including escaping and framing, and arithmetic
before allocation and publication. No new record-count, body or aggregate
quota applies. The authored A1 limit does not apply. Report resource refusal
with the exceeded resource and bound without quoting source text. Refuse the
whole operation without truncation, dropping records or publishing an
unmarked fallback.

Any record requires v4. Older representations, including frozen v3 and
direct-ro/v2, must refuse lossy writes and reject the member on read.
Legacy input and omission mean empty membership. Preserve existing version
selection and bytes when no records exist. Native save and
[portable transfer](portable-package-v1.md#retained-excel-formula-disclosure)
must preserve the current set independently of any import companion.

### Capture, edits and history

On both typed and working XLSX imports capture every confirmed
[`unsupported_formula_kept_value` cell under #624](https://github.com/nurockplayer/tachiko-work/issues/624)
with its final IDs before discarding row mappings or summarizing findings.
The first 100 historical findings and strict v2 import metadata remain
separate. Never infer membership from them, coordinates or equal values.
Missing or unusable caches and blocked external inputs stay blocked.
This leaves [#1425 on HOLD](https://github.com/nurockplayer/tachiko-work/pull/1425#issuecomment-8085408489).

| Event | Required state in the resulting revision |
| --- | --- |
| Sort, filter, hide, insert, reorder, move or edit unrelated cells while preserving (EntityId, SchemaId, FieldId) | Keep surviving sources and exact bodies. Never rebase historical addresses. |
| Reassign an entity to another schema | Atomically remove all former sources. Delete the old qualified entries and create the new entries unmarked, even for identical FieldId and scalar. |
| Commit a replacement, paste, clear, target field conversion or deletion of a cell, row, field or sheet | Remove affected records atomically with the command, even for equal-value writes. Copying a scalar confers no source on the destination. |
| Cancelled or failed command | Leave scalar and source unchanged. |
| Authorized Undo or Redo | Restore the selected revision's exact schema membership, scalars and sources, including across reassignment. |
| Recovery after lost confirmation | Load only the last confirmed state. |

Validate reassignment when applying the command. Reject implicit carryover
even though the manifest pair alone cannot show a schema change. The storage
encoding is unchanged. Independently admitted snapshots establish state only.
Do not infer a reassignment command or strip a restored source from them.

Diff and three-way merge treat a cell's scalar and optional source as one
unit. A source-only change is observable. Take a one-sided change intact.
Identical outcomes coalesce. Divergent changes conflict, including deletion
versus modification. Merge unrelated cells independently. Never attach one
side's source to the other side's replacement.
See [ADR-0051](../decisions/ADR-0051-retained-excel-source-evidence.md)
for the logical v2 evidence and review disclosure rules.

### Client projection and qualification

Work must expose bounded current pages in record order. Return schema,
entity and field IDs and exact body for each record, plus document occurrence,
revision, total and next cursor for the snapshot. Reject stale requests and
cursors across revisions or occurrences. Include hidden cells.

For 1, 101 and 300 confirmed results compare every ID, body and scalar
through import, native save and cold restart, then portable reopen in an
empty profile without a companion. Include the last row, an unmarked equal
scalar and another sheet. Exercise the lifecycle above, including 10 → 55 → 10
by manual entry (still unmarked), explicit 10 → 10, Undo and Redo. Check
source-only diff and conflicting edits, stale pages, the invalid inputs
above, existing limits exactly and one over, unchanged v3 goldens, refused
downgrade and the portable disclosure and privacy cases.
