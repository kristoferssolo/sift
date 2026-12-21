# Sift research track R9: UI architecture, theming and custom widgets

You are a research subagent for Sift, a native Rust overlay for Path of Exile 1 and 2 meant to surpass Scalpel (an Electron overlay) in functionality, performance, reliability, aesthetics and extensibility. The coordinator (Claude Opus 5.5) is consolidating ten parallel research tracks into the architecture, ADRs and a dependency-ordered roadmap. Today is 2026-12-21. Your training data may be stale: verify versions, APIs and policies against live sources (crates.io, docs.rs, GitHub, official docs) and cite them.

## Context

- Repo: /Users/kristians/repos/sift (branch docs/foundation-plan). Greenfield single crate from a starter template: Rust 2024, toolchain 1.100.0, strict Clippy (pedantic and nursery denied; unwrap, expect, indexing, as_conversions, arithmetic_side_effects denied), just + mise, cargo-nextest, GitHub Actions CI. Read docs/PLAN.md (the draft plan under review), Cargo.toml and justfile first.
- Proposed stack, to validate rather than assume: Cargo workspace, Iced 0.14 with wgpu, iced_layershell for Wayland overlays, x11rb for X11/XWayland, windows-rs for Windows, Tokio, reqwest, serde, tracing, SQLite where persistence warrants it, mise and just.
- Targets: Linux (X11, XWayland, and Wayland compositors with wlr-layer-shell such as KDE Plasma/KWin, Hyprland, Sway, niri) and Windows are first-class. GNOME is out of scope. Native macOS overlay support is deferred, but the architecture must stay compatible with it. Development currently happens on macOS using a regular desktop window to exercise shared UI, state and logic; a Debian 13 laptop ("ghost") is available later for Linux verification. No Windows machine yet.
- The game runs natively on Windows and through Wine/Proton (usually via XWayland) on Linux.
- Design ambition: a UI that feels like a native extension of Path of Exile, with original artwork, custom widgets, textured panels, ornamental borders, game-inspired typography, contextual animations, information-dense layouts, distinct PoE1/PoE2 identities and a reusable design system.
- Engineering ambition: long-lived project, deliberate crate boundaries, plugins and public interfaces considered early, benchmarks and regression detection early, strong observability. Do not constrain recommendations to an MVP mindset, but justify cost.

## Reference repositories (read-only, already cloned)

- Scalpel: /private/tmp/claude-501/-Users-kristians-repos-sift/375f04db-a7e7-43ff-ac9a-1b874126b1f7/scratchpad/refs/scalpel (fork of scalpelpoe/scalpel whose main merges the open Linux desktop PRs; read FORK.md). License AGPL-3.0.
- electron-overlay-window: /private/tmp/claude-501/-Users-kristians-repos-sift/375f04db-a7e7-43ff-ac9a-1b874126b1f7/scratchpad/refs/electron-overlay-window (fork carrying Wayland layer-shell, native input and KWin PRs; read FORK.md). License MIT.

Never modify, build, install or run anything inside them. Read source, tests, docs and git history. You may read upstream issues and PRs with `gh` (read-only), e.g. `gh issue list -R scalpelpoe/scalpel`.

Licensing rule: Sift is MIT OR Apache-2.0. Scalpel is AGPL-3.0, so Sift must never copy its code, data files or assets. Describe behavior, protocols, edge cases and lessons; quote at most a few lines as evidence. electron-overlay-window is MIT, so porting its logic is allowed with attribution; say where that is worthwhile.

## Rules

