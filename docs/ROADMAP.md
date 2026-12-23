# Sift roadmap

The living plan for Sift: tasks, dependencies, status, owners, threads, gates, risks and open decisions. The coordinator thread keeps it current; each feature PR updates its own row. Architecture is in [`ARCHITECTURE.md`](ARCHITECTURE.md), decisions in [`adr/`](adr/), evidence in [`research/`](research/).

Status legend: `done`, `review` (PR open), `active` (thread running), `ready` (dependencies met), `blocked` (waiting on a named dependency or decision), `planned`.

## How work runs

- **One T3 thread per task**, titled `Sift <ID> · <title>`, in its own worktree branched from the integrated `main` that contains its dependencies. Every task runs as a top-level thread, and all Sift threads live in one T3 group.
- **Briefs** state the task ID, base revision, scope (crates and files), interfaces it consumes and provides, acceptance criteria, relevant ADRs and research, and the permissions granted. The coordinator grants Full Send for Sift implementation tasks unless a task says otherwise.
- **Models:** Claude Opus 5.6 at high effort for architecture, all implementation and independent reviews; Gemini Neon (`antigravity`, `gemini-4-neon`) only for short prose such as PR descriptions. Other provider instances are overflow only, used sparingly and with the coordinator's say-so. Unavailable models are reported, never silently substituted.
- **Review:** substantial PRs pass an independent review through the `sol-loop` steps before merge. The reviewer is a fresh Claude Opus 5.6 delegate at high effort that did not write the change. Codex is not used for reviews. Platform PRs also need their CI integration jobs green.
- **Merging:** every feature thread runs with Full Send and squash-merges its own PR once the independent review approves and the required CI checks pass. The `Protect main` ruleset requires a PR, linear history, squash or rebase merges, the required checks from GitHub Actions and resolved review threads, with no bypass. Feature PRs are squash-merged with a Conventional Commit PR title, which becomes the commit subject. Coordinator PRs whose commits each stand alone may be rebase-merged. Feature threads rebase their own branch onto `main` and push with `--force-with-lease` when needed. The coordinator owns the ruleset: a CI change that renames required checks lands together with a ruleset update.
- **Concurrency budget:** at most four Opus implementation threads at once. Nine concurrent Opus tracks exhausted the five-hour Claude limit in about 20 minutes on 2026-12-21. Reviews share the same Claude limit. Implementation and reviews run at high effort; other work uses the lowest effort that does the job.
- **Shared files:** the coordinator owns the root `Cargo.toml` sections other than `[workspace.dependencies]` additions, `deny.toml`, CI workflows and the ADR index. Threads reconcile `Cargo.lock` by rebasing and re-resolving with `--locked` checks.
- **Live gates** are run by the user on ghost's physical seat ([ADR 0012](adr/0012-verification-model.md)). Agents prepare the build, checklist and evidence template.

## Milestones

| Milestone | Outcome | Exit criterion |
| --- | --- | --- |
| M0 Foundation | Workspace, CI, supply chain, Linux test container, visual direction chosen | F1, F2, F3 merged; D1 selected |
| M1 Building blocks | Domain crates, platform contracts, shell seam, design system foundation, storage, diagnostics, benchmarks, all on macOS | A1 to A9, P1, P2, D2, D3, S1, Q1 to Q3, I1 merged |
| M2 Overlays | X11, Wayland and Windows overlay backends behind the shared shell | P3 to P6 merged; G1 passed on Linux |
| M3 Core loop | Hotkey to priced item card with filter verdict on PoE1 and PoE2, in a tabbed window with filter editor, economy audit, regex, history and settings tabs | U1 to U5, B1, B3, B6, I2 merged; G2 passed on Linux |
| M4 Parity and depth | Trade login, regex engine, client log, plugins, packaging | Per backlog item |

Repository visibility: the user chose to make the repository public after M0's workspace scaffold and CI land. The coordinator confirms with the user before the switch.

## Tasks

### M0 Foundation

