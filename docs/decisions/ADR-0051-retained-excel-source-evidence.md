# ADR-0051: Retained Excel sources in semantic delta and conflict v2

## Status

Accepted

Decision issue: [#1433](https://github.com/nurockplayer/tachiko-work/issues/1433).
The [Owner resolution and Steward decision](https://github.com/nurockplayer/tachiko-work/issues/1433#issuecomment-8129216435)
settle the disclosure question under [#1426](https://github.com/nurockplayer/tachiko-work/issues/1426).

Amends: [ADR-0041](ADR-0041-bounded-durable-field-constraints.md)'s logical
v2 successors to [ADR-0030](ADR-0030-canonical-semantic-delta.md) and
[ADR-0031](ADR-0031-semantic-merge-conflict-protocol.md), following the
[ADR-0044](ADR-0044-saved-definition-facts-in-semantic-delta-conflict-v2.md)
precedent for explicitly amending closed evidence vocabularies.

Specified by: [Semantic Diff](../specs/semantic-diff-spec.md#retained-excel-sources-in-v2)
and [Conflict Resolution](../specs/conflict-resolution.md#retained-excel-sources-in-v2).

## Context

Under [native v4](../specs/roproj-format-v4.md#retained-excel-formulas),
typing 10 over a retained 10 removes the source. Scalar-only evidence would
lose that edit. Merging an independent source facet could attach an old
formula to a replacement value. Publishing the full reversible fact in a
review would reveal even a deleted formula.

## Decision

For each schema-qualified stored cell, compare, retain and reconcile one
complete typed value with its optional inert source. Use exact internal facts
for equality, conflict identity, approval binding and local restoration.
Keep existing v2 targets, kinds and ranks. Unmarked entries retain their
existing meaning and evidence without a required new member. A document with
no records needs no upgrade. Frozen v1 must refuse any marked input.

This changes logical evidence only. It preserves v4 bytes, legacy omission,
the existing import eligibility rules and [#1425 HOLD](https://github.com/nurockplayer/tachiko-work/pull/1425#issuecomment-8085408489).
It grants no execution, public DTO, codec or new history access. Realization
requires separate Ready issues and executable seeds under
[#1431](https://github.com/nurockplayer/tachiko-work/issues/1431) and its parent.

### Disclosure boundary

Apply [ADR-0026](ADR-0026-scoped-semantic-authorization-and-approval.md)
independently of comparison scope. Check the protected document occurrence,
operation family and disclosure coverage for each revealed subject in the
relevant states, including old and new schema membership and suppressed
children. Review, proposal, mutation and approval rights alone grant no read.
Without Query coverage or an authorized disclosure-safe approval projection,
withhold even status. Deny review or approval if required evidence cannot
be supplied safely. Recheck access on disclosure. Revocation or a different
occurrence with matching IDs cannot reuse earlier access.

A refusal must not reveal that a source exists. By the
[Owner decision on #1438](https://github.com/nurockplayer/tachiko-work/issues/1438#issuecomment-8168033665),
issuing a proposal that marked documents do not support requires live Query
on the whole document for every operation family in the request, in addition
to Propose. This applies to every document, marked or not, and covers all
frozen v1 proposals and every v2 request that is not made up only of
`SetFieldValue` and `UnsetField`. Without that Query, both kinds of document
return the same refusal and issue no proposal. With it, a marked document
still refuses the request as unsupported. v2 requests made up only of those
two commands keep their Propose rules, and execution authority is unchanged.

Publication must not reveal a source either. A v2 batch may restore every
value it writes, so that removing sources is its only net effect. Without
sources that batch publishes nothing. The publication guard therefore refuses
it, as for an unmarked document, unless the executor then has live Query on at
least one cell whose source it removes. This does not apply to a proposal with
an explicit same-value write, which is issued only to an originator who may
read about that source.

Ordinary review may expose only **added**, **changed** or **removed** about
the source, relative to the prior state (base to each side for conflicts).
Emit no source status for exact equality. Existing permissions still govern
scalar and target disclosure. Apply this projection recursively to complete
parents, receipts and conflict explanations. Never expose bodies, excerpts,
lengths, source-derived hashes or other fingerprints, or workbook bytes in
general transport, logs or diagnostics. This includes derived conflict IDs,
debug output and refusal paths. A status cannot substitute for exact internal
comparison, identify a resolution or authorize replay.

Exact text is visible only in an authorized document view of the current
state. Reading evidence grants no historical viewer or new endpoint. Local
Undo may restore a prior source as current under existing authority. The
[portable disclosure rule](../specs/portable-package-v1.md#retained-excel-formula-disclosure)
still requires explicit consent for the matching nonempty snapshot and
includes every current source, including hidden cells, with no history.

### Required privacy walkthrough

Compare independent admitted snapshots of the same cell with scalar 10
and respective bodies A (`OLD_SENTINEL()`) and B (`NEW_SENTINEL()`).
Authorized review reports changed in either direction. A reviewer limited
to a different cell gets neither status nor body. A stale approval cannot
select another edit with the same status.

Starting from A alone, type 10 over 10. Review reports removed. Authorized
Undo restores A and reports added. A confirmed export after Undo contains
only A of this pair. Redo removes A again and invalidates that consent.
After clearing the cell, neither body may occur in any exported entry.
Inspect review payloads, parent facts as rendered, errors and logs in both
examples for either sentinel and derived identifiers or lengths. None may escape.
