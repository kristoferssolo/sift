# Sift architecture

Sift is a native Rust overlay for Path of Exile 1 and 2. This document describes the target architecture and the conventions every crate follows. Decisions and their tradeoffs are in [`adr/`](adr/); evidence is in [`research/`](research/); work order and status are in [`ROADMAP.md`](ROADMAP.md).

## Goals

- **Surpass Scalpel** in accuracy, reliability, performance, aesthetics and extensibility, without inheriting its architecture. Scalpel is AGPL-3.0 and a reference for features, flow and general layout only ([ADR 0002](adr/0002-clean-room-licensing.md)).
- **Calm and convenient:** one compact tabbed window in Source Sans 3 with original artwork only, every price check control in one tab, and PoE1 and PoE2 told apart by tokens ([ADR 0011](adr/0011-design-system.md)).
- **Cost nothing while idle:** zero windows and effectively zero CPU while the game is closed; no redraws while static ([ADR 0013](adr/0013-performance-budgets.md)).
- **First-class Linux and Windows,** macOS-compatible architecture, GNOME out of scope.
- **Long-lived:** enforced crate boundaries, explicit platform capabilities, a phased plugin API.

## System overview

```text
            hotkey / sift ctl                        trade API, poe.ninja, CDN
                   |                                          ^
   OS  -->  platform adapters  --events-->  sift-core  --requests--> sift-net
  (game window,     (per OS)                (state, policy,              |
   clipboard,          ^                     services)  <--responses------+
   keys)               |                       |   ^
                       |               snapshot|   |commands
                  SurfaceSpec                  v   |
               interactive regions          sift-ui (views, widgets, theme)
                       ^                       |
                       +----- sift-shell* -----+  (window hosts: winit, exwlshell)
```

1. The **platform layer** tracks the game window, delivers hotkeys, reads the clipboard and injects the copy keystroke. Each OS has one adapter crate behind traits in `sift-platform-api` ([ADR 0006](adr/0006-platform-abstraction.md)).
2. **`sift-core`** owns application state and policy: the capture flow (one copy per key press, clipboard restore, staleness checks), focus gating, game context, services and extension registries. It drives the pure domain crates.
3. **Domain crates** parse items, match stats, build trade queries, model prices and filters. They are synchronous and IO-free ([ADR 0007](adr/0007-game-data-and-parsing.md)).
4. **`sift-ui`** renders views from a core snapshot and emits commands. It declares the surfaces it needs as `SurfaceSpec` data and reports interactive regions.
5. **Shells** host the UI in platform windows: `sift-shell-winit` (macOS development window, X11, Windows) and `sift-shell-wayland` (`iced_exwlshell` layer surfaces) ([ADR 0004](adr/0004-shell-architecture.md)).

## Workspace and layering

Virtual workspace, `members = ["crates/*", "xtask"]`, every crate `sift-*` and `publish = false`. A crate may depend on any crate in a lower layer, and on a crate in its own layer only along the intra-layer edges listed below ([ADR 0005](adr/0005-workspace-layering.md)). Crates are created when their roadmap task starts.