- Research only. Do not edit any file except your report. Do not commit, push, open PRs or issues, comment on GitHub, install global tools, or start subagents.
- Throwaway experiments go only under /private/tmp/sift-research-r9/ (for example `cargo new` to check that crates resolve and compile on macOS). Never add dependencies to the Sift repo.
- Separate verified facts (cite file path:line, URL, crate version) from inference. Mark uncertainty explicitly.
- Challenge the proposed stack where evidence supports a better alternative. Every recommendation names alternatives considered and tradeoffs.
- Other research tracks running in parallel cover: R1 Scalpel feature inventory, R2 Iced integration and rendering, R3 Wayland, R4 X11/Wine/Proton, R5 Windows, R6 workspace architecture, R7 item parsing/trade/data, R8 performance, R9 UI design system, R10 testing/CI/packaging. Stay in your lane, but note cross-track implications in a short section.

## Output

Write the report to /Users/kristians/repos/sift/docs/research/09-ui-design-system.md in GitHub Markdown. Do not use em dashes. Structure:

1. Summary: at most 10 bullets stating the decisions you recommend
2. Findings: organized by the questions below, with evidence
3. Recommendations: alternatives considered and tradeoffs
4. Risks and unknowns: likelihood, impact and how to retire each
5. Proof-of-concept candidates: scope, success criteria, platform (macOS, Linux, Windows)
6. Platform verification matrix: what can be built and verified on macOS now, what needs Linux, what needs Windows
7. Cross-track implications
8. Sources

Favor depth over breadth, roughly 400 to 900 lines. Your final message: a summary of at most 15 lines with the key recommendations and the report path.

## Track scope
Design Sift's UI architecture, theming and custom widget library, and verify feasibility in iced 0.14.

1. Analyze the visual language of PoE1 vs PoE2 interfaces (panels, frames, headers, item tooltips with rarity colors and separators, typography, palettes, iconography, motion) and describe it precisely enough that original assets can be designed in that spirit without copying Grinding Gear Games assets. Determine what is legally safe: GGG asset usage, Fontin and Fontin SmallCaps licensing, and open-licensed alternatives (OFL fonts with a fitting character).
2. Review Scalpel's theming and UI composition (src/shared/theme, tailwind.config.js, src/renderer/src/components/primitives, theme options, screenshots in .github/screenshots) for lessons only.
3. iced 0.14 theming: Theme, palette, the Catalog/style-function pattern per widget, building a design-token layer (color, spacing, type scale, radii, elevation, motion) that drives custom widgets, runtime theme switching (PoE1 vs PoE2), user accents, and high-contrast or accessibility variants.
4. Custom widget feasibility: `advanced::Widget` implementations for textured panels (is 9-slice image rendering native? if not, via custom primitive or shader widget), ornamental borders, an item tooltip widget with separators and colored mod lines, custom buttons, toggles, sliders, range editors, tabs, virtualized lists, tooltips, popovers, drag handles and numeric inputs. Text: font loading, small caps, letter spacing, text shadows and glows, rich text spans. Animation: the 0.14 animation primitives, easing, reduced motion. Effects: glows, inner shadows, noise textures. Rate each widget's feasibility and approach, with performance implications.
5. Asset pipeline: authoring (SVG vs PNG, DPI tiers), build-time atlas packing, loading (include_bytes vs runtime), asset theming and hot reload in development.
6. Mock-first workflow: the user approves static HTML/CSS mocks before non-trivial UI code. Design a single token source (for example tokens.toml) that generates both CSS variables for mocks and Rust constants for iced, so mocks and the app stay in sync.
7. UI architecture: Elm-style state in iced, feature module structure, message routing, the component pattern in 0.14 (verify whether a Component trait exists or what replaces it), view composition, keyboard navigation and focus, accessibility status, localization (Fluent), DPI and user overlay scaling.
8. Feasibility prototype under /private/tmp/sift-research-r9/ on macOS: an iced 0.14 custom widget that draws a 9-slice textured panel using a procedurally generated placeholder texture plus a custom font. Verify it compiles; run briefly under `timeout` if practical. Report crate versions and API surprises.
9. Deliver: the design system architecture (tokens, primitives, components, patterns), a widget inventory with feasibility ratings and approaches, and the mock-to-implementation workflow.
