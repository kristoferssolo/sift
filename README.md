# Sift

A native Rust overlay for Path of Exile and Path of Exile 2: price checking, loot filter insight and more, rendered with a game-native design system and costing nothing while idle.

Sift targets Linux (X11, XWayland and wlr-layer-shell Wayland compositors such as KDE Plasma, Hyprland, Sway and niri) and Windows as first-class platforms. GNOME is out of scope. macOS overlay support is deferred; the shared UI runs in a regular window on macOS for development.

**Status:** foundation. The architecture and roadmap are settled; the workspace opens a development window showing the selected game. Overlay features are still planned.

## Documentation

- [Architecture](docs/ARCHITECTURE.md): crate layers, platform model, UI, domain, runtime and testing
- [Roadmap](docs/ROADMAP.md): tasks, dependencies, status, gates, risks and open decisions
- [Architecture decision records](docs/adr/README.md)
- [Research reports](docs/research/README.md) that informed the decisions
- [Agent instructions](AGENTS.md) for contributors working through coding agents
- [Data sources](docs/DATA-SOURCES.md) and their terms

## Development

Generated from [starter-rs](https://github.com/kristoferssolo/starter-rs/tree/a33cc5cd4d602f5f5cdd5aef28aaf057b07bdbae). Run `just setup` to install the pinned toolchain and tools. Use `just` to list recipes and `just check` for the workspace checks, including dependency policy and crate layers.

Run `just build` and open `target/debug/sift` for the regular development window. Use `just clippy-linux` and `just clippy-windows` to check both target configurations from macOS. Register new crates and their direct dependencies in `xtask/layers.toml`, then run `cargo xtask layers`.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

Sift is not affiliated with or endorsed by Grinding Gear Games. Path of Exile is a trademark of Grinding Gear Games.
