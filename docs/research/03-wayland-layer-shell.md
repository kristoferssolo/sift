# R3: Wayland compositor support and layer-shell integration

Research track R3 for Sift. Date: 2026-12-21. Author: research subagent (Claude Opus 5.5).
Scope: native Wayland overlays via `zwlr_layer_shell_v1`, per-compositor game window tracking,
and Wayland input, focus, clipboard, hotkey and capture constraints.

Evidence labels used below:

- **[V]** verified against a source cited inline (file path and line, URL, crate version, or a local experiment).
- **[I]** inference from verified facts. Treat as a hypothesis until a PoC confirms it.
- **[U]** unknown. Needs a live test, usually on ghost.

Reference paths are abbreviated:

- `SC/` = `scalpel/packages/platform/src/linux/` (AGPL-3.0, behavior reference only, no code reuse).
- `EOW/` = `electron-overlay-window/src/` (MIT, porting allowed with attribution).

Both live under `/private/tmp/claude-501/-Users-kristians-repos-sift/375f04db-a7e7-43ff-ac9a-1b874126b1f7/scratchpad/refs/`.

## 1. Summary

1. **Keep `iced_layershell` 0.19.1 as the Wayland presentation layer, gated to `cfg(target_os = "linux")`, behind a Sift-owned `OverlaySurface` trait.** It is built on iced 0.14, supports multiple layer surfaces, runtime input regions, runtime keyboard interactivity, output selection by name, fractional scaling, viewporter and cursor-shape, and can share its Wayland connection. It cannot compile on macOS (needs system `libwayland-client` via pkg-config), and its event loop replaces iced's winit shell, so the UI must be runner-agnostic (R2). [V]
2. **Use a hybrid Wayland plus XWayland design for XWayland games**, which is how PoE runs under Proton on every target compositor. Present through Wayland layer-shell, but open a second X11 connection (x11rb, R4) to XWayland for game geometry fallback, X11 hotkeys and XTest injection while the game is focused. This removes the `input` group and `ydotoold` requirements that Scalpel's layer-shell mode imposes. [I, verify on ghost]
3. **Track the game through compositor IPC adapters behind a `WindowTracker` trait**: KWin script plus D-Bus (Plasma 6), Hyprland socket IPC, Sway i3-ipc, niri JSON IPC, and a generic `zwlr_foreign_toplevel_manager_v1` adapter for labwc, Wayfire, river and others. Compositor IPC is authoritative for geometry because it is already in global logical coordinates; foreign-toplevel gives focus but no position. [V]
4. **Write Sift's own small IPC clients instead of depending on `hyprland` (0.3.13) or `niri-ipc` (26.4.0): both crates are GPL-3.0-or-later**, which is incompatible with Sift's MIT OR Apache-2.0 distribution. Implement the documented JSON protocols with Sift-owned serde types. [V]
5. **Use one full-output layer surface on the game's output (anchored to all edges, `exclusive_zone = -1`, layer `overlay`), lay panels out relative to the game rect in-app, and unmap it when idle.** Destroying the surface when nothing is visible should preserve direct scanout, tearing and VRR for the game; a mapped transparent fullscreen surface likely forces compositing. [I, PoC P3]
6. **Focus model: pointer input region equals the union of visible interactive widget rects; keyboard `None` by default, `OnDemand` (armed after the first frame) for panels with inputs, `Exclusive` only for explicit text entry, released before re-activating the game.** Port electron-overlay-window's `FocusArbiter` grace logic (100 ms blur grace, MIT) and Scalpel's lessons: "no activated toplevel" means unknown, never blur. [V]
7. **Clipboard through `ext_data_control_v1` with `zwlr_data_control_v1` fallback**, using `wl-clipboard-rs` 0.9.5 (MIT OR Apache-2.0, supports both) on its own connection, or the same code path in-process. Every target compositor except Wayfire 0.9 advertises ext-data-control; KWin has only the ext variant. [V]
8. **Input injection ladder: XTest into XWayland for XWayland games, then `zwp_virtual_keyboard_v1`, then RemoteDesktop portal plus libei (`ashpd` 0.14.3 plus `reis` 0.7.1), then opt-in uinput.** KWin and Wayfire-less paths need the portal; COSMIC has virtual-keyboard and RemoteDesktop. [V for protocol availability, I for XTest]
9. **Hotkeys: X11 grabs on XWayland while the game is focused, keys delivered to Sift's own focused surface otherwise, GlobalShortcuts portal (KDE and Hyprland only) as a secondary path, evdev with the `input` group as an explicit opt-in.** Never require group membership by default. [V for portal matrix]
10. **Prioritize KDE Plasma (KWin 6.x) first, Hyprland second, then Sway/wlroots generic, then niri; treat COSMIC, labwc, Wayfire and river as generic-adapter targets.** ghost's Debian 13 ships KWin 6.3.6, Sway 1.10.1 and Hyprland 0.55.2 (backports only), so niri and current Hyprland need source or newer builds. [V for packages, I for player base]

## 2. Findings

### 2.1 What Scalpel and electron-overlay-window implement

#### 2.1.1 Architecture of the reference stack

- Electron's Chromium only creates `xdg_toplevel` windows and links its own libwayland, so electron-overlay-window runs a separate C process, `overlay-wayland-host`, that owns a Wayland connection and presents offscreen-rendered frames as layer surfaces through shared memory (`EOW/lib/wayland/README.md:3-27`). [V]
- A line protocol on stdin and stdout carries commands (`create`, `geometry`, `keyboard`, `input`, `layer`, `show`, `hide`, `buffers`, `commit`, `cursor`, `activate`, `clipboard-set`, `evdev`, `vkey`, `warp`, `capture`, `probe`, `remote-desktop`) and JSON events (`ready`, `outputs`, `configure`, `closed`, `pointer`, `button`, `axis`, `focus`, `key`, `toplevel`, `clipboard`, `evdev`, `input`, `capture`, `probe`, `remote-desktop`) (`EOW/lib/wayland/README.md:94-152`). [V]
- `--probe` exits 0 with layer-shell, 1 without, 2 with no compositor (`EOW/lib/wayland/README.md:80-82`). The `ready` event reports each global: `layerShell`, `layerShellVersion`, `foreignToplevel`, `dataControl`, `cursorShape`, `viewporter`, `virtualKeyboard`, `virtualPointer`, `screencopy`, `uinput`, `kwinScript`, `remoteDesktop` (`EOW/lib/wayland/README.md:132`). This is the capability probe shape Sift should copy. [V]
- Sift does not need the process split: a native Rust process can bind Wayland itself. The split also cost Scalpel a frame copy per paint and complex buffer lifecycles (`EOW/wayland/layer-window.ts:317-404`). [V, I for cost]

#### 2.1.2 Capability probing and mode resolution

- Scalpel probes once at boot and caches; settings renders never spawn the helper (`SC/common/layer-shell/windowing.ts:55-61`, `SC/common/layer-shell/support.ts:31-42`). [V]
- Generic requirements for layer-shell mode: layer-shell v4 or newer, foreign-toplevel, data-control, and either a virtual keyboard or writable `/dev/uinput` (`SC/common/layer-shell/support.ts:56-106`). KWin replaces these with "data-control plus reachable ydotoold" (`SC/desktops/kde-plasma/adapter.ts:17-31`). [V]
- Windowing modes are `x11`, `window` (regular xdg toplevel) and `layer-shell`. Auto never forces layer-shell when the probe fails; native Wayland falls back to a regular window, X11 stays on the X11 overlay (`SC/common/layer-shell/windowing.ts:85-119`). [V]
- Desktop adapters supersede generic hooks rather than branching on desktop strings in shared code (`SC/common/layer-shell/adapter.ts:23-78`, `SC/desktops/index.ts:31-67`). Good pattern for Sift. [V]

#### 2.1.3 Game window tracking per compositor

