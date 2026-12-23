# Economy audit fixtures

Loot filters and poe.ninja responses for the economy audit tests and the
macOS demo (`cargo run -p sift-app --example price_check`).

| File | Covers |
| --- | --- |
| `poe1.filter` | Four tiers of orbs, the last one hidden, three of divination cards and two of fragments; one rule for bigger stacks and one that depends on the area |
| `poe2.filter` | Four lettered tiers of currency, the last one hidden, and two numbered ones each of essences and runes |
| `poe1-prices.json` | The dense overviews feed: items out of tier, a price that jumped today (`Orb of Alteration`) and one with three days of history (`The Lover`) |
| `poe2-currency.json`, `poe2-essences.json`, `poe2-runes.json` | The exchange overviews: the same, and a price from three traded units (`Armourer's Scrap`) |

Both filters are written by hand for Sift from the public item filter
reference (`pathofexile.com/item-filter/about`). Their tier tags follow the
style of FilterBlade's; no third-party filter is committed. Every price,
volume and history was invented in the shapes of the `sift-pricing` fixtures;
none was captured from poe.ninja. All files are licensed
`MIT OR Apache-2.0`, like Sift.
