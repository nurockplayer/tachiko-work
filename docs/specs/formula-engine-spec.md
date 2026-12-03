# Formula Engine Specification

Decision state: Mixed — ADR-0014 authoring syntax/limits and ADR-0018
bound-formula, dependency, and deterministic binary64 rules are Accepted;
implementation mechanisms remain Provisional where marked. The Owner-scoped
formula roadmap R2 extends the language and amends optional Number blank reads
as recorded in the [R2 decision note](formula-engine-r2-blank-semantics.md).

Implementation state: The engine implements bounded parsing, snapshot binding
to stable IDs, typed bound ASTs, partial round-trip-proven authoring projection,
rename preflight, finite binary64 `Number` normalization, static dependency
extraction, and the complete atomic node-keyed full-recompute oracle with SCC
membership, direct failed-dependency sets, phase precedence, and all-or-nothing
full-document calculation. Issue #95 adds rebuildable retained formula state
whose dirty roots and old/new reverse-dependent closures reuse those exact
oracle phases. Generated multi-revision mutation tests compare it after every
publication; the full outcome remains the correctness oracle and legacy fail-
first calculation is only its compatibility projection.

Authority: ADR-0014, ADR-0015, ADR-0016, ADR-0017, and ADR-0018. Decision
record: #24. ADR-0020's Issue #32 amendment owns the M04 Semantic API
composition over this engine; Issue #144 implements its first Provisional
provider-neutral workspace/CLI slice without changing this engine's authority.

## Purpose and scope

The formula engine turns bounded authoring text into typed semantic computation.
It is deterministic, pure, capability-free, and portable across native and
WebAssembly targets.

This specification distinguishes three kinds of statement:

- **Accepted** rules come from existing Accepted ADRs and are current authority.
- **Provisional** mechanisms remain replaceable implementation choices behind
  the Accepted semantic contract.
- **Deferred** features are outside the Milestone 02 contract.

## Accepted authoring language

ADR-0014 owns the base authoring grammar; the R2 task adds the conditional,
rounding, percent, and blank forms below. The language contains:

- finite decimal and scientific Number literals;
- bracketed references in `[entity.field]` form;
- same-row references in `[.field]` form (see
  [Same-row references](#same-row-references));
- column aggregates `[schema.field:average]`, `:count`, `:min`, and `:max`;
- positional range aggregates such as `[schema.field:min:1:3]` (see
  [Positional range aggregates](#positional-range-aggregates));
- column totals in `[schema.field:total]` form (see
  [Column totals](#column-totals));
- binary `+`, `-`, `*`, and `/` with standard precedence;
- unary `+` and `-`;
- parentheses;
- two-argument `min(left, right)` and `max(left, right)`;
- Number comparisons `=`, `<>`, `<`, `<=`, `>`, `>=` (below arithmetic in precedence);
- `IF(condition, then_value, else_value)`, `AND(condition, ...)`, `OR(condition, ...)`, and `NOT(condition)`;
- `ROUND(value, digits)`, `ROUNDUP(value, digits)`, and `ROUNDDOWN(value, digits)` with an integer literal precision in `0..=10`;
- `IFERROR(value, fallback)` with two Number operands and a Number result;
- `ABS(value)` returns the absolute Number (including positive zero for negative zero);
- percent literals (`50%` means `0.5`); and
- `ISBLANK(reference)` as a condition.

Examples:

```text
min(60, [iron_sword.damage] / [iron_sword.attack_interval] + 5)
-[enemy.defense] + 2
max(0, [attacker.power] - [target.armor])
[.expense] * [settings.rate]
[plan.reserve:total] + [plan-copy.reserve:total]
```

### Exact lookup

`LOOKUP(key, [table.key:column], [table.result:column][, if_missing])`
returns the first matching row's effective Number result. Both columns must
belong to one schema. The result column must be Number, including Number
formulas. A lookup stored in an Auto cell may also read an Auto result column.
A matched blank reads as zero and a matched non-Number results in a value
failure. The key column may be Text, Number, Date or Boolean. The key is a
Number expression or a bare scalar field reference of exactly the key column's
type. A lookup stored in an Auto cell may use an Auto key column, matching by
the keys' actual scalar types without coercion. The optional fallback must be
Number. Text literals are not expression nodes; use a Text field reference for
a Text key.

Rows are visited in the same entity order as column totals. Text equality uses
SUMIF's Unicode lowercase fold, with literal `*`, `?` and operator characters.
Number matches Number (including `-0 == 0`), Date matches Date, and Boolean
matches Boolean; Number `1` never matches Text `"1"`. Blank key cells never
match. A blank key value fails as an unavailable dependency. An optional blank
Number result reads as zero; formula results use their calculated Number.

No match yields `CalculationFailure::LookupMissingKey`, projected as
`lookup_missing_key` (`formula.lookup_missing_key` in document diagnostics).
In an Auto cell this publishes as `#N/A` with the formula intact.
If `if_missing` is present, it is evaluated only on no match. A failed or
unavailable selected result fails like reading that cell directly. As with
SUMIF, any upstream failed cell in either whole column fails the formula,
including unmatched rows.

Static dependencies include the key, both whole columns and the fallback.
Value prechecks read the fallback only when no row matches. One typed,
case-folded first-row index is built lazily per key column per calculation
pass, shared by every lookup in that pass and discarded with the other column
caches. Retained edits rebuild the needed index for their new pass.

`LOOKUP` is the Tachiko text spelling, and `IFERROR` catches
`lookup_missing_key`. Excel's own `LOOKUP` is not admitted from A1 or XLSX.
A1 entry and XLSX import accept three exact spellings and bind them to this
node: `VLOOKUP(key, range, n, FALSE)` over whole table columns,
`XLOOKUP(key, keys, results[, if_not_found])`, and
`INDEX(results, MATCH(key, keys, 0))`. Keys never use wildcards: `*`, `?` and
`~` match themselves, where Excel's `VLOOKUP` and `MATCH` treat them as
wildcards. A formula typed in A1 form calculates with Tachiko's meaning; XLSX
import keeps Excel's cached value with a finding when a key or key column holds
one of those characters. Export writes `INDEX`/`MATCH` with escaped Text keys,
so Excel matches literally too. This node persists only in `.roproj/v3`.

### Same-row references

`[.field]` means a field on the entity that owns the formula. It is a
same-entity reference: binding checks the field key against the owner's schema
and stores only the field's stable ID, while dependency extraction, cycle
detection, and evaluation resolve the entity from the owning formula. The
canonical authoring projection writes it as `[.field]` using the field's
current key.

The shorthand is field-key based like `[entity.field]`; it does not name a row
label. A missing key is an unknown-reference failure, a non-Number field is a
type-mismatch failure, and referring to the formula's own field is a dependency
cycle. Relative formula copies and collection duplication keep the shorthand
unchanged, so it continues to mean the destination formula's own row.

### Column aggregates

The `average`, `count`, `min`, and `max` column suffixes use the same identity,
Number-column validation, dependencies, cycle detection, and blank skipping as
column totals. Suffixes are case-insensitive on input and lowercase in canonical
text. Count returns the number of present Number values, including zero for an
empty column. Average divides the sum by that count; min and max select the
smallest and largest present values. A failed or non-Number contributor causes
`failed_dependencies`. The failure names the first failed contributor of each
column, in entity order, not every one. Average, min, and max over no present
values fail with `aggregate_empty`.

### Positional range aggregates

`[schema.field:min:1:3]` reads one field over inclusive, one-based stored row
positions. A1 notation such as `MIN(B2:B4)` maps to these positions after
accounting for the header. Positions beyond the last stored row read as blank.
The supported functions are SUM, AVERAGE, COUNT, MIN and MAX.

For both declared Number and Auto columns, an empty or all-blank positional
range gives `0` for SUM, COUNT, MIN and MAX and `division_by_zero` (`#DIV/0!`)
for AVERAGE. Whole-column AVERAGE, MIN and MAX over an empty declared Number
column give `aggregate_empty`.

### Conditional aggregates

`SUMIFS`, `COUNTIFS`, and `AVERAGEIFS` sum, count, or average one Number column
over the rows of one schema that satisfy up to sixteen column criteria. The
two-argument `SUMIF(range, criterion)` and `COUNTIF(range, criterion)` are the
shorter spellings: `SUMIF` repeats its range as the value column, and canonical
text writes both as their `IFS` form (`SUMIFS(range, range, criterion)` and
`COUNTIFS(range, criterion)`).

The value column and every criterion column must name the same schema; a value
column must be Number. Matching rows are the entities of the first criterion
column's schema, in ascending `EntityId` order. `Count` counts matching rows
including rows whose criterion columns are blank. `Sum` and `Average` read the
value column on each matching row and skip rows where it is blank: an empty or
all-blank match sums semantic zero, and `Average` over no present value fails
with `aggregate_empty`. A failed or non-Number contributor makes the aggregate
unavailable rather than partially aggregated, on a matching row or not, which is
stricter than Excel. Each criterion column and every
reference inside a criterion expression is a static dependency, so removal,
retyping, or cycle detection treat them like any other column read.

A criterion is one column, one comparison, and an optional value. The value is
absent for a blank test and present otherwise. Criterion text follows Excel's
rule: a leading operator is optional and defaults to `=`.

| Criterion text | Matches |
| --- | --- |
| `""` or `"="` | a blank cell or empty Text |
| `"<>"` | every other cell |
| `"Food"` | a Text cell equal ignoring case; `*`, `?`, and `~` wildcards apply |
| `"5"` or `"=5"` | a Number cell equal to 5, or a Text cell whose whole content parses as 5 |
| `">5"`, `">=5"`, `"<5"`, `"<=5"` | a Number cell compared with the number |
| `"<>5"` | every cell not equal to 5, including a blank cell |
| `"TRUE"` or `"FALSE"` | that Boolean, or a Text cell spelled the same ignoring case |
| `"2026-01-01"` | a Date cell equal to that date, or a Text cell spelled the same |
| `">=2026-01-01"` | a Date cell on or after that date |

A relational operator never matches a Text or Boolean cell, and text such as
`">abc"` is refused because Excel's text ordering depends on collation. A number
never matches a Date cell, since a Date here is not a serial number. A blank cell
that a criterion reads compares as zero. Criterion text is
read from a cell at evaluation, so a Text cell may hold any of these spellings,
including dates, booleans, wildcards, and text operands.

Written literals in the formula remain restricted until the ADR for stored text
is Accepted: a string literal is limited to a number (`"5"`, `">=5"`, `"<>5"`)
or a blank test (`""` and `"<>"`). Any other written literal is a parse error
asking for the value in a cell:

```text
text, date and yes/no criteria can't be written in the formula yet; put the
value in a cell and reference it
```

A criterion with an operator other than `=` holds a number literal or is a blank
test. A `=` criterion also admits a bare cell reference or any Number-typed
expression. Canonical text prints a blank test as `""` or `"<>"`, a number criterion
in its operator form (`">=5"`), and a reference or other expression as itself.
The stored semantic form keeps the column, the comparison, and an optional
value expression, so `.roproj/v3` can decode a blank test and a number
criterion without reparsing text.

### Column totals

`[schema.field:total]` is the sum of one Number column over every entity of the
named schema. It names a **column identity** — stable `SchemaId + FieldId` — not
a set of rows, so adding, removing, or renaming rows and their keys never
retargets it. Renaming the schema key or field key changes only the human
projection, exactly as for `[entity.field]`.

This form is Provisional: the owning delivery slice introduces it, ADR-0014
does not yet name it, and the Deferred list's general aggregates and reductions
remain deferred. Its contract is:

- binding resolves the schema and field keys in one snapshot and requires a
  Number column; an unknown schema or field key is an unknown-reference
  failure (`formula_unknown_reference`) and a non-Number column is a
  type-mismatch failure (`formula_type_mismatch`);
- static dependencies expand to that column's value node on every entity of the
  schema, so the total participates in cycle detection and incremental
  invalidation like any other dependency; a total that includes its own row is
  therefore a `formula_cycle`;
- evaluation sums the column's normalized values in ascending `EntityId` order
  and normalizes the result, skipping blank cells (a row with no stored value
  for the field); an empty or all-blank column totals semantic zero. This
  column-scoped skip is the one exception to "a missing dependency is a
  failure": a direct `[entity.field]` reference to a blank cell still fails;
- a contributing value that is non-Number or failed makes the total
  unavailable rather than partially summed, with a typed diagnostic; and
- duplicate collection moves a reference to the copied table's own column onto
  the copy, while a reference to any other table keeps pointing at the
  original.

Removing one row of a totaled column is an ordinary value change: the total
recomputes over the remaining rows. Removing or retyping the schema or the
column field is refused while a formula still names that column.

The parser enforces these Accepted limits before unbounded recursive work:

| Resource | Limit |
| --- | ---: |
| Source input | 4096 bytes |
| Canonical authoring text | 4096 bytes |
| Expression nodes | 256 |
| Post-desugaring depth | 64 |

Canonical authoring text is a copyable projection used by commands such as
`tachiko explain` and `tachiko formula set --expression`. It is not persisted
numeric-token authority. The 4,096-byte limit counts UTF-8 bytes, not Unicode
scalar values or display columns.

## Formula representations and pipeline

The Accepted semantic pipeline is:

```text
source text
  -> bounded parse
  -> unbound address AST
  -> binding and type checking in one document snapshot
  -> typed bound AST
  -> static dependency extraction
  -> graph validation
  -> evaluation
```

A column total's static dependency set follows the document's current row
membership. Retained incremental state therefore treats every column-total
formula that a changed row can affect — one that read the row before, or that
totals the row's current schema — as a dirty root and re-extracts its
dependencies.

| Representation | Contains | Durable role |
| --- | --- | --- |
| Source text | Human spelling, mutable `[entity.field]` addresses, the `[.field]` shorthand, and `[schema.field:total]` column totals | Authoring/display projection |
| Unbound AST | Parsed structure, source locations, and human addresses | Candidate awaiting binding |
| Typed bound AST | Stable `EntityId + FieldId` references, owner-relative `FieldId` references, `SchemaId + FieldId` column identities, and Number-typed nodes | Semantic formula meaning |
| Runtime graph/indexes | Stable value-node edges, reverse edges, order, and caches | Rebuildable derived state |

Binding resolves each human `EntityKey + FieldKey` address to the stable
`EntityId + FieldId` identity required by ADR-0015. The complete candidate is
bound against one document snapshot; a binding or type failure produces no new
bound formula.

Renaming a human key or label preserves the same bound stable IDs and therefore
does not change formula meaning. Rendering source after rename resolves the
current human address for those IDs.

Canonical authoring projection is partial. For each bound reference, the
formatter must prove in the current document snapshot that the selected human
address resolves uniquely back to the same `EntityId + FieldId`. If any target
cannot satisfy that round-trip proof, formatter and `explain` return no source
string and instead return this formula-service outcome conceptually:

```text
CanonicalAuthoringProjectionError::UnresolvableBoundReferences {
    targets: Set<(EntityId, FieldId)>
}
```

The unordered semantic subject contains every stable-ID pair that prevents the
projection. #23 owns diagnostic envelope, ordering, wording, and non-copyable
presentation; it does not turn the error into valid source. Deletion or an
incompatible schema change is diagnosed against the stable target and MUST NOT
silently retarget a new object that reuses the old address. A reused human key,
last-known source spelling, tombstone/display token, truncation, or synthetic
address cannot satisfy projection and is not formula meaning. Replacement or
migration is explicit.

An already rewritten deleted-reference node renders as `#REF!`. The formula
parser and the A1 translator accept this spelling as a node with no target.
Its evaluation follows the deleted-reference failure rules.

### Rename projection preflight

Any key/name rename that can change formula human projections must build the
complete candidate snapshot and preflight every affected formula through the
same canonical projector before publishing the operation. For a candidate that
is otherwise valid, every affected projection must be at most 4,096 UTF-8
bytes. The check is a shared semantic/workspace operation rule, not a
client-specific formatter choice.

- exactly 4,096 bytes is admitted;
- 4,097 bytes is rejected as a canonical-authoring resource-limit failure;
- rejection is atomic: the key/name change is not published, while all stable
  IDs and every bound AST remain unchanged; and
- no client may truncate, substitute a shorter address, or accept a candidate
  that another conforming client must reject.

If a separately permitted temporary invalid state makes an affected formula
unprojectable, preflight returns the typed stable-ID projection failure above.
#23 owns whether the surrounding editing operation may retain that pre-existing
invalid state; neither outcome authorizes tombstone or last-known spelling as
copyable source.

Required rename conformance uses the same bound AST and stable IDs for both
candidates: a rename whose affected canonical projection is exactly 4,096
UTF-8 bytes succeeds, while extending the renamed ASCII key by one byte makes
the projection 4,097 bytes and rejects the complete candidate. The rejected
snapshot must compare structurally equal to the pre-rename stable IDs and bound
ASTs and must retain the original key/name.

Directly constructed semantic expressions pass the same Accepted structural
limits as parser-produced candidates.

## Type surface and conversion

[ADR-0047](../decisions/ADR-0047-auto-columns-tagged-results-and-cell-failures.md)
defines tagged results, coercion and published failures for formulas that read or
live in an Auto column. Implementation is pending, and the rules below keep
governing formulas over declared columns alone.

The Accepted Milestone 02 formula result type is `Number` only. Literals,
references, arithmetic, `min`, and `max` must all bind as Number.

R2 adds one narrow conversion: reading a declared, absent **optional Number**
field as a Number yields semantic positive zero. The stored field remains
absent. Missing entities, missing schema fields, required missing values, and
Text/Date/Boolean arithmetic remain typed failures. See the
[R2 blank semantics decision note](formula-engine-r2-blank-semantics.md) for the
amendment to the earlier no-blank-conversion rule.

Conditions have a separate internal `Condition` type and never become stored
`Value::Boolean` or Number results. Comparisons consume Numbers and produce
conditions. Conditions are valid only in IF's first argument or as arguments to
AND/OR/NOT; IF's branches and every arithmetic operand must be Numbers.
ISBLANK requires a reference (absolute or same-row) and observes stored presence
for any declared field type. Empty Text, numeric zero, and formula cells are
present, so they are not blank. There is no truthiness or string conversion.
Invalid placements and invalid rounding precision refuse as
`formula_type_mismatch` before publication, even in an untaken branch.

IF evaluates its condition and only its selected branch. Local evaluation and
failed-dependency propagation ignore the untaken branch; binding, type checking,
static dependencies, cycle detection, remapping, and invalidation include both
branches. AND/OR evaluate every condition left-to-right (no short-circuit).
ISBLANK does not require the referenced formula's calculated value. The complete
document calculation remains atomic when some independent formula fails.

IFERROR evaluates `value` first. It catches `DivisionByZero`, runtime
`TypeMismatch`, `NonFiniteResult`, `EmptyAggregate`, and runtime
`FailedDependencies` raised inside that expression (for example, a selected IF
branch reading an unavailable value). Only after such a failure does it evaluate
`fallback`; a fallback failure becomes the formula's failure. A caught failure
creates no owner-cell failure entry or diagnostic.

Parse and bind errors, `InvalidExpression`, `InvalidReferences`, `InvalidColumn`,
and `Cycle` remain outside this boundary. The pre-evaluation upstream checks
(`failed_required_references`, column `first_failed`, and conditional-aggregate
checks) remain unchanged. Both operands undergo structural and type validation,
and both retain static dependencies for scheduling, cycles, invalidation and
disclosure. Required-value prechecks treat `value` as unconditional and
`fallback` as branch-only, like an IF branch; a blank in an unused fallback is
not a formula failure. Independent required-field diagnostics still apply.

This MVP 1.0 boundary does not catch upstream failed cells: a failed declared
cell already invalidates the document and refuses its edit before an admitted
reader can evaluate. Catching upstream failures for Excel parity waits for
ADR-0047's per-cell publication in 1.1. Work's current whole-document publication
and conditional-aggregate failure policies are unchanged.

Canonical `.roproj/v3` stores `{"op":"if_error","args":{"value":…,"fallback":…}}`;
direct `.ro/v2` supports the same named operands. Frozen `.roproj/v1/v2` refuse
the new operation. XLSX imports and exports admit `IFERROR(a,b)` and A1 authoring
passes it through to the shared parser.


### Date field functions

`YEAR(d)`, `MONTH(d)`, and `DAY(d)` return the corresponding civil date part
as a Number. `WEEKDAY(d[, type])` uses type 1 by default (Sunday = 1 through
Saturday = 7); type 2 is Monday = 1 through Sunday = 7, and type 3 is Monday
= 0 through Sunday = 6. The type must be an integer literal 1, 2, or 3.
`DAYS(end, start)` returns the signed whole-day difference in the proleptic
Gregorian calendar. For example, 1900-03-01 minus 1900-02-28 is 1; Excel's
1900 serial system differs when the interval crosses its fictitious leap day.

Each date operand must be a fixed-row or same-row Date field reference; Number,
Text, arithmetic, and function operands are refused. An absent optional Date
causes a runtime `FailedDependencies` failure naming that reference, which
`IFERROR(YEAR([r.opt]), 0)` can catch. References remain dependencies for
recalculation, including inside `IFERROR`. `TODAY()` is deferred to 1.1.
The functions persist in `.roproj/v3`; frozen `.roproj/v1/v2` and direct
`.ro/v2` refuse them. A1 and XLSX support are deferred to the next PR.

ROUND decides on the decimal the user sees, not on a scaled binary64 product.
It takes the shortest decimal text that round-trips to the input Number,
rounds that decimal half away from zero at the requested place, and parses the
result back to binary64. Integral inputs are unchanged, and a decimal with no
more places than requested is returned as is, so large values never drift.
For example, ROUND(2.675, 2) = 2.68, ROUND(1.005, 2) = 1.01 (binary64 scaling
would give 1.00), ROUND(0.5, 0) = 1, ROUND(-0.5, 0) = -1, and
ROUND(1e15, 10) = 1e15.
ROUNDUP and ROUNDDOWN use the same shortest round-trip decimal: ROUNDUP rounds
away from zero and ROUNDDOWN truncates toward zero. For example,
ROUNDUP(1.1, 1) = 1.1, ROUNDDOWN(2.3, 1) = 2.3,
ROUNDUP(-1.21, 1) = -1.3, and ROUNDDOWN(-1.29, 1) = -1.2.
Percent spelling shifts the literal's decimal exponent by -2 before binary64
conversion; canonical projection may write the equivalent Number, e.g. `0.5`.

The new bound operations round-trip in canonical `.roproj/v3` and direct `.ro/v2`.
Frozen `.roproj/v1/v2` and legacy direct `.ro/v1` refuse them. XLSX formulas use
IF/IFERROR/AND/OR/NOT/ROUND/ABS/ROUNDUP/ROUNDDOWN/ISBLANK and the same comparison operators; percent literals
may be written as their equivalent Number. Existing arithmetic, binary min/max,
and same-row references retain their meanings and bounds.

### Typed Excel functions in v4

Double-quoted text literals use doubled quotes for a quote inside the value.
`IF` can return Text from either branch. A comparison with a text literal or
`TEXT` result supports `=` and `<>`, including against a declared Text cell.
Text equality uses Unicode lowercase folding. `TEXT(value, "format")` formats
a Number or Date as Text, and `DATE(year, month, day)` returns a Date. A
declared target checks the calculated type. The [v4 DTO delta](roproj-format-v4.md)
lists the supported format codes and date rules.

## Deterministic Number contract

The following rules are Accepted under ADR-0018.

| Area | Accepted rule |
| --- | --- |
| Domain | `Number` is a finite IEEE 754 binary64 value. |
| Non-finite values | NaN and positive/negative infinity are invalid at every semantic ingress and never become values. |
| Semantic zero | IEEE `-0` and `+0` are one value, represented canonically as positive zero. |
| Literals | Convert the exact decimal value to nearest binary64 with `roundTiesToEven`; an infinity result is a literal failure. |
| Arithmetic | Each AST `+`, `-`, `*`, or `/` is one binary64 operation rounded to nearest, ties to even. |
| Evaluation order | Evaluate left child before right child and validate/normalize each node result before its parent. |
| Rewriting | Do not reassociate, fuse, contract, or substitute extended-precision operations. |
| Division | A normalized zero divisor, of either IEEE sign, is `DivisionByZero`, including `0 / 0`. |
| Overflow | A non-finite result is `NonFiniteResult`; it never flows to another node. |
| Subnormal and underflow | Preserve finite subnormals and gradual underflow; flush-to-zero is forbidden. A correctly rounded zero is valid and normalized. |
| Equality | Compare exact normalized binary64 encodings. No implicit epsilon or tolerance exists. |
| `min` / `max` | Compare normalized finite operands in numeric order and normalize the selected result; the equal-zero case always yields semantic positive zero. |
| Integer-looking input | It is still binary64. There is no separate safe-integer rejection; beyond `2^53`, adjacent mathematical integers may convert to the same Number. |
| Locale | Parsing and semantic formatting are locale-independent. |

Every semantic numeric ingress and every operation result therefore performs
the same boundary operation:

1. reject NaN or infinity; and
2. if the result compares equal to zero, replace its encoding with positive
   zero.

An integer-looking Number remains binary64 and does not promise arbitrary
integer precision. Its source decimal spelling is not preserved as numeric
meaning. Exact integer, decimal, fixed-point, and money types require explicit
future types and explicit conversions; they cannot silently change the meaning
of `Number`.

### Operation sequencing and comparison

The written bound tree fixes the arithmetic sequence. For example, `(a + b) +
c` and `a + (b + c)` remain different ASTs and may produce different finite
bits. An implementation may optimize only when the observable normalized
result and failure are identical to evaluating that tree node by node.

Number equality, calculated-impact comparison, cached-result comparison, and
numeric conformance checks use exact normalized value equality.

Formula-definition equality and no-op detection instead compare the complete
typed bound AST structurally: node kind, tree shape, stable references, and
normalized literal bits. For example, `1 + 1` and `2` are different definitions
even when they currently calculate to the same Number. A dependency-changing
formula edit is likewise reported by semantic diff even when calculated impact
is unchanged. Cache identity covers both the bound definition and dependency
outcomes.

Number comparisons use exact normalized binary64 equality and numeric order.
Approximate comparison would require an explicit operator or function with its
own contract.

The current `min` and `max` are binary operations, not reductions. Future
formula-language aggregation must specify stable input order and may not
silently reassociate floating-point work. ADR-0036's fixed
`KeyedGroupedSumDefinition` is a separate saved live definition family, not a
formula-language aggregate or an `Expression` extension.

## Persisted Number spelling

For a representation version that adopts ADR-0018, the Accepted canonical JSON
token is the RFC 8785 §3.2.2.3 / ECMAScript `Number::toString` radix-10,
Note-2-enhanced shortest-roundtrip spelling.

This adopts only that numeric primitive. Tachiko retains its own whitespace,
member-order, collection-order, and Unicode profile and MUST NOT claim full RFC
8785/JCS conformance.

Before conversion, the adopting representation/version profile applies its
explicit complete-input and JSON-number-token resource limits. Exceeding either
limit is a structural representation-limit failure and the token is not passed
to Number conversion. It is not a literal, overflow, underflow,
`NonFiniteResult`, or other Number semantic failure. Exact limits belong to the
representation/profile and #74, not to this formula semantic invariant.

For every syntactically valid RFC 8259 JSON number token admitted by those
limits, the reader interprets it as an exact decimal and converts it to nearest
binary64 using `roundTiesToEven`. Conversion to infinity is rejected. A finite
subnormal or correctly rounded underflow to zero is valid, and either zero sign
normalizes to positive zero. Lexical distinctions such as `1`, `1.0`, and
`1e0` are not semantic and re-encode identically. A writer never rounds an
already-semantic Number.

The token must parse through that conversion to the same normalized semantic
value. Semantic zero always writes as `0`. Initial required vectors include:

| Binary64 bits | Canonical token |
| --- | --- |
| `0000000000000000` | `0` |
| `8000000000000000` | `0` |
| `0000000000000001` | `5e-324` |
| `8000000000000001` | `-5e-324` |
| `7fefffffffffffff` | `1.7976931348623157e+308` |
| `ffefffffffffffff` | `-1.7976931348623157e+308` |
| `444b1ae4d6e2ef50` | `1e+21` |
| `3eb0c6f7a0b5ed8d` | `0.000001` |

Ordinary serializer output is not normative. The current `serde_json` version
emits `1e-6`, whereas the adopted ECMAScript rule emits `0.000001`; storage work
must use the normative corpus rather than assume dependency conformance.

Source text remains a separate ADR-0014 projection. Source `-0` binds as
semantic positive zero and canonical authoring text emits `0` for that literal;
round-trip is judged by normalized semantic value rather than a discarded raw
zero sign.

Legacy direct-`.ro/v1` bytes remain immutable historical compatibility data.
Explicit migration to a representation adopting ADR-0018 maps either legacy
zero sign to semantic positive zero and writes the new version's token.

Opening or decoding legacy v1 alone does not apply ADR-0018 semantics. An
operation requiring the current engine first creates an explicit,
version-labelled migration candidate. That candidate may be in memory, but it
does not rewrite durable source without an explicit save. Any retained legacy
evaluator is version-scoped and does not claim ADR-0018 conformance.

## Dependency graph

A formula value node is the stable `(EntityId, FieldId)` pair of one numeric
field instance. An edge points from a formula value node to a referenced value
node:

```text
formula value node -> referenced value node
```

Static dependency extraction walks the typed bound AST without evaluating it,
deduplicates repeated references, and returns a deterministic set. A column
total contributes one edge per current entity of its schema, so the edges of a
formula that reads a column follow that schema's row membership. The reverse
index is derived from those edges. Dependency and reverse-dependency indexes are
runtime state under ADR-0015 and must be rebuildable from canonical bound
formulas.

A self-edge or strongly connected component with more than one value node is a
cycle. Semantic cycle classification uses the induced formula-node subgraph
after excluding nodes with structural or binding/type/stale-target failure.
Graph validation identifies the complete mathematical set of cyclic SCC member
sets in that eligible subgraph. Extracted dependencies still retain every
statically available edge, including edges incident to an excluded node.

Eligible SCC membership is semantic; SCC iteration order and a particular cycle
path/witness are not. #23 owns diagnostic ordering and witness presentation, so
the formula contract neither orders opaque IDs nor freezes an SCC algorithm.

## Full and incremental recomputation

Fresh full recomputation is the Accepted correctness oracle:

1. validate each bound expression and assign node-keyed structural or
   binding/type/stale-target failures;
2. extract every statically available edge and find cyclic SCCs among formula
   nodes without an earlier failure;
3. assign each cyclic member a cycle failure;
4. process every remaining formula dependency-first: assign dependency failure
   if a directly required value in its selected evaluation path failed,
   otherwise evaluate it; and
5. return either the complete normalized value map or a stable-value-node-keyed
   semantic failure map.

Independent acyclic components may be evaluated when another component fails,
but a failed calculation publishes no partial `CalculationState` or partial
semantic mutation. Cycle outcomes contain their SCC member set. Dependency
failures contain the set of directly required failed value nodes. Within one
expression, local evaluation and failure selection remain left-to-right. The
order among independent ready nodes is not semantic because evaluation is pure.

Each value node has at most one primary semantic failure. Phase precedence is:

```text
structural
  -> binding / type / stale target
  -> cycle
  -> failed dependency
  -> local evaluation
```

Once a node receives a failure, later phases do not overwrite or add another
primary failure. Binding/dependency phases record the set of all directly
discovered failing targets for that phase. Local expression evaluation selects
the first failure in left-to-right AST order. #23 may present additional
non-primary evidence but cannot change the primary semantic outcome.

The current Provisional Rust API exposes this authority as
`calculate_complete(&Document) -> CalculationOutcome`:

- `CalculationOutcome::Complete(Calculation)` contains the complete normalized
  value map and static dependency map;
- `CalculationOutcome::Failed(CalculationFailures)` contains the complete
  stable-value-node-keyed primary failure map and every statically extracted
  dependency set, but no successful value map; and
- `calculate()` remains a compatibility convenience that projects the first
  stable-node-keyed primary failure into the historical `CalculationError`
  family. Its derived cycle witness is presentation evidence, not SCC authority.

Incremental recomputation is allowed only when observationally equivalent to
that oracle. A dirty root is every value node whose definition, existence,
declared type, bound-expression validity, normalized value, or local failure
outcome may have changed. This includes target deletion/restoration,
missing-to-present transitions, schema numeric-type changes, and added, removed,
rebound, or replaced formulas.

Edge updates consider both the old and new graph. The dirty set is those roots
plus the union of their old-graph and new-graph reverse transitive dependent
closures. Dirty formulas recompute dependency-first. An operation whose impact
cannot be classified safely discards affected derived state and falls back to
the full oracle.

Equivalence compares normalized result bits, complete bound-AST definition
equality, failure class and stable subject-ID sets, dependency sets, and cyclic
SCC membership in the eligible induced subgraph after every operation. Map/set
iteration order, a selected cycle witness, message wording, severity, UI
location, source spans, and temporary invalid editing behavior remain
non-semantic #23 concerns.

Calculated values and calculation caches are derived runtime state. A cache key
must cover the formula semantic-contract version, bound expression, and
normalized dependency outcomes. Exact hash, collection, residency, and eviction
mechanisms are Provisional. Parallel evaluation is Deferred; if added later it
must be observationally equivalent to the serial oracle.

## M04 Semantic API composition boundary

ADR-0020's Issue #32 amendment promotes formula reasoning, read-only scenario
evaluation, and a typed formula-update Command at the Semantic API/workspace
boundary. It does not create new formula-engine meaning.

- Formula reasoning projects the existing typed bound expression, stable
  dependencies/dependents, authoritative calculation outcome, and applicable
  validation facts. Exact public projection types are not the internal Rust
  AST contract.
- A scenario derives one transient candidate from an exact source snapshot,
  applies one bounded ordered set of stable-ID overrides to fields whose
  current semantic values are Numbers rather than Formulas, and invokes this
  specification's same full calculation oracle. Workspace validation then
  applies ADR-0019 to that candidate. No scenario publishes canonical state or
  creates a second evaluator, dependency graph, or failure policy.
- A formula-update authoring request uses the existing bounded parse, bind,
  type-check, static-dependency, and validation pipeline. Its Semantic API
  Command binds the complete typed expression and stable references before
  ADR-0024 proposal identity is issued.

Scenario provenance, authorization, proposal lifecycle, and result projection
belong to the Semantic API/application boundary, not this pure engine. Issue
`#144` supplies the first provider-neutral implementation and conformance
evidence at that boundary.

## Function and capability boundary

Accepted Milestone 02 functions are only the pure, total-on-valid-input
two-argument `min` and `max`, subject to the failure and numeric rules above.

Parsing, binding, dependency extraction, graph validation, and evaluation are
pure and capability-free under ADR-0016. They do not read files, clocks, random
sources, networks, processes, plugins, or ambient locale. Extension functions,
impure/external computation, cross-document references, and plugin calls are
Deferred.

## Layered failures

The formula engine distinguishes these semantic layers without taking ownership
of #23's diagnostic envelope:

| Layer | Examples |
| --- | --- |
| Parse/structure | Invalid token, source/node/depth limit, non-finite literal |
| Binding/type | Missing address, ambiguous address, non-numeric target, stale stable target |
| Graph | Self-cycle or multi-node cycle |
| Evaluation | Missing dependency outcome, `DivisionByZero`, `NonFiniteResult`, dependency failure |

Canonical-authoring projection failure is a separate formula-service result,
not an evaluation failure or formula value. It carries the unresolved stable
`EntityId + FieldId` subject set and emits no source text. A rename projection
that exceeds 4,096 UTF-8 bytes is an operation/resource-limit rejection, not a
mutation of the formula definition.

Failures are not Number values and do not participate in arithmetic. A
dependency failure identifies the set of directly required failed value nodes;
formula-local arithmetic evaluates left-to-right and returns its first local
failure. #23 owns diagnostic ordering/presentation, durable codes, envelope
fields, severity, source locations, broader aggregation, and editing policy.

## Conformance and downstream ownership

The checked-in research probe executes the same 16 edge cases natively and as
`wasm32-unknown-unknown`; the typed result records and normalized bits are
byte-identical. The release gate also compiles the production semantic/formula
crates for both targets and executes one shared production-API corpus covering
normalized values, failures, dependencies/cycles, operation order, stable
binding, rename projection, and no-silent-retarget behavior. This is bounded
positive evidence, not a proof for every compiler or runtime.

Implementation and remaining ownership under Accepted ADR-0018:

- #70 implements the version-specific v2 semantic/DTO conversion, canonical
  Number writer, stable-ID binding/projection, and implementation-critical
  numeric/resource vectors without rewriting legacy direct-`.ro/v1` bytes.
- #40 owns final broad storage golden/negative conformance closure and
  independent corpus expansion.
- Formula-engine owns the complete failure oracle implemented by #90 under
  ADR-0018; #89 consumes it in the workspace validation report under ADR-0019.
  #95 implements retained incremental recomputation and generated mutation-
  sequence equivalence tests against that oracle.
- Runtime-export JSON has an independent version contract. Existing
  `runtime-export-v1` bytes/meaning remain frozen; the stable-identity transition
  deliberately bumps current output to runtime-export/v2 for normalized Number
  and opaque document identity.

Required numeric coverage includes threshold neighbors around `1e-6` and
`1e21`, smallest/largest subnormals, minimum normal, maximum finite,
round-trip-sensitive mantissas, ties-to-even, overflow, underflow, division by
both zero signs, normalized `min`/`max`, structural formula-definition diff, and
separate exact normalized calculated-impact comparison. Representation tests
must also prove that a token exactly at each declared token/input boundary
reaches syntax/semantic conversion, while a one-byte-over candidate fails as a
structural representation limit before exact-decimal conversion regardless of
the Number it would otherwise produce.

Required binding/projection coverage includes a deleted target, a missing
current address, an ambiguous/reused human address that no longer resolves to
the same stable IDs, and a valid renamed address. Every failure carries stable
IDs and emits no copyable formula. Rename coverage includes the exact 4,096-byte
and 4,097-byte cases above and proves atomic preservation of the old human key,
stable IDs, and bound AST on rejection.

## Current implementation limits

- `calculate_complete` intentionally remains the full-document oracle.
  `RetainedCalculationState` is a Provisional runtime-only evaluator used by
  the resident workspace; it is rebuildable, non-serialized, and falls back to
  the full oracle when its caller cannot classify impact safely.
- The full outcome implements the Accepted structural → binding/type/stale
  target → cycle → failed dependency → local evaluation precedence. A failed
  outcome publishes no partial `Calculation`.
- The portable conformance corpus executes the same production implementation
  natively and as `wasm32-unknown-unknown` and compares complete stable formula
  observations. It is not an independent second-language implementation.
- Issue `#144` implements the first Provisional provider-neutral workspace
  formula-reasoning, scenario, and formula-update lifecycle slice, plus CLI
  read projections and native/WASM conformance evidence. Public wire/SDK DTOs,
  AI-facing mappings, and transport remain Deferred.

## Deferred language features

- aggregate clauses and general reductions beyond the saved forms [column
  totals](#column-totals) and [conditional
  aggregates](#conditional-aggregates) admit; ADR-0036's fixed saved live
  definition remains outside this formula language, and the remaining general
  aggregation work is tracked as Sheet issue #292 P0-06;
- lookups and schema-level computed defaults; ADR-0036 admits only its explicit
  exact-Text lookup as a non-formula semantic family;
- user-defined or extension functions;
- formula/schema/structure mutation inside scenarios;
- persisted scenario objects, parameter sweeps, simulation, optimization,
  solver/statistical behavior, and randomness;
- cross-document references;
- persisted dependency indexes or calculated-value caches;
- exact integer, decimal, fixed-point, and money types; and
- parallel evaluation.

## Related

- [ADR-0014](../decisions/ADR-0014-computational-formula-authoring.md)
- [ADR-0015](../decisions/ADR-0015-stable-semantic-identity.md)
- [ADR-0016](../decisions/ADR-0016-milestone-02-rust-crate-layering.md)
- [ADR-0017](../decisions/ADR-0017-versioned-storage-and-canonical-representation.md)
- [ADR-0018](../decisions/ADR-0018-bound-formulas-and-deterministic-binary64.md)
- [ADR-0020](../decisions/ADR-0020-first-class-headless-semantic-api.md)
- [Formula numeric semantics evidence](../research/2026-08-22-formula-numeric-semantics.md)
- [Canonical JSON profile](canonical-json-profile.md)
- [#23](https://github.com/nurockplayer/tachiko-work/issues/23)
- [#24](https://github.com/nurockplayer/tachiko-work/issues/24)
- [#32](https://github.com/nurockplayer/tachiko-work/issues/32)
- [#40](https://github.com/nurockplayer/tachiko-work/issues/40)
- [#74](https://github.com/nurockplayer/tachiko-work/issues/74)
