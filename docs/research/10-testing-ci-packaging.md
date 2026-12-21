# R10: Testing, CI, packaging and developer infrastructure

Research track R10 for Sift. Date: 2026-12-21. Author: research subagent (Claude Opus 5.5).

Legend: **[V]** verified in this session (file path and line, URL, crate version, or a local experiment), **[I]** inference or recommendation, **[U]** unverified or uncertain and needing a check before it is relied on.

Throwaway experiments ran under `/private/tmp/sift-research-r10/` with an isolated `RUSTUP_HOME` (toolchain 1.100.0 plus the `x86_64-unknown-linux-gnu` and `x86_64-pc-windows-msvc` targets) and in a rootless Podman container (`docker.io/library/debian:trixie`, arm64, on the local Podman machine). Nothing was installed globally and nothing was added to the Sift repo.

---

## 1. Summary

1. **Use a five-layer test pyramid and keep almost all of it headless and OS-independent**: nextest unit tests, insta snapshots, proptest properties and golden clipboard/filter fixtures for the pure crates; wiremock replay for the trade API; `iced_test` 0.14 for view interaction; an offscreen visual-regression harness; then containerized compositor integration tests and manual live gates. Platform crates get trait seams so that roughly 85 to 90 percent of tests never touch a window system. [I]
2. **`iced_test` 0.14 exists and works headless on macOS, but do not use its snapshot API as the visual-regression gate.** It compares bytes exactly, hard-codes scale factor 2.0, hides pixels from the caller, silently falls back from wgpu to tiny-skia, and *creates a missing golden and passes*. Use its `Simulator` for interaction tests and build a small Sift harness over the headless renderer for tolerant pixel diffs (pure-Rust `image-compare` or a custom delta check, never AGPL `dssim-core`). [V]
3. **Run Linux compositor tests in containers, not on runners' bare hosts and not on ghost's host.** Verified on Debian 13 in rootless Podman: headless Sway 1.10.1 (pixman renderer) exposes `zwlr_layer_shell_v1`, foreign-toplevel, data-control, virtual-keyboard and fractional-scale globals and accepts `output scale 1.5` over IPC; Xvfb and lavapipe (llvmpipe Vulkan) also work. Weston is not useful (no wlr-layer-shell). The same Containerfile serves GitHub Actions, ghost and macOS via Podman. [V]
4. **Lint each OS's `cfg` code on every PR.** From macOS, `cargo clippy --target x86_64-pc-windows-msvc` works with no extra tooling (12.9 s cold for an iced + windows graph); the Linux target needs only a stub `xkbcommon.pc` to pass `smithay-client-toolkit`'s build script (12.2 s cold). CI still runs Clippy natively on ubuntu, windows and macos runners. [V]
5. **Commit `Cargo.lock`, use `--locked` everywhere, and add a weekly fresh-resolve canary.** A fresh resolve of `iced_layershell` 0.19.1 does not compile today: `winit-core`/`winit-common` 0.31.0-beta.3 and later break `iced_exdevtools` 0.19.1 (`NativeKeyCode` became non-exhaustive). It compiles only with both pinned to 0.31.0-beta.2. Upstream has moved on to a renamed `iced_exwlshell` 0.21.4. [V]
6. **Restructure CI into a cheap PR gate plus scheduled depth jobs, all calling just recipes**: format, per-OS Clippy, tests, doctests (nextest skips them), docs, cargo-deny, typos and actionlint on PRs; a container compositor job and a Windows integration job on PRs that touch platform crates; fuzzing, coverage, gungraun benchmarks, the fresh-resolve canary and a beta-toolchain canary nightly or weekly. One `ci-ok` aggregator job becomes the single required check. [I]
7. **The repo is private, which changes the CI budget and the signing options.** Private repos pay for Actions minutes (Windows about 1.7x and macOS about 10x the Linux per-minute price) and are ineligible for SignPath Foundation's free signing. Decide early whether Sift goes public; until then keep macOS CI to main-branch and weekly runs. [V for visibility and pricing, I for the decision]
8. **Replace the separate `cargo-audit` job with cargo-deny (advisories, licenses, bans, sources)**, with an explicit license allowlist derived from a representative Sift graph (MIT, Apache-2.0, Zlib, BSD, ISC, Unicode-3.0 and a few others), GPL/AGPL/LGPL rejected wherever they are the only option, and git sources denied unless listed. Use Cargo's built-in `unused_dependencies` lint (warns by default on 1.100) plus `cargo-shear` weekly instead of cargo-udeps. Use Renovate rather than Dependabot because only Renovate understands `mise.toml`/`mise.lock`. [V for tools, I for choice]
9. **Package with Velopack for Windows (per-user installer, delta auto-update) and Linux (AppImage), plus `cargo-deb`/`cargo-generate-rpm` and an AUR `-bin` package for distro users.** Defer Flatpak (evdev, uinput, compositor IPC sockets and layer-shell under `wp_security_context_v1` all fight the sandbox), MSIX and a Nix flake. Prove the updater N to N+1 in CI before any release, because Scalpel shipped two auto-update builds that could not repair themselves. [V for evidence, I for choice]
10. **Developer tooling first steps**: convert to a workspace with `[workspace.lints]`, add `deny.toml`, `.config/nextest.toml`, `typos.toml`, a `Containerfile` for Linux builds and compositor tests, an `xtask` crate for code generation, `just` recipes for cross-target checks, container runs, snapshots, fuzzing and coverage, a `sift diagnose` bundle, and iced's `debug`/`time-travel`/`tester` features behind a Sift `dev-tools` feature. [I]

---

## 2. Findings

### 2.1 Current repo tooling (baseline)

What the starter template gives today [V]:

| Area | Current state | Evidence |
| --- | --- | --- |
| Crate layout | Single binary crate `sift`, `publish = false`, clap + color-eyre only | `Cargo.toml:1-14` |
| Lints | Clippy `pedantic` and `nursery` denied plus 14 restriction lints (`unwrap_used`, `indexing_slicing`, `arithmetic_side_effects`, `as_conversions`, `panic`, ...) | `Cargo.toml:16-31` |
| Test relaxations | unwrap, expect, panic and indexing allowed in tests, but not `arithmetic_side_effects` or `as_conversions` | `clippy.toml:1-4` |
| Toolchain | Exact pin `1.100.0`, minimal profile, clippy/rustfmt/rust-analyzer | `rust-toolchain.toml:1-4` |
| Tools | just 1.59.0, cargo-nextest 0.9.152, git-cliff 2.14.2, bacon 3.26.0, cargo-audit 0.23.0, locked with checksums in `mise.lock` | `mise.toml:1-6`, `mise.lock` |
| Recipes | `check` = fmt-check, clippy, test, doc; `ci` = fmt then check; `test` = `cargo nextest run --all-features --no-tests=warn` | `justfile:13-44` |
| CI | ubuntu-latest only, matrix over recipes `[fmt-check, clippy, test, doc]`, rust-cache, `cargo fetch --locked`, separate `actions-rust-lang/audit` job | `.github/workflows/ci.yml:13-51` |
| Changelog | git-cliff with conventional commits, unconventional commits filtered out, merge commits skipped, tags `vX.Y.Z` | `cliff.toml:37-57` |

Gaps that matter for Sift [V unless marked]:

- **Windows and macOS `cfg` code is never compiled in CI**: every job is `runs-on: ubuntu-latest` (`.github/workflows/ci.yml:19`).
- **Doctests never run**: `just test` uses nextest (`justfile:39`), and nextest does not run doctests (documented limitation of nextest [U: confirm on nexte.st, long-standing]). There is no `cargo test --doc` anywhere.
- **No license, ban or source policy**: only advisories via `cargo audit`. Nothing stops an AGPL crate (for example `dssim-core` 3.5.1 is AGPL-3.0 [V]) or a GPL IPC crate (R3 found `hyprland` and `niri-ipc` are GPL-3.0-or-later) entering the graph.
- **The four-way recipe matrix compiles the dependency graph four times** on cold caches (fmt-check excepted). Fine for a hello-world, expensive for an iced/wgpu graph of 300 to 470 crates (R8 measured 468 crates untrimmed, 314 trimmed).
- **`cliff.toml:54` refers to a `publish.yml`** that does not exist in this repo, an artifact of the template.
- **Actions are pinned to moving major tags** (`actions/checkout@v7`, `jdx/mise-action@v5`, `Swatinem/rust-cache@v2`). Current releases: checkout v7.0.1, mise-action v5.6.2, rust-cache v2.9.3, cargo-deny-action v2.1.5 [V via `gh api repos/<repo>/releases/latest`].
- **Toolchain is one patch behind**: stable is 1.100.1 (2026-11-25) [V: `static.rust-lang.org/dist/channel-rust-stable.toml`].
- **cargo-nextest is two patches behind** (0.9.154 on crates.io, 2026-12-14) and just has 1.60.0 (2026-12-20) [V]. Not urgent; Renovate would handle it.

### 2.2 Lessons from the reference repositories

Scalpel (AGPL-3.0, behavior and lessons only) [V]:

