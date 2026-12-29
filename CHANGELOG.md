# Changelog

All notable changes to Tachiko Work are documented in this file.

## Unreleased

- Require Query on the whole document, for every operation family in the
  request, to propose any v1 change or any v2 change other than setting or
  clearing cell values. This applies to all documents, so a refusal no longer
  reveals that a document has retained Excel formulas (#1438).
- Refuse to publish a batch whose only net effect is removing retained Excel
  formulas when the executor may not read any of the affected cells (#1438).
- Preserve original Excel formula text on stored scalar cells in native v4
  and portable package bytes. Refuse edits, merges and portable file export
  until those operations can preserve or disclose the text safely (#1428).
- Keep mixed XLSX imports within the reply limit when an Auto promotion finding would make the fallback too large (#1385).
- Keep empty table totals consistent after XLSX recalculation (#1151).
- Disclose in Prepare XLSX, in one finding, negative elapsed times that Excel
  will show as `#####`, including generated footers written with an elapsed
  format (#1252, #1380).
- Preserve `xl/styles.xml` byte for byte when an added worksheet can reuse an existing Normal-looking General format on XLSX Save in place (#1378).
- Keep column names when reopening a titled native table with multiple columns exported to XLSX (#1389).
- Stop counting rows above a user-selected XLSX header toward the formula-sheet row limit on import (#1257).
- Keep Excel's cached value when `%` follows a parenthesized one-cell defined name in an XLSX formula, so the workbook still opens (#1373).
- Report whether `render_a1_formula` returned stored authored A1 text or generated A1 text (tachiko-sheet#693).
- Report the same A1 error code and highlighted span when an invalid formula is typed over an existing value in a headerless grid as when it is typed into an empty cell (#1370).
- Re-edit A1 formulas and type them over existing values in headerless grids, with Undo restoring the previous cell contents (#1324).
- Report a merge v2 positional-order conflict when separate schema and rank edits move a row into an edited formula's finite lookup span (#1354).
- Copy formulas into existing Auto cells, including text references, cross-sheet references, and XLOOKUP (#1353).
- Use workbook defaults for font, fill, and border disabled by Normal on worksheets added during XLSX Save in place (#1363).
- Report a merge v2 positional-order conflict when one branch duplicates a range aggregate and the other reorders its rows (#1337).
- Report a merge v2 positional-order conflict when one branch edits a formula
  that reads a finite lookup span and the other reorders rows inside that span (#1339).
- Share a lookup index across formulas that read the same finite row span
  during recalculation (#1258).
- Replace forbidden characters in imported CSV worksheet names with underscores
  so filenames and explicit names no longer prevent those CSV files from opening (#1338).
- Report unexpected XLSX Auto column round-trip errors when the workbook opens with Text columns instead (#1198).
- Request workbook-wide recalculation after appending to an Excel table in
  a multi-sheet workbook. Save in place offers Save a copy when a trailing
  summary, calculated table column, table sort state, or invalid merged range
  makes the append unsafe (#1340).
- Extend Excel tables and their filters when rows are appended directly below
  a table without totals and the XLSX is saved in place (#1158).
- Reject shifted nonnumeric dependencies when copying formulas into
  unallocated cells (#1333).
- Report a positional-order conflict when one branch changes row order and the
  other adds or edits a finite lookup against that order (#1258).
- Name imported CSV worksheets from an explicit name or the source filename
  when the caller supplies one (#1154).
- Save added worksheets in place in an opened XLSX while preserving untouched
  package parts (#1152).
- Keep plain numbers on added worksheets when saving into an XLSX whose
  default cell format is a date or another non-General format (#1331).
- Keep added worksheets visually plain when saving in place to an XLSX with
  styled General formats (#1346).
- Keep the template's Normal look on added worksheets when saving an XLSX in place (#1351).
- Open XLSX formulas that use static workbook names as live references and
  disclose unused or unrepresentable names (#1318).
- Open XLSX formulas with sheet-qualified defined names as live references when
  representable. Otherwise, keep Excel's cached value and report the fidelity
  loss (#1330).
- Open XLSX formulas that use explicit one-cell named ranges in scalar arithmetic as live formulas (#1325).
- Restore stored authored formula text when undoing a cell clear, row
  insertion, or table deletion. Document merge preserves the stored text for
  the selected formula (#1259).
- Enter or paste A1 formulas into empty cells of a blank workbook, including
  positions that need new rows and columns. One Undo reverses the entire edit
  (#944).
- Open, edit, save as a Work project, and export a headered XLSX list with up to
  20,000 data rows in one formula-free table without a live summary footer.
  Ordinary XLSX inspection reports XML element exhaustion as a capacity refusal
  so the client can try working size.
- Distribute the experimental browser core-kit as immutable, checksummed
  snapshots for qualified main commit SHAs.
- Include the experimental browser core-kit and its SHA-256 checksum in
  versioned release drafts alongside the native archives.
- Open and export XLSX timesheets with clock and elapsed formats, numeric time
  serials, and live arithmetic formulas (#1228).
- Open XLSX sales reports with live scalar XLOOKUP formulas and typed DATE
  results from Excel serial caches (#1317).

- Display and enter clock times and elapsed hours in Number or Auto cells with
  Work's browser kit. Values remain numeric day fractions and the formats save
  in `.roproj/v4`.

- Open XLSX title blocks followed by a blank separator and a complete header,
  including quotations and invoices with live totals (#814).
- Recognize invoice metadata above an XLSX header. Save in place preserves the
  metadata, and Prepare XLSX discloses its omission (#1223).
- Open XLSX grids with legacy cell notes or embedded charts. Save in place
  preserves their original parts, and Prepare XLSX discloses their omission.

- Sort the stored rows of a table by one or more columns and undo the sort in
  one step. A filtered sort leaves hidden rows in their original positions.
  Positional formulas recalculate over the same bounds in the new order.

- Sort table views on Auto columns. Formula errors are nonblank and can be
  filtered by their display codes (#1204).

- Typed formulas can use SUM, AVERAGE, COUNT, MIN and MAX over a vertical
  partial range. Formulas follow stored rows across insertions and deletions
  and survive native save and reopen.
- Import and export same-sheet partial vertical SUM, AVERAGE, COUNT, MIN and
  MAX formulas in XLSX. Export writes current worksheet addresses and
  calculated values. Empty positional ranges use Excel's results, including a
  zero for MIN and MAX after clearing the last number in the range (#814).
- Use the browser client kit's `autoSum` operation to write live SUM formulas
  below a contiguous selection of stored rows and undo them in one step (#814).

- Keep original value types in mixed XLSX columns selected as Auto when the
  live formulas and totals can be preserved, so ordinary edits can save in
  place (#1196).
- Keep XLSX titles, spacer rows, original headers, and live totals when a
  standalone `.ro` project is reopened and exported to XLSX (#1194).
- Replace Text and Date formulas with plain values and restore them with Undo
  (#1189).
- Preserve the opened XLSX when saving edits to blank cells, appended rows,
  and cleared values in place (#978).
- Type text-returning `IF`, `TEXT`, and `DATE` formulas. Save them in
  `.roproj/v4` or a portable package with a v4 payload and keep live
  Excel-equivalent formulas and their cached results on XLSX export.
- Pack, unpack, and compare typed-formula `.roproj/v4` projects through the
  CLI. Spreadsheet import reports a formula type mismatch when the selected
  column type cannot hold a formula's cached result (#1177).
- Keep finite exact-match VLOOKUP, XLOOKUP and INDEX/MATCH ranges positional
  across row edits and Undo. Their bounds survive .roproj/v4 and supported
  lookups reopen live from XLSX (Work #1133, Sheet #693).
- Keep exact-match lookup formulas in XLSX when Excel can reproduce the
  cached result, including Sheet N16's missing-key `#N/A`.

## [1.0.0] - 2026-11-30

Work 1.0 supports blank headerless workbooks with sparse edits, first-row header
promotion and tagged Auto formula results. Saved projects recalculate formulas on
reopen. The release also preserves cell formatting when creating a table from a
range (#989), preserves supported Auto lookup results in XLSX with a disclosed
cached-value export where needed (#1000), and improves working-size formula load
and reads after editing in the browser runtime (#1079).

### Migration and compatibility

- Existing valid canonical `.roproj/v3` trees, portable `.ro` v1 packages over
  v3, and direct `.ro` JSON v2 files within their supported vocabulary require
  no conversion. Use portable `.ro` or `.roproj/v3` for Auto columns and other
  state that direct JSON v2 cannot represent. Older Work builds can refuse files
  that use constructs added during the pre-1.0 window. For a Sheet rollback,
  use the exact previous Work pin and keep a copy of the project from before it
  was saved with the newer version. See the
  [storage vocabulary and compatibility corpus](docs/specs/format-freeze-vocabulary.md)
  for the version boundary and typed refusals (#579).

### Known limitations

- The remaining Auto work in #668 slices 6–10 is deferred to 1.1. It covers
  mixed-value aggregates, view totals, Find and sort, durable positional ranges
  and reads, A1 ranges that extend into unallocated rows, mixed/formula XLSX
  import as Auto and export-difference reporting, and Auto-to-declared retype
  preview and commit. Raw A1 formula authoring into an unallocated target
  also moves to 1.1 (#944).
- Formula export still refuses some deleted-reference LOOKUP keys and
  SUMIF/COUNTIF criteria (#1038). A Number formula that depends on a cell with
  `#REF!` blocks XLSX export during preflight (#1088). Resolve the broken
  reference before exporting an affected workbook.
- Copying formulas into unallocated rows or columns (#983) and Cut → Paste
  Values into unused cells (#1045) are outside the supported paths. AutoSum over
  a selected range remains open (#814).
- Bound Text, Boolean and Date literals and `TODAY()` remain outside the stored
  expression vocabulary. Column-level date formats require Date fields.
  Individual Auto cells can use date display styles.
- Footer and title records and conditional-formatting rules are readable stored
  shapes. Footer/title and merged-cell authoring are outside 1.0, and
  conditional-formatting UI and interoperability remain limited. Edited cell
  styles in legacy TextCapacity imports can be refused on XLSX save/reopen (#939).
- Cold WASM XLSX inspection missed its capacity target in the formula-bearing
  Stage 5c profile (#932).

### Changes since 0.1.0

- Reopen and resubmit formulas containing `#REF!` after a row deletion, with
  or without edits. Supported XLSX exports retain the typed cached `#REF!`
  error, and reimport restores the live formula. If a Number-selected column
  contains one of these formulas, import uses Auto and records the conversion
  in the import ledger (#1019).

- Cut and paste into unallocated worksheet space with `moveCellsAt`. Work
  allocates the destination and moves the cells in one Undo step (#1013).

- Reopen a live XLSX import at working size before editing while keeping its
  formatting and overwrite proof (#1012).

- Deleting a row referenced by an Auto formula keeps the formula and shows
  `#REF!`. Save and XLSX export preserve the error, and one Undo restores
  the row and the original formula (#979).

- Publish exact lookup misses as `#N/A` in Auto cells. Native XLSX export
  keeps worksheet formulas with their typed cached errors (#979).

- Create a table from a selected rectangle with `rangeToTable`. Choose whether
  the first row supplies headers and keep formulas live. The new table has one
  Undo step and retains its identities on save and reopen (#964).

- Expose per-collection cell-styling eligibility in full and windowed browser
  client table projections so Sheet can enable formatting from the same rule
  the styling commands use (#965, Sheet #586).

- Insert multiple blank rows before a stable row ID with the optional
  `insert_row` count. The batch uses one revision and one Undo step (#975).

- Reduce XLSX inspect and import allocations by borrowing XML text and
  attributes, releasing the decoded source before rebuilding the export proof,
  and limiting reply-buffer growth (#932, part of #678 Stage 5c; MVP item 7).

- Set plain, currency or percent number formats on a cell range with
  `setCellStyleRange`. The range uses one Undo step, and numeric formats
  survive project saves and XLSX round trips (#955).

- Cover the WASM XLSX reservation ceiling and 256 MiB inspect/import budget in
  the browser carrier capacity boundary job (#933).

- Copy worksheets to a destination index with `duplicateCollection`. One
  Undo removes the copy and restores worksheet order. Saves and XLSX round
  trips retain the order, and imported workbook metadata follows it (#953).

- Move worksheets with `moveCollection`, with one-step Undo and Redo.
  V3 and portable `.ro` saves and XLSX round trips retain worksheet order.
  V3 emits the order only when it differs from stable Schema ID order (#953).

- Evaluate formulas in Auto cells, including blank workbooks. Publish tagged
  results and per-cell calculation errors, restore prior cells with one Undo,
  and recalculate saved formulas when reopening v3 or portable `.ro` (#949).

- Formula calculations retain Date results for Date references and whole-day
  addition and subtraction, and publish their Date tag to browser clients (#860).
  Date differences compose with numeric functions; impact previews, field
  explanations, native-table row authoring and CSV/XLSX export retain calculated Dates.

- Add `set_cell_style_range` for compact formatting requests over stored rows
  and selected fields, with one Undo/Redo step for the whole range (#922).

- Preserve A1 column anchors in formula editing, sideways copy, and XLSX export.
  Rendering shows a relative column for legacy fixed-row references (#921).

- Translate and render headerless A1 formulas with row 1 as the first data row.
  Add `render_a1_formula` and atomic `paste_cells_at`: positional block paste
  allocates sparse rows and generated Auto columns like `write_cell_at`, with
  one publication and Undo/Redo step (#936; Part of #668).

- Reduce XLSX open serialization passes and temporary source buffers, and reuse
  the WASM spreadsheet reply arena without changing payloads or byte limits
  (Part of #678 5e; MVP item 7). Compact private XML attributes and small child
  lists to reduce parser allocation and repeat-inspection memory growth; avoid
  cloning unchanged import documents and promoting empty column presentation.
- Generate unique column display names for positional writes after column
  deletion, preserving surviving names and using deterministic suffixes (#919).
- Promote the first stored data row of a headerless table with
  `promote_first_row_to_headers`. Headings retain field identities and types;
  blank and duplicate labels receive reported deterministic generated names.
  Promotion is one Undo/Redo step and survives v3 and portable `.ro` reopen
  (#924, #668 PR4).
- `write_cell_at` accepts distant stored positions without a request change.
  Intervening rows and generated Auto columns have empty optional cells;
  the write and all created structure Undo/Redo together and survive v3/portable
  `.ro` reopen. Working-size row/field limits refuse atomically (#923, #668 PR3).

- Reuse the last inspected XLSX's decoded source for an identical import in
  native and browser hosts. Match bytes, import options and capacity profile;
  release the single retained source on import, the next inspect or close (#678 5d).
- Shift same-row formula references during sideways copy/fill when relative columns are enabled (#901).
- Reduce repeated XLSX semantic-admission and representation-proof work without
  changing import refusals, formula results or exported bytes (#678 5d).
- Reduce XLSX source XML parsing and tree destruction costs by sharing element
  names and namespace URIs and updating namespace scopes only at declarations
  (Part of #678 5d).

- Add `setCellStyle` for rectangular record/field selections: set or toggle bold
  and italic, set or clear fill, and Undo/Redo each call as one presentation-only
  revision. Native and imported table/window rows share resolved style projections;
  styles follow record identity and survive v3/portable `.ro` save and reopen.
  Border editing supports per-side, outline and all borders, set or clear, in
  the same call (#889, #815 slice 2). XLSX exports of native tables and imported
  workbooks write edited bold, italic, fill and exact border sides.
- Qualify lossless SpreadsheetML Text escaping across every XLSX export
  profile, including literal `_xHHHH_`, `_x005F_` and partial prefixes. Protect
  prefixes completed by CR encoding; shared and inline imports decode once
  and retain located refusals for unsupported decoded Text (#547).
- Blank headerless workbooks expose `new_blank_workbook` and `write_cell_at`.
  First and adjacent writes create optional Auto columns and rows atomically,
  with generated Column A/B labels, tagged values and one Undo step. Headerless
  schema state, labels and cells survive v3/portable `.ro` save/reopen and v2
  delta/merge; distant writes and Auto formulas remain explicitly refused
  (#899, #668 PR2).
- Imported project, v3 and portable `.ro` exports accept optional host import
  metadata, preserving host worksheet names and column presentation in their
  companion and on reopen. Worksheet lifecycle changes retain runtime authority;
  exports without host metadata keep their existing behavior (#895).
- Auto row and column initializers retain implied currency, percent and date
  formats through Undo/Redo, v3 and portable `.ro` saves. Windows, distinct
  values and display filters resolve those per-cell formats; mixed value and
  presentation edits publish every changed cell (#896, #897).
- Auto scalar columns accept classifier-backed edits and paste with lossless
  Number/Text/Date/Boolean tags, optional blanks and distinct empty Text.
  Implied per-cell formats, Undo/Redo, v3 and portable `.ro` preserve values and
  tags. Browser protocol, worker client and WASM bridge expose Auto input;
  delta/conflict v2 preserve it and frozen writers refuse it (#887, #668 PR1).

- Resident project inspection (`inspectCurrentProject`) recovers the current
  imported worksheet mapping after a lost lifecycle or Undo/Redo reply, so
  callers can export without reopening. The optional mapping is omitted for
  untouched imports and non-imported projects; existing replies stay unchanged
  (#870).

- Imported workbook project and portable `.ro` exports return an
  `import_metadata` companion. Imported-project open accepts that companion
  with `.ro` bytes, retaining sheet names, source order and XLSX export after
  add/rename/delete. CORE package bytes stay unchanged; standalone CORE-only
  open still requires the companion for import fidelity (#869, ADR-0042 fallback).

- Selection statistics accept compact inclusive stored-row ranges crossed with
  field lists, preserving per-cell results while avoiding per-cell request bytes
  for large selections (#839).

- Native tables accept `insert_row.position` with a before/after row identity.
  Inserts, rank allocation and rebalancing publish as one Undo/Redo step,
  preserving exact prior optional ranks. Append and paste-created rows stay
  last in ranked collections; unranked collections retain their existing
  EntityId order and save/export bytes without writing ranks (#873).

- Optional row ranks round-trip through .roproj/v3 and complete v2 delta/merge
  evidence. Designer runtime rows, windows, locate, Find, paste/copy and XLSX/CSV
  exports follow rank order, with canonical totals and identity-bound styles.
  Unranked imported/Tracker/Budget exports preserve their existing order and bytes.
  TextCapacity import metadata must cover all row identities in stored order;
  unranked row-order refusals remain unchanged.
  Frozen writers and v1 history refuse ranked state (#871, #872). Positional
  expressions remain pending.

- Imported worksheet add, rename, delete and Undo/Redo publish the updated
  client-held import mapping. Added sheets stay last on reopen with that mapping
  and in XLSX export; stale export mappings are refused (#859).

- Compact explicit XLSX header prefixes with accurate data-row refusals, keep worksheet finding keys intact, and export all seven TextCapacity Date formats including blanks (#819, #831, #782).
- Preserve XLSX import formula caches for selected-type conflicts and non-English date patterns, export English month names with an explicit locale, disclose width rounding/clamping, and reject non-Boolean presentation rules (#802, #785, #782, #784, #724).

### Added

- Browser-client calculated outcomes carry an optional tagged `result` for
  non-Number outcomes; absent means Number (#842).

- Add atomic `move_cells` for Cut → Paste as one revision and one Undo/Redo step, preserving formula dependencies (#813).

- Add revision-bound selection statistics over resident cells for status bars (#811).

- Working-size XLSX and CSV export supports 10,000 rows for imported
  workbooks and native Tracker, Budget and tables, with typed capacity refusals.

- A column's alignment, wrapping and width are set through the kit
  (`setColumnAlignment`, `setColumnWrap`, `setColumnWidth`), each undoable on
  its own, and table windows report them per column.

- Working-size XLSX and CSV imports admit up to 10,000 data rows and
  100,000 populated cells, with typed capacity refusals. Supported date
  formats on blank Date cells survive import and export.
- A1 entry and XLSX import accept exact `VLOOKUP`, `XLOOKUP`, and
  `INDEX`/`MATCH` over whole table columns with Number results. XLSX export
  writes literal `INDEX`/`MATCH`, with `IFNA` for a missing-key fallback;
  incompatible source formulas keep Excel's cached value with a finding.

- Formula engine supports `YEAR`, `MONTH`, `DAY`, `WEEKDAY`, and `DAYS` on
  Date field references, with Gregorian day differences and `.roproj/v3`
  persistence. A1 and XLSX support follow separately; `TODAY()` is deferred.
- Add exact Number-result `LOOKUP` formulas with typed case-insensitive keys,
  first-row selection, lazy missing-key fallback and a shared per-pass index;
  persist the node in `.roproj/v3` while frozen and direct formats refuse it.
- `IFERROR(value, fallback)` catches own-expression runtime failures with a lazy
  Number fallback across formula authoring, canonical v3/direct v2 persistence,
  A1 entry and XLSX import/export. Upstream failures retain existing refusal
  behavior pending ADR-0047 per-cell publication in 1.1.

- Formula authoring and XLSX interoperability support `ABS`, `ROUNDUP` and
  `ROUNDDOWN`, including decimal-directed rounding and canonical persistence.

- XLSX imports promote supported date formats, alignment, wrapping and column
  widths into editable presentation while preserving other source styles.

- Conditional aggregates (Work #681): `SUMIFS`, `COUNTIFS` and `AVERAGEIFS`
  sum, count or average one Number column over the rows that satisfy up to
  sixteen column criteria; `SUMIF` and `COUNTIF` are their shorter spellings.
  Criterion text follows Excel's rules (operators, case-insensitive Text,
  `*`/`?`/`~` wildcards, numbers, dates, yes/no, blank tests) and is usually
  read from a Text cell, so editing that cell updates the projection. Written
  string literals are limited to numbers and blank tests until stored text is
  accepted; any other written criterion refuses with a message asking for a
  cell reference. `.roproj/v3` stores the comparison and an optional value
  expression, while `.roproj/v1`/`v2` and direct `.ro/v2` refuse the form.
  `translateA1Formula` and XLSX import and export carry these formulas over
  whole columns. A written text, date or yes/no criterion refuses in A1 entry
  with `unsupported_criterion` and keeps Excel's last value on import.

- A native column changes type as one operation (Work #660): the experimental
  client's `changeColumnType` and the `change_column_type` tracker command
  convert every stored value of one scalar column to Text, Number, Boolean or
  Date as one revision-pinned publication and one undo step. The definition
  keeps its ID, key, display name and requiredness, keeps `number_format` only
  when the new type is Number, and resets its constraint; an empty Text cell
  becomes blank in an optional column and refuses in a required one. Any value
  that cannot convert, a formula cell, or a column a surviving formula reads
  refuses the whole command with no change.

- Experimental kit: read-only `translateA1Formula` converts explicit grid A1 formulas, discloses changed reference/range semantics, and dry-run checks types and cycles.

- XLSX cell Text and headers decode SpreadsheetML `_xHHHH_` escapes in one
  pass, including UTF-16 surrogate pairs; invalid decoded Text is refused with
  its cell location, including formula caches and large imports. All XLSX
  writers encode literal escape prefixes and carriage
  returns. Shared and TextCapacity imports now admit literal patterns at every
  supported row count; CSV Text stays literal. Worksheet names are read literally
  on import and retain their XLSX escape-pattern refusal (Work #637).

- Over-limit XLSX/CSV imports return typed `capacity_exceeded` errors naming
  the source sheet, attempted count and maximum. Workbook-wide limits omit the
  sheet; early parser refusals say "at least". The whole workbook is refused (#638).

- XLSX/CSV import and round-trip export admit 32 sheets, 32 columns and 128 data
  rows per sheet, within 1,024 total rows (Work #635). CSV stays one sheet; the
  restricted Text-capacity exception and byte/ZIP/formula bounds are unchanged.

- Imports over 64 rows can select Date and Yes/No columns (Work #610): the
  large-import profile admits them with the existing conversion rules
  (`YYYY-MM-DD`, `true`/`false`, blanks stay absent), keeps its row, column,
  cell and byte limits, and writes XLSX dates with a `yyyy-mm-dd` format so
  spreadsheet apps show them as dates.

- Optional Date and Boolean fields are native: a field can be declared optional
  when creating a table or adding a column, rows can be inserted with blanks,
  values can be cleared, and requiredness can change (strengthening refuses
  while blanks exist), with the same rules as optional Text and Number fields.
  Blank stays distinct from `false` and from any date; formulas stay strict.
  Imports with optional Date and Boolean columns project as native tables.
  No storage-format change (ADR-0045 amendment, Work #598).

- `queryColumnTotals` sums Number columns over the entity ids a caller names,
  so a filtered view can total exactly the rows it shows. The request is
  revision-pinned, takes unique ids of the collection only and is summed in
  collection order; naming every entity gives the whole-collection footer.
  Unknown, duplicate or foreign ids refuse with no change.

- `queryGroupTotals` sums Number columns grouped by one or two Text, Date or
  Yes/No columns over the rows a scope names (`all`, `entities` or `except`).
  Text keys match exactly, so case and empty text form their own groups; each
  dimension has one blank group, sorted last, and groups are ordered by key
  ascending. A group counts rows with blank measures but skips their cells, and
  an unavailable contributor nulls the total rather than leaving a partial sum.
  At most 200 groups and a 64 KiB reply refuse with a typed error and no change.

- `duplicateCollection` accepts optional `columnNames`, keyed by source field
  ID, so a copy's columns can carry their own names in the same command. The
  names are validated before publication and undo with the copy as one step.
  Imported CSV and XLSX tables can be copied with their header names. Without
  `columnNames` the copy is unchanged.

- Columns can be reordered with `moveColumn`. The order is durable document
  state: it is saved, undone and redone, diffed and merged, and used by table
  projections and exports. A new column is appended last. Format-free documents
  keep their bytes; frozen v1/v2 project exports and the frozen merge and diff
  contracts refuse a reordered document with a typed error.

- Column formulas support `:average`, `:count`, `:min`, and `:max` over Number columns, with typed empty-aggregate failures.

- The browser runtime reports workbook-wide capacity usage and effective limits
  through `queryCapacity`. Candidate admissions now share accounting and return
  a typed `capacity_exceeded` refusal without publishing changes. Existing
  document limits and the Text/Number capacity exception remain unchanged.
- Number columns can store a display format with 0–10 decimal places, optional
  grouping, plain/currency/percent presentation, and revision-pinned set/clear
  with Undo/Redo. Table projections, collection copies, explicit v3 saves and
  direct `.ro/v2` preserve it; format-free document bytes stay unchanged.
  Frozen project exports refuse formats with a typed error. XLSX writes an
  equivalent column format and imports exact uniform formats; CSV retains raw
  values and reports omitted formatting. Existing merge contracts explicitly
  refuse formatted documents rather than dropping display metadata.

### Fixed

- Clearing a fill inherited from an imported spreadsheet stays cleared after save and reopen and in XLSX exports (#1041).

- Natural view sort ties now defer to later sort keys before original text bytes (#699).

- Whole-column formula imports share column dependencies and numeric admission scans, keeping repeated totals within working-size capacity (#678).

- Import fidelity ledgers retain the first 100 findings per code and sheet with exact summaries, keeping working-size imports within the reply budget (#678).
- Fidelity ledger caps keep worksheets whose names contain `!` apart, so each such sheet keeps its own first 100 findings and exact summary; row- and column-level findings (such as hidden rows) count toward their sheet's cap (#828).
- XLSX row capacity counts data after skipping title/header offsets and an
  excluded trailing summary row, while still refusing distant rows before allocation.

- Imported binary MIN/MAX formulas skip blank optional Number references as
  Excel does, including after cell edits (#633). Native XLSX exports report
  formulas written only for collections that actually export a formula.

- XLSX exports of tables up to 64 rows write unformatted Number cells with
  the built-in General format (`numFmtId="0"`) instead of a custom
  `formatCode="General"`, which Apple Numbers showed as a whole number (1.5
  as 2). Older exports with the custom General still read as the default
  format (#615).
- A formula whose result falls outside its column's constraint, or makes a
  dependent formula field do so, is refused with the typed
  `field_constraint_violation` (`constraint_failure` names the field, the
  constraint and the offending row count) instead of a generic lifecycle
  failure (#578). The update is still refused atomically.

- Capacity metadata acceptance now states the imported export name policy:
  CSV round-trips quoted Unicode/XML-sensitive headers despite an un-emitted
  worksheet name containing controls; XLSX refuses that name with a located
  finding and unchanged state. XLSX positive round trips use an Excel-valid
  Unicode/XML-sensitive name. Promoted Worker probes and independent XML
  expectations agree; runtime behavior and other capacity assertions are unchanged.

- Imported-metadata export now selects its output scope before reconstruction:
  CSV checks and emits only the selected sheet's scalar values and headers;
  unrelated content and omitted XLSX presentation cannot block it. XLSX uses the
  shared native compatibility inventory for every emitted element, including
  formula numeric literals independently of cached results, reference/worksheet
  names, number-format conditions, styles and widths. Previously unfaithful
  worksheet names, subnormal literals/conditions, oversized format codes, excess
  style resources and widths Excel would quantize now refuse the whole file with
  located findings. Precision disclosures share one bounded location budget.
  Number-format attribute whitespace is encoded faithfully; supported untouched
  cells/formulas/styles retain their semantics and presentation. The imported
  part of #547 now covers every emitted text surface; general writer escaping,
  Tracker/Budget and reader work remain open.

- Imported-metadata XLSX exports check every emitted cell against the shared
  Excel compatibility policy, including untouched Text: refuse literal `_xHHHH_`,
  XML-illegal characters, Text over 32,767 UTF-16 units or 253 line feeds,
  nonzero subnormal Numbers and out-of-range Dates; disclose precision above
  15 digits. Supported cells, formulas and styles stay unchanged, and CSV retains
  its existing lexical behavior. These checks close previously unfaithful or
  undisclosed imported-cell output; shared writer/reader and Tracker/Budget work
  remains under #547. Foreign current field/entity mappings now refuse rather
  than becoming tombstones, and header mappings disclose requested/output
  differences even when collision allocation returns to the historical header.

- Imported CSV/XLSX tables that qualify structurally for native authoring now
  export current renamed headers, appended rows/columns and removed structure,
  including blanks, Undo and v3/package reopen with retained import metadata.
  Existing output limits refuse the whole file with located typed findings;
  surviving cell styles and stable formula references are retained.

### Added

- Number formulas now support IF, exact Number comparisons, AND/OR/NOT,
  ROUND (literal precision 0..=10, half away from zero), percent literals, and
  ISBLANK. IF evaluates only the selected branch while tracking dependencies in
  both branches. Absent optional Number inputs calculate as zero without
  filling the stored cell; non-Number numeric operands still fail. The new
  expressions survive canonical v3/direct-ro v2 saves, formula copy, collection
  duplication, history, and XLSX formula export. Frozen project v1/v2 writers
  refuse the new operations.
- Formulas now read column totals with `[schema.field:total]`. A total names a
  column identity rather than rows, so row churn and key renames never retarget
  it; blank cells are skipped, an empty column totals zero, and an unavailable,
  failed or non-numeric contributor makes the total unavailable instead of a
  partial sum. Unresolvable columns are typed (`InvalidColumn`, plus the
  `formula_unknown_reference`/`formula_type_mismatch` bind codes) and a total
  over its own row is `formula_cycle`. Totals save as `.roproj/v3`; frozen v1/v2
  portable encoding refuses them. Every table projection carries a
  `column_totals` footer keyed by column id, which the TypeScript client and kit
  expose and document.

- The Rust runtime, WASM bridge and public TypeScript client now author v3 field
  constraints: closed Text literal lists (also filling `dropdown_options`) and
  inclusive Number ranges. `setColumnConstraint` sets or clears one declaration;
  constrained edits publish nothing and reject with a typed
  `constraint_failure` carrying the allowed shape and offending row count, and
  declaring a constraint that existing values violate is refused atomically.
  Unsorted or duplicate Text values are normalised to their byte-sorted unique
  set; an empty or oversized literal list, reversed bounds, or a kind that does
  not match the column is refused before publication with the typed
  `invalid_constraint_declaration` reason.
  Constrained projects save as `.roproj/v3`, reopen with constraints and values
  intact, and legacy v1/v2 `exportProject` refuses them with
  `legacy_export_unsupported` instead of dropping the declaration. The kit
  advertises `setColumnConstraint` and the `columnConstraintProjection` marker.

- Keyed grouped-sum projections now carry the overall total alongside the
  category groups. `total` is derived from the same evaluation at the same
  revision and is `null` whenever the result is unavailable, never zero or a
  stale value; the public TypeScript client exposes `number | null`.
- Formulas accept a same-row shorthand `[.field]` meaning "this formula's own
  row". Binding stores the field identity and resolves the entity from the
  owning formula, so `copyFormula` with relative rows and `duplicateCollection`
  keep the source unchanged while each destination reads its own row. The
  canonical projection keeps `([.expense] * [settings.rate])`; `.roproj/v3` and
  direct-ro/v2 encode the distinct same-entity node, frozen `.roproj/v1`/`v2`
  refuse it, and a missing field, non-Number field, or the formula's own field
  refuse as `formula_unknown_reference`, `formula_type_mismatch`, or
  `formula_cycle`.

- Strengthening an optional native Text/Number column now reports
  `required_values_missing` with the blank row count and column identity. The
  rejection preserves the current revision and undo history; host and WASM
  expose the same failure projection.

- Table columns expose optional `display_name_explicit: true` through the Rust,
  WASM and public TypeScript client projections, sharing the imported-export
  presence rule. Clients can retain metadata headers unless a stored display
  name exists, even for a rename equal to the generated key. The kit advertises
  `columnDisplayNameExplicit`; Undo and v3/package reopen preserve name presence
  without changing storage formats or rename semantics.

- The experimental TypeScript client and exported Worker kit expose optional
  Text/Number columns, sparse row initialization, explicit `clearField`, mixed
  typed/raw pastes, and `setColumnRequiredness`. Projections expose requiredness
  and sparse blank metadata with validated omission defaults; clear stays distinct
  from present empty Text and Undo/Redo preserves presence exactly.

- Rust semantic commands and the Designer runtime admit optional native Text/Number
  columns, sparse row initialization, explicit atomic set/clear edits and pastes,
  and revision-pinned requiredness changes with exact presence-preserving Undo/Redo.
  Table projections expose requiredness and blank cells. Blank remains distinct
  from empty Text; storage formats and capacity limits are unchanged.

- Native-table CSV exports add a conditional `lossy_on_export` finding,
  `native_tables_csv_blank_empty_text`, located at the selected collection, when
  that collection declares an optional Text field and any exported row has a
  blank or empty Text value in it, because CSV cannot distinguish the two. XLSX
  keeps blank cells distinct and does not emit it. The generic
  `native_tables_csv_values_only` finding now covers only typing and formatting
  loss. Canonical `.roproj/v3` and portable package round trips and both export
  formats are qualified to preserve blank optional values exactly.

### Fixed

- The browser kit artifact manifest's exposed client-method inventory now
  lists every public client method and entry function, adding the previously
  omitted `exportNativeTablesSpreadsheet`, `openImportedProject`, `newTable`,
  `duplicateCollection`, `explainField`, `createKeyedGroupedSum` and
  `queryKeyedGroupedSum`. A browser-client test now keeps the inventory in
  parity with the actual public surface.

- Native-table worksheet/header names use a bounded fixed-point caseless key
  (up to four uppercase-then-lowercase iterations), so `ß`, `ẞ`, `SS` and `ss`
  consistently collide. Allocation and final writer validation share the key;
  deterministic suffixes and source/output ledger mappings preserve identity.

- Native-table exports refuse fields with semantic constraints instead of
  dropping them: XLSX refuses the whole document, CSV the selected collection,
  with a finding naming the collection and field. Native CSV also refuses
  XML-illegal Text and headers with located findings. Worksheet allocation
  repeatedly removes boundary whitespace/apostrophes before disambiguation,
  with regression coverage for quoted `Foo` names and Greek caseless names.
  The interop profile now states the 31 UTF-16-code-unit worksheet-name limit.

- Native-tables XLSX uses one compatibility policy for name allocation and
  final validation. It renames reserved `History` worksheet names with a
  deterministic ledger mapping, measures the 31-unit name limit in UTF-16,
  refuses XML-illegal characters, more than 253 line feeds per cell, and Dates
  outside Excel's 1900-01-01 through 9999-12-31 range with located findings, and preserves legal Text/header
  whitespace. A sourced constraint inventory, table-driven boundary tests and
  independent LibreOffice readback cover the scalar Excel surface. Other
  profiles and CSV retain their existing behavior.

- Native-tables exports disambiguate worksheet names and headers with an
  uppercase-then-lowercase Unicode comparison key. Native XLSX refuses
  subnormal Numbers that Excel would turn into zero, normalizes signed zero,
  and discloses possible Excel rounding above 15 significant decimal digits
  using at most 20 located findings plus a total count. CSV keeps full Number
  precision and explicitly records that fact in its ledger.

- Native-tables XLSX export refuses literal SpreadsheetML `_xHHHH_` escape
  sequences in Text, headers and worksheet names, and Text cells or headers
  above Excel's 32,767 UTF-16-code-unit limit. Blocking findings identify the
  location so output cannot silently change or truncate the source Text.
  CSV and other XLSX profiles retain their existing behavior.

- Browser kit folder selection accepts `.roproj` root folder names containing
  backslashes while still refusing backslashes in serialized relative paths.

- Browser kit folder selection packages complete `.roproj` directories in
  storage-owned canonical order regardless of browser enumeration order.
  Unknown, duplicate, missing and unsafe paths are refused before packaging;
  Rust admission retains strict canonical-byte and v3 transfer-order checks.

### Added

- Revision-pinned native scalar tables export to typed XLSX or selected-table
  CSV through `exportNativeTablesSpreadsheet(expectedRevision, collection,
  format)`. Rust derives canonical order and values; deterministic name/header
  mappings and excluded summaries, charts, history and presentation appear in
  the fidelity ledger. A dedicated outbound profile covers native admission
  geometry; mixed XLSX documents and over-limit output are refused.

- The public browser client's `TrackerCommand` exposes atomic `edit_cells`
  batches for native and imported tables through the existing worker path,
  with one publication and one Undo/Redo unit per accepted batch.

- Accepted ADR-0044 defines complete saved grouped-sum definition facts in
  semantic delta v2. The in-process engine now emits stable-ID create, change
  and delete facts with complete role bindings, restoring definition commands
  on named and already admitted constrained occurrences with full publication
  evidence. Frozen v1 and definition-changing conflict v2 remain fail-closed;
  browser constraint admission under #452 is unchanged.
  Browser summary creation and rebinding now record one Undo/Redo action,
  restore complete saved bindings and clear redo only after publication.

- Native tables and columns retain case and Unicode display names separately
  from stable IDs and keys. Column rename changes the label with undo/redo;
  projections expose the effective name and invalidate table/column labels even
  for empty tables. Every supplied command name passes spelling admission before
  candidate construction, including names overwritten later in a batch.
  Named projects use canonical v3 and
  portable-package/v1; older writers refuse names and older binaries cannot
  reopen named documents. Existing nameless v3/package goldens stay unchanged.

- First-public portable package/v1 now carries exactly canonical `.roproj/v3`,
  preserving Date, saved grouped-sum definitions, constraints and empty shards.
  CLI pack/unpack/compare and browser portable export/open/verify share this
  profile. Older source trees require explicit `migrate_roproj_to_v3`; developmental
  packages are refused. Browser verification accepts constrained packages, while
  open retains the existing unconstrained-field capability limit.

- The experimental browser client can explain a field at an exact resident
  revision, returning its authoritative value, formula source, direct inputs
  with current values, direct dependents and diagnostics. Native and Worker
  reads preserve history and occurrence state and use the existing query budget.

- The experimental browser producer admits one bounded table with 1–16 Text
  or finite Number fields, at most 8,406 rows and 25,218 logical cells through
  import, scalar edits/history, project save/reopen and both CSV/XLSX exports.
  Ordinary admission stays first; legacy three-Text eligibility is preserved,
  and new shapes need more than 64 rows for enlarged retry. Complete projections
  and metadata use private finite
  budgets; generic tables, formulas and hostile-file defenses retain their
  existing limits. See the producer's capacity contract for the exact profile.

- Saved spreadsheet carriers have metadata-aware native
  `open_imported_project` and optional Worker `openImportedProject` routes.
  Actual open independently revalidates mappings, XLSX/CSV closure and the
  complete reply before replacement; inspection does not authorize open and
  there is no ordinary-open fallback. Eligible non-v3 Text/Number candidates may use
  the capacity profile, while v3 retains strict ordinary admission and origin
  behavior. Enlarged Text-capacity Deduplicate removals refuse before
  publication. Exact exported-kit producer qualification and Sheet consumer
  pin/save/restart qualification remain separate gates.

- The experimental browser client can explicitly export opaque `.roproj/v3`
  projects with Date and saved grouped-sum definitions together, then reopen
  them through existing project operations. V3-opened occurrences require the
  explicit export method for saves; rollback must retain a v3-capable reader.

- Rust workspace callers can explicitly select the in-process
  `tachiko.semantic-conflict/v2` merge preview. It adds atomic field-constraint
  conflict facts and validates unchanged keyed grouped-sum bindings for each
  input role; the existing v1 merge stays frozen. Application opt-in and public
  transport remain separate follow-up work.
- Rust callers can explicitly select the in-process `tachiko.semantic-delta/v2`
  comparison for admitted documents. It emits deterministic, complete direct
  facts for field constraints and the inherited semantic changes; the existing
  Provisional diff remains fail-closed for constrained meaning. Application
  opt-in and public transport are separate follow-up work.
- Rust storage callers can now encode and strictly read canonical `.roproj/v3`
  trees with bounded field constraints and Date values, and explicitly migrate
  admitted v1/v2 directories to a distinct no-clobber v3 destination. Ordinary
  Designer save remains version-bound; explicit v3 save/open and portable
  packages now use the existing v3 codec.
- The semantic core now recognizes the bounded durable Text literal-set and
  inclusive Number-range constraints. Existing core and resident validation
  reject invalid declarations, direct values, and successful formula results;
  frozen storage, diff, merge, and legacy inspection boundaries refuse this
  newer meaning rather than omitting it.
- Native tables can remove selected rows while preserving stable row identities and failed-operation selections.
- Native Designer tables can add a required Text, Number, Boolean, or Date
  column with one explicit typed initializer for every current row, rename a
  scalar column without changing its stable identity, and remove an unused
  scalar column through the existing revision-pinned semantic lifecycle and
  Undo/Redo history.
- The browser Designer can duplicate an ordinary data collection into a new
  independently addressable collection with fresh semantic identities,
  remapped internal formulas, preserved external references, and one bounded
  reversible session action. Invalid, stale, or over-capacity copies are
  rejected atomically.
- The macOS Designer desktop host can open a supported local `.ro` selected
  through Finder/LaunchServices on cold start or while already running, routing
  the complete OS-selected document set through the existing safe local-document
  ingress without granting ambient filesystem access.
- The browser Designer now offers an ordinary active-table Find / Replace
  workflow for selected Text fields. It uses case-sensitive literal matching,
  stable semantic targets, revision-pinned atomic previews, and the existing
  session Undo/Redo and save/reopen path; formulas and non-Text values remain
  outside its replacement scope.
- The Designer can create one bounded ordinary native table with user-defined
  Text, Number, Boolean, and Date columns. New rows require a complete typed
  input, invalid values are rejected without publication, and the table can be
  saved, reopened, and edited through the existing private runtime boundary.
- The experimental Designer consumer kit is built from one captured Git commit
  and includes an exact asset digest inventory, capability names, and existing
  license notices. Packaging rejects a dirty checkout and publishes only to an
  absent destination using an atomic no-replace rename. The same kit exposes
  revision-pinned canonical `.roproj/v1` files, genuine portable `.ro` codec
  export/verification/open, and the runtime's actual occurrence identity.
  Unsupported v1 data rejects without changing the active occurrence; existing
  private project export retains its Date-capable round trip.
- The Designer can now create one saved live keyed grouped summary over the
  bounded Orders/Products definition, recompute it from current source values,
  and save/reopen it through canonical `.roproj/v2`. The explicit v1-to-v2
  migration path preserves v1 reads without rewriting on open; v2 definitions
  retain stable bindings only and never persist evaluated groups, diagnostics,
  or caches. Existing delta, merge, and portable-package v1 boundaries reject
  this v2-only meaning rather than dropping it.
- The browser Designer can export the exact native Driver Tracker profile as
  values-only CSV or typed XLSX for 0–128 current rows. This outbound-only path
  preserves stable row mapping and supported cell styles without fabricating
  spreadsheet-import metadata; incoming/shared spreadsheet admission remains
  capped at 64 rows.
- The browser Designer can export the current native Budget view as values-only
  CSV or its admitted canonical source collections as typed XLSX. XLSX retains
  stable mappings, bound formulas, typed Date values, and supported cell styles;
  CSV explicitly discloses formula, additional-collection, and presentation
  loss. This is outbound-only and does not add spreadsheet reimport, a general
  formula evaluator, or Excel/Sheet-model compatibility.
- Maintainers can package an exact-commit local Designer release candidate and
  verify its static artifact with isolated browser journeys. The accompanying
  Driver acceptance matrix keeps remaining product and public-promotion gates
  explicit; this preparation does not publish or promote a release.
- The Designer creates bounded column and line reports from selected stable
  source rows and numeric fields, updates from current semantic results, and
  saves editable chart settings with browser projects. Current charts can be
  shared as static PNGs; spreadsheet exports explicitly disclose chart loss.
  Accepted chart create/edit/delete actions join the same app-private bounded
  chronological coordinator as semantic and view actions, without clearing
  Rust semantic history. Cancelled, rejected, unchanged and stale drafts do
  not alter either history direction; reopening starts a fresh history. This
  preserves their settings without adding a portable chart format or general
  spreadsheet chart compatibility.
- The browser Designer exposes bounded session Undo/Redo controls alongside
  ordinary Budget and imported tables, so accepted formula/copy and cleanup
  publications can be reversed through the existing Rust lifecycle. The
  session remains app-private and non-durable; no public or portable history
  contract is added.
- The Designer imports bounded CSV/XLSX workbooks through explicit inspection,
  typing and fidelity review; supports previewed cleanup, existing typed edits
  and numeric formulas; and downloads current CSV/XLSX output. Browser project
  saves retain source bytes, mappings, layouts and compatibility findings
  atomically. Unsupported features remain blocked or explicitly disclosed;
  this does not establish full Excel compatibility or a portable project format.

### Fixed

- CLI directory read commands and both validation entrypoints now accept exact
  canonical `.roproj/v3` trees, including portable package unpack output, through
  the existing strict storage reader. Canonical v1 reads remain supported;
  other versions and invalid trees are refused without modifying the source.

- V1 semantic patch batches that change saved grouped-summary definitions
  together with any other command now reject before publication, preventing
  omitted ordinary change evidence and skipped per-change admission.
  Definition-only batches retain their existing lifecycle.

- CSV/XLSX exports of imported work and native Budget work explicitly disclose
  omitted saved grouped-summary definitions with one aggregate fidelity warning,
  including definitions whose results are unavailable. Spreadsheet contents and
  native saved copies are unchanged; retain a Tachiko saved copy for recomputation.

- Small spreadsheet inspection keeps the ordinary reply limit unless the original
  source qualifies as safe legacy three-Text capacity. Prospective Number
  feasibility no longer grants oversized previews to small unsafe-Text sources.

- XLSX import rejects scalar type/value-carrier mismatches before empty-value
  defaults or formula-cache recovery can discard their contents. Valid inline
  strings, numeric values, legitimate numeric blanks and supported formula caches
  keep their existing behavior.

- Formula authoring in one open Designer occurrence is now a bounded reversible
  semantic action: Undo restores the exact prior Number or formula, and Redo
  re-applies the accepted formula through the normal lifecycle. The narrow
  formula-to-Number inverse remains private to this history composition; generic
  scalar editing over formula cells is still rejected.
- Net-zero AtomicBatch execution now reports typed NoChange after guarded
  authorization and exact-base checks, without installing state, advancing a
  semantic revision, emitting publication invalidation, consuming Approval, or
  recording a publication receipt. AI and Designer mappings preserve this
  nonpublication outcome.

### Changed

- [ADR-0043](docs/decisions/ADR-0043-native-display-names-separate-from-keys.md)
  accepts native table/column display names separate from IDs and keys, with
  exact Unicode comparison and label-only column rename. It supersedes the
  unreleased v3/package-v1 definition without v4 or down-conversion; older
  binaries refuse name-bearing documents. This is authority only: native implementation
  follows separately under #529, and Sheet consumer work is separate.

- ADR-0042 redefines first-public `tachiko.portable-package/v1` as a
  deterministic ZIP32 envelope over exact canonical `.roproj/v3` (Date, saved
  definitions, and constraints), superseding the unreleased developmental
  v1-over-`.roproj/v1` binding. #519 implements the CORE package codec and
  tooling; developmental packages are explicitly refused. The browser runtime
  supports Date and saved definitions within its ordinary v3 profile; constrained
  packages verify but refuse open, and capacity-profile documents exceeding that
  profile refuse portable export. Sheet attachments and consumer qualification
  remain separate; this does not complete #488.
- The legacy first-party Designer application, its Tauri/PWA hosts, and its
  product-only release route have been retired. The experimental browser-client
  producer and its standalone Rust/WASM runtime remain available for technical
  consumer qualification; this repository no longer ships a first-party UI.
- Semantic merge now admits only fully validated, completely calculated states
  of one continuing `DocumentId`; emits deterministic
  `tachiko.semantic-conflict/v1` evidence with typed stable targets, direct
  facets, explicit absence, three closed conflict kinds, parent suppression,
  and canonical semantic ordering; and keeps conflict-free candidate
  validation/calculation failures in the existing diagnostic boundary.
- Semantic document, schema, field, and entity identity is now opaque and
  stable, while mutable human keys remain the authoring address. Renames retain
  bound references/formulas and diff/merge continuity instead of rewriting or
  replacing the object.
- Valid legacy direct `.ro` v1 documents now migrate deterministically in
  memory to stable IDs. Explicit saves emit lossless `direct-ro/v2`; merely
  opening v1 never rewrites durable bytes.
- The normal direct-JSON reader now applies a shared Provisional 8 MiB Stage-0
  envelope to legacy v1, v2, and untrusted version envelopes before UTF-8/JSON
  inspection. This intentionally rejects otherwise-valid legacy v1 input over
  8 MiB; the value is a representation profile, not a semantic or product
  maximum.
- Direct `.ro` v2 adopts finite normalized binary64 semantics, ECMAScript
  shortest-roundtrip numeric spelling, stable-ID collection order, and bounded
  number/formula resources. Runtime export correspondingly advances to
  `runtime-export/v2`.
- The closed semantic scalar model now includes date-only Gregorian `Date`
  values with canonical `YYYY-MM-DD` admission, deterministic civil-date
  ordering, direct-ro/v2 persistence, Semantic API/resident/Designer
  projections, and Native/WASM parity. Frozen legacy direct-ro/v1 and
  `.roproj/v1` remain unchanged; Date-bearing `.roproj/v1` export rejects
  explicitly until a future representation version is accepted.
- Hardened legacy direct `.ro` v1 persistence with storage-owned historical
  DTOs, strict UTF-8/JSON/version handling, recursive closed-world decoding,
  and specification-ordered canonical output while preserving admitted v1
  wire meaning and canonical bytes.
- `tachiko-storage::FormatError` now adds distinct UTF-8, JSON-duplicate,
  version-envelope, and representation failures. Existing `Json`,
  `UnsupportedVersion`, and `InvalidDocument` shapes remain available, but
  downstream exhaustive matches must account for the new variants.
- First-party semantic validation now returns one deterministic
  `ValidationReport` with symbolic meaning, machine severity, stable-ID
  subjects and related facts, opaque validator provenance, and
  presentation-only paths/messages. Workspace validation is shared across
  queries, mutations, and merge finalization while authoring projection remains
  an explicit operation gate.
- Field capability discovery now requires disclosure coverage for both the
  concrete `EntityField` and corresponding schema-owned `SchemaField`, so a
  fine-grained field grant cannot disclose declared type or Reference target
  schema metadata.

### Added

- The first-party browser Designer now offers a bounded monthly Budget journey:
  named views over two collections, Gregorian Date entry, graphical reference
  selection, Rust-authoritative arithmetic authoring and atomic relative/fixed
  formula copy that bind references to stable identities,
  and Date-bearing Browser Save/close/reopen through a private `direct-ro/v2`
  host record. Currency and percentage are persisted presentation choices over
  Number, not Money or nominal Percentage semantics. This remains a bounded
  Driver slice rather than Excel formula or Sheet/Cell-model parity.
- The first-party browser Designer now offers a bounded Driver Tracker journey:
  create a fresh project, atomically paste a typed TSV range, edit cells, append
  and remove rows, and Save As / close / reopen through the existing project
  lifecycle. It reuses the Boolean dropdown, keeps formatting in a view
  sidecar, sorts view rows deterministically, and supports bounded in-session
  semantic undo/redo through the same revision-safe publication path. The
  slice does not add Excel parity or a general spreadsheet model.
- Provisional `AppendEntity` and `RemoveEntity` Semantic API command families
  now share exact-base proposals, independently scoped capabilities,
  document-wide structural disclosure, final validation, and atomic
  publication with existing field and formula commands. Dangling references
  reject removal unless the same atomic batch repairs them.
- A provisional subject-first Semantic API field capability discovery Query
  now projects the existing Number, Text, Boolean, Date, Reference, and Formula
  operation rules through workspace-engine and the AI boundary. Discovery and
  mutation share type/formula applicability authority, disclosure remains an
  independent Query capability, Reference targets are not enumerated, and no
  conversions are advertised.
- A deterministic repository command now exports a self-contained, explicitly
  unstable Designer frontend client kit containing a bounded TypeScript/ESM
  wrapper, Worker support, and the Rust-authoritative WASM runtime without npm
  publication or a stable SDK/wire promise. A separate throwaway consumer uses
  only the generated kit to open the Product Gap dogfood project, query a typed
  table, publish a revision-safe scalar edit, observe calculation/diagnostic
  projections, prove stale-edit no-drift from exact exported bytes, and reopen
  the canonical round trip.
- The first-party browser Designer now admits a second bounded ordinary domain
  without Moonfall-specific collection or control-formula requirements. A
  repository-owned canonical Product Gap project dogfoods opaque semantic IDs,
  typed Text/Number/Boolean editing, deterministic priority formulas,
  selective refresh, rejected-edit no-drift behavior, and create-only Save As
  through teardown/reopen while the existing Moonfall journeys remain intact.
  The fixture is product evidence, not a public template or project-management
  authority.
- The first-party browser Designer table now edits directly stored Text,
  Number, and Boolean values through the same Rust-authoritative,
  expected-revision publication path. Typed controls remain projection-derived,
  preserve publication-derived selective refresh and diagnostics, and the
  supported Save As / teardown / reopen journey preserves the resulting typed
  values without adding a frontend canonical model or public wire contract.
- The browser Designer can now admit a user-selected canonical `.roproj/v1`
  through the existing Rust storage/workspace authorities, edit it in a fresh
  resident occurrence, and Save As an exact revision to an absent-only
  IndexedDB destination. Browser projects reopen cleanly after occurrence
  teardown or page reload; rejected/cancelled admission and failed Save As
  preserve the current occurrence and existing durable destinations. Dirty
  occurrences require confirmation before Open or Close can discard them and
  warn before browser unload. Canonical project
  transfer is independently bounded at 64 MiB and remains a private host/WASM
  mechanism, not a public storage or wire contract.
- A first-party browser Designer vertical slice now runs the Rust-authoritative
  resident Moonfall workspace inside a Web Worker/WASM host. It renders a
  bounded typed table, publishes directly stored Number edits against the
  expected semantic revision, consumes publication-derived invalidation to
  refresh only changed and dependent formula fields, carries unrelated
  projections forward, and exposes structured stale/validation failures without
  frontend canonical drift. Its app-local DTOs and WASM ABI remain private,
  Provisional delivery mechanics rather than public SDK, storage, or Semantic
  API authority.
- The provisional resident workspace session now retains rebuildable,
  revision-scoped formula values/failures, dependency and reverse-dependency
  indexes, validation diagnostics, and the address index. Publications reuse
  Issue #94's exact projection-change classification, recompute formula dirty
  roots plus old/new reverse-dependent closures, and fall back to the full
  ADR-0018 oracle when retained impact cannot be trusted. Generated native
  multi-revision oracle tests cover mutations, failures, cycles, renames,
  deletion/restoration, and fallback recovery; the production resident
  publication corpus continues to match natively and under WASM. The retained
  state is runtime-only, is never serialized, and defines neither semantic
  identity nor a public cache protocol or performance SLA.
- The provisional resident workspace session now exposes occurrence-and-
  revision-pinned, stable-ID-selective entity and field projections without
  returning the whole semantic `Document`. Stored literals, bound formula
  definitions, calculated outcomes, stable-subject diagnostics, and mutable
  human addresses remain distinct. Each exact guarded publication derives
  occurrence/revision-paired stale entity and field projections plus
  deterministic downstream calculated projections from fresh full-oracle
  dependency facts, including renames and output-equal dependents. Internal
  consumers can identify stale revision-keyed projections without recreating
  semantic meaning; no public cache contract is introduced. Native/WASM
  conformance covers the same bounded query/mutation corpus; no retained cache,
  UI, persistence, or public wire DTO is introduced.
- A provisional `tachiko-workspace-engine` resident workspace session now owns
  one authoritative semantic `Document` occurrence and an internal monotonic
  `SemanticRevision`. Validation and calculation queries are revision-pinned
  without publication; approved `SemanticPatch` execution installs only
  through the existing guarded `SemanticPublicationAuthority`, advances once,
  and rejects stale, failed, unauthorized, or wrong-occurrence attempts without
  changing state. Full snapshots remain explicit detached exports, trusted time
  stays host-supplied, and the production session has matching native/WASM and
  `ai-api` composition evidence without defining a public wire/session DTO.
- A provisional provider-neutral bounded semantic Analysis Query now runs
  through the shared workspace authority and structured CLI. It implements
  stable-ID schema selection and optional narrowing, typed AND predicates,
  zero/one non-Formula grouping field, exact membership and Count, Number
  Min/Max, bounded per-member Number observations, same-definition paired
  exact contexts, and reproducible lineage. Formula-backed values reuse the
  ADR-0018 calculation oracle; candidate-domain and complete-result disclosure
  reuse ADR-0026 Grants and deny the whole assertion rather than aggregating a
  visible subset. Results remain ephemeral, native/WASM conformance is
  exercised, and no public wire/SDK, persistence, Sum/Mean, ranking,
  statistics, or runtime/history contract is introduced.
- A provisional provider-neutral M04 vertical slice now exposes structured
  formula-reasoning and exact-snapshot read-only Number-override scenario
  Queries through the workspace and CLI. Typed formula updates now bind their
  complete stable-reference meaning before entering the existing
  SemanticPatch Propose/Execute/Approval lifecycle. The implementation reuses
  the authoritative calculation, dependency, validation, diff, authorization,
  and publication paths; scenarios remain transient and non-publishing, and
  native/WASM conformance covers all three operations without defining a
  public wire or SDK contract.
- The Game Dev Alpha acceptance journey now starts from the durable Moonfall
  canonical `.roproj`, edits it semantically without touching internal files,
  materializes a distinct accepted tree, proves deterministic review,
  calculation, validation, and export, and rejects an invalid formula input
  locally. The same fixture now drives the optional ordinary-Git branch/CI
  proof, including localized raw diff, semantic parity, package consistency,
  and fail-closed invalid-state validation.
- A provisional provider-facing `tachiko-ai-api::security_boundary` now keeps
  system/developer/user instructions, trusted semantic metadata, and untrusted
  document/import/plugin/model content explicitly separated. Untrusted typed
  Propose/Execute requests receive effective identity and time only from a
  trusted host context, must resolve to an active Delegated lifecycle principal,
  and cannot reuse a Human session principal to avoid Approval. They delegate to
  the workspace lifecycle; raw semantic or storage mutation and persistence/
  filesystem/network/process/Git/plugin/deployment/credential effects are
  rejected with stable machine codes.
  Model explanations and validation claims remain inert evidence. Concrete
  public authentication/session/revision/transport mechanics remain deferred,
  and actual host/plugin capability mechanisms remain separately owned.
- A provisional provider-neutral SemanticPatch lifecycle in
  `tachiko-workspace-engine` now evaluates stable-ID typed field-value Commands
  and ordered AtomicBatch proposals through the shared validation, formula, and
  semantic-diff path. It derives relational scoped capabilities, gates review
  evidence with independent Query authority, binds finite one-shot Human
  Approval to the exact proposal/base/executor/policy context, publishes only
  through an opaque revision compare-and-publish seam with a fresh trusted-time
  authorization callback, consumes Approval with successful publication,
  verifies installed state, and retains disclosure-safe execution receipts.
  Issue #93 now supplies the provisional resident session/revision mechanics;
  the provider-facing hostile boundary composes this lifecycle through
  `tachiko-ai-api`, while actual external-effect capabilities remain separate
  host/plugin work.
- An optional provider-neutral Git/CI adapter now keeps canonical `.roproj/v1`
  members as LF text, accepts exact project trees in existing read-only
  semantic commands, and composes canonical/workspace validation with
  read-only generated-package consistency checks. The executable journey uses
  ordinary Git without a host API or semantic Git identity.
- Accepted a semantic authorization contract for scoped Grants, trusted
  authorization-footprint derivation, and exact finite Human Approval with
  at-most-once successful publication. Issue #29 now provides the provisional
  in-process lifecycle implementation, and #30 adds the provisional hostile-
  client adapter plus safe denial projection. Public authorization/wire DTOs
  Public resident revision/session transport mechanics remain deferred; Issue
  #93 supplies the current provisional in-process implementation.
- A provider-free, read-only Semantic Analyst slice now exposes deterministic
  document inspection, formula and dependency analysis, semantic change and
  affected-area analysis, and validation findings through shared Rust queries
  and structured CLI JSON. Results carry caller-owned source-state labels and
  document identity without introducing mutation or revision semantics.
- An Accepted `tachiko.portable-package/v1` specification and executable
  evidence fix one deterministic ZIP32 envelope over exact `.roproj/v1`
  bytes, a path-separated SHA-256 payload root, exact byte round trips, and
  tracked-source conflict behavior. Production storage now implements the
  bounded exact-byte codec, fail-closed content framing, atomic no-replace
  pack/unpack, and read-only source comparison. `tachiko roproj pack`,
  `unpack`, and `compare-package` compose those operations with workspace
  validation; fixed package evidence agrees on native and WASM.
  (Superseded by ADR-0042; see Changed.)
- Production `tachiko-storage` now encodes and decodes the canonical 18-file
  `.roproj/v1` tree. Explicit `tachiko roproj materialize`, `validate`, and
  `canonicalize` commands provide a standalone host workflow with staged,
  source-preserving, no-clobber publication, while fixed exact-tree evidence
  agrees byte-for-byte on native and `wasm32-unknown-unknown`.
- An executed production-semantic conformance corpus compares normalized
  values, complete formula failures, stable diagnostic observations,
  dependency/SCC results, and stable formula projection byte-for-byte on native
  and `wasm32-unknown-unknown` builds.

## [0.1.0] - 2026-08-20

### Added

- Typed semantic documents with schemas, entities, scalar values, references,
  validation, and canonical versioned `.ro` serialization.
- Deterministic formula evaluation with dependency tracking, cycle detection,
  semantic diffing, and derived-impact reporting.
- Typed three-way semantic merge with structured conflicts and validation of
  successful merge candidates.
- A complete game-balance CLI workflow for initializing, browsing, explaining,
  editing, validating, calculating, diffing, merging, and exporting documents.
- Validated entity duplication, relationship-safe rename, and non-cascading
  removal with actionable dependent field paths.
- Bounded formula parsing and canonical formatting plus validated formula
  authoring through the workflow and CLI.
- Evaluated runtime JSON export that preserves semantic document and entity
  identity.
- Read-only AI-oriented structure, formula, and impact APIs plus validated,
  approval-required scalar and bounded formula suggestions.
- A checked-in Moonfall game-balance example and executable first-user,
  collaboration, entity-lifecycle, and formula-authoring smoke tests.
- Reproducible checksummed native archives for four targets, including the
  project license texts and a deterministic audited notice for every locked
  all-target CLI dependency.
- A release-equivalent local gate that selects stable Rust for ordinary builds
  and independently proves compatibility with exact Rust 1.85.0.

[1.0.0]: https://github.com/nurockplayer/tachiko-work/releases/tag/v1.0.0
[0.1.0]: https://github.com/nurockplayer/tachiko-work/releases/tag/v0.1.0
