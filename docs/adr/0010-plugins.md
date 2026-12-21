# 0010. Phased plugin strategy

- Status: Accepted
- Date: 2026-12-21
- Deciders: coordinator

## Context

Scalpel's plugins run in the overlay renderer next to the full IPC bridge with `sandbox: false`, so they are effectively unsandboxed. Sift wants extensibility without giving up safety or the native look. Evidence: [R1](../research/01-scalpel-inventory.md), [R6](../research/06-workspace-architecture.md).

## Decision

- **Phase 0 (from the start):** internal extension registries in `sift-core` (price sources, item actions, panels, hotkey actions) so built-in features use the same seams plugins will.
- **Phase 1 (after Gate 2):** a versioned event and command stream over the local IPC socket, usable from any language, with OS-level isolation.
- **Phase 2:** WebAssembly components on a Wasmtime long-term-support release with WIT interfaces in `sift-plugin-host`. Plugins declare capabilities in a manifest (network domains, filter write, clipboard, capture, storage), and their UI is a declarative tree rendered with Sift's own widgets.
- The plugin API stays marked experimental for one major version.

## Consequences

- Plugins cannot render arbitrary HTML; authors get Sift's widget vocabulary, which keeps the native feel.
- The WIT interfaces become a long-lived public contract and need their own versioning.

## Alternatives considered

- Extism: simpler host, but pins an older Wasmtime and makes the UI story harder.
- Lua (mlua) or Rhai: easy authoring, weak isolation.
- Native dynamic libraries (abi_stable): no ABI stability guarantees in practice and no isolation; last release 2023.
- Embedding a JS engine: large, and recreates Scalpel's model.

## References

- R1 recommendation R8, R6 section 2.4