| ID | Task | Deps | Where | Status | Thread / PR | Acceptance |
| --- | --- | --- | --- | --- | --- | --- |
| F0 | Foundation research and architecture docs | none | macOS | done | coordinator, [#1](https://github.com/kristoferssolo/sift/pull/1) | Research reports, ADRs 0001 to 0013, ARCHITECTURE, ROADMAP, AGENTS merged |
| F1 | Workspace scaffold | F0 | macOS + CI | done | [#2](https://github.com/kristoferssolo/sift/pull/2) | Virtual workspace per [ADR 0005](adr/0005-workspace-layering.md) with `sift-game`, `sift-platform-api`, `sift-platform`, `sift-core`, `sift-theme`, `sift-widgets`, `sift-ui`, `sift-shell`, `sift-shell-winit`, `sift-app`, `xtask`; workspace lints; `deny.toml` with license policy and wrappers; `xtask layers`; toolchain 1.100.1 with Linux and Windows targets; `--locked` everywhere; `sift` opens a regular iced window on macOS; `just check` and cross-target Clippy pass |
| F2 | CI and supply chain | F1 | CI | done | [#3](https://github.com/kristoferssolo/sift/pull/3) | One `check` job based on the starter-rs workflow runs `fmt-check`, `clippy`, `test`, `doc` and `layers` on Ubuntu, with `clippy` and `test` also on Windows; a `deny` job runs cargo-deny; `Cargo.lock` is verified with `--locked`; nextest config; Renovate config. D2's token drift check runs in `just check`, and a freshness test fails the `test` job on drift. |
| F3 | Linux test container | F1 | ghost (Podman) + CI | done | [#39](https://github.com/kristoferssolo/sift/pull/39) | Proven in CI; the coordinator runs the ghost proof separately. `ci/Containerfile` with -dev packages, headless Sway, Xvfb with a window manager, lavapipe; `just container-build`, `container-test`, `container-shell`; proven on ghost and in CI |
| D1 | Visual direction mocks | F0 | macOS | done | [#11](https://github.com/kristoferssolo/sift/pull/11), redone in [#33](https://github.com/kristoferssolo/sift/pull/33) | Redone: the user rejected Reliquary, the #11 selection, and selected the List direction ([mock](https://github.com/kristoferssolo/sift/blob/10f3f926f3708b98d4251feb062e6e270f9d4ed3/docs/design/mocks/core-loop-list/index.html)), which replaces it ([ADR 0011](adr/0011-design-system.md)); D6 adopts it. Original acceptance: three distinct static HTML directions, each with PoE1 and PoE2 variants, showing a price card, a panel frame, buttons, toggles and typography with OFL fonts; each direction carries a provisional token sheet (CSS custom properties per game, using the planned token names) per [ADR 0011](adr/0011-design-system.md); published for the user; user selects one |

### M1 Building blocks (macOS first)

| ID | Task | Deps | Where | Status | Thread / PR | Acceptance |
| --- | --- | --- | --- | --- | --- | --- |
| D2 | Design token pipeline | F1, D1 | macOS | done | [#19](https://github.com/kristoferssolo/sift/pull/19) | `tokens.toml` from the chosen direction's provisional token sheet; `cargo xtask codegen` emits `sift-theme` constants and CSS variables; `--check` in `just check`, and a freshness test fails CI's `test` job on drift; `SiftTheme` with semantic classes |
| D3 | Widget foundation | D2 | macOS | done | [#21](https://github.com/kristoferssolo/sift/pull/21) | 9-slice frame primitive, glow primitive, texture atlas build, font registration with a resolution test, tracking and small-caps text widget, gallery example; no seams at scales 1.0, 1.25, 1.5, 2.0; full panel prepare and draw under 1 ms |
| D5 | Brand assets and app icon | F1, Q1, Q3 | macOS | blocked | [#6](https://github.com/kristoferssolo/sift/pull/6) | Done in #6: the user-selected Glacier app icon (PNG 1024, ICO) and the transparent logo (SVG, PNG) under `assets/icons/` with original-art provenance. Remaining: window icon wired in `sift-shell-winit` from an embedded PNG, after #5 and #7 merge; packaging metadata left to B13 |
| P1 | Platform contracts and macOS backends | F1 | macOS | done | [#32](https://github.com/kristoferssolo/sift/pull/32) | `sift-platform-api` traits and events per [ADR 0006](adr/0006-platform-abstraction.md); `regular-window` and `replay` backends; `FocusArbiter` ported with attribution; coordinate conversions with property tests; capability-based backend selection as a pure function; recorded event fixtures for PoE1 and PoE2 window lifecycles |
| P2 | Shell seam | P1 | macOS | done | [#35](https://github.com/kristoferssolo/sift/pull/35) | `sift-shell` trait and `SurfaceSpec` diffing; `InteractiveRegions` operation; `sift-shell-winit` regular-window host with two surfaces; idle CPU 0% between animations; regions logged on layout change (PoC-M1) |
| Q3 | Shared runtime PoC | F1 | macOS | done | [#7](https://github.com/kristoferssolo/sift/pull/7) | iced runs on the app-owned Tokio runtime through a custom executor, or ADR 0009 is amended to two runtimes with measurements |
| I1 | Capture flow policy | P1 | macOS | done | [#36](https://github.com/kristoferssolo/sift/pull/36) | `sift-core` capture state machine: one copy keystroke per key press, clipboard borrow and restore, staleness by sequence or owner, timeouts, game-focus gating, basic-copy hint; property tests with a fake backend replaying 0 to 700 ms, missing and stale responses; modifiers always released |
| A1 | Game data pipeline | F1 | macOS | done | [#10](https://github.com/kristoferssolo/sift/pull/10) | `sift-data` bundles per game and patch (postcard plus zstd) from repoe-fork and trade stat ids via `cargo xtask data`; embedded English baseline; versioning; `docs/DATA-SOURCES.md` entries |
| A2 | Item parser | A1 | macOS | done | [#20](https://github.com/kristoferssolo/sift/pull/20) | Done in #20: `sift-item` parser, model and canonical serializer; 61-file corpus (EE2 MIT PoE2 texts with attribution plus hand-written PoE1 and PoE2 texts), snapshot, round-trip and never-panic property tests; parse medians 0.6 to 3.3 µs on macOS. Remaining: a cargo-fuzz target (needs nightly tooling) and self-captured fixtures. Full acceptance: `sift-item` parses PoE1 and PoE2 basic and advanced copies across item classes with explicit `Game`; unknown sections preserved; fixture corpus (self-captured plus EE2 MIT with attribution); snapshot tests and a fuzz target; under 5 µs per item |
| A3 | Stat matcher | A1, A2 | macOS | done | [#22](https://github.com/kristoferssolo/sift/pull/22) | `sift-stats` normalized-hash matching with disambiguation; at least 98% agreement with a hand-checked set of 200 fixture mod lines; under 25 µs for 8 mods |
| A4 | Trade transport and rate limiter | F1 | macOS | done | [#25](https://github.com/kristoferssolo/sift/pull/25) | `sift-net` transport and fixture transport; `sift-trade` limiter with state per `X-Rate-Limit-Policy` and rule shared by every endpoint mapped to that policy, one request in flight until a policy is known, slot reservation, 429 classification, no automatic retry after 4xx; penalty state exported and restored as a versioned value (persisted through `sift-store` in I2); cookie-less requests and `Sift/<version>` User-Agent per [ADR 0008](adr/0008-trade-and-external-services.md); simulation never exceeds advertised buckets, including two endpoints that share one policy |
| A5 | Trade query builder | A3, A4 | macOS | done | [#27](https://github.com/kristoferssolo/sift/pull/27) | Query model from parsed items for both games and the `pathofexile2.com` host; result parsing; cancellation; tests against recorded cassettes |
| A6 | Pricing sources | A4, S1 | macOS | done | [#28](https://github.com/kristoferssolo/sift/pull/28) | Currency Exchange feed and poe.ninja clients with responses cached in `cache.db` and credit; league handling; recorded fixtures |
| A7 | Filter document and verdict | F1, A2 | macOS | done | [#26](https://github.com/kristoferssolo/sift/pull/26) | `sift-filter` lossless CST round-trips representative PoE1 and PoE2 filters byte for byte; malformed input reported with line numbers; read-only matcher returns the matching block for a parsed item; 2 MB filter loads under 10 ms |
| A8 | Pricing fetch service | A6, S1 | macOS | done | [#38](https://github.com/kristoferssolo/sift/pull/38) | `sift-core` service on the app's Tokio runtime that refreshes and caches the A6 feeds (poe.ninja, Currency Exchange digest, leagues) through `sift-net` and `sift-store`; honours each feed's cache freshness and the rate limiter; cancellable; tests with the fixture transport and a temp `cache.db` |
| A9 | Filter edit operations | A7 | macOS | done | [#43](https://github.com/kristoferssolo/sift/pull/43) | `sift-filter` operations that move a base type between tiers, switch Show or Hide, and edit colours, font size and effects, keeping every untouched byte; atomic save with a checkpoint to restore from; safe handling when the file changed on disk |
| Q1 | Benchmarks and perf harness | F1 | macOS, later all | blocked | [#5](https://github.com/kristoferssolo/sift/pull/5) | Done in #5: divan and gungraun benches, `just bench` and `just bench-ci`, dhat budget test, `sift-perf-harness`. Blocked on the only remaining piece: the coordinator-owned Linux CI job that runs `just bench-ci` against a saved `main` baseline. Full acceptance: divan and gungraun benches wired into `just bench` and a CI job; dhat allocation budget tests; `sift-perf-harness` measuring idle CPU, wakeups, RSS and frame times with documented method per OS. Owner: Gemini Neon |
| Q2 | Diagnostics | F1 | macOS | done | [#34](https://github.com/kristoferssolo/sift/pull/34) | `sift-diag` subscriber, rolling logs, ring buffer, panic crash files; `sift diagnose` redacted bundle; gate evidence template in `.github/ISSUE_TEMPLATE/` |
| S1 | Storage foundation | F1 | macOS | done | [#9](https://github.com/kristoferssolo/sift/pull/9) | `sift-store`: app directories per OS, versioned TOML settings with migrations and atomic writes, `state.db` and `cache.db` with separate SQLx pools and embedded SQLx migrations, a typed key-value API in `state.db` for small state such as limiter penalties, a TTL cache API in `cache.db`; corruption and migration tests on temp directories per [ADR 0009](adr/0009-runtime-and-persistence.md) and [ADR 0014](adr/0014-sqlx-for-sqlite.md) |

### M2 Overlays

| ID | Task | Deps | Where | Status | Thread / PR | Acceptance |
| --- | --- | --- | --- | --- | --- | --- |
| P3 | X11 and XWayland backend | P2, F3 | ghost container, seat | planned | | `sift-platform-x11`: tracking, XInput2 hotkeys, XTest injection, selection clipboard, `FocusBroker` with both Wine grab strategies; X11 overlay host in `sift-shell-winit` with SHAPE input regions and window types (PoC-X1); container tests on Xvfb with a window manager |
| P4 | Wayland backend | P2, F3; hybrid part needs P3 | ghost container, seat | planned | | Capability probe; `sift-shell-wayland` on `iced_exwlshell` pinned exactly; full-output overlay surface with runtime input region and keyboard modes; compositor IPC trackers for KWin, Hyprland, Sway, niri plus wlr-foreign-toplevel; data-control clipboard; XWayland hybrid composition; container tests on headless Sway (PoC-L2, P0, P2) |
| P5 | Windows backend | P2, F2 | CI Windows runners | done | [#40](https://github.com/kristoferssolo/sift/pull/40) | `sift-platform-windows`: WinEvent tracking, `RegisterHotKey`, `SendInput`, clipboard sequence; overlay host with no-activate show, persistent extended styles, physical positioning, region click-through (PoC-W1, W2); `sift-fakegame` helper; integration tests on Windows runners |
| P6 | Gate D1: overlay host strategy | P3, P5, P7 | coordinator | planned | | ADR deciding between `iced::daemon` with patches and a Sift-owned fork of `iced_winit`, listing each gap and its resolution |
| P7 | DirectComposition transparency | P5 | CI Windows runners | planned | | `iced_wgpu` 0.14 patched for Windows only: DX12 backend, `DxgiFromVisual`, premultiplied alpha preferred; MIT credit in `THIRD-PARTY-NOTICES.md`; a check on the Windows runner that the surface reports premultiplied alpha; patch removed once upstream iced exposes this |
| G1 | Gate 1: live overlay | P3, P4, Q2, I1 | ghost seat (user) | planned | | User confirms interactive regions, text focus, dismissal, click-through, alt-tab, fullscreen transitions, monitor moves and fractional scaling over live PoE1 and PoE2 on KDE Plasma and one wlroots compositor, plus X11 mode; idle CPU and GPU recorded. Windows portion pending hardware |

### M3 Core loop

| ID | Task | Deps | Where | Status | Thread / PR | Acceptance |
| --- | --- | --- | --- | --- | --- | --- |
| D4 | Core loop mocks | D1, D2, A2 | macOS | done | [#33](https://github.com/kristoferssolo/sift/pull/33) | Done: the user selected List as the core-loop layout ([mock](https://github.com/kristoferssolo/sift/blob/10f3f926f3708b98d4251feb062e6e270f9d4ed3/docs/design/mocks/core-loop-list/index.html)): a small filter verdict, mods inline with checkboxes and editable min and max bounds, then four listings with price, item level and age. Acceptance: distinct static mocks of the price card with filter verdict and the mod filter panel, using real parsed items for both games; user selects one |
| D6 | Adopt the List direction | D4 | macOS | done | [#37](https://github.com/kristoferssolo/sift/pull/37) | `tokens.toml` values taken from the List mock's token sheet for both games, with codegen and the freshness check updated; Source Sans 3 bundled under OFL in place of Marcellus SC and EB Garamond, with `assets/fonts`, `THIRD-PARTY-NOTICES.md` and `docs/DATA-SOURCES.md` updated; ornament primitives the List look does not use removed or made optional, and the gallery updated; WCAG AA contrast tests kept |
| D7 | Tabbed layout | D6 | macOS | done | [#42](https://github.com/kristoferssolo/sift/pull/42) | The user-selected tabbed [mock](design/mocks/tabbed/index.html) committed as the layout and colour reference in place of List; `tokens.toml` values taken from it for both games, with codegen, the freshness check and the WCAG AA contrast tests kept; ADR 0011 and the design record amended |
| D8 | Tab mocks | D7 | macOS | done | [#45](https://github.com/kristoferssolo/sift/pull/45) | The user-approved [mocks](design/mocks/tabs/README.md) for the economy audit, regex, history and settings tabs committed, each a self-contained page for both games that meets WCAG AA text contrast |
| U1 | Price check overlay UI | D3, D4, D6, A5, A6, A7 | macOS, then all | done | [#41](https://github.com/kristoferssolo/sift/pull/41) | Chosen mock ([tabbed](design/mocks/tabbed/index.html)) implemented in `sift-ui`; item card renders immediately; prices stream in; filter verdict shown; no focus loss |
| U2 | Mod filter controls | U1 | macOS, then all | done | [#48](https://github.com/kristoferssolo/sift/pull/48) | Toggle mods, edit roll ranges, keyboard navigation. Edits mark the listings as out of date until Search, because live counts would exceed the trade API's limits |
| U3 | Tabbed window and price check controls | U1, D7 | macOS, then all | done | [#46](https://github.com/kristoferssolo/sift/pull/46) | The [mock](design/mocks/tabbed/index.html)'s tab bar with unfinished tabs clearly marked; chips for links or sockets, quality, item level and base type; Search and Open in Trade; scrolling listings that expand to the full item; a whisper button that sends one action per click (hideout travel needs the trade login, B4) |
| B1 | Filter editor | A9, U3 | macOS, then all | done | [#49](https://github.com/kristoferssolo/sift/pull/49) | The filter editor tab of the [mock](design/mocks/tabbed/index.html) on A9's edit operations: tier, Show or Hide, base types, label colours, font size and effects, with a live label preview; undo and redo while Sift runs, backups to restore and detection of changes on disk |
| B6 | Economy audit | A6, A8, A9, U3 | macOS, then all | done | [#57](https://github.com/kristoferssolo/sift/pull/57) | The [mock](design/mocks/tabs/audit/index.html): retier filter blocks by current prices, grouped into raises and lowers; only raises start ticked, since lowering can hide items; the count and Apply button follow the selection; undo |
| U4 | Regex tab | B5, U3 | macOS, then all | done | [#50](https://github.com/kristoferssolo/sift/pull/50) | The [mock](design/mocks/tabs/regex/index.html) on B5's engine: Want and Avoid per mod in the Show and Hide colours with labels, mod search, the search string with its length limit, copy, and saved presets |
| U5 | History tab | U3, S1 | macOS, then all | done | [#52](https://github.com/kristoferssolo/sift/pull/52) | The [mock](design/mocks/tabs/history/index.html): recent price checks kept locally, searchable, and reopened in the price check tab |
| B3 | Settings, profiles and layout | S1, U3 | macOS, then all | done | [#58](https://github.com/kristoferssolo/sift/pull/58), [#59](https://github.com/kristoferssolo/sift/pull/59) | The [mock](design/mocks/tabs/settings/index.html) on S1's store: profiles and per-game settings that save immediately; hotkeys; overlay size; the overlay placed by dragging, with offscreen recovery |
| I2 | Core loop integration | U1, I1, A8, G1, P5, P6, S1 | all backends | planned | | Hotkey to priced card end to end on X11, Wayland and Windows backends, Windows on the host strategy chosen in P6; limiter penalties persist across restarts; latency spans recorded against [ADR 0013](adr/0013-performance-budgets.md) budgets |
| G2 | Gate 2: live core loop | I2, U2 | ghost seat (user) | planned | | User confirms copy, parse, filter verdict, price check and refiltering over live PoE1 and PoE2. Windows portion pending hardware |

### M4 Parity and depth (ordered backlog)

| ID | Task | Deps | Notes |
| --- | --- | --- | --- |
| B2 | Online filter sync | B1 | FilterBlade filters with intent-based replay of local edits |
| B4 | Trade login | A4 | Optional logged-in session as Scalpel offers; webview login window or pasted id; OS keyring |
| B5 | Regex generator | A1 | Sift's own generator for stash, maps and waystones. Engine done in [#47](https://github.com/kristoferssolo/sift/pull/47) (`sift-regex`: `PoE1` maps, `PoE2` waystones, flasks and free text, with presets); the tab is U4 |
| B7 | Client log | F1 | `sift-clientlog`: zones, level-ups, whispers; Steam and Proton path discovery |
| B8 | Chat macros | I1 | One action per key press |
| B9 | Cheat sheets | U1 | Prefabs and user images |
| B10 | Multi-language clients | A2, A3 | As repoe-fork data allows |
| B11 | `sift ctl` and plugin phase 1 | Q2 | Versioned IPC event and command stream |
| B12 | Plugin phase 2 | B11 | Wasmtime components, WIT, capability manifests, declarative UI |
| B13 | Packaging | G2 | Velopack (Windows installer, AppImage), deb, rpm, AUR; update N to N+1 test; nothing published without authorization |
| B14 | iced 0.15 migration | upstream | When iced 0.15 and `iced_exwlshell` support it |
| B15 | Windows live gate | hardware | Run G1 and G2 checklists on Windows |
| B16 | macOS overlay | deferred | `sift-platform-macos` and an NSPanel host |
| B17 | PoE1 tools | U1 | Dust explorer, divination card explorer, socket recolor |
| B18 | Screen capture features | P3 to P5 | Panel detection and capture-backed tools with their own budgets |

## What can run where

| Now on macOS | Needs Linux (ghost containers or seat) | Needs Windows |
| --- | --- | --- |
| F1, F2 (CI), D1 to D8, P1, P2, S1, Q1 to Q3, I1, A1 to A9, U1 to U5, B1, B3, B6, most of M4 | F3, P3, P4, G1, G2, Linux idle measurements | P5 integration tests (CI runners), Windows live gate (hardware, pending) |

## Proofs of concept

| PoC | Retires | Task |
| --- | --- | --- |
| PoC-M1 runner-agnostic UI with two surfaces and interactive regions | Shell seam design | P2 |
| PoC-R1 9-slice, glow, atlas, fonts | Textured design feasibility and cost | D3 |
| Shared runtime | ADR 0009 runtime choice | Q3 |
| P0 Wayland capability probe | Compositor detection and protocol matrix | P4 |
| PoC-L2 exwlshell overlay with runtime input regions and keyboard modes | Layer-shell interaction model | P4 |
| P2 compositor trackers | Geometry and focus per compositor | P4 |
| P3 mapped versus unmapped surface cost | Direct scanout and VRR for the game | P4, G1 |
| P4 XWayland hybrid | Hotkeys and XTest from a layer-shell process | P4, G1 |
| PoC-X1 X11 overlay with SHAPE regions | X11 presentation and focus | P3 |
| FocusBroker strategies | Wine fullscreen pointer grabs | P3, G1 |
| PoC-W1 Windows transparency, no-activate, styles, DPI | Windows presentation | P5, P7 (transparency) |
| PoC-W2 Windows region click-through | Windows input | P5 |
| D1 host strategy | Fork or patch iced_winit | P6 |

## Risks

| Risk | Likelihood | Impact | Mitigation | Owner |
| --- | --- | --- | --- | --- |
| Wine and Proton fullscreen pointer grabs send overlay clicks to the game | High | High | Two FocusBroker strategies, live PoC on the seat | P3 |
| Windows transparency needs patches or a fork of iced's winit shell | High | High | DirectComposition patch, PoC-W1, gate D1 | P6, P7 |
| `iced_exwlshell` breaks APIs or stalls | Medium | High | Exact pin, isolated crate, smithay-client-toolkit fallback budgeted | P4 |
| Windows behavior unverified without hardware | Certain until hardware | High | CI with a fake game window; Windows live gate tracked as open | P5, B15 |
| GGG changes or blocks the trade endpoints, or PoE2 host migration | Medium | High | Adapter boundary, recorded fixtures, host in data manifest | A4, A5 |
| Stat data lags patches | High | Medium | Runtime `/data/stats` freshness check, data CI diff | A1, A3 |
| Cloudflare challenges on trade requests | Medium | High | Cookie-less requests, 429 classification, no header leakage | A4 |
| Compositor variance (KWin script API, portals, XTest prompts on KWin 6.1 to 6.3) | High | Medium | Capability probing, per-compositor matrix, container tests | P4, G1 |
| Mapped transparent overlay costs the game direct scanout or VRR | Medium | Medium | Measure in PoC P3; unmap instead of hiding where it matters, keeping GPU resources alive ([ADR 0013](adr/0013-performance-budgets.md)) | P4 |
| iced release cadence (0.15 unreleased a year after 0.14) | Medium | Medium | Stay on 0.14 with small patches; B14 migration task | coordinator |
| Claude usage limits stall parallel threads | High | Medium | Concurrency budget; resume threads after reset | coordinator |
| GPL dependency enters transitively | Low | High | cargo-deny license gate on every PR | F2 |

## Open decisions

| Decision | Owner | Needed by |
| --- | --- | --- |
| Visual direction and fonts: resolved 2026-12-22, the tabbed layout with Source Sans 3, replacing List (2026-12-21) and Reliquary ([design record](design/README.md)) | user | D7 |
| Trade login mechanism (webview window or pasted session id) | coordinator, with user review | B4 |
| Windows code signing route (Azure eligibility depends on country; SignPath needs a public repo) | user | B13 |
| Confirm making the repository public after F1 and F2 | user | after F2 |

## Thread ledger

| Task | Thread | Model | Status |
| --- | --- | --- | --- |
| Coordinator | [Native PoE overlay architecture roadmap](t3-thread://v2/79237069-6743-45c9-87f6-2c8e94fd115c/c9cb029a-580b-477b-87f5-6597175bbdff) | Claude Opus 5.5 | active |
| F0 | [Native PoE overlay architecture roadmap](t3-thread://v2/79237069-6743-45c9-87f6-2c8e94fd115c/c9cb029a-580b-477b-87f5-6597175bbdff) | Claude Opus 5.5 | done, merged [#1](https://github.com/kristoferssolo/sift/pull/1) |
| G0 ghost probe | [Sift G0 · ghost Linux environment probe](t3-thread://v2/03e17013-07f2-4cd2-adcd-7f67a05575d2/mcp:launch:4fc9bdb57261a96539203f00bb72b6eb87c490b61d21333d0697d2aa0f8d8466) | Claude Opus 5.5 | done |
| R01 | [Sift R01 · Scalpel feature inventory](t3-thread://v2/79237069-6743-45c9-87f6-2c8e94fd115c/thread:delegated-task:command%3Amcp%3A3baff8fd-05be-4fb0-84f8-840ddb9be002%3Adelegate-task%3Af384c5a3-de83-4701-a00b-85557f782db1) | Claude Opus 5.5 | done |
| R02 | [Sift R02 · Iced integration and rendering](t3-thread://v2/79237069-6743-45c9-87f6-2c8e94fd115c/thread:delegated-task:command%3Amcp%3A3baff8fd-05be-4fb0-84f8-840ddb9be002%3Adelegate-task%3Aa0ee5ae9-64b8-4996-bb2d-822808856efa) | Claude Opus 5.5 | done |
| R03 | [Sift R03 · Wayland and layer-shell](t3-thread://v2/79237069-6743-45c9-87f6-2c8e94fd115c/thread:delegated-task:command%3Amcp%3A3baff8fd-05be-4fb0-84f8-840ddb9be002%3Adelegate-task%3Ad1dad690-4d96-43a1-bfbf-50300b79a6e2) | Claude Opus 5.5 | done |
| R04 | [Sift R04 · X11, XWayland, Wine and Proton](t3-thread://v2/79237069-6743-45c9-87f6-2c8e94fd115c/thread:delegated-task:command%3Amcp%3A3baff8fd-05be-4fb0-84f8-840ddb9be002%3Adelegate-task%3Aa6703040-8e90-44fc-b9ba-f27f0d35bdf8) | Claude Opus 5.5 | done |
| R05 | [Sift R05 · Windows overlay](t3-thread://v2/79237069-6743-45c9-87f6-2c8e94fd115c/thread:delegated-task:command%3Amcp%3A3baff8fd-05be-4fb0-84f8-840ddb9be002%3Adelegate-task%3A36dbc430-5897-4ba7-9ed7-6c2ec605ec59) | Claude Opus 5.5 | done |
| R06 | [Sift R06 · Workspace architecture](t3-thread://v2/79237069-6743-45c9-87f6-2c8e94fd115c/thread:delegated-task:command%3Amcp%3A3baff8fd-05be-4fb0-84f8-840ddb9be002%3Adelegate-task%3Adeb1e268-fb1f-44e3-9e4a-8754737be352) | Claude Opus 5.5 | done |
| R07 | [Sift R07 · Item parsing, trade and data](t3-thread://v2/79237069-6743-45c9-87f6-2c8e94fd115c/thread:delegated-task:command%3Amcp%3A3baff8fd-05be-4fb0-84f8-840ddb9be002%3Adelegate-task%3A62016d0b-ff9b-4161-aede-c751c0242b86) | Claude Opus 5.5 | done |
| R08 | [Sift R08 · Performance and benchmarking](t3-thread://v2/79237069-6743-45c9-87f6-2c8e94fd115c/thread:delegated-task:command%3Amcp%3A3baff8fd-05be-4fb0-84f8-840ddb9be002%3Adelegate-task%3Ad233b77f-31bc-4a01-ad57-9873b084e5df) | Gemini Neon | done |
| R09 | [Sift R09 · UI design system and widgets](t3-thread://v2/79237069-6743-45c9-87f6-2c8e94fd115c/thread:delegated-task:command%3Amcp%3A3baff8fd-05be-4fb0-84f8-840ddb9be002%3Adelegate-task%3A37822f6e-2529-4e17-800a-ff838845bb05) | Claude Opus 5.5 | done |
| R10 | [Sift R10 · Testing, CI and packaging](t3-thread://v2/79237069-6743-45c9-87f6-2c8e94fd115c/thread:delegated-task:command%3Amcp%3A3baff8fd-05be-4fb0-84f8-840ddb9be002%3Adelegate-task%3A03fd29a0-a300-4d2b-98d2-9daf67eeb76f) | Claude Opus 5.5 | done |
| F1 | [Sift F1 · Workspace scaffold](t3-thread://v2/79237069-6743-45c9-87f6-2c8e94fd115c/thread:delegated-task:command%3Amcp%3A519a4cd3-de28-4722-9cef-1859612cbdd7%3Adelegate-task%3Ab3bf1d92-fcb9-49ee-a779-8619111b93ff) | Codex `gpt-6.3-astra` (medium) | done, merged [#2](https://github.com/kristoferssolo/sift/pull/2) |
| D1 | [Sift D1 · Visual direction mocks](t3-thread://v2/79237069-6743-45c9-87f6-2c8e94fd115c/thread:delegated-task:command%3Amcp%3A519a4cd3-de28-4722-9cef-1859612cbdd7%3Adelegate-task%3Afabfea9b-229f-4e1d-9e6d-352e4d697052) | Claude Opus 5.5 | done, merged [#11](https://github.com/kristoferssolo/sift/pull/11) |
| F2 | [Sift F2 · CI and supply chain](t3-thread://v2/79237069-6743-45c9-87f6-2c8e94fd115c/thread:delegated-task:command%3Amcp%3A2dd18d6a-2a54-4701-8317-c6ee785d10d4%3Adelegate-task%3Abdda7b47-a748-437d-865d-fd65a9d9cd09) | Codex `gpt-6.3-astra` (medium) | done, merged [#3](https://github.com/kristoferssolo/sift/pull/3) |
| A1 | [Sift A1 · Game data pipeline](t3-thread://v2/79237069-6743-45c9-87f6-2c8e94fd115c/thread:delegated-task:command%3Amcp%3A2dd18d6a-2a54-4701-8317-c6ee785d10d4%3Adelegate-task%3A40886d46-f449-4b85-b492-5e5f0487f31f) | Codex `gpt-6.3-astra` (medium) | review, open [#10](https://github.com/kristoferssolo/sift/pull/10) |
| S1 | [Sift S1 · Storage foundation](t3-thread://v2/79237069-6743-45c9-87f6-2c8e94fd115c/thread:delegated-task:command%3Amcp%3A2dd18d6a-2a54-4701-8317-c6ee785d10d4%3Adelegate-task%3A71cd569a-ea04-4d18-8492-d695cb35ca4a) | Codex `gpt-6.3-astra` (medium) | done, merged [#9](https://github.com/kristoferssolo/sift/pull/9) |
| Q1 | [Sift Q1 · Benchmarks and perf harness](t3-thread://v2/79237069-6743-45c9-87f6-2c8e94fd115c/thread:delegated-task:command%3Amcp%3A2dd18d6a-2a54-4701-8317-c6ee785d10d4%3Adelegate-task%3A32f627e1-bf15-4565-929f-d2f302f07b60) | Gemini Neon | review, open [#5](https://github.com/kristoferssolo/sift/pull/5) |
| Q3 | [Sift Q3 · Shared runtime PoC](t3-thread://v2/79237069-6743-45c9-87f6-2c8e94fd115c/thread:delegated-task:command%3Amcp%3A2dd18d6a-2a54-4701-8317-c6ee785d10d4%3Adelegate-task%3A14def644-05af-48a5-9b4e-998ce3bd6317) | Gemini Neon | done, merged [#7](https://github.com/kristoferssolo/sift/pull/7) |

## Changelog

- 2026-12-21: Initial roadmap from the ten research tracks, replacing the draft plan.
- 2026-12-21: Review round 1 fixes: listed intra-layer edges, enforcement split between `xtask layers` and cargo-deny wrappers, per-policy rate limits, new S1 storage foundation task, I2 depends on P5 and P6, provisional D1 tokens and D4 after D2, overlay hidden rather than destroyed while the game runs.
- 2026-12-21: F1 merged (#2). `main` protected by a ruleset with rebase merges only. Routine implementation moved to Astra. Started D1, F2, A1, S1, Q1 and Q3; reserved D5 for the brand assets and app icon.
- 2026-12-21: Feature PRs switch to squash merges with Conventional Commit PR titles; rebase merges stay allowed for coordinator PRs.
- 2026-12-21: D1 resolved: the user selected the Reliquary visual direction; its token sheet is the D2 input.
- 2026-12-21: Implementation moves to Opus 5.5 at high effort, reviews stay on Sol and Gemini Neon is limited to short prose. Feature threads are top-level, live in one T3 group and squash-merge their own PRs. D5 assets landed in #6; the window icon remains. Thread ledger refreshed from PR states.
- 2026-12-21: The user rejected Reliquary and selected the List direction as both the visual direction and the core-loop layout: D1 redone, D4 done, ADR 0011 amended. New D6 (D5 already names the brand assets) adopts List in tokens, fonts and widgets before U1. New A8 fetches and caches the A6 feeds in `sift-core` for I2. Q1 waits only on the coordinator-owned bench CI job.
- 2026-12-22: The user selected the tabbed layout, variant "A · Close", replacing List as the layout and colour reference: D7 done, ADR 0011 amended. New U3 builds the tabbed window and new A9 the filter edit operations; B1 moves from the backlog into M3. ADR 0002 corrected on Scalpel's relicensing history. Implementation moves to Opus 5.6.
- 2026-12-22: The user approved mocks for the economy audit, regex, history and settings tabs: D8 done. The audit (B6) and settings (B3) move from the backlog into M3, and new U4 and U5 build the regex and history tabs; B5 stays in the backlog as the regex engine.
- 2026-12-23: Reviews move from Codex to a fresh Claude Opus 5.6 delegate at high effort and now share the Claude limit with implementation.
