# Sift research track R8: Performance architecture and benchmarking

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
- Throwaway experiments go only under /private/tmp/sift-research-r8/ (for example `cargo new` to check that crates resolve and compile on macOS). Never add dependencies to the Sift repo.
- Separate verified facts (cite file path:line, URL, crate version) from inference. Mark uncertainty explicitly.
- Challenge the proposed stack where evidence supports a better alternative. Every recommendation names alternatives considered and tradeoffs.
- Other research tracks running in parallel cover: R1 Scalpel feature inventory, R2 Iced integration and rendering, R3 Wayland, R4 X11/Wine/Proton, R5 Windows, R6 workspace architecture, R7 item parsing/trade/data, R8 performance, R9 UI design system, R10 testing/CI/packaging. Stay in your lane, but note cross-track implications in a short section.

## Output

Write the report to /Users/kristians/repos/sift/docs/research/08-performance.md in GitHub Markdown. Do not use em dashes. Structure:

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
Define Sift's performance architecture, budgets and benchmarking strategy. Read and apply ~/.claude/skills/optimize-rust-performance/SKILL.md. Substantiate claims with measurements; label anything unmeasured as an estimate.

1. Performance budgets for an always-running game overlay: idle CPU (target effectively 0%), idle GPU (no continuous redraw), memory footprint (RSS), startup time to ready and to first overlay frame, hotkey-to-overlay latency (copy, parse, match, render), item parse latency, stat matching latency, trade query end-to-end, filter document load and save for large filters (1 to 2 MB, e.g. NeverSink), animation frame times, binary size. Use Scalpel (Electron) as a baseline where evidence exists (issues about RAM, CPU). Propose targets with reasoning.
2. iced 0.14 and wgpu: idle behavior (redraw on demand, event loop wakeups, subscription polling), backend choice per OS, present modes (Fifo vs Mailbox) and power, GPU memory for textured UI (atlases, compressed textures), glyph caches, device creation and pipeline cache costs at startup, shader compilation, what happens when an overlay is hidden vs destroyed.
3. Measure, do not speculate: under /private/tmp/sift-research-r8/ build a minimal iced 0.14 app on macOS (release build) and measure process start to first frame, idle CPU over 30 s, RSS, and frame times for a simple continuous animation versus idle. Repeat enough to report variance. Document the method so it can be rerun on Linux and Windows. State that macOS numbers do not transfer directly.
4. Benchmarking strategy: criterion vs divan vs gungraun (iai-callgrind) for instruction-count benchmarks that are stable in CI, a benchmark corpus of item texts and filters, CI regression detection (CodSpeed, bencher.dev, github-action-benchmark), allocation profiling (dhat, counting allocators in tests), tracing spans for latency with an in-app diagnostics view, and profiling tools per OS (samply, cargo-flamegraph, Tracy via tracing-tracy, perf/hotspot, Windows Performance Analyzer, Superluminal).
5. Hot-path data structures and algorithms: stat matching (aho-corasick, regex-automata, perfect hashing with phf), string interning (lasso), compact game data (rkyv zero-copy vs postcard), concurrency (Tokio vs dedicated threads, rayon for bulk loads), allocator choice (mimalloc), avoiding redundant layout and text shaping in iced.
6. Release profile recommendations (lto, codegen-units, panic strategy, strip, split debuginfo) with tradeoffs, and how to keep debug builds fast for development.
7. Deliver: a budgets table, a measurement harness design (including how to measure idle CPU/GPU of the overlay in CI or semi-automated on real machines), the CI integration plan, and a performance checklist for implementers.
