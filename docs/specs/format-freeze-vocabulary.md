# Work 1.0 storage vocabulary

This is the [#579](https://github.com/nurockplayer/tachiko-work/issues/579)
inventory of the current reader vocabulary, based on Work main `4e2a9e23`.
The linked wire specifications define the complete shapes, ordering, limits
and admission rules. The issue tracks the remaining landings and freeze decision.

The [ADR-0046 revision window](../decisions/ADR-0046-pre-1-0-roproj-v3-revision-window.md)
allows its closed list of changes to v3 and the portable v3 payload before the
freeze, with construct-specific Accepted authority and canonical reader
fixtures. Valid older v3 and portable v1-over-v3 bytes stay readable and retain
their hashes. Older binaries may refuse newer constructs. Sheet's rollback
boundary is its exact Work pin. Once #579 freezes v3 and direct-ro/v2, a new
persisted construct requires a new representation version, version-level
admission and a migration under
[ADR-0017](../decisions/ADR-0017-versioned-storage-and-canonical-representation.md).

## Shared bound expressions

Both current document codecs admit `number`, `reference`,
`same_row_reference`, `anchored_reference`, `anchored_same_row_reference`,
`column_total`, `column_aggregate`, `add`, `subtract`, `multiply`,
`divide`, `minimum`, `maximum`, `compare`, `if`, `if_error`, `and`,
`or`, `not`, `is_blank`, `abs`, `round`, `round_up` and `round_down`.
Anchored references retain the corresponding reference arguments and preserve
the column anchor. The aggregate tags are `average`, `count`, `minimum` and
`maximum`. Comparison operators are `=`, `<>`, `<`, `<=`, `>` and `>=`.

## Editable `.roproj/v3`

| Wire boundary | Admitted vocabulary |
|---|---|
| Tree | `manifest.json`, `schemas.json`, `definitions.json`, all sixteen `entities/{0..f}.jsonl` shards and optional nonempty `presentation.jsonl` last. |
| Manifest | `format: "tachiko.roproj"`, `format_version: 3`, `document {id, title}`, optional nondefault `collection_order` of stable schema IDs. |
| Schemas | `id`, `key`, optional `display_name`, optional `headerless:true`, optional `field_order`, `fields`. Field definitions have `id`, `key`, optional `display_name`, `field_type`, `required`, `constraint`, optional `number_format` and optional `date_format`. |
| Field types and constraints | `auto`, `number`, `text`, `boolean`, `date`, `reference`. Constraints are `none`, `text_literal_set` and `number_inclusive_range`. Auto fields are optional and unconstrained. |
| Entities and values | `id`, `key`, `schema`, optional `rank`, `fields`. Value kinds are `number`, `text`, `boolean`, `date`, `reference` and `formula`. Auto permits all these except references. Blank is omission. Readers recalculate tagged formula results and errors on reopen. |
| Additional expressions | `column_conditional` (`sum`, `average`, `count`), `lookup`, `date_part` (`year`, `month`, `day`), `weekday`, `days` and `deleted_reference`. |
| Definitions | The inherited keyed-grouped-sum records with stable-ID `orders` and `products` bindings. |
| Display formats | Number format has `decimals`, `kind` (`plain`, `percent` or `currency` with `code`) and `thousands_separator`. Date fields admit `iso`, `mdy`, `dmy`, `ymd_slash`, `ymd_cjk`, `month_day_year` and `day_month_year`. Column date formats on Auto still fail semantic admission. |
| Presentation | `style`, `table`, `rule`, `cell` records. Styles carry bold, italic, fill (including cell-only `false`), text color, alignment, wrap, borders and number/date display. Tables carry title, footer, column styles and widths, hidden rows and hidden fields. Rules carry a stable ID, schema, rank, fields, condition and style ID. Cell bindings use entity and field IDs. Title, footer and rules are readable stored records, with product authoring tracked separately. |

See the [v3 DTOs](roproj-format-v3.md) and the [v3 tree](roproj-layout-v3.md).
The positive corpus includes a pre-window tree with nonempty definitions and
a current tree with all expression tags, Auto values, row ranks, worksheet
order and the optional presentation member. Admission rejects unknown paths,
members and discriminators, including the pending expression forms tracked on
#579. The reader requires canonical tree bytes.

## Editable `.roproj/v4`

The [v4 DTO delta](roproj-format-v4.md) inherits the v3 tree. Its manifest
version is 4. Writers use v3 for documents that fit the frozen vocabulary
and v4 when any v4 construct is required, including
[retained Excel formulas](roproj-format-v4.md#retained-excel-formulas).

## Direct `.ro` JSON v2

The root has `format_version: 2`, `id`, `title`, `schemas` and `entities`.
Schemas have `id`, `key`, optional `field_order` and `fields`. Fields
have `id`, `key`, `field_type`, `required` and optional `number_format`.
Entities have `id`, `key`, `schema` and `fields`. Field types and value
kinds use the v3 lists above with Auto excluded. The bound expression set is
the shared list above. The [direct-ro/v2 spec](ro-format-v2.md) defines the
direct JSON reader, its canonical writer, and explicit handling of legacy
direct-ro/v1 input. Direct JSON accepts noncanonical spacing and rejects
unknown members and tags. Writers refuse semantic state outside their
representable vocabulary.

## Portable `.ro` package v1

The [portable package spec](portable-package-v1.md) defines a canonical ZIP32
container. Its first entry, `package.json`, has `format`, `format_version`,
`payload_format`, `payload_format_version` and `payload_root_sha256`.
The profile is `tachiko.portable-package/v1` over `tachiko.roproj/v3` or
`tachiko.roproj/v4`, with a version-specific payload hash domain.
The remaining entries carry the canonical tree verbatim under `payload/`, in
tree order. The two admitted shapes contain 20 or 21 entries, according to
whether the optional presentation file is present. An unknown construct in a
verified payload still fails storage admission.

## Reader corpus and capacity evidence

The [format freeze fixtures](../../crates/storage/tests/fixtures/format-freeze)
extend the older checked-in direct JSON and
[portable v1-over-v3 goldens](../research/fixtures/issue-519-portable-package-v1-v3).
The `roproj_v3_acceptance`, `portable_package_v3_acceptance` and
`direct_json_envelope` suites check compatibility, byte preservation and typed
refusal. Extend the corpus for subsequent admitted landings before the freeze.

- The 10,000-row windowed edit profile includes 10,000 formulas and separate
  fan-out and cold re-query cases. [Work #678 Stage 7](https://github.com/nurockplayer/tachiko-work/issues/678#issuecomment-6725397082)
- The native formula-table paired run measured 785 ms open, 49.3 ms edit p95
  and 358 ms clear-10k. [Work #809 benchmark](https://github.com/nurockplayer/tachiko-work/issues/809#issuecomment-7048145107)
- Stage 5c formula-bearing XLSX qualification records the lead's acceptance of
  the cold WASM inspect miss. The release audit still tracks the final
  consumer gate. [Work #678 Stage 5c](https://github.com/nurockplayer/tachiko-work/issues/678#issuecomment-7186600582) · [Sheet release audit](https://github.com/nurockplayer/tachiko-sheet/issues/292#issuecomment-7259774491)
