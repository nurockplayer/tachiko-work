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
expression or presentation construct. The semantic migration is identity.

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
