# 0011. Design system, tokens and assets

- Status: Accepted, amended 2026-12-21 (List direction replaces Reliquary) and 2026-12-22 (tabbed layout replaces List)
- Date: 2026-12-21
- Deciders: coordinator, user (visual selection)

## Context

The UI should feel like a native extension of Path of Exile with original artwork, distinct PoE1 and PoE2 identities and a reusable widget library. Static HTML mocks are approved by the user before iced code is written. Evidence: [R9](../research/09-ui-design-system.md), [R2](../research/02-iced-integration.md).

## Decision

- **One token source:** `tokens.toml` (color, typography, spacing, radii, elevation, motion, per-game palettes) generates both Rust constants for `sift-theme` and CSS variables for mocks. Generated output is committed; `cargo xtask codegen --check` runs in `just check` and CI to catch drift.
- **Bootstrap:** the first visual direction is chosen before the pipeline exists. Each D1 candidate therefore ships a provisional token sheet (one CSS custom property file per direction and game, using the token names of the planned schema), and D2 turns the selected sheet into `tokens.toml`. Every later mock uses the generated CSS.
- **`sift-theme` is toolkit-free** (plain value types), so mocks, docs and plugins can reuse tokens and an iced upgrade only touches `sift-widgets`.
- **One custom `SiftTheme`** with semantic class enums per widget `Catalog`; PoE1 and PoE2 differ in tokens and assets only, never in widget code.
- **Widgets:** textured panels via a custom 9-slice primitive (iced has no native 9-slice), ornamental borders, item header and mod-line widgets, glows and noise via custom wgpu primitives, a text widget that shapes through cosmic-text for tracking, small caps and shadows (iced 0.14 lacks them). Children of textured panels draw on a new layer. A gallery example in `sift-widgets` exercises every widget on macOS.
- **State pattern:** Elm-style state per feature with `update` returning an action for the parent; iced's deprecated `Component` is not used.
- **Assets:** original artwork authored as SVG or high-resolution PNG, packed into a texture atlas at build time, embedded with `include_bytes!`; hot reload in development builds.
- **Fonts:** open-licensed only. Candidates for mock evaluation: Marcellus SC (display), Alegreya SC (body), Cinzel (PoE2 option). A test asserts each font role resolves to the intended face, because family or weight mismatches silently fall back.
- **GGG imagery:** item, map and card art fetched at runtime from GGG's CDN and cached, as Scalpel does ([ADR 0002](0002-clean-room-licensing.md)).
- **Accessibility:** iced has no screen reader support yet, so Sift provides high contrast, text scale, reduced motion and markers that never rely on color alone; custom widgets implement keyboard focus themselves.

## Consequences

- Mock approval gates every substantial UI change; approved mocks live in `docs/design/mocks/`.
- Small set of custom shaders to maintain across wgpu upgrades.

## Amendment: List replaces Reliquary (2026-12-21)

D1 selected Reliquary, an ornamental direction with gilt frames, Marcellus SC and EB Garamond, and D2 and D3 built tokens and widgets for it. The user then rejected it, along with every earlier core-loop layout, and selected **List** as both the visual direction and the core-loop layout ([mock](https://github.com/kristoferssolo/sift/blob/10f3f926f3708b98d4251feb062e6e270f9d4ed3/docs/design/mocks/core-loop-list/index.html), [design record](../design/README.md)).

Decision:

- The default look is a flat, calm, non-ornamental panel: blue-grey surfaces, hairline rules and no frame art. Calm, minimal and convenient wins over a native-to-the-game look; mods are inline on the card, so reaching one takes no extra click.
- The UI font is Source Sans 3 (SIL Open Font License 1.1) for every role.
- PoE1 and PoE2 still differ only in tokens.
- Where this amendment conflicts with the Decision section above, the amendment applies. The ornamental items there (textured 9-slice panels, ornamental borders, glows and noise, small-caps text, the texture atlas and the font candidates) no longer describe the default look.

Consequences:

- Token values change. `tokens.toml` takes the List mock's provisional token sheet for both games; the token schema, codegen, freshness check and WCAG AA contrast tests stay.
- The 9-slice frame, glow and atlas ornament from D3 is no longer part of the default look. Primitives the List look does not use are removed or made optional.
- The bundled fonts change: Source Sans 3 replaces Marcellus SC and EB Garamond, with the licence files and third-party notices updated.
- D6 carries out these changes; until it lands, the code still renders Reliquary.

## Amendment: tabbed layout replaces List (2026-12-22)

The user wants Sift to be a native tool that looks and works like Scalpel, within the limits of [ADR 0002](0002-clean-room-licensing.md). They chose the tabbed mock's variant "A · Close" ([mock](../design/mocks/tabbed/index.html), [design record](../design/README.md)) as the layout and colour reference in place of List.

Decision:

- Sift is one compact window with a tab bar: price check, filter editor, economy audit, regex, history and settings. Unfinished tabs are clearly marked.
- The panel is near-black with a warm accent: a neutral grey and orange in PoE1, a blue-black and paler amber in PoE2. The accent marks the open tab, the main action, included mod values and prices.
- List's inline mod rows, min and max fields and Source Sans 3 carry over, as does its lack of ornament. PoE1 and PoE2 still differ only in tokens.
- Where this amendment conflicts with the sections above, this amendment applies.

Consequences:

- `tokens.toml` takes its values from the mock for both games. The token names, codegen, freshness check and WCAG AA contrast tests stay, and the contrast tests also cover the pressed Show and Hide buttons.
- D7 changes the tokens and leaves the widget classes alone. U1 builds the price card, U3 the tabbed window and the remaining price check controls, and B1 the filter editor tab.

## Alternatives considered

- `Theme::custom` with iced's six-color palette: cannot express frames, rarity colors or per-game identities.
- `build.rs` token generation: invisible in review and slower builds; committed output is reviewable.
- Bundling Fontin: license forbids redistribution.
- Keeping Reliquary as the default with List as an option: two looks double the token and widget surface, and the user rejected the ornamental style.

## References

- R9 summary and widget inventory, R2 section 3.3
