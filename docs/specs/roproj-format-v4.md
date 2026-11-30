# .roproj/v4 DTO delta

[ADR-0050](../decisions/ADR-0050-additive-roproj-v4-window.md) authorizes
this additive representation. The [v3 contract](roproj-format-v3.md)
defines the inherited DTOs, tree layout, canonical member order and bounds.
The manifest uses `"format_version": 4`. Only these expression discriminators
are added. Members are required and written in the order shown.

| `op` | `args` | Meaning |
|---|---|---|
| `text_literal` | JSON string | Text, including doubled Excel quotes decoded to one quote. |
| `text_format` | `{"value": <expression>, "format": <string>}` | Format a Number or Date with the supported spreadsheet format codes. |
| `date_constructor` | `[<year>, <month>, <day>]` | Compute a Gregorian Date from three numeric expressions. |

The inherited expression bounds apply to all new expression operands. V3
rejects these discriminators. Current readers admit both versions through
manifest-first dispatch. Current writers emit v3 when the tree has no v4
expression. The semantic migration is identity.

Supported `TEXT` date codes are `yyyy`, `yy`, `m`, `mm`, `mmm`,
`mmmm`, `d`, `dd`, `ddd`, and `dddd`. Date names use English and
the tokens are case-insensitive. Numeric patterns support `0`, `0.00`,
`#,##0`, `#,##0.00` and percentage. Quoted and backslash-escaped
literals are kept in the result. `DATE` normalizes out-of-range month
and day arguments and uses the 1900 offset for year arguments from 0 to
1899. Dates use Work's Gregorian calendar.

The portable package uses `payload_format_version: 4` for this tree and
substitutes `tachiko.roproj/v4` in the payload hash domain. Its ZIP profile
and path list are inherited. V3 payloads retain their v3 hash domain and bytes.