| Compositor | Scalpel source | Data | Geometry space | Focus source | Notes |
|---|---|---|---|---|---|
| KWin (Plasma 6) | KWin script loaded via `org.kde.kwin.Scripting` D-Bus, reports through `callDBus` (`SC/desktops/kde-plasma/session.ts:62-153`, `EOW/lib/wayland/kwin.c:1-9`) | `workspace.windowList()` with `clientGeometry`, `caption`, `resourceClass`, `resourceName`, `desktopFileName`, `fullScreen`, `internalId`; active window; cursor | Global logical | `workspace.activeWindow` | Coalesced at 16 ms, pointer throttled at 40 ms (`session.ts:23-24,109-151`). No foreign-toplevel on KWin. |
| Hyprland | `hyprctl -j clients/activewindow/monitors` polled, woken by `.socket2.sock` events (`SC/desktops/hyprland/tracker.ts:166-342`) | `address`, `pid`, `title`, `workspace`, `at`, `size`, `floating`, `monitor`, `xwayland` (`policy.ts:1-12`) | Global logical layout coordinates | `activewindow` | Scalpel drives an XWayland regular window here, not layer-shell; needs Hyprland 0.56+ for `hyprctl eval` Lua (`policy.ts:14-17`). |
| Sway | `swaymsg -t get_tree` (`SC/desktops/sway/geometry.ts:184-202`) | `rect`, `window_rect`, `shell` (`xwayland` or `xdg_shell`), `fullscreen_mode`, `focused`, `visible`, `output` | Global logical; `window_rect` relative to `rect` (`geometry.ts:108-113`) | `focused` | X11 coordinates under Sway use a different origin, so IPC must win (`SC/common/wayland/window-tracker.ts:195-198`). |
| niri | `niri msg --json windows/outputs/workspaces` (`SC/desktops/niri/geometry.ts:145-170`) | `layout.tile_pos_in_workspace_view`, `window_offset_in_tile`, `window_size`, `workspace_id`, `is_focused`, `is_fullscreen` | Logical, relative to output | `is_focused` | Tiled windows may lack `tile_pos_in_workspace_view`; Scalpel places only a focused tile at the output origin (`geometry.ts:61-70`). niri IPC does not say whether a window is XWayland (`geometry.ts:121`). |
| Umbriel | `umbriel windows --json` (`SC/desktops/umbriel/geometry.ts:36`) | `x,y,w,h,xwayland,output` | Logical | n/a | Niche; issue #709 is open against it. |
| Generic wlroots (labwc, Wayfire, river) | `zwlr_foreign_toplevel_manager_v1` via a hand-written wire client (`SC/common/wayland/focus.ts:37-321`) | title, app_id, states, outputs | none (no position) | `activated` state | Bounds fall back to the toplevel's output rect, exact only for fullscreen or borderless (`EOW/wayland/tracker.ts:111-121,183-189`). |

Cross-cutting lessons [V]:

- Foreign toplevels decide attach, detach and focus; another source supplies geometry (`SC/common/wayland/window-tracker.ts:67-72`).
- Identity outranks focus: a focused Steam or launcher window can carry the game title, so only strong identity (executable, app id, class) may be pinned across polls (`SC/desktops/sway/geometry.ts:161-163,240-245`).
- A momentary provider miss keeps the last good bounds instead of jumping to bogus X11 offsets (`window-tracker.ts:216-221`).
- Titles changing mid-poll discard the stale answer (`window-tracker.ts:182-185`).
- Hyprland events lack coordinates, so a short poll follows each relevant event: 25 ms when dirty, 2 s when the event socket is connected, 250 ms otherwise (`SC/desktops/hyprland/tracker.ts:294,328-341`).
- KWin caches scripts by plugin name, so the name must be unique per process, the file must outlive `loadScript`, the script object exists only ~100 ms after the reply, and crashed runs must be cleaned by remembered name (`SC/desktops/kde-plasma/session.ts:231-236,273-305,398-436`). The callback name must be validated against the `org.kde.KWin` owner to block spoofing (`session.ts:364-373`).
- KWin's `internalId` values are braced UUIDs and must be validated before interpolation into an activation script (`EOW/lib/wayland/kwin.c:202-203`).
- Hyprland: overlay title prefixes identify Scalpel's own windows; focus handoff runs in one Lua callback that temporarily sets `cursor.no_warps` and `input.follow_mouse = 0` because Hyprland 0.56 only sends pointer enter on raw focus when follow_mouse is 0 (`SC/desktops/hyprland/focus.ts:1-33`). This only matters for the regular-window path, not layer-shell.

#### 2.1.4 Output binding and coordinate spaces

- Surface geometry uses global logical coordinates from `zxdg_output_v1`; pointer and input regions are surface-local logical; buffers are physical pixels with `wp_viewport` destination set to the logical size (`EOW/lib/wayland/README.md:84-92`). [V]
- A surface moves to the output containing its rect center and is recreated when that output changes (`README.md:103`, `host.c:1270-1297`). Layer surfaces bind an output at creation and cannot move, so recreation is mandatory. [V]
- Placement: anchor top-left, margin = rect minus output logical origin, explicit size (`host.c:1145-1157,1289-1291`). [V]
- Output scale is derived as physical mode width over logical width, so fractional scales are exact (`host.c:772-779`). Without viewporter only integer scales can be sharp (`host.c:1212-1217`). [V]
- `layer_surface.closed` (for example on output unplug) hides the surface and the client recreates it on the output its geometry now selects (`host.c:1253-1261`, `layer-window.ts:427-429`). [V]

#### 2.1.5 XWayland game geometry under Wayland

