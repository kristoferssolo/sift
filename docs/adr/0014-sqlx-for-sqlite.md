# 0014. SQLx for SQLite

- Status: Accepted
- Date: 2026-12-21
- Deciders: user and coordinator

## Context

[ADR 0009](0009-runtime-and-persistence.md) chose `rusqlite` behind hand-written worker threads and channels. Integration in [Q3](https://github.com/kristoferssolo/sift/pull/7) validated an app-owned Tokio runtime shared with iced, making async database access fit the application runtime directly. The user chose SQLx for SQLite persistence.

## Decision

Use SQLx with SQLite in `sift-store`, superseding only the database access decision in [ADR 0009](0009-runtime-and-persistence.md).

- Manage `state.db` and disposable `cache.db` through small SQLx SQLite pools.
- Replace hand-written actors and channels with SQLx worker threads.
- Embed schema migrations with `sqlx::migrate!`.
- Use runtime-checked queries.

## Consequences

- Removes hand-written actors and channels from `sift-store` while reusing the app-owned Tokio runtime.
- Introduces heavier dependencies and brings Tokio into `sift-store`.
- Compiles bundled SQLite from C, which requires Zig for macOS cross checks.
- Defers SQL and schema verification to runtime tests.

## Alternatives considered

- Retaining hand-written `rusqlite` actors was rejected because SQLx provides connection pools, worker threads, and embedded migrations without custom channel management.
- Using `sqlx::query!` with offline metadata was deferred because maintaining checked-in query metadata adds extra build maintenance.

## References

- [ADR 0009](0009-runtime-and-persistence.md)
- [Q3](https://github.com/kristoferssolo/sift/pull/7)
