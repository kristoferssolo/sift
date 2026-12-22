# Filter editor fixtures

Loot filters for the filter editor tests and the macOS demo
(`cargo run -p sift-app --example price_check`), which copies one to a
temporary folder and edits the copy.

| File | Covers |
| --- | --- |
| `poe1.filter` | Three tagged tiers of rare gear, one of them with a single base type, a decorating `Continue` rule, a hidden ring rule and untagged rules |
| `poe2.filter` | The same for a PoE2 body armour |

Both are written by hand for Sift from the public item filter reference
(`pathofexile.com/item-filter/about`) and licensed `MIT OR Apache-2.0`, like
Sift. The tier tags follow the style of FilterBlade's; no third-party filter
is committed.
