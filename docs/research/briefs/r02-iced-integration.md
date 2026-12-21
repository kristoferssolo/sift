# Sift research track R2: Native Iced integration and custom rendering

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
- Throwaway experiments go only under /private/tmp/sift-research-r2/ (for example `cargo new` to check that crates resolve and compile on macOS). Never add dependencies to the Sift repo.
- Separate verified facts (cite file path:line, URL, crate version) from inference. Mark uncertainty explicitly.
- Challenge the proposed stack where evidence supports a better alternative. Every recommendation names alternatives considered and tradeoffs.
- Other research tracks running in parallel cover: R1 Scalpel feature inventory, R2 Iced integration and rendering, R3 Wayland, R4 X11/Wine/Proton, R5 Windows, R6 workspace architecture, R7 item parsing/trade/data, R8 performance, R9 UI design system, R10 testing/CI/packaging. Stay in your lane, but note cross-track implications in a short section.

## Output

Write the report to /Users/kristians/repos/sift/docs/research/02-iced-integration.md in GitHub Markdown. Do not use em dashes. Structure:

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
Validate Iced as Sift's UI toolkit and design how it integrates with native overlay windowing on every platform.

1. Verify the current iced release (0.14.x date and changelog; anything newer such as 0.15 in development), its wgpu and winit versions, renderer architecture (iced_wgpu, tiny-skia fallback), multi-window support (`iced::daemon`), transparent windows per platform, window levels (always on top), click-through (winit `set_cursor_hittest`), X11 override-redirect and window types, skip taskbar, showing without activation, positioning in physical vs logical pixels, and DPI handling.
2. Determine whether one iced application can drive: (a) regular windows on macOS for development, (b) layer-shell surfaces on Wayland, (c) X11 override-redirect or topmost windows, (d) Windows layered, topmost, no-activate windows. Identify the integration seam: iced's program traits, `iced_winit`, `iced_runtime::UserInterface` for a custom shell, and raw-window-handle access to native handles from iced windows.
3. iced_layershell (waycrate/exwlshelleventloop): current version, maintainer activity, compatible iced version, multi-surface support, runtime changes to input region, keyboard interactivity, anchors, margins and layer, output binding, and whether it can coexist with winit windows in one process. Compare with driving layer-shell ourselves via smithay-client-toolkit while reusing iced_wgpu.
4. Compare integration options: (1) iced + iced_winit plus native platform hooks, (2) iced_layershell on Wayland + iced_winit elsewhere sharing one core program, (3) a custom shell that owns windowing (smithay-client-toolkit, x11rb, windows-rs, AppKit later) and embeds iced through iced_runtime/iced_wgpu, (4) other frameworks: egui, Slint, Xilem/Masonry/Vello, Dioxus native/Blitz, Makepad, or a bespoke wgpu + vello + taffy + parley stack. Judge against overlay needs, the custom textured design ambition, text quality, animation, idle cost and long-term maintenance.
5. Custom rendering: the `shader` widget, `canvas`, custom `Widget` implementations and renderer primitives, custom wgpu primitives, image handling (and whether 9-slice is native), SVG, text rendering quality (cosmic-text) and custom fonts, the 0.14 animation API, subscriptions, and Tokio integration.
6. Idle behavior: redraw-on-demand semantics, event loop wakeups and their implications for idle CPU/GPU.
7. Feasibility experiment on macOS under /private/tmp/sift-research-r2/: a minimal iced 0.14 app with a transparent, undecorated, always-on-top window and a small custom widget. Verify it compiles; run it briefly under `timeout` if practical. Report the exact crate versions that resolve and any API surprises.
8. Recommend the integration architecture (where the seam between shared UI and platform shells sits) and the PoCs needed to retire the biggest risks.
