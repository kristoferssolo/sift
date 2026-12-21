# R2: Native Iced integration and custom rendering

Research track R2 for Sift. Date: 2026-12-21. Author: research subagent (Claude Opus 5.5).
Status: research only. Nothing in the Sift repository was changed apart from this report.

Source checkouts used for evidence (read-only, cloned for this track):

- `iced-rs/iced`: tag `0.14.0` (3997291, 2025-12-07), branch `0.14` (head 38237dd2, contains the
  `iced_winit` 0.14.1 release), `master` (1778a675, 2026-12-11, version `0.15.0-dev`). Paths below
  that start with `iced@0.14/` refer to branch `0.14`; `iced@master/` refers to `master`.
- `waycrate/exwlshelleventloop`: `master` (2d3b45f, 2026-12-19), latest tag `v0.21.4`.
- `winit` 0.30.13 and `wgpu-hal` 27.0.4 / `wgpu-types` 27.0.1 from the local Cargo registry, as
  resolved by the experiment in `/private/tmp/sift-research-r2/poc-window`.

## 1. Summary

1. **Keep Iced 0.14 (wgpu) as the UI toolkit.** It is the best fit for reactive, idle-quiet,
   custom-drawn UI in Rust today, and the experiment confirms 0.0% idle CPU on macOS. Pin
   `iced_winit >= 0.14.1`, which fixes an event-loop busy spin. Do not wait for 0.15, which is
   unreleased and depends on git forks of `winit` and `cosmic-text`.
2. **Replace `iced_layershell` 0.19.1 in the plan with `iced_exwlshell` 0.21.x.** The
   `iced_layershell` crate was deprecated in 0.20.0 (August 2026). Its successor has runtime input
   regions, keyboard-interactivity, layer, margin and anchor changes, output targeting, multiple
   surfaces, and xdg toplevels. Pin the exact version: minor releases break the API every few months.
3. **Draw the seam at the Iced `Program` boundary.** Put shared UI and state in crates that depend only
   on `iced_core`, `iced_widget`, `iced_runtime` and, behind a feature, `iced_wgpu`. They never touch
   `iced::window`, `iced_winit`, `iced_exwlshell` or OS handles. Each platform shell turns
   declarative `SurfaceSpec`s and `ShellRequest`s from the core into native surfaces.
4. **Use one process with one shell, chosen at startup.** On Linux, use `iced_exwlshell` when
   `WAYLAND_DISPLAY` is set and `zwlr_layer_shell_v1` is advertised. Otherwise use the winit shell
   (X11 or XWayland). Windows uses the winit shell, and so does macOS for development. Do not mix the
   winit and exwlshell event loops in one process.
5. **Treat stock `iced::daemon` as the PoC vehicle, not the final Windows shell.** Four verified gaps
   block a correct Windows overlay:
   - iced 0.14 forces the DX12 swapchain kind that only supports opaque presentation.
   - iced never sets winit `with_active(false)`, so showing a window activates it.
   - winit rewrites `GWL_EXSTYLE` on every flag change, which erases custom ex-styles.
   - iced exposes only logical positioning.

   Plan for a Sift-owned shell crate, forked from `iced_winit` (MIT, about 4k lines), at the first
   decision gate.
6. **Model click-through as interactive regions, not a window flag.** Widgets publish their hit
   rectangles through an `Operation`, using the pattern `iced_exwlshell` already uses. Each shell maps
   them to its platform mechanism: the Wayland `wl_surface.set_input_region`, an X11 SHAPE input
   region, or Windows `WS_EX_TRANSPARENT` toggled by cursor position. winit's
   `set_cursor_hittest` is all-or-nothing.
7. **Build the design system on stock primitives plus a few custom wgpu primitives.** The stock
   primitives are quads with borders, radii and shadows, linear gradients, images, SVG and
   cosmic-text. The custom primitives are a 9-slice/frame shader, radial glows and an ornament
   atlas. Iced has no native 9-slice or radial gradient. Custom primitives are wgpu-only, so ship
   wgpu-only, keep the GL backend as the low-end fallback, and drop the tiny-skia fallback.
8. **Keep animations idle-friendly.** Use `iced::Animation` and subscribe to `window::frames()` only
   while an animation is running. The experiment shows that frames stop when animations finish.
9. **Run background work on Tokio outside the UI.** Use the iced `tokio` executor feature for UI
   tasks. Long-lived services (trade, clipboard, window tracking) bridge in through
   `Subscription::run` over channels.
10. **Reject the alternatives for now.** egui (look and immediate-mode cost), Slint (licensing and DSL),
    Xilem/Masonry, Blitz and Makepad (maturity) and a bespoke wgpu+vello+taffy+parley stack (cost) do
    not beat Iced for Sift. Revisit only if PoC-R1 shows that Iced cannot reach the visual target.

## 2. Findings

### 2.1 Current Iced release, dependencies and roadmap

Verified facts:

- crates.io (queried 2026-12-21): `iced` 0.14.0 (2025-12-07) is the latest stable. Point releases
  since then: `iced_winit` 0.14.1 (2026-09-13), `iced_tiny_skia` 0.14.1 (2026-09-06), and
  `iced_widget` 0.14.2. `iced_wgpu`, `iced_runtime`, `iced_core` and `iced_graphics` are still
  0.14.0.
- Iced 0.14.0 workspace dependencies (`iced@0.14.0/Cargo.toml:193-238`): `wgpu = "27.0"`,
  `winit = "0.30"`, `cosmic-text = "0.15"`, `cryoglyph = "0.1"` (Iced's glyph atlas, a glyphon
  descendant), `resvg = "0.45"`, `tiny-skia = "0.11"`, `raw-window-handle = "0.6"`, MSRV 1.88.
  Default features (`Cargo.toml:25`): `wgpu`, `tiny-skia`, `crisp`, `web-colors`, `thread-pool`,
  `linux-theme-detection`, `x11`, `wayland`.
- The resolved experiment lock (macOS, toolchain 1.100.0): iced 0.14.0, iced_winit 0.14.1,
  iced_widget 0.14.2, iced_wgpu 0.14.0, winit 0.30.13, wgpu 27.0.1 (core 27.0.3, hal 27.0.4,
  naga 27.0.3), cosmic-text 0.15.0, cryoglyph 0.1.0, resvg 0.45.1, image 0.25.10, tokio 1.55.0,
  438 packages in total.
- `iced_winit` 0.14.1 contains commit 38237dd2, "Fix event loop spin on stale redraw deadlines". In
  0.14.0, a focused text input could peg a core for about 0.5 s per keystroke
  (`iced@0.14/winit/src/lib.rs:284-296`). Sift must resolve 0.14.1 or newer.
