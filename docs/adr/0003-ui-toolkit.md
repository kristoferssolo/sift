# 0003. UI toolkit: iced 0.14 on wgpu, GPU only

- Status: Accepted
- Date: 2026-12-21
- Deciders: coordinator

## Context

Sift needs a native, GPU-rendered UI with custom textured widgets, animations, multiple surfaces, idle cost near zero and a path to Wayland layer-shell, X11 and Windows overlay windows. Evidence: [R2](../research/02-iced-integration.md), [R8](../research/08-performance.md), [R9](../research/09-ui-design-system.md).

Verified facts (2026-12-21): iced 0.14.0 (2025-12-07) is the latest release, on wgpu 27 and winit 0.30; `iced_winit` 0.14.1 (2026-09-13) fixes a CPU spin; iced master is 0.15.0-dev on wgpu 30 with git-only forks of winit and cosmic-text. A macOS prototype rendered a transparent, undecorated, always-on-top window with a custom widget and shader at 0.0 to 0.02% idle CPU with zero idle redraws.

## Decision

- Use **iced 0.14** with `default-features = false` and the features Sift needs (`wgpu`, `tokio`, `advanced`, `image-without-codecs` plus `png` and `webp`, `svg`, `canvas`, `crisp`, and `x11` or `wayland` on Linux). Require `iced_winit >= 0.14.1`.
- **GPU only.** Do not enable `tiny-skia`; its image clipping and stretching break textured panels, and it would silently drop custom wgpu primitives. wgpu's GL backend is the low-end fallback.
- Custom rendering uses iced's `advanced::Widget` and custom wgpu primitives (9-slice frames, glows, noise) in `sift-widgets`.
- Track iced 0.15. Migrate in a dedicated thread once it is released and `iced_exwlshell` supports it.
- Upstream small, well-scoped iced improvements Sift needs (DirectComposition presentation option, no-activate show, physical positions, X11 window type, per-region input) when the user authorizes GitHub activity on iced.

## Consequences

- Machines without a working GPU driver cannot run Sift until 0.15's `vello_cpu` path is evaluated.
- A yearly iced release cadence means Sift may carry patches between releases ([ADR 0004](0004-shell-architecture.md)).
- Trimming default features drops about 154 crates and gives a 7.4 MiB thin-LTO binary in the prototype.

## Alternatives considered

- egui: immediate-mode redraw model and styling depth fit poorly with a textured, animated design system.
- Slint: strong tooling, but its own DSL and licensing tiers, and weaker fit for overlay windowing.
- Xilem/Masonry/Vello, Dioxus native (Blitz), Makepad: promising but less mature for multi-surface overlay work in 2026.
- A bespoke wgpu + vello + taffy + parley stack: maximum control, months of toolkit work before product work.
- Tracking iced master: depends on unpublished forks; too unstable for a long-lived base.

## References

- R2 sections 2 and 3, R8 experiment 3, R9 prototype notes
