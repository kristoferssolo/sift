# R6: Cross-platform Rust workspace architecture

Research track R6 for Sift. Date: 2026-12-21. Author: R6 research subagent (Claude Opus 5.5).

Evidence labels used below:

- **Verified**: checked against a cited file, URL, crate version or a throwaway experiment under `/private/tmp/sift-research-r6/`.
- **Inference**: my reasoning from verified facts. Treat as a proposal.
- **Unverified**: plausible but not checked. Retire before relying on it.

## 1. Summary

1. **Use a virtual Cargo workspace with layered `sift-*` crates.** Seven layers: foundation, domain, services, core, UI, platform and composition. Start with about 10 crates in thread 01 and add domain crates when their feature thread starts. Section 2.1 has the analysis and section 2.7 the criteria for splitting crates later. Section 2.8 reconciles crate names with R2, R3, R7, R8, R9 and R10 (`sift-poe-model`, `sift-parse`, `sift-tokens`, `sift-ui`, `sift-feature-*`, `sift-shell-winit` and `-wayland`, `sift-fixtures`) and supersedes 2.1's names.
2. **Give each OS its own platform crate.** Create `sift-platform-windows`, `-x11`, `-wayland` and later `-macos`, each `#![cfg]`-gated to its OS, behind a `sift-platform` facade that holds runtime backend selection and the pure logic. The plan runs threads 3 to 5 in parallel, and separate crates keep those threads out of each other's manifests and code.
3. **Make the regular desktop window a first-class backend.** `sift-platform` provides a `regular-window` backend plus a fixture-replay tracker. Every shared UI, state and logic path can then run on macOS today, and the same backend becomes the GNOME and macOS fallback.
4. **Platform contracts are sync, data-only and handle-free.** `sift-platform-api` defines the traits (`GameWindowTracker`, `Clipboard`, `InputInjector`, `HotkeyService`, `ScreenCapture`), events, `Capabilities` and an `OverlayCommand` enum. Views see `Capabilities` and commands, never a window or OS handle. Policy such as clipboard retry, staleness checks and focus gating lives in `sift-core`. The sketch compiles under the strict lints (section 2.6).
5. **Enforce dependency direction two ways.** cargo-deny `bans.deny` entries with `wrappers` cover external crates (iced, windows, x11rb, wayland, rusqlite, wasmtime). A `cargo xtask layers` check over `cargo metadata` covers internal layers. I verified both on a toy workspace: each caught the violations it was built for.
6. **Cross-cutting choices:**
   - Errors: `thiserror` in libraries, `color-eyre` only in the binary.
   - Tracing: a `tracing` registry with a reloadable filter, a rolling file appender and an in-memory ring layer that feeds a diagnostics view.
   - Settings: TOML with a schema version and table-level migrations.
   - Storage: rusqlite (bundled) in two files, `state.db` and a deletable `cache.db`, each owned by one actor thread.
7. **Run one Tokio runtime (2 workers, matching R8) owned by the binary, and host the UI as a zero-window daemon.** Core services run as plain Tokio tasks (no actor framework) with bounded `mpsc` channels, `watch` snapshots for the UI and a `CancellationToken` tree. `sift-shell` runs `iced::daemon` (or `iced_layershell::daemon` on Wayland). `sift-core` owns the overlay lifecycle: `OverlayCommand::Mount` when the game window attaches, `SetVisible` and input regions while playing, and `Unmount` after a grace period when the game exits. Per R8, that drops the GPU device and leaves about 10 MiB of footprint at idle.
8. **The local IPC socket is a public interface, not just a single-instance lock.** It uses `interprocess` (named pipe or Unix domain socket) and carries a versioned `sift ctl ...` protocol. On wlroots compositors, where global shortcuts are unreliable, users bind keys to `sift ctl price-check`.
9. **Phase plugins.**
   - Phase 0: internal extension registries that built-in features use themselves.
   - Phase 1: an event and command stream over the IPC socket.
   - Phase 2: WebAssembly components on a pinned Wasmtime LTS with a WIT world and declarative UI contributions rendered by Sift's design system.
   - Rejected: abi_stable and native dynamic libraries. Lua (mlua with Luau) and Rhai are fallbacks.
10. **Workspace hygiene:**
    - Move the strict lints to `[workspace.lints]` and add `[workspace.lints.cargo] unused_dependencies` (verified working on cargo 1.100.0).
    - Pin the toolchain and bump it to 1.100.1, which fixes a regression that hit objc2.
    - Mark every crate `publish = false`.
    - Skip cargo-hakari for now. Use OS `cfg`, not cargo features, for platform selection, because the justfile runs `--all-features`.

## 2. Findings

### 2.0 Inputs read

- Sift repo:
  - `Cargo.toml`: a single crate, strict Clippy denies, `clap`, `color-eyre`.
  - `justfile`: `cargo clippy --all-features --all-targets` and `cargo nextest run --all-features` (justfile:31, 36).
  - `rust-toolchain.toml`: pins channel `1.100.0`.
  - `clippy.toml`: test allowances.
  - `mise.toml`.
  - `docs/PLAN.md`: 18 dependency-numbered threads. Threads 3, 4 and 5 run in parallel (PLAN.md:41).
- Scalpel (AGPL-3.0, read only, nothing copied):
  - `PLUGINS.md`
  - `src/main/plugins/*`
  - `src/renderer/src/plugins/*`
  - `src/shared/contracts/*`
  - `packages/platform/src/types.ts`
  - `src/main/game-state.ts`
  - `src/main/overlay.ts`
  - `bricked-releases.json`
  - Related upstream issues.
- electron-overlay-window (MIT): `src/index.ts`, `src/wayland/tracker.ts`, `FORK.md`.
- Halloy (an iced IRC client) workspace manifests, read via the GitHub API, as an iced-ecosystem precedent.
- crates.io API for current versions (table in section 8, Sources).
- Finished sibling reports, read after the first draft: `02-iced-integration.md`, `03-wayland-layer-shell.md`, `07-poe-data-trade.md`, `08-performance.md`, `09-ui-design-system.md`, `10-testing-ci-packaging.md`. Section 2.8 and section 7 integrate them.
- Throwaway experiments in `/private/tmp/sift-research-r6/ws` and `/private/tmp/sift-research-r6/probe`, on Apple M5 Pro (18 cores), macOS, Rust 1.100.0.

### 2.1 Crate graph

#### Precedent and constraints

- **Halloy splits non-UI code into `data`, `ipc` and `irc` crates, with the UI in the root binary** (Verified: Halloy `Cargo.toml` `members = ["data", "ipc", "irc", "irc/proto"]`). Its `data` crate still depends on `iced` and `iced_core` (Verified: `data/Cargo.toml`). Sift should avoid that leak: domain crates should not need a UI toolkit to compile or test.
- **Scalpel hit the problem crate boundaries solve.** A comment in `src/main/game-state.ts:1-11` explains that the game flag lives in its own module so that trade and prices code does not "pull electron-overlay-window / uiohook-napi into their import graphs", which "would otherwise fail to load in Vitest". A Cargo crate boundary makes that rule mechanical instead of conventional.
- **Scalpel's typed IPC channel registry is "preparatory infrastructure... Runtime code does not enforce this registry yet"** (`src/shared/contracts/ipc.ts:1-7`). In Rust, typed enums enforce this from day one.
- **iced 0.14 and iced_layershell 0.19.1 have separate application and daemon builders over the same state, update and view functions** (Verified: `iced-0.14.0/src/application.rs:186,427`, `iced_layershell-0.19.1/src/build_pattern/application.rs:158,240,729`). One program definition can therefore sit behind several window hosts. That is the basis for a separate `sift-shell` crate.
- **iced_layershell needs the root message type to implement `TryInto<LayerShellCustomActionWithId, Error = Message>`** (Verified: `iced_layershell-0.19.1/src/build_pattern/daemon.rs:160-163`). Usually the `#[to_layer_message]` macro supplies this. Inference: Sift should not put that macro on its shared UI message type. The Wayland host can wrap it instead: `enum LayerMsg { App(AppMessage), Layer(LayerShellCustomActionWithId) }` with a manual `TryInto`. Layer-shell types then never reach `sift-ui`.

#### Proposed graph

```mermaid
graph TD
  subgraph L0[Foundation]
    game[sift-game]
    papi[sift-platform-api]
  end
  subgraph L1[Domain, pure and sync]
    data[sift-data]
    item[sift-item]
    stats[sift-stats]
    trade[sift-trade]
    pricing[sift-pricing]
    filter[sift-filter]
    regex[sift-regex]
    clog[sift-clientlog]
  end
  subgraph L2[Services, IO]
    net[sift-net]
    store[sift-store]
    diag[sift-diag]
    ipc[sift-ipc]
  end
  subgraph L3[Application core]
    core[sift-core]
  end
  subgraph L4[UI]
    theme[sift-theme]
    widgets[sift-widgets]
    ui[sift-ui]
  end
  subgraph L5[Platform]
    plat[sift-platform]
    pwin[sift-platform-windows]
    px11[sift-platform-x11]
    pway[sift-platform-wayland]
    pmac[sift-platform-macos, deferred]
  end
  subgraph L6[Composition]
    shell[sift-shell]
    app[sift-app, bin sift]
    plug[sift-plugin-host, phase 2]
  end
  dev[xtask, sift-testkit, benches]

  papi --> game
  data --> game
  item --> data
  stats --> item
  trade --> stats
  pricing --> item
  filter --> game
  regex --> data
  clog --> game
  net --> game
  store --> game
  ipc --> game
  core --> papi & item & stats & trade & pricing & filter & regex & clog & net & store & diag
  widgets --> theme
  ui --> core & widgets & theme & papi
  plat --> papi
  pwin --> papi
  px11 --> papi
  pway --> papi
  pmac --> papi
  plat -. cfg windows .-> pwin
  plat -. cfg linux .-> px11 & pway
  plat -. cfg macos .-> pmac
  shell --> ui & core & plat
  plug --> core & papi
  app --> shell & core & plat & diag & ipc & store & net
  app -. feature plugins .-> plug
```

#### Crate responsibilities and allowed dependencies

The layering rule: a crate may depend only on crates in strictly lower layers. Allowed external crates are listed per crate, and anything not listed needs a layering-table change in review.

