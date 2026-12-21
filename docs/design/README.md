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

[`crates/sift-theme/tokens.toml`](../../crates/sift-theme/tokens.toml) is the single token source. `cargo xtask codegen` writes the `sift-theme` Rust constants and [`tokens.css`](tokens.css); `cargo xtask codegen --check` (part of `just check`) and a freshness test fail on drift. A `sift-theme` test checks every text colour against WCAG AA on each game's worst-case surface.

The current values still come from the provisional Reliquary sheet; D6 replaces them with the List values. Changes made from that sheet:

- **Unique rarity:** `#D78641`, the game's hue lifted to 6.1:1 on PoE1 and 5.0:1 on PoE2.
- **PoE2 negative:** `#F26A5F`, the PoE2 corrupted red, because `#F06358` reaches only 4.46:1. PoE1 already uses its corrupted red for negative.
- **Per-game tokens:** `rarity-gem` and `mod-corrupted` are defined for each game instead of a shared value with a PoE2 override; a token is either shared or per-game.
- **Renamed:** `--sep-*` is `--separator-*`, `--stone-sheen-peak` is `--surface-sheen-peak`, and `--surface-opacity` is dropped in favour of `--surface-alpha`.
- **Left out:** mock page chrome (`--chrome-*`, `--layout-*`, `--states-head`, `--backdrop-image`, `--texture-grain`, the `--stone-sheen` gradient) stays local to the mocks that need it. `--backdrop-base` and `--backdrop-peak` remain because the contrast check uses the peak.

The List mock keeps its provisional sheet as the record of the selection until D6 moves its values into `tokens.toml`.

## D3 widget foundation

`sift-widgets` draws the Reliquary frame from theme tokens and one texture atlas. The List direction drops this ornament from the default look: D6 removes the primitives it no longer uses or makes them optional, swaps the fonts for Source Sans 3 and updates the gallery. `cargo run --example gallery -p sift-widgets` shows every primitive for both games at 1.0, 1.25, 1.5 and 2.0 times the window scale.

- **Atlas.** The ornaments in [`assets/ornaments`](../../assets/ornaments) are original SVGs that reuse the mock's corner, dot chain and separator geometry. `cargo xtask atlas` rasterizes them at 2x into `crates/sift-widgets/src/atlas/atlas.png` and its sprite table; `cargo xtask atlas --check` (part of `just check`) fails on drift beyond a tolerance of 2 per channel, which absorbs rasterizer differences between CPUs. Each sprite stores two coverage inks, highlight and base, that the shader tints from `frame-*` tokens, so the games differ only in tokens and their edge tile.
- **Frame.** Corners overhang the frame by `frame-corner-overhang` and are mirrored from one sprite. Edges tile the per-game dot chain from the centre outwards, like the mock's `background-position: center`. Every tile edge snaps to a device pixel and continues from the previous tile's snapped end, which a geometry test checks for gaps and overlaps at each scale.
- **Surface sheen.** The mock's `--stone-sheen` gradient is now tokens: `surface-sheen-stop`, `surface-shade-stop` and `surface-shade`, next to the existing `surface-sheen-peak`.
- **Glow.** A Gaussian rounded-rectangle glow in its own wgpu pipeline, used for the unique name halo and available as a standalone shader widget.
- **Text.** Labels apply token tracking, OpenType small caps (`smcp`) and a text shadow through cosmic-text. Trailing tracking after the last glyph is trimmed so centred labels stay centred.
- **Fonts.** Marcellus SC and EB Garamond are vendored in [`assets/fonts`](../../assets/fonts) and registered at startup; a test resolves each font role to its family, weight and style.
- **Layering.** A panel draws its surface and frame below its content, and the content on a new layer above them. Unlike the mock, the frame never covers content.
- **Cost.** `just bench` runs `divan_widgets`, the CPU prepare for a full item card frame and its separators (about 7 µs on an Apple Silicon Mac), and `divan_render`, which prepares and draws the frame, separators and name glow on the GPU. On the same Mac the GPU run takes 1.60 to 1.65 ms per frame against 1.56 ms for an empty frame's clear, submit and wait, so the panel's own share is about 40 to 90 µs. Text and the surface fill are drawn by iced's own pipelines and are not included.
