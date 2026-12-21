# Sift Coordinator Brief

Opus 5.5 coordinates Sift, a native Rust overlay for Path of Exile 1 and 2 using iced 0.14, iced_layershell 0.19.1, and wgpu. Planned targets are Windows, Linux X11/Wine, and Wayland compositors with layer-shell. GNOME is excluded and macOS waits until later.

## Orchestration Rules

- Open one T3 feature thread per row once its dependencies pass.
- Delegate research, platform checks, and reviews inside each thread to scoped subagents.
- Run every thread in Guided mode by default. Never edit files, commit, push, or merge without explicit user authorization or an explicit workflow command.
- Design the UI to feel native to Path of Exile, using original artwork. Produce distinct static UI mocks and get user selection before writing non-trivial iced UI code.
- Pause downstream threads at manual test gates until the user validates behavior over live PoE1 and PoE2 clients.
- Keep remaining Scalpel parity work in a separate backlog starting only after Gate 2 passes.

## Dependency-Numbered Feature Threads

| ID | Deps | Feature Thread | Acceptance Criteria |
| --- | --- | --- | --- |
| 1 | None | Workspace scaffold | Build Iced with wgpu on Linux and Windows. Gate iced_layershell behind Linux cfg. Define platform events and shared overlay state without leaking OS handles into views. |
| 2 | 1 | Game window detector | Define detection contracts with recorded PoE1/2 fixtures. Represent missing bounds and unknown output explicitly. Implement native tracking in 3–5. |
| 3 | 2 | Windows overlay shell | Transparent wgpu overlay tracks game bounds, keeps focus in game, and passes clicks through. |
| 4 | 2 | X11 and Wine overlay | Transparent borderless overlay stays above Wine/Proton PoE with click-through and focus intact. |
| 5 | 2 | Wayland layer-shell | iced_layershell 0.19.1 binds game output with empty idle input region on supported compositors. |
| 6 | 3, 4, 5 | DPI and multi-monitor | Coordinates align across mixed-DPI displays and monitor moves without drift. |
| 7 | 6 | Gate 1 live overlay test | User confirms interactive regions, text focus, dismissal, click-through, alt-tab, and DPI over live PoE1 and PoE2. |
| 8 | 7 | Hotkeys and clipboard | Game-scoped hotkey triggers copy and reads clipboard only while PoE1/2 has focus. Handle stale data, timeouts and concurrent clipboard changes. |
| 9 | 8 | PoE1/2 item parser | Parses rarity, base, mods and sockets using an explicit game context with unit tests for both games. |
| 10 | 9 | Price check UI mocks | Distinct static mocks for price card and filter panel shown and one chosen by user. |
| 11 | 9 | Trade API and cache | Rate-limited async client handles both games, league selection, local cache, cancellation and 429 backoff against recorded fixtures. Verify current official API requirements before live access. |
| 12 | 10, 11 | Price check overlay | iced 0.14 renders chosen mock with parsed item and live prices without focus loss. |
| 13 | 12 | Mod filter controls | Toggle mods, edit roll ranges, and re-query trade API with live count feedback. |
| 14 | 13 | Gate 2 core loop test | User confirms copy, parse, price check, and refiltering over live PoE1 and PoE2. |
| 15 | 14 | Filter document | Round-trip representative PoE1/2 filters without losing comments, encoding, unknown directives or rule order. Report malformed input with line numbers. |
| 16 | 15 | Local filter editor | Preview changes to a fixture, detect concurrent edits, save atomically, restore backup and verify a clean diff after undo. Use approved mocks. |
| 17 | 14 | Settings and layout | Approved static mocks precede draggable widgets, per-game settings and layout persistence. Recover offscreen panels. |
| 18 | 16, 17 | Packaging | Install and smoke-test Linux and Windows builds in isolated environments. Keep distribution and publishing separately authorized. |

## First handoff

Start with thread 01 only. Use Claude Opus 5.5 as coordinator. Give each task a title like `Sift 04 · X11 and Wine overlay`. Keep a ledger in the coordinator thread with the task ID, T3 link, base revision, owner, status, test evidence and blockers. A plan alone grants no implementation permission.

Use T3 project threads for features and scoped subagents inside them for research, test design and independent review. Give each implementation thread an isolated T3 worktree based on the integrated dependency revision. Start 03–05 in parallel after 02, then 10–11 after 09 and 15 and 17 after 14. Assign one owner to shared manifests and lockfiles. Reconcile changes before opening dependent work. Do not copy worktree paths between machines.

### Feature thread prompt

> Read the applicable instructions and this plan. Own task [ID] on [base]. Inputs are [dependency results]. Scope is [files and interfaces]. Stay within [authorized mode]. Delegate a focused investigation or test-design task, then seek independent review of the completed work. Keep platform code out of shared views. Report the changed paths, focused checks, manual evidence, open risks and revision if committed. Return blockers to the coordinator. Do not start sibling threads.

## Overlay verification

Use a transparent test surface and one focusable control. Verify that clicks outside reach the game and clicks inside never leak. Toggle keyboard focus only on explicit interaction. Verify dismissal, game exit, alt-tab, fullscreen transitions, monitor moves and fractional scaling. Record OS, compositor, game, display mode, GPU, scale, idle CPU/GPU usage and observed failures. Mark untested combinations pending. A headless build cannot pass the live gates.

Use Scalpel and electron-overlay-window as read-only behavior references. Check Scalpel's `packages/platform/src/linux/common/x11-xwayland/active-window.ts` for Wine pointer grabs and `packages/platform/src/linux/common/wayland/focus.ts` for focus races. Check the overlay library's `src/lib/wayland/README.md` for KWin tracking and clipboard constraints. Probe capabilities per compositor. Keep macOS possible by isolating native handles and coordinate conversions.

## Further backlog

After Gate 2, inventory Scalpel features with the user. Split selected items into individual threads with dependencies and acceptance checks. Candidates include regex generation, economy audit, online filter sync, cheat sheets, game switching, chat macros, client log tracking, PoE1 calculators and plugins. No automatic parity commitment.