- X11 pixels are logical unless the compositor lets X11 clients render at native resolution (KWin "apply scaling themselves", Hyprland `xwayland.force_zero_scaling`), in which case they are physical (`EOW/wayland/tracker.ts:26-34`). [V]
- Scalpel's mapper snaps fullscreen windows to the output they cover in either space, then classifies windowed bounds by whether their center lies in a logical or physical output rect, and corrects for an X root origin offset when outputs have negative or non-zero minimum positions (`SC/common/wayland/window-geometry.ts:111-160`). Foreign-toplevel output names disambiguate equal-scale monitors. [V]
- On xwayland-satellite (niri's XWayland), `_NET_ACTIVE_WINDOW` handling differs and needed a dedicated fix (upstream PR #712, merged 2026-12-16). On wlroots XWMs, an X client cannot move focus to another client's window: `xwm_handle_focus_in` restores the compositor's choice (issue #709 analysis). [V]

#### 2.1.6 Click-through, input regions and keyboard interactivity

- Input region: `all` (null region), `none` (empty region), or a list of rects (`host.c:1172-1187`). DOM rects are rounded outward so fractional rects stay interactive (`host.c:3873`). [V]
- Keyboard mode derives from state: an explicit grab is `exclusive`; any interactive region gives `on_demand`; otherwise `none` (`EOW/wayland/layer-window.ts:236-244`). Below layer-shell v4, `on_demand` falls back to `none` (`README.md:104`). [V]
- niri focuses an `on_demand` surface when it maps, stealing keys from the game whenever an overlay appears, so `on_demand` is applied only after the first frame callback after mapping (`host.c:380-383,1189-1200,1227-1230`). [V]
- Layer-shell has no activation request, so programmatic focus means `exclusive` until blur, hide or `releaseLayerKeyboards` (`layer-window.ts:285-304`). Only one surface may hold the grab (`layer-window.ts:289-291`). [V]
- Not-always-on-top maps to the `bottom` layer and releases the keyboard, so native dialogs are not hidden (`layer-window.ts:214-220`). [V]

#### 2.1.7 Focus races

- `FocusArbiter`: game deactivation and overlay focus arrive as two independent events; a blur is emitted only after 100 ms with neither the game nor an overlay surface focused (`EOW/wayland/tracker.ts:21-24,54-109`). [V]
- Foreign-toplevel sees only toplevels. When a layer surface takes the keyboard, every toplevel reports `activated=false`; treating that as a blur made the overlay hide and re-show in a loop on niri. Focus is dropped only when another toplevel activates or the game closes, with a 250 ms grace (`SC/common/wayland/focus.ts:111-163`). [V]
- On KWin the overlay host itself can be reported as the active window; it must be ignored so the previous game focus is kept (`SC/desktops/kde-plasma/focus.ts:8-38`). [V]
- Returning focus: release the layer keyboard first, then activate the game toplevel only if the arbiter still considers the game context active, otherwise Sift would steal focus from whatever app the user switched to (`EOW/wayland/tracker.ts:161-166`, `SC/common/wayland/window-tracker.ts:160-169`). On KWin, releasing the grab alone restores the previous toplevel (`SC/desktops/kde-plasma/tracker.ts:74-78`). [V]
- Real-world failures: Hyprland treated every click inside a panel as click-outside after a monitor disable/enable because hit-testing used stale uiohook coordinates (#639); hotkeys stayed dead after dismissing a panel while a text input had focus (#640, fixed by re-arming on resume); KDE overlay not clickable in windowed fullscreen (#658); keyboard never reached overlay text fields on KDE Wayland (#310). [V, `gh issue view -R scalpelpoe/scalpel`]

#### 2.1.8 Clipboard

- The host mirrors the selection through `ext_data_control_v1` or `zwlr_data_control_v1`, which are identical apart from names (`host.c:1932-1933`), so the app reads and writes without focus. [V]
- Scalpel's fallback chain: compositor data-control, then `wl-copy`/`wl-paste`, then Electron. `wl-copy` forks a selection owner that inherits stdio, so writes must ignore output streams; reads from slow XWayland owners need up to 5 s (`SC/common/wayland/clipboard.ts:10-58`). [V]

#### 2.1.9 Input injection

- Order in the host: `zwp_virtual_keyboard_v1` with the seat keymap, else a uinput keyboard, else the RemoteDesktop session (`README.md:119`). [V]
- Virtual keyboard: upload the keymap before any key; follow only the first seat keymap because niri broadcasts a virtual keyboard's keymap back to the seat, which loops forever (`host.c:3020-3060`). [V]
- uinput: the compositor adds the device asynchronously and drops early keys, so create it ahead of time; compositors with one shared modifier state (KWin, Sway keyboard groups) combine its keys with physically held modifiers, so a held modifier cannot be released for the target (`host.c:2946-2947,3084-3089`). [V]
- RemoteDesktop portal v2 `ConnectToEIS` plus libei on KWin since Plasma 6.1, loaded at runtime; persistence via restore tokens, each valid once (`README.md:47-64`, `EOW/lib/wayland/remote-desktop.c:1-11`). KDE bug 480235 ("Persistence in the remote desktop portal does not work across reboots") is now RESOLVED FIXED (last change 2026-04-13), so the README's caveat is stale; which Plasma release carries the fix is [U]. [V, bugs.kde.org REST]
- Scalpel on KWin uses `ydotool` with one process per event, 8 ms spacing, combos at 25 ms spacing, retried releases and an exit hook so keys never stay held; presses are dropped once focus left the game but releases are always delivered (`SC/desktops/kde-plasma/input.ts:5-96`, `adapter.ts:49-56`). Games coalesce batched synthetic keys and miss modifiers (`SC/common/key-injection.ts:17-19`). [V]

#### 2.1.10 Global shortcuts and raw input

- evdev: devices are never grabbed, only observed (`host.c:2620-2621`); devices whose sysfs capabilities rule them out are not opened because closing an evdev fd costs an RCU grace period of 10 to 30 ms (`host.c:2708-2710`). Needs the `input` group (`README.md:20-27`). [V]
- Raw evdev shortcuts do not swallow keys: the game also receives them (`SC/common/layer-shell/native-shortcuts.ts:19-24`). When raw evdev is live, keys typed into an overlay surface must not dispatch again (`native-shortcuts.ts:52-79`). [V]
- GlobalShortcuts portal: always run CreateSession, ListShortcuts, BindShortcuts; unsandboxed apps must call `org.freedesktop.host.portal.Registry.Register` with a desktop id that matches an installed `.desktop` file, otherwise every call fails with "An app id is required"; BindShortcuts waits for user approval without timeout; bind the replacement session before closing the old one; activations from stale sessions and from non-portal senders must be ignored; niri 26.04 advertises the interface but rejects BindShortcuts (`SC/common/global-shortcuts/portal.ts:5-25,162-163,183-241,313-345`). [V]

#### 2.1.11 Screen capture, cursor, pointer position

- Capture: `zwlr_screencopy_manager_v1` of a logical rect within one output, cursor excluded, output transform undone (`README.md:121`, `host.c:3258-3500`). KWin has no screencopy and its desktopCapturer sources open an interactive picker, so Scalpel disables capture there (`SC/desktops/kde-plasma/adapter.ts:60-68`, `SC/common/layer-shell/capture.ts:29-33`). [V]
- Pointer position: no protocol reports it to a client whose surface the pointer is not over, so the host briefly maps transparent input surfaces on every output until one gets `wl_pointer.enter`; niri needs a zero relative motion to re-pick the surface (`host.c:3513-3560`). On KWin the script supplies `workspace.cursorPos`. Hyprland has `hyprctl cursorpos`. [V]
- Cursor: CSS cursor names mapped to `wp_cursor_shape_v1` (`README.md:114`). [V]

### 2.2 Protocol support matrix (late 2026)

Source: wayland.app's data files (`vially/wayland-explorer`, `src/data/compositors/*.json`), generated with `wlprobe` against the listed versions. These list globals advertised to an unprivileged client; privileged globals may be hidden. Version numbers are the advertised interface versions. [V]

| Global | KWin 6.7 | Hyprland 0.57.2 | Sway 1.11 | niri 26.04 | Wayfire 0.9.0 | river 0.5.0 | COSMIC 1.11 | labwc 0.20.2 |
|---|---|---|---|---|---|---|---|---|
| `zwlr_layer_shell_v1` | 5 | 5 | 4 | 5 | 4 | 4 | 5 | 4 |
| `ext_foreign_toplevel_list_v1` | - | 1 | 1 | 1 | - | 1 | 1 | 1 |
| `zwlr_foreign_toplevel_manager_v1` | - | 3 | 3 | 3 | 3 | 3 | - | 3 |
| `zwlr_data_control_manager_v1` | - | 2 | 2 | 2 | 2 | 2 | 2 | 2 |
| `ext_data_control_manager_v1` | 1 | 1 | 1 | 1 | - | 1 | 1 | 1 |
| `zwp_virtual_keyboard_manager_v1` | - | 1 | 1 | 1 | 1 | 1 | 1 | 1 |
| `zwlr_virtual_pointer_manager_v1` | - | 2 | 2 | 2 | 2 | 2 | - | 2 |
| `zwlr_screencopy_manager_v1` | - | 3 | 3 | 3 | 3 | 3 | - | 3 |
| `ext_image_copy_capture_manager_v1` | - | 1 | 1 | - | - | 1 | 1 | 1 |
| `ext_output_image_capture_source_manager_v1` | - | 1 | 1 | - | - | 1 | 1 | 1 |
| `ext_foreign_toplevel_image_capture_source_manager_v1` | - | 1 | - | - | - | 1 | 1 | 1 |
| `wp_fractional_scale_manager_v1` | 1 | 1 | 1 | 1 | 1 | 1 | 1 | 1 |
| `wp_viewporter` | 1 | 1 | 1 | 1 | 1 | 1 | 1 | 1 |
| `xdg_activation_v1` | 1 | 1 | 1 | 1 | 1 | 1 | 1 | 1 |
| `wp_cursor_shape_manager_v1` | 2 | 2 | 1 | 2 | - | 2 | 2 | 1 |
| `zxdg_output_manager_v1` | 3 | 3 | 3 | 3 | 3 | 3 | 3 | 3 |
| Compositor-specific tracking | KWin scripting D-Bus | `hyprland_toplevel_mapping_manager_v1`, `hyprland_focus_grab_manager_v1`, IPC sockets | i3-ipc | JSON IPC | (none probed) | `river_window_manager_v1` | `zcosmic_toplevel_info_v1`, `zcosmic_toplevel_manager_v1` | (none) |

Data generation dates: KWin 2026-09-04, Hyprland 2026-11-20, Sway 2025-06-09, niri 2026-04-26, Wayfire 2025-02-15, river 2026-11-05, COSMIC 2026-11-14, labwc 2026-08-30. Sway and Wayfire rows are stale relative to Debian sid's Sway 1.12 and Wayfire 0.10.0. [V]

Matrix observations:

- Layer-shell v4 or newer (required for `on_demand`) is universal across targets. GNOME (Mutter 51) has none, as expected. [V]
- `ext_foreign_toplevel_list_v1` lists windows but carries no activation state; `ext_foreign_toplevel_state_v1` appears nowhere. So for focus, only `zwlr_foreign_toplevel_manager_v1` or compositor IPC works. COSMIC has neither wlr toplevel management nor IPC documented here, only `zcosmic_toplevel_info_v1`, which is a COSMIC-private protocol Sift could bind. [V for absence, I for COSMIC approach]
- KWin is the odd one out: no foreign-toplevel, no virtual keyboard or pointer, no screencopy or image-copy-capture. Everything goes through the KWin script, portals or XWayland. [V]
- niri 26.04 lacks ext-image-copy-capture but has wlr-screencopy. [V]

Portal backends (interface lists from each backend's `.portal` file):

| Backend | Used by | GlobalShortcuts | RemoteDesktop | InputCapture | ScreenCast |
|---|---|---|---|---|---|
| xdg-desktop-portal-kde | KDE | yes | yes (ConnectToEIS since Plasma 6.1 per EOW README) | yes | yes |
| xdg-desktop-portal-hyprland 1.5.0 | Hyprland (also listed for wlroots, sway, Wayfire, river) | yes (uses Hyprland's protocol, so effectively Hyprland only) [I] | no | yes | yes |
| xdg-desktop-portal-wlr 0.9.0 | wlroots, sway, Wayfire, river, Hyprland | no | yes, Notify* methods only, no ConnectToEIS (`src/remotedesktop/remotedesktop.c:654-678`) | no | yes |
| xdg-desktop-portal-cosmic | COSMIC | no | yes | no | yes |
| xdg-desktop-portal-gnome | niri (via `niri-portals.conf`) | interface present, BindShortcuts rejected on niri 26.04 per Scalpel | GNOME-side only [U on niri] | [U] | yes |

Sources: `hyprland.portal`, `wlr.portal`, `cosmic.portal`, `kde.portal`, `niri-portals.conf` read through `gh api`. [V]

### 2.3 Rust ecosystem (crates.io, 2026-12-21)

| Crate | Version | License | Role | Notes |
|---|---|---|---|---|
| `iced` | 0.14.0 (2025-12-07) | MIT | UI | Still the latest release. [V] |
| `iced_layershell` | 0.19.1 (2026-07-12) | MIT | Layer-shell runner for iced 0.14 | Deps `iced_* ^0.14`, `layershellev ^0.19.1`. No release in 5 months. [V] |
| `layershellev` | 0.19.1 | MIT | Wayland event loop under iced_layershell | Uses `smithay-client-toolkit ^0.20.0`, calloop 0.14, `wayland-backend` with `client_system` (needs libwayland). [V] |
| `smithay-client-toolkit` | 0.21.1 | MIT | Wayland client helpers | iced_layershell pins 0.20, so using 0.21 directly duplicates SCTK. [V] |
| `wayland-client` | 0.31.15 | MIT | Protocol bindings | Pure-Rust backend compiles on macOS. [V, local check] |
| `wayland-protocols` | 0.32.13 | MIT | Stable, staging protocols (ext-data-control, ext-foreign-toplevel-list, fractional-scale, cursor-shape, image-copy-capture) | [V] |
| `wayland-protocols-wlr` | 0.3.12 | MIT | layer-shell, foreign-toplevel, data-control, screencopy, virtual-pointer | [V] |
| `wayland-protocols-misc` | 0.3.12 | MIT | `zwp_virtual_keyboard_v1` | [V] |
| `wayland-protocols-plasma` | 0.3.12 | MIT | KDE protocols | `org_kde_plasma_window_management` needs a `.desktop` declaration on Plasma 6 (`EOW/lib/wayland/README.md:36-39`). [V] |
| `zbus` | 6.8.0 (2026-12-19) | MIT | D-Bus (KWin script, portals) | MSRV 1.89. [V] |
| `ashpd` | 0.14.3 | MIT | Portals: GlobalShortcuts, RemoteDesktop (`connect_to_eis`, persist mode), InputCapture, ScreenCast, `register_host_app` | Pulls zbus 6. [V, source grep] |
| `reis` | 0.7.1 | MIT | libei protocol in pure Rust (tokio feature) | Does not compile on macOS (rustix Linux-only flags). [V, local check] |
| `evdev` | 0.13.2 | Apache-2.0 OR MIT | evdev read and uinput virtual devices | Compiles on macOS (type-check). [V] |
| `input-linux` | 0.7.1 | MIT | Alternative uinput | Older. `uinput` 0.1.3 is WTFPL and unmaintained since 2018, avoid. [V] |
| `wl-clipboard-rs` | 0.9.5 | MIT OR Apache-2.0 | data-control clipboard, ext and wlr, selection watcher | Compiles on macOS. [V] |
| `swayipc` / `swayipc-async` | 4.0.0 / 3.0.0 | MIT | Sway IPC | `swayipc-async` uses `async-io` and `async-pidfd` (smol ecosystem), not tokio, and fails to build on macOS. [V] |
| `hyprland` | 0.3.13 (0.4.0-beta.3) | **GPL-3.0-or-later** | Hyprland IPC | Incompatible with Sift's license. [V] |
| `niri-ipc` | 26.4.0 | **GPL-3.0-or-later** | niri IPC types | Incompatible with Sift's license. [V] |

Local experiment (`/private/tmp/sift-research-r3/probe`, toolchain 1.100.0, macOS arm64) [V]:

- `iced_layershell = "=0.19.1"`: build fails in `wayland-sys` because `pkg-config --libs wayland-client` fails. It cannot be a non-optional dependency on macOS.
- `wayland-client`, `wayland-protocols`, `wayland-protocols-wlr`, `zbus` 6.8.0 (tokio), `ashpd` 0.14.3 (tokio), `wl-clipboard-rs` 0.9.5, `evdev` 0.13.2: `cargo check` succeeds.
- `reis` 0.7.1 and `swayipc-async` 3.0.0: fail on macOS.

`iced_layershell` 0.19.1 capabilities (read from the crate source) [V]:

- `LayerShellSettings { anchor, layer, exclusive_zone, size, margin, keyboard_interactivity, start_mode, events_transparent }` (`src/settings.rs:76-85`).
- Runtime actions: `AnchorChange`, `LayerChange`, `AnchorSizeChange`, `MarginChange`, `SizeChange`, `ExclusiveZoneChange`, `KeyboardInteractivityChange`, `SetInputRegion(ActionCallback)` with a `Fn(&WlRegion)` callback, `NewLayerShell`, `NewPopUp`, `NewMenu`, `NewBaseWindow` (xdg toplevel), `NewInputPanel`, `RemoveWindow`, `ForgetLastOutput`, `VirtualKeyboardPressed` (`src/actions.rs:131-170`).
- Output targeting: `StartMode::{Active, Background, AllScreens, TargetScreen(name), TargetOutput(WlOutput)}` and per-surface `OutputOption::{LastOutput, OutputName, Output, Active}` (`layershellev/src/lib.rs:1104-1118`, `layershellev/src/events.rs:78-90`).
- `daemon` and `application` build patterns (`src/build_pattern/daemon.rs:154`), so a background daemon with zero initial surfaces is possible.
- `wp_fractional_scale_v1`, `wp_viewport`, `wp_cursor_shape_device_v1` are bound in layershellev (`lib.rs:178-199`).
- `with_connection: Option<WithConnection>` shares the Wayland connection, so Sift can bind its own globals (foreign-toplevel, data-control, virtual keyboard) on the same connection and pass `WlOutput` objects across (`src/settings.rs:57`, `layershellev/src/lib.rs:874-895`).

Gaps to verify [U]: whether `SetInputRegion` and `KeyboardInteractivityChange` target a specific surface id in multi-surface mode (the action carries an optional `IcedId`, `src/actions.rs:172`), first-frame keyboard arming, and behavior on `layer_surface.closed`.

### 2.4 Mapping an XWayland game onto a layer surface

Pipeline, per tracker tick [V for steps grounded above, I for the composition]:

1. **Identify** the game window by strong identity (Steam app id `steam_app_238960` for PoE1 and the PoE2 id, X11 class or instance, executable), falling back to exact title. Pin the compositor id (KWin `internalId`, Hyprland `address`, Sway `con_id`, niri window id) once focused with strong identity.
2. **Read geometry** from compositor IPC in global logical coordinates. KWin `clientGeometry`, Sway `rect + window_rect`, Hyprland `at/size`, niri output logical origin plus `tile_pos_in_workspace_view` plus `window_offset_in_tile`. For generic foreign-toplevel compositors, use the X11 geometry of the game's XWayland window (R4) mapped through the logical-or-physical classifier (`SC/common/wayland/window-geometry.ts:111-160`), or the output rect when the game is fullscreen.
3. **Pick the output**: the output named by IPC or foreign-toplevel `output_enter`, else the output containing the rect center. Outputs come from `wl_output` plus `zxdg_output_v1` (logical position and size, name).
4. **Place the surface**: one surface per game output, anchored to all four edges with no margin and `exclusive_zone = -1`, layer `overlay`, so the surface equals the output's logical rect. The game rect becomes `game_rect_local = game_rect_global - output_logical_origin`, held in Sift state, and panels are laid out relative to it. Moving or resizing a windowed game then needs no layer-surface reconfigure.
5. **Scale**: the compositor sends `wp_fractional_scale_v1.preferred_scale` (in 120ths); render at `logical * scale` and set the viewport destination to the logical size. iced_layershell handles this. Text and textures must be crisp at 1.25 and 1.5.
6. **Output change**: if the game moves to another output, destroy and recreate the surface on the new output (layer surfaces cannot change outputs). On `closed`, recreate on the current output.
7. **Hit testing** for any pointer data that arrives in a foreign space (X11 raw events, evdev) must convert through the same transform. Scalpel #639 is the cautionary tale: stale coordinates after a monitor power cycle. Prefer `wl_pointer` events on Sift's own surface, which are already surface-local logical.

Multi-monitor and fractional cases to test: two outputs at different fractional scales; negative logical origins; game fullscreen on the secondary output; KWin with "apply scaling themselves" for XWayland; Hyprland `xwayland.force_zero_scaling = true`; a monitor disable and enable cycle while the game runs.

Why one full-output surface instead of a game-sized one [I]:

- Windowed games move and resize; a game-sized layer surface needs a configure roundtrip per change and flickers during drags.
- Panels may extend beyond a small windowed game.
- PoE is most often played fullscreen or windowed fullscreen, where both approaches have equal size.
- Cost: a 4K output surface buffer is about 33 MB per buffer at 8 bit RGBA. Iced renders on demand, so idle GPU cost is zero; the memory and compositor cost only exists while mapped, which point 5 of the summary limits to when panels are visible.

### 2.5 Click-through and focus model

States (each row is a Sift `OverlayFocus` state) [V where cited, I for the state machine as a whole]:

| State | Surface | Input region | Keyboard | Game has keyboard |
|---|---|---|---|---|
| Idle | unmapped (destroyed) | n/a | n/a | yes |
| Passive panel (for example price result) | mapped | union of interactive widget rects | `None` | yes |
| Interactive panel without text | mapped | panel rects | `OnDemand`, armed after the first frame callback (niri map-focus quirk) | until the user clicks the panel |
| Text entry (search box focused by hotkey or click) | mapped | panel rects | `Exclusive` | no |
| Dismissing | mapped then unmapped | empty | `None` first, then unmap | restored |

Rules:

- Input region is recomputed from the widget tree after each layout and sent only when it changes. Round rects outward. The empty region (not a null region) means click-through.
- Clicking a panel with `OnDemand` gives it the keyboard on compositors that implement v4 semantics; clicking the game returns focus to the game. That is the natural click-away handoff and needs no global mouse hook. Wayfire and wlroots before 0.17 did not implement `on_demand` per an xfce4-panel report, so Wayfire needs live verification. [V for report, U for current Wayfire]
- Programmatic focus requires `Exclusive`. Release it before activating the game toplevel, and only activate if the game context is still current (arbiter active), never unconditionally.
- Dismissal sources: `Esc` delivered to Sift's surface when it has the keyboard; the configured global dismiss hotkey when the game has the keyboard; click-away detected as the game toplevel becoming activated again (wlr foreign-toplevel, KWin script, IPC) or, on Hyprland, `hyprland_focus_grab_manager_v1`'s `cleared` event, which is purpose-built for click-outside dismissal [I, protocol present in Hyprland data]; pointer button outside panel rects observed through X11 raw events on XWayland when the game is focused (R4).
- Focus race handling: 100 ms blur grace (port `FocusArbiter`, MIT, with attribution); "no activated toplevel" is unknown, not blur; ignore Sift's own surfaces in KWin and Hyprland active-window reports; serialize focus changes through one actor so a release and an activation cannot interleave; re-arm hotkeys on every dismissal path including text-focused ones (Scalpel #640).
- Stuck keys: when Sift releases `Exclusive`, XWayland sends the game a fresh key state on enter, but synthetic events queued by Sift must never leave a press without a release. Track pressed synthetic keys and flush releases on dismissal, crash and exit, as Scalpel's KWin path does.

### 2.6 Wayland input and clipboard constraints for Sift

- No Wayland protocol exposes another client's keyboard or pointer input (`EOW/lib/wayland/README.md:20-23`). For an XWayland game, the X server is a peer Sift can talk to, which reopens the X11 options: XInput2 raw events and passive key grabs while an X client (the game) has focus, XTest injection into X clients, X selections. [I for the combination; R4 owns X11 details]
- The Wayland-native fallbacks remain for native-Wayland PoE (Wine Wayland driver, not default under Proton today) and for compositors where XWayland behaves unexpectedly (xwayland-satellite). [I]
- Clipboard: PoE's Ctrl+C puts item text into the X CLIPBOARD; XWayland bridges it to the Wayland selection, which data-control reads without focus. Reads can be slow when the owner is an XWayland client (Scalpel raised its timeout to 5 s, `SC/common/wayland/clipboard.ts:14-17`). Use the selection watcher to get the new item text event-driven instead of polling. [V]

## 3. Recommendations

### 3.1 Wayland architecture

Crate placement is R6's decision; the boundaries below assume a `sift-platform` area with a `linux::wayland` module compiled only on Linux.

**Startup capability probe** (one connection, two roundtrips, cached, logged as one structured `tracing` event):

```rust
pub struct WaylandCaps {
    pub layer_shell: Option<u32>,          // version, require >= 4
    pub fractional_scale: bool,
    pub viewporter: bool,
    pub cursor_shape: bool,
    pub xdg_output: bool,
    pub wlr_foreign_toplevel: Option<u32>,
    pub ext_foreign_toplevel_list: bool,
    pub ext_data_control: bool,
    pub wlr_data_control: Option<u32>,
    pub virtual_keyboard: bool,
    pub wlr_screencopy: Option<u32>,
    pub ext_image_copy_capture: bool,
    pub hyprland_focus_grab: bool,
    pub compositor: CompositorKind,        // from env + IPC socket presence
    pub xwayland_display: Option<String>,  // $DISPLAY reachable
    pub portals: PortalCaps,               // GlobalShortcuts, RemoteDesktop(version), InputCapture
}

pub enum CompositorKind { KWin { plasma: Version }, Hyprland { version: Version }, Sway, Niri, Cosmic, Labwc, Wayfire, River, Gnome, Unknown }
```

Compositor detection: `HYPRLAND_INSTANCE_SIGNATURE`, `SWAYSOCK`, `NIRI_SOCKET`, `KDE_FULL_SESSION` plus `org.kde.KWin` on the session bus, `XDG_CURRENT_DESKTOP` as a hint only. Confirm with an IPC version call before choosing an adapter (Scalpel fails closed on unreadable versions, `SC/desktops/hyprland/policy.ts:19-36`).

**Traits** (platform-neutral, no Wayland types leak out; coordinates in a Sift `LogicalRect` with `f64` fields, explicit conversions because `as_conversions` is denied):

| Trait | Responsibility | Wayland implementations | Fallback |
|---|---|---|---|
| `WindowTracker` | Stream of `GameEvent::{Attached, Moved, Focused, Blurred, Fullscreen, Detached}` with logical rect and output name | `KWinScriptTracker`, `HyprlandIpcTracker`, `SwayIpcTracker`, `NiriIpcTracker`, `WlrToplevelTracker`, `CosmicToplevelTracker` (later) | `XWaylandTracker` from R4 |
| `OverlaySurface` | Map, unmap, set output, set game rect, request redraw | `LayerShellSurface` (iced_layershell) | `RegularWindowSurface` (xdg toplevel, iced winit) |
| `InputRegion` | Set click-through rects, keyboard mode | layer-shell `wl_region` plus keyboard interactivity | regular window: none |
| `Clipboard` | Read text, watch changes, write text | `DataControlClipboard` (ext, then wlr) | X11 selection (R4), focused-window clipboard |
| `HotkeySource` | Global hotkey presses, game-focus gated | `XWaylandGrabs` (R4), `PortalShortcuts` (ashpd), `EvdevHotkeys` (opt-in) | surface-local keys only |
| `InputInjector` | Key combos into the game with spacing, stuck-key safety | `XTestInjector` (R4), `VirtualKeyboardInjector`, `EisInjector` (ashpd plus reis), `UinputInjector` (opt-in) | disabled with a user notice |
| `ScreenCapture` | Capture the game rect | `WlrScreencopy`, `ExtImageCopyCapture`, `ScreenCastPortal` (KWin, interactive once) | disabled |

Selection is a pure function of `WaylandCaps` plus user overrides, unit-tested with fixture capability sets for each compositor row in section 2.2. Every choice and every fallback is exposed in a diagnostics view and in logs.

**Process model**: one Wayland connection shared between iced_layershell and Sift's own protocol objects via `with_connection`, so `WlOutput` handles can be passed to `OutputOption::Output`. Compositor IPC and D-Bus run on tokio tasks and send messages into the iced runtime through a subscription. Hyprland and niri use their event streams (`.socket2.sock`, niri `EventStream`) plus a coalesced re-query; Sway subscribes to `window` and `workspace` events; KWin pushes snapshots.

**Graceful fallbacks** (in order): layer-shell overlay with full feature set; layer-shell overlay with degraded features (for example no capture on KWin until the user approves ScreenCast); X11 overlay through XWayland (R4), which is Scalpel's default and works wherever XWayland stacks above the game; regular floating window. GNOME lands on X11 or regular window by design.

### 3.2 Alternatives considered

| Decision | Chosen | Alternatives | Tradeoff |
|---|---|---|---|
| Presentation | iced_layershell 0.19.1 behind `OverlaySurface` | (a) Fork or vendor iced_layershell; (b) own SCTK 0.21 layer-shell plus `iced_wgpu` compositor-free renderer integration; (c) X11 overlay only via XWayland | iced_layershell already does multi-surface, scaling, input regions. Its single maintainer cadence (no release since July) and SCTK 0.20 pin are risks, mitigated by the trait boundary and a pinned exact version. (b) costs weeks and duplicates iced's shell. (c) fails on KDE windowed fullscreen (#658) and depends on XWayland stacking. |
| Host split | In-process | Separate host process like EOW | The split exists only because of Electron's libwayland symbol clash. In Rust it adds IPC, buffer copies and lifecycle bugs. A crash-isolation argument exists but does not outweigh it. |
| Tracking | Compositor IPC first | Foreign-toplevel only; X11 only | Foreign-toplevel has no positions. X11 has no active window on several compositors and wrong origins on Sway. IPC is exact but per compositor. |
| IPC libraries | Own clients | `hyprland`, `niri-ipc`, `swayipc-async` | GPL licensing for the first two; smol runtime and macOS build failure for the third. Each protocol is small, documented JSON or i3-ipc framing. |
| Surface size | Full-output, unmapped when idle | Game-sized surface (EOW approach); always-mapped full-output | Game-sized reconfigures on every move. Always-mapped likely costs direct scanout and VRR for the game. |
| Keyboard default | `None`, then `OnDemand` armed after first frame, `Exclusive` only for text | Always `OnDemand` | niri focuses on map and would steal game keys. |
| Hotkeys | XWayland grabs, portal, opt-in evdev | evdev by default (Scalpel layer-shell mode) | evdev needs the `input` group, a security and onboarding cost. XWayland grabs only work while an X client is focused, which is exactly when the game needs hotkeys. |
| Injection | XTest first for XWayland games | ydotool (Scalpel on KDE), uinput | ydotool needs a root daemon. uinput needs `/dev/uinput` access and merges with held modifiers on KWin and Sway. |
| Clipboard | data-control | wl-clipboard CLI, focused clipboard | CLI spawns processes and is synchronous. Focused clipboard requires focus Sift does not have. |

### 3.3 What to port from electron-overlay-window (MIT, with attribution)

Worth porting as logic, rewritten in Rust with a header crediting the source:

- `FocusArbiter` blur grace (`EOW/wayland/tracker.ts:48-109`).
- `x11BoundsToLogical` fullscreen detection (`EOW/wayland/tracker.ts:26-46`) as the base of the XWayland geometry mapper.
- Output scale derivation and output-for-rect selection (`EOW/lib/wayland/host.c:755-779`).
- On-demand keyboard arming after the first frame callback (`host.c:380-383,1189-1230`).
- Virtual keyboard keymap handling with the niri loop guard (`host.c:3020-3060`).
- uinput device pre-creation and evdev device filtering by sysfs capabilities (`host.c:2620-2723,2946`).
- KWin script tracker design and stale-script cleanup (`EOW/lib/wayland/kwin.c`), including the UUID validation.
- RemoteDesktop session flow with restore tokens and fallback when persistence is rejected (`EOW/lib/wayland/remote-desktop.c`).
- Pointer probe with transparent surfaces and the niri zero-motion trick (`host.c:3513-3560`), only if Sift needs the pointer position outside its own surface.

Scalpel's equivalents (KWin session, Sway and niri parsers, portal client) are AGPL: re-derive from protocol documentation, use them only as a checklist of edge cases.

## 4. Risks and unknowns

| # | Risk | Likelihood | Impact | Retire by |
|---|---|---|---|---|
| R1 | iced_layershell stagnates or lags iced 0.15 | Medium | High | Exact pin, `OverlaySurface` trait, budget for a fork. Track upstream monthly. PoC P1 exercises every API Sift needs. |
| R2 | Per-surface input region or keyboard changes do not work in multi-surface mode | Medium | High | PoC P1 on ghost (KWin, Sway). |
| R3 | XWayland hybrid (X11 grabs and XTest while presenting via Wayland) behaves differently per compositor, especially xwayland-satellite on niri | Medium | High | PoC P4 on KWin, Sway, Hyprland, niri. Fallbacks: portal shortcuts, virtual keyboard, EIS. |
| R4 | Mapped transparent overlay disables direct scanout or VRR | Medium [I] | Medium (input latency, stutter) | PoC P3: compare `KWIN_DRM` / Hyprland debug overlay scanout state with surface mapped vs unmapped. |
| R5 | Remapping a layer surface per hotkey adds visible latency | Low-Medium | Medium | Measure map-to-first-frame time in P3; if above about 30 ms, keep a pre-created unmapped `wl_surface` and only attach buffers. Feed into R8 benchmarks. |
| R6 | KWin script API changes in Plasma 6.x minor releases | Low | High on KDE | Feature-detect inside the script, CI-free but scripted test on ghost per Plasma upgrade, plus XWayland fallback. |
| R7 | GlobalShortcuts portal UX (approval dialogs, compositor-owned bindings, swallowed keys) confuses users | High | Low-Medium | Make it secondary; document; show binding state. |
| R8 | RemoteDesktop portal prompts on every start (persistence) | Medium | Medium on KDE | bugs.kde.org 480235 is fixed; verify on Plasma 6.3.6 (ghost) and current Plasma. Prefer XTest so this path is rarely used. |
| R9 | No screen capture on KWin without interactive ScreenCast approval | High | Medium (only OCR-style features) | ScreenCast portal with persistence, or XWayland window capture (R4, [U]). |
| R10 | niri IPC omits positions for unfocused tiled windows | Known | Low | Overlay only when the game is focused, which is the common case. |
| R11 | Debian 13 lacks Hyprland 0.56+, niri, COSMIC | Known | Medium for testing | Hyprland from trixie-backports (0.55.2), niri from source, or a second distro (Arch, Fedora) in a VM or on another partition. |
| R12 | Wine Wayland driver becomes Proton default, making PoE a native Wayland client | Low in 2027 [I] | High | Keep Wayland-native fallbacks (virtual keyboard, data-control, foreign-toplevel) real and tested, not stubs. |
| R13 | GPL contamination through a transitive dependency | Low | High | `cargo deny` license policy in CI (R10 track). |

## 5. Proof-of-concept candidates

| ID | Scope | Success criteria | Platform |
|---|---|---|---|
| P0 | Capability probe binary: bind registry, print `WaylandCaps` JSON, detect compositor, query portals over zbus | Output matches section 2.2 for KWin 6.3.6 and Sway 1.10.1 on ghost; runs under 50 ms; type-checks on macOS | Linux (build check on macOS) |
| P1 | iced_layershell daemon: one full-output overlay surface on a named output, a draggable panel, runtime input region equal to the panel rect, keyboard toggle None, OnDemand, Exclusive, a second surface on another output, unmap and remap | Clicks outside the panel reach a test window below; text input works only in Exclusive; OnDemand applied after first frame does not steal focus on map; fractional 1.25 and 1.5 render crisp; no panic on output unplug | Linux (ghost: KWin, Sway; later Hyprland, niri) |
| P2 | Tracker adapters: KWin script over zbus, Sway i3-ipc, Hyprland sockets, niri event stream, wlr foreign-toplevel; all emit the same `GameEvent` stream for a test XWayland window (for example `xterm` or a Wine notepad) | Attach, move, resize, fullscreen, focus and blur events within 50 ms of the change; correct logical rect at scale 1, 1.5 and with negative output origins; Sift's own surface never counts as game blur | Linux |
| P3 | Idle cost and latency: mapped vs unmapped overlay over a fullscreen game or vkcube | Direct scanout and VRR retained when unmapped (compositor debug output); map-to-visible latency measured and recorded as a benchmark baseline | Linux |
| P4 | XWayland hybrid: from a Wayland-presenting Sift process, open an X11 connection to XWayland, grab a hotkey and XTest-inject Ctrl+C into a focused Wine window, read the result via data-control | Works on KWin, Sway, Hyprland; documented behavior on niri with xwayland-satellite; no stuck modifiers after 1000 iterations | Linux (needs Wine and ideally PoE) |
| P5 | Injection fallbacks: virtual keyboard (Sway), EIS via ashpd plus reis (KWin), opt-in uinput | Same Ctrl+C test; restore token reuse avoids a second prompt on KWin | Linux |
| P6 | Live gate: PoE1 and PoE2 under Proton, price-check flow end to end on KWin and one wlroots compositor | Maps to PLAN gate 7 criteria: interactive regions, text focus, dismissal, click-through, alt-tab, DPI | Linux |

## 6. Platform verification matrix

| Item | macOS now | Linux (ghost) | Windows |
|---|---|---|---|
| Shared UI, layout, game-rect relative panel layout, input-region computation from widget tree | Yes (regular window, R2) | Yes | Yes |
| Capability selection logic (pure function over `WaylandCaps` fixtures) | Yes (unit tests) | Yes | n/a |
| Geometry mapping math (logical, physical, X11 origin, fractional, multi-output) | Yes (unit and property tests with fixtures from this report) | Live confirmation | n/a |
| IPC parsers for KWin snapshots, Sway tree, Hyprland clients, niri events | Yes (fixture JSON tests) | Live capture of real JSON per version | n/a |
| `wayland-client`, `wayland-protocols*`, `zbus`, `ashpd`, `wl-clipboard-rs`, `evdev` code | Type-checks (verified) | Runs | n/a |
| `iced_layershell`, `reis`, `swayipc-async` | Does not build (verified); keep behind `cfg(target_os = "linux")` | Builds and runs | n/a |
| Layer surfaces, input regions, keyboard interactivity, scaling | No | Yes | n/a |
| Focus races, dismissal, click-away | Logic only (state machine tests with simulated event orderings) | Live | Separate (R5) |
| Portals (GlobalShortcuts, RemoteDesktop, ScreenCast) | No | Yes (KDE on ghost; Hyprland needs newer build) | n/a |
| XWayland hybrid paths | No | Yes | n/a |
| CI | `cargo check` for Linux target via cross-compilation needs libwayland headers; prefer a Linux runner (R10) | Ubuntu or Debian runner with `libwayland-dev libxkbcommon-dev` | Windows runner |

### 6.1 Live testing plan on ghost

Order by expected player share and by what Debian 13 ships [V for package versions from sources.debian.org; I for player share]:

1. **KDE Plasma 6.3.6 (trixie)**: KWin script tracker, layer-shell overlay over Proton PoE in windowed fullscreen and fullscreen (Scalpel #658 scenario), ext-data-control, RemoteDesktop plus EIS (libei 1.3.901 in trixie), GlobalShortcuts portal approval flow, fractional 1.25 scaling with XWayland "apply scaling themselves" on and off. KDE is the default desktop of the gaming distributions that appear most in Scalpel's Linux issues (CachyOS, Fedora KDE, Bazzite), so it gets priority. [I]
2. **Sway 1.10.1 (trixie)**: generic wlroots path, i3-ipc tracker, virtual keyboard, wlr-screencopy, X11 origin mismatch case.
3. **Hyprland 0.55.2 (trixie-backports)**, ideally also 0.57.x from source: socket IPC tracker, focus-grab dismissal, InputCapture and GlobalShortcuts via xdph. Hyprland users are the most active Linux reporters in Scalpel's tracker (#617, #623, #632, #639).
4. **niri (build from source, 26.04 or newer)**: event-stream tracker, on_demand map-focus quirk, xwayland-satellite hybrid behavior, keymap loop guard.
5. **labwc 0.8.3 (trixie)** and **Wayfire 0.9.0 (trixie)**: smoke tests of the generic foreign-toplevel adapter and on_demand support.
6. COSMIC and river: not packaged in Debian 13; defer to community testers or a VM with another distro.

Each run records: compositor version, scales, output layout, `WaylandCaps` JSON, tracker event log, and pass or fail per gate criterion. Store the captured IPC JSON as test fixtures.

## 7. Cross-track implications

- **R2 (Iced integration)**: iced_layershell owns the event loop on Linux Wayland, replacing iced's winit runner. The app must be a runner-agnostic `update`/`view`/`subscription` core with two thin entry points. Settings windows on Wayland can be `NewBaseWindow` xdg toplevels in the same runtime. Interactive-rect extraction from the widget tree is needed for input regions on every platform.
- **R4 (X11/Wine/Proton)**: the hybrid design depends on R4's x11rb layer working against XWayland while Sift presents through Wayland: geometry fallback, XI2 raw events, passive grabs, XTest, X selections. R4 should test under KWin, Sway, Hyprland and xwayland-satellite, not only Xorg.
- **R5 (Windows)**: share the `WindowTracker`, `InputRegion`, `HotkeySource`, `InputInjector` trait shapes; Windows is the reference for "overlay never takes focus unless text entry".
- **R6 (Workspace)**: a Linux-only module or crate for Wayland with `cfg` gating; IPC clients as small internal modules; no GPL crates; feature flags per optional backend (portal, evdev, uinput).
- **R7 (Item parsing)**: clipboard arrives through a watcher stream, not a synchronous read after a sleep; parsing must accept text from XWayland-bridged selections, possibly with CRLF.
- **R8 (Performance)**: benchmark map-to-first-frame latency, idle cost with surface unmapped, render cost of a full-output surface at 4K and fractional scales, tracker CPU while the game runs.
- **R9 (Design system)**: panels are positioned relative to a game rect inside a larger surface; design tokens must hold at fractional scales 1.25 and 1.5; cursor changes go through cursor-shape names.
- **R10 (Testing/CI/packaging)**: Linux CI needs Wayland dev packages; `cargo deny` with a license allowlist; packaging must ship a `.desktop` file whose id matches the portal Registry app id; optional udev rules or documentation for evdev and uinput opt-ins; fixture-based tests for IPC parsers and focus state machines.

## 8. Sources

Local references (read-only):

- electron-overlay-window fork, MIT: `src/lib/wayland/README.md`, `src/lib/wayland/host.c`, `src/lib/wayland/host.h`, `src/lib/wayland/kwin.c`, `src/lib/wayland/remote-desktop.c`, `src/wayland/tracker.ts`, `src/wayland/layer-window.ts`, `src/index.ts`, `FORK.md`.
- Scalpel fork, AGPL-3.0: `packages/platform/src/linux/` files `common/wayland/{focus,window-tracker,window-geometry,geometry-provider,clipboard}.ts`, `common/layer-shell/{support,adapter,windowing,backend,capture,native-shortcuts}.ts`, `common/global-shortcuts/{portal,evdev}.ts`, `common/key-injection.ts`, `common/clipboard.ts`, `common/regular-window/backend.ts`, `common/display.ts`, `desktops/index.ts`, `desktops/kde-plasma/{support,adapter,focus,input,tracker,session}.ts`, `desktops/hyprland/{tracker,policy,focus,geometry,adapter,ipc,game-mode,backend}.ts`, `desktops/sway/geometry.ts`, `desktops/niri/geometry.ts`, `desktops/umbriel/geometry.ts`, `FORK.md`.
- Local experiment: `/private/tmp/sift-research-r3/probe` (cargo check results), crate sources under `/private/tmp/sift-research-r3/crates/`.

Upstream issues and PRs (read with `gh`):

- Scalpel issues: [#709](https://github.com/scalpelpoe/scalpel/issues/709), [#658](https://github.com/scalpelpoe/scalpel/issues/658), [#639](https://github.com/scalpelpoe/scalpel/issues/639), [#632](https://github.com/scalpelpoe/scalpel/issues/632), [#640](https://github.com/scalpelpoe/scalpel/issues/640), [#310](https://github.com/scalpelpoe/scalpel/issues/310), [#493](https://github.com/scalpelpoe/scalpel/issues/493).
- Scalpel PRs: [#665](https://github.com/scalpelpoe/scalpel/pull/665), [#695](https://github.com/scalpelpoe/scalpel/pull/695), [#712](https://github.com/scalpelpoe/scalpel/pull/712), [#617](https://github.com/scalpelpoe/scalpel/pull/617).
- electron-overlay-window PRs [#13](https://github.com/scalpelpoe/electron-overlay-window/pull/13) to [#22](https://github.com/scalpelpoe/electron-overlay-window/pull/22).

Protocol and compositor data:

- wayland.app data files: https://github.com/vially/wayland-explorer/tree/main/src/data/compositors (kwin, hyprland, sway, niri, wayfire, river, cosmic, labwc, mutter, gamescope JSON).
- wlr-layer-shell protocol: https://wayland.app/protocols/wlr-layer-shell-unstable-v1
- niri layer-shell notes: https://niri-wm.github.io/niri/Layer%E2%80%90Shell-Components.html
- niri IPC: https://niri-wm.github.io/niri/IPC.html and https://docs.rs/niri-ipc/latest/niri_ipc/struct.WindowLayout.html
- Hyprland 0.56 release and Lua: https://hypr.land/news/update56/, https://hypr.land/news/26_lua/, https://wiki.hypr.land/0.56.0/Configuring/Advanced-and-Cool/Using-hyprctl/
- Hyprland on_demand discussion: https://github.com/hyprwm/Hyprland/discussions/12663
- xfce4-panel on_demand report: https://gitlab.xfce.org/xfce/xfce4-panel/-/issues/732
- wlr-protocols keyboard interactivity proposal: https://gitlab.freedesktop.org/wlroots/wlr-protocols/-/merge_requests/100

Portals:

- `hyprland.portal`: https://github.com/hyprwm/xdg-desktop-portal-hyprland (v1.5.0, 2026-10-28)
- `wlr.portal` and `src/remotedesktop/remotedesktop.c`: https://github.com/emersion/xdg-desktop-portal-wlr (v0.9.0, 2026-11-12)
- `cosmic.portal`: https://github.com/pop-os/xdg-desktop-portal-cosmic
- `kde.portal`: https://github.com/KDE/xdg-desktop-portal-kde
- `resources/niri-portals.conf`: https://github.com/YaLTeR/niri
- KDE bug 480235: https://bugs.kde.org/show_bug.cgi?id=480235

Crates (crates.io API, 2026-12-21):

- https://crates.io/crates/iced (0.14.0), https://crates.io/crates/iced_layershell (0.19.1), https://crates.io/crates/layershellev (0.19.1)
- https://crates.io/crates/smithay-client-toolkit (0.21.1), https://crates.io/crates/wayland-client (0.31.15), https://crates.io/crates/wayland-protocols (0.32.13), https://crates.io/crates/wayland-protocols-wlr (0.3.12), https://crates.io/crates/wayland-protocols-misc (0.3.12), https://crates.io/crates/wayland-protocols-plasma (0.3.12)
- https://crates.io/crates/zbus (6.8.0), https://crates.io/crates/ashpd (0.14.3), https://crates.io/crates/reis (0.7.1)
- https://crates.io/crates/evdev (0.13.2), https://crates.io/crates/input-linux (0.7.1), https://crates.io/crates/uinput (0.1.3)
- https://crates.io/crates/wl-clipboard-rs (0.9.5), https://crates.io/crates/smithay-clipboard (0.7.3)
- https://crates.io/crates/swayipc (4.0.0), https://crates.io/crates/swayipc-async (3.0.0), https://crates.io/crates/hyprland (0.3.13, GPL-3.0-or-later), https://crates.io/crates/niri-ipc (26.4.0, GPL-3.0-or-later)

Debian packages (sources.debian.org API): sway, kwin, hyprland, labwc, wayfire, xdg-desktop-portal-wlr, xdg-desktop-portal-hyprland, xdg-desktop-portal-kde, ydotool, wl-clipboard, libei, gamescope; niri, cosmic-comp, river and xwayland-satellite return no Debian source package.
