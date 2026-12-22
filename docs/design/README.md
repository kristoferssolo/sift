# Sift design

Approved static mocks and the visual decisions behind them. See [ADR 0011](../adr/0011-design-system.md) for the design system and the mock-first workflow.

| Path | What it is |
| --- | --- |
| [`tokens.css`](tokens.css) | CSS custom properties generated from [`crates/sift-theme/tokens.toml`](../../crates/sift-theme/tokens.toml) (D2); every new mock links it |
| [`mocks/tabbed/index.html`](mocks/tabbed/index.html) | Selected layout and colours (tabbed, D7), PoE1 and PoE2; see its [README](mocks/tabbed/README.md) |
| [`mocks/tabs/`](mocks/tabs/README.md) | Approved economy audit, regex, history and settings tabs (D8), PoE1 and PoE2 |
| [`mocks/glacier.html`](mocks/glacier.html) | Approved app icon rendering (D5) |

## Visual direction

**Selected: the tabbed layout**, variant "A · Close", chosen by the user on 2026-12-22 as the layout and colour reference (D7). It replaces List ([ADR 0011](../adr/0011-design-system.md)).

One compact window with a tab bar: price check, filter editor, economy audit, regex, history and settings, with unfinished tabs clearly marked. The last four have their own [mocks](mocks/tabs/README.md) (D8). The panel is flat and near-black with no ornament. A warm accent marks the open tab, the main action, included mod values and prices. PoE1 is a neutral near-black with orange and PoE2 a blue-black with paler amber; the layout and type are the same for both. The window narrows to phone width, and text meets WCAG AA contrast.

The price check tab keeps List's inline mod rows with editable min and max bounds. It adds chips for links or sockets, quality, item level and base type, a Search button, and scrolling listings that expand to the full item with a whisper or hideout button.

