# Sift design

Approved static mocks and the visual decisions behind them. See [ADR 0011](../adr/0011-design-system.md) for the design system and the mock-first workflow.

| Path | What it is |
| --- | --- |
| [`tokens.css`](tokens.css) | CSS custom properties generated from [`crates/sift-theme/tokens.toml`](../../crates/sift-theme/tokens.toml) (D2); every new mock links it |
| [`mocks/core-loop-list/index.html`](mocks/core-loop-list/index.html) | Selected visual direction and core-loop layout (List, D4), PoE1 and PoE2, with its provisional token sheet; see its [README](mocks/core-loop-list/README.md) |
| [`mocks/glacier.html`](mocks/glacier.html) | Approved app icon rendering (D5) |

## Visual direction

**Selected: List**, chosen by the user on 2026-12-21 as both the visual direction and the core-loop layout (D4). It replaces Reliquary, the D1 selection ([ADR 0011](../adr/0011-design-system.md)).

A flat, calm, blue-grey panel with no ornament. The card shows a small loot-filter verdict beside the item name, the mods inline with checkboxes and editable min and max bounds, then four listings with price, item level and age. Every control the price check needs is on the card, so reaching a mod takes no extra click. PoE1 is neutral grey and PoE2 blue-grey; the layout and type are the same for both. The card narrows to phone width, and text meets WCAG AA contrast on the panel.

Font: [Source Sans 3](https://github.com/adobe-fonts/source-sans) Regular and Bold, under the SIL Open Font License 1.1. The mock embeds both faces; D6 vendors them with their licence file. Fontin is never used, and the mock contains no Grinding Gear Games assets.

The mock's `<style>` block opens with a provisional token sheet in the key names and scopes of the generated [`tokens.css`](tokens.css). D6 copies its values into `tokens.toml` for both games. All item, price and filter data in the mock is simulated.

### Earlier directions

The first D1 round ([#11](https://github.com/kristoferssolo/sift/pull/11)) selected **Reliquary**: gilt hairlines on carved stone, filigree corners, a medallion for the item art and dotted listing leaders, set in Marcellus SC and EB Garamond. D2 and D3 below were built on it. The user later rejected Reliquary and every earlier core-loop layout, and selected List. The Reliquary mock stays in Git history; its alternatives, Ironbound and Facet, remain in the history of the D1 pull request branch.

## D2 design tokens

[`crates/sift-theme/tokens.toml`](../../crates/sift-theme/tokens.toml) is the single token source. `cargo xtask codegen` writes the `sift-theme` Rust constants and [`tokens.css`](tokens.css); `cargo xtask codegen --check` (part of `just check`) and a freshness test fail on drift.

D2 first filled the file from the provisional Reliquary sheet. D6 replaced every value with the List mock's provisional sheet for both games and dropped the ornament tokens that only Reliquary used:

- **Removed:** the `frame-*` geometry (`inset`, `corner`, `corner-overhang`, `dot`, `dot-gap`), `medallion-size`, `glow-accent`, the surface sheen and shade (`surface-sheen-peak`, `surface-sheen-stop`, `surface-shade-stop`, `surface-shade`) and `separator-ornament` and `separator-fade`. The List sheet still carries them for schema compatibility, but nothing in the List look uses them.
- **Renamed:** `separator-gap` is `listing-row-height`, the only use the List mock makes of it.
- **Kept:** every colour, type, spacing, radius, motion, density, control and elevation token, with the List values. `color-frame` is the hairline and hover colour; `surface-alpha` is 1 because the List panel is opaque.

**Contrast.** A `sift-theme` test checks WCAG AA (4.5:1) for every text and background pair the List look draws, in both games: every text, status, rarity and mod colour on the panel, on `surface-raised` and on `surface-sunken`; the text colours controls and rows use on the hover background, `color-frame`; and `on-accent` on `accent`. Disabled text, the frame highlight and several status, rarity and mod colours reach only 3.6 to 4.4:1 on `color-frame`, so only the hover text colours may sit on a hovered control or row.

## D3 widget foundation, replaced in D6

D3 built a 9-slice frame primitive, a glow primitive, a texture atlas of original ornament SVGs and Marcellus SC and EB Garamond for Reliquary. D6 removed all of them, together with `cargo xtask atlas`, `assets/ornaments` and the `resvg` and `image` dependencies they needed; they remain in Git history. What stays and what replaced them:

- **Panel.** `widget::panel` is a container with the `Panel` class: the flat surface and the overlay elevation, with no frame art. `widget::hairline` draws a rule in the frame colour.
- **Theme catalogs.** `SiftTheme` styles buttons (`Primary` raised, `Secondary` sunken, `Ghost` text only, all hovering to the frame colour), checkboxes (accent fill when checked, the label turning from dim to the strong accent), text inputs (`Field`, and `Min` and `Max` for a joined bound pair, with a hairline on hover and the focus ring when focused), containers, rules and text.
- **Text.** Labels apply token tracking, OpenType small caps (`smcp`, which Source Sans 3 provides, as the mock's `font-variant-caps: small-caps`) and an optional text shadow through cosmic-text. Trailing tracking after the last glyph is trimmed so centred labels stay centred.
- **Fonts.** Source Sans 3 Regular and Bold are vendored in [`assets/fonts`](../../assets/fonts) and registered at startup; a test resolves each font role to its family, weight and upright style.
- **Gallery.** `cargo run --example gallery -p sift-widgets` shows the List price card (header, item, mod rows with checkboxes and editable min and max bounds, market row and listings), every font role and text class, and the control states, for both games at 1.0, 1.25, 1.5 and 2.0 times the window scale. The card lives in `examples/card` so the render benchmark draws the same thing; the real card is U1.
- **Cost.** `just bench` runs `divan_render`. `record_card`, which toggles a mod, rebuilds the card's view, diffs it into the persistent widget tree, lays it out and records it, takes about 11 µs on an Apple Silicon Mac. That is all the List look asks of Sift: no Sift GPU primitive remains, so D3's budget for them (prepare and draw under 1 ms) holds trivially. `list_card` adds iced's headless render, GPU wait and pixel readback: fastest 1.7 to 2.1 ms per frame against 1.1 to 1.6 ms for `empty_frame`, with medians of 9 to 12 ms against 1.6 to 2.2 ms on a machine under load. Most of that time is GPU wait in iced's own quad and text pipelines, which D3's figure left out too; a probe of 120 plain quads alone adds about 1.6 ms to the median. Full-frame cost belongs to the windowed path that `sift-perf-harness` measures.