- **CI runs only on Windows** (`.github/workflows/ci.yml:13`, pinned `windows-2022` because `windows-latest` broke node-gyp, lines 11-12). Linux is only built at release time (`release.yml:54-101`). Consequence visible in history: tests that assumed a host OS broke on the other one: `d90c964` "keep platform tests independent of the host OS" (koffi looked for a Linux binary on Windows, a test needed `/proc`), `ce90a76` "plugin-media tests assumed a win32 host", `0f1e635` "use OS-agnostic temporary paths". **Lesson for Sift: run the shared-crate test suite on all three OSes from day one, and make platform tests explicit about their OS.**
- **Auto-update bricked real users.** `bricked-releases.json:2-3` lists `1.0.2-rc4` and `1.0.2-rc5` with the message "Auto-update is broken in this build and cannot repair itself". The fix was a packaged end-to-end update smoke test (`scripts/update-smoke.mjs:3-9`, commit `a42145f`): the applier written by the *old* build can only be exercised by the *next* release, so it must be tested by building two versions and driving a real update. **Lesson: the updater is the one component that cannot be hot-fixed; test N to N+1 before every release and prefer an updater that lives outside the app binary.**
- **Release builds verify packaging invariants**: `release.yml:86-89` fails the release if the Wayland overlay host binary is missing from the AppImage, because a missing helper only produced a warning at install time and silently degraded users. **Lesson: packaging smoke tests should assert presence of every helper, desktop file, icon and license file.**
- **glibc baseline is chosen deliberately**: AppImage built on ubuntu-22.04 (glibc 2.35) so it runs on 2022+ distros (`release.yml:63-70`). ghost runs Debian 13 (glibc 2.41), so release builds must not happen on ghost's host userland.
- **Upstream API drift breaks parsing in the field**: `40e778e` documents GGG changing PoE2 `/api/trade2` fetch JSON (mods became objects), which broke every PoE2 price check three ways. **Lesson: trade fixtures need provenance dates, a scheduled live-schema canary (manual or opt-in), and parsers that fail soft on unknown shapes.**
- Test shape: about 419 Vitest files, `__fixtures__` and `__snapshots__` directories next to trade, filter and regex code, Playwright Electron e2e (`playwright.electron.config.ts`, 5 specs in `tests/e2e/`), and a pre-commit hook that runs typecheck and the full suite (`.husky/pre-commit`). The full-suite pre-commit hook is a pattern Sift should *not* copy for a Rust graph of this size.

electron-overlay-window (MIT) [V]:

- CI builds prebuilds on Windows, Linux and macOS and runs a real X11 tracker test under Xvfb: `xvfb-run -a npm run test:linux-tracker` (`.github/workflows/ci.yml:29-31`).
- The tracker test compiles the X11 tracker with ASan/UBSan and uses linker `--wrap` on `xcb_connect`, `xcb_poll_for_event`, `poll` and `xcb_get_geometry_reply` to make races repeatable (`scripts/test-linux-tracker.mjs:20-29`), and re-runs with `DISPLAY=''` to prove a failed connect is safe to join and clean up (line 29). **Worth porting as a technique (MIT, with attribution)**: in Rust, the equivalent is a fault-injecting `trait XConnection` seam plus a real Xvfb integration test, which is cleaner than linker wrapping.
- The `ready` capability message in `src/lib/wayland/README.md` (line 132) is a good model for Sift's diagnostic bundle: report which protocols and device permissions are available.

### 2.3 Unit, snapshot, property and fuzz testing

Versions and licenses verified on crates.io 2026-12-21 [V]:

| Tool | Version | License | Role |
| --- | --- | --- | --- |
| cargo-nextest | 0.9.154 | MIT OR Apache-2.0 | Test runner (process per test, retries, JUnit, partitions) |
| insta | 1.49.0 | Apache-2.0 | Snapshot assertions (YAML/RON/JSON, redactions) |
| proptest | 1.12.0 | MIT OR Apache-2.0 | Property tests with shrinking |
| cargo-fuzz | 0.13.2 (libfuzzer-sys 0.4.13, NCSA dep) | MIT OR Apache-2.0 | Coverage-guided fuzzing, nightly only |
| bolero | 0.13.7 | MIT | One harness for proptest-style and fuzz engines |
| arbitrary | 1.5.0 | MIT OR Apache-2.0 | Structured fuzz input |

Findings:

- **Item parser and filter parser are the highest-value targets** for every technique: they take untrusted text, have both PoE1 and PoE2 dialects, and their failures are user-visible (R1: about 120 of 559 upstream Scalpel issues concern price-check accuracy).
- **Fuzz targets rot when only nightly builds them.** cargo-fuzz requires nightly and sanitizers. Pattern that avoids rot [I]: put each harness body in the library as `pub fn fuzz_item_text(data: &[u8])` behind a `fuzzing` feature or `#[doc(hidden)]`, call it from a stable proptest (`proptest!(|(data: Vec<u8>)| fuzz_item_text(&data))`) so normal CI compiles and exercises it, and keep `fuzz/` as a separate non-workspace crate that only wraps the function. Bolero is the alternative that makes this automatic; it adds a dependency and its own runner conventions, and its benefit over the hand pattern is small for two or three targets.
- **Property invariants worth encoding** [I]: parse never panics on any input; `print(parse(x)) == x` byte-for-byte for every valid filter (comments, encoding, unknown directives and rule order preserved, as PLAN row 15 requires); `parse(print(ast)) == ast` for generated ASTs; item parse is invariant to CRLF vs LF and trailing whitespace; parse(PoE1 text, PoE2 context) returns a typed mismatch error, not a wrong item.
- **insta in CI**: run with `INSTA_UPDATE=no` (and `CI=true`, which GitHub sets) so new or changed snapshots fail instead of writing `.snap.new` files [U: insta documents CI detection; set the variable explicitly anyway]. `cargo insta test --test-runner nextest` keeps one runner. Use insta for ASTs, trade query JSON, filter diffs and diagnostic-bundle manifests; avoid insta for floating-point heavy layout values.
- **The strict lint set needs test-specific relief.** `clippy.toml` allows unwrap, expect, panic and indexing in tests, but `arithmetic_side_effects` and `as_conversions` remain denied (`Cargo.toml:22,31`), which will make proptest strategies, benchmarks and fixture builders noisy. Recommend a `#![cfg_attr(test, allow(clippy::arithmetic_side_effects, clippy::as_conversions))]` convention in test modules, or per-target `[lints]` for `tests/`, `benches/` and `fuzz/` (the fuzz crate is outside the workspace and can set its own). [I]

### 2.4 Golden fixtures

- **Clipboard fixtures** [I]: one file per captured item under `crates/sift-fixtures/clipboard/{poe1,poe2}/{lang}/<category>/<name>.txt`, each with a sidecar `<name>.toml` holding game, game version or patch, league, client language, capture date, capture method (Ctrl+C vs Ctrl+Alt+C advanced copy) and expected parse summary. Expected parses are insta snapshots, so a parser change shows as a reviewed diff.
- **Provenance and licensing**: item text captured by the user from the game is fine to commit in small amounts. **Never copy Scalpel's fixtures** (`src/main/trade/__fixtures__/poe2-trade-items.ts`, `src/main/filter/__fixtures__/test-filter.filter`), which are AGPL. Third-party loot filters (for example NeverSink) must have their license checked before being committed as fixtures [U]; until then, fetch them in the fuzz/benchmark job into a cache, or write representative filters by hand.
- **Window detection fixtures** (PLAN row 2): record JSON event streams from compositor IPC (KWin script, Hyprland socket, Sway i3-ipc, niri), X11 property dumps (`WM_CLASS`, `_NET_WM_PID`, `_NET_ACTIVE_WINDOW`, geometry) and Win32 window enumerations, with the same sidecar provenance. R3 already proposes storing captured IPC JSON as fixtures (`03-wayland-layer-shell.md:399`).
- **Fixture freshness**: a weekly scheduled job can diff the live `/api/trade/data/stats` and `/api/trade2/data/stats` against the committed snapshot and open an issue on drift [I]. This must respect GGG's API rules (R7 owns the user agent, rate limits and whether unattended calls are acceptable); keep it manual (`workflow_dispatch`) until R7 confirms.

### 2.5 HTTP replay for the trade API

Candidates [V for versions]: `wiremock` 0.6.5 (MIT/Apache-2.0, async, tokio, last release 2025-08-24), `httpmock` 0.9.0 (MIT, sync and async, has a record-and-playback mode, released 2026-10-20), hand-rolled cassettes.

Findings and recommendation [I]:

- **Use wiremock as the server and Sift-owned cassettes as the data.** A cassette is a JSON file of `{request matcher, response status, headers, body}` captured by a `just record-trade` recipe that runs against the live API with a real user agent and rate-limit compliance, then sanitizes it (strip `POESESSID`, cookies, account names, IPs). Tests mount the cassette into a `MockServer` and point the client's base URL at it. This keeps the record format independent of the mock library, so switching to httpmock later is a loader change.
- **The rate limiter must be tested against time, not wall clock**: headers such as `X-Rate-Limit-Ip` and `X-Rate-Limit-Ip-State` and `Retry-After` on 429 should drive a pure state machine tested with `tokio::time::pause()` and synthetic responses, plus a few wiremock end-to-end tests. R1 notes Scalpel's header-synced proactive limiter and 429 classification (GGG limit, Cloudflare challenge, edge block) as mechanisms worth reproducing; each class needs a cassette.
- **Never hit the live API in CI.** A live call is a manual recipe only, which also avoids storing any session secret in GitHub.
- httpmock's built-in recording is attractive, but it ties fixtures to its format, and wiremock's matcher API is more widely used in the tokio ecosystem. Either is acceptable; choose wiremock for ecosystem fit.

### 2.6 Iced UI testing: what `iced_test` 0.14 really does

Verified by reading `iced_test` 0.14.0 source and running an experiment on macOS (crate `/private/tmp/sift-research-r10/itest`, iced 0.14.0 with `wgpu`, `tiny-skia`, `tokio`) [V]:

