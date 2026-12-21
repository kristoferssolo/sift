# Sift design

Approved static mocks and the visual decisions behind them. See [ADR 0011](../adr/0011-design-system.md) for the design system and the mock-first workflow.

| Path | What it is |
| --- | --- |
| [`mocks/d1/reliquary/index.html`](mocks/d1/reliquary/index.html) | Selected visual direction (D1), PoE1 and PoE2 variants |
| [`mocks/d1/reliquary/tokens.css`](mocks/d1/reliquary/tokens.css) | Provisional token sheet for the selected direction |
| [`mocks/glacier.html`](mocks/glacier.html) | Approved app icon rendering (D5) |

## D1 visual direction

**Selected: Reliquary**, chosen by the user on 2026-12-21 with no requested changes.

Gilt hairlines on carved stone: a double rule with a tiled dot chain, filigree corners that overhang the frame, and a round medallion on the top edge for the item art. The layout is open and centred. The name sits between tapering gilt rules under a small-caps rarity label, listings use dotted leaders, and the filter verdict closes the card as a quiet line. PoE1 is cold stone and brass; PoE2 is warm stone, pale gold leaf and more space.

Fonts: [Marcellus SC](https://fonts.google.com/specimen/Marcellus+SC) for names, headers and labels, [EB Garamond](https://fonts.google.com/specimen/EB+Garamond) for text and numerals, italics included. Both are SIL Open Font License families. The mock loads them from Google Fonts; D3 vendors them with their licence files. Fontin is not used.

Open the mock in a browser and use the PoE 1 / PoE 2 toggle, or append `#poe2` to the address. All item, price and filter data in it is mock data.

### Alternatives considered

They remain in the history of the D1 pull request branch.

- **Ironbound:** forged iron plates with rivet-studded bands, bracket corners and swallowtail header plates; Cinzel with Alegreya.
- **Facet:** chamfered shard frames with faceted violet and cobalt rims from the app icon, in a left-aligned layout; Alegreya Sans SC with Alegreya Sans.

### Provisional token sheet

[`mocks/d1/reliquary/tokens.css`](mocks/d1/reliquary/tokens.css) is the input D2 formalizes into `tokens.toml`. It uses the planned schema names (`--color-*`, `--rarity-*`, `--mod-*`, `--space-*`, `--radius-*`, `--type-*`, `--motion-*`, plus frame, density and control sizes), with shared values in `:root` and per-game palettes, type sizes and density in `[data-game="poe1"]` and `[data-game="poe2"]`. Component CSS in the mock takes every colour, length, font and duration from these properties. The only literals are zero, percentages for gradient stops and positioning, unitless shape factors, SVG viewBox geometry and media-query breakpoints.

### Inputs for D2

- **Unique rarity colour.** The game value `#AF6025` reaches about 4.0:1 on the PoE1 surface and 3.5:1 on PoE2. That passes WCAG AA only for large text, so a unique name at 16 px falls short. A lighter value of about `#C0703A` keeps the hue and reaches roughly 4.7:1. D2 decides whether to lift it.
- **Corrupted red.** The mock already lifts it above the game's red so the corrupted line passes AA: `#E85A50` on PoE1 and `#F26A5F` on PoE2, both about 5.3:1 or better against the surface.
- **iced gaps the direction relies on** (R09 section 2.5): letter-spaced small caps need the `SpacedText` path; tabular numerals need font features that iced 0.14 does not expose, or a face whose default figures are tabular; the radial gradients (medallion, gem toggle, confidence dots) need baked images; rarity-tinted separators and caps need pre-tinted handles; the medallion overlapping the frame needs a `stack` overlay.
