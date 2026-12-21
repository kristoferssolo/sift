# 0004. Shared UI with per-platform shells

- Status: Accepted; the Windows host strategy is Proposed until gate D1
- Date: 2026-12-21
- Deciders: coordinator

## Context

Overlay behavior differs by platform in how surfaces are created and how input passes through, not in widgets. Evidence: [R2](../research/02-iced-integration.md), [R3](../research/03-wayland-layer-shell.md), [R4](../research/04-x11-wine-proton.md), [R5](../research/05-windows-overlay.md), [R10](../research/10-testing-ci-packaging.md).

- Wayland layer-shell needs its own event loop. `iced_layershell` 0.19.1 no longer compiles on a fresh resolve; its successor from the same project, `iced_exwlshell` 0.21.4 (2026-11-06, iced 0.14), supports multiple layer surfaces and runtime changes to input region, keyboard interactivity, layer, anchors and output. It has one main maintainer and breaks its API every few months.
- Stock `iced::daemon` on Windows renders "transparent" windows opaque on DX12 and on AMD Vulkan, takes focus when showing a window, loses custom extended styles whenever winit updates window state, and positions only in logical pixels. wgpu 27 already has a DirectComposition swapchain with premultiplied alpha that iced does not enable.
- On X11, iced's whole-window mouse passthrough would overwrite per-region SHAPE input.

## Decision

1. **The UI is runner-agnostic.** `sift-ui` depends only on iced's core, widget and runtime crates. It exposes `view(state, surface)`, a declarative list of `SurfaceSpec` values (role, placement, input mode, keyboard mode, visibility) and an `InteractiveRegions` widget operation that reports clickable rectangles. No `iced::window` or shell types in views.
2. **One shell per platform, chosen at runtime:**
   - `sift-shell-winit`: macOS development window, X11 and XWayland overlays, Windows overlays.
   - `sift-shell-wayland`: `iced_exwlshell` pinned to an exact version, Linux only, wrapping Sift's message type so shell actions never reach `sift-ui`.
   - `sift-shell` holds the shell trait, `SurfaceSpec` diffing and runtime selection.
3. **Shells apply `SurfaceSpec` diffs** with platform mechanisms: Wayland input regions and keyboard interactivity; X11 SHAPE input regions and window types; Windows extended styles, `SW_SHOWNA`, physical positions and region-driven click-through.
4. **Default layout:** one overlay surface on the game's output, panels laid out relative to the game rectangle inside it. When nothing is visible it is hidden or unmapped with its rendering resources retained; it is destroyed only after the game exits ([ADR 0013](0013-performance-budgets.md)). Separate panel surfaces remain possible per platform where hit testing is cheaper (for example Windows).
5. **Windows host strategy (Proposed):** phase A wraps `iced::daemon` with a small `[patch]` to `iced_wgpu` (DirectComposition) and native hooks. Gate D1 decides, from PoCs W1, W2 and X1, whether to fork `iced_winit` (MIT, about 4k lines) into a Sift-owned host. The result becomes its own ADR.

## Consequences

- Shell crates are the only place window handles and windowing crates appear.
- `iced_exwlshell` upgrades are isolated to one crate; a fork is budgeted if upstream stalls.
- macOS overlay support later adds a shell or extends `sift-shell-winit` without touching views.

## Alternatives considered

- Views calling `iced::window` tasks directly: couples UI to winit and breaks under exwlshell.
- A separate host process per platform (electron-overlay-window's model): exists to avoid Electron symbol clashes; in Rust it only adds IPC and buffer copies.
- Driving layer-shell ourselves through smithay-client-toolkit with `iced_wgpu`: weeks of shell work duplicating exwlshell; kept as the fallback if exwlshell stalls.
- Keeping `iced_layershell` 0.19.1 with pinned winit betas: dead end upstream.

## References

- R2 sections 3.1 and 5 (PoC-M1, W1, W2, X1, L2, L3, D1), R3 section 3, R5 summary, R10 summary item 5
