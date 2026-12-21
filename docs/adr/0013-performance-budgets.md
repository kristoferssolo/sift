# 0013. Performance budgets and process lifecycle

- Status: Accepted
- Date: 2026-12-21
- Deciders: coordinator

## Context

An overlay shares CPU, GPU and memory with the game for hours. Scalpel reports idle CPU and GPU use with the game closed (#687), runs 500 ms polling timers and ships 80 to 120 MB installers. Measurements on macOS (Apple M5 Pro, iced 0.14, release builds) are in [R8](../research/08-performance.md); they do not transfer directly to Linux or Windows.

## Decision

- **Lifecycle:** run as an `iced::daemon` with zero windows while the game is not running (measured 9.9 MiB footprint, 0.005% CPU on macOS). Create the overlay surface when the game appears. While the game runs, dismissing the overlay hides it (a hidden window, an unmapped Wayland surface, or an empty input region together with a blank, fully transparent view so no dismissed content stays on screen) and keeps the GPU device, pipelines, atlases and glyph cache alive, so hotkey to first frame stays under one frame. Never close the last surface while the game runs: stock `iced::daemon` drops the whole compositor and device when its last window closes, and recreating them is estimated at 50 to 250 ms on Linux and Windows (14.5 ms measured on macOS), over the 25 ms fail threshold. Destroy surfaces and GPU resources about 10 s after the game exits, so relogs do not churn the device. Whether a mapped but empty surface costs the game direct scanout or VRR is measured in PoC P3; the shell picks hide or unmap per platform from that result.
- **No continuous redraw.** Animations subscribe to frames only while running and unsubscribe when settled; static chrome is cached. Present mode `AutoVsync`.
- **Event-driven platform code.** No polling timers where the OS offers events; any unavoidable poll is justified and measured.
- **Budgets** (targets; hard fail thresholds in parentheses), enforced by benchmarks and periodic measurements on each OS:

| Metric | Target | Fail |
| --- | --- | --- |
| Idle CPU, game closed | < 0.02% of one core | > 0.2% |
| Idle CPU, game running, overlay hidden | < 0.05% | > 0.5% |
| Idle GPU | 0 frames while static | any redraw in 30 s |
| Memory, daemon idle | < 30 MiB RSS | > 50 MiB private |
| Memory, overlay active | < 110 MiB RSS, < 64 MiB VRAM | > 160 MiB or > 128 MiB |
| Process start to ready | < 100 ms | > 300 ms |
| Hotkey to first frame after clipboard arrives | < 10 ms p50, < 16.7 ms p95 | > 25 ms |
| Item parse | < 5 µs p50 | > 100 µs |
| Stat match, 8 mods | < 25 µs cold | > 500 µs |
| Filter load, 2 MB | < 10 ms | > 50 ms |
| Release binary, stripped | < 15 MiB | > 30 MiB |

- **Benchmarks:** divan locally, gungraun (Valgrind instruction counts) in CI for stable regression detection, dhat allocation budgets in tests, tracing spans feeding the diagnostics view, samply and optional Tracy for profiling.
- **Release profile:** thin LTO, `codegen-units = 1`, `panic = "unwind"` (crash reporting needs it), stripped symbols with split debug info kept for symbolication; `[profile.dev.package."*"] opt-level = 2` for fast development builds.

## Consequences

- A cross-OS measurement harness (`sift-perf-harness`) runs on ghost's seat and Windows before the relevant gates.
- Features that need continuous work (animated backdrops, capture) must state their budget.

## Alternatives considered

- Keeping a hidden window alive while the game is closed (Electron style): about 13 times the memory for no user benefit.
- Fat LTO with `panic = "abort"`: smaller binary, loses unwinding for crash reports.

## References

- R8 sections 2.1 to 2.7