- **APIs**: `Simulator` (headless `UserInterface` with `click(selector)`, `find(selector)`, `tap_key`, `typewrite`, `snapshot(theme)`, `into_messages()`), `Emulator` (runs a full `Program` with tasks, `screenshot(program, theme, scale_factor)` returning a public `window::Screenshot` with RGBA bytes), `.ice` script tests via `iced_test::run(program, dir)`, and selectors by text or widget id. `iced` 0.14 also has a `tester` feature (`iced_tester` 0.14.0, "A test recorder, editor, and runner") and `debug`, `hot` and `time-travel` features (`iced-0.14.0/Cargo.toml` `[features]`).
- **The counter test from the docs passed** with both renderers (1.25 s on wgpu/Metal, 0.59 s on tiny-skia) and the hash was stable across three runs each.
- **Backend selection is by environment**: `ICED_TEST_BACKEND` (`simulator.rs:77`) or `ICED_BACKEND` (`iced_renderer/src/fallback.rs:276-278`); the headless wgpu renderer honors `WGPU_BACKEND` via `Backends::from_env()` and does not force the fallback adapter (`iced_wgpu/src/lib.rs:922-933`).
- **Pitfalls for a regression gate**:
  1. `Snapshot::matches_image` and `matches_hash` **create the golden when it is missing and return `true`** (`simulator.rs:298`, `:328`). Confirmed: the first run wrote `snapshots/counter-wgpu.sha256` and passed. A CI run with a missing or misnamed golden passes silently.
  2. File names carry the renderer name (`simulator.rs:341`), and **the wgpu renderer silently falls back to tiny-skia** when no adapter exists (`fallback.rs`): an unknown backend name fails (verified with `ICED_TEST_BACKEND=bogus`), but a missing GPU produces a `-tiny-skia` golden instead of failing.
  3. **Comparison is exact bytes** (`simulator.rs:265-296`), which is fine for CPU tiny-skia on one platform but not for wgpu across drivers (Metal, lavapipe, WARP, real GPUs).
  4. **`Simulator::snapshot` hard-codes `scale_factor = 2.0`** (`simulator.rs:221`), so fractional scales (1.25, 1.5) need `Emulator::screenshot` or a custom harness.
  5. `Snapshot`'s pixels are private (`simulator.rs:254-255`), so tolerant diffing requires `Emulator::screenshot` or calling `renderer::Headless::screenshot` directly.
  6. `Emulator` drives an iced `Program`. On Linux, Sift's Wayland path runs inside `iced_layershell`'s own event loop (R3 summary item 1), so tests should target Sift's view functions and a test `Program` wrapper, not the shell.
- **Text determinism**: `Simulator` defaults to Fira Sans (`simulator.rs:66-69`), and cosmic-text can see system fonts. Sift's embedded game-inspired fonts must be the only fonts in test renders, or goldens differ between macOS and Linux [I].

### 2.7 Visual regression via offscreen rendering

