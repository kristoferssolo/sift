# 0009. Runtime, persistence and settings

- Status: Accepted (shared Tokio runtime validated by Q3 on 2026-12-21), database access superseded by [0014](0014-sqlx-for-sqlite.md)
- Date: 2026-12-21
- Deciders: coordinator

## Context

Sift runs for hours next to the game, talks to several HTTP services, watches files, stores settings, caches responses and must report failures well. Evidence: [R6](../research/06-workspace-architecture.md), [R8](../research/08-performance.md), [R10](../research/10-testing-ci-packaging.md).

## Decision

- **Runtime:** one Tokio runtime (2 worker threads named `sift-rt`) owned by `sift-app`, shared with iced through a custom `iced::Executor` (`SharedTokioExecutor` in `sift-shell-winit`, attached via a thread-local RAII handle guard). Core services are Tokio tasks with `CancellationToken`s and bounded channels. Domain crates stay sans-IO and synchronous; `sift-core` drives their state machines.
- **UI boundary:** the UI receives a `watch` snapshot of app state plus a bounded event stream, and sends `Command`s. `update` stays cheap and synchronous; background events are deduplicated before they reach the UI because every message rebuilds open views.
- **Settings:** TOML files with a schema version and ordered migrations, atomic writes (temp file plus rename), per-game sections. `toml_edit` when comment preservation matters.
- **Databases:** rusqlite (bundled SQLite) behind actor threads in `sift-store`, with two files: `state.db` (profiles, history, layout, plugin storage; backed up) and `cache.db` (HTTP and derived data; safe to delete). Migrations via `rusqlite_migration`.
- **Errors:** `thiserror` enums per library crate, `color-eyre` only in the binary. Source errors are preserved.
- **Observability:** `tracing` everywhere; `sift-diag` assembles the subscriber with a reloadable filter, rolling file logs, an in-memory ring buffer for an in-app diagnostics view, and optional Tracy. A panic hook writes crash files now; minidumps arrive behind a feature before public builds. `sift diagnose` writes a redacted bundle for bug reports and live gate evidence.
- **Single instance and IPC:** a local socket (`interprocess`) with a versioned protocol. `sift ctl <action>` lets users bind hotkeys in their compositor when global shortcuts are unavailable; the same socket carries phase 1 plugin events.

## Validation (2026-12-21)

