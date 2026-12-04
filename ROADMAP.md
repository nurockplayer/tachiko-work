# Tachiko Work Product Roadmap

The [mission](docs/vision/mission.md#product-adoption-and-strategic-levels)
sets the adoption goal. Work supplies the shared semantic engine and practical
spreadsheet interoperability for Sheet and future clients. The
[repository-wide roadmap](docs/product/product-roadmap.md) and
[GitHub Project](https://github.com/users/nurockplayer/projects/2) track broader
product maturity and dependencies.

## 1.0 scope

The [MVP 1.0 scope decision](https://github.com/nurockplayer/tachiko-work/issues/668#issuecomment-6802890344)
prioritized common spreadsheet functions and 10,000-row workflows. A
[later Owner decision](https://github.com/nurockplayer/tachiko-work/issues/668#issuecomment-7066971874)
restored Auto columns, blank workbooks, and sparse editing to 1.0. Here,
**Shipped on main** means the Work source contains the capability.

| Capability | Status |
| --- | --- |
| Tracker and Budget use `working_size` | Shipped on main in [#792](https://github.com/nurockplayer/tachiko-work/pull/792). |
| Numeric formulas `IFERROR`, `ABS`, `ROUNDUP`, and `ROUNDDOWN` in A1 and XLSX | Shipped on main in [#795](https://github.com/nurockplayer/tachiko-work/pull/795) and [#793](https://github.com/nurockplayer/tachiko-work/pull/793). |
| Column date format, alignment, wrap, and width through the kit | Shipped on main in [#780](https://github.com/nurockplayer/tachiko-work/pull/780) and [#796](https://github.com/nurockplayer/tachiko-work/pull/796), with [XLSX export](https://github.com/nurockplayer/tachiko-work/pull/781) and [import](https://github.com/nurockplayer/tachiko-work/pull/783). |
| Table rename, add, and delete through the kit | Shipped on main in [#772](https://github.com/nurockplayer/tachiko-work/pull/772) and [#775](https://github.com/nurockplayer/tachiko-work/pull/775). |
| Exact `VLOOKUP`, `XLOOKUP`, and `INDEX`/`MATCH` in A1 and XLSX | Shipped on main in [#806](https://github.com/nurockplayer/tachiko-work/pull/806). |
| `YEAR`, `MONTH`, `DAY`, `WEEKDAY`, and `DAYS` in A1 and XLSX | Shipped on main in [#801](https://github.com/nurockplayer/tachiko-work/pull/801). The [formula reference](docs/engineering/formula-authoring-reference.md) records `TODAY()` as deferred to v1.1. |
| Bounded 10,000-row XLSX and CSV import/export with typed capacity refusals | Shipped on main in [#735](https://github.com/nurockplayer/tachiko-work/pull/735), [#736](https://github.com/nurockplayer/tachiko-work/pull/736), and [#803](https://github.com/nurockplayer/tachiko-work/pull/803). See [formula-bearing XLSX qualification](docs/engineering/678-stage5-5c-qualification.md). |
| Auto scalars and formulas with tagged outcomes, blank headerless workbooks, sparse writes, and header promotion | Shipped on main in [#892](https://github.com/nurockplayer/tachiko-work/pull/892), [#950](https://github.com/nurockplayer/tachiko-work/pull/950), [#900](https://github.com/nurockplayer/tachiko-work/pull/900), [#925](https://github.com/nurockplayer/tachiko-work/pull/925), and [#926](https://github.com/nurockplayer/tachiko-work/pull/926). |
| Row insertion at a selected position, costed separately in the original decision | Shipped on main in [#879](https://github.com/nurockplayer/tachiko-work/pull/879). |
| Per-reference row modes, costed separately in the original decision | Broader relative-row behavior remains limited. [#943](https://github.com/nurockplayer/tachiko-work/pull/943) shipped column anchoring for sideways copy. |
| 1.0 format freeze and release | The [vocabulary and reader corpus](https://github.com/nurockplayer/tachiko-work/pull/1076) shipped on main. [#579](https://github.com/nurockplayer/tachiko-work/issues/579) tracks the release freeze gate. The workspace is 1.0.0. The first GitHub Release and distribution pipeline are separate work under the [constitutional audit](https://github.com/nurockplayer/tachiko-work/issues/374#issuecomment-7412399807). |

## v1.1 work

[ADR-0050](docs/decisions/ADR-0050-additive-roproj-v4-window.md) governs the
additive v4 format window. Some capabilities deferred from the original 1.0
scope have since shipped on main. [#1136](https://github.com/nurockplayer/tachiko-work/pull/1136)
added text literals, text-returning `IF`, `TEXT`, and `DATE`.
[#1203](https://github.com/nurockplayer/tachiko-work/pull/1203) added stored row
sort, and [#954](https://github.com/nurockplayer/tachiko-work/pull/954) added
stored worksheet order and moves.

The [later v1.1 deferral decision](https://github.com/nurockplayer/tachiko-work/issues/668#issuecomment-7260226421)
covers the remaining Auto and positional A1 work. Slices already shipped on
main include mixed XLSX source types imported as Auto
([#1197](https://github.com/nurockplayer/tachiko-work/pull/1197)), typed
vertical range aggregates ([#1200](https://github.com/nurockplayer/tachiko-work/pull/1200)),
their partial-range XLSX round trip ([#1206](https://github.com/nurockplayer/tachiko-work/pull/1206)),
and AutoSum ([#1221](https://github.com/nurockplayer/tachiko-work/pull/1221)).
The remaining scope includes broader Auto operations and retyping, plus
[raw A1 authoring into unallocated targets](https://github.com/nurockplayer/tachiko-work/issues/944).

The original v1.1 list also deferred text concatenation, `LEFT`, `EDATE`,
and `EOMONTH`, along with conditional-format evaluation and authoring and
incremental entity add/remove. The
[stored rule vocabulary](docs/decisions/ADR-0049-stored-presentation.md) is on
main. The [constitutional audit's v1.1 priorities](https://github.com/nurockplayer/tachiko-work/issues/374#issuecomment-7412399807)
include splitting spreadsheet interop and client-host runtime out of the WASM
adapter and continuing the Excel formula and save-in-place work.
