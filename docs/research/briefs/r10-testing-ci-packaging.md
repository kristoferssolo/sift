# Sift research track R10: Testing, CI, packaging and developer infrastructure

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
- Throwaway experiments go only under /private/tmp/sift-research-r10/ (for example `cargo new` to check that crates resolve and compile on macOS). Never add dependencies to the Sift repo.
- Separate verified facts (cite file path:line, URL, crate version) from inference. Mark uncertainty explicitly.
- Challenge the proposed stack where evidence supports a better alternative. Every recommendation names alternatives considered and tradeoffs.
- Other research tracks running in parallel cover: R1 Scalpel feature inventory, R2 Iced integration and rendering, R3 Wayland, R4 X11/Wine/Proton, R5 Windows, R6 workspace architecture, R7 item parsing/trade/data, R8 performance, R9 UI design system, R10 testing/CI/packaging. Stay in your lane, but note cross-track implications in a short section.

## Output

Write the report to /Users/kristians/repos/sift/docs/research/10-testing-ci-packaging.md in GitHub Markdown. Do not use em dashes. Structure:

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
Plan Sift's testing strategy, CI, packaging and developer infrastructure.

1. Testing for a cross-platform overlay: unit tests (nextest), snapshots (insta), property tests (proptest), fuzzing (cargo-fuzz or bolero) for the item parser and filter parser, golden fixtures, HTTP replay (wiremock, httpmock or recorded cassettes) for the trade API, iced UI testing (iced_test and headless rendering in 0.14; verify what exists), visual regression via offscreen wgpu rendering on software adapters (lavapipe on Linux, WARP on Windows) with image diffing, platform integration tests (Xvfb plus a window manager for X11; headless Sway, weston or cage for Wayland; Windows runners), and manual test gates with a structured evidence template.
2. CI on GitHub Actions: an OS matrix (ubuntu, windows, macos), caching (Swatinem/rust-cache, sccache), required checks, linting cfg-gated code on each OS, cargo-deny (licenses: ban AGPL/GPL dependencies; advisories; bans; sources), cargo-audit, unused dependency detection (cargo-machete or cargo-udeps), toolchain policy, docs, coverage (cargo-llvm-cov), benchmark jobs, dependency update automation (Renovate vs Dependabot), conventional commit or PR title enforcement, changelog (git-cliff is already configured). Keep the starter-rs conventions: just recipes, mise pins, CI calling just recipes. Estimate runtime budgets.
3. Packaging and distribution (plan only, nothing to publish): Linux (AppImage; Flatpak feasibility given evdev, layer-shell, compositor IPC and uinput needs; .deb/.rpm via cargo-deb and cargo-generate-rpm; AUR; Nix flake), Windows (MSI via cargo-wix/WiX, NSIS or Inno Setup, MSIX, winget, portable zip), auto-update options (Velopack, self_update, cargo-dist installers), code signing (Azure Trusted Signing, SignPath for open source), reproducibility, and cargo-dist feasibility.
4. Developer tooling: just recipes and mise pins to add (macOS dev loop, cross-checking Linux and Windows cfg code from macOS via `cargo check --target` and cargo-xwin), bacon, pre-commit hooks, xtask for code generation (design tokens, game data), a Podman image for Linux builds on ghost (Debian 13; no Homebrew there), diagnostic bundles for bug reports, and a feature-gated in-app inspector for development.
5. Evaluate the current repo tooling (Cargo.toml lints, justfile, mise.toml, .github/workflows/ci.yml, cliff.toml, rust-toolchain.toml) and recommend concrete changes for a workspace, in priority order.
6. Deliver: a test pyramid with tools, a CI workflow design (jobs, triggers, runtime budget), a packaging matrix, a developer tooling plan, and the prioritized list of repo changes.