| Crate | Layer | Responsibility | Internal deps | External deps allowed |
| --- | --- | --- | --- | --- |
| `sift-game` | 0 | `Game` (Poe1, Poe2), league and realm ids, typed ids, shared value types (`Rarity`, currency units), the `Clock` trait | none | `serde`, `thiserror` |
| `sift-platform-api` | 0 | Platform traits, events, `Capabilities`, geometry (`LogicalRect`, `Scale`, `Placement`), `OverlayCommand`. No OS crates, no runtime | game | `thiserror`, optional `serde` |
| `sift-data` | 1 | Game data tables (bases, mods, stats, uniques) per game and league; loading of bundled generated data and remote overlays; data versioning | game | `serde`, `serde_json`, `thiserror` |
| `sift-item` | 1 | Item model plus the clipboard text parser (`model` and `parse` modules); canonical text serializer | game, data | `serde`, `thiserror`, `regex`-free preferred (R7/R8) |
| `sift-stats` | 1 | Matches mod lines to trade stat ids, roll ranges, pseudo stats | item, data | as above |
| `sift-trade` | 1 | Sans-IO trade client: query model, request builder, response parsing, rate-limit state machine driven by headers and `Clock` | stats, item | `serde`, `serde_json`, `url` |
| `sift-pricing` | 1 | Economy data models (poe.ninja style), price estimation, currency conversion | item, data | `serde` |
| `sift-filter` | 1 | Lossless filter document (concrete syntax tree, comments, encoding, unknown directives), edit operations, diff | game | `thiserror`, encoding crate (R7) |
| `sift-regex` | 1 | Stash and map search regex generation | data | none heavy |
| `sift-clientlog` | 1 | `Client.txt` line grammar and tail state machine (zones, level-ups, whispers) | game | none heavy |
| `sift-net` | 2 | `HttpTransport` trait, a reqwest implementation, user agent, retry, response cache hooks, recorded-fixture transport for tests | game | `reqwest`, `tokio`, `url` |
| `sift-store` | 2 | Settings files (TOML, migrations, atomic writes), `state.db` and `cache.db` (rusqlite actors, migrations), app directories | game | `rusqlite`, `rusqlite_migration`, `toml`, `directories`, `tempfile`, `tokio` |
| `sift-diag` | 2 | Tracing subscriber assembly, rolling file logs, ring-buffer layer, crash report files, optional minidump monitor | none | `tracing*`, `crash-handler`, `minidumper` (feature) |
| `sift-ipc` | 2 | Local socket protocol: single instance, `sift ctl`, event stream for external tools; versioned serde types | game | `interprocess`, `serde`, `serde_json`, `tokio` |
| `sift-core` | 3 | App state, `Command` and `CoreEvent`, services (actors), settings model, profiles, policies (clipboard, focus gate, debouncing), extension registries | layers 0 to 2 | `tokio`, `tokio-util`, `tracing`, `arc-swap` |
| `sift-theme` | 4 | Design tokens (palette per game, typography scale, spacing, motion curves), toolkit-free value types, loadable theme files | none | `serde` |
| `sift-widgets` | 4 | Custom iced widgets: textured panels, ornamental borders, item header, mod line, tooltips; a gallery example | theme | `iced` |
| `sift-ui` | 4 | Screens and views (price check, filter editor, settings, diagnostics), `AppMessage`, view models projected from core snapshots | core, widgets, theme, platform-api | `iced` |
| `sift-platform` | 5 | Facade: runtime backend selection (a pure function of environment facts), `FocusArbiter`, coordinate conversion, the `regular-window` and `replay` backends, re-export of the chosen OS backend | platform-api, OS crates by cfg | `arboard` (regular-window clipboard) |
| `sift-platform-windows` | 5 | Win32 window tracking, `RegisterHotKey`/hooks, clipboard sequence, `SendInput`, capture, window styling from a raw handle | platform-api | `windows` or `windows-sys` |
| `sift-platform-x11` | 5 | x11rb tracking, `XGrabKey`, XTest injection, selections, Wine pointer-grab handling | platform-api | `x11rb` |
| `sift-platform-wayland` | 5 | Compositor adapters (Hyprland, Sway, niri, KWin), foreign-toplevel tracking, portal or evdev hotkeys, virtual keyboard | platform-api | `wayland-client`, `smithay-client-toolkit`, `zbus` (R3) |
| `sift-platform-macos` | 5 | Deferred. `CGWindowList` tracking, accessibility, `NSPanel` styling | platform-api | `objc2`, `objc2-app-kit` |
| `sift-shell` | 6 | Window hosts, each an iced daemon that idles with zero windows: winit overlay host (Windows, X11; later R2's `iced_winit` fork), iced_layershell host (Wayland), regular-window host. Interprets `OverlayCommand`, including `Mount` and `Unmount`, and hands raw window handles to platform styling functions | ui, core, platform | `iced`, `iced_layershell` (cfg linux), `raw-window-handle` |
| `sift-plugin-host` | 6 | Phase 2. Wasmtime component host, WIT bindings, capability enforcement, declarative UI translation | core, platform-api | `wasmtime` |
| `sift-app` | 6 | Binary `sift`: CLI (clap), telemetry init, crash-monitor mode, single instance, runtime creation, backend choice, run shell | all composition inputs | `clap`, `color-eyre`, `tokio` |
| `sift-testkit` | dev | Fakes (`FakeClock`, `FakePlatform`, recorded `HttpTransport`), fixture loading, snapshot helpers | any (dev-dependency only) | `insta` |
| `xtask` | dev | `layers`, data codegen, fixture refresh, schema export, release helpers | none at runtime | `cargo_metadata`, `clap` |

Notes:

- **Sans-IO domain crates** (Inference). Keeping `sift-trade` free of reqwest and Tokio makes rate limiting and 429 backoff deterministic to test with `FakeClock` and recorded responses, which the plan requires for thread 11 (PLAN.md:28). The cost is a thin executor in `sift-core` that drives the state machine. This is the same pattern Scalpel's "host owns fetching" rule implies (PLUGINS.md "Reading economy prices").
- **The design system splits into `sift-theme` and `sift-widgets` so tokens stay toolkit-free.** Static mocks, docs and plugins can then reuse the tokens, and an iced upgrade touches only `sift-widgets`. The widgets crate does not depend on `sift-core`, so a gallery example can exercise it alone on macOS.
- **`sift-shell` is separate from `sift-app`** because threads 3 to 5 change hosts heavily while `sift-app` (CLI, runtime, telemetry) stays stable.

### 2.2 Dependency direction rules and enforcement

#### Rules

1. Domain crates (layer 1) never depend on UI, platform, Tokio, network or storage crates. They may use `std`, serde and small pure crates.
2. `sift-ui`, `sift-widgets` and `sift-theme` never depend on OS crates (`windows*`, `x11rb`, `wayland-*`, `objc2*`), `iced_layershell`, `sift-platform` or any `sift-platform-*` adapter. `sift-ui` may depend on `sift-platform-api` for data types only.
3. Native handles (`HWND`, XIDs, `wl_surface`, `RawWindowHandle`) appear only in `sift-shell` and `sift-platform*`. `sift-platform-api` uses opaque `GameWindowId(u64)` and `OutputId(u64)`.
4. Only `sift-app` depends on `color-eyre`, `clap`, `sift-diag` internals and `sift-plugin-host`.
5. Only `sift-shell` and `sift-app` depend on `iced_layershell`.
6. No crate depends on a crate in the same or a higher layer. Cargo already rejects cycles: I verified it prints `cyclic package dependency` and exits 101.

#### Enforcement options evaluated

| Tool | Catches | Verified | Verdict |
| --- | --- | --- | --- |
| cargo-deny `bans.deny` with `wrappers` | A banned crate used directly by any crate not listed as a wrapper. Works for workspace path crates as well as registry crates | Yes. On cargo-deny 0.22.1 locally, `{ crate = "iced", wrappers = ["sift-ui", "sift-app"] }` passed on the clean graph; adding `iced` to `sift-core` produced `error[banned]` and `warning[unmatched-wrapper]` naming `sift-core`. The same held for `{ crate = "sift-platform", wrappers = ["sift-app"] }` when `sift-ui` depended on it | **Use** for external crates: one entry per heavy or OS crate, each with `reason`. Already the standard tool for license and advisory checks (R10) |
| `cargo xtask layers` over `cargo metadata` | Any internal edge that violates layer rank; forbidden externals per layer; unassigned crates (new crates must be classified) | Yes. A 60-line xtask using `cargo_metadata` 0.23.1 reported `sift-core (layer 0) must not depend on tokio` and `sift-ui (layer 1) -> sift-platform (layer 1)`. `cargo metadata` takes 0.13 s | **Use** for internal layering. Clearer messages than deny entries for every internal crate. Runs in `just check` and CI |
| `[workspace.lints.cargo] unused_dependencies` | Dependencies declared but unused | Yes. Cargo 1.100.0 warns by default (`cargo::unused_dependencies is set to warn by default`) and honors `"deny"` at workspace level | **Use** at `deny`. Removes the need for cargo-machete or cargo-udeps |
| cargo-modules 0.28.0 | Module structure inside a crate; orphan modules | No (not installed) | Optional diagnostic only. Not a gate |
| cargo_pup 0.1.9 | Rustc-integrated architectural lints | No. 2,770 recent downloads (crates.io) | Reject for now: young, low adoption, and the description says it integrates with rustc (likely nightly coupling, Unverified) |
| `pub(crate)` discipline plus `unreachable_pub` lint | Accidental public surface inside crates | Standard rustc lint | **Use** `unreachable_pub = "warn"` in workspace lints, so crate splits later are mechanical |

Recommended `deny.toml` excerpt (Inference, modeled on the verified experiment):

```toml
[bans]
deny = [
  { crate = "iced", wrappers = ["sift-widgets", "sift-ui", "sift-shell", "sift-app"], reason = "UI toolkit stays out of domain, core and platform crates" },
  { crate = "iced_layershell", wrappers = ["sift-shell"], reason = "layer-shell host lives in sift-shell" },
  { crate = "windows", wrappers = ["sift-platform-windows"], reason = "Win32 calls live in the Windows adapter" },
  { crate = "x11rb", wrappers = ["sift-platform-x11"], reason = "X11 calls live in the X11 adapter" },
  { crate = "wayland-client", wrappers = ["sift-platform-wayland"], reason = "Wayland protocols live in the Wayland adapter" },
  { crate = "rusqlite", wrappers = ["sift-store"], reason = "storage goes through sift-store actors" },
  { crate = "reqwest", wrappers = ["sift-net"], reason = "HTTP goes through the shared rate-limited transport" },
  { crate = "wasmtime", wrappers = ["sift-plugin-host"], reason = "plugin runtime is optional and isolated" },
]
```

Caveat (Verified from the docs): `wrappers` cannot be combined with `deny-multiple-versions` on the same entry. iced and iced_layershell already depend on wgpu, winit and others, so these entries only constrain direct edges, which is the intent.

Second caveat, from R10 (`10-testing-ci-packaging.md` section 2.11): `[graph] targets` must list `x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc` and `aarch64-apple-darwin`. My toy experiment ran on the macOS host graph only. Without the target list, the `windows`, `x11rb` and `wayland-client` bans above would never see the target-gated edges on a macOS run, so they would pass vacuously (Inference, consistent with R10). Add the GPL Wayland IPC crates R3 found (`hyprland`, `niri-ipc`) as plain `deny` entries with `reason = "GPL-3.0-or-later"`.

### 2.3 Cross-cutting design

#### Feature flags and cfg gating

- **The justfile runs Clippy, tests and builds with `--all-features`** (justfile:31, 36, 51). Every cargo feature must therefore compile on every host, including macOS.
  - Conclusion (Inference): select OS code with `cfg(target_os = ...)` and target-specific dependency tables, never with features like `wayland` or `windows`.
- **Build each OS crate as an empty library elsewhere.** Put `#![cfg(target_os = "linux")]` (or the matching OS) at the top of each `sift-platform-*` crate and list its OS dependencies under `[target.'cfg(target_os = "linux")'.dependencies]`.
  - `cargo clippy --workspace` then works on all hosts.
  - The facade re-exports the OS crate under the same cfg.
  - Verified the analogous mechanism: `iced_layershell` declared under `[target.'cfg(target_os = "linux")'.dependencies]` was not compiled on macOS, and `cargo tree --target x86_64-unknown-linux-gnu` shows its graph (300 packages including `layershellev`, `winit-core 0.31.0-beta.5`).
- **Linux X11 and Wayland backends both compile on Linux, and Sift picks one at runtime.** Scalpel selects among `windows | macos | x11 | window | hyprland | layer-shell | kwin-layer-shell` at runtime from environment facts (`packages/platform/src/types.ts:4`, `select.ts`). Sift should do the same with a pure `select_backend(&EnvFacts) -> BackendChoice` that has table-driven tests. Packagers who want a smaller build get default-on features (`x11`, `wayland`) that are no-ops off Linux.
- **Features are reserved for optional cross-platform capabilities:** `plugins` (Wasmtime), `profiling` (tracing-tracy), `minidump` (crash-handler and minidumper), `updates`, `devtools` (iced debug, inspector). Default features stay small so dev builds stay fast.
- **iced feature set.** Use `default-features = false` with explicit features (`wgpu`, `tokio`, `advanced`, plus `image` and `svg` as R2/R9 decide). The probe compiled with `features = ["wgpu", "tokio", "advanced"]` (Verified). iced 0.14 exposes `wgpu`, `tiny-skia`, `tokio`, `smol`, `thread-pool`, `wayland` and others (Verified: crates.io feature list).

#### Error strategy

- **Libraries use `thiserror` 2.0.21 enums, one per crate**, plus a per-operation enum where callers branch on variants. Mark them `#[non_exhaustive]` only on interfaces meant to be stable (the IPC protocol and the plugin API). Inside the workspace, exhaustive matching is a feature: adding a variant should break callers.
- **No `anyhow` or `eyre` in library crates.** It erases the variants core policies need, for example `PlatformError::GameNotFocused` and the trade 429 handling.
- **The binary uses `color-eyre` 0.6.5** (last release 2025-05-30, MIT OR Apache-2.0, Verified) for `main`, CLI errors and its panic hook with span traces (`capture-spantrace` plus `tracing-error`). Alternative: `anyhow` plus a custom panic hook. color-eyre is already in `Cargo.toml` and gives span traces for free, so keep it.
- **User-facing errors are data.** `sift-core` maps errors to `Notice { severity, kind, detail, action }`, which `sift-ui` renders. Views never format raw error chains.
- **A GUI build with `windows_subsystem = "windows"` has no visible stderr.** Panics must therefore go to tracing and to a crash file as well as to color-eyre's report (see crash reporting).

#### Tracing

The subscriber is assembled in `sift-diag` (Verified versions: tracing 0.1.45, tracing-subscriber 0.3.24, tracing-appender 0.2.6):

1. `EnvFilter` wrapped in `reload::Layer`, so the diagnostics view can change log levels at runtime.
2. A `fmt` layer to stderr in dev builds.
3. A rolling file layer: `RollingFileAppender::builder().rotation(Rotation::DAILY).max_log_files(n).filename_suffix("log")` (Verified: `tracing-appender-0.2.6/src/rolling/builder.rs:84,180,235,298`), wrapped in `non_blocking`, with the `WorkerGuard` held in `main`.
4. A custom bounded ring-buffer layer (for example 4,096 events) exposing `DiagnosticsHandle::snapshot()`. It feeds an in-app diagnostics screen and crash reports. Per-target counters (dropped events, channel saturation) surface backpressure.
5. An optional `tracing-tracy` 0.12.0 layer behind `profiling`, for R8.

Privacy (Inference): `Client.txt` contains whispers and chat (Scalpel warns about this in PLUGINS.md "Reading the game log"). Item text and account names may also appear. Log at `debug` with redaction helpers, and never include raw log lines in crash reports by default.

#### Configuration

- **Format: TOML** (toml 1.2.3, spec 1.1, Verified). It is human-readable, supports comments and is the Rust ecosystem norm.
  - RON 0.12.3 maps Rust enums more naturally but is less familiar and has weaker editor tooling.
  - JSON is reserved for machine interchange (IPC, plugin storage, fixtures).
  - figment and config add layering Sift does not need. figment's last release was 2024-05 (Verified).
- **Files:**
  - `settings.toml` for global settings.
  - `profiles/<game>/<name>.toml` for per-game settings and layout, so panel positions are per game (PLAN.md thread 17).
  - Theme overrides in a separate file, later.
- **Schema versioning.** Each file carries `schema = N`. The loader parses to `toml::Table`, applies `migrate_vN_to_vN+1(&mut Table)` step functions, then deserializes into typed structs with `#[serde(default)]`. An unknown future version loads read-only and shows a notice instead of silently downgrading the file.
- **Atomic writes.** Write to a temp file in the same directory, fsync, then rename (`tempfile` 3.27 `persist`). Keep the previous file as `.bak`. Writes are debounced in the settings service.
- **Round-tripping comments.** serde `toml` drops comments on rewrite. If hand-editing becomes a supported workflow, switch the writer to `toml_edit` 0.25.22 to mutate the document in place. Until then the GUI is the primary editor (Inference).
- **Paths.** `directories` 6.0.0 `ProjectDirs` gives native locations: AppData on Windows, XDG on Linux, Application Support on macOS. `etcetera` 0.11.0 is the alternative when XDG layout on macOS is preferred. Choose `directories` for platform-native behavior.

#### Persistence

| Data | Store | Why |
| --- | --- | --- |
| Settings, profiles, layouts | TOML files | Small, human-inspectable, versioned |
| Filter files | The user's filter files in place, atomic write plus backup | The filter is the user's document. Never import it into a DB |
| Filter edit history and checkpoints | `state.db` (SQLite) | Scalpel models history, undo, versions and checkpoints (`ipc.ts` FILTERS: `GET_HISTORY`, `UNDO_EDIT`, `LIST_VERSIONS`, `CREATE_CHECKPOINT`, `RESTORE_VERSION`) |
| Price-check history, favorites | `state.db` | Queryable by time, game, league and item |
| Plugin key-value storage | `state.db`, one namespace per plugin, quota | Scalpel uses a JSON file per plugin capped at 5 MB (`storage.ts` `MAX_BYTES`) with corrupt-file fallback to empty. SQLite transactions remove that failure mode |
| Trade and economy response cache, league lists, data overlays | `cache.db` | Deletable at any time. TTL columns. Losing it costs only refetches |

Engine comparison (versions Verified on crates.io; transitive counts are `cargo tree -e normal` in the probe):

| Option | Notes | Verdict |
| --- | --- | --- |
| rusqlite 0.44.0 (`bundled`) | Sync, 18 packages, MSRV 1.89, bundled SQLite avoids system-library drift. `rusqlite_migration` 2.9.0 uses `user_version` | **Choose.** Each DB is owned by one blocking thread (an actor) taking commands over `mpsc` with `oneshot` replies. WAL mode. Developers and users can inspect files with standard tools |
| sqlx 0.9.1 | Async API over SQLite (internally a worker thread). Compile-time checked macros need `DATABASE_URL` or offline metadata. Heavier | Reject. Async buys nothing for an embedded single-user DB, and the macros complicate CI |
| redb 5.0.1 | Pure Rust ACID key-value store, 2 packages, MIT OR Apache-2.0, MSRV 1.90 | Viable for a blob cache only. No ad-hoc queries, and a major version per year implies format risk (Inference). Revisit if the C dependency becomes a packaging problem |
| fjall 3.1.13 | LSM key-value store, 54 packages, optimized for write-heavy loads | Reject. Wrong workload |

#### Async runtime, actors, cancellation, backpressure

- **iced's Tokio executor is `tokio::runtime::Runtime::new()`** (Verified: `iced_futures-0.14.0/src/backend/native/tokio.rs:4-9`). That gives a default multi-thread pool sized to core count, 18 workers on the dev machine.
- **`Executor::new()` takes no arguments** (Verified: `iced_futures-0.14.0/src/executor.rs:5-16`).
- **Both builders accept a custom executor.** `iced::application(...).executor::<E>()` and `iced_layershell`'s `.executor::<E>()` (Verified: `application.rs:427`, `build_pattern/application.rs:729`).
- **Recommendation (Inference, PoC 2): one runtime owned by `sift-app`.**
  - Build it with `tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("sift-rt")` before the UI starts. R8 independently recommends capping workers at 2 (`08-performance.md:283`).
  - Store its `Handle` in a `OnceLock`.
  - Give iced a `SiftExecutor` newtype whose `new()` clones that handle and whose `spawn` and `enter` delegate to it.
  - Core services exist before the first frame (IPC server, hotkeys, crash monitor) and shut down in a defined order. Idle threads stay few (R8).
  - Fallback: give core its own runtime and let iced create its default one. That is simpler but doubles thread pools and splits cancellation.
- **Services are Tokio tasks that own their state** (Inference): game tracker, clipboard and item pipeline, trade, pricing, settings, storage proxy, client log, IPC, update check.
  - Commands arrive over bounded `mpsc` channels, with `oneshot` channels for replies.
  - Aggregate state is published as `watch::Receiver<Arc<AppSnapshot>>` (latest wins, naturally coalescing for the UI).
  - Discrete events (`CoreEvent`) travel on a bounded `mpsc` to the UI.
  - Actor frameworks were rejected: kameo 0.22.2 and ractor 0.16.6 add supervision, but with about 10 services a `JoinSet` and restart-with-backoff in `sift-core` covers it without framework lock-in.
- **Cancellation.**
  - A `tokio_util::sync::CancellationToken` tree: root, then per service, then per request. A new price check cancels the previous in-flight one.
  - On the UI side, iced `Task::abortable()` returns a `Handle` with `abort_on_drop` (Verified: `iced_runtime-0.14.0/src/task.rs:231,330`).
- **Backpressure.**
  - Platform sinks use `try_send` and never block OS callback threads.
  - `Moved` events are coalesced to the latest value per window.
  - Log lines go through a bounded channel with a dropped counter.
  - Trade requests queue behind the rate limiter, and the queue depth shows in diagnostics.
- **Overlay lifecycle and the zero-window daemon** (R8 input, `08-performance.md:12,117`).
  - R8 measured on macOS that an `iced::daemon` with every window closed drops the compositor (`compositor = None`), releasing the `wgpu::Device`, surfaces and atlases: 9.86 MiB physical footprint and 0.005% CPU, against 131.8 MiB with one window open. Reopening took 14.5 ms p50 on Metal. Linux Vulkan and Windows DX12 are estimated at 50 to 250 ms and still need measuring.
  - Architectural consequence (Inference): window existence is **core state**, not a UI detail. `sift-core` runs a small lifecycle state machine: `Idle` (no game, zero windows), `Mounted` (game window attached, one overlay surface alive, visibility and input region toggled per hotkey), and `Draining` (game detached, grace timer of about 10 s so relogs and restarts do not churn the GPU device), then back to `Idle`. It emits `OverlayCommand::Mount(Placement)` and `OverlayCommand::Unmount`, and `sift-shell` maps them to `window::open` and `window::close` (winit hosts) or to `NewLayerShell` and `RemoveWindow` (iced_layershell; Verified actions at `iced_layershell-0.19.1/src/actions.rs:143,165`).
  - The daemon must keep running with zero windows. That is a second reason core services cannot live inside a window's lifetime: the IPC server, hotkeys, game tracker and log tail all run while no window exists, which the app-owned runtime already guarantees.
  - R8 also requires one overlay surface per game session and all panels inside it, since each iced window duplicates the image cache and worker thread. `PanelRegistry` (section 2.4) therefore places panels **within** the surface; it does not open windows. A settings or filter-editor window that the user focuses on purpose is the one allowed exception, and it also goes through `Mount`-style commands from the core.
  - Clipboard, injection and capture must not depend on a window existing, so the regular-window backend's `arboard` clipboard and the OS adapters keep their own connections. R3 notes that iced_layershell can share its Wayland connection; that is an optimization to take only if it survives zero-surface periods.
- **Core-to-UI bridge.** `Subscription::run_with(data, fn(&D) -> Stream)` identifies subscriptions by `Hash` of data plus the function pointer, and the builder is a plain `fn` (Verified: `iced_futures-0.14.0/src/subscription.rs:182-206`). Use `CoreLink { id: u64, rx: Arc<Mutex<Option<Receiver<CoreEvent>>>> }` with `Hash` implemented on `id` only. The builder takes the receiver once and turns it into a stream.

#### Single instance and IPC

- **interprocess 2.4.11** (0BSD OR Apache-2.0, `tokio` feature, 16 packages, Verified) provides local sockets: named pipes on Windows, Unix domain sockets elsewhere. Halloy uses `interprocess` in its `ipc` crate for single-instance forwarding (Verified: Halloy `ipc/Cargo.toml`). Alternative: `single-instance` 0.3.3, last release 2021 (Verified), only a lock.
- **Startup.** Try to connect. If connected, forward the CLI command and exit. If not, bind and become primary. Remove stale socket files on Unix after a failed connect.
- **Protocol `sift-ipc` v1:** newline-delimited JSON frames `{ "v": 1, "id": ..., "cmd": ... }`. The commands:
  - `price-check`
  - `toggle-overlay`
  - `show <screen>`
  - `reload-filter`
  - `subscribe <topics>`, for item and zone events used by external tools in plugin phase 1
  - `diagnostics`
- **Wayland significance (Inference, coordinate with R3).** On compositors without usable global shortcuts, users bind keys in compositor config to `sift ctl price-check`. Scalpel's Wayland path needs the `input` group for `/dev/input` or the GlobalShortcuts portal (Scalpel `FORK.md` "Using it on Linux"). `HotkeySupport::ExternalBindOnly` makes this an explicit capability.

#### Crash reporting

1. **Panic hook.** Install color-eyre's hook, then chain a Sift hook that writes `crash/<timestamp>.toml` with the panic message, backtrace, app and backend versions, `Capabilities`, and the last N ring-buffer events, redacted. The next start shows a "previous session crashed" notice with the path. The release profile keeps `panic = "unwind"` so the hook and service restarts work.
2. **Native crashes** (GPU drivers, libwayland, Win32 callbacks): crash-handler 0.8.1 plus minidumper 0.11.0 (Embark, MIT OR Apache-2.0, Verified).
   - minidumper is a client/server IPC: the monitor is a separate process that writes the minidump (Verified: minidumper README).
   - Sift relaunches its own binary as `sift --crash-monitor <socket>`.
   - Cost: 58 transitive packages for minidumper plus 19 for crash-handler, so it goes behind the `minidump` feature.
   - Reserve the CLI mode in phase 0 and implement it before the first public build (thread 18).
   - Evidence that crash tooling can itself misbehave: Scalpel issue #614, Electron's `chrome_crashpad_handler` gets SIGBUS after every normal quit on AppImage.
3. **Upload.** None by default. A later opt-in path can send minidumps to a self-hosted or Sentry endpoint. Sentry's SDK (sentry 0.49.6) was rejected for now for weight and privacy.

#### Update hooks

- **Scalpel's installer manifest carries `brickedReleases` and `brickedMessage`, and a remote manifest also carries data mappings** (`ninjaLeagues`, `poe2NinjaCategories`) so data can change without a release (`src/shared/contracts/updates.ts:1-23`, `bricked-releases.json`). Lesson: separate a **remote manifest** (data overlays, kill-switch list, minimum supported version) from **binary updates**.
- **Architecture.** `sift-core` owns an `UpdateService` that fetches the manifest through `sift-net`, raises notices and exposes `Command::CheckForUpdates`. Binary replacement belongs to packaging (R10). Candidates:
  - velopack 1.2.161: MIT, installer plus delta updates, 136 packages.
  - self_update 1.4.0: MIT, binary swap from GitHub releases, 168 packages.
- Both sit behind the `updates` feature in `sift-app` only.

### 2.4 Extensibility and plugins

#### What Scalpel plugins do and how

All verified from the read-only Scalpel tree:

- **Delivery.** A plugin is a single bundled JS file plus `manifest.json`, loaded with a dynamic `import()` in the renderer (`src/renderer/src/plugins/use-activate-plugin.ts:44`).
- **No isolation.** The overlay window runs `sandbox: false, contextIsolation: true` (`src/main/overlay.ts:478-479`). Plugins share the renderer and get full `fetch`, DOM and timers (PLUGINS.md context object). The "can NOT" list (PLUGINS.md:18-22) is convention, not enforcement.
- **Context object API (PLUGINS.md:64-200):**
  - game, league, current item and zone getters, with subscriptions
  - raw `Client.txt` lines
  - one tab, one hotkey and one overlay window (`window` or click-through `annotation` mode)
  - `copyAndEvaluateItem`
  - namespaced storage
  - `_Config.ini` read and write with backup
  - filter read plus `moveBaseTypes` guarded by a `revision` token and routed through Scalpel's own move path with confirmation and undo
  - read-only prices (the host owns fetching)
  - media session (Windows only)
  - game capture gated on focus
  - cursor position, `fetch`, `openExternal`, `log`
- **Shared UI framework pitfalls.** Plugins must not bundle React (PLUGINS.md "What plugins should not do"). Icons must be rendered to strings because "plugins and the host run different React instances, so a plugin component rendered inside the host's tree crashes on `useContext`" (PLUGINS.md "Tab icons").
- **Distribution.** A curated registry (`registry.json`) pins `sha256` of `plugin.js`, which is verified on download. The manifest has `manifestVersion`, `scalpelMinVersion` as a semver range, and `poeVersions` gating (PLUGINS.md "The manifest", "Listing in the registry").
- **Versioning.** "The SDK is treated as a stable public API... changes to existing exports are semver-major events for Scalpel" (PLUGINS.md "Versioning policy"). "Scalpel relaunches the process on PoE version switch, so plugin state doesn't survive game switches" (same section; also `src/main/game-switch.ts`).
- **Issues in the wild:**
  - #697: a plugin failed to ingest the item text produced by Scalpel's own copy button, because that text is not in GGG's format.
  - #717: a plugin's pixel checks fail on 21:9 displays because each plugin does its own screen geometry.
  - #536: a market plugin showed both games' data.

#### Lessons for Sift (Inference)

1. Expose a **structured item model plus canonical text** produced by one serializer in `sift-item`. Plugins should not parse clipboard text (#697).
2. Provide **host services for shared hard problems**: game UI geometry anchors that are resolution and aspect aware (#717), a rate-limited trade client and cached prices. Plugins must never call the trade API directly. GGG rate limits apply per account and IP, so one misbehaving plugin would throttle Sift itself.
3. Plugins **request intents, and the host applies them** with confirmation, undo and optimistic concurrency. Copy Scalpel's `revision` idea in design, not code.
4. **Make game context explicit and switchable in process**, with a `game-changed` event. Scalpel's relaunch-on-switch is a limitation, not a model.
5. **Version the plugin API separately from the app** (for example WIT package `sift:plugin@0.1.0`). The host supports the current and previous minor worlds. Scalpel ties SDK changes to app majors.
6. **Have the host render plugin UI** from a declarative tree built from `sift-widgets` primitives. This avoids Scalpel's shared-framework pitfalls and keeps the native look Sift aims for.
7. **Keep the registry, hash pin, minimum host version and per-game gating.** Those parts of Scalpel's design are sound.

#### Plugin runtime options

| Option | Isolation | Authoring | Interface typing | Cost | Verdict |
| --- | --- | --- | --- | --- | --- |
| Wasmtime 52.0.0 components with WIT (`wit-bindgen` 0.64.1) | Strong: no ambient authority, capabilities only via imports; fuel or epoch interruption, memory limits | Rust, C, Go, JS (componentize), Python (componentize-py) | Strong, generated bindings both sides | 116 packages (`default-features = false`, `component-model`, `cranelift`, `runtime`; Verified); MSRV 1.98 (Verified) | **Phase 2 choice** |
| Extism 1.42.0 | Strong (Wasm) | Many PDKs | Own ABI and XTP Bindgen IDL; README does not mention the component model (Verified) | 296 packages; pins wasmtime 50.0.5 while wasmtime is at 52 (Verified in probe); BSD-3-Clause | Reject: lags Wasmtime, so LTS pinning is out of Sift's control; no WIT |
| mlua 0.12.3 with Luau (`vendored`) | Medium: Luau `sandbox(true)` (Verified: `mlua-0.12.3/src/state.rs:688`), but C code in-process | Easy, familiar to game modders | Dynamic | 24 packages plus a C build | Fallback if Wasm authoring proves too hard for the community |
| Rhai 1.27.0 | Medium: pure Rust interpreter, no FFI, operation limits | Easy for small expressions | Dynamic | 31 packages, MSRV 1.66 | Candidate for **user formulas** (custom price rules, filter predicates), not for full plugins |
| abi_stable 0.11.3 | None (native code) | Rust only | Strong | Last release 2023-10-12 (Verified) | Reject: unmaintained, unsandboxed |
| stabby 72.1.16 | None (native code) | Rust only | Strong | Active | Reject for third parties: native code has full process access |
| Out-of-process over `sift-ipc` | OS process boundary (no filesystem sandbox, but nothing inside Sift's process) | Any language | JSON schema | Nearly free, since the IPC already exists | **Phase 1 choice** for integrations without UI |

Wasmtime support policy (Verified, docs.wasmtime.dev stability-release):

- A new major version ships on the 20th of each month.
- "Each release that is a multiple of 12 is considered an LTS release and is supported for 24 months." Other releases get 2 months.
- Component model and `component-model-async` are Tier 1 proposals.
- Cranelift is Tier 1 on x86_64 Linux and Windows MSVC, and Tier 2 on `aarch64-apple-darwin` (missing continuous fuzzing).

Inference: wasmtime 48.0 (August 2026) is the current LTS, supported until about August 2028. Pin the LTS line in `sift-plugin-host`. WASI 0.3.2 is the current stable WASI according to component-model.bytecodealliance.org (Verified), with native async `future` and `stream`.

#### Phased plugin strategy

- **Phase 0, now through Gate 2:**
  - No third-party code.
  - `sift-core` defines internal extension registries: `ActionRegistry` (hotkey-bindable `ActionId`s), `PanelRegistry` (screens and overlay panels with placement rules), `ItemContextHook` (subscribers to parsed items).
  - Built-in features register through them, so the shape is exercised before it is frozen.
- **Phase 1, after Gate 2, cheap:** IPC topics `item.parsed`, `zone.changed`, `price.result` and `game.changed` with versioned JSON DTOs, plus commands `price-check` and `show`. This unlocks stream overlays, OBS tools and external scripts with no in-process risk.
- **Phase 2, when there is demand:** `sift-plugin-host` with WIT world `sift:plugin/host@0.1.0`.
  - Imports: `item-context`, `game-context`, `trade` (host-queued, rate-limited, per-plugin budget), `prices` (read-only cache), `storage` (namespaced key-value with quota), `actions` (register and receive), `http` (limited to domains declared in the manifest), `ui` (declarative panel trees and updates), `log`, `clock`.
  - Exports: `activate`, `on-event`, `on-action`.
  - CPU limited by epoch interruption, memory by `ResourceLimiter`.
  - Manifest: `id`, `version`, `api = "0.1"`, `games`, `permissions` (shown at install), `domains`, `sha256` in the registry.
- **Phase 3, optional:** Rhai or Luau for user formulas inside specific features.

#### What to stabilize early versus keep internal

Stabilize early, with version fields from day one:

- `sift-ipc` protocol v1.
- The item DTO JSON schema, used by IPC, fixtures and plugins.
- Settings and profile file schemas plus migrations.
- Fixture formats (recorded tracker events, recorded HTTP).

Keep internal and free to change:

- `sift-platform-api` traits (internal to the workspace).
- `sift-core` state, `Command` and `CoreEvent`.
- The `sift-widgets` API.
- Database schemas, behind migrations.
- All iced types.

### 2.5 Workspace hygiene

#### Root manifest

The root becomes a virtual manifest. The current crate moves to `crates/sift-app`.

```toml
[workspace]
resolver = "3"
members = ["crates/*", "xtask"]
default-members = ["crates/sift-app"]

[workspace.package]
version = "0.1.0"
edition = "2024"
rust-version = "1.100"
license = "MIT OR Apache-2.0"
repository = "https://github.com/kristoferssolo/sift"
authors = ["Kristofers Solo <dev@kristofers.xyz>"]
publish = false

[workspace.dependencies]
# internal
sift-game = { path = "crates/sift-game" }
sift-platform-api = { path = "crates/sift-platform-api" }
# ... one line per crate
# external, versions verified 2026-12-21
iced = { version = "0.14.0", default-features = false, features = ["wgpu", "tokio", "advanced"] }
iced_layershell = "0.19.1"
tokio = { version = "1.55", default-features = false }
tokio-util = "0.7.20"
serde = { version = "1.0.230", features = ["derive"] }
thiserror = "2.0.21"
tracing = "0.1.45"
tracing-subscriber = { version = "0.3.24", features = ["env-filter", "registry"] }
tracing-appender = "0.2.6"
color-eyre = "0.6.5"
clap = { version = "4.6", features = ["derive"] }
rusqlite = { version = "0.44.0", features = ["bundled"] }
rusqlite_migration = "2.9.0"
toml = "1.2.3"
directories = "6.0.0"
interprocess = { version = "2.4.11", features = ["tokio"] }
x11rb = "0.14.0"
windows = "0.101.0"

[workspace.lints.rust]
unsafe_code = "deny"
unreachable_pub = "warn"

[workspace.lints.clippy]
# carried over verbatim from the current Cargo.toml
pedantic = { level = "deny", priority = -1 }
nursery = { level = "deny", priority = -1 }
unwrap_used = "deny"
expect_used = "deny"
indexing_slicing = "deny"
arithmetic_side_effects = "deny"
unreachable = "deny"
unimplemented = "deny"
unchecked_time_subtraction = "deny"
todo = "deny"
string_slice = "deny"
panic_in_result_fn = "deny"
panic = "deny"
exit = "deny"
as_conversions = "deny"
# additions for FFI crates
undocumented_unsafe_blocks = "deny"
multiple_unsafe_ops_per_block = "deny"

[workspace.lints.cargo]
unused_dependencies = "deny"
```

Each member then declares `[lints] workspace = true` and `version.workspace = true`, and so on. Verified on the toy workspace with cargo 1.100.0:

- Inherited pedantic and nursery denies applied to the member crates.
- `[workspace.lints.cargo] unused_dependencies = "deny"` turned unused path dependencies into hard errors (`error: unused dependency sift-core`).

Details:

- **Unsafe code.** Platform adapters need `unsafe` for FFI. Cargo cannot merge per-crate lint overrides with `workspace = true` (Unverified for 1.100, true historically). So keep `unsafe_code = "deny"` workspace-wide and put `#![allow(unsafe_code, reason = "Win32 FFI")]` at the root of the OS crates, plus `// SAFETY:` comments enforced by `undocumented_unsafe_blocks`. Grepping for `allow(unsafe_code` lists every crate allowed to use unsafe.
- **Lint exceptions.** `struct_excessive_bools` (pedantic) fired on a `Capabilities` struct in my sketch. Prefer small enums or a flags type over `#[allow]`.
- **`clippy.toml`** stays at the root. Clippy looks for its config in the crate directory and parent directories (Unverified for this exact version; confirm in PoC 1).
- **`--all-features` and `--all-targets` in the justfile remain valid** because features are cross-platform by construction (section 2.3).

#### Pinning a broken transitive dependency (iced_layershell)

- **R10 found that `iced_layershell` 0.19.1 fails on a fresh resolve** (`10-testing-ci-packaging.md` risk R-1). Its `iced_exdevtools ^0.19.1` requires `winit-core ^0.31.0-beta.2`, and the newer betas (up to `0.31.0-beta.5`, published 2026-12-08, Verified on crates.io) break it. My toy workspace indeed resolved `winit-core v0.31.0-beta.5` for the Linux target (Verified in `cargo tree`, compile not attempted here).
- Upstream's successor is `iced_exwlshell` 0.21.4 (2026-11-06, Verified), still on `iced_core ^0.14` and the other iced 0.14 crates, so swapping does not force an iced upgrade.
- **Recommendation (Inference):**
  1. Until R3's layer-shell PoC has tested `iced_exwlshell`, pin through the manifest, not just `Cargo.lock`. `just update` runs `cargo update`, which would undo a lockfile-only pin. In `sift-shell-wayland`, add `winit-core = "=0.31.0-beta.2"` under the Linux target table with a comment linking the risk. Satisfy `unused_dependencies` with `use winit_core as _;` plus a comment, which is the same idiom the toy app used.
  2. Have R3's P1 PoC try `iced_exwlshell` 0.21.4 on a fresh resolve. If it passes, switch and drop the pin. The wrapper-message design in section 2.1 is the same for both crates, because both need the root message to convert into the layer-shell action type (Unverified for 0.21.4; check its `TryInto` bound).
  3. A weekly CI canary (R10) runs `cargo update` and `cargo check --target x86_64-unknown-linux-gnu` so the next beta break is caught before a developer hits it.

#### Toolchain

- **Keep `rust-toolchain.toml` pinned and bump to 1.100.1.** The pin is reproducible and matches mise for tools. Release coverage dates 1.100.1 to 2026-11-27 and says it fixes an iterator inference regression from 1.100.0 that broke objc2 and Apple GUI tooling (secondary sources, see Sources). Winit and wgpu use objc2 on macOS, Sift's current dev host. My iced probe built on 1.100.0, so this is precautionary.
- **Set `rust-version` to the pinned toolchain.** Sift is an application, so MSRV equals the pin. Dependencies currently need up to 1.98 (wasmtime) and 1.90 (redb, fjall); iced needs 1.88 (Verified).

#### Crate naming and publishing

- Use the `sift-` prefix for packages, `sift_` for libraries and `sift` for the binary.
- Set `publish = false` everywhere.
- On crates.io, `sift` and `sift-core` are already taken by others, while `sift-ui` and `sift-app` are free (Verified: crates.io HTTP 200 and 404). If a plugin SDK is ever published, it needs a distinct name such as `sift-poe-plugin`.

#### cargo-hakari

- **Not now.** It exists to stop feature-unification rebuilds when developers build crate subsets (`-p`) instead of the whole workspace.
- Sift builds through `just` recipes over the whole workspace, resolver 3 is in use, and cargo-hakari has 134,997 recent downloads (Verified), which means it is niche. A generated `workspace-hack` crate adds churn on every dependency change.
- **Revisit** if CI or `bacon` show dependency rebuilds when switching between `-p sift-widgets` (gallery) and full builds.

#### Compile-time budget

Measured on the toy workspace (Verified, M5 Pro, 18 cores, registry already warm):

- Cold debug build of an iced 0.14 hello app with Tokio: **26 s**.
- Incremental rebuild after editing a UI crate or the app crate: **about 1 s**.

The iced macOS graph has 183 packages. The Linux graph with iced_layershell has 300 packages and 18 duplicate versions, for example `read-fonts 0.35/0.47` and `calloop 0.13/0.14`.

| Lever | Recommendation |
| --- | --- |
| Linker | Linux x86_64 uses rust-lld by default since Rust 1.90 (Verified, Rust blog). mold is optional and probably unnecessary. macOS: Apple's default linker. Windows: MSVC `link.exe`, with rust-lld as a later experiment |
| sccache | Available locally (mise sccache 0.20.1), but it disables incremental compilation for the crates it caches. Use it in CI only, or rely on CI cargo caching (R10) |
| Dev profile | `debug = "line-tables-only"` for faster links. `[profile.dev.package."*"] opt-level = 2` so wgpu, image and font shaping run at usable speed in dev while workspace crates stay at `opt-level = 0`. Measure in R8 |
| Heavy dependency isolation | wasmtime behind `plugins`, minidumper behind `minidump`, updater behind `updates`. rusqlite's bundled `sqlite3.c` compiles once. Keep heavy crates in leaf crates so domain edits do not rebuild them |
| Graph shape | Domain crates sit low, so an edit to `sift-item` rebuilds everything above it. Acceptable, since the measured incremental cost is about 1 s per crate. Keep `sift-widgets` independent of `sift-core` so design work rebuilds little |
| Duplicates | Track with cargo-deny `multiple-versions = "warn"`. Most duplicates come from iced_layershell and iced's own graph, so treat them as upstream issues |

#### xtask versus just versus mise

- **mise** pins tool versions: just, nextest, cargo-deny, git-cliff, bacon.
- **just** is the human entry point for short commands: `check`, `test`, `run`, `fmt`, `setup`. Recipes stay one-liners that call cargo or `cargo xtask`.
- **xtask** (`[alias] xtask = "run -p xtask --"` in `.cargo/config.toml`) holds anything needing logic, cross-platform behavior or `cargo metadata`:
  - `layers`
  - `codegen data` (game data tables, R7)
  - `fixtures record` and `fixtures verify` (thread 2 and 11 fixtures)
  - `schema export` (IPC and item DTO JSON Schema via `schemars` 1.2.3)
  - later, `dist` (R10)
- **Rationale.** Bash recipes do not run natively on Windows CI or a Windows dev box. xtask does.

### 2.6 Public API shapes

Design principles:

- Adapters are **synchronous and push events into a sink**. OS APIs are callback- or thread-affine: a Win32 hook needs a message-loop thread, and an X11 connection reader is its own thread. `async fn` in traits is not dyn-compatible.
- The core wraps each adapter in a service task.
- **Policy lives in the core**: clipboard retry and timeout, sequence-number staleness checks, focus gating, debouncing. Adapters stay thin and per-OS code stays small.
- **Missing data is explicit**: `Placement::Unknown`, `OutputOnly`, `Option<Scale>`. This matches thread 2's acceptance criterion "Represent missing bounds and unknown output explicitly" (PLAN.md:19).
- **`Capabilities` replaces backend sniffing.** This is the same idea as Scalpel's `Traits { compositorFocus, windowLocal }` (`types.ts:25-33`) and per-backend service overrides (`types.ts:260-276`).
- **The window host is not a platform trait.** The core emits `OverlayCommand` data and `sift-shell` interprets it, so views never hold a window.

The sketch below compiles as `sift-platform-api` under the workspace lints (Verified: `cargo clippy -p sift-platform-api -- -D warnings` clean on 1.100.0). Doc comments are trimmed here.

```rust
pub enum Game { Poe1, Poe2 }
pub struct GameWindowId(pub u64);          // opaque, never HWND/XID/wl_surface
pub struct OutputId(pub u64);
pub struct LogicalRect { pub x: f64, pub y: f64, pub width: f64, pub height: f64 }
pub struct Scale(pub NonZeroU32);          // 1/120ths, like wp_fractional_scale_v1

pub enum Placement {
    Exact { bounds: LogicalRect, output: Option<OutputId>, scale: Option<Scale> },
    OutputOnly { output: OutputId, output_bounds: LogicalRect, scale: Option<Scale> },
    Unknown,
}

pub enum GameWindowEvent {
    Attached { id: GameWindowId, game: Game, placement: Placement, fullscreen: Option<bool> },
    Moved { id: GameWindowId, placement: Placement },
    Focus { id: GameWindowId, active: bool },   // debounced, overlay focus counts as game
    Fullscreen { id: GameWindowId, fullscreen: bool },
    Detached { id: GameWindowId },
}

pub enum HotkeySupport { Native, Portal, Evdev, ExternalBindOnly }

pub struct Capabilities {
    pub backend: &'static str,             // "windows", "x11", "layer-shell", "regular-window"
    pub click_through: bool,
    pub tracks_game: bool,
    pub clipboard_unfocused: bool,
    pub input_injection: bool,
    pub hotkeys: HotkeySupport,
}

#[derive(thiserror::Error, Debug)]
pub enum PlatformError {
    Unsupported { service: &'static str, backend: &'static str },
    GameNotFocused,
    PermissionDenied { hint: String },
    Timeout(Duration),
    Backend(String),
}

pub trait EventSink<E>: Send + Sync {
    fn emit(&self, event: E) -> bool;       // never blocks; false when receiver gone
}

pub trait GameWindowTracker: Send {
    fn start(&mut self, query: GameQuery, sink: Box<dyn EventSink<GameWindowEvent>>) -> Result<(), PlatformError>;
    fn focus_game(&self) -> Result<(), PlatformError>;
    fn stop(&mut self);
}
pub struct GameQuery { pub titles: Vec<(String, Game)>, pub class_hints: Vec<String> }

pub struct ClipboardText { pub text: String, pub sequence: Option<u64> }
pub trait Clipboard: Send + Sync {
    fn read_text(&self) -> Result<Option<ClipboardText>, PlatformError>;
    fn sequence(&self) -> Option<u64>;
    fn write_text(&self, text: &str) -> Result<(), PlatformError>;
}

pub enum Injection { CopyItem, CopyItemAdvanced, Chat { text: String, submit: bool } }
pub trait InputInjector: Send + Sync {
    fn inject(&self, injection: &Injection) -> Result<(), PlatformError>; // refuses unless game focused
}

pub struct ActionId(pub String);
pub struct HotkeyBinding { pub action: ActionId, pub accelerator: String, pub game_scoped: bool }
pub enum HotkeyEvent { Triggered(ActionId) }
pub trait HotkeyService: Send {
    fn set_bindings(&mut self, bindings: &[HotkeyBinding], sink: Box<dyn EventSink<HotkeyEvent>>) -> Result<(), PlatformError>;
}

pub enum CaptureFailure { NotFocused, NoBounds, NoSource, EmptyFrame }
pub struct Frame { pub bgra: Vec<u8>, pub width: u32, pub height: u32 }
pub trait ScreenCapture: Send + Sync {
    fn capture(&self, region: Option<LogicalRect>) -> Result<Frame, CaptureFailure>;
}

pub struct InputRegion(pub Vec<LogicalRect>);  // empty = fully click-through
pub enum OverlayCommand {
    Mount(Placement),     // create the surface (and GPU device) when a game window attaches
    Unmount,              // destroy all surfaces: daemon idles with zero windows (R8)
    Follow(Placement),
    SetInputRegion(InputRegion),
    RequestKeyboard,      // explicit user interaction only
    ReleaseKeyboard,
    SetVisible(bool),
}

pub struct PlatformServices {
    pub capabilities: Capabilities,
    pub tracker: Box<dyn GameWindowTracker>,
    pub clipboard: Box<dyn Clipboard>,
    pub injector: Option<Box<dyn InputInjector>>,
    pub hotkeys: Option<Box<dyn HotkeyService>>,
    pub capture: Option<Box<dyn ScreenCapture>>,
}
```

Notes on each shape:

- **`Injection` is a closed set, not arbitrary keystrokes.** That limits what any caller, plugin hosts included, can make Sift type, and lets each backend implement exactly what it needs. Wayland via `wtype` cannot hold keys (Scalpel `types.ts` `InputHook.holdsKeys`).
- **`CaptureFailure` is typed** because Scalpel found that untyped `null` results hid an intermittent failure until "a developer panel" found it (`types.ts` comment on `CaptureFailure`).
- **Port `FocusArbiter` into `sift-platform` with MIT attribution.** In electron-overlay-window (MIT, `src/wayland/tracker.ts:54-110`) it is a pure state machine: game focus OR overlay-surface focus means active, and deactivation is debounced by `BLUR_GRACE_MS = 100`. It becomes a sync struct driven by `Clock`, testable on macOS.
- **Port `x11BoundsToLogical` the same way** (`tracker.ts:22-45`). It identifies which output a fullscreen XWayland window covers in logical or physical space, and is equally pure.
- **Coordinate conversion lives in `sift-platform`**, one place that is also usable by a future macOS backend (PLAN.md:51).

Platform-to-core and core-to-UI event types, in `sift-core` (Inference):

```rust
pub enum PlatformEvent {                 // fan-in to the core
    GameWindow(GameWindowEvent),
    Hotkey(HotkeyEvent),
    Ipc(IpcRequest),                     // from sift-ipc, including `sift ctl`
    ClientLog(LogEvent),                 // from the log tail service
    CapabilitiesChanged(Capabilities),
}

pub enum Command {                       // from UI, hotkeys, IPC, plugins
    Trigger(ActionId),
    PriceCheck { source: ItemSource },   // Clipboard copy flow or provided text
    SetGame(Game),                       // in-process switch
    UpdateSettings(SettingsPatch),
    Overlay(OverlayIntent),              // open panel, dismiss, pin
    CancelRequest(RequestId),
    Shutdown,
}

pub enum CoreEvent {                     // core -> UI, bounded mpsc
    ItemParsed { request: RequestId, item: Arc<Item> },
    PriceUpdated { request: RequestId, result: PriceView },
    Notice(Notice),
    Overlay(OverlayCommand),             // consumed by sift-shell, not views
}

pub struct CoreHandle {                  // given to sift-ui and sift-shell
    pub commands: mpsc::Sender<Command>,
    pub snapshot: watch::Receiver<Arc<AppSnapshot>>, // game context, capabilities, settings, panels
}
```

**The regular-window backend in `sift-platform`:**

- `Capabilities { backend: "regular-window", click_through: false, tracks_game: false, clipboard_unfocused: true, input_injection: false, hotkeys: ExternalBindOnly }`.
- Clipboard via `arboard` 3.7.0.
- A `ReplayTracker` that plays recorded `GameWindowEvent` fixtures with timing, so overlay state logic (attach, detach, focus, DPI) runs on macOS.
- `sift-shell` hosts the UI in a normal decorated iced window.
- The same backend is the runtime fallback for GNOME and for macOS until a native macOS backend exists.

### 2.7 Build up front versus grow into

Create in thread 01 (workspace scaffold, PLAN.md:18). That is 10 crates, enough to establish every boundary that is expensive to retrofit:

| Crate | Why now |
| --- | --- |
| `sift-game` | Everything else needs `Game` |
| `sift-platform-api` | Thread 1 acceptance: "Define platform events... without leaking OS handles into views" |
| `sift-platform` | Facade, selection, `FocusArbiter`, regular-window and replay backends |
| `sift-core` | State, `Command`, `CoreEvent`, runtime bridge, extension registries |
| `sift-theme`, `sift-widgets` | Design-system boundary. The gallery runs on macOS |
| `sift-ui` | Views and messages |
| `sift-shell` | Regular-window host now; overlay hosts land in threads 3 to 5 |
| `sift-app` | Composition root (the current `src/main.rs` moves here) |
| `xtask` | `layers` check from day one |

Add with their threads:

| Thread | Adds |
| --- | --- |
| 2 | `sift-testkit` (fixtures) |
| 3 | `sift-platform-windows` |
| 4 | `sift-platform-x11` |
| 5 | `sift-platform-wayland` |
| 8 | Hotkey and clipboard policies in `sift-core` (no new crate) |
| 9 | `sift-data`, `sift-item` |
| 11 | `sift-stats`, `sift-trade`, `sift-net`, `sift-store` (cache.db) |
| 15 | `sift-filter` |
| 17 | Settings and layout persistence (state.db, profiles) in `sift-store` |
| 18 | `minidump` feature in `sift-diag`, `updates` feature |

`sift-diag` and `sift-ipc` start as modules in `sift-app` and become crates when the diagnostics view arrives or the IPC protocol gains its first external consumer.

Criteria for splitting a module into a crate (Inference). Split when any one holds:

1. A different set of heavy or OS dependencies would otherwise leak into consumers. This is the primary criterion.
2. A second consumer needs it without the rest of its current crate. Examples: a plugin host needing the item model without the parser, or the gallery needing widgets without core.
3. It is a public or stable interface (IPC protocol, plugin API, DTO schema) needing its own semver and changelog.
4. A parallel thread owns it, and merge conflicts in a shared crate are measurable.
5. Its compile time dominates incremental rebuilds of unrelated work. Measure with `cargo build --timings` before splitting.

Do **not** split for line count alone. A crate under about 500 lines with one consumer should stay a module, kept `pub(crate)` so a later split is mechanical. For example, keep `sift-item` as one crate with `model` and `parse` modules until criterion 2 applies.

### 2.8 Reconciled crate map (after reading the sibling reports)

The other tracks finished with their own crate names. Where a track owns the topic, I adopt its name; where tracks disagree, I give a recommendation. **This table supersedes the names in section 2.1.** The layering rules in section 2.2 apply unchanged, and the xtask layer table should use these names.

| Concept | Section 2.1 name | Other track's proposal | Recommendation |
| --- | --- | --- | --- |
| Game identity and item model | `sift-game`, model module in `sift-item` | R7: `sift-poe-model` (no I/O, no async, serde behind a feature; `07-poe-data-trade.md:508`) | **`sift-poe-model`**, layer 0. It holds `Game`, so `sift-platform-api` depends on it. Acceptable because it is pure |
| Clipboard item parser | parse module in `sift-item` | R7 and R8: `sift-parse` (R8 puts allocation-budget tests in `crates/sift-parse/tests`) | **`sift-parse`**, layer 1. Two tracks need it alone, which meets split criterion 2 |
| Game data | `sift-data` | R7: `sift-data` builder plus runtime loader (postcard and zstd bundles). R8: rkyv or postcard schemas in a dedicated crate with scoped lint allowances | **`sift-data`** = runtime schema plus loader only. The fetch-and-join builder becomes `cargo xtask data` (R7 P4 already calls it an xtask), so network crates stay out of the runtime graph |
| Trade client | `sift-trade` sans-IO plus `sift-net` | R7: `sift-trade` async (Tokio plus reqwest 0.13) behind a `TradeBackend` trait | **Accept R7's async `sift-trade` as a layer-2 service crate**, on two conditions: the rate limiter and query builder stay pure modules driven by `Clock` (for deterministic 429 tests), and HTTP goes through a shared `sift-net` client (user agent, proxy, TLS choice) also used by `sift-prices` and the update check. cargo-deny `reqwest` wrappers become `["sift-net"]`, and `sift-trade` uses `sift-net` types |
| Economy prices | `sift-pricing` | R7: `sift-prices` | **`sift-prices`** |
| Design tokens | `sift-theme` | R9: `sift-tokens`, generated from `tokens.toml`, no iced | **`sift-tokens`** |
| Design-system widgets | `sift-widgets` | R9: `sift-ui` (`SiftTheme`, primitives, components, patterns, gallery binary) | **`sift-ui`** = design system. It must not depend on `sift-core` (same rule as section 2.1's `sift-widgets`) |
| Screens and views | `sift-ui` (all views) | R9: one crate per feature, e.g. `sift-feature-price-check` with `State`, `Message`, `update`, `view`, `Action` | **`sift-feature-*` crates**, layer 4, depending on `sift-ui`, `sift-core` (view models, `Command`) and `sift-platform-api` (data types). Caveat: R9's feature `State` says "domain + UI state". Under this architecture domain state lives in `sift-core` and reaches features through `Ctx` and snapshots. Feature state holds UI-only state (selection, expanded rows, edit buffers), and `Action` maps to core `Command`s. Start with one feature crate (price check) and add more as features arrive |
| Root program (root `Message`, dispatch, `view` composition) | inside `sift-shell` | R9: root `enum Message { PriceCheck(..), Settings(..), Platform(PlatformEvent), Tick(..) }` | **`sift-program`**, a new layer-5 crate: host-agnostic iced program (boot, update, view, subscription) that every shell host runs. Layer-shell message wrapping stays in the Wayland host |
| Window hosts | `sift-shell` | R2: `sift-shell-winit` (a fork of `iced_winit`, about 4k lines, after gate D1) and `sift-shell-wayland` | **`sift-shell-winit`** (stock `iced::daemon` until R2's gate, then the fork; also hosts the regular window) and **`sift-shell-wayland`** (`iced_layershell::daemon`, Linux only). Both run the zero-window lifecycle (section 2.3) |
| Wayland adapter | `sift-platform-wayland` | R3: "a `linux::wayland` module" and explicitly "Crate placement is R6's decision" (`03-wayland-layer-shell.md:265`) | **Keep the `sift-platform-wayland` crate.** It needs system libwayland via pkg-config and cannot build on macOS (R3 summary item 1), so a crate boundary with `#![cfg]` keeps macOS `just check` green. Compositor IPC clients are Sift-owned modules, because `hyprland` 0.3.13 and `niri-ipc` 26.4.0 are GPL-3.0-or-later (R3 summary item 4). Add both to cargo-deny bans with that reason |
| X11 and Windows adapters | `sift-platform-x11`, `sift-platform-windows` | R4 and R5 use the same names | Unchanged |
| Test fixtures and fakes | `sift-testkit` | R10: `sift-fixtures` (clipboard fixtures with sidecar TOML), `sift-ui-test` (snapshot dev crate), `sift-fake-game` (binary imitating the game window; R5 calls it `sift-fakegame`) | **`sift-fixtures`** (data plus loaders plus fakes such as `FakeClock`, `FakePlatform`, cassette transport; dev-dependency only), **`sift-ui-test`**, and **`sift-fake-game`** under `tools/`. Drop `sift-testkit` |
| Performance harness | none | R8: `sift-perf-harness` (or an xtask) emitting startup and daemon-idle markers | **`sift-perf-harness`** under `tools/`, layer 6 (it drives the real shell). Its markers come from `sift-diag` tracing spans, so they are no extra dependency for the app |

Reconciled graph (composition and dev crates omitted where unchanged):

```mermaid
graph TD
  model[sift-poe-model] 
  papi[sift-platform-api] --> model
  data[sift-data] --> model
  parse[sift-parse] --> data
  stats[sift-stats] --> parse
  filter[sift-filter] --> model
  regex[sift-regex] --> data
  clog[sift-clientlog] --> model
  net[sift-net] --> model
  trade[sift-trade] --> stats & net
  prices[sift-prices] --> parse & net
  store[sift-store] --> model
  core[sift-core] --> papi & parse & stats & trade & prices & filter & regex & clog & store
  tokens[sift-tokens]
  ui[sift-ui design system] --> tokens
  feat[sift-feature-*] --> ui & core & papi
  prog[sift-program] --> feat & core
  plat[sift-platform] --> papi
  shw[sift-shell-winit] --> prog & plat
  shy[sift-shell-wayland, linux] --> prog & plat
  app[sift-app] --> shw & shy & core & plat
```

Thread 01 then creates: `sift-poe-model`, `sift-platform-api`, `sift-platform`, `sift-core`, `sift-tokens`, `sift-ui`, `sift-program`, `sift-shell-winit`, `sift-app`, `xtask`. `sift-feature-price-check` arrives with thread 12. The other rows follow the timeline in section 2.7 under their reconciled names.

## 3. Recommendations, alternatives and tradeoffs

| Decision | Recommended | Alternatives considered | Tradeoff |
| --- | --- | --- | --- |
| Workspace shape | Layered virtual workspace, about 10 crates at start, about 25 at maturity | Single crate with modules; few coarse crates (`core`, `ui`, `platform`, Halloy style) | More manifests and an xtask to maintain. Gains: mechanically enforced boundaries, parallel thread ownership, faster incremental builds for domain work. A single crate cannot keep `windows` out of view code at compile time |
| Platform crates | One crate per OS behind a facade | One `sift-platform` with cfg modules | Three more manifests. Gains: cargo-deny wrappers per OS, separate owners for threads 3 to 5, and each OS crate builds empty elsewhere |
| Adapter API | Sync traits plus `EventSink`, policy in core | `async-trait` or boxed futures; adapters owning policy | Core holds more logic, but it is testable once on macOS instead of three times per OS |
| Enforcement | cargo-deny wrappers (external) plus xtask layers (internal) plus cargo `unused_dependencies` | cargo_pup; cargo-modules; review only | Two small config surfaces. Both verified to catch violations |
| Errors | thiserror per crate, color-eyre in the binary | anyhow everywhere; miette 7.6.0 for rich diagnostics (useful for filter parse errors with line numbers, possibly inside `sift-filter` only) | Some boilerplate per crate. In exchange, variants stay matchable for policies |
| Logging | tracing registry, reloadable filter, rolling file, ring buffer, optional tracy | log plus env_logger; tracing-journald on Linux | tracing is already the ecosystem default, and iced_layershell itself uses `tracing` (Verified dependency) |
| Settings format | TOML with schema version and table migrations | RON; JSON; figment layering | Comments lost on rewrite until `toml_edit` is adopted |
| Persistence | rusqlite (bundled), two DB files, actor thread each | sqlx; redb; fjall; JSON files | C build of SQLite. Gains: queryability, inspectability and transactional plugin storage |
| Runtime | One app-owned Tokio runtime plus a custom iced executor; Tokio tasks as services | Separate core and iced runtimes; kameo or ractor actors; smol | Custom executor glue to verify (PoC 2). Fewer threads, one cancellation tree |
| IPC | interprocess local sockets, versioned `sift ctl` protocol | `single-instance` crate; D-Bus on Linux only | Small protocol to maintain. Gains: Wayland hotkey fallback, plugin phase 1 and single instance in one mechanism |
| Crash reporting | Panic hook plus crash file now; minidumps by feature before public builds | Sentry SDK; nothing | A second process mode to maintain. Native crashes in GPU and Wayland stacks are otherwise invisible |
| Plugins | Phase 0 registries, phase 1 IPC, phase 2 Wasmtime components with declarative UI | Extism; mlua; Rhai; abi_stable; JS engine | Wasm authoring is harder than Lua or JS, and declarative UI limits plugin freedom. In return: isolation, typed interfaces, a native look, and a 24-month LTS runtime |
| hakari | Skip | Adopt now | Possible feature-unification rebuilds; revisit on evidence |
| Toolchain | Pinned 1.100.1, `rust-version = "1.100"` | Track stable | Manual bumps. Gains: reproducible builds that match the strict lints |

## 4. Risks and unknowns

| Risk | Likelihood | Impact | How to retire |
| --- | --- | --- | --- |
| iced 0.15 (master is `0.15.0-dev` on wgpu 30, Rust 1.93; Verified via GitHub `Cargo.toml`) ships and iced_layershell lags, splitting iced versions across hosts | Medium | High: two iced versions cannot share widget types | Pin iced 0.14 and iced_layershell 0.19.1 together in `workspace.dependencies`. Isolate iced in `sift-widgets`, `sift-ui` and `sift-shell`. Watch the iced_layershell release that tracks 0.15 before upgrading. R2 owns the details |
| Custom iced `Executor` on a shared runtime misbehaves (for example `block_on` called from inside the runtime) | Medium | Medium | PoC 2. The fallback of two runtimes costs only threads |
| `Subscription::run_with` bridge with `Arc<Mutex<Option<Receiver>>>` drops events on subscription restart | Low | Medium | PoC 2: assert the subscription identity stays stable across `update` calls. Fallback: a `Task::stream` started at boot |
| Wrapping the layer-shell message type without the `to_layer_message` macro proves impractical | Low | Medium: layer-shell types leak into `sift-ui` | PoC 3 on Linux (R3) |
| Per-OS crates behave differently under `cargo clippy --workspace --all-features` on macOS (target-gated deps plus `#![cfg]` crate) | Low | Low | PoC 1 adds empty OS crates with real OS dependencies and runs `just check` on macOS |
| `clippy.toml` discovery from member crates | Low | Low | PoC 1: an `unwrap` in a member's test must be allowed |
| Wasmtime compile time and binary size are too high even behind a feature | Medium | Low until phase 2 | Measure `cargo build --timings` with `plugins` on in phase 2. Consider Winch or the Pulley interpreter (Tier 2) |
| minidumper monitor process conflicts with sandboxed packaging (Flatpak) | Medium | Medium | R10 packaging PoC on ghost; the feature is off by default |
| Duplicate dependency versions from iced_layershell (18 duplicates on Linux) increase build time and size | High | Low | Track with cargo-deny warnings. Report upstream. Not worth patching locally |
| `iced_layershell` 0.19.1 breaks on fresh resolve because of `winit-core` betas (R10 R-1) | Certain today | High on Linux | Manifest `=` pin in `sift-shell-wayland` (section 2.5), R3 PoC of `iced_exwlshell` 0.21.4, weekly canary |
| The zero-window daemon lifecycle behaves differently on iced_layershell (first surface created lazily via `NewLayerShell`, last removed via `RemoveWindow`) than R8 measured on `iced::daemon` | Medium | Medium: no GPU release at idle on Wayland, or crashes on output unplug while unmounted | PoC 2 on macOS, then R3's P1 on ghost with an explicit unmount-remount cycle and an idle footprint measurement |
| Device re-creation on `Mount` is much slower on Linux Vulkan and Windows DX12 than the 14.5 ms R8 measured on Metal | High (R8 rates it High) | Medium | Mount as soon as the game process appears, before the window is usable. R8's harness measures it on ghost and Windows |
| A cargo-deny run on macOS passes vacuously for target-gated bans | High unless configured | Medium | `[graph] targets` with all three triples (R10) |
| Layer rules become too strict and slow down feature threads | Medium | Low | The layer table lives in xtask and changes by review. Document the reasoning in an ADR |
| Lint merging across workspace and crate (`unsafe_code` per crate) | Low | Low | Use crate-root `#![allow(unsafe_code, reason = ...)]` |
| A secondary source for the 1.100.1 objc2 regression is inaccurate | Low | Low | Read the official Rust release notes before bumping |

## 5. Proof-of-concept candidates

1. **PoC 1: Workspace skeleton and gates** (macOS now, then Linux, then Windows CI)
   - Scope:
     - Virtual manifest; `sift-game`, `sift-platform-api`, `sift-platform` with empty `#![cfg]` Windows, X11 and Wayland crates carrying real target-gated dependencies, `sift-core`, `sift-ui`, `sift-shell`, `sift-app`, `xtask layers`.
     - `deny.toml` bans, workspace lints, `unused_dependencies = "deny"`.
   - Success criteria:
     - `just check` passes on macOS with `--all-features`.
     - Deliberate violations (iced in core, x11rb in UI, ui to platform) fail CI with a clear message.
     - `cargo tree --target x86_64-pc-windows-msvc` and `--target x86_64-unknown-linux-gnu` show OS crates only on their targets.
     - CI builds on Linux and Windows runners.
2. **PoC 2: Runtime bridge and daemon lifecycle** (macOS)
   - Scope: an app-owned Tokio runtime with 2 workers; `SiftExecutor` given to an `iced::daemon`; a `CoreHandle` with `watch` snapshot plus `CoreEvent` subscription; a cancellable fake price check through `Task::abortable`; the overlay lifecycle state machine driven by the replay tracker (attach, then `Mount`; detach plus grace period, then `Unmount`).
   - Success criteria:
     - The worker thread count is what was configured.
     - With zero windows, core services (IPC, a timer, the replay tracker) keep running and the daemon meets R8's idle budget (under 0.05% CPU, under 30 MiB footprint).
     - A re-attach inside the grace period does not recreate the surface.
     - 10,000 synthetic `Moved` events coalesce without UI lag.
     - Cancelling a request stops its task within one tick.
     - Clean shutdown order: core services, then UI, then log flush.
3. **PoC 3: Shared program, three hosts** (macOS regular window; Linux layer-shell; Windows winit overlay via CI build only)
   - Scope: one `sift-ui` program run by the regular-window host and by the iced_layershell host, with a wrapper message type that has a manual `TryInto<LayerShellCustomActionWithId>`.
   - Success criteria: `sift-ui` compiles without `iced_layershell` in its dependency tree; the Linux host renders the same view on ghost.
4. **PoC 4: Replay backend** (macOS)
   - Scope: the `ReplayTracker` plays a recorded `GameWindowEvent` fixture (from thread 2 recordings), plus the ported `FocusArbiter` driven by `FakeClock`.
   - Success criteria: deterministic tests for attach, focus handoff to an overlay surface within 100 ms, detach and placement-unknown handling.
5. **PoC 5: IPC control** (macOS, then Linux)
   - Scope: `sift-ipc` v1 over interprocess; a second `sift ctl price-check` invocation forwards to the primary and exits.
   - Success criteria: a stale socket recovers after `kill -9`; protocol version mismatch yields a clear error; works bound to a Hyprland or Sway keybind on ghost.
6. **PoC 6: Plugin spike** (macOS; defer until after Gate 2)
   - Scope: Wasmtime LTS (48.x) host with a minimal WIT world (`item-context`, `ui` declarative panel, `storage`); a Rust guest built with wit-bindgen.
   - Success criteria: a guest renders a panel through `sift-widgets`; an infinite loop is interrupted by epoch interruption; memory is capped; measured cold build time and binary delta with `plugins` on.

## 6. Platform verification matrix

| Item | macOS (now) | Linux (ghost) | Windows (CI only until hardware) |
| --- | --- | --- | --- |
| Workspace layout, lints, cargo-deny, xtask layers | Full | CI | CI |
| Domain crates (item, stats, trade, pricing, filter, regex, clientlog) and tests | Full | CI | CI |
| `sift-core` services, runtime bridge, cancellation, backpressure | Full | CI | CI |
| `sift-store` (SQLite, TOML, migrations, atomic writes) | Full (POSIX rename semantics) | Full | Needs Windows for rename-over-open-file behavior and AppData paths |
| `sift-ipc` single instance and `sift ctl` | Unix socket path | Unix socket plus compositor keybind test | Named pipe: build in CI, run needs Windows |
| Tracing, rolling logs, ring buffer, panic hook | Full | Full | Run needs Windows for the `windows_subsystem` no-console case |
| Minidump monitor | Build and run | Build and run | Build in CI, run needs Windows |
| Theme, widgets, gallery, views | Full (regular window) | Visual check under X11 and Wayland scaling | Visual check needs Windows |
| Regular-window backend and replay tracker | Full | Full (GNOME fallback) | Build only |
| `sift-platform-x11` | Builds as an empty crate. x11rb itself compiles on macOS (pure Rust), but behavior needs Linux | Full, including Wine/Proton | n/a |
| `sift-platform-wayland` and the layer-shell host | Empty crate only | Full, per compositor | n/a |
| `sift-platform-windows` and the winit overlay host | Empty crate only | n/a | Build in CI; behavior needs Windows hardware (Gate 1) |
| Cross-compiled `cargo check` for Linux and Windows targets | The user's 1.100.0 toolchain has only `aarch64-apple-darwin` and `wasm32-unknown-unknown` (Verified `rustup target list --installed`), and adding targets there changes it, so ask first. R10 verified cross-target Clippy with an isolated `RUSTUP_HOME`: Windows passed and even linked; Linux needed a stub `xkbcommon.pc` for `smithay-client-toolkit`'s build script. That makes a `just check-cross` recipe feasible once the user approves the targets | Native | CI runner |
| Zero-window daemon idle and `Mount`/`Unmount` cycle | Full for the `iced::daemon` hosts (R8 measured) | Required for `sift-shell-wayland` (iced_layershell) and for the X11 host | Required for the winit overlay host (DX12 device re-creation latency) |
| Plugin host (phase 2) | Full (Cranelift Tier 2 on aarch64-apple-darwin) | Full (Tier 1) | CI (Tier 1) |

## 7. Cross-track implications

- **R2 (Iced):**
  - Confirm the iced feature set and the custom `Executor` approach (PoC 2).
  - R2's `sift-shell-winit` and `sift-shell-wayland` replace the single `sift-shell` crate (section 2.8). The `iced_winit` fork stays inside `sift-shell-winit` so no other crate depends on forked iced internals.
  - iced 0.14 depends on `wgpu ^27` while wgpu is at 31.0.1 (Verified). Any direct `wgpu` dependency, for example custom shader widgets, must use iced's re-export or pin 27 to avoid two wgpu versions.
  - iced master is on wgpu 30.
- **R3 (Wayland):**
  - The layer-shell host belongs in `sift-shell` with a wrapper message type.
  - `HotkeySupport::ExternalBindOnly` plus `sift ctl` is the proposed fallback. Please confirm which compositors' portals implement GlobalShortcuts.
  - Port `FocusArbiter` and `x11BoundsToLogical` (MIT, with attribution) into `sift-platform`.
  - Crate placement answered: a `sift-platform-wayland` crate (section 2.8). Please test `iced_exwlshell` 0.21.4 in P1 so the `winit-core` pin can go (section 2.5).
- **R4 (X11/Wine):** adapter boundary is `sift-platform-x11`. The window styling needed by the overlay host (click-through, override-redirect, input shape) should be functions taking a raw handle, called from `sift-shell`.
- **R5 (Windows):**
  - `windows` 0.101.0 versus `windows-sys` 0.101.0: pick one in `sift-platform-windows` and ban the other via cargo-deny.
  - The `windows_subsystem = "windows"` attribute goes on `sift-app`, which affects panic and log visibility.
- **R7 (data/trade):**
  - Domain crates should be sans-IO, with `HttpTransport` and `Clock` injected.
  - Remote manifest for data overlays and a kill-switch list (lesson from Scalpel `updates.ts`).
  - The item DTO schema is a stable interface.
- **R8 (performance), read after completion:**
  - Adopted R8's two-tier lifecycle. A zero-window `iced::daemon` while the game is closed means `sift-core` owns `Mount`/`Unmount`, and the shells must survive zero windows (section 2.3). The core's grace timer implements R8's "about 10 s after PoE exits".
  - Adopted `worker_threads(2)` and the single-overlay-surface rule (panels live inside one surface).
  - R8 asks R6 to keep pure-CPU crates free of iced and wgpu so gungraun and dhat run in CI without a GPU. The layer rules and cargo-deny `iced` wrappers enforce exactly that for `sift-poe-model`, `sift-parse`, `sift-stats`, `sift-data`, `sift-filter` and `sift-regex`.
  - R8 asks for plugins that cannot drive idle wakeups or `window::frames()`. In the phase-2 design, plugins have no direct access to frames or subscriptions: the host schedules them, plugin timers go through a host `clock` import with a minimum interval, and epoch interruption caps CPU.
  - The iced feature trimming (`default-features = false`, `image-without-codecs` plus `png` and `webp`, no `tiny-skia`) goes into `[workspace.dependencies]` once, so no crate can re-enable heavy defaults. Exception: R10's `sift-ui-test` wants `tiny-skia` for headless snapshots, so enable it only in that dev crate, accepting that feature unification also turns it on in test builds. The xtask can assert it is absent from the `sift-app` release graph.
  - R8's rkyv derives may trip the strict lints. Keep them inside `sift-data` with scoped `#[expect]`s, never at workspace level.
- **R9 (UI design system):** names adopted per section 2.8 (`sift-tokens`, `sift-ui` as the design system, `sift-feature-*`). Feature crates hold UI-only state, and domain state comes from `sift-core`. The gallery is the macOS-first workbench. Plugin UI in phase 2 is declarative over `sift-ui` components, so the component vocabulary is a future public interface. R9's Clippy `disallowed-methods` rule for `Color::from_rgb*` outside `sift-tokens` and `sift-ui` fits the workspace `clippy.toml`.
- **R10 (testing/CI/packaging):**
  - CI jobs: `cargo xtask layers`, `cargo deny check`, the per-OS build matrix.
  - `deny.toml` needs `[graph] targets` for all three triples, or the target-gated bans in section 2.2 pass vacuously.
  - Names adopted from R10: `sift-fixtures`, `sift-ui-test`, `sift-fake-game` (section 2.8).
  - Features (`minidump`, `updates`, `plugins`) per distribution channel.
  - sccache in CI only.
  - Updater choice (velopack versus self_update).
- **R1 (Scalpel inventory):** plugin lessons in section 2.4 (structured items, geometry service, host-owned fetching, in-process game switch) should inform which Scalpel features become core services instead of plugins.

## 8. Sources

Local files (read-only references, nothing copied):

- `Cargo.toml`, `justfile` (lines 31, 36, 51), `rust-toolchain.toml`, `clippy.toml`, `mise.toml`, `docs/PLAN.md` (lines 18-19, 28, 41, 51)
- Scalpel (AGPL-3.0): `PLUGINS.md` (64-200, 201-231, 783-883, 885-891), `src/main/overlay.ts:470-482`, `src/main/plugins/protocol.ts`, `src/main/plugins/storage.ts:1-10`, `src/renderer/src/plugins/use-activate-plugin.ts:44`, `src/main/game-state.ts:1-23`, `src/main/game-switch.ts`, `src/shared/contracts/ipc.ts:1-80`, `src/shared/contracts/updates.ts`, `bricked-releases.json`, `packages/platform/src/types.ts:1-276`, `packages/platform/package.json`, `FORK.md`
- electron-overlay-window (MIT, Copyright (c) 2020 Alexander Drozdov): `src/index.ts:36-112`, `src/wayland/tracker.ts:1-130`, `FORK.md`, `LICENSE`
- Registry sources under `~/.cargo/registry/src/*/`: `iced-0.14.0/src/application.rs`, `iced_futures-0.14.0/src/{executor.rs,backend/native/tokio.rs,subscription.rs}`, `iced_runtime-0.14.0/src/task.rs`, `iced_layershell-0.19.1/src/build_pattern/{application.rs,daemon.rs}`, `layershellev-0.19.1/Cargo.toml`, `tracing-appender-0.2.6/src/rolling/builder.rs`, `mlua-0.12.3/src/state.rs`, `minidumper-0.11.0/README.md`, `extism-1.42.0/Cargo.toml`, `wasmtime-52.0.0/Cargo.toml`
- Experiments: `/private/tmp/sift-research-r6/ws` (workspace, deny.toml, xtask, platform-api sketch, build timings), `/private/tmp/sift-research-r6/probe` (dependency counts)

Upstream issues (read via `gh`): [scalpel#697](https://github.com/scalpelpoe/scalpel/issues/697), [scalpel#717](https://github.com/scalpelpoe/scalpel/issues/717), [scalpel#536](https://github.com/scalpelpoe/scalpel/issues/536), [scalpel#614](https://github.com/scalpelpoe/scalpel/issues/614), [scalpel#687](https://github.com/scalpelpoe/scalpel/issues/687)

Web:

- [crates.io API](https://crates.io/api/v1/crates/), queried 2026-12-21. Versions: iced 0.14.0, iced_layershell 0.19.1, wgpu 31.0.1, x11rb 0.14.0, windows/windows-sys 0.101.0, tokio 1.55.0, tokio-util 0.7.20, reqwest 0.13.5, serde 1.0.230, tracing 0.1.45, tracing-subscriber 0.3.24, tracing-appender 0.2.6, thiserror 2.0.21, color-eyre 0.6.5, miette 7.6.0, anyhow 1.0.105, rusqlite 0.44.0, rusqlite_migration 2.9.0, sqlx 0.9.1, redb 5.0.1, fjall 3.1.13, toml 1.2.3, toml_edit 0.25.22, ron 0.12.3, figment 0.10.19, directories 6.0.0, etcetera 0.11.0, interprocess 2.4.11, single-instance 0.3.3, crash-handler 0.8.1, minidumper 0.11.0, sentry 0.49.6, wasmtime 52.0.0, wit-bindgen 0.64.1, extism 1.42.0, mlua 0.12.3, rhai 1.27.0, abi_stable 0.11.3, stabby 72.1.16, cargo-deny 0.22.3 (0.22.1 used locally), cargo-hakari 0.9.39, cargo-modules 0.28.0, cargo_pup 0.1.9, cargo_metadata 0.23.1, velopack 1.2.161, self_update 1.4.0, arboard 3.7.0, objc2 0.6.5, objc2-app-kit 0.3.2, tracing-tracy 0.12.0, schemars 1.2.3, kameo 0.22.2, ractor 0.16.6, divan 0.1.21, criterion 0.8.2, gungraun 0.20.1, tempfile 3.27.0
- [cargo-deny bans configuration](https://embarkstudios.github.io/cargo-deny/checks/bans/cfg.html)
- [Wasmtime release process](https://docs.wasmtime.dev/stability-release.html) and [Wasmtime stability tiers](https://docs.wasmtime.dev/stability-tiers.html)
- [Component Model documentation](https://component-model.bytecodealliance.org/)
- [Extism README](https://github.com/extism/extism)
- [iced releases](https://github.com/iced-rs/iced/releases) and [iced master Cargo.toml](https://github.com/iced-rs/iced/blob/master/Cargo.toml)
- Sibling research reports in `docs/research/`: 02, 03, 07, 08 (lines 12, 117, 283, 473-475), 09, 10 (sections 2.10, 2.11, risk R-1)
- crates.io: `iced_exwlshell` 0.21.4, `iced_exdevtools` 0.21.4, `winit-core` 0.31.0-beta.5 (queried 2026-12-21); registry source `iced_layershell-0.19.1/src/actions.rs:131-172`
- [Halloy Cargo.toml](https://github.com/squidowl/halloy/blob/main/Cargo.toml), [Halloy ipc/Cargo.toml](https://github.com/squidowl/halloy/blob/main/ipc/Cargo.toml), [Halloy data/Cargo.toml](https://github.com/squidowl/halloy/blob/main/data/Cargo.toml)
- [Rust blog: rust-lld default on 1.90.0](https://blog.rust-lang.org/2025/09/01/rust-lld-on-1.90.0-stable) and [Rust 1.90.0 announcement](https://blog.rust-lang.org/2025/09/18/Rust-1.90.0/)
- Rust 1.100.1 (secondary sources): [Releasebot Rust feed](https://releasebot.io/updates/rust), [warp2search](https://www.warp2search.net/story/rust-11001-released-patch-fixes-iterator-regression-that-broke-apple-dev-tools/), [Phoronix on 1.100](https://phoronix.com/news/Rust-1.100-Released)
