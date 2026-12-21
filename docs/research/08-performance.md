# R8: Performance Architecture and Benchmarking Strategy

**Track:** R8 (Performance architecture and benchmarking)
**Date:** 2026-12-21
**Baseline toolchain:** Rust `1.100.0`, Edition 2024 (`rust-toolchain.toml`)
**Target scope:** Always-running native overlay for Path of Exile 1 and 2 on Linux (X11/XWayland, Wayland `wlr-layer-shell`) and Windows, developed on macOS.

---

## 1. Summary

- **Adopt a two-tier daemon + overlay lifecycle.** Keep `iced::daemon` running with zero open windows when no game is detected so `iced_winit` drops `compositor = None`, releasing the `wgpu::Device`, swapchain, and GPU atlases (measured on macOS: `9.86 MiB` physical footprint and `0.005%` CPU vs `131.8 MiB` with an open window). While PoE is running, keep a single overlay surface alive and toggle visibility / input regions rather than destroying the `wgpu::Device` between hotkeys.
- **Keep idle redraws strictly at zero and quarantine background ticks from `iced::update`.** `iced_winit 0.14.1` sleeps on `ControlFlow::Wait`, achieving `0.019%` median CPU and `0` idle redraws over 30 s on macOS, but any `Message` emitted into `update()` rebuilds every open window's view tree and requests a redraw. Background tasks (trade polling, `Client.txt` tailing, bounds tracking, plugins) must filter no-op changes off the UI thread and never emit heartbeat messages.
- **Restrict continuous `window::frames()` animations to short, self-canceling transitions.** Measured 120 Hz animation in `iced 0.14.0` consumed `15.84%` median CPU of one core (830x idle) and expanded physical footprint by `+167 MiB` (`298.6 MiB` vs `131.8 MiB`). Auto-unsubscribe immediately when transitions settle, and throttle low-priority spinners to 30 to 60 Hz.
- **Stay on `PresentMode::AutoVsync` (`FifoRelaxed` -> `Fifo`), prefer a single overlay window, and budget uncompressed RGBA8 atlas VRAM explicitly.** `iced_wgpu 0.14.0` uses `desired_maximum_frame_latency: 1`, allocates `2048x2048` RGBA8 atlas layers (`16 MiB` each, never shrunk), creates a separate texture per async-loaded image, and duplicates `image::Cache` per window. Pack UI art into pre-sized atlases or `Handle::from_rgba` sprites, pin recurring textures with `image::allocate`, and test `PowerPreference::LowPower` and DX12 vs Vulkan on Windows.
- **Replace Scalpel's O(N) regex stat scan with an O(1) normalized-skeleton `FxHashMap` plus `aho-corasick` / `regex-automata` fallback.** Measured on 12,000 stat templates (7 mods), normalized-skeleton lookup takes `0.250 us` median (`0.425 ms` index build) vs `168.5 us` (`925 ms` compile) for a linear Rust regex scan, and avoids multi-millisecond JS RegExp loops.
- **Use zero-copy borrowing for item/filter parsing and `postcard` (or `rkyv` with `bytecheck`) for local game data.** Measured on macOS: 509 B item parse takes `0.333 us` p50; a 1.94 MB (63,646-line) NeverSink-scale filter parses in `1.93 ms` p50 and atomic-saves in `0.53 ms` p50; 12,000 stat records load in `0.087 ms` (`rkyv::access` safe validation) or `0.320 ms` (`postcard`, 38% smaller than JSON) vs `1.03 ms` (`serde_json`).
- **Standardize benchmarking on `divan 0.1.21` (local wall-clock + allocation counts) and `gungraun 0.20.1` (deterministic instruction-count CI regressions), paired with `dhat 0.3.3` release allocation-budget tests.** Use CodSpeed or `gungraun` in GitHub Actions so shared-runner timing jitter does not drown real regressions.
- **Instrument hot paths with `tracing` spans plus a zero-allocation ring-buffer layer feeding an in-app diagnostics panel.** Keep `tracing-tracy 0.12.0` behind an opt-in Cargo feature (`tracy`), use `samply` as the default cross-OS sampling profiler, and reserve Tracy / `perf`+Hotspot / WPA / Superluminal for frame-pacing and GPU contention investigations.
- **Trim `iced` default features and ship `release` with thin LTO, `codegen-units = 1`, `panic = "unwind"`, and split/stripped symbols.** Dropping unused `tiny-skia` and `image` codecs (notably `rav1e` AV1 encoder) cuts the dependency graph from 468 to 314 crates and shrinks the stripped thin-LTO binary from `10.06 MB` to `7.77 MB` (`7.41 MiB`) while cutting clean release build time by 3x (`20.6 s` vs `60.8 s`) compared to Scalpel's `118.1 MB` AppImage and `87.9 MB` Windows installer.
- **Keep `panic = "unwind"` for plugin and OS-hook teardown safety, and defer `mimalloc` until Linux/Windows RSS and tail-latency profiles prove a net win.** Unwinding protects global hotkey/grab cleanup and isolates worker panics; `mimalloc` can inflate idle RSS via thread-local heap retention in bursty GUI apps.

---

## 2. Findings

### 2.1 Performance Budgets and Scalpel Baseline

An overlay runs alongside Path of Exile 1 or 2 for multi-hour sessions on the same CPU, GPU, and RAM budget as the game. Any sustained background CPU wakeups, GPU redraws, VRAM bloat, or frame-pacing spikes directly degrade game 1% low FPS or drain laptop battery when the game is closed.

#### Evidence from Scalpel (Electron Baseline)

Read-only inspection of the Scalpel reference checkout (`package.json`, `src/main/`, `packages/platform/`, `packages/item-data/`) and upstream GitHub metadata establishes concrete baseline pain points:

