# Sift research track R3: Wayland compositor support and layer-shell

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
- Throwaway experiments go only under /private/tmp/sift-research-r3/ (for example `cargo new` to check that crates resolve and compile on macOS). Never add dependencies to the Sift repo.
- Separate verified facts (cite file path:line, URL, crate version) from inference. Mark uncertainty explicitly.
- Challenge the proposed stack where evidence supports a better alternative. Every recommendation names alternatives considered and tradeoffs.
- Other research tracks running in parallel cover: R1 Scalpel feature inventory, R2 Iced integration and rendering, R3 Wayland, R4 X11/Wine/Proton, R5 Windows, R6 workspace architecture, R7 item parsing/trade/data, R8 performance, R9 UI design system, R10 testing/CI/packaging. Stay in your lane, but note cross-track implications in a short section.

## Output

Write the report to /Users/kristians/repos/sift/docs/research/03-wayland-layer-shell.md in GitHub Markdown. Do not use em dashes. Structure:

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
Design Sift's native Wayland support around layer-shell, compositor-specific window tracking and Wayland input/clipboard constraints.

1. Study Scalpel's packages/platform/src/linux (desktops/*, common/wayland including focus.ts, common/layer-shell, common/global-shortcuts, common/regular-window) and electron-overlay-window src/lib/wayland/* (host.c, kwin.c, bus.c, remote-desktop.c, README.md) plus src/wayland/*.ts. Extract every capability, protocol, fallback and edge case: game window tracking per compositor (KWin script plus D-Bus, Sway IPC, Hyprland IPC, niri IPC, foreign-toplevel), output binding, focus races, input region management, keyboard interactivity (on-demand vs exclusive), clipboard (wlr-data-control, ext-data-control-v1), input injection (virtual-keyboard, uinput/ydotool, RemoteDesktop portal/libei), global shortcuts (evdev with the input group, GlobalShortcuts portal), screen capture (wlr-screencopy, ext-image-copy-capture), cursor shape, fractional scaling, and XWayland games under Wayland compositors.
2. Build a protocol support matrix for KWin 6.x, Hyprland, Sway, niri, Wayfire, river, COSMIC and labwc as of late 2026: wlr-layer-shell, ext-foreign-toplevel-list, wlr-foreign-toplevel-management, data-control (wlr and ext), virtual-keyboard, screencopy and ext-image-capture-source/copy-capture, fractional-scale, xdg-activation, plus the relevant portals (GlobalShortcuts, RemoteDesktop/InputCapture). Cite sources such as wayland.app and compositor docs.
3. Rust ecosystem: smithay-client-toolkit, wayland-client and wayland-protocols(-wlr, -misc) versions, iced_layershell (current version, iced 0.14 compatibility, multi-surface, runtime input region and keyboard interactivity changes, anchors/margins/output selection), zbus and ashpd for D-Bus and portals, evdev, uinput options, wl-clipboard-rs, swayipc, hyprland-rs, niri-ipc.
4. Explain how an overlay tracks an XWayland game window via compositor IPC and maps its geometry onto a layer surface on the correct output with scaling. Cover multi-monitor and fractional scaling.
5. Click-through and focus model: empty input region when idle, shaped input regions for interactive widgets, focus handoff from the game to an overlay text field and back without breaking game input, dismissal (Esc, click-away), and how focus races were handled.
6. Recommend Sift's Wayland architecture: capability probing at startup, per-compositor adapters behind traits such as WindowTracker, OverlaySurface, InputRegion, Clipboard, HotkeySource, InputInjector and ScreenCapture, and graceful fallbacks (regular window mode, XWayland path).
7. List what needs live testing on ghost (Debian 13 laptop) and which compositors to prioritize given the PoE Linux player base.
