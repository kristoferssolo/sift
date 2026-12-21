# Benchmarking and performance harness

Sift enforces the performance budgets in [ADR 0013](adr/0013-performance-budgets.md) with four complementary tools:

1. **`divan`** for fast local wall-clock microbenchmarks across macOS, Linux and Windows (`just bench`).
2. **`gungraun`** (Valgrind Callgrind instruction counts) for deterministic Linux CI regression checks (`just bench-ci`).
3. **`dhat`** integration tests for heap allocation count and byte budgets (`just bench-alloc`).
4. **`sift-perf-harness`** for whole-process idle CPU, interrupt wakeups, RSS / physical footprint and frame-time measurements on the compiled `sift` binary.

## Adding a benchmark to a crate

Follow this convention when a roadmap task adds a hot path (item parsing, stat matching, filter loading, trade query building, geometry or token lookups):

### 1. Register dependencies and layer allowlists

In the crate's `Cargo.toml`, add workspace dev-dependencies and `[[bench]]` targets with `harness = false`. Use globally unique target names prefixed with `divan_` and `gungraun_` so `just bench` and `just bench-ci` discover them automatically:

```toml
[dev-dependencies]
divan.workspace = true

[target.'cfg(target_os = "linux")'.dev-dependencies]
gungraun.workspace = true

[[bench]]
name = "divan_<area>"
harness = false

[[bench]]
name = "gungraun_<area>"
harness = false
```

Add `"divan"` and `"gungraun"` (and `"dhat"` if adding an allocation-budget test) to that crate's `external` list in `xtask/layers.toml`, then verify with `cargo xtask layers`.

### 2. Write the `divan` benchmark (`benches/divan_<area>.rs`)

```rust
use divan::black_box;

fn main() {
    divan::main();
}

#[divan::bench]
fn my_hot_path() -> Output {
    compute(black_box(input))
}
```

### 3. Write the Linux-gated `gungraun` benchmark (`benches/gungraun_<area>.rs`)

Gate all `gungraun` imports and macros with `#[cfg(target_os = "linux")]` and provide an empty `fn main() {}` for non-Linux targets so macOS and Windows compile cleanly under `--all-targets`:

```rust
#![cfg_attr(
    target_os = "linux",
    expect(
        clippy::significant_drop_tightening,
        reason = "gungraun #[library_benchmark] macro expansion holds an internal __lock temporary"
    )
)]

#[cfg(target_os = "linux")]
use std::hint::black_box;

#[cfg(target_os = "linux")]
use gungraun::prelude::*;

#[cfg(target_os = "linux")]
#[library_benchmark]
fn my_hot_path() -> Output {
    compute(black_box(input))
}

#[cfg(target_os = "linux")]
library_benchmark_group!(name = my_group, benchmarks = [my_hot_path]);

#[cfg(target_os = "linux")]
main!(library_benchmark_groups = my_group);

#[cfg(not(target_os = "linux"))]
fn main() {}
```

Verify cross-platform compilation before committing:

```bash
just check
just clippy-linux
just clippy-windows
```

### 4. Add a `dhat` allocation-budget test (`tests/alloc_budget.rs`)

Put heap-budget tests in a dedicated integration test file (`tests/alloc_budget.rs`) with a single `#[test]` function and `#[global_allocator] static ALLOC: dhat::Alloc = dhat::Alloc;`. Keeping one `#[test]` per integration test binary ensures `cargo test` does not run sibling threads that allocate concurrently while the global `dhat::Profiler` is active. See `crates/sift-game/tests/alloc_budget.rs` for the reference pattern.

Run allocation-budget tests in release mode with:

```bash
just bench-alloc
```

## Running benchmarks

| Command | Platform | Purpose |
| --- | --- | --- |
| `just bench` | macOS, Linux, Windows | Run all `divan_*` wall-clock benchmarks |
| `just bench-ci` | Linux (requires `valgrind` + `gungraun-runner`) | Run all `gungraun_*` instruction-count benchmarks with `--baseline=main` and `--callgrind-limits=ir=5%` (pass `--callgrind-limits=...` to override) |
| `just bench-ci --save-baseline=main` | Linux | Run `gungraun_*` benchmarks and save/refresh the `main` baseline |
| `just bench-alloc` | macOS, Linux, Windows | Run all `alloc_budget` `dhat` tests in `--release` mode |

When running `just bench-ci` inside a rootless container whose default seccomp profile blocks `personality()` (`setarch`), pass `--security-opt seccomp=unconfined` to the container runtime or pass `--allow-aslr=yes` through `just bench-ci`.

## Measuring the `sift` binary (`sift-perf-harness`)

Build `sift` with the opt-in `perf-probe` feature (compiled out of default release binaries) alongside `sift-perf-harness`, then invoke the harness:

```bash
cargo build --locked --release -p sift-app --features perf-probe
cargo build --locked --release -p sift-perf-harness
target/release/sift-perf-harness --bin target/release/sift --settle-secs 3 --idle-secs 30 --frames 120
```

Pass `--json` for machine-readable output.

### Measurement methods per OS

| OS | Status | Method |
| --- | --- | --- |
| **macOS** | Implemented | Spawns `sift` with `--perf-probe idle` and samples `proc_pid_rusage(pid, RUSAGE_INFO_V4)` (`ri_user_time`, `ri_system_time` converted via `mach_timebase_info`, `ri_resident_size`, `ri_phys_footprint`, `ri_interrupt_wkups`, `ri_pkg_idle_wkups`) while passively counting `Widget::draw()` redraws (plus `view()` calls as a separate diagnostic) on stdout; then runs `--perf-probe frames` to collect `iced::window::frames()` inter-frame deltas and first-frame time. Note: Apple Silicon has unified memory, so `phys_footprint` includes GPU surfaces alongside heap; macOS numbers do not transfer directly to Linux or Windows. |
| **Linux** | Planned stub | Will sample `/proc/<pid>/stat` (`utime + stime` scaled by `sysconf(_SC_CLK_TCK)`), `/proc/<pid>/smaps_rollup` (`Rss`, `Pss`, `Private_Dirty`), `/proc/<pid>/status` (`voluntary_ctxt_switches`), `perf_event_open` / `perf` wakeups, and DRM `fdinfo` (`drm-memory-vram`, `drm-engine-render`) on kernel `>= 6.1`. |
| **Windows** | Planned stub | Will sample `GetProcessTimes`, `GetProcessMemoryInfo` (`WorkingSetSize`, `PrivateUsage`), DXGI `IDXGIAdapter3::QueryVideoMemoryInfo` for dedicated VRAM, and ETW / PresentMon for idle present counts and frame pacing. |
