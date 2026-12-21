# R9: UI Architecture, Theming and Custom Widgets

**Track:** R9 (UI design system)
**Date:** 2026-12-21
**Baseline:** Rust `1.100.0`, `iced 0.14.0` (`iced_widget 0.14.2`, `iced_wgpu 0.14.0`, `iced_tiny_skia 0.14.1`, `iced_winit 0.14.1`), `cosmic-text 0.15.0` (via iced), `wgpu 27.0.1`
**Prototype:** `/private/tmp/sift-research-r9/ninepatch` (compiled, snapshot-tested on wgpu and tiny-skia, launched on macOS)

---

## 1. Summary

- **Build the design system as four layers in two crates:** a dependency-free `sift-tokens` crate generated from one `tokens.toml`, and a `sift-ui` crate holding the `SiftTheme` type, primitives (textured panel, separator, label, icon), components (item tooltip, mod row, range editor, tabs) and patterns (price card, filter panel). Feature crates depend only on `sift-ui`, never on raw iced styling.
- **Use one custom `SiftTheme` type that implements `iced::theme::Base` and each widget `Catalog` with semantic class enums** (verified compiling and rendering in the prototype). Do not use `iced::Theme::custom`: its six-color `Palette` cannot express frames, rarity colors, density or motion.
- **Generate both Rust and CSS from `tokens.toml` with a `just tokens` generator whose output is committed and drift-checked in CI** (the prototype used `build.rs` to prove the pipeline: one source produced `tokens.rs` and `tokens.css` with per-game `[data-game]` selectors). Mocks consume the CSS; the app consumes the constants and a serde-able `Tokens` struct for runtime accents and hot reload.
- **Implement textured panels as a custom `advanced::Widget` that draws nine pre-cut image handles and pushes its content onto a new layer.** iced 0.14 has no native 9-slice or source-rect image API; the pre-cut approach is instanced and batched on wgpu. The "one texture plus per-image clip bounds" trick works on wgpu but is ignored by tiny-skia (verified).
- **Treat wgpu as the only supported renderer for the textured look.** tiny-skia 0.14 mispositions stretched images (verified seams) and iced master has already replaced tiny-skia with `vello_cpu` (PR #3306, merged 2026-11-19). Keep a flat, quad-only fallback style for software rendering.
- **Ship only original art and OFL fonts; never bundle GGG assets or Fontin.** Fontin's free license forbids distribution without permission and is incompatible with an MIT/Apache repository. Candidate OFL faces: Marcellus SC (display), Alegreya SC (body small caps), Cinzel (PoE2 display alternative). Offer an opt-in "use a font file I provide" setting for users who own a Fontin license.
- **Ship a small set of custom text features in `sift-ui`:** letter spacing, OpenType features (`smcp`, `tnum`) and text shadows via a widget that shapes its own `cosmic_text::Buffer` and calls `fill_raw` (verified). iced 0.14 `Text` exposes neither tracking nor font features. Glows come from layered shadows or baked textures, not a blur pass.
- **Keep Elm-style state with an `Action`-returning `update` per feature; do not adopt `Component`.** `Component` is deprecated in 0.14 (behind the `lazy` feature) and is being reworked on master (0.15-dev). Encapsulated interaction state (hover, drag, scrub) belongs in custom widget tree state.
- **Gate non-trivial motion behind motion tokens and a reduced-motion setting, and keep animations short and self-cancelling** (`iced::animation::Animation` plus `window::frames()` only while animating; R8 measured 120 Hz animation at about 16% of one core).
- **Plan accessibility as visual accessibility for now:** high-contrast variant, text scale separate from UI scale, color-independent rarity and mod markers, keyboard focus for custom widgets. Screen-reader support in iced is still unmerged (AccessKit PRs #3111 and #1849 open).

---

## 2. Findings

### 2.1 Visual language of PoE1 and PoE2

**Status:** descriptive analysis from familiarity with both games' public UI and from the conventions that community tools reproduce. It is inference unless a source is cited. Before final art direction, the user should capture reference screenshots of their own clients for private comparison only. Those screenshots must not be traced, sampled for textures or committed.

#### Shared conventions (both games)

| Element | Convention | Design implication for Sift |
| --- | --- | --- |
| Background | Near-black, slightly warm, translucent panels over the game scene | Surfaces at 85 to 95% opacity; never pure `#000`; keep a faint warm cast |
| Frames | Metal or stone borders with distinct corner pieces; corners carry ornament, edges repeat | 9-slice frames with tiled (not stretched) edges; corner art 16 to 32 logical px |
| Typography | Serif small caps for names, headers and mod text; centered tooltip text | Small caps serif display face; centered tooltip layout; mixed-case labels avoided in headers |
| Rarity color | Name and header tint encode rarity: Normal `#C8C8C8`, Magic `#8888FF`, Rare `#FFFF77`, Unique `#AF6025`, Gem `#1AA29B` (PoE1) / `#74CABF` (PoE2), Currency `#AA9E82` | Functional colors, reused for recognition; documented in Path of Building (MIT) `src/Data/Global.lua:7-16` in both repos |
| Mod colors | Explicit and augmented values blue (`#8888FF`), crafted pale blue (`#B8DAF1`), fractured gold-brown (`#A29160`), corrupted and negative red | A `ModKind` enum maps to color tokens; never rely on color alone (see 2.8) |
| Separators | Thin horizontal divider between tooltip sections, tinted by rarity, with a small center ornament | Three-slice separator primitive (left cap, repeat, right cap) tinted at draw time |
| Density | Information-dense, short line height, little padding | Compact density as default; 4 px spacing base |
| Motion | Mostly instant; tooltips appear without slide; panels open with little or no animation | Motion is functional: fast fades (about 90 ms), no springs or bounces |

Tooltip anatomy, top to bottom: header plate (one line for Normal and Magic, two lines for Rare and Unique: name then base type), property block (grey labels, white or blue values), separator, requirements, separator, sockets or rune sockets, item level, separator, implicit and enchant lines, separator, explicit mods, then state lines (corrupted, mirrored, fractured markers), then italic flavour text for uniques in the unique color. The prototype's tooltip (2.9) follows this structure with original styling.

#### PoE1 identity (inference)

- Heavier, darker frames: iron and bronze with rivet-like studs, deep bevels and high-contrast gold highlights.
- More saturated, higher-contrast gold on near-black; ornaments are dense and angular (gothic).
- Header plates are ornate, with flared ends.
- Overall feel: worn, grim, metallic.

#### PoE2 identity (inference)

- Lighter-weight gilded linework on warm dark stone; ornaments thinner and more restrained; more negative space.
- Slightly desaturated, warmer palette; larger type and spacing (the game is also designed for controllers).
- Smoother transitions (short fades) than PoE1.
- Overall feel: refined, carved, less cluttered.

**Recommended Sift interpretation:** two frame sets (`frames/poe1/*`, `frames/poe2/*`), two palettes, a shared rarity/mod color table (with PoE2's gem color override), and possibly two display faces (Marcellus SC for PoE1, Cinzel for PoE2) chosen through mocks. Layout and components stay identical between games; identity lives entirely in tokens and assets. Scalpel's PoE1 and PoE2 presets change only 14 colors (`src/shared/theme/presets.ts`, ids `poe1` and `poe2`), which is why its two "themes" still look like the same web app (2.3).

#### Original-asset design brief (for an artist or procedural generation)

1. Frame textures: author at 2x (64 or 96 px squares, 24 px insets at 1x), tileable edges, corners as separate silhouettes; ornament vocabulary of diamonds, bars and rivets that are not copies of GGG shapes. Validate originality by never placing a game screenshot in the authoring file.
2. Header plates: 3-slice horizontal strips (left cap, repeat, right cap) per rarity tier, neutral grey art tinted at runtime, so four rarities cost one texture.
3. Separators: one neutral 3-slice strip, tinted.
4. Noise and grain: baked into textures (the prototype generates hash noise procedurally) rather than drawn per frame.
5. Icons: original SVG line icons on a 16 px grid for UI actions; game item icons are a separate, runtime-fetched concern (2.2).

### 2.2 Legal safety: GGG assets and fonts

**GGG assets (verified facts plus inference).** All game art, icons, UI textures and logos are GGG's copyright, and "Path of Exile" is GGG's trademark. I found no public fan-content or asset license; the Terms of Use require prior written approval for various uses ([pathofexile.com/legal](https://www.pathofexile.com/legal/terms-of-use-and-privacy-policy); search snippets only, the full clause text was not retrieved). Support replies on the official forum decline to endorse third-party tools ([forum thread 3734853](https://web.poecdn.com/forum/view-thread/3734853)). Inference: shipping extracted or ripped art in an MIT/Apache repository is not safe.

Scalpel shows the risk to avoid:

- `THIRD-PARTY-NOTICES.md:44` lists socket art "from the game's UI art".
- `THIRD-PARTY-NOTICES.md:61` attributes "item tooltip header and separator art" to Path of Building under MIT. PoB's MIT license (`LICENSE.md`, copyright David Gowor) covers PoB's code. It cannot relicense art GGG owns, so that attribution does not make the art redistributable.
- `src/renderer/src/assets/other/` ships `poe1-logo.png` and `poe2-logo.png`.

**Recommendation:** no GGG art in the repo or the binary. Name the games only in plain text ("for Path of Exile 1 and 2"), with no logos. Item icons: fetch at runtime from the URLs the official trade API returns (Scalpel does the same, `THIRD-PARTY-NOTICES.md:43`) and cache them locally. This is common community practice but still unlicensed, so it needs a user decision (Risk R9-1).

**Fontin and Fontin SmallCaps (verified).** The exljbris EULA page ([exljbris.com/eula.html](https://www.exljbris.com/eula.html), fetched 2026-12-21) says of the free fonts: "This font is free for personal and commercial use", "Embedding (in PDF's, Flash files and programs) is allowed", but "You may not sell or distribute it" and "This font may not be distributed or sold -not online nor on any media- without my permission". The standard license excerpt on the same page also forbids embedding "into software or hardware products in which the fonts will be used by the purchasers". Committing the font file to a public MIT/Apache repository is distribution, so Sift cannot bundle Fontin without written permission. Scalpel bundles `Fontin-SmallCaps.otf` and `.woff` (`src/renderer/src/styles.css:1-8`) without the CSS notice that the @font-face clause asks for.

**OFL alternatives (verified license files in `google/fonts`, downloaded and rendered in the prototype):**

| Face | License | Character | Fit for Sift | Notes |
| --- | --- | --- | --- | --- |
| Marcellus SC | OFL 1.1, Reserved Font Name "Marcellus" | Flared Roman small caps, Trajan-like but warmer | PoE1 display and headers; crisp at 14 to 18 px (prototype) | Subsetting is a modification, so a subset must be renamed under the RFN clause |
| Alegreya SC (Medium) | OFL 1.1, no RFN | Calligraphic old-style small caps, many weights | Tooltip body and mod lines; legible at 13 px (prototype) | Registers as family "Alegreya SC" with weight 500, see 2.9 |
| Cinzel (variable wght) | OFL 1.1 | Inscriptional capitals only | PoE2 display alternative | Caps only, so headers only |
| Cormorant SC | OFL 1.1 | High-contrast Garamond small caps | Large titles only | Hairlines break up at 11 to 13 px on dark translucent backgrounds |
| IM Fell English SC | OFL 1.1 | Historic, rough | Flavour text accent | Rough edges look like aliasing at small sizes |
| Alegreya Sans / Alegreya Sans SC | OFL 1.1 | Humanist sans companion | Dense tables, numeric columns | Pairs with Alegreya SC |
| JetBrains Mono or Fira Mono | OFL 1.1 | Monospace | Regex and filter editor | iced already offers a `fira-sans` feature |

Locale coverage: all display faces above are Latin-first. PoE clients ship Russian, Korean, Traditional and Simplified Chinese, Thai, Japanese and other languages, so the type system needs per-locale fallback faces (Noto Serif or Sans families, OFL). CJK faces are 10 to 20 MB each and should load from the system or on demand rather than be embedded (Risk R9-6).

### 2.3 Scalpel theming and composition: lessons only (AGPL, no code reuse)

Evidence (paths relative to the Scalpel checkout):

- **Palette model:** `src/shared/theme/palette.ts:3-18` stores 14 base colors; `derive.ts:21-47` derives 23 CSS variables (dim, translucent, hover) with fixed multipliers; `presets.ts` holds 9 presets including `poe1` and `poe2`; `active.ts` resolves preset or custom. Tests pin the derivation (`derive.test.ts`, "anchor test" comment at `presets.ts:3-5`). Good idea: **derive variants from a small base set and pin the derivation with tests**.
- **Tailwind indirection:** `tailwind.config.js:7-44` maps utility names to CSS variables, with a fixed radius (`--radius: 10px`, `styles.css:44`) and `font-poe`.
- **Token leakage:** the renderer contains 534 arbitrary pixel font sizes (`text-[11px]` 250 times, `text-[10px]` 180, `text-[9px]` 55) and 312 hard-coded hex colors. The `--font-poe` variable (`styles.css:17`) is never used; the game font is written inline in 3 components (`LootLabel.tsx:94`, `FilterBlockEditor.tsx:396`, `CardChips.tsx:55`). Lesson: **tokens must be the only typed path to styling**. In Rust this means `sift-ui` exposes typed spacing, text styles and colors and the feature crates have no reason to use `iced::Color` literals. A Clippy `disallowed-methods` rule for `Color::from_rgb*` outside `sift-tokens` and `sift-ui` enforces it.
- **Primitives:** `src/renderer/src/components/primitives/` has Button (4 variants, 2 sizes), ScrubInput (drag to scrub numbers, decimal snapping, `scrub-math.ts` with tests), FilterChip, HotkeyRecorder (with collision detection tests), RateLimitBar, Slider, ContextMenu, with Storybook stories for some. Lessons: **scrub inputs are the right interaction for roll ranges; pure math is split out and unit-tested; a story or gallery exists per primitive**.
- **Scaling:** `features/settings/tabs/ViewTab.tsx:21-22` offers UI scale presets `[0.75, 1, 1.25, 1.5, 2]` and separate font scale presets `[1, 1.1, 1.25, 1.5]`. Lesson: **keep UI scale and text scale separate**.
- **Look:** screenshots (`.github/screenshots/price-check.png`, `filter-editor.png`) show a generic dark web UI: rounded 10 px cards, system sans (Segoe UI), gold accent, chips. It is clean and dense but not game-native. That is Sift's main room to differentiate.
- **Motion:** `styles.css` has 12 keyframe animations (panel slide, pop, shimmer, pulse) and no `prefers-reduced-motion` handling. Lesson: **put a reduced-motion switch in from day one**.

### 2.4 iced 0.14 theming model

**Verified API facts:**

- Every stock widget is styled through a `Catalog` trait: `type Class<'a>`, `fn default<'a>() -> Self::Class<'a>`, `fn style(&self, class, status) -> Style` (`iced_widget-0.14.2/src/button.rs:571-580`). The built-in `Theme` sets `Class<'a> = StyleFn<'a, Self>` (a boxed closure, `button.rs:583-594`), but a custom theme can pick any class type.
- Application themes must implement `theme::Base`: `default(Mode)`, `mode()`, `base() -> Style { background_color, text_color }`, `palette() -> Option<Palette>`, `name()` (`iced_core-0.14.0/src/theme.rs:233-255`). `name()` is "used to efficiently detect theme changes in some widgets", so a theme with user accents should encode the accent in its name or bump a generation id.
- The built-in `theme::Palette` has six colors (background, text, primary, success, warning, danger; `theme/palette.rs:9-22`) and 0.14 generates the extended palette in Oklch (CHANGELOG, PR #3028).
- `Theme::custom` and `custom_with_fn` exist (`theme.rs:91-105`) but only take that six-color palette.

**Verified by prototype** (`src/theme.rs`): a `SiftTheme { game, palette, accent: Option<Color>, high_contrast }` implementing `theme::Base` plus `text::Catalog` (`TextClass::{Body, Dim, Accent, Rarity(..)}`), `container::Catalog` (`Transparent`, `Raised`), `button::Catalog` (`Primary`, `Ghost`) and `rule::Catalog` compiles against iced 0.14 and renders. Widgets select classes with `.class(TextClass::Rarity(Rarity::Rare))`, which needs the `advanced` feature. Runtime game switching is just returning a different theme from the `theme` function. The `ToggleGame` message was exercised by a simulated click test.

**Recommended token layer design:**

```text
tokens.toml
  color.<game>.{surface, surface_raised, surface_sunken, frame, frame_highlight,
                text, text_dim, text_disabled, accent, positive, negative, warning, focus}
  color.rarity.{normal, magic, rare, unique, gem, currency, divination, quest}
  color.mod.{explicit, implicit, crafted, fractured, enchant, corrupted, augmented}
  space.{xxs=2, xs=4, sm=6, md=8, lg=12, xl=16, xxl=24}
  radius.{none=0, sm=2, md=4}            # PoE is square: radii stay small
  border.{hairline=1, frame=2}
  type.size.{caption=11, body=13, label=14, title=18, display=24}
  type.role.{display, heading, body, numeric, mono} -> family + weight + tracking + features
  elevation.{flat, raised, overlay, modal} -> shadow color/offset/blur
  motion.duration.{instant=0, fast=90, base=160, slow=280}, motion.easing.{standard, emphasized}
  density.{compact, comfortable} -> row heights and paddings
  asset.frame.<game>.<name> -> texture path, insets, tile/stretch per slice
```

- **Generated Rust** (`sift-tokens`): plain-data structs (`Rgba8`, `Spacing`, `TypeRole`) with `const POE1: Tokens` and `const POE2: Tokens`, plus `serde::Deserialize` so the same struct loads from TOML at runtime (hot reload, user themes). `sift-tokens` must not depend on iced, so mocks tooling and other consumers stay light. `sift-ui` converts to `iced::Color`.
- **SiftTheme** holds `Arc<Tokens>` (cheap clone per frame), game, accent override, contrast mode, motion preference and text scale. Derived values (hover, pressed, disabled, translucent) are computed by pinned functions with snapshot tests, as Scalpel does.
- **User accents:** override `accent` and `focus` only; recompute derivations; verify WCAG contrast of accent text against `surface` and fall back to an adjusted lightness (Oklch) when it fails. iced already uses Oklch internally (PR #3028) and made palette helpers public (PR #2771), so that may be reusable (Risk R9-8).
- **High contrast:** a third palette per game (opaque surfaces, `text = #FFFFFF`, 2 px focus rings, no textures behind text), selected by a setting, not by OS detection. Overlays should not follow the OS theme.
- **Theme crossfade on game switch** is feasible: animate a `f32` and lerp the two palettes inside `theme()`. Inference: keep it under the `slow` duration and disable it under reduced motion.

### 2.5 Custom widget feasibility

#### Rendering model facts that shape every widget (verified)

1. **Per-layer draw order in `iced_wgpu` is quads, triangles, custom primitives, images, then text** (`iced_wgpu-0.14.0/src/layer.rs:19-28`; render calls in `lib.rs:329-402`). A widget that draws images and then its children's quads gets those quads hidden under its images. The first prototype render showed exactly this: buttons and the raised tooltip background were invisible. **Fix:** draw children inside `renderer.with_layer(bounds, ..)`. That costs one extra layer per textured container, which is fine for tens of panels but worth tracking (R8).
2. **No source-rectangle or 9-slice image API.** `image::Renderer::draw_image(image, bounds, clip_bounds)` (`iced_core-0.14.0/src/image.rs:331-336`) draws a whole handle into `bounds`. `Image` carries filter, rotation, border radius, opacity and snap only (`image.rs:14-39`). There is no 9-slice issue or PR on iced (searched 2026-12-21).
3. **wgpu clips images per instance and recomputes UVs** (`iced_wgpu-0.14.0/src/shader/image.wgsl:71-81`), so "draw the full texture scaled so the slice lands on the destination, clip to the destination" is exact and batched on wgpu (prototype `Mode::ClipTrick`).
4. **tiny-skia ignores the per-image clip** (`iced_tiny_skia-0.14.1/src/engine.rs:564-591` destructures `Image::Raster { image, bounds, .. }`), so the clip trick renders the whole texture (snapshot `poe1-clip-tiny-skia.png`). It also **truncates the scaled origin to an integer in source-texel space**, `(bounds.x / width_scale) as i32` (`raster.rs:67-68`). Stretched slices then land several pixels off, leaving visible seams even after rounding the grid (snapshot `poe2-presliced-tiny-skia.png`). wgpu output is correct.
5. **iced master dropped tiny-skia for `vello_cpu`** (PR #3306 "Goodbye tiny-skia, Hello vello_cpu", merged 2026-11-19; `vello_cpu/` exists on master). The software path will change in 0.15, so avoid investing in tiny-skia workarounds.
6. **Image atlas:** `iced_wgpu` packs raster images into 2048 x 2048 RGBA8 array layers (`image/atlas.rs:13-14`) with `guillotiere`. Images larger than 2048 are fragmented. Runtime packing therefore already exists; build-time packing is an optimization, not a requirement (2.6).
7. **Custom wgpu code:** the `shader` widget with the `shader::Primitive` and `shader::Pipeline` traits (`iced_wgpu-0.14.0/src/primitive.rs:14-87`, Pipeline added in PR #2876) allows arbitrary WGSL. Primitives draw before images and text within a layer (fact 1).
8. **Quad shadows:** `renderer::Quad { bounds, border, shadow, snap }` (`iced_core-0.14.0/src/renderer.rs:79-91`) with `Shadow { color, offset, blur_radius }`. A transparent quad with a colored shadow makes a cheap outer glow (verified visually in the prototype).

#### Text (verified)

- `core::text::Text` has content, bounds, size, line height, font, alignment, shaping and wrapping. There is **no letter spacing and no OpenType feature control** (`iced_core-0.14.0/src/text.rs:20-46`). This is unchanged on master `core/src/text.rs`.
- `cosmic-text 0.15` (used by iced 0.14) supports both: `Attrs::letter_spacing(em)` and `font_features(FontFeatures)` with `FeatureTag::SMALL_CAPS` and others (`cosmic-text-0.15.0/src/attrs.rs:148, 238-240, 310-318`).
- iced exposes a raw path: `iced::advanced::graphics::text::{font_system, Raw, Renderer::fill_raw}`, where `Raw { buffer: Weak<cosmic_text::Buffer>, position, color, clip_bounds }` (`iced_graphics-0.14.0/src/text.rs:116, 180-189, 357-360`). The prototype's `SpacedText` widget shapes a buffer with 0.12 em tracking, keeps the `Arc<Buffer>` in widget tree state, measures it in `layout`, and draws a drop shadow plus the text. It works on both backends. Cost: the widget is tied to the concrete `iced::Renderer` and to `iced_graphics` internals, which are semver-exposed but low-level (Risk R9-3).
- **Rich text:** `rich_text` with `span(..).color(..).font(..)` covers mod lines with highlighted values (verified). Spans also support highlight backgrounds, underline, strikethrough and links (`text.rs:379-410`).
- **Small caps:** prefer true small-caps families (Marcellus SC, Alegreya SC), which need no feature support, over `smcp` synthesis.
- **Glows:** stack 2 to 4 offset `fill_raw` draws at low alpha for a soft glow, or bake headline glows into images. A real Gaussian text glow needs a shader pass (Low feasibility, not worth it).
- **Font loading:** `application(..).font(bytes)` at startup, or the `iced::font::load` task at runtime (user-supplied Fontin). Family matching depends on weight (2.9).

#### Animation (verified)

- `iced::animation::Animation<T>` (0.14, PR #2757) wraps `lilt::Animated` with `easing`, `duration`, `delay`, `repeat`, `auto_reverse`, `go`/`go_mut`, `is_animating(at)`, `interpolate(start, end, at)` (`iced_core-0.14.0/src/animation.rs:4-143`). Easings come from `lilt::Easing`.
- App-level animations: subscribe to `window::frames()` only while `is_animating` (prototype `subscription`). Widget-level animations: `Shell::request_redraw_at(instant)` (`shell.rs:66-71`) keeps hover or press transitions inside the widget without app messages.
- On master, a `transition` widget ("A widget to make animated views") is in progress for 0.15.
- **Reduced motion:** the motion tokens include a `scale` factor. Reduced motion sets durations to 0 and replaces shimmer and pulse with static states. There is no OS reduced-motion query in iced 0.14, so this is a Sift setting.

#### Widget inventory

Feasibility: **High** = stock widget plus `Catalog`, or a straightforward custom widget; **Medium** = custom widget with non-trivial event, layout or focus code; **Low** = needs a custom wgpu pipeline or upstream changes. Effort: S under 150 LOC, M 150 to 500, L over 500.

| Widget | Feasibility | Approach | Effort | Performance notes |
| --- | --- | --- | --- | --- |
| Textured panel (9-slice) | High, **verified** | Custom `Widget`: 9 pre-cut `Handle::from_rgba` slices, grid rounded to logical px, children in `with_layer` | S (prototype 218 LOC) | 9 image instances per panel, one atlas; one extra layer per panel |
| Tiled edges and center | High | Same widget, repeat edge slices in N instances instead of stretching | S | N instances per edge; cap by clamping tile counts |
| Ornamental corners and overlays | High | Extra corner images drawn after the 9-slice, or baked into corner slices | S | None |
| Header plate (3-slice, rarity-tinted) | High | Horizontal 3-slice widget; tint via neutral art plus pre-tinted handles per rarity (iced images have no tint color, only opacity) | S | Pre-tint at load: 4 rarities x 3 slices |
| Separator | High, partly verified | `rule::Catalog` for flat (verified); 3-slice image for ornamental | S | None |
| Item tooltip | High, **verified basic** | Composition: header plate, `column` of centered `rich_text`, separators, `Raised` container | M | Text shaping cached by iced paragraphs |
| Mod row with checkbox, value, min/max | High | `row` of custom checkbox, rich text and two scrub inputs | M | Use `lazy` keyed on item id for long mod lists |
| Buttons (flat) | High, **verified** | `button::Catalog` with classes and status (hover glow via quad shadow) | S | None |
| Buttons (textured) | High | `button(nine_slice(..))` with a transparent style, or a custom widget picking a frame per `Status` | S | None |
| Toggle / checkbox | High | Stock `toggler` and `checkbox` Catalogs (toggler supports `Background` and `padding_ratio` in 0.14, PR #3129); custom widget for ornamental art | S to M | None |
| Slider | High | Stock `slider::Catalog` for rail and handle; custom for textured handle | S | None |
| Range editor (dual thumb plus scrub) | Medium | Custom widget: two thumbs, drag state in tree, keyboard steps, emits `on_change(min, max)` | M | None |
| Numeric scrub input | Medium | Custom widget wrapping `text_input` for edit mode, drag-to-scrub in display mode; pure scrub math unit-tested (Scalpel lesson) | M | None |
| Tabs | High | `row` of textured buttons with a selected class; `iced_aw::tabs` (MIT, 0.14.1) exists but needs its own Catalog impls for `SiftTheme` | S | None |
| Virtualized list (trade results, filter rules) | Medium | `column` culls drawing outside the viewport (`column.rs:316-331`) but still lays out every child. Custom windowed list: fixed row height, `scrollable` viewport offset, render only visible rows plus spacers | M | Required for more than about 1,000 rows (filter editor) |
| Tooltip (hover) | High | Stock `tooltip` with `delay` (0.14, PR #2960); content is any element, so it can be the item tooltip | S | None |
| Popover and dropdown | Medium | 0.14: `stack`, `float`, `pin`, `mouse_area` plus app state, or `iced_aw::drop_down`; master adds a `popover` widget for 0.15 | M | Overlays are drawn in their own layer |
| Context menu | Medium | `iced_aw::context_menu` or a custom overlay | M | None |
| Drag handle (panel move inside surface) | High | `mouse_area` with press, move and release, or a custom widget; moving the OS window is platform-track work | S | None |
| Combo/search box | High | Stock `combo_box` Catalog | S | Filter options off the UI thread for large lists |
| Letter-spaced or feature text | Medium, **verified** | `SpacedText` via `fill_raw` | S (prototype 111 LOC) | Buffer rebuilt only when key changes |
| Text shadow | High, **verified** | Double `fill_raw` draw | S | 2x text draws |
| Text glow | Medium | 3 to 4 offset draws at low alpha, or baked images | S | 4x text draws: use for headers only |
| Outer glow or elevation | High, **verified** | Transparent quad with shadow | S | SDF quad; cheap |
| Inner shadow or bevel | Medium | Bake into frame textures (preferred) or a shader primitive | S baked / L shader | Baked is free at runtime |
| Noise and grain | High, **verified** (baked) | Procedural or authored textures; animated noise only via shader widget | S | Static: free |
| Shimmer or loading skeleton | Medium | Animated gradient quad (`Background::Gradient`) driven by `Animation` | S | Continuous redraw while visible (R8) |
| Price history sparkline | High | `canvas` feature with a geometry cache | M | Cache invalidated per data update only |
| Icons | High | `svg` feature (resvg) for UI icons, or pre-rasterized at scale tiers | S | Rasterized SVGs cached per size |
| Focus ring | Medium | Custom widgets implement the `Focusable` operation and draw a ring from the `focus` token | M | None |

### 2.6 Asset pipeline

| Question | Recommendation | Alternatives and tradeoffs |
| --- | --- | --- |
| Authoring format | Frames, plates and separators: **PNG authored at 2x**, with a 1x downscale generated at build time and a hand-retouch option. Icons and ornaments that must stay sharp at any scale: **SVG** | All SVG: resvg rasterization at runtime is fine for icons, but painterly metal and stone textures do not vectorize well. All PNG: icons blur at fractional scales |
| DPI tiers | 1x and 2x tiers; choose by effective scale `os_scale * ui_scale` (at 1.5 or above use 2x), sample with `FilterMethod::Linear` and `snap(true)` | A 3x tier only if 4K and 200%+ users appear; costs VRAM (R8: 16 MiB per atlas layer) |
| Slice metadata | One `frames.toml` per game: texture, insets per side, tile or stretch per edge, content padding | Encoding insets in file names is fragile |
| Atlas packing | **Runtime:** rely on iced's atlas (`guillotiere`, 2048 layers). Pre-cut slices at load time with `Handle::from_rgba` (prototype). Build-time packing (`etagere 0.3.1`, `texture_packer 0.30.0`) only if R8 measures atlas churn | Build-time packing breaks iced's per-handle model unless iced gains source rects; little benefit today |
| Embedding | **`include_bytes!` for the default theme assets and fonts** (single binary, no install-path lookup, works for portable Windows builds); decode PNG once at startup into RGBA handles | Runtime files: needed only for user themes and dev hot reload. Startup decode cost is small (a few hundred KB of PNG) |
| Theming of assets | Neutral grey art plus pre-tinting at load (multiply in RGBA) per palette, cached per theme | Separate art per color multiplies authoring work; a runtime tint shader needs a custom pipeline |
| Hot reload in development | `dev-assets` Cargo feature: a `notify` watcher on `tokens.toml` and `assets/` sends `Message::ThemeReloaded(Arc<Tokens>, AssetSet)`. Code hot reload: iced 0.14 `hot` feature (`cargo-hot` / subsecond, `iced_debug-0.14.0/src/lib.rs:117, 432-473`) | Restarting the app on every change is slow for art iteration |
| Fonts | Embed OFL fonts in `sift-ui/assets/fonts` with their `OFL.txt` files; ship the license texts in the packaged NOTICE (R10). Do not subset RFN fonts without renaming | Subsetting saves about 300 KB for Alegreya at the cost of RFN renaming work |

### 2.7 Mock-first workflow with a single token source

The user approves static HTML/CSS mocks before non-trivial UI code (user rules; `docs/PLAN.md` rows 10, 16, 17). The prototype proves one source can feed both worlds: `tokens.toml` produced `OUT_DIR/tokens.rs` and `OUT_DIR/tokens.css` (`build.rs`, 72 LOC), and the CSS contains `:root { --space-md: 8px; ... --rarity-rare: #FFFF77; }` plus `[data-game="poe1"] { --color-accent: #C9A86A; ... }`.

**Recommended workflow:**

1. `crates/sift-tokens/tokens.toml` is the only hand-edited source. `crates/sift-ui/assets/` holds the art.
2. `just tokens` runs a small `xtask` (or `cargo run -p sift-tokens-gen`) that writes **committed** files: `crates/sift-tokens/src/generated.rs` and `design/mocks/tokens.css`. `just tokens-check` regenerates into a temp dir and fails on a diff. Add it to `just check` and CI.
   - Why not `build.rs` (used in the prototype for speed): output lands in `OUT_DIR`, so mocks cannot see it, reviewers cannot diff it, and rust-analyzer shows less. Committed output is reviewable and lets the mock folder work with no Rust toolchain.
3. `design/mocks/` holds static HTML using only `var(--...)` tokens, the same OFL fonts (`@font-face` to `crates/sift-ui/assets/fonts`) and the same PNG frame art via CSS `border-image` (CSS's native 9-slice, with the same insets from `frames.toml`, which the generator also emits as CSS). Mocks are published only with authorization; the user selects one.
4. After selection, the chosen mock becomes the acceptance reference. `sift-ui` gets a `gallery` binary (the Storybook analog) and `iced_test` snapshot tests for each primitive and pattern in both games and contrast modes.
5. Visual comparison of mock and implementation is manual at first. Automated pixel comparison between a browser and iced is not meaningful (different rasterizers and text shapers), so compare layout metrics instead (Risk R9-7).

Token format: TOML is hand-friendly and matches the repo. The W3C Design Tokens Community Group JSON format is the interop standard for tools such as Style Dictionary and Figma plugins. The generator can export it later if an external design tool joins (status of that spec not verified for this report).

### 2.8 UI architecture

**Elm-style state (verified API).** `iced::application(boot, update, view).theme(..).subscription(..).font(..).default_font(..).scale_factor(..)` (`iced-0.14.0/src/application.rs:79-89, 234-253, 363-410`). Overlays with several surfaces will likely use `iced::daemon` (R2, R8).

**Component status (verified).** `Component` lives in `iced_widget/src/lazy/component.rs` behind the `lazy` feature and has been `#[deprecated(since = "0.13.0", note = "components introduce encapsulated state and hamper the use of a single source of truth. Instead, leverage the Elm Architecture directly, or implement a custom widget")]` (`component.rs:44-49`). On master (0.15-dev), `widget/src/component.rs` has a reworked `Component<'a, Message, Theme, Renderer>` with `update`, `view`, `listen`, `operate`, without the deprecation, from the `bless-component` branch (commits through 2026-10-07). It may come back in 0.15, but its API is not stable. **Do not depend on it in 0.14.**

**Recommended feature module shape:**

```text
crates/sift-feature-price-check/src/
  lib.rs        // pub use State, Message, Action; pub fn update, view
  state.rs      // domain + UI state (selected mods, ranges, query status)
  message.rs    // enum Message { ToggleMod(ModId), SetRange(ModId, Range), Search, Results(..) }
  update.rs     // fn update(&mut State, Message, &Ctx) -> Action
  view.rs       // fn view<'a>(&'a State, &Ctx) -> sift_ui::Element<'a, Message>
```

- `Action` is an enum the parent interprets: `None`, `Run(Task<Message>)`, `RequestFocus`, `Close`, `OpenTrade(Url)`. This keeps side effects visible at the root, as recommended by iced's own examples since `Component` was deprecated.
- Root: `enum Message { PriceCheck(price_check::Message), Settings(settings::Message), Platform(PlatformEvent), Tick(Instant) }`, with `Element::map` and `Task::map` at the boundary. Platform events (R2 to R5) enter only through `Platform`.
- `Ctx` carries read-only shared data: tokens or theme handle, game, locale bundle, scale settings, clock.
- `sift_ui::Element<'a, M> = iced::Element<'a, M, SiftTheme, iced::Renderer>`, so feature crates never name the theme or renderer.
- `lazy` (feature `lazy`) with a hashed dependency caches large subtrees such as result lists and filter rule lists.

**Keyboard navigation and focus (verified).** Only `text_input` and `text_editor` implement the `focusable` operation in iced_widget 0.14 (grep of `iced_widget-0.14.2/src`). Operations `focus`, `unfocus`, `focus_next`, `focus_previous`, `is_focused` exist (`iced_core-0.14.0/src/widget/operation/focusable.rs:29-240`; `iced_runtime` exposes `focus_next()` as a task). Sift's custom buttons, toggles, scrub inputs and range editors must implement `Focusable` in `operate` and draw a focus ring. Overlay keyboard focus is also a platform concern: the overlay holds OS focus only during explicit interaction (`docs/PLAN.md` overlay verification), so keyboard navigation applies to the settings window and focused overlay sessions.

**Accessibility status (verified).** No screen-reader support in iced 0.14; AccessKit integration is open as drafts (#3111 "draft: Accesskit integration", #1849 "WIP: Iced accessibility", both updated 2026-12-10). Given that, Sift should deliver: high-contrast palettes, text scale, minimum 11 px rendered text, color-independent cues (prefix glyphs or icons for mod kinds and a pattern for rarity in color-blind mode), keyboard operability in the settings window, and reduced motion. Revisit screen readers when AccessKit lands.

**Localization.** UI strings via Fluent: `fluent-bundle 0.16.0` and `fluent 0.17.0` (crates.io, 2025-05) with `unic-langid`. Put `.ftl` files per locale in `sift-ui/locales/` (or per feature). Add a test that every message id exists in every locale, and a typed key enum generated from the default locale (same generator as tokens) to catch typos at compile time. Game item text is the parser's concern (R7): tooltips display the game's own strings, so the font fallback stack must cover every PoE client language, not just Sift's UI locales.

**DPI and user scaling (verified API, inferred policy).** `application(..).scale_factor(fn(&State) -> f32)` multiplies the OS scale factor per window (`application.rs:410, 518`). Recommend two settings, as Scalpel has: `ui_scale` (0.75 to 2.0) applied through `scale_factor`, and `text_scale` (1.0 to 1.5) applied by multiplying the type tokens in `SiftTheme`, which only reflows text. Pixel snapping: `crisp` feature (default), `snap(true)` on images, and 9-slice grid lines rounded to whole logical pixels (prototype). Physical-pixel rounding at fractional OS scales needs Linux and Windows verification (Risk R9-5).

### 2.9 Feasibility prototype results

**Location:** `/private/tmp/sift-research-r9/ninepatch` (throwaway, outside the repo).

| File | LOC | Purpose |
| --- | --- | --- |
| `tokens.toml` | 60 | Single token source (spacing, radius, type, motion, rarity, two game palettes) |
| `build.rs` | 72 | Generates `tokens.rs` and `tokens.css` |
| `src/texture.rs` | 69 | Procedural 96 x 96 frame (hash noise, rim, gold bevel, corner diamonds) cut into 9 handles |
| `src/nine_slice.rs` | 218 | 9-slice container widget, `PreSliced` and `ClipTrick` modes, glow, children on a new layer |
| `src/spaced_text.rs` | 111 | Letter spacing, optional `smcp`, shadow via cosmic-text and `fill_raw` |
| `src/theme.rs` | 158 | `SiftTheme` with `Base` and four `Catalog` impls |
| `src/lib.rs` | 135 | App: price-check header, item tooltip, game switch, `Animation<bool>` glow, frames subscription |
| `tests/snapshot.rs` | 40 | `iced_test` snapshots per game, mode and backend; click test; CSS generation check |

**Versions resolved** (`Cargo.lock`): iced 0.14.0, iced_core 0.14.0, iced_widget 0.14.2, iced_wgpu 0.14.0, iced_tiny_skia 0.14.1, iced_winit 0.14.1, iced_test 0.14.0, cosmic-text 0.15.0, wgpu 27.0.1, toml 0.9 (build). Features: `image`, `advanced`, `wgpu`, `tokio` on top of defaults.

**Results:**

- `cargo build` and `cargo build --release` succeed on macOS aarch64 with Rust 1.100.0. The release binary is 15.3 MB unstripped with default features (R8 covers feature trimming).
- `timeout 6 ./target/debug/ninepatch` opened a window and ran until killed (exit 124, no panic).
- `ICED_TEST_BACKEND=wgpu cargo test --test snapshot`: 5 passed in 0.6 to 1.3 s. `ICED_TEST_BACKEND=tiny-skia`: 5 passed (the tests only record baselines; visual review found the defects below).
- Visual check of `snapshots/poe1-presliced-wgpu.png`: frame, corner ornaments, noise, glow, letter-spaced shadowed title in Marcellus SC, rarity-colored two-line header, separators, Alegreya SC mod lines with white values and blue text, gold primary button and ghost button all render correctly.

**API surprises (each verified by a failing then fixed render or compile):**

1. **Layer order hid children** behind the frame images (2.5 fact 1). Fixed with `renderer.with_layer`.
2. **Font family matching depends on weight.** fontdb registers `AlegreyaSC-Medium.ttf` as family "Alegreya SC", weight 500 (`tests/fonts.rs`). `Font::with_name("Alegreya SC")` defaults to weight 400 and **silently fell back to the default sans**. It worked with `Font { weight: Weight::Medium, ..Font::with_name("Alegreya SC") }`. Sift needs a startup or test check that every font role resolves to the intended face.
3. **tiny-skia** ignores per-image clips and misplaces stretched images (2.5 facts 4 and 5). Rounding the 9-slice grid did not remove the seams; only wgpu is correct.
4. **`rich_text` needs an explicit link type** when spans carry no links: `rich_text::<(), Message, SiftTheme, iced::Renderer>([...])`. Otherwise type inference fails (E0282).
5. **Generated module names collide with keywords** (`pub mod type`). The generator must emit `r#type`.
6. **`iced_test` snapshots are exact-byte PNG or SHA-256 comparisons** (`iced_test-0.14.0/src/simulator.rs:265-330`), always at scale factor 2.0 (`simulator.rs:221`), with file names suffixed by renderer name. Cross-GPU baselines will differ, so CI needs a pinned backend and adapter, or a tolerance compare that the public API does not provide (R10).
7. `Image` has no tint color, so rarity-tinted art must be pre-tinted into separate handles.

### 2.10 Design system architecture (deliverable)

```text
sift-tokens (no iced dependency)
  tokens.toml -> generated.rs: Tokens, Palette, TypeRole, Motion, Density, FrameSpec
sift-ui (depends on iced, sift-tokens)
  theme/      SiftTheme, Catalog impls, derive.rs (hover/pressed/disabled), contrast.rs
  assets/     fonts (OFL + licenses), frames/<game>/*.png, icons/*.svg, frames.toml
  primitives/ NineSlice, ThreeSlice, Separator, Label(SpacedText), Icon, FocusRing
  components/ Button, Toggle, Checkbox, Slider, RangeEditor, ScrubInput, Tabs, Tooltip,
              Popover, VirtualList, ItemTooltip, ModRow, PriceTag, Sparkline
  patterns/   PriceCard, FilterPanel, SettingsSection, Toast
  l10n/       Fluent bundles, typed keys
  gallery     binary + iced_test snapshots (both games x normal/high-contrast)
sift-feature-* (depend on sift-ui only)
```

Rules: features compose components and patterns; components compose primitives; only `sift-ui` touches `iced::advanced`; only `sift-tokens` contains literal colors and sizes (enforced with Clippy `disallowed-methods` and a grep check in `just check`).

---

## 3. Recommendations

| # | Decision | Alternatives considered | Tradeoffs |
| --- | --- | --- | --- |
| 1 | Custom `SiftTheme` with semantic class enums per `Catalog` | (a) `iced::Theme::custom` with closures per call site; (b) the built-in `Theme` plus `.style(fn)` everywhere | Custom theme: one Catalog impl per used widget (about 15) up front, but call sites stay declarative and token-only. (a)/(b) are faster to start but spread colors through feature code, repeating Scalpel's leakage |
| 2 | `tokens.toml` with a committed generator output and CI drift check | (a) `build.rs` (prototype); (b) Rust as source of truth with CSS exported by a test; (c) DTCG JSON plus Style Dictionary (Node) | Committed output is reviewable and mock-friendly. (a) hides output; (b) makes designers edit Rust; (c) adds a Node toolchain to a Rust repo |
| 3 | Pre-cut 9-slice widget on wgpu, content on a new layer | (a) clip-bounds trick; (b) custom `shader` primitive with one quad per panel and slice math in WGSL; (c) `canvas` drawing | Pre-cut is portable and simple. (a) is wgpu-only. (b) is the most efficient (one instance, tiling in shader) but costs a pipeline and testing; revisit if R8 shows image instance pressure. (c) lacks image tiling control |
| 4 | wgpu required for the textured skin; flat quad skin for software fallback | Fix tiny-skia offsets upstream | tiny-skia is gone on master; upstream effort should target `vello_cpu` after 0.15 |
| 5 | OFL fonts embedded; optional user-provided Fontin | Ask exljbris for redistribution permission; ship Fontin anyway | Permission may be possible but has to be recorded and is unusual for an MIT/Apache repo; shipping it unlicensed is a legal risk |
| 6 | No GGG art; runtime-fetched item icons pending user decision | Ship ripped icons like other tools | Runtime fetch needs network and cache but keeps the repo clean |
| 7 | `fill_raw` text widget for tracking, features and shadow | Wait for iced to expose letter spacing; use per-glyph `text` widgets | `fill_raw` works now but couples to `iced::Renderer`; keep it in one module so it can be dropped when iced adds the feature |
| 8 | Elm per feature with `Action`, custom widgets for interaction state | `Component` (deprecated); `iced_aw` components | Some wiring boilerplate in exchange for one source of truth and a stable API. Revisit `Component` after 0.15 ships |
| 9 | Motion tokens plus reduced motion, frames subscription only while animating | Always-on frame subscription; CSS-like transitions everywhere | Lower idle CPU (R8) and fewer surprises over the game |
| 10 | `iced_aw` only case by case (number_input, context_menu) | Build everything in-house; adopt `iced_aw` wholesale | `iced_aw` (MIT, 0.14.1) follows iced releases, but each widget needs Catalog impls for `SiftTheme` and its look is not game-native. In-house for anything visible in the overlay |

---

## 4. Risks and unknowns

| ID | Risk | Likelihood | Impact | How to retire |
| --- | --- | --- | --- | --- |
| R9-1 | Runtime-fetched GGG item icons are unlicensed | Medium | Medium | User decision; option to disable icons; cache only, never redistribute; check GGG ToS text in full |
| R9-2 | OFL faces do not feel close enough to the games | Medium | Medium | Mock comparison of 3 type pairings per game before implementation; commission or customize an OFL font (renamed, RFN-compliant) if needed |
| R9-3 | `fill_raw` or `advanced::graphics` API changes in 0.15 | Medium | Low | Isolate in `sift-ui/src/primitives/label.rs`; track master `graphics/src/text.rs`; fall back to plain `text` |
| R9-4 | Extra layers per textured panel cost GPU time or break batching | Low | Medium | Gallery benchmark with 20 framed panels in R8's harness; switch to a shader 9-slice if needed |
| R9-5 | Fractional OS scales (125%, 150%, 175%) cause seams or blur in 9-slices on Linux and Windows | Medium | Medium | PoC 3 on ghost and Windows; round slice edges in physical pixels using the window scale |
| R9-6 | Missing glyphs for Russian, CJK and Thai in display fonts | High | High (for those users) | Font fallback stack per locale (system or on-demand Noto); test fixture with item names in every PoE client language |
| R9-7 | Mock and app diverge (browser versus cosmic-text metrics) | Medium | Medium | Shared tokens and fonts; compare layout metrics, not pixels; keep mocks static and small |
| R9-8 | User accents produce illegible text | Medium | Low | Contrast check plus Oklch lightness clamp in `derive.rs` with tests |
| R9-9 | Snapshot tests flaky across GPUs | High | Medium | Pin `ICED_TEST_BACKEND` and adapter in CI (R10); store per-platform baselines; consider an upstream tolerance API |
| R9-10 | Font weight and family mismatch falls back silently (seen in the prototype) | High | Low | Startup assertion or test that each `TypeRole` resolves in the font database |
| R9-11 | iced 0.15 release changes styling or widget APIs (vello_cpu, transition, popover, Component) | High (timing unknown) | Medium | Keep iced usage inside `sift-ui`; plan an explicit upgrade task; read master CHANGELOG at each milestone |

---

## 5. Proof-of-concept candidates

| PoC | Scope | Success criteria | Platform |
| --- | --- | --- | --- |
| 1. Token generator | `sift-tokens` plus xtask: TOML to committed Rust and CSS, drift check in `just check` | Changing one color updates both outputs; check fails on hand edits; generated Rust passes the repo's strict Clippy | macOS |
| 2. sift-ui gallery | NineSlice (tiled edges), ThreeSlice header, Separator, Label, Button, Toggle, ScrubInput, ItemTooltip in both games and high contrast | Snapshot tests on wgpu; visual approval against the chosen mock | macOS |
| 3. Scale and DPI sweep | Gallery at OS scales 100/125/150/175/200% times `ui_scale` 0.75 to 2 | No seams, no blurred text, slice edges aligned | Linux (ghost: X11 and Wayland), Windows |
| 4. Overlay transparency with textures | Framed panel over the game with translucent surfaces | Correct premultiplied alpha, no dark fringes on frame edges, click-through regions unaffected | Linux, Windows (with R2 to R5) |
| 5. Virtualized list | 10,000-row filter rule list with variable content | 60 fps scroll, layout under 2 ms per frame (R8 harness) | macOS, then Linux |
| 6. Range editor and scrub input | Keyboard and mouse, min/max constraints, decimals | Unit-tested math; focus navigation via `focus_next` | macOS |
| 7. Locale font fallback | Item tooltips with Russian, Korean, Chinese, Thai names | No tofu; startup cost measured | macOS, Linux |
| 8. Mock pair | Two to three static HTML mocks of the price card using generated CSS and OFL fonts | User selects one (only with publish authorization) | Browser |

---

## 6. Platform verification matrix

| Item | macOS now | Needs Linux (ghost) | Needs Windows |
| --- | --- | --- | --- |
| Theme, Catalog impls, tokens, generator | Yes (verified) | No | No |
| 9-slice, text widgets, rich text rendering | Yes on Metal via wgpu (verified) | Vulkan/GL driver check | DX12/Vulkan check |
| Snapshot tests (`iced_test`) | Yes (verified, both backends) | CI baseline with a pinned adapter | CI baseline |
| Fractional scaling and pixel snapping | Partly (macOS uses 2x) | Yes: X11 Xft DPI, Wayland fractional-scale | Yes: 125%, 150%, per-monitor DPI |
| Transparent overlay compositing of textures | No (regular window only) | Yes (X11 ARGB visual, layer-shell) | Yes (DWM transparency) |
| Fonts and fallback | Yes for embedded fonts | System fallback via fontconfig | System fallback (DirectWrite font set) |
| Keyboard focus in overlay | Settings window only | Overlay focus handoff | Overlay focus handoff |
| Animation cost | Yes (R8 measured) | Re-measure on integrated GPU | Re-measure |
| Software fallback (tiny-skia now, vello_cpu later) | Yes (seams verified) | GPU-less VM | GPU-less VM |

---

## 7. Cross-track implications

- **R2 (Iced integration):** `theme::Base::base()` must return a transparent `background_color` for overlay surfaces (prototype does). Layer order (quads, primitives, images, text) affects any custom primitive. Prefer wgpu-only builds; tiny-skia is being replaced by `vello_cpu` on master.
- **R3, R4, R5 (platform shells):** per-output scale factors must reach `SiftTheme` so asset tiers and slice snapping use the effective scale. Translucent textured panels must not change input regions: hit-testing uses widget bounds, not alpha.
- **R6 (workspace):** add `sift-tokens` (no iced dependency), `sift-ui`, a gallery binary and an xtask or generator crate. Only `sift-ui` may use `iced::advanced`. Enforce token-only styling with Clippy `disallowed-methods`.
- **R7 (item data):** share `Rarity` and `ModKind` enums between the parser and `sift-ui` (probably in a small `sift-model` crate) so tooltips map parsed data to tokens without string matching. Item text in all client languages sets the font fallback requirements.
- **R8 (performance):** animation budget (frames only while animating), atlas VRAM (pre-tinted handles multiply textures: budget per theme), layer count per frame, `SpacedText` buffer caching, font loading cost of CJK fallbacks.
- **R10 (testing, CI, packaging):** `iced_test` snapshot tests need pinned backends and per-platform baselines; exact-byte comparison is brittle. Packaging must include `OFL.txt` for every embedded font and must not include GGG assets. The token drift check belongs in `just check`.

---

## 8. Sources

### Repository and reference code (read-only)

- `docs/PLAN.md` (rows 10, 12, 16, 17; overlay verification)
- `Cargo.toml` (lints), `justfile`, `rust-toolchain.toml`
- Scalpel (AGPL-3.0, lessons only): `src/shared/theme/palette.ts:3-18`, `derive.ts:21-47`, `presets.ts` (ids `poe1`, `poe2`), `active.ts`, `tailwind.config.js:7-44`, `src/renderer/src/styles.css:1-8, 17, 44, 107`, `src/renderer/src/components/primitives/*`, `features/settings/tabs/ViewTab.tsx:21-22`, `THIRD-PARTY-NOTICES.md:43-44, 61`, `src/renderer/src/assets/other/`, `.github/screenshots/price-check.png`, `filter-editor.png`, `src/renderer/src/shared/LootLabel.tsx:94`, `features/filter/filter-block-editor/FilterBlockEditor.tsx:396`, `features/div-card-explorer/CardChips.tsx:55`

### Crate sources (verified in `~/.cargo/registry/src`)

- `iced-0.14.0`: `Cargo.toml` features; `src/application.rs:79-89, 234-253, 363-410, 518`; `src/advanced.rs`
- `iced_core-0.14.0`: `src/theme.rs:14-105, 212-255`; `src/theme/palette.rs:9-22`; `src/image.rs:14-39, 304-336`; `src/renderer.rs:79-91`; `src/shadow.rs`; `src/text.rs:20-46, 379-410`; `src/animation.rs:4-143`; `src/shell.rs:66-71`; `src/widget.rs` (Widget trait); `src/widget/operation/focusable.rs:29-240`; `src/widget/text.rs:404-413`
- `iced_widget-0.14.2`: `src/button.rs:487-594`; `src/container.rs:462-570`; `src/rule.rs:199-215`; `src/column.rs:316-331`; `src/lazy/component.rs:44-49`; `src/lazy/helpers.rs`; `src/helpers.rs:1194, 1238`
- `iced_wgpu-0.14.0`: `src/layer.rs:19-28`; `src/lib.rs:329-402, 806-814`; `src/image/mod.rs:619-700`; `src/shader/image.wgsl:40-120`; `src/image/atlas.rs:13-14`; `src/primitive.rs:14-87`
- `iced_tiny_skia-0.14.1`: `src/engine.rs:554-591`; `src/raster.rs:41-80`
- `iced_graphics-0.14.0`: `src/text.rs:116-189, 357-360`
- `iced_test-0.14.0`: `src/simulator.rs:45-100, 199-330`
- `iced_debug-0.14.0`: `Cargo.toml` (`hot`), `src/lib.rs:117, 432-473`
- `cosmic-text-0.15.0`: `src/attrs.rs:138-150, 162-197, 236-318`; `src/buffer.rs:625-690`
- `iced_aw-0.14.1`: `src/widget/` listing, `Cargo.toml` (MIT)

### Live sources (fetched 2026-12-21)

- crates.io API: iced 0.14.0 (2025-12-07), iced_widget 0.14.2, iced_layershell 0.19.1, iced_aw 0.14.1, iced_test 0.14.0, cosmic-text 0.19.0 (latest; iced 0.14 uses 0.15), fluent 0.17.0, fluent-bundle 0.16.0, resvg 0.51.0, etagere 0.3.1, guillotiere 0.7.0, texture_packer 0.30.0, fontdb 0.24.0
- iced CHANGELOG 0.14.0: https://github.com/iced-rs/iced/blob/master/CHANGELOG.md (PRs #2757, #2876, #2960, #3028, #3129, #3000, #2771)
- iced master (version 0.15.0-dev): `widget/src/component.rs`, `popover.rs`, `transition.rs`, `sticky.rs`, `hover.rs`; `vello_cpu/`; PR #3306 https://github.com/iced-rs/iced/pull/3306
- iced accessibility PRs: https://github.com/iced-rs/iced/pull/3111, https://github.com/iced-rs/iced/pull/1849
- Path of Building colors (MIT): https://github.com/PathOfBuildingCommunity/PathOfBuilding/blob/dev/src/Data/Global.lua and https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/dev/src/Data/Global.lua (lines 7-16)
- exljbris EULA and free font license: https://www.exljbris.com/eula.html
- Font Squirrel Fontin license page (blocked by a bot check; search snippet only): https://www.fontsquirrel.com/license/Fontin
- OFL fonts: https://github.com/google/fonts/tree/main/ofl/marcellussc, `alegreyasc`, `cinzel`, `cormorantsc`, `imfellenglishsc`, `spectralsc`, `alegreyasanssc`
- GGG Terms of Use: https://www.pathofexile.com/legal/terms-of-use-and-privacy-policy (search snippet only)
- Official forum on third-party tools: https://web.poecdn.com/forum/view-thread/3734853, https://www.pathofexile.com/forum/view-thread/3474232
- Community wiki colour pages could not be fetched (bot protection); PoB was used instead

### Throwaway experiment artifacts (outside the repo)

- `/private/tmp/sift-research-r9/ninepatch/` (prototype source, `Cargo.lock`, `snapshots/*.png`, `snapshots/tokens.css`)
- `/private/tmp/sift-research-r9/fonts/` (downloaded OFL fonts and `OFL.txt`)
- `/private/tmp/sift-research-r9/iced-CHANGELOG.md`, `master-component.rs`, `exl-eula.html`
