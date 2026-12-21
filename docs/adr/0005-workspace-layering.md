# 0005. Layered workspace and mechanical enforcement

- Status: Accepted
- Date: 2026-12-21
- Deciders: coordinator

## Context

Sift will grow to roughly 25 crates owned by parallel threads. Scalpel's codebase shows what happens without enforced boundaries: platform modules leaking into trade code broke its unit tests. Evidence: [R6](../research/06-workspace-architecture.md), [R10](../research/10-testing-ci-packaging.md).

## Decision

- A virtual Cargo workspace with `members = ["crates/*", "xtask"]`, `resolver = "3"`, shared `[workspace.package]`, `[workspace.dependencies]` and `[workspace.lints]` (the strict Clippy table from the starter, plus `unreachable_pub` and `unsafe_op_in_unsafe_fn`, plus cargo's `unused_dependencies = "deny"`).
- Crates are named `sift-*`, `publish = false`, and sit in layers. A crate may depend on any crate in a lower layer, and on a crate in its own layer only along an explicitly listed intra-layer edge (for example `sift-stats` → `sift-item`, `sift-ui` → `sift-widgets`, `sift-app` → `sift-shell-winit`). The layer table and the edge list live in `docs/ARCHITECTURE.md` and in `xtask/layers.toml`; Cargo rejects cycles.
- Enforcement, both shown to catch violations in a small test workspace (not in the full target dependency graph):
  - `cargo xtask layers` reads `cargo metadata` and checks every workspace crate: its layer is classified, its internal edges point to a lower layer or along a listed intra-layer edge, and its direct external dependencies are on its allowlist. This is where OS and heavy crates are confined to their owners (`windows` to the Windows adapter, `x11rb` to the X11 adapter, `wayland-client` to the Wayland adapter, `iced` to UI and shell crates), because it constrains only workspace crates.
  - `cargo deny check bans` with `wrappers` is reserved for heavy crates with few, known direct parents: `reqwest` to `sift-net`, `rusqlite` to `sift-store` and `rusqlite_migration`, `wasmtime` to the plugin host. Wrapper lists constrain every direct parent in the graph, including upstream ones: `winit` and `arboard` depend on `x11rb`, `wgpu-hal` on `windows`, `winit` and `smithay-client-toolkit` on `wayland-client`, so wrapping those crates would reject the intended graph. A wrapper entry that does need upstream parents lists each one found in the resolved graph.
- Platform selection uses `cfg(target_os)` gates, not Cargo features, because the justfile builds with `--all-features` and every feature must compile on every OS. Optional backends (portal, evdev, uinput, minidumps) are features only when they compile everywhere.
- Crates are created when their roadmap task starts, not up front. Split a module into a crate only when it would otherwise leak heavy or OS dependencies, gains a second consumer, becomes a stable public interface, has a separate owning thread, or dominates incremental rebuilds.
- `Cargo.lock` is committed and every CI and recipe invocation uses `--locked`; a weekly canary runs a fresh resolve.

## Consequences

- Each new crate needs a layer entry and an external-dependency allowlist in `xtask/layers.toml`, plus a `deny.toml` wrapper entry when it owns a wrapped crate, reviewed by the coordinator. New intra-layer edges are reviewed the same way.
- Domain work compiles and tests without iced, Tokio or OS crates.

## Alternatives considered

- One crate with modules: cannot keep `windows` or `x11rb` out of view code at compile time.
- A few coarse crates (core, ui, platform): leaks toolkit types into data crates (the Halloy pattern).
- cargo-hakari: skipped until feature unification rebuilds show up in measurements.
- cargo_pup: young and coupled to rustc internals.

## References

- R6 sections 2.1, 2.2, 2.5 and 2.7; R10 section 3.5
