# Work 1.0 reader corpus

- `landed.roproj` has an empty headerless schema and a populated headerless
  ledger. The ledger exercises declared and Auto values, omitted blanks,
  names, constraints, field and worksheet order, row ranks, display formats,
  and all currently admitted expression tags. Its presentation contains a
  palette and cell fill override, column defaults and widths, visibility,
  title, footer and a conditional rule.
- `portable-landed.ro` holds the same exact tree in a 21-entry stored ZIP32
  package. `portable-unknown.ro` changes the rule's kind to `future_rule`.
  Its CRCs and payload root cover the altered bytes so rejection exercises the
  payload reader.
- `direct-landed.ro` contains the direct JSON subset of the ledger. It uses
  mixed whitespace and exercises each direct field type, value and expression
  tag, the number-format union and explicit field order.

The new vectors use fixed input bytes independent of the reader and writer
under test. The suites also read the earlier
[v3 tree and package goldens](../../../../../docs/research/fixtures/issue-519-portable-package-v1-v3),
the [legacy direct v1 golden](../all-v1-shapes.ro), and the
[direct v2 numeric golden](../direct-ro-v2-numeric-golden.ro).
