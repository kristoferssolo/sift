# Sift design

Approved static mocks and the visual decisions behind them. See [ADR 0011](../adr/0011-design-system.md) for the design system and the mock-first workflow.

| Path | What it is |
| --- | --- |
| [`tokens.css`](tokens.css) | CSS custom properties generated from [`crates/sift-theme/tokens.toml`](../../crates/sift-theme/tokens.toml) (D2); every new mock links it |
| [`mocks/d1/reliquary/index.html`](mocks/d1/reliquary/index.html) | Selected visual direction (D1), PoE1 and PoE2 variants |
| [`mocks/d1/reliquary/tokens.css`](mocks/d1/reliquary/tokens.css) | Provisional token sheet for the selected direction, kept as the D1 record |
| [`mocks/glacier.html`](mocks/glacier.html) | Approved app icon rendering (D5) |

## D1 visual direction

**Selected: Reliquary**, chosen by the user on 2026-12-21 with no requested changes.

Gilt hairlines on carved stone: a double rule with a tiled dot chain, filigree corners that overhang the frame, and a round medallion on the top edge for the item art. The layout is open and centred. The name sits between tapering gilt rules under a small-caps rarity label, listings use dotted leaders, and the filter verdict closes the card as a quiet line. PoE1 is cold stone and brass; PoE2 is warm stone, pale gold leaf and more space.