- 0.14.0 changelog items relevant to Sift (`CHANGELOG.md`, 0.14.0 section):
  - Reactive rendering (#2662).
  - The `Animation` API (#2757).
  - Headless mode testing (#2698) and end-to-end testing (#3059).
  - Input method support (#2777).
  - Concurrent image decoding and uploading (#3092).
  - The `comet` debugger with presentation and custom performance metrics (#2879, #2881, #2891).
  - The `transparent` field for `window::Settings` (#2728).
  - `window::run` replacing `run_with_handle` (#2718).
  - The `shader::Pipeline` trait (#2876).
  - `x11` and `wayland` feature flags (#2869).
  - Lazy compositor initialization (#2722).
  - Synchronous `Task` execution (#3084).
  - Primitive culling in `column` and `row` (#2611).
- 0.15 is in development: `iced@master/Cargo.toml:170` says `version = "0.15.0-dev"`, with 796
  commits since 0.14.0. The GitHub milestone "0.15" has 124 closed and 11 open issues and no due
  date. `master` depends on `wgpu = "30"` and on **git revisions** of `iced-rs/winit` (a 0.30.13
  fork) and `hecrj/cosmic-text` (`iced@master/Cargo.toml:206-248`). It also adds a `vello_cpu`
  software renderer as a default feature, replacing tiny-skia (`iced@master/Cargo.toml` features
  `vello-cpu`, merge 7dd9754a).

Inference: a 0.15 release needs those forks published or absorbed upstream. Expect at least one
breaking migration in 2027. Budget it as a planned task, not a surprise. `iced_exwlshell` tracks
iced minor versions, so it will gate Sift's upgrade too.

### 2.2 Renderer architecture

- `iced_renderer` selects `fallback::Renderer<iced_wgpu::Renderer, iced_tiny_skia::Renderer>` when
  both features are on. With only `wgpu` on, `iced::Renderer = iced_wgpu::Renderer`
  (`iced@0.14/renderer/src/lib.rs:18-47`).
- Custom wgpu primitives (`iced_wgpu::Primitive` and `primitive::Pipeline`,
  `iced@0.14/wgpu/src/primitive.rs:14-90`) are drawn only by the wgpu backend. Through the fallback
  renderer, the secondary (tiny-skia) path logs "Custom shader primitive is not supported with this
  renderer" and draws nothing (`iced@0.14/renderer/src/fallback.rs:438-458`).
- `iced_wgpu` picks the surface alpha mode in this order: `PostMultiplied`, then `PreMultiplied`,
  then `Auto` (`iced@0.14/wgpu/src/window/compositor.rs:123-137`). Backends can be overridden with
  `WGPU_BACKEND` and the present mode with an env var (`compositor.rs:275-280`). The default power
  preference is `HighPerformance` (changelog #2813). For an overlay that is mostly idle, prefer the
  low-power adapter on hybrid laptops. Note that `PowerPreference::from_env` is honored
  (`compositor.rs:85`).

**Verified gap: Windows transparency on DX12.** `iced_wgpu` creates its instance with
`InstanceDescriptor { backends, flags, ..Default::default() }` (`compositor.rs:55-63`). The derived
`Default` for `Dx12BackendOptions` gives `presentation_system: Dx12SwapchainKind::DxgiFromHwnd`
(`wgpu-types-27.0.1/src/instance.rs:358-365,449-466`). For a `WndHandle` target, the DX12 adapter
reports `composite_alpha_modes: vec![Opaque]` only. `DxgiFromVisual` (DirectComposition) reports
`PreMultiplied` and `PostMultiplied` (`wgpu-hal-27.0.4/src/dx12/adapter.rs:1006-1017`). Iced does
not call `with_env()` on these options, so `WGPU_DX12_PRESENTATION_SYSTEM` has no effect. `master`
does not set the option either (`git grep presentation_system` on `master` finds nothing).

Inference: a stock iced 0.14 window on Windows with the default DX12 backend will render an opaque
background even with `transparent: true`. Workarounds:

- Force Vulkan or GL with `WGPU_BACKEND`. Whether those backends expose a non-opaque alpha mode on
  Win32 depends on the driver, so this is unverified.
- Patch `iced_wgpu` (a one-line change) or build the wgpu instance ourselves in a custom shell.
  The `integration` example builds its own instance, surface, `Engine` and `Renderer`
  (`iced@0.14/examples/integration/src/main.rs:128-158`).

This is the single most important Windows risk for R5.

### 2.3 Window capabilities exposed by Iced 0.14

`window::Settings` (`iced@0.14/core/src/window/settings.rs:34-100`) exposes size, position,
min/max size, `visible`, `resizable`, `decorations`, `transparent`, `blur`, `level`
(`Normal | AlwaysOnBottom | AlwaysOnTop`, `core/src/window/level.rs`),
`exit_on_close_request`, and `platform_specific`. The platform-specific fields are:

| Platform | Fields (`core/src/window/settings/*.rs`) |
| --- | --- |
| Linux | `application_id`, `override_redirect` (X11 only, `linux.rs:10-16`) |
| Windows | `drag_and_drop`, `skip_taskbar`, `undecorated_shadow`, `corner_preference` (`windows.rs:5-21`) |
| macOS | `title_hidden`, `titlebar_transparent`, `fullsize_content_view` (`macos.rs:5-11`) |

These map to winit in `iced@0.14/winit/src/conversion.rs:37-160`. Inner size is
`LogicalSize { size * scale_factor }` (lines 39-42), and the position is converted relative to the
primary monitor.

Runtime window tasks (`iced@0.14/runtime/src/window.rs`) include `open`, `close`, `move_to`
(logical), `resize`, `set_level`, `set_mode`, `gain_focus`, `scale_factor`, `monitor_size`,
`enable_mouse_passthrough` / `disable_mouse_passthrough` (lines 491-501), `raw_id`, and `run`
(lines 463-479).

- `window::run(id, FnOnce(&dyn Window))` gives a value implementing `HasWindowHandle +
  HasDisplayHandle` (`runtime/src/window.rs:195-198`). This is the official seam for native hooks:
  HWND, X11 window id, NSView or wl_surface. It does **not** give the `winit::window::Window`, so
  winit-only methods (physical positioning, IME position, and so on) are not reachable through it.
- Mouse passthrough calls `winit::Window::set_cursor_hittest` on the whole window
  (`iced@0.14/winit/src/lib.rs:1655-1663`). In winit 0.30.13 the per-platform implementations are:
  - Windows: toggles `WS_EX_TRANSPARENT | WS_EX_LAYERED` (`window_state.rs:300-301`).
  - X11: sets an empty or full SHAPE input region (`x11/window.rs:1623-1650`).
  - Wayland: an empty `wl_region` (`wayland/window/mod.rs:585-597`).
  - macOS: `setIgnoresMouseEvents` (`macos/window_delegate.rs:1187-1189`).

  No platform supports partial regions through this API.

Not exposed by iced 0.14, though winit 0.30 supports it:

- `WindowAttributes::with_active(false)` (`winit-0.30.13/src/window.rs:442`). This is only
  implemented on Windows and macOS. On Windows, winit picks `SW_SHOWNOACTIVATE` only on the first
  show when `MARKER_ACTIVATE` is unset, and `SW_SHOW` on every later show
  (`windows/window_state.rs:327-336`). Iced never sets `active`, so every iced-driven show on
  Windows activates the overlay and takes focus from the game.
- X11 `with_x11_window_type` (`_NET_WM_WINDOW_TYPE`, `platform/x11.rs:165`), `with_x11_visual`,
  and `with_x11_screen`.
- Windows `with_owner_window`, `with_no_redirection_bitmap`, and `with_msg_hook` on the event loop
  builder (`platform/windows.rs:225,467,489`).
- Physical `set_outer_position` and `set_inner_size`. iced converts everything as `LogicalPosition`
  (`iced@0.14/winit/src/lib.rs:1553-1561`), which winit resolves with the window's current monitor
  scale factor.

**Verified gap: ex-style clobbering on Windows.** When any winit window flag changes, `apply_diff`
recomputes the styles from winit's own flag set and calls `SetWindowLongW(GWL_STYLE)` and
`SetWindowLongW(GWL_EXSTYLE)` with the complete values (`windows/window_state.rs:398-408`). Flag
changes include visibility, level, hittest and decorations. Any `WS_EX_NOACTIVATE`,
`WS_EX_TOOLWINDOW` or similar bit that Sift sets through `window::run` is silently erased the next
time iced or winit touches a flag.

Mitigations:

- Subclass the HWND (`SetWindowSubclass`) and enforce the bits in `WM_STYLECHANGING`, and return
  `MA_NOACTIVATE` from `WM_MOUSEACTIVATE`.
- Never use iced's visibility, level or passthrough tasks on Windows, and drive them natively
  instead.
- Own the shell.

**Transparency per platform (winit 0.30 plus iced):**

- macOS: works. Verified by the experiment, with Metal reporting a usable alpha mode.
- Wayland (xdg via winit): works when the compositor composites alpha, which is normal.
- X11: needs an ARGB visual and a running compositor. Without a compositor the background is black.
  This is protocol behavior and is not iced-specific; R4 should confirm it on target window managers.
- Windows: see 2.2. DX12 is opaque by default.

**Showing without activation:** possible on Windows only by bypassing iced, and not exposed on X11.
On X11 the equivalent is override-redirect (no focus handling by the window manager) or
`WM_HINTS.input = False` together with `_NET_WM_WINDOW_TYPE_NOTIFICATION` or `_UTILITY`, set
through x11rb before the window is mapped. iced maps on creation when `visible: true`, so create
the window with `visible: false`, set the properties, then map. Mapping must also bypass iced,
because iced's `set_mode` goes through winit.

**DPI:** iced works in logical pixels throughout. `window::scale_factor` returns the winit
monitor scale factor (`lib.rs:1546-1551`), and the app-level `scale_factor` multiplies on top. The
game window is tracked in physical pixels (Win32, X11 and KWin all report physical pixels; Wayland
reports compositor-logical pixels per output). The overlay has to convert using the scale factor of
the monitor the game is on, **not** the overlay's current monitor. Logical moves across mixed-DPI
monitor boundaries are a known source of drift in winit. Recommendation: position natively in
physical pixels, through the HWND or X11 window from `window::run`, or through a Sift shell. Let
iced only receive the resulting `Resized` and `Rescaled` events. `window::Event::Rescaled` exists
(changelog #3001).

### 2.4 Can one iced application drive every target?

| Target | Stock iced 0.14 (`iced::daemon`) | Notes |
| --- | --- | --- |
| (a) macOS regular or floating window for development | Yes, verified | Transparent, undecorated and `AlwaysOnTop` all work (section 2.9). |
| (b) Wayland layer-shell surfaces | No | winit and iced support only `xdg-shell`. Needs `iced_exwlshell` (its README says so) or a Sift sctk shell. |
| (c) X11 override-redirect or topmost | Partly | `override_redirect` and `AlwaysOnTop` are exposed. The window type, input-only regions and map-after-configure need x11rb through `window::run`. |
| (d) Windows layered, topmost, no-activate | Partly, with workarounds | `AlwaysOnTop` and `skip_taskbar` are exposed. DX12 transparency, no-activate show and ex-style persistence are not (section 2.3). |

Integration seams, from least to most control:

1. `iced::daemon(boot, update, view)` plus `window::run` for native handles. This is the cheapest,
   and it is what the experiment uses.
2. `iced_winit::run(program, ...)` with a custom `iced_program::Program` implementation. This gives
   the same control as option 1, and the `Program` trait (`iced@0.14/program/src/lib.rs`) is what
   both `iced_winit` and `iced_exwlshell` consume. Its window run function is internal
   (`iced_exwlshell/src/window.rs:95`, `mod window` is private).
3. A custom shell: own the event loop and surfaces, build `iced_runtime::UserInterface` per surface,
   render with an `iced_wgpu::Engine` and `Renderer`, and drive `Task`s and `Subscription`s with
   `iced_futures::Runtime`. This is the pattern of the official `integration` example. It is also
   effectively what `iced_exwlshell` does for Wayland: about 14k lines across `iced_exwlshell` and
   `exwlshellev`, including its own copy of the iced shell logic (`user_interface.rs`,
   `window_manager.rs`).

Size of what a Sift fork of `iced_winit` would carry (`iced@0.14`): `winit/src/lib.rs` 1908 lines,
`conversion.rs` 1266, `window.rs` 485, `window/state.rs` 261, `proxy.rs` 151, `clipboard.rs` 103.
That is about 4.2k lines, MIT-licensed.

### 2.5 iced_layershell / iced_exwlshell (waycrate/exwlshelleventloop)

Verified facts:

- `iced_layershell` 0.19.1 (2026-07-12) is the **last** release under that name. Since 0.20.0
  (2026-08-29), `iced_layershell` and `iced_sessionlock` are deprecated in favor of
  `iced_exwlshell` (README "Migrating"; `docs/MIGRATION-19.1->20.0.md`). The latest is
  `iced_exwlshell` 0.21.4 (2026-11-06, MIT), compatible with `iced = "0.14"` (workspace
  `Cargo.toml:61-70`). `master` has had further commits since then (2d3b45f, 2026-12-19: key repeat
  from `wl_keyboard` v10).
- Activity: 208 commits since 2026-06-01. Releases 0.18.0 (May), 0.19.0 (July), 0.20.0 (August) and
  0.21.0 (October) each carried "Changed (breaking)" sections and migration guides (`CHANGELOG.md`).
- Bus factor: one maintainer, ShootingStarDragons, authored 199 of the non-bot commits in 2026. The
  next contributor has 23.
- Open issues (7) include #360 "UI is in a frozen state upon launch", #78 "Performance issue?"
  (idle CPU, updated 2026-10-31) and #328 "Software render selection".
- It depends on `smithay-client-toolkit` 0.21.1, `wayland-client` 0.31.15 and `winit-core`
  **0.31.0-beta.5** (a pre-release, used for keymap conversion), per the
  `/private/tmp/sift-research-r2/poc-exwl` dependency tree for `x86_64-unknown-linux-gnu`.
- API surface (`iced_exwlshell/src/actions.rs:290-345`, `settings.rs:57-66`,
  `exwlshellev/src/lib.rs:1770-1784`):
  - Startup `LayerShellSettings`: `anchor`, `layer`, `exclusive_zone`, `size`, `margin`,
    `keyboard_interactivity`, `start_mode`, `blur_option`, and `events_transparent` (an empty input
    region).
  - Runtime actions: `LayoutChange { anchor, size }`, `LayerChange`, `MarginChange`,
    `ExclusiveZoneChange`, `KeyboardInteractivityChange`, `SetInputRegion(RegionActionCB)`,
    `NewLayerShell { settings, id }` (multiple surfaces), `NewPopUp`, `NewBaseWindow` (xdg toplevel),
    `RemoveWindow`, `RedrawWindow`, `ForgetLastOutput`, and `RequestActivationToken`
    (xdg-activation).
  - Output binding: `StartMode::{Active, Background, AllScreens, TargetScreen(name),
    TargetOutput(WlOutput)}`. Per-surface output options apply on `NewLayerShell`. Output tracking
    uses sctk `OutputState` with an `OutputChanged` event and an `output::listen()` subscription
    (0.20.0 changelog).
  - Widget-declared regions: a widget's `operate` can hand an `InputRegionActions` or
    `BlurRegions` value to `Operation::custom`. The shell's `SurfaceRegionsCollector` gathers them
    (`iced_exwlshell/src/surface_regions.rs:18-71`). This is exactly the mechanism Sift needs for
    interactive regions on every platform. It is MIT, so the pattern can be ported with
    attribution.
  - Programming model: the app `Message` must implement
    `TryInto<ExWlShellCustomActionWithId, Error = Message>`. The `#[to_exwlshell_message]` macro
    injects shell variants into the `Message` enum (README "How it works"). It provides
    `application`, `daemon` and `sessionlock` builders, a redraw `Policy` (`redraw.rs`), and
    fractional-scale buffer rounding (78f5c51).
- Coexistence with winit windows in one process: there is no supported path. `exwlshellev` runs its
  own Wayland event loop, and iced's winit loop also wants to own the main thread. Since 0.21,
  `iced_exwlshell` can open xdg toplevels itself (`NewBaseWindow`), so a Wayland session never needs
  winit in the same process. This is an inference from the API, not tested on Linux here.

Comparison with Sift driving layer-shell itself (sctk 0.21 plus `iced_wgpu` plus
`iced_runtime::UserInterface`):

- Pro: Sift controls the event loop, redraw policy, regions and protocol extensions (for example
  `wp_fractional_scale_v1`, `wp_viewporter`, `ext-foreign-toplevel-list`, KWin specifics), with no
  breaking upstream churn and no pre-release `winit-core` dependency.
- Con: it re-implements about 10k lines that already work: keymaps and xkb, IME, clipboard, cursor
  shapes, popups, and per-output surface lifecycle.
- A third option, the `pop-os/iced` fork (COSMIC), integrates sctk layer surfaces into its winit
  shell. Last pushed 2026-12-16, it uses `wgpu = "28.0"` and git-only dependencies such as
  `cosmic-client-toolkit` (`pop-os/iced` `Cargo.toml:279-306`). It is not published and is tuned
  for COSMIC. Rejected.

Recommendation: adopt `iced_exwlshell` behind Sift's shell trait now, pinned with `=0.21.x`. Keep a
sctk-based Sift shell as the documented fallback if the crate stalls or regresses (see the Risks
section).

### 2.6 Custom rendering capabilities

Verified in `iced@0.14` source and in the experiment:

- **Custom `Widget`**: the `advanced` feature gives full `layout`, `update`, `draw`, `operate`,
  `mouse_interaction` and `overlay` hooks. Widget methods take `&mut self` (#3038), and
  `Widget::update` takes `&Event` (#2781). The experiment's `Ornate` widget wraps a child and draws
  quads plus a custom primitive.
- **Renderer primitives**:
  - `fill_quad` with `Border { color, width, radius }`, shadows, and `Background::Color` or
    `Background::Gradient`. `Gradient` has only a `Linear` variant (`core/src/gradient.rs:9-12`), so
    radial gradients need a custom primitive or an image.
  - Text through `text::Renderer`.
  - Images through `image::Renderer::draw_image(Image { handle, filter_method, rotation,
    border_radius, opacity, snap }, bounds, clip)` (`core/src/image.rs:14-38,300-336`).
  - SVG through resvg, rasterized and cached.
  - Meshes, including a cached mesh (#3070).
- **9-slice**: not native. `Image` has no source rectangle or UV crop. The options are:
  1. Pre-slice frames into nine handles (at build time, or at runtime with `image` and
     `Handle::from_rgba`) and compose them in a custom widget. This works in every renderer, but
     risks seams at fractional scales. Use `FilterMethod::Nearest` on edges, or pad the slices.
  2. Write a custom wgpu primitive with a 9-slice shader over an atlas texture. That is one draw,
     supports tiled or stretched edges, gives exact UVs and has no seams, but it is wgpu-only.

  For the design ambition (ornamental borders, textured panels), option 2 is worth it. Prototype
  both in PoC-R1.
- **`shader` widget**: `widget::shader::Program` with `type Primitive` (`widget/src/shader/program.rs`).
  Custom primitives can also be drawn from any custom widget with
  `iced_wgpu::primitive::Renderer::draw_primitive(bounds, primitive)`, which the experiment does
  directly. `Pipeline::new(device, queue, format)` is created once per type, and `prepare` runs per
  frame. `draw` reuses iced's render pass with the viewport and scissor set to the bounds and clip
  (`wgpu/src/primitive.rs:14-90`).
- **`canvas`**: lyon tessellation with `Cache` and `draw_with_bounds` (#3035). Good for charts and
  vector ornaments, and it is cacheable.
- **Text**: cosmic-text 0.15 shaping, swash rasterization and the cryoglyph atlas. Shaping can be
  `Auto`, `Basic` or `Advanced` (#3048). Custom fonts load with `.font(bytes)` on the builder, plus
  `default_font`. IME support has existed since 0.14 (#2777). Inference, to check visually in
  PoC-R1: text uses grayscale antialiasing with no subpixel/ClearType-style rendering, and hinting
  is limited. Game-inspired display faces at large sizes will look fine. Small dense UI text (8 to
  11 px) is where quality must be checked against Electron/Chromium.
- **Animation API**: `iced::animation::Animation<T>` with `go` / `go_mut`, `is_animating(at)`,
  `interpolate(start, end, at)`, easing, `duration`, `delay`, `repeat` and `auto_reverse`
  (`core/src/animation.rs:11-143`). Drive it from `window::frames()` only while animating.
- **Subscriptions and Tokio**: the `tokio` feature makes Tokio the default executor
  (`futures/src/backend/native/tokio.rs`). `time::every` and `time::repeat` are available, along
  with `Subscription::run` over streams and `filter_map` (#2981). `Task::perform` and `Task::run`
  bridge futures and streams, and `sipper` gives progress-reporting tasks (#2805).
- **Testing**: `iced_test` 0.14.0 has a `Simulator` that builds a headless `UserInterface` with a
  renderer chosen by `ICED_TEST_BACKEND` (`test/src/simulator.rs:76-92`), plus an end-to-end
  `Emulator`. This is useful to R10 for snapshot tests on CI without a window system.

### 2.7 Idle behavior

- Redraws are on demand. Widgets request `RedrawRequest::{NextFrame, At(Instant), Wait}`
  (`iced@0.14/winit/src/window.rs:199-208`). The loop uses `ControlFlow::Wait` or
  `WaitUntil(earliest redraw_at)` (`lib.rs:722-745`). Without input, subscriptions or animations,
  the process sleeps in the OS event wait.
- Sources of wakeups to design around:
  1. `window::frames()` while subscribed. Subscribe conditionally.
  2. A focused text input blinks its cursor, scheduling `redraw_at` about twice a second. Before
     0.14.1 this could spin (section 2.1).
  3. `time::every` timers.
  4. Pointer motion over the surface. In passive mode the overlay is click-through and receives
     nothing.
  5. External channels through `Subscription::run`. Each message causes `update`, then `view` and
     layout, but only a redraw if something changed.
- Experiment measurements (macOS 27.3, Apple Silicon, release build, single 420x220 transparent
  window): `ps` sampled 0.0% CPU over five seconds of idle, with a total CPU time of 0.19 s, 0.23 s
  after some hover. RSS was about 85 MB, mostly the Metal device and the font system. Frames came
  only during hover animations, at about 117 fps on a 120 Hz display, and none between 0.33 s and
  7 s while idle (log in `/private/tmp/sift-research-r2/poc-window/run.log`). GPU idle was not
  measured; R8 should use platform tools.
- `iced_exwlshell` has its own redraw loop and policy. Its idle behavior must be measured separately
  (issue #78). Do not assume that `iced_winit`'s fixes apply to it.

### 2.8 Integration options compared

Criteria: overlay needs (surface roles, input regions, no-activation, physical placement,
multi-output), custom textured design, text quality, animation, idle cost, long-term maintenance.

| Option | Overlay fit | Design fit | Idle | Maintenance | Verdict |
| --- | --- | --- | --- | --- | --- |
| 1. `iced::daemon` + native hooks everywhere (no layer-shell) | Fails on Wayland-native. Windows gaps (2.3). | Full Iced | Good | Lowest code, but hooks fight winit state | PoC only |
| 2. `iced_exwlshell` on Wayland + `iced_winit` elsewhere, shared core | Good on Wayland. Windows and X11 gaps remain. | Full Iced | Good on winit, exwlshell unmeasured | Two upstream shells. exwlshell churn. | **Start here** |
| 2b. Option 2 with Sift's own fork of `iced_winit` (`sift-shell-winit`) | Closes every winit-side gap (activation, DX12 visual, physical coordinates, msg hook, X11 window type before map) | Full Iced | Good | About 4k lines owned. Rebase per iced minor. | **Target after gate D1** |
| 3. Fully custom shells (sctk, x11rb, windows-rs, AppKit) embedding `iced_runtime` + `iced_wgpu` | Best control | Full Iced | Best, since Sift owns the wakeups | Highest: keyboard, IME, clipboard and DPI per OS | Only for the Wayland fallback, or if winit itself blocks |
| 4a. egui (0.38.1) | `egui_overlay`-style crates exist. Same windowing problems. | Immediate mode. A distinctive textured look is costly. Retained caching is manual. | Reactive mode is fine. Active interaction repaints everything. | Mature | Reject |
| 4b. Slint (1.19.1) | Its own backends. No layer-shell. | Strong DSL and good rendering | Good | GPL, royalty-free or commercial licensing, which clashes with Sift's MIT/Apache distribution model. A separate DSL. | Reject |
| 4c. Xilem / Masonry (0.5.0) + Vello (0.12.1) | No overlay windowing | Excellent 2D quality (Vello, parley) | Unknown | Pre-1.0, frequent breaks. Vello's compute path stresses weak iGPUs and Wine setups. | Watch |
| 4d. Dioxus native / Blitz (0.8.0-alpha.4, blitz-dom 0.3.0-beta.8) | No | CSS styling is attractive for a design system | Unknown | Alpha | Watch |
| 4e. Makepad (1.0.0, 2025-05) | No | Shader-first visuals | Good | Idiosyncratic. Slow release cadence. | Reject |
| 4f. Bespoke wgpu + vello + taffy (0.17.0) + parley (0.14.0) | Whatever Sift builds | Maximum | Whatever Sift builds | Widgets, focus, IME, a11y and text editing from scratch: person-years | Reject |

### 2.9 Feasibility experiment (macOS)

Location: `/private/tmp/sift-research-r2/poc-window` (`src/main.rs`, `Cargo.toml`, `run.log`).

- Dependencies: `iced = { version = "0.14", default-features = false, features = ["wgpu", "tokio",
  "advanced", "image", "svg", "canvas", "crisp", "thread-pool", "x11", "wayland"] }`,
  `iced_wgpu = "0.14"`, `raw-window-handle = "0.6"`. Exact resolved versions are in section 2.1.
- Contents:
  - An `iced::daemon` that opens a window with `decorations: false`, `transparent: true`,
    `level: AlwaysOnTop`, `resizable: false`, a specific position, and macOS `title_hidden`,
    `titlebar_transparent` and `fullsize_content_view`.
  - A theme style with a `Color::TRANSPARENT` background.
  - A custom `Ornate` widget that wraps a child and draws a translucent quad with a bronze border, an
    inner hairline, and a custom wgpu `Glow` primitive. The primitive is a WGSL fullscreen triangle
    with a radial falloff in premultiplied alpha, a uniform buffer and a `PREMULTIPLIED_ALPHA_BLENDING`
    target.
  - `Animation<bool>` on hover, driven by `window::frames()` only while animating.
  - `window::run` to classify the raw handle.
  - `window::enable_mouse_passthrough` on the `p` key.
  - Auto-exit through `time::every`.
- Results:
  - `cargo build` and `cargo build --release` succeeded on the first attempt, with one
    unused-import warning in the probe. The release build took about 17 s with a warm registry.
  - A future-incompatibility warning comes from `block` 0.1.6, through
    `metal 0.32 -> wgpu-hal 27 -> wgpu 27`, on macOS only.
  - The app ran under a timeout and printed `native window handle: AppKit(NSView)`.
  - The animation produced frames only while active, and idle CPU was 0.0% (section 2.7).
  - Not visually verified: whether the desktop showed through. No screenshot was taken. Validate
    by eye when the PoC is rerun interactively.
- API surprises:
  1. `window::run` gives raw handles only, not the winit window.
  2. A custom primitive compiles against `iced::Renderer` only when the renderer type supports
     `iced_wgpu::primitive::Renderer`. With tiny-skia enabled, it compiles but is silently skipped
     at runtime on fallback.
  3. The wgpu 27 `RenderPipelineDescriptor` still uses `multiview` and `cache` fields. Copy from
     iced 0.14 examples, not from newer wgpu docs, because master is on wgpu 30.
  4. `daemon` needs `.title(...)` per window, and `view` receives a `window::Id`.
- An `iced_exwlshell` 0.21.4 manifest resolves against iced 0.14 on crates.io
  (`/private/tmp/sift-research-r2/poc-exwl`). It was not compiled: building needs a Linux target and
  Wayland headers, which this track was not allowed to install globally.

## 3. Recommendations

### 3.1 Architecture: where the seam sits

```text
sift-core        pure state machine: AppState, Message, update() -> Vec<Effect>; no iced types
                 beyond what views need (or none, see R6)
sift-ui          views and design-system widgets; depends on iced_core, iced_widget,
                 iced_runtime (Task), optional feature "wgpu-primitives" -> iced_wgpu.
                 Exposes: fn view(&State, SurfaceId) -> Element<Message>
                          fn surfaces(&State) -> Vec<SurfaceSpec>
                          InteractiveRegions widget operation (port of exwlshell's pattern)
sift-shell       trait OverlayShell + shared types: SurfaceSpec, Placement, InputMode,
                 KeyboardMode, ShellRequest, ShellEvent, PhysicalRect, OutputId, ScaleFactor
sift-shell-winit Windows, X11/XWayland, macOS dev. Phase A: wraps iced::daemon + native hooks.
                 Phase B (after gate D1): fork of iced_winit with Sift hooks.
sift-shell-wayland  wraps iced_exwlshell (cfg linux); fallback plan: own sctk shell
sift (bin)       picks the shell at runtime; wires Tokio services
```

`SurfaceSpec` (data, no OS types):

- `id`
- `role`: `Overlay` (game-covering canvas), `Panel` (price card or filter panel), `Settings`
  (regular window) or `Tooltip`
- `placement`: `GameRelative { rect: PhysicalRect, game: GameId }`, `OutputAnchored { output, anchor,
  margin }` or `Free`
- `input`: `Passive` (click-through), `Regions` (from the widget operation) or `Interactive`
- `keyboard`: `None`, `OnDemand` or `Exclusive`
- `visible`

Shells diff the previous and next specs and apply the changes:

- winit and Windows: create the window hidden, apply ex-styles, show with `SW_SHOWNA`, position in
  physical pixels, toggle `WS_EX_TRANSPARENT` from the regions and the global cursor.
- X11: window type and `WM_HINTS` before map, SHAPE input regions, override-redirect only where the
  window manager misbehaves.
- Wayland: layer, anchors, margins, keyboard interactivity, input region and output.

Why there: every overlay difference is about surfaces and input, not widgets. Keeping `sift-ui`
free of `iced::window` and `iced_exwlshell` types means the shell can move from option 2 to 2b to 3
without touching views. The shell-specific `Message` requirement of `iced_exwlshell` (the injected
variants) stays inside `sift-shell-wayland`. It wraps `sift_core::Message` in its own enum and
translates `ShellRequest` into `ExWlShellCustomAction`.

Alternatives considered:

- Let views call `iced::window` tasks directly. This is simpler, but it couples UI to winit and
  breaks on exwlshell.
- One big fullscreen overlay per game versus many small surfaces. Keep both possible through
  `role`. Default to one `Overlay` surface plus separate `Panel` surfaces where the platform hit
  testing makes that cheaper. On Windows in particular, per-panel windows avoid cursor polling.
  Scalpel uses several Electron windows and toggles whole-window mouse ignoring (described from
  `src/main/overlay.ts:197-272`, AGPL, not copied).

### 3.2 Toolkit and features

- iced `0.14` with `default-features = false`, plus features `wgpu`, `tokio`, `advanced`, `image`,
  `svg`, `canvas`, `crisp`, and `x11` / `wayland` on Linux only. Add `debug` (comet) in dev
  profiles.
- Exclude `tiny-skia`. A software path is not worth silently losing custom primitives. The GL
  backend covers weak or old GPUs. Revisit when 0.15's `vello_cpu` lands, if R8 shows that GPU
  init fails on real user systems.
- Pin in the lockfile: `iced_winit >= 0.14.1` and `iced_exwlshell = "=0.21.4"` or newer, after
  review.
- Upstream contributions worth making, because they shrink Sift's fork:
  - Expose `Dx12BackendOptions.presentation_system` (or use `with_env()`) in `iced_wgpu`.
  - Add `window::Settings.active` (no-activate show).
  - Add a physical `Position` variant.
  - Add X11 `window_type`.
  - Add a per-region `set_input_region` task.

  These are small, well-scoped PRs, and Iced already has related open issues (#2283, #3443). Any
  GitHub action needs user authorization.

### 3.3 Rendering approach for the design system (input for R9)

- Use stock quads, borders, shadows and linear gradients for most chrome.
- Use one `sift_ui::gfx` module of custom wgpu primitives:
  - `FramePrimitive`: 9-slice with tile or stretch modes, atlas-backed, tint and opacity.
  - `GlowPrimitive`: radial and edge glows.
  - `NoisePrimitive`: procedural texture overlay, optional.
- Batch per pipeline. Instance data goes in a single buffer, prepared in `prepare`.
- Keep artwork in a texture atlas built at compile time (`build.rs`) to keep startup and VRAM
  predictable. Load SVG only for monochrome icons.
- Embed fonts with `include_bytes!` and register them at boot. Verify small-size legibility in
  PoC-R1.

### 3.4 Async and services

- The UI receives service output through `Subscription::run(|| stream_from_channel)`. Services own
  their Tokio tasks, cancellation and backoff. Iced tasks are only used for request and response
  calls initiated by the UI.
- Keep `update` synchronous and cheap. R8 should budget for `view` and layout cost on every message.

## 4. Risks and unknowns

| # | Risk | Likelihood | Impact | How to retire |
| --- | --- | --- | --- | --- |
| K1 | Windows DX12 swapchain is opaque, so the overlay renders a solid background | High (verified in source) | Critical on Windows | PoC-W1. Try `WGPU_BACKEND=vulkan` and `gl`, then a patched `iced_wgpu` or own instance with `DxgiFromVisual`. |
| K2 | Overlay steals focus from PoE when shown on Windows (iced never sets `active`, and winit uses `SW_SHOW`) | High (verified in source) | Critical | PoC-W1. Native `ShowWindow(SW_SHOWNA)`, `WS_EX_NOACTIVATE`, `WM_MOUSEACTIVATE` subclass. Otherwise fork the shell. |
| K3 | winit rewrites `GWL_EXSTYLE` and erases custom bits | High (verified) | High | Subclass with a `WM_STYLECHANGING` guard, or the shell fork. Test toggling level and hittest after setting the bits. |
| K4 | `iced_exwlshell` churn: breaking minors every 2 to 3 months, a single maintainer, a pre-release `winit-core` dependency | High | Medium to high | Pin exactly. Isolate behind `sift-shell-wayland`. Keep a written sctk-shell fallback plan. Contribute fixes upstream. |
| K5 | `iced_exwlshell` idle CPU or frozen-launch bugs (#78, #360) | Medium | Medium | PoC-L2 measures idle CPU per compositor (KWin, Hyprland, Sway, niri). |
| K6 | Mixed-DPI drift from logical positioning | Medium | High (misaligned overlay) | Native physical positioning in the shell. PoC-W1 and PoC-X1 move the game across monitors with different scales. |
| K7 | X11 without a compositor shows a black, not transparent, background | Medium (bare WMs) | Medium | Detect `_NET_WM_CM_S{n}` ownership and degrade to opaque panels with no full-screen canvas. R4 owns this. |
| K8 | Text quality at small sizes below expectation (grayscale AA) | Medium | Medium (aesthetics) | PoC-R1 compares side by side with Chromium on Windows and Linux. Mitigate with larger base sizes, tuned fonts, or a custom text primitive later. |
| K9 | Iced 0.15 migration cost (wgpu 30, winit fork, renderer changes) | Certain, at an unknown time | Medium | Keep custom primitives in one module, because the wgpu API moves. Track the milestone. Schedule the migration only after `iced_exwlshell` supports 0.15. |
| K10 | Custom primitives invisible on a fallback renderer or GL quirks | Low (tiny-skia excluded) | Medium | Exclude tiny-skia. CI renders snapshots with the wgpu headless backend (R10). |
| K11 | Two winit lines in one Linux binary (winit 0.30 and winit-core 0.31 beta) cause size or symbol conflicts | Low | Low | Check `cargo tree -d` and binary size in PoC-L3. |
| K12 | Per-region click-through on Windows through cursor polling adds latency or misses fast clicks | Medium | Medium | PoC-W2 compares a low-level mouse hook, `GetCursorPos` polling at the display rate during `Regions` mode, and per-panel windows. |
| K13 | 85 MB baseline RSS (macOS Metal) is higher than expected | Medium | Low to medium | R8 measures on Windows and Linux. Try lazy compositor init (#2722) and font subsetting. |

## 5. Proof-of-concept candidates

| ID | Scope | Success criteria | Platform |
| --- | --- | --- | --- |
| PoC-M1 (extend the existing probe) | Shared `sift-ui` crate with no shell imports. An `InteractiveRegions` operation. Two surfaces (overlay and panel) from `SurfaceSpec`. An animated panel open and close. | Builds with the strict Clippy config. Idle CPU 0% between animations. Regions are logged correctly on layout change. A screenshot shows the desktop through the transparent areas. | macOS |
| PoC-R1 | Design primitives: 9-slice wgpu primitive versus pre-sliced images, glow, an atlas, an embedded display font and a body font, a dense price card mock (after the user picks a mock) | No seams at scales 1.0, 1.25, 1.5 and 2.0. Frame prepare and draw under 1 ms for a full panel (comet metrics). Small text legible next to a Chromium reference. | macOS first, then Windows and Linux |
| PoC-W1 | Windows overlay window from `iced::daemon` over a borderless test window: transparency on DX12, Vulkan and GL; no-activate show; topmost; `skip_taskbar`; ex-style persistence after level and hittest changes; physical positioning on mixed-DPI monitors | Background shows through on at least one backend without patches, or through a 1-line `iced_wgpu` patch. Foreground window unchanged after show, click and hide. Bits survive 100 flag toggles. Position error at most 1 px across a monitor move. | Windows |
| PoC-W2 | Windows per-region click-through strategies (polling, hook, per-panel windows) | Clicks outside regions reach the game, and clicks inside never leak. Measured latency and idle CPU. | Windows |
| PoC-X1 | X11/XWayland: winit window with x11rb-set `_NET_WM_WINDOW_TYPE`, `WM_HINTS.input=False` and a SHAPE input region from `InteractiveRegions`, created hidden and then mapped; with and without override-redirect; KWin X11, Xfce or i3 with and without picom | Stays above Wine PoE (or a stand-in). Never takes focus. Per-region click-through works. Transparency detected correctly. | Linux (ghost) |
| PoC-L2 | Wayland via `iced_exwlshell` 0.21: Overlay-layer surface anchored on all edges on the game's output, `KeyboardInteractivity::None` toggled to `OnDemand` on explicit interaction, input region from the widget operation, a second `Panel` surface | Works on KWin, Hyprland, Sway and niri. Idle CPU near 0. No frozen launch. Keyboard focus returns to the game after dismissal. | Linux (ghost) |
| PoC-L3 | Single binary with runtime shell selection between winit X11 and exwlshell | One build runs on Wayland (layer-shell) and X11 sessions. `cargo tree -d` reviewed. Binary size recorded. | Linux |
| PoC-D1 (decision gate) | From the PoC-W1, W2 and X1 results, decide whether to stay on `iced::daemon` + hooks (option 2) or fork `iced_winit` into `sift-shell-winit` (option 2b) | Written ADR listing each gap and whether a workaround or the fork is needed | Coordinator |

## 6. Platform verification matrix

| Item | macOS now | Needs Linux (ghost) | Needs Windows |
| --- | --- | --- | --- |
| Crate resolution, compile, Clippy for shared crates | Yes | Linux-only cfg code (exwlshell, x11rb) needs a Linux build or CI | Windows-only cfg code needs a Windows build or CI |
| Shared UI, design primitives, animation, idle CPU behavior | Yes (Metal) | Re-measure on Vulkan and GL | Re-measure on DX12, Vulkan and GL |
| Transparent undecorated always-on-top window | Yes (verified compile and run) | X11 ARGB with and without a compositor; Wayland layer-shell | DX12 alpha mode issue (K1) |
| Click-through (whole window) | Yes (`setIgnoresMouseEvents`) | X11 SHAPE, Wayland input region | `WS_EX_TRANSPARENT` |
| Per-region input | Simulate (log regions) | Real | Real (K12) |
| No-activation show and focus retention | Partial (macOS semantics differ) | X11 window type and hints; layer-shell keyboard interactivity | Real (K2, K3) |
| Physical positioning and mixed DPI | Partial (Retina plus an external monitor) | Fractional scaling on Wayland and X11 | Per-monitor DPI v2 |
| Live PoE1 and PoE2 (Wine/Proton) | No | Yes | Yes |
| Headless snapshot tests (`iced_test`) | Yes | Yes (CI) | Yes (CI) |

## 7. Cross-track implications

- **R3 (Wayland):**
  - The plan must switch from `iced_layershell` 0.19.1 to `iced_exwlshell` 0.21.x.
  - The input region, keyboard interactivity, output targeting and xdg-activation APIs listed in
    2.5 are what R3's compositor matrix should exercise.
  - Moving an existing layer surface to another output requires destroying and recreating it.
    That is protocol behavior; R3 should confirm it.
- **R4 (X11/Wine):** iced exposes only `override_redirect`. The window type, `WM_HINTS`, SHAPE input
  and the hidden-then-map ordering need x11rb on the handle from `window::run`, or the shell fork.
  Detect the absence of a compositor.
- **R5 (Windows):** K1 (DX12 opaque), K2 (activation), K3 (ex-style clobbering) and K6 (DPI) are
  verified in source and should be the first Windows tests. `with_msg_hook` and `with_owner_window`
  are available only with a Sift-owned winit shell.
- **R6 (workspace):** the crate split in 3.1. Keep `iced_wgpu` behind a feature in `sift-ui`. Shell
  crates are cfg-gated. Avoid exposing `iced_exwlshell` macros outside `sift-shell-wayland`. Expect
  two winit lines in the Linux graph.
- **R8 (performance):** baseline numbers from 2.7 (0% idle, about 85 MB RSS on macOS). Measure
  exwlshell idle separately. A text cursor blink causes about 2 Hz redraws while an input is
  focused. Choose a low-power adapter for an idle overlay.
- **R9 (design system):** available primitives and gaps (no 9-slice, no radial gradient). Custom
  primitives live in one module and are wgpu-only. An atlas plus embedded fonts.
- **R10 (testing, CI, packaging):** `iced_test` `Simulator` and `Emulator` for headless UI tests
  with `ICED_TEST_BACKEND`. CI should cross-build all three shells. The `block` 0.1.6 future-incompat
  warning on macOS will surface in CI logs.

## 8. Sources

Crates.io API (queried 2026-12-21): `iced`, `iced_winit`, `iced_wgpu`, `iced_runtime`, `iced_core`,
`iced_graphics`, `iced_tiny_skia`, `iced_test`, `iced_layershell`, `iced_exwlshell`, `exwlshellev`,
`iced_wayland_subscriber`, `layershellev`, `iced_sessionlock`, `winit`, `wgpu`, `cosmic-text`,
`cryoglyph`, `smithay-client-toolkit`, `raw-window-handle`, `egui`, `eframe`, `slint`, `xilem`,
`masonry`, `vello`, `vello_cpu`, `parley`, `taffy`, `blitz-dom`, `dioxus-native`,
`makepad-widgets` (`https://crates.io/api/v1/crates/<name>`).

Iced (`https://github.com/iced-rs/iced`):

- `CHANGELOG.md` at tag `0.14.0`, the 0.14.0 section.
- `Cargo.toml` at `0.14.0` (lines 25, 158-238) and at `master` (lines 20-80, 170-248).
- `core/src/window/settings.rs`, `core/src/window/settings/{linux,windows,macos}.rs`,
  `core/src/window/level.rs`, `core/src/image.rs`, `core/src/gradient.rs`, `core/src/animation.rs`.
- `runtime/src/window.rs` (lines 195-198, 463-501).
- `winit/src/conversion.rs` (lines 37-160) and `winit/src/lib.rs` (lines 284-296, 722-745,
  1530-1663) on branch `0.14`.
- `winit/src/window.rs` (lines 199-208, 307).
- `wgpu/src/primitive.rs`, `wgpu/src/window/compositor.rs` (lines 55-137, 275-280).
- `renderer/src/lib.rs`, `renderer/src/fallback.rs` (lines 438-458).
- `widget/src/shader/program.rs`, `test/src/simulator.rs`, `examples/integration/src/main.rs`,
  `examples/custom_shader`, `examples/custom_widget`.
- Commit 38237dd2 (event loop spin fix, `iced_winit` 0.14.1).
- GitHub milestones (API): 0.15 with 124 closed and 11 open issues. Issues #2087, #2283, #3443.

exwlshelleventloop (`https://github.com/waycrate/exwlshelleventloop`):

- `README.md`, `CHANGELOG.md` (0.17.1 through 0.21.4), `docs/MIGRATION-19.1->20.0.md`,
  `docs/MIGRATION-20.0->21.0.md`, `Cargo.toml` (lines 19-70).
- `iced_exwlshell/src/actions.rs` (lines 280-345), `settings.rs` (lines 7-66),
  `surface_regions.rs`, `redraw.rs`, `window.rs` (lines 95-145), `build_pattern/daemon.md`.
- `exwlshellev/src/lib.rs` (lines 1770-1795).
- `iced_examples/input_regions/src/main.rs`.
- Open issues #78, #317, #328 and #360. `git shortlog` since 2026-01-01.

winit 0.30.13 (crates.io source):

- `src/window.rs:430-446`, `src/platform/x11.rs:116-240`, `src/platform/windows.rs:174-540`.
- `src/platform_impl/windows/window_state.rs` (lines 116-123, 248-336, 398-408).
- `src/platform_impl/windows/window.rs` (lines 135-144, 632-642, 1324).
- `src/platform_impl/linux/x11/window.rs:1623-1650`,
  `src/platform_impl/linux/wayland/window/mod.rs:585-597`,
  `src/platform_impl/macos/window_delegate.rs:1187-1190`.

wgpu 27 (crates.io source): `wgpu-types-27.0.1/src/instance.rs` (lines 16-63, 281-299, 358-490) and
`wgpu-hal-27.0.4/src/dx12/adapter.rs:1006-1017`.

pop-os/iced (GitHub API): repository metadata, `Cargo.toml` (lines 201-308),
`winit/src/platform_specific/wayland/`.

Reference repositories (read-only):

- electron-overlay-window (MIT): `FORK.md`, `src/index.ts` lines 105-130 (window options), 255-320
  and 480-515 (attach, focus and blur behavior).
- Scalpel (AGPL-3.0, behavior only, nothing copied): `src/main/overlay.ts` lines 197-272.

Experiments:

- `/private/tmp/sift-research-r2/poc-window/` (`Cargo.toml`, `Cargo.lock`, `src/main.rs`, `run.log`).
- `/private/tmp/sift-research-r2/poc-exwl/` (manifest and resolution only).
- Source clones: `/private/tmp/sift-research-r2/src-refs/{iced,exwlshelleventloop}`.