- **Runtime footprint (Electron 32.3.3 + Node 22 + React 18):** Scalpel spawns multiple Chromium `BrowserWindow` instances (`src/main/overlay.ts:470`, `src/main/app-window/index.ts:29`, `src/main/windowing/window.ts:20`, `src/main/windowing/snap-canvas.ts:61`, `src/main/cheat-sheets.ts:360`, `src/main/handlers/trade.ts:55,306`). Public measurements of Electron PoE overlays (such as Awakened PoE Trade) typically report `150 to 400+ MiB` aggregate RSS across main, renderer, and GPU processes (estimate for Scalpel; Scalpel was not executed per brief rules).
- **Distribution size (measured from GitHub release `v1.1.0-rc3`):** `Scalpel.AppImage` is `118,091,642 bytes` (`112.6 MiB`), `Scalpel-Setup.exe` is `87,897,514 bytes` (`83.8 MiB`), and `app.asar` alone is `49,556,227 bytes` (`47.3 MiB`).
- **Idle CPU/GPU hazard (Issue #687):** Upstream issue `scalpelpoe/scalpel#687` ("CPU/GPU utilization while the game isn't running") reported severe background utilization hours after closing PoE2, traced to an active plugin (`quest tracker`). In addition, Scalpel registers recurring timers: `500 ms` Wayland window geometry polling (`packages/platform/src/linux/common/wayland/window-tracker.ts:125`), `500 ms` `fs.watchFile` polling on `Client.txt` (`src/main/client-log/watcher.ts:19`), and a `5000 ms` diagnostic heartbeat (`src/main/diagnostics.ts:424`).
- **Wayland frame copy overhead:** Under native Wayland, `electron-overlay-window` renders Chromium offscreen (`webPreferences.offscreen`) and copies full ARGB8888 frames through shared-memory pools (`w * h * 4` bytes, `14.7 MB` per 1440p frame) to `overlay-wayland-host` (`electron-overlay-window/src/lib/wayland/README.md:12-16,104`).
- **Hotkey-to-overlay copy floor:** `src/main/hotkeys.ts:1278-1305` waits `30 ms` when Shift is held (so PoE2 registers Shift-up), holds Ctrl for `10 ms` after tapping `C`, and then sleeps a hardcoded `100 ms` before resolving `sendCtrlCToPoE`.
- **Stat matching and game data scale:** `packages/item-data/poe1.json` is `932 KB`, `poe2.json` is `408 KB`, `src/shared/data/tiers/tiers-poe1.json` is `2.7 MB`, `GeneratedItemMods.ts` is `2.9 MB`, and `src/main/filter/__fixtures__/test-filter.filter` is `482 KB` (10,511 lines), while full NeverSink filters reach `1 to 2 MB` (30,000 to 65,000 lines). `src/main/trade/stat-matcher/mod-matcher.ts:147-180` iterates linearly over all cached trade API `StatEntry` items for every generated text variant and tests each entry's `RegExp`.

#### Proposed Performance Budgets Table

Every Sift target below distinguishes what is grounded in macOS measurements from what is a cross-platform target/estimate requiring Linux and Windows verification.

| Metric | Scalpel / Electron Baseline | Sift Target (p50 / p95) | Hard Fail Threshold | Basis & Measurement Notes |
| --- | --- | --- | --- | --- |
| **Idle CPU (game not running, daemon)** | Non-zero if plugins/timers active (issue #687) | `< 0.02%` / `< 0.05%` of 1 core (`< 1 wakeup/s`) | `> 0.2%` avg over 30 s | Measured macOS daemon-idle: `0.005%` p50, `0.27 wakeups/s`. |
| **Idle CPU (game running, overlay hidden)** | `500 ms` geometry + log polling + Chromium overhead | `< 0.05%` / `< 0.1%` of 1 core (`< 2 wakeups/s`) | `> 0.5%` avg over 30 s | Measured macOS open-window idle: `0.019%` p50, `0.63 wakeups/s`. Event-driven trackers (`X11`/`WinEvent`/`foreign-toplevel`) avoid polling. |
| **Idle GPU utilization** | Risk of compositor/offscreen redraws (#687) | `0%` (`0` frames submitted while static) | `>= 1` redraw during 30 s static idle | Measured macOS: `0` redraws during 30 s idle (`draw_calls` constant). |
| **Memory: Daemon idle (no game)** | ~150 to 400+ MiB aggregate RSS (estimate) | `< 30 MiB` RSS / `< 20 MiB` private dirty | `> 50 MiB` private dirty | Measured macOS `daemon-idle`: `9.86 MiB` `phys_footprint` (`59.1 MiB` RSS incl. shared OS frameworks). Linux/Win targets are estimates. |
| **Memory: Overlay active (steady state)** | ~200 to 400+ MiB RSS (estimate) | `< 110 MiB` RSS, `< 64 MiB` GPU VRAM | `> 160 MiB` RSS or `> 128 MiB` VRAM | Measured macOS open-window idle: `93.9 MiB` RSS, `131.8 MiB` `phys_footprint` (unified CPU+GPU). |
| **Startup: Process spawn to daemon ready** | Multi-second Electron cold boot (estimate) | `< 100 ms` / `< 150 ms` | `> 300 ms` | Includes CLI/config load, `rkyv`/`postcard` data load, hotkey hook init. (Estimate; macOS `daemon_ready` internal < 10 ms). |
| **Startup: Spawn to first overlay frame** | ~1.5 to 3.0 s Electron cold boot (estimate) | `< 250 ms` / `< 450 ms` (warm shader cache) | `> 800 ms` | Measured macOS Metal: `158.3 ms` p50 / `240.2 ms` p95. Linux Vulkan / Windows DX12 cold shader compile estimated `300 to 700 ms`. |
| **Overlay reopen (daemon -> window open)** | N/A (Electron keeps hidden window) | `< 150 ms` on game launch (device create) | `> 400 ms` | Measured macOS Metal: `14.5 ms` p50. Only paid once when PoE launches, not per hotkey. |
| **Hotkey-to-overlay first frame (Sift-owned)** | Hardcoded `100 ms` copy sleep + IPC + DOM paint | `< 10 ms` / `< 16.7 ms` (after clipboard arrives) | `> 25 ms` | Total perceived latency including PoE clipboard tick (`~15 to 50 ms`, external): `< 65 ms` p50 / `< 100 ms` p95 (estimate). |
| **Item clipboard parse (single rare item)** | JS string/regex split | `< 5 us` / `< 20 us` | `> 100 us` | Measured macOS Rust: `0.333 us` p50 / `0.417 us` p99 (509 B item). |
| **Stat matching (8 mods vs 12k stats)** | Linear O(N * variants) RegExp scan | `< 25 us` / `< 100 us` (cold); `< 1 us` (cached) | `> 500 us` | Measured macOS Rust: `0.250 us` p50 (normalized `FxHashMap`) + `0.166 us` (`AhoCorasick` prefilter). |
| **Trade query end-to-end (network-bound)** | GGG API + rate-limiter token bucket | Local overhead `< 5 ms`; network `250 to 900 ms` (ext.) | Local overhead `> 20 ms` | Show parsed card immediately; stream listings asynchronously; respect `x-rate-limit-*` headers proactively. |
| **Filter document load (1.5 to 2.0 MB)** | JS line split + UUID/object per block | `< 10 ms` / `< 20 ms` | `> 50 ms` | Measured macOS Rust (1.94 MB, 63,646 lines): `1.93 ms` p50 / `4.09 ms` p99. |
| **Filter document atomic save (1.5 to 2.0 MB)** | JS rewrite + write | `< 10 ms` / `< 25 ms` (incl. temp write + rename) | `> 75 ms` | Measured macOS Rust (1.94 MB): `0.28 ms` serialize, `0.53 ms` write+rename p50 (SSD; HDD/fsync will be higher, estimate `15 to 40 ms`). |
| **Animation frame time (during transitions)** | 60 Hz Chromium compositor | `< 4 ms` CPU/frame; p99 delta `<= 16.67 ms` (60 Hz) or `<= 8.33 ms` (120 Hz) | `> 1%` frames over `16.67 ms` or `> 20%` CPU | Measured macOS 120 Hz: `8.33 ms` p50, `9.25 to 16.53 ms` p99, `15.8%` CPU without `canvas::Cache`. |
| **Release binary size (stripped, uncompressed)** | `118.1 MB` AppImage / `87.9 MB` Setup.exe | `< 15 MiB` binary (`< 25 MiB` w/ assets & fonts) | `> 30 MiB` binary | Measured macOS trimmed `iced` thin-LTO: `7.41 MiB` (`7.77 MB`). Linux/Win expected `10 to 16 MiB` with `tokio`/`reqwest`/`rusqlite` (estimate). |

---

### 2.2 `iced 0.14` and `wgpu 27` Architecture Analysis

All claims below were verified directly against the resolved crates in Cargo (`iced 0.14.0`, `iced_winit 0.14.1`, `iced_wgpu 0.14.0`, `iced_graphics 0.14.0`, `iced_widget 0.14.2`, `cryoglyph 0.1.0`, `wgpu 27.0.1`, `wgpu-core 27.0.3`).

#### Idle Behavior, Event Loop Wakeups, and Subscription Traps

1. **Reactive rendering is the default.** `iced_winit 0.14.1` gates continuous redrawing behind the opt-in `unconditional-rendering` feature (`iced_winit-0.14.1/src/lib.rs:1166-1180`). When no redraw is scheduled (`window_manager.redraw_at()` is `None`), it sends `ControlFlow::Wait` (`iced_winit-0.14.1/src/lib.rs:1244-1255`), parking the UI thread in OS kernel wait (`kqueue`/`epoll`/`WaitMessage`).
2. **Scheduled redraws use `ControlFlow::WaitUntil`.** Only widgets/subscriptions that return `RedrawRequest::At(instant)` or `RedrawRequest::NextFrame` wake the loop (`iced_winit-0.14.1/src/lib.rs:765-777`).
3. **Critical trap: every `Message` triggers full view rebuild + redraw of ALL windows.** In `Event::AboutToWait`, whenever `!messages.is_empty() || uis_stale`, `iced_winit` calls `update()`, runs `build_user_interfaces()` across every window, and calls `window.raw.request_redraw()` for every window (`iced_winit-0.14.1/src/lib.rs:1203-1241`). Consequently, even a no-op `Message::Tick` or unchanged game-bounds poll wakes the GPU and rebuilds the widget tree.
   - **Rule for Sift:** Subscriptions (clipboard watch, `Client.txt` tailer, window-bounds tracker, trade price refresher, plugins) must deduplicate and filter inside their async task or worker thread and only emit an iced `Message` when visible state actually changes.
4. **Wayland `iced_layershell 0.19.1`:** Uses the same reactive event-driven model aligned with `wl_surface.frame` callbacks. Unmapping a layer surface via a `NULL` buffer commit removes it from compositor compositing, while clearing the Wayland input region keeps a mapped transparent surface click-through with zero redraws while static.

#### Backend Selection Per OS and `PowerPreference`

- `iced_wgpu 0.14.0` initializes `wgpu::Instance` with `backends: wgpu::Backends::all()` (`iced_wgpu-0.14.0/src/settings.rs:35`), overridable via `WGPU_BACKEND`.
- `wgpu-core 27.0.3` registers backends in fixed order: **Vulkan, Metal, DX12, GLES** (`wgpu-core-27.0.3/src/instance.rs:104-111`), then stably sorts adapters by `(is_not_primary, device_type_rank)` (`wgpu-core-27.0.3/src/instance.rs:515-535`).
- **Windows implication:** Because Vulkan is registered before DX12, a Windows machine with a Vulkan ICD will select **Vulkan over DX12** by default. On Windows, transparent click-through overlays (`WS_EX_LAYERED` / DirectComposition `DXGI_ALPHA_MODE_PREMULTIPLIED`) are historically more reliable on **DX12** than Vulkan. R2 and R5 must test DX12 vs Vulkan alpha compositing on Windows; defaulting Windows to `DX12` (with Vulkan fallback) is strongly indicated.
- **Linux implication:** Vulkan is selected first (preferred on AMD RADV, Intel ANV, NVIDIA proprietary). GLES is a fallback only if Vulkan fails, and incurs extra VRAM overhead (see atlas layers below).
- **macOS implication:** Metal is selected natively (verified: Metal 4 on Apple M5 Pro).
- **Hybrid-GPU `PowerPreference` trap:** `iced_wgpu` defaults to `wgpu::PowerPreference::HighPerformance` unless `WGPU_POWER_PREFERENCE` is set (`iced_wgpu-0.14.0/src/window/compositor.rs:84-88`). On dual-GPU laptops, requesting `HighPerformance` wakes the discrete GPU even when displaying a lightweight 2D card. While PoE is closed, Sift avoids this completely by running in `iced::daemon` mode with zero open windows (`compositor = None`). While PoE is running, matching the GPU driving the display/game avoids cross-GPU surface copies, though `LowPower` should be benchmarked on hybrid laptops during Gate 1.

#### Present Modes (`Fifo` / `AutoVsync` vs `Mailbox`) and Power

- `iced_wgpu 0.14.0` defaults to `wgpu::PresentMode::AutoVsync` (`iced_wgpu-0.14.0/src/settings.rs:34,46-50`), overridable via `ICED_PRESENT_MODE`, and sets `desired_maximum_frame_latency: 1` (`iced_wgpu-0.14.0/src/window/compositor.rs:321`).
- In `wgpu-core 27.0.3`, `AutoVsync` resolves to `[FifoRelaxed, Fifo]`, whereas `AutoNoVsync` resolves to `[Immediate, Mailbox, Fifo]` (`wgpu-core-27.0.3/src/device/global.rs:1820-1828`).
- **`AutoVsync` (`Fifo`) vs `Mailbox`:** `Fifo` uses double-buffering, blocks on VBlank during active animations, never tears, and guarantees zero wasted GPU frames. `Mailbox` allocates an extra triple-buffered swapchain image (`+14.7 MiB` at 1440p, `+33.2 MiB` at 4K) and allows uncapped rendering to burn GPU cycles competing directly with PoE. Sift should keep **`AutoVsync` (`Fifo`)** as the default and never ship `Immediate` or `Mailbox` by default.

#### GPU Memory for Textured UI, Atlases, and Glyph Caches

Source inspection of `iced_wgpu 0.14.0` and `cryoglyph 0.1.0` reveals five concrete VRAM constraints directly affecting Sift's art-rich UI ambition (R9):

1. **Uncompressed RGBA8 image atlases that never shrink:** `iced_wgpu::image::Atlas` allocates `2048x2048` `Rgba8UnormSrgb` / `Rgba8Unorm` 2D-array layers (`16 MiB` VRAM per layer; minimum 2 layers = `32 MiB` on OpenGL) (`iced_wgpu-0.14.0/src/image/atlas.rs:13-14,48-74`). `Atlas::grow()` copies existing layers into a deeper texture array (`atlas.rs:437-541`), and `deallocate()` marks slots empty for reuse, **but the texture array never shrinks** until the `Renderer` is dropped. Compressed GPU formats (`BC7`/`ASTC`) are not supported by `iced_wgpu` because `Compositor::request` hardcodes `required_features: wgpu::Features::empty()` (`window/compositor.rs:161`).
2. **Async image worker creates one texture per image:** Loading an image via `Handle::from_path` or `Handle::from_bytes` dispatches to a background `Worker` thread (`image/cache.rs:367-379,432-441`) with a `4 MiB` `StagingBelt` (on top of a `2 MiB` main-thread `StagingBelt`). Inside `Worker::upload`, `iced_wgpu` allocates a **brand-new dedicated `Atlas::with_size(..., width.max(height))`** per image (`image/cache.rs:584-589`) instead of packing into the shared `2048x2048` atlas. Loading 100 small currency icons via `from_bytes` creates 100 separate GPU textures and bind groups. Conversely, `Handle::from_rgba` (when decoded RGBA `< 2 MiB`) packs directly into the shared `2048x2048` atlas (`image/cache.rs:240-264,370-372`). Pre-packing icons/ornaments into texture sheets or using `from_rgba` + explicit `image::allocate` prevents texture fragmentation.
3. **Texture pinning vs frame-level eviction:** `raster::Cache::trim()` evicts any image not drawn in the latest pass whenever a new image arrives, **unless** the application holds a live `iced::widget::image::Allocation` token (`iced_wgpu-0.14.0/src/image/raster.rs:78-120`). Sift should pin permanent chrome textures (borders, frame corners, background grain) via `image::allocate` and let ephemeral item-specific art evict normally.
4. **Per-window `image::Cache` duplication:** Each `iced_wgpu::Renderer` (one per window) owns a separate `image::Cache` (`iced_wgpu-0.14.0/src/lib.rs:95-99`), duplicating the `16 MiB` atlas, `6 MiB` staging belts, and image worker thread. Keeping all in-game panels inside a **single overlay window/surface** avoids N-way VRAM and thread multiplication.
5. **Glyph cache (`cryoglyph 0.1.0`):** `InnerAtlas` starts at `256x256` (`64 KiB` for `R8Unorm` grayscale glyphs; `256 KiB` for `Rgba8UnormSrgb` emoji) and doubles on demand up to `max_texture_dimension_2d` using `etagere::BucketedAtlasAllocator` + LRU eviction (`cryoglyph-0.1.0/src/text_atlas.rs:29-135`). `Engine::trim()` drops text atlases whose `Weak` upload count reaches zero (`iced_wgpu-0.14.0/src/text.rs:219-250`). Note that `wgpu` is configured with `memory_hints: wgpu::MemoryHints::MemoryUsage` (`window/compositor.rs:163`), keeping allocator pools conservative.

#### Device Creation, Shader Compilation, Pipeline Cache, and Startup Costs

- `Engine::new` eagerly compiles all four built-in pipeline families at compositor creation: `quad` (solid + gradient), `text`, `triangle` (solid + gradient + MSAA if enabled), and `image` (11 WGSL source files total) (`iced_wgpu-0.14.0/src/engine.rs:25-56`).
- **No `wgpu::PipelineCache` in `iced_wgpu 0.14.0`:** Because `iced_wgpu` passes `required_features: wgpu::Features::empty()` and `cache: None` on pipeline descriptors, it does not serialize Vulkan pipeline caches itself. On macOS (Metal) and Windows/Linux (NVIDIA/AMD/Mesa shader disk caches), OS/driver shader caches absorb most warm-start cost, as confirmed by our `14.5 ms` macOS `daemon-reopen` measurement. On Vulkan drivers without a populated disk cache (first launch or driver update), Naga WGSL -> SPIR-V -> driver ISA compilation runs synchronously during `Engine::new` (estimated `150 to 500 ms`; verify on Linux/Windows).
- **Synchronous system font scan (`fontdb`):** `iced_graphics::text::font_system()` initializes `cosmic_text::FontSystem::new_with_fonts(...)` inside a process-wide `OnceLock` (`iced_graphics-0.14.0/src/text.rs:116-127`), scanning system fonts synchronously on first text layout. Calling `font::load` or warming `FontSystem` during daemon boot removes this `30 to 150 ms` spike from the first overlay open.

#### Overlay Hidden vs Destroyed Lifecycle

Inspecting `iced_winit-0.14.1/src/lib.rs:1395-1417,1556-1563` shows an exact architectural boundary:

| State Transition | `iced_winit 0.14.1` Mechanism | GPU / Memory Effect | Reopen Latency | Recommended Use in Sift |
| --- | --- | --- | --- | --- |
| **Hide (keep window alive)** | `window::Action::SetMode(id, Hidden)` or empty input region + transparent/blank view | Keeps `wgpu::Surface`, `wgpu::Device`, pipelines, atlases, glyph cache alive (`~94 MiB` RSS / `~132 MiB` phys on macOS). `0` redraws while static. | `< 1 frame` (`< 16.7 ms`) | **Game running, overlay dismissed between hotkeys.** Preserves instant hotkey response and pinned chrome textures. |
| **Destroy (close last window in `daemon`)** | `window::Action::Close(id)` -> `if window_manager.is_empty() { *compositor = None; }` | Drops `wgpu::Surface`, `Renderer`, `image::Cache`, `TextAtlas`, `Engine`, and `wgpu::Device`. Releases dGPU wake lock and drops macOS `phys_footprint` by `92.5%` (`131.8 -> 9.86 MiB`). | `14.5 ms` p50 on macOS Metal; est. `50 to 250 ms` on Linux Vulkan / Win DX12 | **Game not running (tray daemon idle).** Trigger after a short grace period (e.g., 10 s after PoE exits) so brief restarts/relogs do not churn the GPU device. |

---

### 2.3 Empirical Measurements (macOS)

All experiments were built and executed under `/private/tmp/sift-research-r8/` without modifying the Sift repository.

#### Test Environment

- **Hardware:** Apple M5 Pro, 18 CPU cores, 24 GiB unified RAM, Built-in Liquid Retina XDR Display (`3456x2234` Retina, 120 Hz ProMotion), Metal 4.
- **OS & Toolchain:** macOS (Aqua GUI session), `rustc 1.100.0 (0ef1bc386 2026-11-09)`, `cargo 1.100.0`.
- **Important portability caveat:** **macOS numbers do not transfer directly to Linux or Windows.** Apple Silicon has unified memory (so `phys_footprint` captures GPU IOSurface/Metal buffers alongside heap), Metal 4 has an aggressive OS-managed shader binary cache, and the built-in display runs at 120 Hz. Linux (Vulkan on RADV/NVIDIA, X11/XWayland, Wayland `iced_layershell`) and Windows (DX12/Vulkan, DWM transparent compositing, discrete GPU VRAM) will differ substantially in cold shader compile time, RSS vs VRAM split, and idle wakeup floor.

#### Experiment 1: Minimal `iced 0.14.0` Overlay App (`iced-bench`)

- **App:** `iced 0.14.0` (`wgpu 27.0.1`, `canvas`, `image`), `420x320` dark overlay card containing a header row, 8 mod text lines, and a custom `Canvas` border/bar (`src/main.rs`).
- **Command:** `python3 /private/tmp/sift-research-r8/measure_iced.py /private/tmp/sift-research-r8/iced-bench/target/release/iced-bench all`
- **Measurement method:** External Python harness invokes Darwin `proc_pid_rusage(pid, RUSAGE_INFO_V4)` (Mach timebase `41.667 ns/tick`, cross-verified to within `10 ms` against `ps -o cputime`). Sustained modes wait `3.0 s` after launch for AppKit/Metal settling before sampling a fixed window (`30 s` idle, `10 s` animate, `15 s` daemon-idle).

| Workload | Iterations (n) | Metric | Min | p50 | Mean | Stddev | p95 | Max |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| **Startup** (`--mode startup`) | 10 | `main -> first_view` (ms) | 95.07 | 99.64 | 107.43 | 25.74 | 180.32 | 180.32 |
| **Startup** (`--mode startup`) | 10 | `spawn -> first_draw` (ms) | 118.31 | 140.86 | 144.68 | 26.03 | 212.29 | 212.29 |
| **Startup** (`--mode startup`) | 10 | `spawn -> first_frame_presented` (ms) | 122.66 | 158.25 | 165.49 | 32.94 | 240.20 | 240.20 |
| **Idle, window open** (30 s window) | 3 | CPU usage (% of 1 core) | 0.013 | 0.019 | 0.050 | 0.059 | 0.119 | 0.119 |
| **Idle, window open** (30 s window) | 3 | CPU time in 30 s (ms) | 3.88 | 5.63 | 15.03 | 17.82 | 35.59 | 35.59 |
| **Idle, window open** (30 s window) | 3 | Interrupt wakeups / sec | 0.567 | 0.633 | 0.622 | 0.051 | 0.667 | 0.667 |
| **Idle, window open** (30 s window) | 3 | RSS / `phys_footprint` (MiB) | 82.5 / 131.7 | 93.9 / 131.8 | 90.2 / 131.8 | 6.68 / 0.11 | 94.1 / 131.9 | 94.1 / 131.9 |
| **Idle, window open** (30 s window) | 3 | `view_calls` / `draw_calls` | 1 / 4 | 1 / 4 | 1 / 4 | 0 / 0 | 1 / 4 | 1 / 4 |
| **Daemon idle, no window** (15 s window) | 3 | CPU usage (% of 1 core) | 0.005 | 0.005 | 0.009 | 0.007 | 0.018 | 0.018 |
| **Daemon idle, no window** (15 s window) | 3 | Interrupt wakeups / sec | 0.267 | 0.267 | 0.267 | 0.000 | 0.267 | 0.267 |
| **Daemon idle, no window** (15 s window) | 3 | RSS / `phys_footprint` (MiB) | 58.6 / 9.85 | 59.1 / 9.86 | 60.5 / 9.88 | 2.89 / 0.04 | 63.8 / 9.92 | 63.8 / 9.92 |
| **Daemon reopen** (close -> open) | 5 | `reopen -> first_draw` (ms) | 10.47 | 14.53 | 14.93 | 3.16 | 18.68 | 18.68 |
| **Animate 120 Hz** (10 s window) | 3 | CPU usage (% of 1 core) | 14.37 | 15.84 | 15.69 | 1.25 | 16.87 | 16.87 |
| **Animate 120 Hz** (10 s window) | 3 | RSS / `phys_footprint` (MiB) | 89.3 / 297.5 | 95.0 / 298.6 | 93.5 / 302.9 | 3.67 / 8.46 | 96.2 / 312.7 | 96.2 / 312.7 |
| **Animate 120 Hz** (per-run ~1,660 frames) | 3 runs (4,970 frames) | Inter-frame delta (us) | 282 to 788 | 8,323 to 8,329 | 8,359 to 8,445 | - | 8,789 to 9,287 | 25,399 to 35,395 |

Key observations from Experiment 1:
- **Zero idle redraws confirmed:** All three 30 s idle runs recorded `view_calls=1, draw_calls=4` (only launch redraws) and `0.013% to 0.119%` CPU (median `5.6 ms` across 30 s).
- **Massive memory win from `daemon` with closed window:** Closing the overlay window when PoE is not running dropped `phys_footprint` from `131.8 MiB` to `9.86 MiB` (`-92.5%`) and wakeups from `0.63/s` to `0.27/s`.
- **120 Hz continuous animation is expensive:** Uncached 120 Hz `window::frames()` drove `1,662` full `view()` rebuilds in 14 s, burning `15.8%` of a CPU core and ballooning `phys_footprint` to `298.6 MiB`. In 4,970 total frames, 23 frames (`0.46%`) exceeded `16.67 ms` (mostly during initial window focus / swapchain ramp).

#### Experiment 2: Hot-Path Data Processing Microbenchmarks (`hotpath-bench`)

- **Command:** `cd /private/tmp/sift-research-r8/hotpath-bench && cargo run --release --quiet`
- **Inputs:** (a) synthetic NeverSink-scale loot filter (`1,935,451 bytes`, `63,646 lines`, `4,500` Show/Hide blocks with comments, conditions, actions, `Continue`), (b) 509 B PoE1 6-link rare Shaper Vaal Regalia clipboard text, (c) 12,000 trade API stat templates matched against 7 item mods, (d) 12,000 `StatRecord` entries (`1,464,114 bytes` JSON).

| Benchmark | Iterations (n) | Size / Scale | Mean | Stddev | p50 | p95 | p99 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| **Filter parse (zero-copy slices)** | 50 | 1.94 MB / 63,646 lines | `2,120.1 us` | `471.4 us` | `1,926.8 us` | `3,123.1 us` | `4,091.8 us` |
| **Filter serialize (round-trip)** | 50 | 1.94 MB / 63,646 lines | `292.2 us` | `64.2 us` | `275.1 us` | `413.0 us` | `620.0 us` |
| **Filter atomic save (ser + write + rename)** | 20 | 1.94 MB on APFS SSD | `543.4 us` | `47.9 us` | `528.2 us` | `671.5 us` | `671.5 us` |
| **Item clipboard parse** | 10,000 | 509 B rare item (8 mods) | `0.323 us` | `0.056 us` | `0.333 us` | `0.375 us` | `0.417 us` |
| **Stat match: O(1) normalized `FxHashMap`** | 5,000 | 7 mods vs 12k stats (`425 us` build) | `0.242 us` | `0.367 us` | `0.250 us` | `0.250 us` | `0.292 us` |
| **Stat match: `AhoCorasick` option prefilter** | 5,000 | 7 mods vs 257 anchors | `0.151 us` | `0.173 us` | `0.166 us` | `0.167 us` | `0.167 us` |
| **Stat match: O(N) compiled Rust `Regex` scan** | 25 | 7 mods vs 12k stats (`925 ms` build) | `185.4 us` | `77.0 us` | `168.5 us` | `187.9 us` | `554.7 us` |
| **Game data load: `serde_json`** | 30 | 1.46 MB JSON (12k records) | `1,038.2 us` | `45.1 us` | `1,025.1 us` | `1,109.8 us` | - |
| **Game data load: `postcard 1.2.0`** | 30 | 912.7 KB (`-37.7%` vs JSON) | `324.8 us` | `27.9 us` | `319.8 us` | `337.2 us` | - |
| **Game data load: `rkyv 0.8.18` (`access` safe)** | 50 | 1.10 MB (`-24.5%` vs JSON) | `86.6 us` | `11.3 us` | `87.0 us` | `95.3 us` | - |
| **Game data load: `rkyv` (`access_unchecked`)** | 1,000 | 1.10 MB (post-checksum) | `0.013 us` | `0.019 us` | `0.000 us` | `0.042 us` | - |

Note on the linear regex baseline: Rust's `regex` crate skips non-matching entries via literal prefix prefiltering, and our synthetic non-matching entries started with `% increased Elemental...`, rejecting on byte 0. Real PoE stat lists share common prefixes (`+# to `, `#% increased `, `Adds # to # `), making linear regex scans materially slower than `168.5 us` in production, and JS V8 RegExp scans in Scalpel slower still.

#### Experiment 3: Release Profiles and `iced` Feature Trimming

- **Projects:** `iced-bench` (default `iced 0.14.0` features + `image` with all codecs, **468 crates**) vs `iced-trimmed` (`default-features = false`, features `["wgpu", "crisp", "tokio", "canvas", "image-without-codecs"]` + `image` with `["png", "webp"]`, **314 crates**).
- **Commands:** `cargo build --release`, `cargo build --profile release-thin`, `cargo build --profile release-fat` (clean per-profile builds on Apple M5 Pro).

| Configuration | Locked Crates | Profile Settings | Binary Size | Clean Build Time | Delta vs Default Release |
| --- | --- | --- | --- | --- | --- |
| `iced-bench` (`release`) | 468 | `lto=false, cgu=16, strip="none", unwind` | `14,888,400 B` (`14.20 MiB`) | `60.8 s` | baseline |
| `iced-bench` (`release-thin`) | 468 | `lto="thin", cgu=1, strip="symbols", unwind` | `10,064,176 B` (`9.60 MiB`) | `38.8 s` | `-32.4%` size |
| `iced-bench` (`release-fat`) | 468 | `lto="fat", cgu=1, strip="symbols", abort` | `7,628,256 B` (`7.27 MiB`) | `65.3 s` | `-48.8%` size |
| `iced-trimmed` (`release`) | 314 | `lto=false, cgu=16, strip="none", unwind` | `12,072,464 B` (`11.51 MiB`) | `20.6 s` | `-18.9%` size, `-66%` build time |
| `iced-trimmed` (`release-thin`) | 314 | `lto="thin", cgu=1, strip="symbols", unwind` | `7,772,720 B` (`7.41 MiB`) | `32.8 s` | `-47.8%` size, keeps `unwind` |
| `iced-trimmed` (`release-fat`) | 314 | `lto="fat", cgu=1, strip="symbols", abort` | `5,742,304 B` (`5.48 MiB`) | `51.4 s` | `-61.4%` size, drops `unwind` |

Notice why `iced-bench` was so slow to compile cleanly: `iced`'s `image` feature enables `image/default`, which pulls in `ravif` -> `rav1e` (a full AV1 video encoder), `exr`, `tiff`, `gif`, `qoi`, and `zune-jpeg`, plus `tiny-skia` software rasterizer. Switching to `image-without-codecs` + `png` + `webp` and dropping `tiny-skia` removes 154 crates and reaches `7.41 MiB` with thin LTO and `panic = "unwind"`.

---

### 2.4 Benchmarking, Profiling, and Observability Strategy

#### Microbenchmarking Frameworks: `criterion` vs `divan` vs `gungraun`

Crate versions verified live on crates.io (2026-12-21): `criterion 0.8.2`, `divan 0.1.21`, `gungraun 0.20.1` (`iai-callgrind 0.16.2` is officially EOL and rebranded to `gungraun` starting at 0.17.0).

| Dimension | `criterion 0.8.2` | `divan 0.1.21` | `gungraun 0.20.1` (ex `iai-callgrind`) |
| --- | --- | --- | --- |
| **Measurement model** | Statistical wall-clock sampling | Fast wall-clock + built-in `AllocProfiler` | Deterministic one-shot Valgrind (Callgrind, Cachegrind, DHAT, Massif) |
| **CI stability on shared runners** | Poor (`10 to 30%+` VM noise) | Moderate (wall-clock still noisy on shared VMs unless under CodSpeed) | Excellent (`< 0.5%` instruction-count variance on `ubuntu-latest`) |
| **Execution speed** | Slow (seconds per bench) | Very fast (tens to hundreds of ms) | Fast one-shot (~10 to 50x Valgrind slowdown, single iteration) |
| **OS support** | Linux, macOS, Windows | Linux, macOS, Windows | Linux primarily (requires Valgrind; macOS/Windows unsupported) |
| **Strengths for Sift** | Rich HTML plots, wide familiarity | Ergonomic `#[divan::bench]`, generic args, native allocation counts, CodSpeed compatible | Noise-free PR regression gate in GitHub Actions without dedicated hardware |
| **Caveats** | Boilerplate, slow local loops | Less historical HTML charting | Instruction count can diverge from wall time for SIMD/branch-predicted/I/O code |

**Recommended split:** Use **`divan 0.1.21`** for local developer benchmarks across macOS/Linux/Windows (wall-clock + allocation counts) and **`gungraun 0.20.1`** (or `divan` via CodSpeed instrumentation) on Linux CI for deterministic instruction/cache-model regression gating.

#### Benchmark Corpus Design

Do not benchmark toy strings. Maintain a versioned, clean-room corpus under `benches/corpus/` (strictly original or freshly captured from PoE1/PoE2 clients, never copied from Scalpel's AGPL repo):
- **Item texts (30+ fixtures across PoE1 and PoE2):** normal/magic/rare/unique gear, 6-link influenced body armour, fractured/synthesised/corrupted/veiled items, cluster jewels, abyss jewels, flasks, charms, gems, maps/waystones, scarabs, currency stacks, tablets, and multi-line/unicode/locale-formatted items.
- **Stat catalogs:** snapshot of official GGG trade API `stats` JSON for PoE1 (~12,000 entries) and PoE2, serialized into `postcard`/`rkyv` test fixtures.
- **Loot filters (4 tiers):** tiny (`10 KB`), medium (`250 KB`), large NeverSink-equivalent (`1.5 to 2.0 MB`, 40,000+ lines with comments, `$type`/`$tier` tags, `Continue`, CRLF/LF), and adversarial malformed inputs (unclosed quotes, huge `BaseType` lists, unknown directives).

#### CI Regression Detection: CodSpeed vs `bencher.dev` vs `github-action-benchmark`

| Tool | Noise Handling on `ubuntu-latest` | Data & Hosting | Rust Integration | Cost & Fit for Sift |
| --- | --- | --- | --- | --- |
| **CodSpeed** | CPU instrumentation/simulation (`< 1%` variance on shared VMs) | CodSpeed Cloud (PR comments + status checks) | Drop-in `codspeed-divan-compat` / `codspeed-criterion-compat` | Free for public repos / small teams; lowest maintenance if cloud SaaS is acceptable. |
| **Bencher (`bencher.dev`)** | Statistical boundaries on wall-clock OR ingests `gungraun` instruction counts | Cloud or self-hosted Docker | `bencher run --adapter rust_gungraun` / `rust_criterion` | Strong if self-hosting or combining wall-clock (on `ghost` self-hosted runner) + `gungraun` metrics. |
| **`github-action-benchmark`** | None (relies on raw metrics or high thresholds, e.g. 200%) | `gh-pages` branch in repo (zero SaaS) | Parses `cargo bench` / custom JSON | Best zero-SaaS fallback when fed **deterministic `gungraun` instruction counts** (tight 3 to 5% alert threshold becomes reliable). |

**Recommendation:** Pair **`gungraun`** instruction-count benchmarks with **`github-action-benchmark`** (or **CodSpeed** if SaaS is acceptable for the repo) on `ubuntu-latest` PRs. Add optional wall-clock tracking on `ghost` (or Bencher) for nightly end-to-end overlay harness runs.

#### Allocation Profiling and CI Allocation Budgets

- **Crate:** `dhat 0.3.3` (`#[global_allocator] static ALLOC: dhat::Alloc = dhat::Alloc;`).
- **Usage:** Create a dedicated integration test target (e.g., `crates/sift-parse/tests/alloc_budget.rs`) so Cargo runs it in its own process without multi-test global-allocator races, and run it in `--release` mode (`cargo nextest run --release --test alloc_budget`).
- **Assertions:** Guard `total_blocks` and `total_bytes` on steady-state hot paths (e.g., parsing a rare item `<= 4` heap allocations; matching 8 mods against warm index `== 0` heap allocations after reusable scratch buffer; filter round-trip edit allocating proportional to edited lines only). Also assert `curr_blocks == 0` / bounded delta across 1,000 repeated price-check cycles to catch leaks.
- **Interactive heap profiling:** Enable `dhat-heap` feature flag locally to emit `dhat-heap.json` and inspect allocation call stacks in the DHAT viewer.

#### `tracing` Spans and In-App Diagnostics View

- Instrument every latency-sensitive stage with `tracing` (`0.1.45` already in `iced_winit`'s tree):
  - `hotkey.trigger`, `clipboard.copy_wait`, `item.parse`, `stat.match`, `trade.search_http`, `trade.fetch_http`, `filter.load`, `filter.save`, `ui.view`, `ui.update`.
- **In-app diagnostics panel (release-safe):** Register a lightweight custom `tracing_subscriber::Layer` that records span durations into a fixed-size lock-free / `parking_lot` ring buffer (e.g., last 256 spans per stage, zero heap allocations per span, toggled or always-on with `< 100 ns` overhead per span). When the user opens the Diagnostics view (and **only** when open), render p50/p95/last latency per stage, live `iced` redraw counter, active `wgpu` backend/adapter/present mode, RSS, and active subscription count.
- **Dev-only `iced` breakdown:** Enable `iced`'s `debug` feature (`iced_devtools`) only under a dev feature flag (`--features iced-devtools`) to inspect `iced_debug`'s internal `view`, `layout`, `interact`, `draw`, `prepare(Primitive)`, `render(Primitive)`, and `present` spans (`iced_debug-0.14.0/src/lib.rs:58-96`). Never enable `debug` in release builds (its `update` span runs `format!("{message:?}")` on every message).

#### OS Profiling Tools Matrix

| OS | Default CPU Sampling | Frame / Timeline / Async Spans | Deep Native / GPU / Kernel |
| --- | --- | --- | --- |
| **macOS** | `samply` (Firefox Profiler UI) | Tracy (`tracing-tracy 0.12.0` -> Tracy GUI `v0.14.x`) | Instruments (Time Profiler, Metal System Trace, Allocations) |
| **Linux** | `samply` or `perf record --call-graph dwarf` + **Hotspot** / `cargo-flamegraph` | Tracy (`tracing-tracy 0.12.0`), `tokio-console` (dev) | RenderDoc / NVIDIA Nsight / Radeon RGP (Vulkan), `bpftrace` (wakeups) |
| **Windows** | `samply` (auto-fetches MS symbols) | Tracy (`tracing-tracy 0.12.0`), **Superluminal** | **Windows Performance Analyzer (WPA)** / ETW (DWM compositing, DX12 presents, idle wakeups), PIX / RenderDoc |

Note on `tracing-tracy 0.12.0`: Tracy's wire protocol is tightly coupled to the GUI server version (`tracing-tracy 0.12` targets Tracy `v0.14.x`). Always gate it behind an optional Cargo feature (`tracy = ["dep:tracing-tracy"]`) so production binaries neither grow nor broadcast local discovery sockets.

---

### 2.5 Hot-Path Data Structures and Algorithms

#### 1. Stat Matching (`sift-trade` / `sift-parse`)

Replace Scalpel's linear O(N) RegExp scan with a three-tier matcher:
1. **Tier 0 (Static direct overrides): `phf 0.14.0`** (`phf_map!`) for compile-time direct text-to-stat remaps and blocked stat IDs (O(1), zero startup allocation, zero heap).
2. **Tier 1 (Numeric stats, ~95%+ of mods): Normalized-skeleton `FxHashMap`.** During catalog load, normalize every stat template (`+# to maximum Life`, plural-relaxed head nouns, stripped `(Local)` / `(Flask)` / `(Charm)` qualifiers stored as metadata flags) into a canonical key (`SmallVec<[StatIdx; 2]>` value). At match time, a single linear pass over the clipboard mod line extracts `f64` roll values into a stack `SmallVec<[f64; 4]>` and builds the normalized skeleton in a reusable `String` scratch buffer, then performs an O(1) lookup (`0.250 us` measured for 7 mods vs 12k stats).
3. **Tier 2 (Option-valued and fallback mods): `aho-corasick 1.1.5` + `regex-automata 0.4.19`.** Index literal anchor substrings of option-valued stats (e.g., `"allocates "`, `"map contains "`) into an `AhoCorasick` automaton (`0.166 us` measured for 257 anchors) to narrow 12,000 entries down to 0 to 3 candidate regexes, or use a precompiled `regex_automata::meta::Regex` / `RegexSet` only on the rare option/relaxed fallback subset. Avoid compiling 12,000 individual `Regex` objects at startup (measured cost: `925 ms`).

#### 2. String Interning (`lasso 0.7.3`)

- In PoE loot filters (40,000+ lines), `BaseType` names, `Class` names, sound/icon enums, and repeated `$type`/`$tier` tags repeat hundreds of times. Interning read-only static catalogs (base types, stat IDs, mod categories) with `lasso::RodeoReader` (`Spur`, 4-byte `u32` keys) shrinks memory footprint, eliminates string clones during filter matching/UI rendering, and turns string equality into a single integer compare.
- For single-shot item parsing, prefer zero-copy `&'a str` slices borrowing from the clipboard buffer (measured `0.333 us`, zero string allocations) rather than interning transient strings.

#### 3. Compact Game Data (`rkyv 0.8.18` vs `postcard 1.2.0` vs JSON)

- **Raw JSON (`serde_json`)** is convenient for GGG API responses, but parsing `1.5 to 5 MB` of bundled/cached game data (item bases, tiers, stat tables) on every startup wastes CPU and allocates tens of thousands of `String`s (`1.03 ms` for 1.46 MB in our benchmark, scaling to `5 to 15 ms` for full PoE1+PoE2 catalogs).
- **`postcard 1.2.0`** (compact varint binary): **38% smaller** than JSON (`913 KB` vs `1.46 MB`), **3.2x faster** to deserialize (`0.320 ms`), zero `unsafe`, stable wire format, minimal codegen bloat. Ideal for persistent caches (trade stat cache, economy prices, user layout/settings) where you deserialize into domain structs (such as the normalized-skeleton `FxHashMap`) anyway.
- **`rkyv 0.8.18`** (zero-copy archived bytes with safe `bytecheck` validation): **11.8x faster** than JSON (`0.087 ms` safe `rkyv::access`, zero heap allocations) and supports memory-mapped (`memmap2`) static tables. Ideal for large read-only static bundles (e.g., PoE1/PoE2 tier tables, base-item databases, regex/mod encyclopedias) queried directly by index/binary search without materializing a `Vec<String>`.
- **Recommendation:** Use **`postcard`** for cached mutable/API payloads that immediately build an in-memory index, and **`rkyv` (safe `access` with `bytecheck`, no `unsafe`)** if bundled static reference data exceeds `~3 to 5 MB` and benefits from zero-copy mmap access. Note Sift's strict Clippy lints (`as_conversions`, `indexing_slicing`, `unwrap_used`): `rkyv` derive macros can occasionally trigger pedantic/nursery lints and should live in a dedicated data-schema crate with scoped macro allowances if needed.

#### 4. Concurrency Model (`tokio 1.55.0` vs Dedicated Threads vs `rayon 1.12.0`)

- **UI thread (`iced` / `winit`):** Strictly non-blocking. Never perform disk I/O, HTTP, large filter parsing, or synchronous clipboard polling here.
- **Tokio runtime (`tokio 1.55.0`, multi-thread with capped workers, e.g. `worker_threads(2)`):** Handles async HTTP (`reqwest` trade search/fetch, rate-limiter token buckets, league/price refreshes), timers, and `iced` `Subscription` channels. Capping worker threads to 2 (rather than Tokio's default = all 16 to 32 host CPU cores!) avoids spawning 18 idle OS threads and avoids stealing game threads on high-core gaming CPUs.
- **Dedicated OS threads (1 to 2 lightweight blocking threads):** OS event hooks (`evdev` / `X11` `poll()` / Windows `SetWinEventHook` + `WH_KEYBOARD_LL` message pump) and `notify` file-watching for `Client.txt` belong on dedicated OS threads that block in kernel syscalls and forward deduplicated domain events over bounded channels (`tokio::sync::mpsc`).
- **`rayon 1.12.0`:** Do **not** pull in `rayon` at startup by default (note that trimming `iced`'s `image` feature also removed `rayon` from the dependency graph!). Our measurements show a 1.94 MB filter parses in `1.93 ms` single-threaded; spawning a Rayon thread pool for `2 ms` of work adds thread-pool memory and contention with PoE. Introduce `rayon` only if a future batch workload (e.g., offline economy audit across hundreds of thousands of rules or multi-MB bulk index rebuilds) profiles above `20 ms` single-threaded, and cap its threads (`ThreadPoolBuilder::num_threads(2)`).

#### 5. Allocator Choice (`mimalloc 0.1.52` vs System Allocator)

- **Default to the system allocator initially.** `mimalloc` excels on multi-threaded server throughput and reduces glibc `ptmalloc` lock contention, but in bursty GUI/overlay apps with idle periods its thread-local page caches can retain higher baseline RSS after spikes (and requires platform-specific tuning on Windows/Linux to purge pages promptly).
- Re-evaluate `mimalloc 0.1.52` only after building the real overlay and measuring both steady-state RSS and p99 frame-time/alloc latency on Linux (`glibc`) and Windows (`HeapAlloc`). Sift's low-allocation hot paths (borrowing, scratch buffers, `FxHashMap`, `dhat` budgets) eliminate most allocator pressure at the source.

#### 6. Avoiding Redundant Layout and Text Shaping in `iced 0.14`

Direct inspection of `iced_widget 0.14.2`, `iced_graphics 0.14.0`, and `iced_wgpu 0.14.0` dictates five UI performance rules:
1. **Never animate text container width/height during transitions:** `iced_graphics::text::Cache` hashes `bounds.width.to_bits()` and `bounds.height.to_bits()` (`iced_graphics-0.14.0/src/text/cache.rs:116-127`). Animating a panel's width causes 100% `cosmic-text` shaping misses every frame. Animate translation/opacity or clip rects while keeping text layout widths fixed.
2. **Use `canvas::Cache` for ornamental borders, backgrounds, and static vector art:** Our Experiment 1 `animate` loop rebuilt canvas geometry every frame (`15.8%` CPU). Separate static ornamental chrome (cached in `canvas::Cache`, rebuilt only on resize/theme change) from small dynamic overlays (hover highlights, progress bars).
3. **Use `iced::widget::lazy` selectively for large subtrees:** `Lazy` (`iced_widget-0.14.2/src/lazy.rs:133-175`) skips rebuilding child `Element` trees and diffing when `FxHasher(dependency)` is unchanged, which helps large filter-rule lists (500+ rows) when an unrelated toolbar input changes. Remember that `Lazy::layout()` still delegates layout to the child and requires `'static` owned elements, so pair it with list virtualization (render only visible rows in scrollables for 4,500-block filters!).
4. **Coalesce high-frequency events before `update()`:** Debounce slider drags, text filter search inputs (`50 to 100 ms`), and window-resize/move updates to 1 update per frame so `iced_winit` does not rebuild the entire UI multiple times per VSync.
5. **Prefer `text::Shaping::Basic` for pure-ASCII numeric cells** (prices, roll ranges, ilvl, socket counts) where `advanced-shaping` (HarfBuzz complex script shaping) is unnecessary, keeping `Shaping::Advanced` for localized/Unicode item names and descriptions.

---

### 2.6 Release Profiles and Fast Debug Builds

#### Recommended Cargo Profiles

Based on our measured Experiment 3 results (`iced-bench` vs `iced-trimmed`) and Sift's plugin/OS-hook architecture:

```toml
# Fast local iteration: unoptimized workspace crates, optimized heavy deps
[profile.dev]
opt-level = 0
debug = "line-tables-only"
split-debuginfo = "unpacked" # fast incremental links on macOS and Linux

[profile.dev.package."*"]
opt-level = 2
debug = false

# Local release profiling (samply, perf, WPA, Tracy): full optimization + line info
[profile.profiling]
inherits = "release"
debug = "line-tables-only"
strip = "none"
lto = "thin"

# Production release: small binary, fast CI builds, retains unwind for hook/plugin cleanup
[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
panic = "unwind"
debug = "line-tables-only"
split-debuginfo = "packed" # emits .dSYM (macOS) / .pdb (Windows) / .dwp (Linux)
strip = "symbols"
```

#### Tradeoffs of Each Setting

| Setting | Choice | Rationale and Tradeoffs |
| --- | --- | --- |
| **`lto`** | `"thin"` | Measured `32.8 s` vs `65.3 s` for `"fat"` (2x faster CI builds) while delivering `-47.8%` size on trimmed `iced` (`7.41 MiB`). `"fat"` saves an extra ~15 to 20% size at severe single-threaded link-time cost; reserve `"fat"` for tagged release builds only if binary size approaches the `15 MiB` budget. |
| **`codegen-units`** | `1` in `release` | Maximizes inlining and dead-code elimination across crates; acceptable compile cost on CI release builds (use default 16 or 256 in `dev`). |
| **`panic`** | `"unwind"` | **Crucial for an overlay with OS hooks and plugins.** `panic = "abort"` saves ~10 to 15% binary size, but prevents `Drop` cleanup of X11/Windows grabs, global hotkeys, and atomic temp files, and makes isolating panicking background tasks or plugins impossible. |
| **`debug` + `split-debuginfo` + `strip`** | `line-tables-only` + `packed` + `symbols` | Ships tiny stripped executables to users while preserving external symbol files (`.dSYM` / `.pdb` / `.debug` via `objcopy` on Linux) for crash symbolication and `color-eyre` / symbol-server backtraces. Note: on Linux, verify `objcopy --only-keep-debug` + `--add-gnu-debuglink` in packaging (R10) since `split-debuginfo = "packed"` support varies by Linux linker. |
| **`[profile.dev.package."*"]`** | `opt-level = 2, debug = false` | `wgpu`, `naga`, `cosmic-text`, and `iced` run at near-release frame rates during local development, while workspace crates stay at `opt-level = 0` for sub-second incremental rebuilds. First clean `dev` build is slower (~20 to 30 s once), then cached in `target/`. |
| **Fast linkers (`.cargo/config.toml` local / CI)** | `rust-lld` (default on Linux x86_64 in Rust 1.100), optional `mold` or `wild` on Linux; Apple `ld_prime` on macOS | Cuts incremental link times of multi-crate `iced`+`wgpu` workspaces from seconds to `< 0.5 s`. Do not commit host-specific absolute linker paths; document optional local `.cargo/config.toml` snippet. |
| **`iced` feature trimming** | `default-features = false`, enable only `wgpu`, `crisp`, `tokio`, `canvas`, `lazy`, `image-without-codecs` (+ `image` `png`/`webp`; `x11`/`wayland` on Linux) | Measured `-154` crates (468 -> 314), `-66%` clean build time (`60.8 s` -> `20.6 s`), `-22.8%` stripped thin-LTO binary size (`9.60 MiB` -> `7.41 MiB`). Drops `tiny-skia` software renderer and unused codecs (`rav1e` AV1, EXR, TIFF, GIF, QOI, JPEG). |

---

### 2.7 Deliverables

#### A. Performance Budgets Table

See Section 2.1 ("Proposed Performance Budgets Table") for the full 16-row budgets matrix covering idle CPU, idle GPU, daemon/active RSS and VRAM, cold/reopen startup, hotkey-to-overlay latency, item parse, stat match, trade query overhead, 1.5 to 2.0 MB filter load/save, animation frame pacing, and binary size.

#### B. Cross-Platform Overlay Measurement Harness Design

Build a reusable workspace crate `xtask/perf-harness` (or standalone binary `sift-perf-harness`) plus a cross-platform Python/Rust driver modeling `/private/tmp/sift-research-r8/measure_iced.py`:

1. **Built-in instrumentation flags in `sift` (compiled in or behind `--features perf-harness`):**
   - `--perf-mode startup`: emits flushed timestamped markers (`main_start`, `daemon_ready`, `first_view`, `first_draw`, `first_frame_presented`) and exits.
   - `--perf-mode idle --duration-secs 30`: renders a representative price-check card, runs with `Subscription::none()`, logs exact `view_calls` and `draw_calls` on exit (must assert `draw_calls` did not increase after settling).
   - `--perf-mode daemon-idle --duration-secs 30`: runs headless `iced::daemon`, asserts `view_calls == 0`, `draw_calls == 0`, and compositor dropped.
   - `--perf-mode animate --duration-secs 10`: runs a realistic panel reveal + spinner animation, exports raw inter-frame microsecond histogram (p50/p95/p99/max, count over `8.33 ms` and `16.67 ms`).
   - `--perf-mode hotkey-replay --fixture <item.txt>`: injects a synthetic clipboard event directly into the pipeline and measures `clipboard_ready -> parse -> stat_match -> view -> first_draw -> presented`.
2. **OS-native external sampler (zero-perturbation):**
   - **macOS:** `proc_pid_rusage(pid, RUSAGE_INFO_V4)` for Mach-tick CPU time, `ri_resident_size`, `ri_phys_footprint`, `ri_interrupt_wkups` (verified in Experiment 1).
   - **Linux:** `/proc/<pid>/stat` (`utime + stime` via `sysconf(_SC_CLK_TCK)`), `/proc/<pid>/smaps_rollup` (`Rss`, `Pss`, `Private_Dirty`), `/proc/<pid>/status` (`voluntary_ctxt_switches`), and GPU VRAM/engine checks via `/sys/class/drm/card*/device/mem_info_vram_used` (AMD) or `fdinfo` (`drm-memory-vram`, `drm-engine-render`) on modern Linux kernels (`>= 6.1`, available on Debian 13 `ghost`).
   - **Windows:** `GetProcessTimes` (100 ns CPU ticks), `GetProcessMemoryInfo` (`WorkingSetSize`, `PrivateUsage`), DXGI `IDXGIAdapter3::QueryVideoMemoryInfo` (dedicated VRAM usage), and ETW / `presentmon` for overlay present counts (`0` presents during idle).
3. **Execution protocol:** Pin CPU power mode, wait `3 s` settle period before opening measurement windows, run `N >= 10` for startup/reopen and `N >= 3` for 30 s idle and 10 s animation runs, output machine-readable JSON with min/p50/mean/stddev/p95/p99/max.
4. **CI vs Real-Machine split:**
   - **Headless CI (`ubuntu-latest`):** Runs pure-CPU `gungraun` benchmarks, `dhat` allocation-budget tests, binary size gate, and `daemon-idle` CPU/RSS smoke check (no GPU required).
   - **Semi-automated on real hardware (`ghost` Linux Debian 13 + Windows dev machine + macOS):** Runs the full GPU overlay harness (`startup`, `idle`, `animate`, `hotkey-replay`) at each release candidate and Gate 1 / Gate 2 milestone, committing a JSON report summary to the release verification log.

#### C. CI Integration Plan

Extend `.github/workflows/ci.yml` in three tiers so PR turnaround stays fast:

1. **Every PR (blocking, ~2 to 4 min added on `ubuntu-latest`):**
   - **Allocation budget tests (`dhat`):** `cargo nextest run --release --test alloc_budget` across `sift-parse`, `sift-trade`, and `sift-filter`. Fails PR if allocations regress past hard ceilings.
   - **Deterministic instruction-count benchmarks (`gungraun 0.20.1`):** Runs `cargo bench --bench gungraun_*` under Valgrind Callgrind (installed via `apt-get install valgrind` or cached) covering item parse, stat match (cold + warm), 1.5 MB filter load/save, and `postcard`/`rkyv` catalog load. Feeds results into `github-action-benchmark` (or CodSpeed) with a `5%` warning comment and `10%` fail threshold.
   - **Binary size check (non-blocking comment -> blocking after Gate 2):** Reports stripped `release` binary size delta vs `main` (warns at `> +5%` or `> 15 MiB`).
2. **Nightly / `main` push:**
   - Full `divan` wall-clock suite + `cargo-bloat` / `cargo-llvm-lines` size breakdown uploaded as workflow artifacts.
   - Optional self-hosted run on `ghost` (Debian 13) executing the Wayland/X11 `sift-perf-harness` (`idle`, `startup`, `animate`) and publishing trend data.
3. **Pre-release / Gate 1 & Gate 2:**
   - Manual/semi-automated execution of `sift-perf-harness` on Linux (X11 + Wayland KWin/Hyprland/Sway/niri) and Windows (DX12 + Vulkan) over live PoE1 and PoE2, verifying every budget cell in Section 2.1.

#### D. Performance Checklist for Implementers

Use this checklist in code reviews for every Sift feature PR:

- [ ] **Zero idle wakeups:** Does any new `Subscription`, timer, file watcher, or OS hook fire while the overlay is hidden or PoE is closed? If yes, prove it sleeps in kernel wait or is stopped when PoE is absent.
- [ ] **No no-op `Message` emissions:** Do background tasks compare old vs new state *before* emitting an iced `Message`? (Every `Message` rebuilds all open window views and schedules a redraw.)
- [ ] **Self-canceling animations:** Does any `window::frames()` subscription unsubscribe automatically the exact tick the animation finishes? Are ambient spinners capped at `<= 60 Hz`?
- [ ] **Text cache & canvas stability:** Are text widget bounds kept constant during panel slide/fade animations (no per-frame `cosmic-text` re-shaping)? Is static ornamental geometry wrapped in `canvas::Cache`?
- [ ] **Texture discipline:** Are icons/UI ornaments packed into atlases or `Handle::from_rgba` rather than dozens of individual `Handle::from_bytes` async textures? Are permanent UI textures pinned with `image::allocate`?
- [ ] **Single-window discipline:** Are new in-game panels rendered inside the existing overlay surface instead of spawning a second iced window (which duplicates the `16 MiB` atlas and worker thread)?
- [ ] **Hot-path allocation discipline:** Do item parsing, stat matching, and filter serialization avoid per-line `String` allocations, `format!`, and quadratic loops? Is a `dhat` allocation-budget test or `gungraun` benchmark added for new hot paths?
- [ ] **No blocking on UI or Tokio workers:** Are synchronous file reads/writes (> 100 KB), atomic `fsync`, and OS hook message loops kept off the UI thread and off Tokio async worker threads (`spawn_blocking` or dedicated OS thread)?
- [ ] **Clippy-aligned iteration:** Do hot loops use iterators (`bytes()`, `split()`, `strip_prefix()`) and `saturating_*`/`checked_*` arithmetic, avoiding both Clippy lint violations and bounds-check overhead?
- [ ] **Feature hygiene:** Did any new dependency pull in heavy transitive crates (`rayon`, unused `image` codecs, `tiny-skia`, `openssl`)? Verify with `cargo tree -d` and binary size diff.

---

## 3. Recommendations (Alternatives Considered and Tradeoffs)

1. **Two-tier daemon + persistent-while-gaming overlay surface**
   - *Alternatives:* (a) Keep `wgpu::Device` + hidden window alive 24/7 even when PoE is closed; (b) Destroy and recreate the overlay window on every single hotkey press.
   - *Tradeoffs:* (a) wastes `~122 MiB` physical footprint (measured on macOS) and risks holding a dGPU wake lock on hybrid laptops for hours when not gaming. (b) avoids idle VRAM while gaming, but pays `wgpu::Device` + 4-pipeline + atlas recreation on every hotkey (`14.5 ms` on macOS Metal, potentially `100 to 250 ms` on Vulkan/DX12, blowing the `< 16.7 ms` hotkey-to-frame budget). The two-tier strategy gets both `~10 MiB` desktop idle and `< 1 frame` in-game hotkey response.
2. **Dual benchmark stack: `divan 0.1.21` (local) + `gungraun 0.20.1` (CI) + `dhat 0.3.3` (alloc gates)**
   - *Alternatives:* (a) `criterion` only; (b) `divan` + CodSpeed only; (c) custom wall-clock harness in GitHub Actions.
   - *Tradeoffs:* `criterion` alone is noisy in CI and slow locally. CodSpeed is excellent if SaaS adoption is approved, and works cleanly with `divan`, so Sift can adopt `divan` + CodSpeed *instead* of `gungraun` if third-party CI SaaS is acceptable; otherwise `gungraun` + `github-action-benchmark` keeps everything self-contained in GitHub Actions with `< 0.5%` noise.
3. **Normalized-skeleton `FxHashMap` + `aho-corasick` / `regex-automata` for stat matching**
   - *Alternatives:* (a) Linear `Vec<Regex>` scan (Scalpel's approach); (b) Single giant `regex::RegexSet` over all 12,000 patterns.
   - *Tradeoffs:* Linear scan costs `~925 ms` compile and `> 168 us` per lookup (worse on real shared-prefix PoE stats). A single 12,000-pattern `RegexSet` hits NFA/DFA memory limits and slow compile times (`> 1 s`). The normalized-skeleton map handles >95% of stats in `0.25 us` with `0.43 ms` build time, while `aho-corasick` + targeted regex handles the small option-valued/relaxed tail cleanly.
4. **`postcard 1.2.0` for mutable/API caches + optional `rkyv 0.8.18` (safe `bytecheck`) for static reference bundles**
   - *Alternatives:* (a) JSON everywhere; (b) SQLite for everything; (c) `rkyv` everywhere.
   - *Tradeoffs:* JSON is slow to parse and bulky (`1.46 MB` / `1.03 ms` for 12k stats). SQLite is great for relational/queryable history (trade history, audit logs, user profiles) but unnecessary overhead for bulk immutable tables. `rkyv` is 11.8x faster than JSON with zero heap allocations, though its schema migration is rigid (cache files must carry a format/version header and rebuild from JSON on mismatch). Using `postcard` for versioned caches and `rkyv` only for large static bundles balances speed, size, and schema simplicity.
5. **Thin LTO + `panic = "unwind"` + trimmed `iced` features (default release) and system allocator**
   - *Alternatives:* (a) Fat LTO + `panic = "abort"`; (b) Default `iced` features (keeping `tiny-skia` software fallback); (c) `mimalloc` from day one.
   - *Tradeoffs:* `panic = "abort"` risks leaving OS input hooks/grabs wedged on panic and prevents isolating plugins; fat LTO doubles build times (`65.3 s` vs `32.8 s`). Dropping `tiny-skia` saves `~2.3 MiB` and 154 crates, assuming every PoE-capable gaming PC has a Vulkan/DX12/Metal GPU (reasonable, since PoE itself requires DirectX/Vulkan). System allocator avoids `mimalloc` thread-local RSS retention until real Linux/Windows profiles prove contention.

---

## 4. Risks and Unknowns

| Risk / Unknown | Likelihood | Impact | How to Retire |
| --- | --- | --- | --- |
| **Linux Vulkan / Windows DX12 cold shader compilation and `daemon-reopen` latency far exceed macOS Metal (`14.5 ms`)** | High | Medium | Run `sift-perf-harness --perf-mode startup` and `daemon-reopen` on `ghost` (Debian 13) and a Windows machine (cold vs warm driver cache). If reopen exceeds `250 ms`, warm the compositor asynchronously when PoE's process appears (before the user enters town). |
| **`wgpu 27` picks Vulkan over DX12 on Windows, causing transparent overlay compositing bugs or extra present latency** | High | High | Test `WGPU_BACKEND=dx12` vs `WGPU_BACKEND=vulkan` on Windows in R5/Thread 03. Override default Windows backend to DX12 if Vulkan transparency or DWM frame pacing regresses. |
| **`PowerPreference::HighPerformance` wakes discrete GPU on hybrid laptops while game is running on iGPU or vice versa** | Medium | Medium | Measure power draw and frame times with `WGPU_POWER_PREFERENCE=low` vs `high` on hybrid Linux (`ghost`) and Windows laptops during Gate 1. |
| **Art-rich R9 UI (ornamental borders, textures, item icons) grows `iced_wgpu` `2048x2048` RGBA8 atlas beyond 4 layers (`64+ MiB` VRAM) and never shrinks** | Medium | Medium | Enforce an explicit texture/VRAM budget (`<= 2` shared atlas layers = `32 MiB` for core chrome), pack icons into sprite sheets / `Handle::from_rgba`, and inspect `iced_wgpu::image::atlas` debug logs in `sift-perf-harness`. |
| **Plugin or third-party subscription re-introduces Scalpel #687 (background CPU/GPU burn while idle)** | Medium | High | Enforce architectural boundary: plugins run outside the UI loop, cannot subscribe to `window::frames()`, have rate-limited message emission, and are paused/suspended automatically when PoE is not running. |
| **`iced_layershell 0.19.1` Wayland idle wakeups or surface hide/unmap behavior differs from `iced_winit`** | Medium | Medium | Run `sift-perf-harness --perf-mode idle` under KWin, Sway, niri, and Hyprland on `ghost` (Thread 05 / Gate 1) measuring `/proc/<pid>/stat`, `voluntary_ctxt_switches`, and `drm-engine-render`. |
| **Continuous animations on 240 Hz / 360 Hz gaming monitors scale CPU usage linearly with refresh rate (`window::frames()`)** | High | Medium | Measured `15.8%` CPU at 120 Hz implies `~30%+` at 240 Hz without caching. Require `canvas::Cache` for static chrome and cap non-critical animations to 60 Hz (`iced::time::every(16 ms)`). |
| **Sift's strict Clippy lints (`as_conversions`, `indexing_slicing`, `arithmetic_side_effects`) interact poorly with `rkyv` derive macros or SIMD hot loops** | Medium | Low | Validate `rkyv 0.8.18` under Sift's exact `[lints.clippy]` in a small PoC before committing to `rkyv` over `postcard`. |
| **`fsync` / antivirus scanning on Windows slows atomic filter save (`1.5 to 2 MB`) far above macOS APFS (`0.53 ms`)** | Medium | Low | Always run filter save off the UI thread (`spawn_blocking`), show instant optimistic UI feedback, and benchmark Windows Defender impact on real Windows hardware. |

---

## 5. Proof-of-Concept Candidates

| PoC | Scope | Success Criteria | Platform |
| --- | --- | --- | --- |
| **PoC-1: Cross-OS `sift-perf-harness` baseline** | Port `/private/tmp/sift-research-r8/iced-bench` + `measure_iced.py` into a minimal workspace smoke binary with `/proc` + `drm fdinfo` (Linux) and `GetProcessTimes`/`GetProcessMemoryInfo` (Windows). | Repeatable JSON reports with `idle CPU < 0.1%`, `0` idle redraws over 30 s, and measured `daemon-reopen` + `startup` p50/p95/variance on real GPUs. | macOS (done), Linux (`ghost`), Windows |
| **PoC-2: Texture atlas & `canvas::Cache` stress test** | Load a realistic R9 textured price-check mock (ornamental border PNG/WebP, 60 item/currency icons, 20 stat lines) and compare `Handle::from_bytes` vs packed `Handle::from_rgba` + `canvas::Cache` during 60/120 Hz reveal animations. | Peak VRAM `<= 48 MiB`, atlas layers `<= 2`, animation CPU `< 5%` of 1 core (down from `15.8%`), p99 frame time `<= 16.67 ms`. | macOS now; re-verify Linux & Windows |
| **PoC-3: Real-catalog stat matcher + `gungraun` + `dhat` CI prototype** | Build normalized-skeleton `FxHashMap` + `aho-corasick` matcher against a full PoE1/PoE2 trade API stats JSON snapshot, wired into `divan`, `gungraun`, and a `dhat` release test. | Cold 8-mod match `< 25 us` p95, `0` steady-state heap allocations per match, CI `gungraun` run variance `< 0.5%`, clean under Sift's strict Clippy lints. | macOS (`divan`/`dhat`) + Linux CI (`gungraun`) |
| **PoC-4: Wayland `iced_layershell` hidden vs unmapped idle check** | Measure `iced_layershell 0.19.1` on `ghost` comparing (a) mapped surface with empty input region vs (b) NULL-buffer unmapped surface vs (c) closed layer surface (`compositor = None`). | Quantify CPU%, wakeups/s, RSS, VRAM, and re-show latency for each mode on KWin/Sway/niri. | Linux (`ghost`) |
| **PoC-5: Windows DX12 vs Vulkan transparent overlay benchmark** | Compare `WGPU_BACKEND=dx12` vs `vulkan`, `PowerPreference::LowPower` vs `HighPerformance`, and `AutoVsync` over live PoE1/PoE2 using WPA / PresentMon. | Verify `0` presents while hidden, `< 1%` impact on PoE 1% low FPS, and clean alpha compositing without show/hide animations. | Windows |

---

## 6. Platform Verification Matrix

| Capability / Measurement | Verifiable on macOS Now | Needs Linux (`ghost` / CI) | Needs Windows |
| --- | --- | --- | --- |
| **Pure-CPU microbenchmarks (`divan`), `dhat` allocation budgets, `postcard`/`rkyv` load** | Yes (measured) | Yes (`gungraun` / Valgrind CI) | Optional cross-check (MSVC codegen) |
| **`iced 0.14` + `wgpu` reactive idle (`0` redraws), `daemon` teardown, `text::Cache` & `canvas::Cache`** | Yes (measured on Metal 4) | Re-verify on Vulkan + X11/Wayland | Re-verify on DX12 + Vulkan |
| **Release profile sizes, feature trimming, fast `dev` builds** | Yes (measured Mach-O arm64) | Verify ELF x86_64 size, `rust-lld`/`mold`, `objcopy` split debuginfo | Verify PE x86_64 size, `.pdb` split debuginfo |
| **Wayland `iced_layershell 0.19.1` idle CPU/GPU, VRAM, and unmap/remap latency** | No (Linux-only crate) | **Required** (KWin, Sway, Hyprland, niri on `ghost`) | N/A |
| **X11 / XWayland Wine/Proton overlay idle overhead & input-hook wakeups** | No | **Required** (`ghost` with live PoE via Proton) | N/A |
| **DX12 vs Vulkan backend selection, DWM transparent compositing, PoE 1% low FPS impact** | No | N/A | **Required** (live PoE1/PoE2 + WPA/PresentMon) |
| **Hybrid GPU (`LowPower` vs `HighPerformance`) dGPU wake-lock check** | No (unified Apple Silicon) | **Required** (if hybrid laptop) | **Required** (Optimus / AMD switchable) |
| **Atomic 2 MB filter save with real antivirus / NTFS / ext4 `fsync`** | Partial (APFS only) | Verify ext4/btrfs on `ghost` | **Required** (NTFS + Windows Defender) |

---

## 7. Cross-Track Implications

- **R2 (Iced integration & rendering):** Must adopt `iced::daemon` for zero-window idle (`compositor = None`), enforce single-window overlay design (avoiding per-window `image::Cache` duplication), trim `iced` default features (`default-features = false`, `image-without-codecs` + `png`/`webp`), and expose a platform-aware backend default (DX12 candidate on Windows).
- **R3 (Wayland) & R4 (X11/Wine/Proton) & R5 (Windows):** Window/bounds trackers and hotkey hooks must be event-driven (`X11` events, `zwlr_foreign_toplevel_manager_v1` / KWin D-Bus, `SetWinEventHook`) rather than `500 ms` polling loops (avoiding Scalpel's `window-tracker.ts:125` wakeups), and must suppress duplicate bounds events before sending `iced` messages. Clipboard acquisition should use OS clipboard-change events (`WM_CLIPBOARDUPDATE`, `XFixesSelectionNotify`, `ext-data-control-v1`) rather than Scalpel's hardcoded `100 ms` sleep.
- **R6 (Workspace architecture):** Isolate pure-CPU crates (`sift-parse`, `sift-trade`, `sift-filter`, `sift-data`) from `iced`/`wgpu` so `gungraun` and `dhat` CI benchmarks compile and run in seconds without GPU/windowing dependencies. Enforce plugin sandboxing/throttling so plugins cannot drive idle wakeups or `window::frames()` (preventing Scalpel #687).
- **R7 (Item parsing, trade & data):** Implement the 3-tier stat matcher (`phf` + normalized-skeleton `FxHashMap` + `aho-corasick`/`regex-automata`) and versioned `postcard`/`rkyv` local caches; cap Tokio worker threads (`worker_threads(2)`); keep zero-copy slice parsing for items and filters.
- **R9 (UI design system):** Design ornamental chrome to fit within `<= 2` `2048x2048` RGBA8 atlas layers (`<= 32 MiB` VRAM), prefer pre-packed sprite sheets or `Handle::from_rgba` + `image::allocate` pinning, separate static `canvas::Cache` layers from animated elements, animate transform/opacity instead of text-container width, and virtualize long filter/mod lists.
- **R10 (Testing, CI & packaging):** Integrate `dhat` allocation-budget tests, `gungraun` instruction-count benchmarks, binary-size reporting, and Linux/Windows/macOS split-debuginfo packaging (`strip = "symbols"` + external `.dSYM`/`.pdb`/`.debug` symbols) into CI and release workflows.

---

## 8. Sources

### Repository & Reference Codebases (Verified Local Files)
- Sift repo: [`Cargo.toml`](../../Cargo.toml), [`clippy.toml`](../../clippy.toml), [`rust-toolchain.toml`](../../rust-toolchain.toml), [`justfile`](../../justfile), [`mise.toml`](../../mise.toml), [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml), `docs/PLAN.md` (the draft plan, removed in F0).
- Scalpel reference (AGPL-3.0, read-only behavioral evidence):
  - `package.json` (Electron `^32.3.3`, React `^18.3.1`, Node `^22`)
  - `src/main/overlay.ts:470,504-509` (BrowserWindow creation, opacity hide workaround)
  - `src/main/hotkeys.ts:1278-1305` (30 ms Shift release, 10 ms modifier hold, 100 ms copy sleep)
  - `src/main/trade/stat-matcher/mod-matcher.ts:147-180` and `pattern.ts:51-91` (linear per-entry RegExp scan)
  - `src/main/filter/parser.ts:104-199` and `src/main/filter/__fixtures__/test-filter.filter` (`481,908 B`, 10,511 lines)
  - `src/main/client-log/watcher.ts:19` (`500 ms` `fs.watchFile` poll)
  - `src/main/diagnostics.ts:424` (`5000 ms` heartbeat timer)
  - `packages/platform/src/linux/common/wayland/window-tracker.ts:125` (`500 ms` geometry poll)
  - `packages/item-data/poe1.json` (`932 KB`), `poe2.json` (`408 KB`), `src/shared/data/tiers/tiers-poe1.json` (`2.7 MB`)
  - GitHub release `scalpelpoe/scalpel@v1.1.0-rc3` (`Scalpel.AppImage`: `118,091,642 B`, `Scalpel-Setup.exe`: `87,897,514 B`, `app.asar`: `49,556,227 B`)
  - GitHub issue [`scalpelpoe/scalpel#687`](https://github.com/scalpelpoe/scalpel/issues/687) ("CPU/GPU utilization while the game isn't running")
- `electron-overlay-window` reference (MIT): `src/lib/wayland/README.md:12-16,104` (offscreen Chromium -> ARGB8888 shm buffer copies), `src/lib/x11.c:544-569` (`poll()` event loop).

### Resolved Crate Sources (Verified in `~/.cargo/registry/src`)
- `iced 0.14.0`: `Cargo.toml:45-120` (default features, `image` vs `image-without-codecs`, `tiny-skia`), `src/daemon.rs`, `src/application.rs`.
- `iced_winit 0.14.1`: `src/lib.rs:765-777` (`WaitUntil`/`Wait`), `1166-1180` (reactive redraw default), `1203-1255` (`AboutToWait` rebuild on any message), `1395-1417` (`Action::Close` -> `*compositor = None`), `1556-1563` (`Action::SetMode`).
- `iced_wgpu 0.14.0`: `src/window/compositor.rs:84-88,161-163,321` (`PowerPreference::HighPerformance`, `Features::empty()`, `MemoryHints::MemoryUsage`, `desired_maximum_frame_latency: 1`), `src/settings.rs:34-83` (`AutoVsync`, `ICED_PRESENT_MODE`), `src/engine.rs:25-56` (eager 4-pipeline init), `src/lib.rs:95-99` (per-renderer `image::Cache`), `src/image/atlas.rs:13-14,48-74,437-541` (`2048x2048` RGBA8 layers, non-shrinking grow), `src/image/cache.rs:240-264,367-379,584-589` (async worker per-image atlas), `src/image/raster.rs:78-120` (`image::Allocation` pinning & `trim`), `src/text.rs:219-250`.
- `iced_graphics 0.14.0`: `src/text.rs:116-127` (`OnceLock` `FontSystem`), `src/text/cache.rs:42-127` (text shaping cache keys & bounds hashing).
- `iced_widget 0.14.2`: `src/lazy.rs:133-175` (`Lazy` diff skip vs delegated layout).
- `iced_debug 0.14.0`: `src/lib.rs:58-96,204-230` (internal spans and `Debug` formatting warning).
- `cryoglyph 0.1.0`: `src/text_atlas.rs:29-135` (`256x256` initial atlas, 2x growth, LRU eviction).
- `wgpu-core 27.0.3`: `src/instance.rs:104-111,515-535` (Vulkan -> Metal -> DX12 -> GLES registration & sorting), `src/device/global.rs:1820-1828` (`AutoVsync` -> `[FifoRelaxed, Fifo]`).

### Live Crate Versions & External References (Verified 2026-12-21)
- crates.io API (`2026-12-21`): `iced 0.14.0`, `iced_layershell 0.19.1`, `wgpu 31.0.1` (`iced 0.14.0` pins `wgpu 27.0.1`), `criterion 0.8.2`, `divan 0.1.21`, `gungraun 0.20.1` (`iai-callgrind 0.16.2` EOL), `dhat 0.3.3`, `aho-corasick 1.1.5`, `regex-automata 0.4.19`, `phf 0.14.0`, `lasso 0.7.3`, `rkyv 0.8.18`, `postcard 1.2.0`, `mimalloc 0.1.52`, `tracing-tracy 0.12.0`, `rayon 1.12.0`, `tokio 1.55.0`.
- External documentation: Gungraun docs (`docs.rs/gungraun`), `dhat` heap testing (`docs.rs/dhat`), `samply` (`github.com/mstange/samply`), `tracing-tracy` version matrix (`crates.io/crates/tracing-tracy`), CodSpeed (`codspeed.io`), Bencher (`bencher.dev`), `github-action-benchmark` (`github.com/benchmark-action/github-action-benchmark`), `wgpu` pipeline cache tracking (`gfx-rs/wgpu#8526`), Rust Cargo profiles & `split-debuginfo` (`doc.rust-lang.org/cargo/reference/profiles.html`).

### Throwaway Experiment Artifacts (Outside Repo)
- `/private/tmp/sift-research-r8/iced-bench/` (`iced 0.14.0` benchmark app)
- `/private/tmp/sift-research-r8/iced-trimmed/` (trimmed feature-flag profile comparison)
- `/private/tmp/sift-research-r8/measure_iced.py` and `/private/tmp/sift-research-r8/iced_results.json`
- `/private/tmp/sift-research-r8/hotpath-bench/` (filter, item parse, stat match, JSON/`postcard`/`rkyv` microbenchmarks)