| Layer | Crate | Responsibility | Heavy deps allowed |
| --- | --- | --- | --- |
| 0 | `sift-game` | `Game`, league and realm ids, typed ids, shared value types, `Clock` | serde, thiserror |
| 0 | `sift-platform-api` | Platform traits and events, `Capabilities`, geometry and offscreen recovery, `SurfaceSpec`, input regions | thiserror |
| 1 | `sift-data` | Versioned game data bundles per game and patch, embedded English baselines, validated loading | serde, postcard, zstd |
| 1 | `sift-item` | Item model and clipboard text parser, canonical serializer | none |
| 1 | `sift-stats` | Mod line to trade stat matching with disambiguation, roll ranges | none |
| 1 | `sift-trade` | Sans-IO trade client: query model, request builder, response parsing, rate-limit state machine | serde, serde_json |
| 1 | `sift-pricing` | Economy models, price estimation, currency conversion, sans-IO feeds (Currency Exchange, poe.ninja, leagues): URL, cache policy and response parsing | serde, serde_json |
| 1 | `sift-filter` | Lossless filter document, matcher and label preview; edit operations with undo and diff, tiers from FilterBlade tags | none |
| 1 | `sift-regex` | Stash and map search regex generation | serde |
| 1 | `sift-clientlog` | `Client.txt` grammar and tail state machine | none |
| 2 | `sift-net` | `HttpTransport`, reqwest implementation, User-Agent, fixture transport; `TradeClient` price checks (search then fetch, each under a `sift-trade` limiter permit, with cancellation) | reqwest, rustls, tokio |
| 2 | `sift-store` | Typed settings, their file and migrations, loot filter files (atomic saves, conflict detection, checkpoints, the games' filter folders), past price checks, SQLx pools and migrations for `state.db` and `cache.db`, app directories | sqlx, tokio, toml |
| 2 | `sift-diag` | Tracing subscriber, rolling logs, ring buffer, crash files, diagnostics bundle | tracing-* |
| 2 | `sift-ipc` | Local socket protocol: single instance, `sift ctl`, external event stream | interprocess |
| 3 | `sift-core` | App state, `Command`, `CoreEvent`, services, policies, extension registries | tokio, tokio-util |
| 4 | `sift-theme` | Design tokens as plain values, generated from `tokens.toml` | none |
| 4 | `sift-widgets` | Custom iced widgets, `SiftTheme` catalogs, bundled fonts, gallery example | iced |
| 4 | `sift-ui` | Screens, views, `AppMessage`, view models | iced |
| 5 | `sift-platform` | Facade: backend selection, `FocusArbiter`, coordinate conversion, `regular-window` and `replay` backends | arboard |
| 5 | `sift-platform-windows` | Win32 tracking, hotkeys, clipboard, `SendInput`, window styling | windows-sys |
| 5 | `sift-platform-x11` | x11rb tracking, XInput2, XTest, selections, Wine grab handling | x11rb 0.13 |
| 5 | `sift-platform-wayland` | Compositor IPC trackers, foreign-toplevel, data-control, portals, virtual keyboard | wayland-client, zbus |
| 5 | `sift-platform-macos` | Deferred | objc2 |
| 6 | `sift-shell` | Shell trait, `SurfaceSpec` diffing, runtime shell selection | none heavy |
| 6 | `sift-shell-winit` | iced winit host for macOS dev, X11 and Windows overlays | iced, raw-window-handle |
| 6 | `sift-shell-wayland` | `iced_exwlshell` host (exact pin) | iced_exwlshell |
| 6 | `sift-plugin-host` | Phase 2 Wasmtime component host | wasmtime |
| 6 | `sift-app` | Binary `sift`: CLI, runtime, telemetry, single instance, composition | clap, color-eyre |
| dev | `sift-testkit` | Fakes, fixtures, snapshot helpers (dev-dependency only) | insta |
| dev | `sift-fakegame` | Fake game window and the Windows backend's integration tests | windows-sys, tempfile |
| dev | `xtask` | `layers`, `codegen`, data builds, fixture refresh | cargo_metadata |

Intra-layer edges (the complete list; adding one is a reviewed change to `xtask/layers.toml` and this table, and Cargo rejects cycles):

| Layer | Allowed edges |
| --- | --- |
| 1 | `sift-stats` → `sift-item`, `sift-data`; `sift-trade` → `sift-item`, `sift-stats`; `sift-pricing` → `sift-data`; `sift-filter` → `sift-item`, `sift-data`; `sift-regex` → `sift-data` |
| 4 | `sift-widgets` → `sift-theme`; `sift-ui` → `sift-widgets`, `sift-theme` |
| 5 | `sift-platform` → `sift-platform-windows`, `sift-platform-x11`, `sift-platform-wayland`, `sift-platform-macos` (each behind its `cfg(target_os)`) |
| 6 | `sift-shell-winit`, `sift-shell-wayland` → `sift-shell`; `sift-app` → `sift-shell`, `sift-shell-winit`, `sift-shell-wayland`, `sift-plugin-host` |

`sift-shell` therefore never depends on a concrete shell: its runtime selection returns a shell kind, and `sift-app` constructs the matching host.

Rules, enforced by `cargo xtask layers` (internal edges and each workspace crate's allowed external dependencies) and `cargo deny check` (licenses, advisories, sources and a few wrapper bans):

1. Layer 1 crates never depend on UI, platform, Tokio, network or storage crates.
2. `sift-ui`, `sift-widgets` and `sift-theme` never depend on OS crates, shells or `sift-platform*` adapters; `sift-ui` may use `sift-platform-api` data types.
3. Native handles appear only in `sift-shell*` and `sift-platform*`.
4. Only `sift-app` uses `clap`, `color-eyre` and the plugin host.
5. Platform selection is `cfg(target_os)`, never a Cargo feature.

## Platform model

Contracts in `sift-platform-api` ([ADR 0006](adr/0006-platform-abstraction.md)):

- `GameWindowTracker` emits six `WindowEvent`s: `Attached`, `Moved`, `Focus`, `Minimized`, `Fullscreen` and `Detached`, with an explicit `Placement` (`Exact`, `OutputOnly`, `Unknown`) and opaque `GameWindowId` and `OutputId`. `Attached`, the window-found event, carries the matched window title rather than a `Game`: layer-0 crates cannot depend on each other, so `sift-platform-api` cannot name `sift-game`'s type, and `sift-core` maps the title to a game with `Game::from_str`.
- `Clipboard` reads text with an optional sequence number and writes text. `HotkeyService` delivers game-scoped actions. `InputInjector` accepts a closed `Injection` set and refuses unless the game is focused. `ScreenCapture` returns a frame or a typed `CaptureFailure`.
- `Capabilities` states what the active backend supports (click-through, tracking, unfocused clipboard, injection, hotkey mode). Features degrade from capabilities, never from backend names.
- Adapters are synchronous and push into a non-blocking `EventSink`. `sift-core` owns retries, timeouts, staleness and debouncing.

Backends:

| Backend | Presentation | Game tracking | Hotkeys | Injection | Clipboard |
| --- | --- | --- | --- | --- | --- |
| Windows | Topmost, tool, no-activate window; DirectComposition transparency; region click-through | `SetWinEventHook` on a dedicated thread | `RegisterHotKey` while the game is focused | `SendInput` scancodes | Sequence number, format listener |
| X11 / XWayland | Override-redirect ARGB window, SHAPE input regions | `_NET_ACTIVE_WINDOW`, `ConfigureNotify`, `WM_CLASS steam_app_*` | XInput2 raw events; opt-in `XGrabKey` | XTest | Selection owner tracking |
| Wayland (layer-shell) | One overlay layer surface on the game's output, input region and keyboard interactivity per state | Compositor IPC (KWin, Hyprland, Sway, niri), wlr-foreign-toplevel for focus | XWayland path for XWayland games; GlobalShortcuts portal; opt-in evdev; `sift ctl` | XTest for XWayland games; virtual keyboard; RemoteDesktop portal and libei; opt-in uinput | ext-data-control, then wlr-data-control |
| Regular window | Decorated iced window | Replay fixtures or none | `sift ctl` | None | arboard |

Linux games under Proton are XWayland clients, so Sift reaches the game through X11 even while presenting through layer-shell (the XWayland hybrid). On X11 with Wine fullscreen pointer grabs, a `FocusBroker` chooses between an active keyboard grab and a root `_NET_ACTIVE_WINDOW` handoff; a live PoC picks the default.

Coordinates: platform events carry logical rectangles plus scale; `sift-platform` owns conversions between logical, physical, X11 and per-output spaces. Explicit conversion functions are required because `as_conversions` is denied.

## UI architecture

- Elm-style state per feature; `update` returns an action for its parent; no iced `Component` ([ADR 0011](adr/0011-design-system.md)).
- `sift-ui` exposes `view(state, surface)`, the current `SurfaceSpec` list and an `InteractiveRegions` operation. It never imports `iced::window` or shell crates.
- Default layout is one overlay surface on the game's output with panels positioned relative to the game rectangle; panels have their own z-order and hit testing.
- Keyboard focus is taken only on explicit interaction and released back to the game on dismissal.
- Each tab of the window is a module under `sift_ui::tabs` with its own state, message and view; the window routes messages and knows nothing else about a tab. What a user action asks of the outside (a core command, a web page) leaves the UI as one typed `Effect`, which the shell runs once.
- Shown ages and countdowns name the next second they read differently. The shell sets one timer for it, and none while the window is hidden or nothing counts.
- The layout is tabbed ([mock](design/mocks/tabbed/index.html)): one compact window with a tab bar, a flat near-black panel and a warm accent, set in Source Sans 3, with mods inline and editable in the price check tab ([ADR 0011](adr/0011-design-system.md)).
- Design tokens come from `tokens.toml`, generated into `sift-theme` and CSS for mocks. `SiftTheme` provides semantic classes per widget catalog; PoE1 and PoE2 differ only in tokens.
- `sift-widgets` bundles the fonts and owns the custom widgets: the flat panel, the draggable window, hairline rules, tracked labels and Sift's own icons. It has no wgpu primitives or texture atlas of its own.

## Domain model

- Every API takes an explicit `Game` and language. Both games can be loaded in one process; data loads lazily per game.
- Item text is split into sections and parsed by ordered section parsers; unknown sections are preserved and reported.
- Stat matching normalizes numbers to `#` and looks up a precomputed index from repoe-fork data joined with trade stat ids, with a disambiguation step and a runtime `/data/stats` freshness check.
- The core loop is: hotkey, one copy keystroke, clipboard capture and restore, parse, match, show the item card with the filter verdict, query prices, refine filters.
- Search strings come from `sift-regex`. `sift-core`'s regex service builds an engine per game and tool, searches off the UI thread, answers only the newest selection and keeps presets in `state.db`; the regex tab owns the selection.
- Filters are lossless concrete syntax trees with atomic saves and checkpoints to restore from. `sift-core`'s filter editor service owns the open filter, its unsaved edits and undo history in memory; the filter tab sends it edits and draws the rule it publishes. Its requests have a queue of their own, from the view to the service, that never drops one or changes their order; the values of one slider drag share a place in it. The price check's verdict always follows the saved version. The settings name the open filter; while it has unsaved edits, the next one waits until they are saved or taken back.
- `sift-core`'s history service records each price check in `state.db` with its item text, league, time and the price Sift showed, and keeps the newest 500 of each game. The price checker hands it events without waiting, so storage never delays a check. A past check opens again from its text with its old price, marked with its age; only a search from there asks the trade site. Item text can hold player notes, so its type prints only its length and log messages leave it out.
- The economy audit is a `sift-core` service over that open filter and the pricing service. It works only for the game whose audit is on screen, compares off the UI thread when the filter or the prices change, and drops a comparison that a newer version overtakes. Its tier limits come from the filter itself: between two neighbouring tiers, the price gap with the fewest items on its wrong side. An item is suggested only when both its price and its usual price of the week are at least 1.5 times beyond the limit, and only with enough price history and, in PoE2, trade volume. Applying is one undo step of the filter editor in memory, made for one version of the filter and its prices or not at all, so it asks the pricing service again first; Save writes the file.
- `sift-store` owns the types of the settings together with their file, because migrations produce them and keys that this version does not know stay next to them. The league, loot filter, sellers, currency, hotkeys and size are kept per profile, with one profile in use per game; the window's position is kept per game. The league is either one by name, which stays chosen after it ended, or the current challenge league, which moves on when a new one starts. `sift-core`'s settings service is the only writer. It merges changes that arrive during a write, calls them saved only after the write, and never writes over a file it cannot read.
- The settings tab sends each choice to that service and draws the state that comes back, so it never shows a value that is not in use. It keeps only what is being typed or answered. While it waits for a hotkey it takes every key press before any other widget; the platform layer has to release Sift's own hotkeys for that time, or they fire instead.
- The size of the overlay scales everything a shell draws: `Ui::scale` gives the factor, and the interactive regions are collected with it. The window's position is saved in unscaled logical pixels, so another size leaves its corner in place. Showing the tab looks for new filter files and leagues, and tries a filter again that did not open.
- Services follow the choices in use on a `watch` channel of `Preferences`. A new league, seller choice or currency marks the shown prices as out of date or converts the estimate; only the user starts a search. The economy audit drops the prices and moves of the former league at once and shows prices in the chosen currency. A league that has ended stays chosen and gets no requests. The settings read the league list again whenever the pricing service gets a new one, so an old list from the cache or a failed request at the start corrects itself.

## Services and runtime

- One Tokio runtime owned by `sift-app`, shared with iced through a custom executor (pending PoC) ([ADR 0009](adr/0009-runtime-and-persistence.md)).
- Services are Tokio tasks with cancellation tokens and bounded channels. A full channel drops a click rather than run it late; filter requests and changes to the settings are the exceptions, as losing the last one would lose the user's choice (see Domain model). The UI gets a `watch` snapshot and a bounded event stream; background events are deduplicated before reaching it.
- HTTP goes through `sift-net`. Price feeds are described by `sift-pricing`; `sift-core`'s pricing service fetches them on a schedule and caches them in `cache.db`. Trade rate limiting keeps state per `X-Rate-Limit-Policy` and rule, shared by every endpoint mapped to that policy, and persists penalties ([ADR 0008](adr/0008-trade-and-external-services.md)).
- Settings are versioned TOML with migrations and atomic writes. `state.db` keeps user state and `cache.db` holds disposable data. Each file has its own SQLx pool and embedded SQLx migrations on the shared Tokio runtime ([ADR 0014](adr/0014-sqlx-for-sqlite.md)).

## Observability

- `tracing` everywhere, assembled in `sift-diag`: reloadable filter, rolling file logs, in-memory ring buffer for the diagnostics view, optional Tracy.
- `sift diagnose` writes a redacted bundle (versions, capabilities, backend choices, recent logs, settings without secrets or the folders of loot filters) used for bug reports and live gate evidence.
- Panic hook writes crash files; minidumps arrive behind a feature before public builds.
- Every backend choice and fallback is logged as one structured event and shown in the diagnostics view.

## Extensibility

Phase 0 internal registries, phase 1 IPC event and command stream, phase 2 Wasmtime components with WIT interfaces, capability manifests and declarative UI rendered by Sift widgets ([ADR 0010](adr/0010-plugins.md)).

## Performance

Budgets and lifecycle are in [ADR 0013](adr/0013-performance-budgets.md). Every hot path has a benchmark (divan locally, gungraun in CI), allocation budgets use dhat, and idle CPU, GPU and memory are measured per OS with `sift-perf-harness` before live gates.

## Testing

| Layer | Tools | Runs |
| --- | --- | --- |
| Unit and property | nextest, proptest, insta, doctests | Every OS, every PR |
| Fixtures and replay | Golden item texts, filters, IPC JSON, recorded HTTP cassettes | Every OS, every PR |
| UI | `iced_test` simulator for interaction; Sift golden harness for pixels (wgpu on lavapipe, tolerant diffs) | Every PR |
| Platform integration | Containers with headless Sway, Xvfb and lavapipe; Windows runners with a fake game window | PRs touching platform crates, main, nightly |
| Fuzz | cargo-fuzz | Scheduled |
| Live gates | Manual runs on ghost's seat (Linux) and later Windows hardware | Per roadmap gate |

Verification levels and who runs what are in [ADR 0012](adr/0012-verification-model.md).

## Conventions

- Rust 2024, toolchain pinned in `rust-toolchain.toml`, strict Clippy denied workspace-wide.
- `thiserror` error enums per library crate; `color-eyre` only in the binary; no `unwrap` or `expect` outside tests.
- `mod.rs` for directory modules, `crate::` imports, files under 500 lines, unit tests in a `tests` submodule.
- `cfg(target_os)` for platform code; Cargo features only for options that compile on every OS.
- Every new dependency is justified in its PR and added to its crate's allowlist in `xtask/layers.toml`; crates confined by a cargo-deny wrapper ([ADR 0005](adr/0005-workspace-layering.md)) also get a `deny.toml` entry listing every direct parent.
- Third-party data sources are registered in [`DATA-SOURCES.md`](DATA-SOURCES.md).