Font: [Source Sans 3](https://github.com/adobe-fonts/source-sans) Regular and Bold, under the SIL Open Font License 1.1, carried over from List and vendored in D6. Fontin is never used, and the mock contains no Grinding Gear Games assets. All prices, listings and filter data in the mock are simulated.

### Earlier directions

The first D1 round ([#11](https://github.com/kristoferssolo/sift/pull/11)) selected **Reliquary**: gilt hairlines on carved stone, filigree corners, a medallion for the item art and dotted listing leaders, set in Marcellus SC and EB Garamond. D2 and D3 below were built on it. The user later rejected Reliquary and every earlier core-loop layout, and selected **List** ([mock](https://github.com/kristoferssolo/sift/blob/10f3f926f3708b98d4251feb062e6e270f9d4ed3/docs/design/mocks/core-loop-list/index.html), D4): one flat, blue-grey price card with the mods inline and no tabs. D6 adopted it, and D7 replaced it with the tabbed layout. The Reliquary mock stays in Git history; its alternatives, Ironbound and Facet, remain in the history of the D1 pull request branch.

## D2 design tokens

[`crates/sift-theme/tokens.toml`](../../crates/sift-theme/tokens.toml) is the single token source. `cargo xtask codegen` writes the `sift-theme` Rust constants and [`tokens.css`](tokens.css); `cargo xtask codegen --check` (part of `just check`) and a freshness test fail on drift.

D2 first filled the file from the provisional Reliquary sheet. D6 replaced every value with the List mock's provisional sheet for both games and dropped the ornament tokens that only Reliquary used:

- **Removed:** the `frame-*` geometry (`inset`, `corner`, `corner-overhang`, `dot`, `dot-gap`), `medallion-size`, `glow-accent`, the surface sheen and shade (`surface-sheen-peak`, `surface-sheen-stop`, `surface-shade-stop`, `surface-shade`) and `separator-ornament` and `separator-fade`. The List sheet still carries them for schema compatibility, but nothing in the List look uses them.
- **Renamed:** `separator-gap` is `listing-row-height`, the only use the List mock makes of it.
- **Kept:** every colour, type, spacing, radius, motion, density, control and elevation token, with the List values. `color-frame` is the hairline and hover colour; `surface-alpha` is 1 because the List panel is opaque.

D7 took the values from the tabbed mock, whose `.close` rules override the sheet it was drawn on:

- **Changed:** the surfaces, `color-frame`, the dim and disabled text, `accent` and `on-accent`, the radii, the type sizes, `card-width` (now the window width), `listing-row-height`, `toggle-knob` (the checkbox size), `focus-offset` and `backdrop-base`. `color-frame-highlight` is the mock's edge for hovered fields and chips, the dim text colour.
- **Unchanged, because the mock keeps them:** the rarity and mod colours, and `positive` and `negative`, which also fill the pressed Show and Hide buttons.
- **Added:** `radius-lg` for the window, `control-row-height` for mod rows and `control-action-height` for Search, Open in Trade and Save.

D7 left the `sift-widgets` classes as they were; U3 gave `Primary` buttons, the open tab and the main action, their accent fill.

**Contrast.** A `sift-theme` test checks WCAG AA (4.5:1) for every text and background pair the tabbed look draws, in both games: every text, status, rarity and mod colour on the panel, on `surface-raised` and on `surface-sunken`; the text colours controls and rows use on the hover background, `color-frame`; and `on-accent` on `accent`, `positive` and `negative`. PoE2's disabled text reaches only 4.36:1 on `color-frame`, and the other status, rarity and mod colours are not tested there, so only the hover text colours may sit on a hovered control or row.

## D3 widget foundation, replaced in D6

D3 built a 9-slice frame primitive, a glow primitive, a texture atlas of original ornament SVGs and Marcellus SC and EB Garamond for Reliquary. D6 removed all of them, together with `cargo xtask atlas`, `assets/ornaments` and the `resvg` and `image` dependencies they needed; they remain in Git history. What stays and what replaced them:

- **Panel.** `widget::panel` is a container with the `Panel` class: the flat surface and the overlay elevation, with no frame art. `widget::hairline` draws a rule in the frame colour.
- **Theme catalogs.** `SiftTheme` styles buttons (`Primary` accent, `Secondary` raised, `Sunken` for controls on a raised row, `Ghost` text only, `Chip` a pill outlined in the accent while on, `Row` a whole listing), pick lists and their menus, scrollables with a thin scroller and no rail, checkboxes (accent fill when checked, the label turning from dim to the strong accent), text inputs (`Field`, and `Min` and `Max` for a joined bound pair, with a hairline on hover and the focus ring when focused), containers, rules and text.
- **Text.** Labels apply token tracking, OpenType small caps (`smcp`, which Source Sans 3 provides, as the mock's `font-variant-caps: small-caps`) and an optional text shadow through cosmic-text. Trailing tracking after the last glyph is trimmed so centred labels stay centred.
- **Fonts.** Source Sans 3 Regular and Bold are vendored in [`assets/fonts`](../../assets/fonts) and registered at startup; a test resolves each font role to its family, weight and upright style.
- **Gallery.** `cargo run --example gallery -p sift-widgets` shows a sample price card (header, item, mod rows with checkboxes and editable min and max bounds, market row and listings), every font role and text class, and the control states, for both games at 1.0, 1.25, 1.5 and 2.0 times the window scale. The card lives in `examples/card` so the render benchmark draws the same thing; the real one is the price check tab in `sift-ui`.
- **Cost** (measured in D6, before the D7 sizes). `just bench` runs `divan_render`. `record_card`, which resets the renderer, toggles a mod, rebuilds the card's view, diffs it into the persistent widget tree, lays it out and records it, takes about 11 µs on an Apple Silicon Mac. No Sift GPU primitive remains, so D3's budget for them (prepare and draw under 1 ms) holds trivially. `list_card` adds iced's headless render, GPU wait and pixel readback of the whole card: medians of 1.5 to 2.0 ms per frame across the four scales against 1.4 to 2.1 ms for `empty_frame`, so the card's own share is within the run-to-run noise of a fraction of a millisecond.
