# 0011. Design system, tokens and assets

- Status: Accepted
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

## Alternatives considered

- `Theme::custom` with iced's six-color palette: cannot express frames, rarity colors or per-game identities.
- `build.rs` token generation: invisible in review and slower builds; committed output is reviewable.
- Bundling Fontin: license forbids redistribution.

## References

- R9 summary and widget inventory, R2 section 3.3
