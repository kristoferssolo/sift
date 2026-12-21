# 0009. Runtime, persistence and settings

- Status: Accepted; the shared Tokio runtime is Proposed until its PoC passes
- Date: 2026-12-21
- Deciders: coordinator

## Context

Sift runs for hours next to the game, talks to several HTTP services, watches files, stores settings, caches responses and must report failures well. Evidence: [R6](../research/06-workspace-architecture.md), [R8](../research/08-performance.md), [R10](../research/10-testing-ci-packaging.md).

## Decision

- **Runtime:** one Tokio runtime owned by `sift-app`, shared with iced through a custom executor (Proposed until a PoC shows iced runs cleanly on it; fallback is a separate iced executor). Core services are Tokio tasks with `CancellationToken`s and bounded channels. Domain crates stay sans-IO and synchronous; `sift-core` drives their state machines.
- **UI boundary:** the UI receives a `watch` snapshot of app state plus a bounded event stream, and sends `Command`s. `update` stays cheap and synchronous; background events are deduplicated before they reach the UI because every message rebuilds open views.
- **Settings:** TOML files with a schema version and ordered migrations, atomic writes (temp file plus rename), per-game sections. `toml_edit` when comment preservation matters.
- **Databases:** rusqlite (bundled SQLite) behind actor threads in `sift-store`, with two files: `state.db` (profiles, history, layout, plugin storage; backed up) and `cache.db` (HTTP and derived data; safe to delete). Migrations via `rusqlite_migration`.
- **Errors:** `thiserror` enums per library crate, `color-eyre` only in the binary. Source errors are preserved.
- **Observability:** `tracing` everywhere; `sift-diag` assembles the subscriber with a reloadable filter, rolling file logs, an in-memory ring buffer for an in-app diagnostics view, and optional Tracy. A panic hook writes crash files now; minidumps arrive behind a feature before public builds. `sift diagnose` writes a redacted bundle for bug reports and live gate evidence.
- **Single instance and IPC:** a local socket (`interprocess`) with a versioned protocol. `sift ctl <action>` lets users bind hotkeys in their compositor when global shortcuts are unavailable; the same socket carries phase 1 plugin events.

## Consequences

- Two database files keep user state safe from cache resets.
- The IPC protocol is a public interface and gets versioning and a changelog.

## Alternatives considered

- sqlx: async and compile-time checked, but heavier and needs a runtime in the store; rusqlite fits actor threads.
- redb or fjall: fast key-value stores without SQL inspectability.
- JSON files for everything: no transactions, poor for history and plugin storage.
- Two runtimes by default: more threads and two cancellation trees.

## References

- R6 sections 2.3 and 3, R8 observability section, R10 developer tooling
