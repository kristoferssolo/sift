# Sift research track R6: Cross-platform Rust workspace architecture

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
- Throwaway experiments go only under /private/tmp/sift-research-r6/ (for example `cargo new` to check that crates resolve and compile on macOS). Never add dependencies to the Sift repo.
- Separate verified facts (cite file path:line, URL, crate version) from inference. Mark uncertainty explicitly.
- Challenge the proposed stack where evidence supports a better alternative. Every recommendation names alternatives considered and tradeoffs.
- Other research tracks running in parallel cover: R1 Scalpel feature inventory, R2 Iced integration and rendering, R3 Wayland, R4 X11/Wine/Proton, R5 Windows, R6 workspace architecture, R7 item parsing/trade/data, R8 performance, R9 UI design system, R10 testing/CI/packaging. Stay in your lane, but note cross-track implications in a short section.

## Output

Write the report to /Users/kristians/repos/sift/docs/research/06-workspace-architecture.md in GitHub Markdown. Do not use em dashes. Structure:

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
Design a deliberate Cargo workspace architecture for a long-lived cross-platform overlay that will grow substantially.

1. Propose the crate graph: domain crates (game data, item model, item parser, stat matching, trade client, pricing, filter document and editor, regex generation, client log), application core (state, commands, events, settings, persistence), UI (design tokens, widget library, views/screens), platform abstraction (traits plus per-OS adapters), overlay shell (window host), the app binary, dev tooling (xtask), benches and fixtures. Give a mermaid diagram, each crate's responsibility and its allowed dependencies.
2. Dependency direction rules (domain never depends on UI or platform; UI never on OS crates; native handles never reach views) and how to enforce them mechanically (cargo-deny bans, an xtask that checks `cargo metadata`, cargo-modules).
3. Cross-cutting design: feature flags and cfg gating, error strategy (thiserror per crate, color-eyre at the binary), tracing (subscriber layers, rotating file logs, an in-app diagnostics view), configuration (serde, TOML vs RON, schema versioning and migrations), persistence (rusqlite vs sqlx vs redb vs fjall; which data warrants which), async runtime (Tokio inside iced, actor/task model, cancellation, backpressure), single instance and IPC, crash reporting (panic hooks, minidumps via crash-handler/minidumper), update hooks.
4. Extensibility and plugins: evaluate WASM components (wasmtime with WIT and the component model, extism), Lua (mlua), Rhai, dynamic libraries (abi_stable) and out-of-process plugins. Consider what plugins need (UI contributions, item context, trade access, hotkeys, storage) and sandboxing. Study Scalpel's plugin system (PLUGINS.md, src/plugin-sdk, src/main/plugins) and src/shared/contracts for lessons. Recommend a phased plugin strategy and which public interfaces to stabilize early versus keep internal.
5. Workspace hygiene: workspace.dependencies, workspace.lints carrying over the strict lints in Cargo.toml, toolchain pinning, crate naming (sift-*), publish = false, whether cargo-hakari is worth it, compile-time budget (incremental builds, linkers such as mold or lld, sccache, splitting heavy dependencies), xtask vs just responsibilities.
6. Sketch public API shapes in Rust for the key platform traits (for example GameWindowTracker, OverlayHost, InputRegion, Clipboard, HotkeyService, InputInjector, ScreenCapture) and the event types that flow from platform to core and core to UI, keeping macOS compatible and making the macOS development window a first-class "regular window" backend.
7. Recommend how much of this to build up front versus grow into, with explicit criteria for splitting crates later.
