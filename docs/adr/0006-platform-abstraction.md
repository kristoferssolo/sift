# 0006. Platform abstraction and the XWayland hybrid

- Status: Accepted
- Date: 2026-12-21
- Deciders: coordinator

## Context

Game window tracking, global hotkeys, clipboard, key injection and screen capture work differently on Windows, X11, each Wayland compositor and macOS. PoE on Linux runs through Wine or Proton, almost always as an XWayland client. Evidence: [R3](../research/03-wayland-layer-shell.md), [R4](../research/04-x11-wine-proton.md), [R5](../research/05-windows-overlay.md), [R6](../research/06-workspace-architecture.md).

## Decision

1. **Contracts live in `sift-platform-api`** (layer 0): platform traits, events, `Capabilities`, geometry types and surface specs, with no OS crates and no runtime. Native handles never appear; windows and outputs are opaque ids.
2. **Adapters are synchronous and push events into a non-blocking sink.** Core services wrap each adapter in a task. Policy (clipboard retry and staleness, focus gating, debouncing, the one-action-per-key-press rule) lives in `sift-core`, implemented once and tested on macOS with fakes.
3. **Missing data is explicit:** `Placement::{Exact, OutputOnly, Unknown}`, optional scale, optional fullscreen state. `Capabilities` describes what the active backend can do; nothing sniffs the backend by name.
4. **`Injection` is a closed set** (copy item, copy item advanced, chat text), not arbitrary keystrokes. Injectors refuse unless the game has focus.
5. **One adapter crate per OS:** `sift-platform-windows`, `sift-platform-x11`, `sift-platform-wayland`, later `sift-platform-macos`. Each compiles to an empty crate elsewhere. `sift-platform` is the facade: runtime backend selection as a pure function of probed capabilities, the `FocusArbiter` state machine (ported from electron-overlay-window, MIT), coordinate conversion, and the `regular-window` and `replay` backends used on macOS and as the GNOME fallback.
6. **XWayland hybrid on Linux:** when the game is an XWayland client, Sift reaches the game through X11 (tracking fallback, XInput2 raw-key hotkeys, XTest injection, selection clipboard), whether Sift presents through a Wayland layer surface or an X11 window. The facade composes the Wayland presentation adapter with the X11 game connection. This removes Scalpel's `input` group and `ydotoold` requirements on the common path.
7. **Wayland game tracking uses compositor IPC adapters** (KWin script over D-Bus, Hyprland sockets, Sway i3-ipc, niri JSON IPC) with a generic `wlr-foreign-toplevel` adapter for focus-only tracking elsewhere. Sift writes its own IPC clients (no GPL crates). Fallback order: injection via XTest, virtual keyboard, RemoteDesktop portal with libei, opt-in uinput; hotkeys via XWayland, GlobalShortcuts portal, opt-in evdev, or `sift ctl` bound in the compositor.
8. **X11 focus with Wine grabs:** a `FocusBroker` with two strategies (active keyboard grab, or root `_NET_ACTIVE_WINDOW` handoff) chosen by a live PoC on ghost's seat.
9. **Windows:** `SetWinEventHook` tracking on a dedicated thread, `RegisterHotKey` registered only while the game is focused, `SendInput` scancodes, clipboard sequence numbers, PerMonitorV2 DPI.

## Consequences

- Each OS thread owns one crate and cannot break another OS.
- macOS can exercise attach, detach, focus and DPI logic with recorded event fixtures.
- The hybrid design depends on live verification per compositor; until verified, the Wayland-native fallbacks must be real implementations, not stubs.

## Alternatives considered

- Async traits: not dyn-compatible, and OS APIs are thread-affine.
- One platform crate with cfg modules: cannot use per-OS `deny.toml` wrappers or separate owners.
- evdev by default for Wayland hotkeys (Scalpel's layer-shell mode): needs the `input` group, a security and onboarding cost.

## References

- R3 sections 3.1 to 3.3, R4 summary, R5 summary, R6 section 2.6
