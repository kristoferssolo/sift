# Filter fixtures

Loot filters for `sift-filter` tests. The directory names the game a filter
is parsed for.

Every filter here is written by hand for Sift from the public item filter
reference (`pathofexile.com/item-filter/about`) and is licensed
`MIT OR Apache-2.0`, like Sift. No third-party filter is committed: the
common community filters do not grant redistribution under terms Sift can
accept, so these files exercise the syntax instead.

| File | Covers |
| --- | --- |
| `poe1/showcase.filter` | Every value type, operators, `Continue`, tier tag comments, tabs and spaces, all actions |
| `poe1/crlf-bom.filter` | CRLF line endings and a UTF-8 byte order mark |
| `poe2/showcase.filter` | `PoE2`-only conditions, `Minimal`, an `Import` before the catch-all |
| `poe2/mixed-endings.filter` | Mixed LF, CRLF and lone CR endings, lowercase keywords, an unknown keyword, malformed lines and no final newline |
| `poe1/tiers.filter` | Tier tags in the FilterBlade style, a disabled tier, and base lists that cannot trade names |
| `poe2/tiers.filter` | The same tags with CRLF line endings and no final newline |

`.gitattributes` keeps Git from rewriting line endings. Tests generate the
2 MB performance input instead of committing it.