- **Software adapters exist on all CI OSes**: wgpu's own test infrastructure documents Windows/DX12 on WARP, Linux/Vulkan on Mesa lavapipe and GL on llvmpipe ([wgpu repo](https://github.com/gfx-rs/wgpu)) [V for the documented mapping, U for current flakiness: an older wgpu table noted lavapipe CTS hangs]. In the Debian 13 container, `mesa-vulkan-drivers` gave `llvmpipe (LLVM 19.1.7, 128 bits)` as a Vulkan device [V]. ghost already has lavapipe installed (coordinator note).
- **Image diff libraries**: `dssim-core` 3.5.1 is **AGPL-3.0** and must be banned [V]. `image-compare` 0.5.0 (MIT, pure Rust SSIM and RMS), `nv-flip` 0.2.0 (MIT OR Apache-2.0 OR Zlib, wraps NVIDIA's C++ FLIP via a build script), `pixelmatch` 0.1.0 (MIT) and `image-diff` 0.1.13 are permissive [V].
- **Proposed harness** [I]:
  - A `sift-ui-test` dev crate renders a catalogue of design-system widgets and full screens (price card, filter panel, settings) at fixed logical sizes and scale factors 1.0, 1.25, 1.5 and 2.0, for both PoE1 and PoE2 themes, using `Emulator::screenshot` or the `Headless` renderer directly.
  - **Two tiers**: (a) *structure goldens* on tiny-skia, exact SHA-256, run on every OS (cheap, deterministic, catches layout regressions; tiny-skia is only a dev-dependency so R8's release feature trim stays intact); (b) *appearance goldens* on wgpu, PNG plus tolerant diff, **Linux lavapipe only**, because Sift's textured panels and any custom shaders only render on wgpu.
  - Tolerance: per-pixel max channel delta (for example 2/255) plus a ceiling on the fraction of pixels over the delta (for example 0.1 percent), and SSIM via `image-compare` as a secondary signal. Always write `actual.png` and `diff.png` as CI artifacts on failure.
  - **Missing golden is a failure** unless `SIFT_UPDATE_GOLDENS=1`, and a CI step runs `git status --porcelain -- '**/goldens/**'` to fail on any written file.
  - Store goldens with `.gitattributes` marking `*.png binary`; consider Git LFS only if the golden set passes about 50 MB.
- **Uncertainty**: whether tiny-skia output is byte-identical between aarch64 macOS and x86_64 Linux (tiny-skia has per-architecture SIMD paths) is unknown [U]. PoC-2 below retires it; if not identical, structure goldens become per-OS files or Linux-only.

### 2.8 Platform integration tests

Verified in a rootless Podman container on Debian 13 trixie (arm64, local Podman machine), script `/private/tmp/sift-research-r10/compositor/probe.sh`, total run 39 s including apt install [V]:

| Environment | Result |
| --- | --- |
| Sway 1.10.1, `WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 sway -c /dev/null` | Starts; output `HEADLESS-1`; globals include `zwlr_layer_shell_v1`, `zwlr_foreign_toplevel_manager_v1`, `ext_foreign_toplevel_list_v1`, `zwlr_data_control_manager_v1`, `zwp_virtual_keyboard_manager_v1`, `wp_fractional_scale_manager_v1`, `zxdg_output_manager_v1`, `wp_security_context_manager_v1`; `swaymsg output HEADLESS-1 scale 1.5` took effect |
| Weston 14.0.2 `--backend=headless` | None of the layer-shell, foreign-toplevel or data-control globals were listed. Weston does not implement wlr-layer-shell, so it cannot host Sift's Wayland overlay (startup success not separately confirmed) |
| Xvfb (X.Org 21.1 series, "version number 11.0") at 1920x1080x24 | Works |
| lavapipe via `mesa-vulkan-drivers` | `llvmpipe` Vulkan device available |

Implications [I]:

- **Linux integration tier = one container image** (`ci/Containerfile`, `debian:trixie` base) with Rust build deps, Sway, Xvfb plus a small EWMH window manager (openbox or xfwm4, so `_NET_ACTIVE_WINDOW` and stacking behave like a desktop), lavapipe and `wayland-utils`. Tests spawn the compositor per test binary with a private `XDG_RUNTIME_DIR`, which also isolates parallel nextest processes.
- **A `sift-fake-game` test binary** creates a window that imitates the game's identity (title "Path of Exile", the class the detector keys on, a PID), moves, resizes, toggles fullscreen and exits on command. On X11 and Sway it lets detector, geometry and focus tests run without the game; on Windows it does the same with a Win32 window. This is the single most useful integration fixture.
- Testable headlessly: window detection and geometry via IPC and X11 properties, layer-surface creation with an empty input region, output selection by name, scale changes, focus transitions between fake game and overlay, clipboard via data-control, XTest injection into Xvfb.
- **Not testable headlessly**: real Wine/Proton pointer grabs, KWin script behavior (candidate: `kwin_wayland --virtual` in the container [U]), Hyprland (headless support exists but is less documented [U]), compositor-specific direct scanout, real GPU frame pacing, the game itself. These stay in manual gates.
- **ghost constraints** (coordinator note): headless, no sudo, no GPU or input devices, rootless Podman 5.4, lavapipe installed, missing `-dev` packages for vulkan, libudev, fontconfig, freetype2 and wayland-protocols. So ghost runs the same container image for builds and compositor tests; live gates run manually on its physical seat as another user.
- **Windows**: GitHub `windows-2025` runners have an interactive desktop session, so Win32 window enumeration, `SetWinEventHook` and layered-window click-through can be exercised against `sift-fake-game` [U: verify hooks fire on hosted runners; widely used for UI tests but not checked here]. WARP covers wgpu rendering.

### 2.9 Manual test gates and evidence

PLAN already lists what to record (OS, compositor, game, display mode, GPU, scale, idle CPU/GPU, failures) in "Overlay verification". Recommendation [I]: a GitHub issue form `.github/ISSUE_TEMPLATE/gate-evidence.yml` plus a mirrored Markdown template in `docs/testing/gate-evidence.md`, with required fields:

- Gate ID and PLAN row; Sift version, commit SHA and build channel; diagnostic bundle ID (section 2.14).
- Platform: OS and version, kernel, session type, compositor and version, X11/XWayland/Wayland mode, GPU, driver, monitors with resolution, refresh and scale.
- Game: PoE1 or PoE2, client version, Steam/standalone, Proton/Wine version, display mode (fullscreen, borderless, windowed).
- Checklist rows, each pass, fail or pending: click-through outside, no leak inside, focus toggles only on explicit interaction, dismissal, alt-tab, fullscreen transitions, monitor move, fractional scale, game exit, idle CPU/GPU numbers with measurement method.
- Evidence links (screenshots, short video) and free-text observations. Untested combinations are marked pending, never omitted.

### 2.10 CI design inputs

Facts that constrain the design [V unless marked]:

- **Repo visibility is PRIVATE** (`gh repo view kristoferssolo/sift --json visibility`).
- **Actions billing**: public repos use standard hosted runners for free; private repos draw from the plan's included allowance. GitHub's docs still state Windows and macOS consume minutes at 2x and 10x the Linux rate, while GitHub's 2026 pricing lists 2-core Linux at $0.006/min, 2-core Windows at $0.010/min and 3 to 4 core macOS at $0.062/min ([billing docs](https://docs.github.com/en/billing/concepts/product-billing/github-actions), [2026 pricing changes](https://resources.github.com/actions/2026-pricing-changes-for-github-actions/)). Third-party reporting says allowances moved to a dollar pool in October 2026 (Free about $12, Pro about $18) [U: confirm on the billing page]. The planned self-hosted runner charge was postponed ([changelog](https://github.blog/changelog/2025-12-16-coming-soon-simpler-pricing-and-a-better-experience-for-github-actions/)).
- **Runner labels** available: `ubuntu-24.04`, `ubuntu-24.04-arm`, `windows-2025` (moved to Visual Studio 2026 by default from June 2026), `windows-2022`, `windows-11-arm`, `macos-15`, macOS 26 images ([runner reference](https://docs.github.com/actions/reference/github-hosted-runners-reference), [image migrations](https://github.blog/changelog/2026-05-14-github-actions-upcoming-image-migrations)). Scalpel and electron-overlay-window both pinned `windows-2022` after `windows-latest` image rotations broke native builds; Rust with the MSVC linker is less fragile than node-gyp, but pinning explicit labels is still the right default.
- **Cross-target Clippy from macOS** (crate `/private/tmp/sift-research-r10/xcheck`: iced 0.14 with wgpu, x11, wayland, tokio; `iced_layershell` 0.19.1 and x11rb 0.13 under `cfg(target_os = "linux")`; windows 0.62 under `cfg(windows)`):
  - `cargo clippy --target x86_64-pc-windows-msvc -- -D warnings`: passed, 12.9 s cold. `cargo build` for the same target also succeeded in 13.1 s, so even linking works for this graph without cargo-xwin (Rust's bundled `rust-lld` and raw-dylib in windows-rs) [V]. Crates with C build scripts (`cc`) would still need cargo-xwin [I].
  - `--target x86_64-unknown-linux-gnu`: failed in `smithay-client-toolkit-0.20.0/build.rs:3` (`pkg_config::Config::new().find("xkbcommon").unwrap()`, enabled by `layershellev`'s default features). With `PKG_CONFIG_ALLOW_CROSS=1` and `PKG_CONFIG_LIBDIR` pointing at a stub `xkbcommon.pc`, Clippy passed in 12.2 s cold. Only `xkbcommon` needed a stub for *checking*; linking would need the real libraries.
- **Cargo's built-in unused dependency lint is active**: on 1.100.0, `cargo clippy` printed "unused dependency `iced` ... `cargo::unused_dependencies` is set to `warn` by default" [V]. Cargo documents it under `[lints.cargo]`, style group, and notes it does not check `[dev-dependencies]` ([Cargo lints reference](https://doc.rust-lang.org/cargo/reference/lints.html)).
- **Fresh resolution of the planned Wayland crate is broken** (details in 2.15 risk R-1).

### 2.11 Supply chain: cargo-deny, audit, unused dependencies

- cargo-deny 0.22.3 (2026-12-03) [V]. Running `cargo deny list -l license` on a representative graph (iced 0.14 with wgpu, x11, wayland, image, svg; iced_layershell 0.19.1; x11rb; windows 0.62; tokio; reqwest 0.13 with rustls; serde; tracing; rusqlite bundled) gave these license identifiers [V]: MIT (497 crates), Apache-2.0 (373), Zlib (27), Unicode-3.0 (20), BSD-3-Clause (12), BSD-2-Clause (8), ISC (8), Apache-2.0 WITH LLVM-exception (7), CC0-1.0 (3), BSL-1.0 (2: `clipboard-win`, `error-code`), MIT-0 (2), Unlicense (2), 0BSD (1), CDLA-Permissive-2.0 (1: `webpki-root-certs`), NCSA (1: `libfuzzer-sys`). `GPL-2.0-only` (`self_cell`) and `LGPL-2.1-or-later` (`r-efi`) appeared only as alternatives in OR expressions, which cargo-deny resolves to the permissive branch.
- **Policy** [I]:
  - `[licenses] allow` = exactly the list above minus NCSA (fuzz crate lives outside the workspace), `confidence-threshold = 0.93`, no `unlicensed = allow`. Copyleft is rejected by omission; add an explicit `exceptions` entry if ever needed, with a comment linking the review.
  - Fonts and art are not crates; track them in `assets/LICENSES.md` and check with a script (OFL-1.1 fonts are fine to bundle).
  - `[bans]`: `wildcards = "deny"`, `multiple-versions = "warn"` (iced's graph has several duplicate `windows-sys`, `hashbrown`, `zune-*`; denial would be noise), `deny = [{ name = "openssl-sys" }]` if R7 settles on rustls, plus bans on the GPL Wayland IPC crates R3 found.
  - `[sources]`: `unknown-registry = "deny"`, `unknown-git = "deny"`, `allow-git = []`. Any git dependency (for example a fork of `iced_layershell`) is added deliberately.
  - `[advisories]`: `yanked = "deny"`, explicit `ignore` entries with expiry comments.
  - `[graph] targets` must list `x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`, `aarch64-apple-darwin` (and later `aarch64-pc-windows-msvc`), or platform-specific crates escape the checks.
- **cargo-audit vs cargo-deny advisories**: both read the RustSec database. Keep `cargo-audit` only as a local recipe if desired; CI uses `EmbarkStudios/cargo-deny-action@v2.1.5` for one job instead of two. `cargo audit bin` on release artifacts (with `cargo-auditable` metadata embedded) is a later nice-to-have.
- **Unused dependencies**: Cargo's built-in lint (warns by default, set to `deny` in `[workspace.lints.cargo]` [U: confirm the exact table name for workspace inheritance]) plus `cargo-shear` 1.14.1 (MIT, stable, also finds unused `[workspace.dependencies]` and dev-dependencies) weekly. `cargo-machete` 0.10.1 is regex based and noisier; `cargo-udeps` 0.1.61 needs nightly and a full build. [V for versions]

### 2.12 Toolchain, docs, coverage, benchmarks, updates, commits

- **Toolchain policy** [I]: keep an exact pin in `rust-toolchain.toml`; bump to 1.100.1 now and to each new stable within about two weeks via a Renovate PR; set `rust-version` in `[workspace.package]` equal to the pin (an application has no MSRV promise); nightly is used only by the fuzz job (pinned to a dated nightly). Add a weekly `beta` canary job (`continue-on-error`) to spot new lints early, because pedantic and nursery denials make every toolchain bump a potential break.
- **Docs**: keep `RUSTDOCFLAGS="-D warnings" cargo doc --document-private-items` (`justfile:44`) and add `cargo test --doc --workspace`. Publish docs only when the plugin API exists.
- **Coverage**: cargo-llvm-cov 0.9.4 (2026-12-06) supports `cargo llvm-cov nextest` [V version]. Run on main and weekly on Linux, upload lcov as an artifact (and to Codecov if the repo goes public). Report trend; do not gate on a percentage. Coverage of platform crates comes from the container job, so merge profiles from both (`--no-report` then `report`).
- **Benchmarks**: R8 recommends divan 0.1.21 locally, gungraun 0.20.1 instruction counts on Linux CI, dhat allocation budgets (`08-performance.md:18`, `:383`). R10 wiring: a `bench` job on `ubuntu-24.04` triggered on main pushes, nightly, and PRs labeled `perf`; Valgrind from apt; results compared with `github-action-benchmark` against a `gh-pages` or artifact baseline with a 5 percent warn and 10 percent fail threshold. CodSpeed (action v5.8.3) is the SaaS alternative; for a private repo its free tier may not apply [U].
- **Dependency updates**: Renovate supports `cargo` (with lock-file maintenance), `rust-toolchain` and `mise` (including `mise.lock` maintenance) managers ([cargo](https://docs.renovatebot.com/modules/manager/cargo/), [mise](https://docs.renovatebot.com/modules/manager/mise/), [rust-toolchain](https://docs.renovatebot.com/modules/manager/rust-toolchain/)). Dependabot supports cargo and, since August 2025, `rust-toolchain` ([changelog](https://github.blog/changelog/2025-08-19-dependabot-now-supports-rust-toolchain-updates/)), but no mise support was found [U]. Renovate also pins GitHub Actions to SHAs with tag comments. **Choose Renovate** with: weekly schedule, grouped minor and patch updates per ecosystem, separate PRs for iced/wgpu/winit/layershell family (they move together and break together), weekly lock-file maintenance, automerge off.
- **Commit and PR title enforcement**: `cliff.toml:39` drops unconventional commits from the changelog. Recommend squash-merge only, with `amannn/action-semantic-pull-request@v6.1.4` [V] checking the PR title (types: feat, fix, perf, refactor, docs, test, build, ci, chore, revert; scopes optional). Squash merge makes the PR title the commit subject, so one check covers both.

### 2.13 Packaging and distribution

Versions and licenses [V]: cargo-deb 3.8.0 (MIT), cargo-generate-rpm 0.21.1 (MIT), cargo-wix 0.3.9 (MIT/Apache-2.0, last release 2025-03-13), cargo-dist 0.34.0 (MIT OR Apache-2.0, 2026-11-02), cargo-packager 0.11.8 (Apache-2.0 OR MIT, 2025-11-27), velopack crate 1.2.161 stable (MIT, a 1.3.x prerelease exists), self_update 1.4.0 (MIT, 2026-12-12).

**Linux**

- **AppImage**: Velopack's Linux output *is* an AppImage; `vpk pack` builds the AppDir or takes a prebuilt one ([Velopack Linux docs](https://docs.velopack.io/packaging/operating-systems/linux)). Build inside a container on an older glibc base (Debian 12 bookworm, glibc 2.36, or Ubuntu 22.04, glibc 2.35, as Scalpel does) [I]. The app's runtime deps are mostly `dlopen`ed (Vulkan loader via `ash`, X11 via `x11-dl`, Wayland via `wayland-sys` dlopen) plus `libxkbcommon` linked through `smithay-client-toolkit` [V for the sctk build script, I for the rest]; the packaging smoke test should run `ldd` and assert the set.
- **Flatpak: defer.** Flatpak exposes `/dev/input` with `--device=input` only from Flatpak 1.15.6, uinput still tends to need `--device=all`, and the Flatpak maintainers point to portals instead of device access ([Flatpak sandbox permissions](https://docs.flatpak.org/en/latest/sandbox-permissions.html), [flatpak#5459](https://github.com/flatpak/flatpak/issues/5459)) [V]. Sift's designs also need compositor IPC sockets (Hyprland, Sway, niri) under `$XDG_RUNTIME_DIR`, X11 access to XWayland, and wlr-layer-shell. Sway advertises `wp_security_context_manager_v1` [V, probe], which Flatpak uses to tag sandboxed clients, letting compositors hide privileged globals from them [U: per-compositor policy]. R3's design avoids the `input` group by default, which helps, but the remaining permissions would make a Flathub listing a broad-permission app. Revisit after Gate 2.
- **.deb and .rpm**: cargo-deb and cargo-generate-rpm read `[package.metadata.deb]` and `[package.metadata.generate-rpm]` from the binary crate, need no Debian or Fedora host, and produce packages that update through the distro package manager. Sift's in-app updater must detect a package-manager install and disable itself [I].
- **AUR**: `sift-bin` (repackages the release AppImage or tarball) and later a source `sift` PKGBUILD. Scalpel automates AUR publishing from its release workflow with `KSXGitHub/github-actions-deploy-aur@v4.1.3` and an SSH key secret (`release.yml:102-150`); Sift can adopt the same flow when publishing is authorized.
- **Nix flake**: community-maintained later; low cost to add a `flake.nix` with `crane` once dependencies settle, but not first-class [I].

**Windows**

| Option | Per-user, no UAC | Auto-update | Deltas | Signing integration | Cost / maintenance |
| --- | --- | --- | --- | --- | --- |
| Velopack (`vpk` + `velopack` crate) | Yes (`%LocalAppData%`) | Built in, separate `Update.exe` | Yes | `--signTemplate`, Azure Trusted Signing options [U: flag names] | Needs .NET `vpk` tool in CI |
| cargo-dist (MSI via WiX v3, shell/PowerShell installers) | MSI is usually per-machine | `axoupdater`, aimed at CLI tools | No | Partial | Strong for CLIs; GUI shortcuts and per-user installs are weak [I] |
| cargo-packager (NSIS, WiX, AppImage, deb, dmg) + its updater | NSIS can be per-user | Yes (Tauri-style) | No | Yes | One tool for all formats; smaller community, last release 2025-11 |
| NSIS or Inno Setup + `self_update` | Yes | Binary swap from GitHub releases | No | Manual | Scripts to maintain; `self_update` replaces a running exe in place |
| MSIX | Yes | Store or App Installer | Yes | Required | Packaging identity and sandbox quirks with global hooks; defer |
| Portable zip | Yes | None | No | Sign the exe | Always ship as a fallback |

- **winget**: manifests can point at any signed installer or zip; submit after the first stable signed release [I].
- **Recommendation**: Velopack for both Windows and the Linux AppImage, because (a) its updater is a separate binary, which addresses Scalpel's self-bricking failure, (b) per-user installs fit an overlay that never needs admin rights, and (c) deltas matter once the binary carries art assets. Keep a portable zip and the distro packages alongside. The cost is a .NET tool in the release job and Velopack-specific startup hooks (`VelopackApp::build().run()` first thing in `main`).

**Code signing**

- **SignPath Foundation** gives free certificates to open-source projects that use an OSI license, publish source, build in CI, use MFA, and contain no proprietary components; the certificate is issued to SignPath Foundation, which becomes the publisher, and releases must carry an attribution line ([signpath.org/terms](https://signpath.org/terms), [SignPath OSS](https://signpath.io/product/open-source)) [V]. **It requires a public repository**, so it is unavailable while Sift is private. One third-party guide mentions "no dual-licensing"; MIT OR Apache-2.0 is a permissive dual license, which probably satisfies the rule, but confirm with SignPath [U].
- **Azure Artifact Signing (formerly Trusted Signing)**: public-trust certificates for organizations in the US, Canada, EU and UK, and for individuals only in the US and Canada; Microsoft Q&A threads from 2026 report individual onboarding paused ([product page](https://azure.microsoft.com/en-us/products/artifact-signing), [Q&A](https://learn.microsoft.com/en-us/answers/questions/5810735/cant-create-a-new-trusted-signing-individual-ident)) [V for stated eligibility, U for current pause and price]. Eligibility depends on the maintainer's legal status and country, which is the user's to determine.
- Without signing, SmartScreen warns on first runs and Defender may flag an unsigned app that hooks input and draws over games. Treat signing as a prerequisite for a public Windows release.
- **Linux**: publish `SHA256SUMS` signed with minisign or Sigstore cosign, and GitHub artifact attestations when the repo is public [U: attestations for private repos depend on plan].

**Reproducibility** [I]: `--locked`, the pinned toolchain, `SOURCE_DATE_EPOCH` from the tag commit, `--remap-path-prefix` (or `trim-paths` when stable), and container builds by digest make builds repeatable; bit-for-bit reproducibility across machines is a stretch goal, not a gate. `cargo-auditable` embeds the dependency list for later `cargo audit bin`.

**cargo-dist feasibility**: active (0.34.0 released 2026-11-02 [V]) and excellent for tag-driven GitHub Releases, checksums and shell installers, but its installers and `axoupdater` are built for CLI tools [I]. It could still generate the release workflow skeleton and host checksums while Velopack does the Windows and AppImage packages; that hybrid adds two release systems for one benefit, so it is not recommended.

### 2.14 Developer tooling

- **macOS dev loop**: the shared UI runs in a regular iced window (`cargo run -p sift -- --windowed`), with bacon 3.27.0 [V] for continuous check and test, `.bacon.toml` jobs for `clippy-linux` and `clippy-windows` cross targets, and the stub-pkg-config approach for the Linux target (section 2.10).
- **Cross-checking**: `just check-windows` (needs only `rustup target add x86_64-pc-windows-msvc`, recorded in `rust-toolchain.toml` `targets = [...]`), `just check-linux` (stub `.pc` files under `ci/pkgconfig-stubs/` plus `PKG_CONFIG_ALLOW_CROSS=1`), `just check-all`. cargo-xwin 0.25.0 [V] is only needed if a dependency compiles C for Windows; add it to `mise.toml` then.
- **Podman image for ghost and CI**: `ci/Containerfile` based on `debian:trixie` (matches ghost and has Sway 1.10.1 and Weston 14 [V]) for dev and tests, and a second stage or file on `debian:bookworm` for release builds with the older glibc. Rust comes from rustup inside the image, pinned by `rust-toolchain.toml`. `just container-build`, `just container-test`, `just container-shell` wrap `podman run --rm --userns=keep-id -v "$PWD":/src:Z -v sift-cargo:/usr/local/cargo/registry`. The apt package list lives in one file (`ci/apt-packages.txt`) used by the Containerfile, the GitHub workflow and the README, so the three cannot drift [I].
- **Pre-commit hooks**: keep them light: `cargo fmt --check` and `typos` on staged files, installed by `just hooks` writing `.git/hooks/pre-commit`. Clippy and tests stay in `just check` and CI; a full-suite hook (Scalpel's `.husky/pre-commit`) is too slow for this graph. lefthook or pre-commit frameworks add a dependency for no gain at this size [I].
- **xtask**: a `xtask` workspace member (run via `cargo xtask`, aliased in `.cargo/config.toml`) for: generating design tokens (R9) into Rust constants, generating game data tables (R7: stats, bases, mods) from pinned upstream sources, recording trade cassettes, and checking that generated files are current (`cargo xtask codegen --check` in CI). Prefer xtask over `build.rs` for anything that touches the network or large inputs, so normal builds stay offline and fast. Generated files are committed with a header and `#[allow(...)]` attributes because the strict lint set will reject typical generated code.
- **Diagnostic bundle**: `sift diagnose [--output path]` writes a zip (`zip` 9.10.0, MIT [V]) with: version, commit, build profile and features; OS, kernel, session type, compositor and version; a capability probe like electron-overlay-window's `ready` message (layer-shell version, foreign-toplevel, data-control, virtual keyboard, uinput writable, portal availability); monitors, scales and the wgpu adapter info; the last N log files from `tracing-appender` 0.2.6 [V]; recent panic reports; config with secrets redacted (`POESESSID`, OAuth tokens, account names). The bundle ID goes into gate evidence and bug reports. Never upload automatically.
- **In-app inspector**: a Sift `dev-tools` Cargo feature enabling iced's `debug` (and optionally `time-travel` and `tester`) plus a Sift overlay panel showing input regions, the tracked game rect, focus state, frame timings and the R8 ring-buffer trace. Off in release builds, compiled in CI by a `cargo hack --each-feature` weekly job.

### 2.15 Runtime budget estimates

Inference from R8's measurements (clean thin-LTO release build of the trimmed graph in 20.6 s on an Apple Silicon Mac) and typical runner performance; treat as order-of-magnitude [I]:

| Job | Runner | Cold | Warm (rust-cache) |
| --- | --- | --- | --- |
| fmt + typos + actionlint + deny | ubuntu, no compile | 1 min | 1 min |
| clippy + test + doctest + doc (one job, one build) | ubuntu 2-core (private) | 8 to 12 min | 3 to 5 min |
| same | ubuntu 4-core (public) | 5 to 7 min | 2 to 3 min |
| clippy + test (shared crates) | windows-2025 | 12 to 18 min | 5 to 8 min |
| clippy + test (shared crates) | macos-15 | 6 to 9 min | 3 to 4 min |
| container compositor integration | ubuntu | 10 to 14 min (image pull or build plus compile) | 4 to 6 min |
| fuzz (nightly, 3 targets x 5 min) | ubuntu | 20 min | 17 min |
| coverage | ubuntu | 12 min | 7 min |
| gungraun benchmarks | ubuntu | 10 min | 6 min |

PR gate target: under 10 minutes wall clock warm, under 20 minutes cold. Private-repo cost per PR push with the full OS matrix is roughly 15 Linux minutes plus 7 Windows minutes plus 4 macOS minutes, about $0.09 + $0.07 + $0.25 = $0.41 at the 2026 list prices above, of which macOS is 60 percent. A $12 monthly allowance covers about 30 such pushes, which is why macOS should not run on every PR while the repo is private.

---

## 3. Recommendations

### 3.1 Test pyramid

| Layer | Share of tests | Tools | Runs on | What it covers |
| --- | --- | --- | --- | --- |
| L1 unit and property | ~70% | nextest, proptest, insta, doctests | every OS, every PR | parsers, matchers, rate limiter state machine, settings, layout math, coordinate conversion, game-context handling |
| L2 fixtures and replay | ~15% | golden clipboard and IPC fixtures, insta, wiremock cassettes | every OS, every PR | item parse against real captures, filter round-trip, trade client end to end, detector logic on recorded event streams |
| L3 UI | ~8% | `iced_test` Simulator; Sift golden harness (tiny-skia exact everywhere, wgpu + lavapipe tolerant on Linux) | every PR | interaction flows, focus requests, design-system rendering at 1.0, 1.25, 1.5, 2.0 |
| L4 platform integration | ~5% | container with headless Sway, Xvfb + EWMH WM, lavapipe; Windows runner; `sift-fake-game` | PRs touching platform crates, plus main and nightly | detection, geometry, layer-surface creation, input regions, scale changes, clipboard, XTest, Win32 hooks |
| L5 fuzz and canaries | continuous | cargo-fuzz (nightly), fresh-resolve and beta canaries | scheduled | crash freedom, dependency drift |
| L6 manual gates | per PLAN gate | evidence issue form, diagnostic bundle | user, live PoE1 and PoE2 | everything L4 cannot fake: Wine/Proton grabs, real compositors, GPUs, game behavior |

Alternatives considered: (a) Playwright-style end-to-end on a real desktop (Scalpel's approach): no equivalent for native iced, and live game behavior cannot be automated anyway; (b) bolero for unified fuzz and property tests: viable, slightly heavier, chosen against for now; (c) `iced_test` snapshots as the visual gate: rejected for the reasons in 2.6; (d) httpmock with built-in recording: acceptable, wiremock chosen for ecosystem fit with Sift-owned cassettes as the hedge.

### 3.2 CI workflow design

Triggers: `pull_request`, `push` to `main`, `merge_group` (if a merge queue is used), `schedule` (nightly 03:00 UTC and weekly), `workflow_dispatch`. Keep `concurrency` with `cancel-in-progress` (`.github/workflows/ci.yml:8-10`). Workflow env: `CARGO_TERM_COLOR=always`, `CARGO_INCREMENTAL=0`, `RUST_BACKTRACE=1`, `INSTA_UPDATE=no`. Every job installs tools through `jdx/mise-action` and runs a just recipe, preserving the starter convention.

| Job | Trigger | Runner | Recipe | Required |
| --- | --- | --- | --- | --- |
| `lint-fast` | PR, main | ubuntu-24.04 | `just fmt-check typos actionlint` | yes |
| `deny` | PR, main, weekly | ubuntu-24.04 | cargo-deny-action (advisories, licenses, bans, sources) | yes (advisories job non-blocking on schedule) |
| `check-linux` | PR, main | ubuntu-24.04 | `just clippy test test-doc doc` in one job, one build | yes |
| `check-windows` | PR, main | windows-2025 | `just clippy test` | yes |
| `check-macos` | main, weekly, PR label `macos` (every PR once public) | macos-15 | `just clippy test` | no while private |
| `ui-goldens` | PR, main | ubuntu-24.04 + mesa-vulkan-drivers | `just goldens-check` | yes |
| `integration-linux` | PR with path filter on platform crates, main, nightly | ubuntu-24.04, container image | `just container-test` (Sway, Xvfb) | yes when triggered |
| `integration-windows` | same path filter, main, nightly | windows-2025 | `just test-integration` | yes when triggered |
| `codegen-check` | PR, main | ubuntu-24.04 | `cargo xtask codegen --check` | yes |
| `pr-title` | PR | ubuntu-24.04 | semantic PR title action | yes |
| `ci-ok` | always | ubuntu-24.04 | fails if any needed job failed or was cancelled (skipped allowed for path-filtered jobs) | **the only required check** |
| `fuzz` | nightly | ubuntu-24.04 | `just fuzz-ci` (each target 5 min, corpus cached) | no; opens an issue on crash |
| `coverage` | main, weekly | ubuntu-24.04 | `just cov` | no |
| `bench` | main, nightly, PR label `perf` | ubuntu-24.04 | `just bench-ci` (gungraun + compare) | no (comment) |
| `canary-fresh` | weekly | ubuntu-24.04 | `cargo update && just clippy test` | no; opens an issue |
| `canary-beta` | weekly | ubuntu-24.04 | `RUSTUP_TOOLCHAIN=beta just clippy test` | no |
| `hack` | weekly | ubuntu-24.04 | `cargo hack check --each-feature --workspace` | no |
| `unused-deps` | weekly | ubuntu-24.04 | `cargo shear` | no |

Caching: `Swatinem/rust-cache@v2` with `shared-key` per OS and job kind, `save-if: ${{ github.ref == 'refs/heads/main' }}` so PRs read but do not thrash the 10 GB repository cache. sccache with the GitHub Actions cache backend was considered: it helps when many jobs compile the same crates with different flags, but rust-cache's target-directory caching is simpler and sufficient for four to five compiling jobs; revisit if the matrix grows. On ghost, sccache with a local disk cache can speed container builds [I].

Container image for `integration-linux`: built by a separate workflow on changes to `ci/Containerfile` and pushed to GHCR, referenced by digest. Until publishing is authorized, build it in-job with layer caching (slower, no registry writes).

Alternatives: keeping the per-recipe matrix (rejected: compiles the graph per recipe); a self-hosted runner on ghost (rejected for now: no GPU or input devices, so no capability gain over hosted runners, and self-hosted runners are unsafe on public repos with fork PRs); macOS on every PR (rejected while private for cost; adopt when public because the shared UI is developed on macOS).

### 3.3 Packaging matrix

| Platform | Format | Tool | Update path | Priority | Notes |
| --- | --- | --- | --- | --- | --- |
| Windows x64 | Per-user installer (Setup.exe) | Velopack | Velopack deltas | P0 at thread 18 | Sign before public release |
| Windows x64 | Portable zip | release workflow | manual | P0 | Same signed exe |
| Windows | winget manifest | winget-create | winget | P1 after first stable | Points at Velopack installer |
| Windows arm64 | Installer + zip | Velopack | Velopack | P2 | `windows-11-arm` runners exist |
| Windows | MSI | cargo-wix (WiX v3) | none | Not planned | Per-machine; only if enterprise users ask |
| Windows | MSIX | MSIX tooling | Store | Deferred | Identity and sandbox quirks with hooks |
| Linux x64 | AppImage | Velopack (`vpk pack`) | Velopack | P0 | Build on bookworm or 22.04 base |
| Linux x64 | .deb | cargo-deb | apt (manual repo later) | P1 | Updater disabled |
| Linux x64 | .rpm | cargo-generate-rpm | dnf | P1 | Updater disabled |
| Linux | AUR `sift-bin`, later `sift` | PKGBUILD + deploy action | pacman/AUR helper | P1 | Mirrors Scalpel's flow |
| Linux | Nix flake | crane | nix | P3 | Community-maintained |
| Linux | Flatpak | flatpak-builder | Flathub | Deferred | Sandbox conflicts (2.13) |
| macOS | dmg / app bundle | cargo-packager or Velopack | Velopack | Deferred | Keep the release workflow OS-parametric |

### 3.4 Developer tooling plan

`mise.toml` additions (pin exact versions, keep `mise.lock`): `cargo-deny` 0.22.3, `cargo-shear` 1.14.1, `cargo-insta` (match insta 1.49), `cargo-llvm-cov` 0.9.4, `cargo-hack` 0.6.48, `typos` (typos-cli 1.53.0), `actionlint` 1.7.12, later `cargo-fuzz` 0.13.2, `cargo-xwin` 0.25.0 only if needed, `vpk` and `cargo-deb`/`cargo-generate-rpm` in the release phase. Bump nextest to 0.9.154 and bacon to 3.27.0. [V for versions]

just recipes to add (names indicative): `check-windows`, `check-linux`, `check-all`, `test-doc`, `test-integration`, `goldens-check`, `goldens-update`, `insta-review`, `deny`, `typos`, `actionlint`, `cov`, `fuzz TARGET`, `fuzz-ci`, `bench`, `bench-ci`, `container-build`, `container-test`, `container-shell`, `hooks`, `codegen`, `codegen-check`, `record-trade` (manual, live), `diag`, `package-linux`, `package-windows`. `ci` becomes the exact set the PR gate runs locally.

### 3.5 Prioritized repo changes

Ordered by dependency and value; most belong in PLAN thread 01 (workspace scaffold) [I]:

1. **Workspace conversion**: root `Cargo.toml` with `[workspace]`, `resolver = "3"`, `members = ["crates/*", "xtask"]`, `[workspace.package]` (edition, license, repository, `rust-version = "1.100"`), `[workspace.dependencies]`, and the current lint table moved to `[workspace.lints.clippy]` with `lints.workspace = true` in each member. Add `[workspace.lints.rust] unsafe_op_in_unsafe_fn = "deny"` and a documented policy for platform crates that need `unsafe`. Add `[workspace.lints.cargo] unused_dependencies = "deny"` [U: inheritance syntax].
2. **Commit to `--locked` and pin the Wayland crate family in `Cargo.lock`** (`winit-core` and `winit-common` at 0.31.0-beta.2 if `iced_layershell` 0.19.1 stays), with a comment in `deny.toml` or `Cargo.toml` explaining why, and the weekly fresh-resolve canary.
3. **`deny.toml`** with the policy in 2.11; replace the `audit` job with cargo-deny.
4. **CI rewrite** per 3.2: per-OS Clippy and tests, one build per job, doctests, `ci-ok` aggregator, SHA-pinned actions, rust-cache `save-if`, path filters for integration jobs.
5. **`.config/nextest.toml`**: `default` and `ci` profiles (`retries = 0` locally, 1 for integration tests only, `slow-timeout = { period = "60s", terminate-after = 2 }`, JUnit output, a `test-group` with `max-threads = 1` for compositor tests). Fix `--no-tests=warn` to `fail` once tests exist.
6. **`rust-toolchain.toml`**: bump to 1.100.1, add `targets = ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc"]` and `llvm-tools` (for coverage).
7. **`clippy.toml` and test lint relief** for arithmetic and casts in tests, benches and fixtures (2.3).
8. **`typos.toml`** (PoE vocabulary: affix names, "Exalted", base types) and `actionlint` in CI.
9. **`ci/Containerfile`, `ci/apt-packages.txt`, `ci/pkgconfig-stubs/`** and the container recipes.
10. **Renovate config** (`renovate.json5`) with the grouping in 2.12; enable after the workspace lands to avoid churn.
11. **`.github/ISSUE_TEMPLATE/gate-evidence.yml`** and `bug-report.yml` asking for a diagnostic bundle.
12. **`xtask`** skeleton with `codegen --check`.
13. **README and `cliff.toml:54` cleanup** (remove the reference to a nonexistent `publish.yml`, or create the release workflow when thread 18 starts).
14. **Release workflow** (`release.yml`, tag-driven, unsigned artifacts first, Velopack packaging, update smoke test) at PLAN thread 18, publishing only when authorized.

---

## 4. Risks and unknowns

| ID | Risk | Likelihood | Impact | How to retire |
| --- | --- | --- | --- | --- |
| R-1 | `iced_layershell` 0.19.1 fails on fresh resolve (winit-core/winit-common beta.3 to beta.5 break `iced_exdevtools` 0.19.1); upstream renamed to `iced_exwlshell` 0.21.4 which requires `winit-core ^0.31.0-beta.3` | Certain today (V) | High: any `cargo update` breaks the Linux build | Pin beta.2 in `Cargo.lock`; R3/R6 decide between pinning 0.19.1 and moving to `iced_exwlshell` 0.21.4 after testing it on a fresh resolve; weekly canary |
| R-2 | tiny-skia goldens differ between macOS aarch64 and Linux x86_64 | Medium | Medium: per-OS goldens or Linux-only structure tests | PoC-2 |
| R-3 | lavapipe nondeterminism or hangs make wgpu goldens flaky | Medium | Medium | Tolerant diff, pinned Mesa via container digest, quarantine via nextest test group, PoC-2 |
| R-4 | Private-repo CI cost forces thin coverage, especially macOS and Windows | High while private | Medium | Decide on public visibility; path filters; macOS on main and weekly |
| R-5 | No code-signing route (SignPath needs a public repo; Azure individual eligibility limited to US/Canada and reportedly paused) | Medium | High for Windows adoption (SmartScreen, Defender) | User decides visibility and checks Azure eligibility; budget for an OV certificate as fallback |
| R-6 | Velopack Linux is AppImage only, and its updater conventions (hooks, channel layout) are untested with a Rust GUI that owns global input hooks | Medium | Medium | PoC-5: N to N+1 update on Windows runner and in the container |
| R-7 | Headless Sway differs from real compositors (KWin is the top priority per R3) so container tests give false confidence | High | Medium | Treat L4 as contract tests only; add `kwin_wayland --virtual` if feasible [U]; keep L6 gates |
| R-8 | Strict lint set plus toolchain bumps cause frequent red builds | Medium | Low | Beta canary, Renovate toolchain PRs isolated, test lint relief |
| R-9 | GitHub runner image rotations (VS 2026 on windows-2025, macOS 26) break builds | Medium | Low to medium | Pin labels; Renovate-style awareness via the GitHub changelog |
| R-10 | Fixture licensing: third-party filters or Scalpel-derived data committed by mistake | Low | High (license contamination) | Fixture provenance sidecars; review rule: no file from the Scalpel checkout; check NeverSink license |
| R-11 | Trade API shape changes in the field (as in Scalpel `40e778e`) | High over time | High | Provenance-dated cassettes, fail-soft parsing, manual live-schema canary (R7 to approve) |
| R-12 | Windows hosted runners may not deliver WinEvent hooks or foreground changes reliably | Medium | Medium | PoC-4 |
| R-13 | `[workspace.lints.cargo]` inheritance or the `unused_dependencies` lint behaves differently than documented on 1.100 | Low | Low | Verify while doing repo change 1 |

---

## 5. Proof-of-concept candidates

| PoC | Scope | Success criteria | Platform |
| --- | --- | --- | --- |
| PoC-1: Cross-target lint loop | Workspace skeleton with a Linux-only crate (layershell, x11rb), a Windows-only crate (windows-rs) and shared crates; `just check-all` with stub pkg-config | `just check-all` passes on macOS in under 60 s warm; the same recipes pass natively on ubuntu and windows runners; a deliberate lint error in each cfg branch is caught | macOS, then CI |
| PoC-2: Golden harness | Render 5 design-system widgets and 1 screen at 4 scale factors, tiny-skia exact and wgpu tolerant; missing-golden guard | tiny-skia hashes identical across 3 macOS runs and 3 Linux CI runs (answers R-2); lavapipe diffs under threshold across 10 CI runs; deleting a golden fails CI | macOS + Linux CI (+ ghost container) |
| PoC-3: Compositor contract tests | Containerfile; nextest test that starts headless Sway, launches `sift-fake-game` and a minimal layer-shell surface, asserts geometry via Sway IPC, empty input region, scale change to 1.5, and X11 tracking under Xvfb + openbox | Green in GitHub Actions and in rootless Podman on ghost; under 6 min warm; no host packages needed on ghost | Linux (CI, ghost, macOS Podman) |
| PoC-4: Windows runner hooks | `sift-fake-game` Win32 window plus a tracker test using `SetWinEventHook` for foreground and location changes; layered transparent window hit-testing | Events observed within 500 ms on `windows-2025` in 20 consecutive runs | Windows CI |
| PoC-5: Velopack round trip | Package v0.0.1 and v0.0.2 of a hello-iced app with `vpk`; install v1 per-user; serve v2 from a local HTTP server; update and relaunch | Update applies, app relaunches as v2, staging cleaned, rollback documented; also an AppImage update in the container | Windows CI, Linux container |
| PoC-6: Fuzz plus property harness | `fuzz_item_text` and `fuzz_filter` bodies in the library, stable proptest callers, cargo-fuzz wrappers, nightly job with cached corpus | Stable CI exercises the harness; nightly job runs 5 min per target and uploads crashes; strict lints satisfied | macOS (proptest), Linux CI (fuzz) |
| PoC-7: Trade cassette replay | wiremock-backed tests for search, fetch, 429 with `Retry-After`, Cloudflare challenge page, edge block; sanitizer for recorded cassettes | All classes covered without network; sanitizer removes cookies and account names (asserted by test) | macOS |

---

## 6. Platform verification matrix

| Item | macOS now | Linux (CI runner or ghost container) | Linux live seat (ghost) | Windows |
| --- | --- | --- | --- | --- |
| Shared crates: unit, property, insta, fixtures, trade replay | Yes | Yes | n/a | Yes (CI) |
| Doctests, docs, cargo-deny, typos, actionlint | Yes | Yes | n/a | n/a |
| Clippy of Windows cfg code | Yes (`--target x86_64-pc-windows-msvc`, verified) | Yes (cross) | n/a | Yes (native CI) |
| Clippy of Linux cfg code | Yes with stub `xkbcommon.pc` (verified) | Yes (native) | n/a | n/a |
| Linking Windows binary | Yes for the tested graph (verified); cargo-xwin if C deps appear | Possible with cargo-xwin | n/a | Yes |
| `iced_test` Simulator tests | Yes (verified, wgpu/Metal and tiny-skia) | Yes (tiny-skia; wgpu on lavapipe) | n/a | Yes (WARP or tiny-skia) |
| Appearance goldens (wgpu) | Local preview only, not authoritative | Yes, authoritative (lavapipe) | n/a | Optional (WARP) |
| Headless Sway layer-shell and IPC tests | Yes via Podman container (verified probe) | Yes (container) | n/a | n/a |
| X11 tests under Xvfb | Yes via Podman | Yes | n/a | n/a |
| KWin, Hyprland, niri behavior | No | Partial at best (`kwin_wayland --virtual` [U]) | Yes, manual | n/a |
| Wine/Proton game interaction | No | No | Yes, manual gate | n/a |
| Win32 tracking, click-through, focus | No | No | n/a | CI (PoC-4) plus manual gate when a Windows machine exists |
| DPI and multi-monitor | Layout math only | Scale via Sway IPC | Yes, manual | Manual |
| AppImage, .deb, .rpm build | Via Podman (arm64 only locally; x86_64 in CI) | Yes | Install smoke test | n/a |
| Windows installer, update round trip | No | `vpk` cross-pack [U] | n/a | Yes (CI, PoC-5) |
| Code signing | n/a | n/a | n/a | Requires certificate decision |
| Live PoE1 and PoE2 gates | No | No | Yes | Yes when hardware exists |

---

## 7. Cross-track implications

- **R2 (iced integration)**: UI must be testable outside any shell: views as pure functions of state plus a test `Program` wrapper, because `iced_layershell` replaces iced's winit shell. Embedded fonts only, so goldens are deterministic. Tiny-skia stays a dev-dependency for structure goldens.
- **R3 (Wayland)**: R3 recommends keeping `iced_layershell` 0.19.1; R10 found it cannot be freshly resolved without pinning `winit-core`/`winit-common` 0.31.0-beta.2, and that upstream now publishes `iced_exwlshell` 0.21.4. R3 should re-evaluate. Headless Sway in a container is a verified harness for layer-shell contract tests; KWin needs another route. R3's GPL IPC crate findings go into `deny.toml` bans.
- **R4 (X11/Wine)**: Xvfb plus an EWMH window manager in the container covers X11 tracking and XTest; Wine pointer grabs remain manual. The electron-overlay-window fault-injection technique maps to a Rust connection trait.
- **R5 (Windows)**: `cargo clippy --target x86_64-pc-windows-msvc` works from macOS; WARP gives wgpu rendering on hosted runners; Velopack per-user install and signing decisions affect how hooks and SmartScreen behave.
- **R6 (workspace)**: crate boundaries should separate pure crates (parse, trade, filter, data, layout) from platform and UI crates so L1 and L2 tests and gungraun benches build without GPU or windowing deps; add `sift-fixtures`, `sift-ui-test`, `sift-fake-game` (test-only) and `xtask` members; one owner for `Cargo.lock` (PLAN already says so).
- **R7 (data and trade)**: cassette format, sanitization and the live-schema canary need R7's API policy decisions (user agent, rate limits, OAuth vs session id). Game data generation belongs in xtask, offline in normal builds.
- **R8 (performance)**: R10 wires R8's gungraun, dhat and binary-size checks into the `bench` job and release workflow, and keeps split debug info as release artifacts.
- **R9 (design system)**: design tokens generated by xtask; golden harness renders the component catalogue for both PoE1 and PoE2 themes at 4 scale factors; textured panels and custom shaders make wgpu appearance goldens necessary.
- **R1 (Scalpel inventory)**: AGPL fixtures and data must never enter the repo; cargo-deny cannot catch copied files, so fixture provenance sidecars and review are the control.

---

## 8. Sources

Local files (read-only):

- Sift: `Cargo.toml`, `justfile`, `mise.toml`, `mise.lock`, `.github/workflows/ci.yml`, `cliff.toml`, `rust-toolchain.toml`, `clippy.toml`, `docs/PLAN.md`, `docs/research/01-scalpel-inventory.md`, `docs/research/03-wayland-layer-shell.md`, `docs/research/08-performance.md`.
- Scalpel (AGPL-3.0, read only): `FORK.md`, `package.json`, `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `bricked-releases.json`, `scripts/update-smoke.mjs`, `vitest.config.ts`, `playwright.electron.config.ts`, `.husky/pre-commit`, `tests/e2e/`, commits `d90c964`, `ce90a76`, `0f1e635`, `40e778e`, `a42145f`.
- electron-overlay-window (MIT): `FORK.md`, `DEVELOPING.md`, `.github/workflows/ci.yml`, `scripts/test-linux-tracker.mjs`, `scripts/test-linux-tracker.c`, `src/lib/wayland/README.md`.
- Crate sources from the local Cargo registry: `iced_test-0.14.0/src/{lib.rs,simulator.rs,emulator.rs}`, `iced_renderer-0.14.0/src/fallback.rs`, `iced_wgpu-0.14.0/src/lib.rs`, `iced-0.14.0/Cargo.toml`, `smithay-client-toolkit-0.20.0/build.rs`, `iced_exdevtools-0.19.1/Cargo.toml`.

Experiments (throwaway, `/private/tmp/sift-research-r10/`): `itest/` (iced_test on macOS), `xcheck/` (cross-target Clippy, fresh-resolve failure and beta.2 pin, cargo-deny license listing), `compositor/probe.sh` (headless Sway, Weston, Xvfb, lavapipe in `debian:trixie` under rootless Podman).

Registries and APIs:

- crates.io API, queried 2026-12-21, for every crate version and license cited (for example `https://crates.io/api/v1/crates/iced_test`, `/winit-core/versions`, `/iced_exwlshell`, `/dssim-core`).
- Rust stable channel manifest: https://static.rust-lang.org/dist/channel-rust-stable.toml
- GitHub releases via `gh api repos/<owner>/<repo>/releases/latest` for Swatinem/rust-cache, jdx/mise-action, taiki-e/install-action, EmbarkStudios/cargo-deny-action, actions/checkout, rhysd/actionlint, amannn/action-semantic-pull-request, axodotdev/cargo-dist, velopack/velopack, mozilla/sccache, CodSpeedHQ/action, bencherdev/bencher, waycrate/exwlshelleventloop.

Web:

- GitHub-hosted runners reference: https://docs.github.com/actions/reference/github-hosted-runners-reference
- Runner image migrations: https://github.blog/changelog/2026-05-14-github-actions-upcoming-image-migrations
- Windows 11 arm64 VS2026 image: https://github.blog/changelog/2026-08-20-windows-11-arm64-vs2026-image-generally-available
- macOS 15 and Windows 2025 GA: https://github.blog/changelog/2025-04-10-github-actions-macos-15-and-windows-2025-images-are-now-generally-available
- Actions billing: https://docs.github.com/en/billing/concepts/product-billing/github-actions
- 2026 Actions pricing changes: https://resources.github.com/actions/2026-pricing-changes-for-github-actions/
- Self-hosted charge postponement: https://github.blog/changelog/2025-12-16-coming-soon-simpler-pricing-and-a-better-experience-for-github-actions/
- Secondary report on 2026 allowances: https://dev.to/kalemi/github-actions-pricing-changes-in-2026-4g0j
- Cargo lints reference: https://doc.rust-lang.org/cargo/reference/lints.html
- Renovate managers: https://docs.renovatebot.com/modules/manager/cargo/, https://docs.renovatebot.com/modules/manager/mise/, https://docs.renovatebot.com/modules/manager/rust-toolchain/
- Dependabot Rust toolchain support: https://github.blog/changelog/2025-08-19-dependabot-now-supports-rust-toolchain-updates/
- Dependabot ecosystems: https://docs.github.com/en/code-security/reference/supply-chain-security/supported-ecosystems-and-repositories
- wgpu repository and testing notes: https://github.com/gfx-rs/wgpu
- Velopack Linux packaging: https://docs.velopack.io/packaging/operating-systems/linux, https://docs.velopack.io/reference/cli/content/vpk-linux, https://docs.rs/velopack
- cargo-dist changelog and releases: https://axodotdev.github.io/cargo-dist/changelog, https://github.com/axodotdev/cargo-dist/releases
- cargo-xwin: https://docs.rs/crate/cargo-xwin/latest
- Flatpak sandbox permissions: https://docs.flatpak.org/en/latest/sandbox-permissions.html
- Flatpak device access discussion: https://github.com/flatpak/flatpak/issues/5459, https://discourse.flathub.org/t/support-for-device-input/6645
- SignPath Foundation terms and OSS program: https://signpath.org/terms, https://signpath.org/, https://signpath.io/product/open-source
- Azure Artifact Signing: https://azure.microsoft.com/en-us/products/artifact-signing, https://learn.microsoft.com/azure/artifact-signing/quickstart
- Azure individual eligibility threads: https://learn.microsoft.com/en-us/answers/questions/5810735/cant-create-a-new-trusted-signing-individual-ident, https://learn.microsoft.com/en-us/answers/questions/2243504/trusted-signing-for-other-countries