Fonts: [Marcellus SC](https://fonts.google.com/specimen/Marcellus+SC) for names, headers and labels, [EB Garamond](https://fonts.google.com/specimen/EB+Garamond) for text and numerals, italics included. Both are SIL Open Font License families. Only the mock loads them, from Google Fonts; D3 vendors the chosen faces with their licence files. Fontin is never used, and the mock contains no Grinding Gear Games assets.

Open the mock in a browser and use the PoE 1 / PoE 2 toggle, or append `#poe2` to the address. All item, price and filter data in it is mock data.

### Alternatives considered

They remain in the history of the D1 pull request branch.

- **Ironbound:** forged iron plates with rivet-studded bands, bracket corners and swallowtail header plates; Cinzel with Alegreya.
- **Facet:** cut-corner shard frames with a violet-to-cobalt rim from the app icon, in a left-aligned layout; Alegreya Sans SC with Alegreya Sans.

### Provisional token sheet

[`mocks/d1/reliquary/tokens.css`](mocks/d1/reliquary/tokens.css) is the provisional token sheet that D2 formalizes into `tokens.toml` ([ADR 0011](../adr/0011-design-system.md)). It uses the planned schema names (`--color-*`, `--rarity-*`, `--mod-*`, `--space-*`, `--radius-*`, `--type-*`, `--motion-*`, plus frame, density and control sizes), with shared values in `:root` and per-game palettes, type sizes and density in `[data-game="poe1"]` and `[data-game="poe2"]`. Component CSS in the mock takes every colour, length, font and duration from these properties. The only literals are zero, percentages for gradient stops and positioning, unitless shape factors, SVG viewBox geometry and media-query breakpoints.

### Inputs for D2

- **Worst-case surface.** Card and panel text sits on `--color-surface` at `--surface-opacity` over the backdrop, lightened at the top by `--stone-sheen`. The worst case composites the surface over the brightest backdrop tone (`--backdrop-peak`) and adds the sheen's top stop (`--stone-sheen-peak`); the mock's colour table computes the same value live. All ratios below are against that surface.
- **Unique rarity colour.** The game value `#AF6025` (R09) reaches 3.7:1 on PoE1 and 3.0:1 on PoE2 (4.0 and 3.5:1 without the sheen). Both pass WCAG AA only for large text, so a unique name at 16 px falls short. The earlier candidate `#C0703A` is not enough either: 4.6:1 on PoE1, 3.8:1 on PoE2 (4.4:1 without the sheen). D2 must pick a unique colour that passes AA (4.5:1) on the worst-case surface of both games; this record does not pick it.
- **Corrupted red.** The mock lifts it above the game's red: `#E85A50` on PoE1 (5.0:1) and `#F26A5F` on PoE2 (4.7:1), both AA on the worst-case surface.
- **Narrow AA margins.** On PoE2, `--rarity-magic` and `--mod-explicit` (`#8888FF`) reach 4.7:1 and `--mod-fractured` (`#A29160`) 4.5:1. They pass, but D2 should keep them in its contrast check.
- **iced gaps the direction relies on** (R09 section 2.5): iced 0.14 has no letter-spacing or font-feature control, so letter-spaced small caps need the planned `SpacedText` workaround and tabular numerals need a face whose default figures are tabular or cosmic-text features; the medallion overlapping the frame needs `stack` plus floating placement; the radial gradients (medallion, gem toggle, confidence dots) and per-rarity tints on separators and caps become pre-rendered images.

## D2 design tokens

[`crates/sift-theme/tokens.toml`](../../crates/sift-theme/tokens.toml) is the single token source. `cargo xtask codegen` writes the `sift-theme` Rust constants and [`tokens.css`](tokens.css); `cargo xtask codegen --check` (part of `just check`) and a freshness test fail on drift. A `sift-theme` test checks every text colour against WCAG AA on each game's worst-case surface.

Changes from the provisional Reliquary sheet:

- **Unique rarity:** `#D78641`, the game's hue lifted to 6.1:1 on PoE1 and 5.0:1 on PoE2.
- **PoE2 negative:** `#F26A5F`, the PoE2 corrupted red, because `#F06358` reaches only 4.46:1. PoE1 already uses its corrupted red for negative.
- **Per-game tokens:** `rarity-gem` and `mod-corrupted` are defined for each game instead of a shared value with a PoE2 override; a token is either shared or per-game.
- **Renamed:** `--sep-*` is `--separator-*`, `--stone-sheen-peak` is `--surface-sheen-peak`, and `--surface-opacity` is dropped in favour of `--surface-alpha`.
- **Left out:** mock page chrome (`--chrome-*`, `--layout-*`, `--states-head`, `--backdrop-image`, `--texture-grain`, the `--stone-sheen` gradient) stays local to the mocks that need it. `--backdrop-base` and `--backdrop-peak` remain because the contrast check uses the peak.

The D1 mock keeps its provisional sheet as the record of the selection; it was not switched to the generated file because it also depends on the page-chrome properties above.

## D3 widget foundation

`sift-widgets` draws the Reliquary frame from theme tokens and one texture atlas. `cargo run --example gallery -p sift-widgets` shows every primitive for both games at 1.0, 1.25, 1.5 and 2.0 times the window scale.

- **Atlas.** The ornaments in [`assets/ornaments`](../../assets/ornaments) are original SVGs that reuse the mock's corner, dot chain and separator geometry. `cargo xtask atlas` rasterizes them at 2x into `crates/sift-widgets/src/atlas/atlas.png` and its sprite table; `cargo xtask atlas --check` (part of `just check`) fails on drift beyond a tolerance of 2 per channel, which absorbs rasterizer differences between CPUs. Each sprite stores two coverage inks, highlight and base, that the shader tints from `frame-*` tokens, so the games differ only in tokens and their edge tile.
- **Frame.** Corners overhang the frame by `frame-corner-overhang` and are mirrored from one sprite. Edges tile the per-game dot chain from the centre outwards, like the mock's `background-position: center`. Every tile edge snaps to a device pixel and continues from the previous tile's snapped end, which a geometry test checks for gaps and overlaps at each scale.
- **Surface sheen.** The mock's `--stone-sheen` gradient is now tokens: `surface-sheen-stop`, `surface-shade-stop` and `surface-shade`, next to the existing `surface-sheen-peak`.
- **Glow.** A Gaussian rounded-rectangle glow in its own wgpu pipeline, used for the unique name halo and available as a standalone shader widget.
- **Text.** Labels apply token tracking, OpenType small caps (`smcp`) and a text shadow through cosmic-text. Trailing tracking after the last glyph is trimmed so centred labels stay centred.
- **Fonts.** Marcellus SC and EB Garamond are vendored in [`assets/fonts`](../../assets/fonts) and registered at startup; a test resolves each font role to its family, weight and style.
- **Layering.** A panel draws its surface and frame below its content, and the content on a new layer above them. Unlike the mock, the frame never covers content.
- **Cost.** `just bench` runs `divan_widgets`, the CPU prepare for a full item card frame and its separators (about 7 µs on an Apple Silicon Mac), and `divan_render`, which prepares and draws the frame, separators and name glow on the GPU. On the same Mac the GPU run takes 1.60 to 1.65 ms per frame against 1.56 ms for an empty frame's clear, submit and wait, so the panel's own share is about 40 to 90 µs. Text and the surface fill are drawn by iced's own pipelines and are not included.
