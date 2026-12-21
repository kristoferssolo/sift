# Sift research track R4: X11, XWayland, Wine and Proton integration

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
- Throwaway experiments go only under /private/tmp/sift-research-r4/ (for example `cargo new` to check that crates resolve and compile on macOS). Never add dependencies to the Sift repo.
- Separate verified facts (cite file path:line, URL, crate version) from inference. Mark uncertainty explicitly.
- Challenge the proposed stack where evidence supports a better alternative. Every recommendation names alternatives considered and tradeoffs.
- Other research tracks running in parallel cover: R1 Scalpel feature inventory, R2 Iced integration and rendering, R3 Wayland, R4 X11/Wine/Proton, R5 Windows, R6 workspace architecture, R7 item parsing/trade/data, R8 performance, R9 UI design system, R10 testing/CI/packaging. Stay in your lane, but note cross-track implications in a short section.

## Output

Write the report to /Users/kristians/repos/sift/docs/research/04-x11-wine-proton.md in GitHub Markdown. Do not use em dashes. Structure:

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
Design Sift's X11 and XWayland overlay path, including Wine and Proton specifics.

1. Study Scalpel's packages/platform/src/linux/common/x11-xwayland (especially active-window.ts and the Wine pointer grab fix: fork merge of fix/x11-overlay-wine-pointer-grab, upstream PR scalpelpoe/scalpel#695 and issue #658) and electron-overlay-window src/lib/x11.c. Document every behavior: active window detection (_NET_ACTIVE_WINDOW, PropertyNotify), window identification (WM_CLASS such as steam_app_238960 and the PoE2 app id, title, _NET_WM_PID, Wine class names; verify PoE2's app id), geometry tracking (ConfigureNotify, coordinate translation, reparenting window managers, frame extents), fullscreen handling, override-redirect vs managed overlay windows, _NET_WM_STATE_ABOVE, input shapes (XShape ShapeInput) for click-through, focus stealing, Wine pointer and keyboard grabs in fullscreen and how to work around them, and ARGB visuals plus compositors for transparency.
2. Hotkeys and input on X11: XGrabKey vs XInput2 raw events vs XRecord, interaction with Wine games that grab the keyboard, key injection via XTest to send the copy shortcut to the game, clipboard selections (CLIPBOARD, PRIMARY), INCR transfers, ownership changes and timeouts.
3. XWayland specifics: under a Wayland compositor, which X11 calls work and which fail (global key grabs, XTest injection, screen capture, stacking above an XWayland fullscreen game), and when Sift should use the X11 path vs the native Wayland path for an XWayland game.
4. Wine and Proton specifics: fullscreen modes (exclusive vs borderless), DXVK/VKD3D impact, Gamescope sessions (can an overlay appear inside gamescope? Steam Deck), window class names for PoE1/PoE2 under Proton and standalone launchers (Lutris, Bottles, Heroic), and the Wine Wayland driver (winewayland.drv) in recent Wine/Proton versions and what it means when the game becomes a native Wayland client.
5. Rust ecosystem: x11rb (version, extensions: shape, xfixes, xinput, xtest, randr, composite), x11-clipboard and arboard, winit's X11 capabilities (override-redirect, window types) and how to reach the native window from an iced/winit window to apply shapes and properties.
6. Recommend Sift's X11 architecture and adapters behind the shared platform traits (WindowTracker, OverlaySurface, InputRegion, Clipboard, HotkeySource, InputInjector), with PoCs and a verification plan on ghost listing which window managers and compositors to test.
