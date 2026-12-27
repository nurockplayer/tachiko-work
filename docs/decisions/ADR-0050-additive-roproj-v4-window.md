# ADR-0050: Additive .roproj/v4 window

## Status

Accepted

Authority: [Work #1133 lead decision](https://github.com/nurockplayer/tachiko-work/issues/1133#issuecomment-7284231650).

## Decision

This ADR amends [ADR-0017](ADR-0017-versioned-storage-and-canonical-representation.md)
only by naming the next editable representation, `.roproj/v4`. The frozen
v3 DTO and direct-ro/v2 keep their existing vocabulary and canonical bytes.
V4 inherits v3 and admits additive, separately approved constructs until the
1.1 freeze. Every addition specifies its DTO delta, strict admission, and
canonical fixtures.

Migration from v3 to v4 is identity on the document and its presentation.
Opening a v3 tree requires no conversion. Current writers choose the lowest
representable version, so a document without v4 constructs still writes v3.
A v3-only reader refuses a v4 version claim before interpreting its payload.

The first v4 constructs are a text literal, the case-insensitive `TEXT`
function with a literal format, and the `DATE` constructor. The operands and
format are part of the bound expression and retain their semantic meaning
on diff, merge, and reopen. Cached results remain derived. Typed text-returning
`IF` uses the existing conditional node with text expression branches.

Portable packages keep the v1 container and select the same lowest payload
version. The declared version selects the corresponding payload hash domain.
No new direct JSON writer is needed.

See the [v4 DTO delta](../specs/roproj-format-v4.md).

## Retained Excel formulas

Accepted on merge under the [#1426 Steward decision](https://github.com/nurockplayer/tachiko-work/issues/1426#issuecomment-8125364745)
and [Owner direction](https://github.com/nurockplayer/tachiko-work/issues/1426#issuecomment-8124556415).
The bounded import report cannot identify every retained result after transfer.
Work therefore stores [inert source text by stable scalar cell](../specs/roproj-format-v4.md#retained-excel-formulas)
in the v4 manifest. This keeps the original readable across devices without
embedding the workbook or relying on a host companion. Sharing that text
requires [disclosure before portable export](../specs/portable-package-v1.md#retained-excel-formula-disclosure).
Import eligibility and calculation are unchanged.