Task Q3 validated the shared runtime on macOS 27.3 (Apple M5 Pro, 18 CPU cores, 24 GiB unified RAM, Rust `1.100.1`, `iced 0.14.0`, `iced_winit 0.14.1`, `tokio 1.55.0`). A `--release` A/B harness built against `sift-core`, `sift-ui` and `sift-shell-winit` compared the shared 2-worker `sift-rt` runtime against two runtimes (a 2-worker app runtime plus iced's default `tokio::runtime::Runtime::new()` executor, which spawns 18 workers on this machine). Following [R8](../research/08-performance.md), idle runs settled before sampling via Darwin `proc_pid_rusage(RUSAGE_INFO_V4)` and `proc_pidinfo(PROC_PIDTASKINFO / PROC_PIDTHREADINFO)` in interleaved runs, and core-event-to-UI-update latency measured wall-clock elapsed time from `CoreHandle::commands` send through `sift_core::run`, `watch` notification, iced's subscription stream, `iced_winit::Proxy` and `update()`.

| Workload / Metric | Shared runtime (2 workers) | Separate runtimes (2 + 18 workers) | Delta |
| --- | --- | --- | --- |
| Daemon idle (15 s, n=3, 3 s settle): CPU p50 (% of 1 core) | 0.028% (min 0.020%, max 0.036%) | 0.037% (min 0.032%, max 0.039%) | -24% |
| Daemon idle: interrupt wakeups/s p50 | 0.267/s (view/update 0/0) | 0.267/s (view/update 0/0) | 0% |
| Daemon idle: OS threads p50 | 5 | 23 | -18 (-78%) |
| Daemon idle: RSS / `phys_footprint` p50 | 60.3 / 9.77 MiB | 59.5 / 10.27 MiB | +0.8 / -0.50 MiB |
| Window open idle (30 s, n=3, 3 s settle): CPU p50 (min-max) | 0.119% (0.037-0.386%) | 0.017% (0.013-0.270%) | OS launch GCD noise (see note) |
| Window open idle (15 s, n=5, 5 s settle): CPU p50 (min-max) | 0.153% (0.010-0.185%) | 0.016% (0.007-0.176%) | OS launch GCD noise (see note) |
| Window open idle (10 s per-thread check): Tokio worker CPU delta | 0.000 ms (both `sift-rt` threads) | 0.000 ms (all 20 Tokio threads) | 0 ms |
| Window open idle: interrupt wakeups/s p50 (30 s / 15 s) | 0.80 / 1.00/s (0 idle redraws) | 0.47 / 0.67/s (0 idle redraws) | 0 idle redraws |
| Window open idle: OS threads p50 (steady state) | 9 | 26 | -17 (-65%) |
| Window open idle: RSS / `phys_footprint` p50 (30 s; 15 s) | 83.3 / 54.3 MiB; 84.2 / 53.4 MiB | 70.5 / 54.8 MiB; 89.1 / 39.5 MiB | Comparable |
| Core event to UI `update()` (daemon, n=600): p50 / p95 / p99 | 36.7 / 58.9 / 96.9 us | 49.5 / 84.9 / 138.7 us | -26% p50, -30% p99 |
| Core event to UI `update()` (window, 25 ms gap, n=300): p50 / p95 / p99 | 62.1 / 113.5 / 141.9 us | 85.8 / 146.2 / 330.8 us | -28% p50, -57% p99 |
| Core event to UI `update()` (window, 2 ms gap, 120 Hz VSync, n=600): p50 / p95 / p99 | 5,446 / 6,636 / 8,282 us | 5,474 / 13,624 / 14,637 us | -51% p95, -43% p99 |
| Clean `SIGINT` shutdown p50 (daemon / window) | 6.5 ms / 13.7 ms (exit 0) | 2.9 ms / 16.6 ms (exit 0) | No hang |

Notes from the validation:

- **Zero Tokio idle wakeups:** `PROC_PIDTHREADINFO` over a 10 s window-open idle period confirmed `0.000 ms` CPU delta on both `sift-rt` threads and `0.098 ms` on `main`. Both runtime configurations showed occasional 15 to 28 ms bursts during window-open runs while ephemeral macOS AppKit/Metal `libdispatch` launch threads retired (`16 -> 9` threads in shared, `34 -> 27` in separate), with `view_calls=2` and `update_calls=0` across every run.
- **No event-loop deadlock or nesting panic:** `iced_winit 0.14.1` invokes `Executor::block_on` only for compositor creation and never inside `Executor::enter`. Keeping `Handle::enter` unheld on the UI thread across `Shell::run` avoids nested-runtime panics. Window close (`AXPress` on macOS) and `SIGINT` (both window and `--daemon` modes) exit cleanly with status 0 and join `sift_core::run` before `Runtime::shutdown_timeout`.
- **Wayland host compatibility (`iced_exwlshell 0.21.4`):** Source inspection confirmed `iced_exwlshell 0.21.4` depends on the same `iced_futures 0.14` `Executor` trait, exposes `.executor::<E>()` on `Daemon` (`src/build_pattern/daemon.rs:877`) and `SingleApplication` (`src/build_pattern/layershell.rs:523`, `sessionlock.rs:514`), constructs `P::Executor::new()` synchronously on the calling thread (`src/window.rs:182`), does not spawn a proxy worker task, and uses `futures::executor::block_on` for compositor creation (`src/window.rs:493`). The same shared-executor pattern applies directly to `sift-shell-wayland` in P4.
- **Portability:** These measurements are macOS-specific; Linux and Windows idle wakeups and memory budgets remain to be verified under P3 to P5 and Gate 1 ([ADR 0012](0012-verification-model.md)).

## Consequences

- Two database files keep user state safe from cache resets.
- The IPC protocol is a public interface and gets versioning and a changelog.
- Callers must not hold an active `tokio::runtime::EnterGuard` on the UI thread across `Shell::run`, because `iced_winit` calls `Executor::block_on` during compositor creation.

## Alternatives considered

- sqlx: async and compile-time checked, but heavier and needs a runtime in the store; rusqlite fits actor threads.
- redb or fjall: fast key-value stores without SQL inspectability.
- JSON files for everything: no transactions, poor for history and plugin storage.
- Two runtimes by default: more threads (23 vs 5 in daemon mode on an 18-core host), higher core-to-UI tail latency and two cancellation trees.

## References

- R6 sections 2.3 and 3, R8 observability section, R10 developer tooling
