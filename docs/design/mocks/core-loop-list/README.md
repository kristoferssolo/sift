# List: visual direction and core-loop layout

[`index.html`](index.html) is the approved mock for Sift's visual direction and its price check layout. It replaces the Reliquary direction from D1 ([ADR 0011](../../../adr/0011-design-system.md)). Open it in a browser; it is one self-contained file with no network requests apart from the Trade link.

## What it shows

One price check card on a flat blue-grey panel, top to bottom:

- A header with the game and league selectors and a close button (Esc).
- The item name and base type, with a small loot-filter verdict beside them.
- The item's mods inline, each with a checkbox and editable min and max bounds. Clicking a mod includes it, typing or scrolling adjusts a bound and right-clicking clears it.
- The match count, an online-only toggle and a link to the league's trade page.
- Four listings with price, item level and age.

The game selector switches between a PoE1 ring ([`rare-ring-basic.txt`](../../../../crates/sift-item/tests/fixtures/poe1/rare-ring-basic.txt)) and a PoE2 ring ([`ee2-rare-with-implicit.txt`](../../../../crates/sift-item/tests/fixtures/poe2/ee2-rare-with-implicit.txt)), both from the item parser fixtures. The card narrows down to phone width, and text meets WCAG AA contrast on the panel.

Prices, listings, match counts and filter verdicts are simulated in the page. Nothing is sent to the trade API, and the Trade link opens the selected league without the mock's filters.

## Fonts

The page embeds [Source Sans 3](https://github.com/adobe-fonts/source-sans) 3.052R Regular and Bold as WOFF data. Both are licensed under the SIL Open Font License 1.1, with Reserved Font Name "Source"; the copyright line and full licence text sit in the page's stylesheet next to the `@font-face` rules. The mock contains no Grinding Gear Games assets and never uses Fontin.

## Provisional token sheet

The `<style>` block opens with the provisional List token sheet: shared values in `:root` and per-game palettes in `[data-game="poe1"]` and `[data-game="poe2"]`. It keeps the key names and scopes of the generated [`tokens.css`](../../tokens.css) with the List values, so D6 can copy them into `tokens.toml`. Ornament tokens such as `--frame-corner` and `--medallion-size` are still present for schema compatibility but the List look does not use them. Component CSS takes its colours, lengths, fonts and durations from these properties.
