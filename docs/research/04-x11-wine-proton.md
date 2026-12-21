# R4: X11, XWayland, Wine and Proton integration

Research track R4 for Sift. Date: 2026-12-21. Scope: the X11 and XWayland overlay path, including Wine and Proton specifics. Research only; no Sift code was changed.

Conventions used below:

- **Verified** means I read the source, ran a command or read the live page, and the citation says where.
- **Inference** means a conclusion drawn from verified facts that has not been run against a live game.
- **Unknown** means it needs a test on ghost or another machine before anyone relies on it.
- Scalpel paths are relative to `refs/scalpel`, electron-overlay-window (EOW) paths to `refs/electron-overlay-window`. Wine paths are `dlls/...` in `wine-mirror/wine` at master (`VERSION` = `Wine version 12.0-rc3`) unless a tag or the Valve fork is named.

## 1. Summary

1. **Split "where the game lives" from "what Sift draws with".** An XWayland game means Sift tracks it, reads hotkeys, injects keys and reads the clipboard through X11, whatever surface Sift draws on. Build the X11 adapters as a "game-side" backend that the X11 overlay surface and the Wayland layer-shell surface can both use.
2. **Default surface: one override-redirect ARGB window per tracked game**, sized to the game's client area. Click-through comes from XShape `ShapeInput` rectangles that Sift sets from the layout of its interactive widgets. Never use iced's whole-window `enable_mouse_passthrough` on X11, because winit's version overwrites the input shape with all or nothing.
3. **Keep a managed overlay mode as a per-WM fallback.** It uses `WM_TRANSIENT_FOR` set to the game, `WM_HINTS.input = false`, skip-taskbar/pager and, on KWin, possibly the OSD window type. On KWin, `_NET_WM_STATE_ABOVE` alone sits *below* an active fullscreen window (verified in KWin's `belongsToLayer`).
4. **Wine pointer grabs are the main X11 interaction risk, and the fix depends on the Wine version.** Wine 11+ and Proton 10/11 derive the game's foreground state from root `_NET_ACTIVE_WINDOW`, so focusing an override-redirect overlay no longer frees the fullscreen cursor-clip grab (Scalpel #658). Plan a `FocusBroker` with two candidate strategies. Wine itself supports the first: while another client holds an active keyboard grab, Wine releases its clip grab and re-applies it when the grab ends. The second, Scalpel's root-property handoff, has been verified in the field. A PoC on ghost picks the default.
5. **Hotkeys: XInput2 raw key events on the root window by default** (observe, never consume). An optional per-binding exclusive mode uses `XGrabKey`. Under XWayland both only see keys while an X client such as the game has keyboard focus. That matches the "only while PoE is focused" requirement.
6. **Key injection: XTest with keysym-to-keycode resolution and explicit handling of held modifiers.** Under KWin 6.1 to 6.3 (Debian 13 ships 6.3.6), Xwayland is started with `-enable-ei-portal`, so XTest may route through the RemoteDesktop portal and prompt the user. Test this on ghost early.
7. **Clipboard: a thin x11rb module for the copy flow.** It waits on XFixes `SetSelectionOwner` events, checks that the owner is the game process, converts to `UTF8_STRING`, supports INCR and uses explicit timeouts. Use `arboard` 3.7 only for writes that need a background serving thread. Wine creates a new selection-owner window on every Win32 clipboard change, so owner change is a reliable signal even when the same text is copied twice.
8. **Rust stack: x11rb 0.13.2 (not 0.14 yet) with `RustConnection` on a dedicated thread.** winit 0.30.13, arboard 3.7 and iced's `window_clipboard` all pin x11rb 0.13. Moving to 0.14 would duplicate the crate until iced adopts winit 0.31, which already requires x11rb 0.14. Reach the iced window through `iced::window::raw_id` (the X window id) and apply properties from Sift's own connection before mapping.
9. **Gamescope, Steam Deck Game Mode and `winewayland.drv` are explicit non-goals for the X11 path.** Gamescope can composite an X11 window marked `GAMESCOPE_EXTERNAL_OVERLAY` above the game, but gives it no input: a read-only HUD at best. A game on winewayland is a native Wayland client with app id equal to the lowercased exe name, and belongs to R3.
10. **Verification on ghost has two tiers.** Automated runs happen as user `t3code` in rootless Podman with lavapipe: Xvfb plus a window manager, headless sway/labwc/KWin with Xwayland, and Wine 10 and 11+ running a Win32 grab test program. Manual runs happen on the physical seat under another user, with real Steam, Proton, PoE and a real GPU, using a probe CLI that writes fixtures to a shared directory. Debian 13 ships KWin 6.3.6, Xwayland 24.1.6 and Wine 10.0, but the Wine behavior that broke Scalpel needs Wine 11+ or Proton 10+ and was reported on KWin 6.8. So containers must pin newer KWin and Wine, as PR #695 did.

## 2. Findings

### 2.1 How the reference implementations work

#### 2.1.1 electron-overlay-window `src/lib/x11.c` (MIT, portable with attribution)

The library uses a dedicated worker thread with its own XCB connection. It finds the game by title only and reports `attach`, `focus`, `blur`, `detach`, `fullscreen` and `moveresize`.

| Behavior | Mechanism | Evidence |
|---|---|---|
| Active window detection | `PropertyChangeMask` on the root, `PropertyNotify` for `_NET_ACTIVE_WINDOW`, then a `GetProperty` of the root's `_NET_ACTIVE_WINDOW` | `x11.c:531-533`, `x11.c:471-486`, `x11.c:72-84` |
| Title changes of the active window | Selects `PropertyChangeMask` on the current active window and re-checks it on `_NET_WM_NAME` changes. Event masks on the previous active window are dropped | `x11.c:477-490` |
| Identification | Exact match of `_NET_WM_NAME` (UTF8_STRING) against a list of titles. No `WM_CLASS`, no PID | `x11.c:86-106`, `x11.c:358-372` |
| Fallback when `_NET_ACTIVE_WINDOW` is not maintained | Breadth-first `QueryTree` walk that batches requests per tree level. Unviewable subtrees are skipped, `_NET_WM_NAME` falls back to `WM_NAME`, matches are tried from the top of the stack | `x11.c:154-249`, `x11.c:251-284` |
| Geometry | `GetGeometry` for size plus `TranslateCoordinates(wid, root, 0, 0)` for the root-relative origin of the client area. This is correct under reparenting WMs without reading frame extents | `x11.c:108-126` |
| Geometry updates | `StructureNotifyMask` on the target and a re-query on every `ConfigureNotify`, real or synthetic. The JS side throttles moves to 34 ms | `x11.c:381-383`, `x11.c:464-469`, `src/index.ts:288` |
| Fullscreen | Reads `_NET_WM_STATE` and looks for `_NET_WM_STATE_FULLSCREEN` on attach and on each `PropertyNotify` of that atom | `x11.c:286-300`, `x11.c:487-488` |
| Destroy | `DestroyNotify` marks the target destroyed and detaches it on the next active-window change | `x11.c:456-462`, `x11.c:340-346` |
| Overlay window type | Override-redirect, set by `ChangeWindowAttributes` before the Electron window is first mapped | `x11.c:524-529`, history `1884428 x11: use override-redirect #48` |
| Focus | `SetInputFocus(RevertToParent, CurrentTime)` on the overlay or the target. Upstream replaced the EWMH `_NET_ACTIVE_WINDOW` client message with direct `SetInputFocus` (commit `131dba9`) | `x11.c:651-659` |
| Click-through | Not in C. Electron's `setIgnoreMouseEvents(true/false)` toggles the whole window | `src/index.ts:265-276`, `src/index.ts:491-510` |
| Stacking | `setAlwaysOnTop(true, 'screen-saver')` after each show. That is `_NET_WM_STATE_ABOVE`, which window managers ignore for override-redirect windows, so stacking actually comes from override-redirect | `src/index.ts:265-276` |
| Blur policy | Hides the overlay when the game loses focus unless the overlay itself is focused or about to be | `src/index.ts:295-305` |
| Scaling | Divides X11 physical pixels by Electron's display scale factor | `src/index.ts:344-357` |
| Shutdown and retargeting | Stop pipe plus eventfd. Only the worker touches target state, which avoids reading replies on another thread | `x11.c:39-48`, `x11.c:544-570` |

What is worth porting: the worker design (one connection, `poll` over the X fd plus a wake fd, a stop check that the event backlog cannot starve), the batched tree search, the translate-coordinates geometry and the event-mask hygiene. In Rust this becomes a thread owning an x11rb `RustConnection` and polling its fd next to a `crossbeam`/`tokio` wake channel. Credit EOW in a module doc comment and in `NOTICE`/README credits.

What is weak:

- Title-only matching (see 2.1.3).
- `CurrentTime` focus requests.
- No restacking when a window manager raises the game above the override-redirect overlay.
- No compositor detection.
- Whole-window input toggling instead of input regions.

#### 2.1.2 Scalpel `packages/platform/src/linux/common/x11-xwayland` (AGPL-3.0, behavior only)

- **`_NET_ACTIVE_WINDOW` handoff** (`active-window.ts:19-24`, `:28-36`, `:38-50`). When the overlay takes focus and the active window's `_NET_WM_NAME` is a game title, Scalpel writes the overlay's window id directly into the root `_NET_ACTIVE_WINDOW` property and remembers which game it replaced. On return it restores the game, unless something else has become active since. If the game has left `_NET_CLIENT_LIST`, it writes 0. If a read or write fails, it keeps the handoff state and retries later (`active-window.test.ts:94-106`). It opens a short-lived libxcb connection through `koffi` for each call (`xcb.ts:57-101`).
- **Wiring** (`overlay-window-backend.ts:18-51`). `activateOverlay` calls EOW's `SetInputFocus` first and then the handoff. `focusTarget` does the same in reverse. Errors are swallowed so focus still works without X.
- **Managed-overlay transient link** (`transient.ts:3-19`, used at `overlay-window-backend.ts:70-77`). For the non-override-redirect overlay, Scalpel sets `WM_TRANSIENT_FOR` on the overlay to the client whose `_NET_WM_NAME` matches the game title. The comment says KWin keeps transients above a fullscreen parent.
- **DIP conversion** (`dip.ts:4-24`) divides by the scale factor of the nearest display, as EOW does.
- **Game display mode** (`overlay-window-backend.ts:81-86`). An X11 attach is taken as proof that the game runs through X11/XWayland and is reported as such.

Scalpel's PR #695 description lists the known limits. X has no property compare-and-set, so the write can overwrite a window activated between read and write. Electron's `isFocused()` lags `FocusOut`. Verification used `kwin_wayland` 6.8.4, Xwayland 24.1.15 and Wine 11.23 in a container (`gh pr view 695 -R scalpelpoe/scalpel`). A reviewer noted that the property is not restored on hide, close, crash or quit, and that writing 0 when the game is gone is wrong. Sift should restore on every exit path and skip the write rather than write 0.

#### 2.1.3 Window identification lessons from Scalpel

Scalpel's matcher (`common/game-window-identity.ts:125-269`) shows which signals hold up in practice:

- **Title alone is not enough.** Steam, Heroic, browsers and wikis open windows titled like the game. Scalpel rejects utility titles (`:136-137`) and launcher identities (`:127-128`). A title-only match is accepted only when there is no app id or the app id is a known wrapper (`:131`, `:254-256`).
- **Strong app identities** (`:157-174`):
  - `pathofexile2*` and `poe2` name PoE2.
  - `pathofexilesteam` is shared by both games, so the title decides.
  - `steam_app_<digits>` proves "a Steam game" but needs the title.
  - Bare `pathofexile` or `pathofexile-exe` needs the title.
- **Fixtures** (`game-window-identity.test.ts:18-215`) include `steam_app_238960`, `steam_app_2694490`, `pathofexilesteam.exe`, `pathofexile2.exe`, `com.poe.game`, `wine`/`Wine` and `pathofexile-exe`.

Verified facts that ground these values:

- **PoE1 Steam app id is 238960; PoE2's is 2694490.** SteamDB and the store page list App ID 2694490 for Path of Exile 2 ([SteamDB](https://steamdb.info/app/2694490), [Steam](https://store.steampowered.com/app/2694490/Path_of_Exile_2/)). The store page says PoE2 leaves Early Access on 2026-12-11, so title strings could change after launch. Record fixtures after launch.
- **Proton sets `WM_CLASS` res_name and res_class to `steam_app_<SteamAppId>`, or `steam_proton` when `SteamAppId` is unset.** This is in `ValveSoftware/wine` branches `proton_10.0`, `proton_11.0`, `experimental_10.0` and `bleeding-edge`, in `dlls/winex11.drv/window.c` `set_initial_wm_hints` (`proton_11.0` lines 1246-1263).
- **Upstream Wine sets both `WM_CLASS` fields to the lowercased executable name.** This applies to Lutris, Bottles and Heroic with non-Proton runners, so the class is `pathofexile.exe`, `pathofexilesteam.exe` and so on (`window.c:1168-1173`, `process_name`). The Wayland driver uses the same lowercased name as the `xdg_toplevel` app id (`winewayland.drv/wayland_surface.c:438-439`, `waylanddrv_main.c:62-88`).
- **Wine sets `_NET_WM_PID` to the Unix pid of the Wine process** (`window.c` `set_initial_wm_hints`, right after the class hints).
- **umu-launcher**, used by Heroic, Lutris and Faugus with GE-Proton, sets `SteamAppId` to the part after `umu-` in `GAMEID`, else `"0"` (`umu/umu_run.py:274-282`). With a Proton build carrying Valve's patch, the class is then `steam_app_238960` when the user picks `umu-238960`, or `steam_app_0` otherwise. Which `GAMEID` Heroic and Lutris pass for PoE is **unknown**: record fixtures.
- **Unknown:** the exact executable names for each store and game (`PathOfExile.exe`, `PathOfExile_x64.exe`, `PathOfExileSteam.exe`, `PathOfExileEGS.exe`). Scalpel's comments claim the Steam exe is shared by both games (`game-window-identity.ts:161-163`, `src/main/client-log/path-resolver.ts:13`). Treat exe names as hints that `/proc/<pid>/cmdline` confirms, not as constants.

### 2.2 Active window, geometry, stacking and transparency on X11

**Active window.** `_NET_ACTIVE_WINDOW` on the root, watched through `PropertyNotify`, is the right primary signal on EWMH window managers. EOW's `QueryTree` fallback covers window managers that do not maintain it, such as xwayland-satellite setups. It also covers the window where a property write has replaced the real active window.

**Proposed tracker state machine** (inference; it combines both references and fixes their gaps):

1. On `_NET_ACTIVE_WINDOW` change, read `_NET_WM_NAME`, `WM_NAME`, `WM_CLASS`, `_NET_WM_PID`, `_NET_WM_STATE` and `_NET_WM_WINDOW_TYPE` in one pipelined batch.
2. Classify with a pure `identify(&WindowFacts) -> Match` function, ported in spirit from Scalpel's rules but written from scratch.
3. Confirm with `/proc/<pid>/cmdline` and `/proc/<pid>/environ` (`SteamAppId`). If `_NET_WM_PID` is missing or the PID is in another namespace, as with Flatpak Steam, ask the X-Resource extension (`res_query_client_ids` with `LOCAL_CLIENT_PID`). It reports the PID the X server sees from the socket. **Unknown:** whether XRes gives a host PID for Flatpak Steam clients under Xwayland. Test on ghost.
4. Keep a game window once attached even while it is not active, so geometry tracking continues and the overlay can show non-interactive HUD elements if product wants that.

**Geometry.** Keep the client area in root coordinates from `GetGeometry` plus `TranslateCoordinates` (EOW `x11.c:108-126`). Also select `StructureNotify` on the frame, the ancestor that is a direct child of root (found with `QueryTree`). Not every window manager sends the ICCCM synthetic `ConfigureNotify` when a frame moves without a resize. `_NET_FRAME_EXTENTS` is only needed if Sift ever anchors to the frame. Fullscreen Wine windows are undecorated. Inference: re-query on any `ConfigureNotify` of client or frame, coalesce to one query per frame tick, and emit `GameGeometry { rect_px, monitor }` in X root pixels.

**Monitors.** Use RandR 1.5 `GetMonitors` and subscribe to RandR screen-change notifications. Scalpel #639 shows what goes wrong otherwise. libuiohook subtracted the first CRTC's origin from global mouse coordinates, and after an XWayland output was removed and re-added every click looked "outside" the panel. Sift should never hit-test with global hook coordinates. Its own window's pointer events are authoritative (see 2.3).

**Fullscreen.** Wine sets `_NET_WM_STATE_FULLSCREEN` when a window covers its monitor. So to the X server, "exclusive fullscreen" and "windowed fullscreen" both look like a fullscreen managed window (inference from `window.c` fullscreen-state logic; verify with `xprop` on ghost for both PoE modes). Wine's display-mode virtualization means the game's mode change does not change the real X screen mode in current Wine and Proton (inference; Wine 9.22 and later headlines). Sift should treat "fullscreen" as a property of the game window and not depend on real mode switches.

**Stacking.**

- *Override-redirect.* The window manager does not manage it. On KWin (X11 and Wayland) unmanaged windows belong to `OverlayLayer`, the top layer (`kwin src/window.cpp:537-544`, layer order in `src/effect/globals.h:148-162`). On sway, Xwayland unmanaged surfaces are in a scene layer above `fullscreen` and `fullscreen_global` (`sway/tree/root.c:43-56`). On plain Xorg window managers (i3, Openbox, xfwm4), override-redirect windows are ordinary children of root, and a window manager that raises the game's frame covers them. Sift must select `SubstructureNotify` on root (allowed; only `SubstructureRedirect` is exclusive) and re-raise its overlay with `ConfigureWindow(stack_mode = Above)` when another top-level is restacked above it. **Unknown:** Hyprland's treatment of Xwayland override-redirect windows over fullscreen. Scalpel issues #632 and #639 suggest it works.
- *Managed.* `_NET_WM_STATE_ABOVE` maps to KWin's `AboveLayer`, which is below `ActiveLayer` (active fullscreen windows) (`window.cpp:577-583`). That is why Scalpel uses `WM_TRANSIENT_FOR`. Two KWin-specific types sit above `ActiveLayer`: `CriticalNotificationLayer` and `OnScreenDisplayLayer` (`window.cpp:566-573`). A managed overlay typed `_KDE_NET_WM_WINDOW_TYPE_ON_SCREEN_DISPLAY` is a candidate there. Inference, needs a PoC.

**Override-redirect versus managed.**

| | Override-redirect (default) | Managed (fallback) |
|---|---|---|
| Stacking over fullscreen | Top layer on KWin and sway. Needs re-raise on Xorg window managers | Window manager specific; KWin needs a transient or OSD type |
| Focus | The window manager never focuses it. Sift must use `SetInputFocus` or a keyboard grab | The window manager focuses it; focus-stealing prevention may block (#658 thread) |
| `_NET_ACTIVE_WINDOW` | Never becomes active, so Wine 11+ keeps the game foreground (good for game state, bad for the pointer grab) | Becomes active legitimately, so Wine drops foreground and the clip, but the game sees a real deactivation |
| Taskbar, alt-tab, pager | Invisible to all | Needs skip-taskbar and skip-pager |
| Placement | Exact | The window manager may move or tile it (tiling window managers) |
| Under XWayland | Compositor-dependent mapping; broken on xwayland-satellite/niri ([niri discussion](https://github.com/niri-wm/niri/discussions/3986)) | Treated like any X11 toplevel |

**Transparency.** winit picks a 32-bit TrueColor visual when the window is transparent (`winit-0.30.13/src/platform_impl/linux/x11/window.rs:241-254`). iced_wgpu prefers `PostMultiplied`, then `PreMultiplied`, then `Auto` composite alpha (`iced_wgpu-0.14.0/src/window/compositor.rs:127-137`). On Xorg an ARGB window is only translucent when a compositing manager owns the `_NET_WM_CM_S<screen>` selection. Without one, transparent pixels show black or garbage. Sift should watch that selection (XFixes selection events) and, when no compositor runs, fall back to an XShape *bounding* shape cut to the panel rectangles, accepting hard edges. Under XWayland the Wayland compositor always composites, so this does not apply. **Unknown:** Vulkan alpha support on NVIDIA's proprietary driver on X11. R2 owns renderer alpha, but the X11 adapter must report `transparent: bool` so the UI can switch to an opaque theme.

**Compositor unredirection.** Compositors such as KWin X11 and picom with `unredir-if-possible` unredirect a fullscreen window and stop doing so when something overlaps it. A mapped overlay window, even fully transparent and input-empty, costs composition while it is mapped. Inference: unmap the overlay, or shrink it to zero area, when nothing is visible, instead of keeping a full-screen transparent window mapped. This feeds R8's idle-cost budget.

### 2.3 Click-through: XShape input regions

- **X11 has a separate input shape** (`ShapeInput`, Shape 1.1). Setting it to the union of interactive rectangles makes everything else click-through, with no focus change. x11rb exposes it as `shape_rectangles(SO::SET, SK::INPUT, ...)`. A throwaway crate using x11rb 0.13.2 with `shape`, `xfixes`, `xinput`, `xtest`, `randr`, `res` and `record` compiles on macOS with `dl-libxcb` (verified with `cargo check` under `/private/tmp/sift-research-r4/x11probe`).
- **winit's `set_cursor_hittest` is all or nothing on X11.** It sets the input shape to the full window or empty (`winit-0.30.13/src/platform_impl/linux/x11/window.rs:1623-1653`). iced 0.14's `window::enable_mouse_passthrough` and `disable_mouse_passthrough` call it (`iced_runtime-0.14.0/src/window.rs:487-501`, `iced_winit-0.14.1/src/lib.rs:1657-1662`). Sift's X11 `InputRegion` adapter must own the input shape exclusively and never call these iced tasks on X11, or the two writers will fight.
- **Region source.** The UI layer (R2, R9) must publish the rectangles of interactive widgets in window-local physical pixels after each layout, and the adapter diffs and applies them. One `ShapeRectangles` request per change is cheap. Inference: update at most once per frame and only when the set changes.
- **Do not decide inside or outside with global hooks.** Scalpel #648 and #639 show global hooks delivering no mouse events or wrong coordinates. With ShapeInput, Sift's own window receives `ButtonPress` inside its regions. "Click outside to dismiss" can use an XI2 raw button event on root, which carries no coordinates of its own, plus a `QueryPointer` check against the regions.

### 2.4 Focus, Wine pointer grabs and keyboard grabs

**Mechanism, verified in Wine source:**

- **Clip enforcement.** Wine enforces a Win32 `ClipCursor` rectangle with an X pointer grab on a private clip window: `XGrabPointer(display, clip_window, False, ..., confine_to = clip_window)` (`winex11.drv/mouse.c:443-514`, grab at `:490-493`). While grabbed, every pointer event goes to Wine. An override-redirect overlay above the game gets no clicks. This is the "overlay visible, clicks reach the game" symptom of Scalpel #658, #425 and #648's Linux comment.
- **Two triggers for the clip.** (a) The game calls `ClipCursor`. PoE does this with "Confine mouse to window"; a commenter on PR #695 reproduced the bug that way. (b) `clip_fullscreen_window` clips a fullscreen foreground window automatically (`win32u/input.c:2802-2851`). With the default `grab_fullscreen = FALSE` (`win32u/input.c:421`; same default in `ValveSoftware/wine proton_11.0`), the automatic clip only happens when the monitor rectangle equals the whole virtual screen and Wine is not in a virtual desktop (`:2833-2837`). That is a single-monitor setup. This explains the #658 report that the Umbriel overlay "is only clickable if I have a 2nd monitor enabled" (inference that fits the code exactly).
- **Wine re-clips only when its process has X focus.** `grab_clipping_window` returns early "if the X input focus is on another process window" (`mouse.c:454-455`) and refuses to clip while `keyboard_grabbed` (`mouse.c:459-463`).
- **Wine 11+ and Proton 10/11 take the foreground from `_NET_ACTIVE_WINDOW`.** `window.c` derives the Win32 foreground window from `current_state.net_active_window` (`window.c:1846-1851`). When the window manager supports `_NET_ACTIVE_WINDOW`, `focus_out` does not reset the foreground (`event.c:761`). This tracking exists at the `wine-11.0` tag and in Valve's `proton_10.0` and `proton_11.0` branches, but not at `wine-10.0` (0 occurrences of `net_active_window` in its `window.c`). At `wine-10.0`, `focus_out` sets the foreground to the desktop whenever X focus leaves the process (`wine-10.0 event.c:904-913`). That releases the clip but deactivates the game.
- **Version consequence.** With Wine 10.0, which Debian 13 packages, `SetInputFocus` on an override-redirect overlay is enough to free the pointer, at the cost of a real game deactivation. Scalpel #489's "works on Proton 9.0-4, broken on later Proton" fits this boundary (inference). With Wine 11+ or Proton 10+, focus moves but the foreground and the clip grab stay. That is #658.
- **Wine has a built-in exception for keyboard grabs.** On `FocusOut` with mode `NotifyGrab` or `NotifyWhileGrabbed`, Wine sets `keyboard_grabbed`, calls `ungrab_clipping_window()`, and ignores the event for foreground purposes (`event.c:822-825`). On `FocusIn` after the grab ends it calls `reapply_cursor_clipping()` (`event.c:720-725`). The same code exists at `wine-10.0` (`event.c:864-866`, `:952-953`) and in `proton_11.0` (`event.c:918-920`, `:1030-1031`). Wine also refuses `SetCursorPos` warps while keyboard-grabbed (`mouse.c:1438-1442`).

**Candidate strategies for Sift's `FocusBroker`** (moving between passive and interactive overlay states):

| Strategy | How | Pros | Cons |
|---|---|---|---|
| A. Active keyboard grab (recommended to validate first) | Interactive mode: `GrabKeyboard(owner_events = true, grab_window = overlay)`. Exit: `UngrabKeyboard` | Uses a documented Wine path (`event.c:822-825`, `:720-725`) on Wine 10, 11 and Proton. Game keeps foreground, no deactivation or minimize. No focus-stealing prevention involved. Keyboard goes to the overlay for text fields without `SetInputFocus`. The server drops the grab automatically if Sift dies | While held, Xorg window manager key bindings (alt-tab) do not fire. Needs an Escape key, outside click, game blur and a watchdog to release. Fails with `AlreadyGrabbed` if another client grabs. Under XWayland only works while Xwayland has Wayland keyboard focus (true when the game is focused). Not yet run against a real game |
| B. Root `_NET_ACTIVE_WINDOW` property handoff (Scalpel #695) | Write the overlay id to root `_NET_ACTIVE_WINDOW`; restore on exit | Verified in the field on KWin 6.8 with Proton | Lies to every EWMH client without the window manager's consent; the window manager may overwrite it. Race without compare-and-set. Must restore on every exit path, including a crash (impossible after SIGKILL). Only addresses Wine 11+ |
| C. `SetInputFocus` only (EOW) | `SetInputFocus(overlay)` | Simple; fixes Wine 10 | Broken on Wine 11+ and Proton 10+. Deactivates the game on Wine 10. Moving focus while keys are held leaves stuck keys in the game (Scalpel #489) |
| D. Managed overlay plus EWMH activation | `_NET_ACTIVE_WINDOW` client message, source 2 | Standard-conformant | Focus-stealing prevention (KWin #658 comments). The game really deactivates. Tiling window managers may rearrange |

Recommendation: implement A and B behind `FocusBroker`, select per environment with a probe, log the chosen strategy, and make it a setting. Default to A if the PoC on ghost passes on Wine 10.0, Wine 11+ in a container, and Proton 10/11 via Steam. Otherwise default to B. Never change X focus on hover, only on an explicit interaction (lesson from #489's stuck keys and the plan's focus rule).

### 2.5 Hotkeys on X11

| Option | Consumes key? | Sees keys when | Notes |
|---|---|---|---|
| XInput2 raw events (`XI_RawKeyPress`/`Release` on root, XI 2.1+) | No | Any focus within this X server; raw events are delivered even during grabs from XI 2.1 (inference from the XI2 protocol; verify on ghost) | Keycodes only; Sift tracks modifiers itself (XKB state events or its own bookkeeping). Also catches Sift's own XTest injections, which carry the XTEST slave device id and can be filtered |
| `XGrabKey` passive grab | Yes | Any focus in this X server | Must grab every Lock and NumLock modifier combination (4 to 8 grabs). Each activation sends `FocusOut(NotifyGrab)` to the game, which Wine treats as a keyboard grab (releases the clip, refuses warps) for the duration of the press. Conflicts with window manager bindings fail with `BadAccess` |
| XRecord | No | Any focus | What libuiohook and uiohook-napi use. Needs a second connection; less maintained; no advantage over XI2 raw |
| Global shortcuts portal or evdev | Depends | N/A for X11 | R3 territory |

**XWayland behavior.** Xwayland only receives Wayland keyboard events while one of its surfaces has keyboard focus, so all three X mechanisms see keys only while some X client is focused. With an XWayland game this matches "game-scoped hotkeys" for free, but Sift cannot detect hotkeys while a native Wayland window is focused. KWin's "legacy X11 app support" setting can widen that ([background](https://github.com/joeleaver/rinch/issues/1521); KWin setting exists since Plasma 6.1, **unknown** exact semantics).

Recommendation: default to XI2 raw, matched against bindings with physical modifier state, filtered to the moments when `WindowTracker` says the game is focused. Offer `XGrabKey` as an opt-in "exclusive" flag per binding for keys that must not reach the game. Map key names through `xkeysym` 0.2.1 and the core `GetKeyboardMapping`, or x11rb's XKB extension, so Sift needs neither `libxkbcommon` nor unsafe code.

### 2.6 Key injection (copy shortcut)

- **XTest.** `FakeInput` with `KEY_PRESS`/`KEY_RELEASE` goes to the X focus window (the game) and is indistinguishable at the core-protocol level. Wine reads core key events, so it works. The x11rb calls compile (probe above).
- **Keysym to keycode.** Resolve at injection time from `GetKeyboardMapping`, and refresh on `MappingNotify`. Do not hard-code evdev+8. Scalpel's `key-injection.ts:92-94` comment notes the uiohook-to-keysym off-by-table bug for wtype, a related trap.
- **Held modifiers.** A hotkey such as Ctrl+D means Ctrl is physically down when Sift injects Ctrl+C or Ctrl+Alt+C (PoE's advanced copy). Strategy: compute the modifier diff from the XI2-tracked physical state, press only the missing modifiers, tap the key, release only what Sift pressed. Space events 10 to 25 ms apart; Scalpel uses 25 ms for ydotool because games coalesce events (`key-injection.ts:16-19`).
- **Under XWayland.** XTest is handled inside Xwayland and delivered to X clients. KWin 6.1 to 6.3 launch Xwayland with `-enable-ei-portal` when it supports it (`kwin v6.3.6 src/xwayland/xwaylandlauncher.cpp:166-168`). KWin 6.8.4 no longer passes the flag (0 matches at `v6.8.4`). With the portal enabled, Xwayland sends XTest through libei and the RemoteDesktop portal, which can show a permission prompt per client ([KWin MR 5619](https://invent.kde.org/plasma/kwin/-/merge_requests/5619)). Indirect evidence that XTest works on KWin 6.8.3 XWayland: in #658 a reporter says hotkeys work and the price check shows the item, which needs Scalpel's uiohook `keyTap` (XTest) copy to succeed (inference). **Unknown:** whether Debian 13's KWin 6.3.6 prompts. This is one of the first ghost checks.
- **Policy.** One injected copy per user hotkey press is what APT and Scalpel do. R7 or R1 should confirm GGG's current third-party tool policy.

### 2.7 Clipboard selections

**Verified Wine behavior** (`winex11.drv/clipboard.c`):

- **Ownership signal.** On every Win32 clipboard change Wine destroys its previous selection window, creates a new one and calls `XSetSelectionOwner(CLIPBOARD, CurrentTime)` (`clipboard.c:1914-1926`). Every copy, even of identical text, produces a new owner window and an XFixes `SetSelectionOwner` event.
- **PRIMARY.** Wine only takes PRIMARY when `UsePrimarySelection` is set; the default is `FALSE` (`x11drv_main.c:71`, `:464-465`). Sift's copy flow reads `CLIPBOARD` only.
- **Formats and size.** Wine exports `CF_UNICODETEXT` as `UTF8_STRING` (`clipboard.c:160`) and supports INCR on import (`clipboard.c:1817-1848`). Item text is a few KB, below typical INCR thresholds, but a large paste must still work.

**Rust options** (versions verified on crates.io 2026-12-21):

| Crate | Version | Fit |
|---|---|---|
| `arboard` | 3.7.0 | Read and write, INCR on read. 4 s long timeout and 10 ms INCR extension (`arboard-3.7.0/src/platform/linux/x11.rs:101-102`, `:371-399`). Serves owned selections from a background thread. No change notification. Uses x11rb 0.13 |
| `x11-clipboard` | 0.9.3 (2024-10) | `load_wait` waits for a change with XFixes (`lib.rs:313-337`) but polls with `park_timeout`. Exposes no owner identity or timestamps |
| Custom on x11rb | n/a | Full control: owner identity, server timestamps, cancellation, async |

**Recommended copy flow** (inference, to validate in PoC 4):

1. Before injecting, note the current owner and timestamp (`GetSelectionOwner`; XFixes events carry `selection_timestamp`).
2. Inject the copy shortcut.
3. Wait for an XFixes `SetSelectionOwner` event whose timestamp is after the injection and whose owner window belongs to the game PID (via XRes or `_NET_WM_PID` of the owner's client, if available). Use a 400 to 800 ms budget, tunable, with cancellation.
4. `ConvertSelection(CLIPBOARD, UTF8_STRING, prop, own_window, timestamp)` and handle `SelectionNotify`, including `property = None` (refused) and INCR (`PropertyNotify` loop with a per-chunk timeout).
5. Optionally restore the previous clipboard by taking ownership with arboard. This is a product decision: restoring fights clipboard managers.

Under XWayland the game, Wine and Sift's X connection are all clients of the same Xwayland, so this path does not depend on the compositor's Wayland-X11 clipboard bridge or on Wayland focus rules. That is a real advantage over reading from the Wayland side, and an argument for the X11 sidecar even when Sift draws with layer-shell. Scalpel's Linux clipboard is a three-way fallback chain (`common/clipboard.ts:28-34`); Sift can avoid that by choosing the backend from where the game lives.

### 2.8 XWayland specifics

| Capability | Works under XWayland? | Evidence |
|---|---|---|
| Track an XWayland game (`_NET_ACTIVE_WINDOW`, geometry) | Yes when the compositor's XWM maintains EWMH (KWin, wlroots-based XWMs). The `QueryTree` fallback otherwise | EOW `x11.c:251-254` comment; Scalpel #632 says Hyprland tracking works |
| Stack an X11 override-redirect window over a fullscreen XWayland game | KWin yes (OverlayLayer), sway yes (unmanaged above fullscreen); Hyprland likely; niri with xwayland-satellite no | `kwin window.cpp:542-544`; `sway root.c:48-53`; niri discussion |
| Global key observation | Only while an X client has keyboard focus | 2.5 |
| XTest injection into the game | Yes; may need portal consent on KWin 6.1 to 6.3 | 2.6 |
| Clipboard between game and Sift | Yes, same X server | 2.7 |
| Screen capture of the game | Inference: `GetImage` or Composite `NameWindowPixmap` on the game window can work because rootless Xwayland gives each toplevel its own pixmap. Root-window capture does not show Wayland clients. **Unknown** with DXVK/Vulkan presentation; test on ghost | none verified |
| Geometry units | Xwayland root coordinates follow the compositor's Xwayland scaling policy (KWin "apply scaling themselves", Hyprland `force_zero_scaling`, and so on). EOW maps X bounds to Wayland outputs by matching sizes at scale 1 or the output scale (`src/wayland/tracker.ts:35-46`) | EOW |

**When to use the X11 path versus the native Wayland path for an XWayland game:**

- *Game on XWayland, compositor is KWin, sway or Hyprland:* both surfaces are viable. Default to the **X11 surface** (override-redirect) together with the X11 game-side backend. Everything (stacking, input regions, focus broker, clipboard, hotkeys, injection) then stays in one X server with one coordinate space, as in Scalpel's default "X11/XWayland" mode (FORK.md). Offer layer-shell as a setting once R3's backend exists.
- *Game on XWayland, compositor is niri (xwayland-satellite):* use the **layer-shell surface** with the X11 game-side backend in tracking-only mode, as EOW's `FocusArbiter` path does (`src/index.ts:580-600`, `src/wayland/tracker.ts:48-53`).
- *Game on winewayland:* the native Wayland path only (R3). No X11 involvement.
- **Cross-track risk:** a layer-shell overlay over a fullscreen Wine game on a single monitor may hit the same clip grab, because Xwayland turns `confine_to` grabs into pointer confinement on the game surface. Inference; R3 must test it. If it happens, the Wayland surface backend needs the X11 `FocusBroker` too, which is another reason to keep it in the game-side backend.

### 2.9 Wine and Proton specifics

- **Fullscreen modes.** PoE offers windowed, windowed fullscreen and fullscreen. Under Wine all three are X11 windows. The two fullscreen modes get `_NET_WM_STATE_FULLSCREEN` (inference, verify with `xprop`). There is no true exclusive mode at the X level in current Wine with display-mode virtualization (inference). Sift's overlay must handle both fullscreen modes identically and must not rely on mode-switch events.
- **DXVK and VKD3D-Proton.** Sift draws in its own window and never injects into the game's swapchain, so neither translation layer is involved in drawing (verified by design). Indirect effects (inference): on Xorg with a compositor, an overlapping ARGB window ends fullscreen unredirection or direct scan-out, which can add a frame of latency and some GPU cost while the overlay is mapped. That is why the overlay should unmap when idle (2.2). Under XWayland the compositor may lose direct scan-out of the game buffer while an overlay surface overlaps it, with the same tradeoff. R8 should measure both.
- **Gamescope.**
  - *Nested on a desktop:* the game runs on gamescope's own Xwayland (a different `DISPLAY`). A host-side Sift cannot see the game window, only the gamescope window, and gamescope scales the content. Not supported in v1.
  - *Inside gamescope* (Steam Deck Game Mode, or `gamescope -- sh -c 'sift & %command%'`): gamescope composites X windows carrying `GAMESCOPE_EXTERNAL_OVERLAY` (CARDINAL 1) at `g_zposExternalOverlay`, above the game (`gamescope src/steamcompmgr.cpp:1561-1562`, `:2908-2911`, `:6498`). Input focus selection only considers `STEAM_OVERLAY` windows with `STEAM_INPUT_FOCUS` (`:5146-5163`), and that is Steam's own overlay. So an external overlay is display-only. Sift on gamescope can at most be a read-only HUD; price checking needs input.
  - Recommendation: a later, separate "gamescope HUD" adapter, out of the v1 X11 scope.
- **Launchers.**
  - Steam with Valve Proton: class `steam_app_<id>`.
  - Steam with GE-Proton or Proton-CachyOS: presumably the same Valve patch (**unknown**, verify).
  - Heroic, Lutris or Faugus through umu: `steam_app_<id or 0>` if the Proton build carries the patch.
  - Lutris or Bottles with plain Wine, wine-ge or caffe runners: lowercased exe name, unless the runner carries Proton patches.
  - Bottles under Flatpak: PID namespace issues (2.2).
  - All of them keep the title, so the title remains the first-pass filter, with class and PID as confirmation.
- **winewayland.drv.**
  - Upstream Wine's default driver list is `mac,x11,wayland` (`programs/explorer/desktop.c:43`), so X11 wins whenever `DISPLAY` is set. The `HKCU\Software\Wine\Drivers\Graphics` registry value overrides it (`desktop.c:1008-1016`).
  - Valve's Proton does not ship `winewayland.drv`. `PROTON_ENABLE_WAYLAND=1` works in GE-Proton and Proton-CachyOS, where it is experimental ([proton-cachyos](https://github.com/CachyOS/proton-cachyos), [#369](https://github.com/CachyOS/proton-cachyos/issues/369), [gogo #292](https://github.com/noosxe/gogo/issues/292)). That information comes from community sources; I found no Valve statement.
  - When enabled, the game is an `xdg_toplevel` with app id `pathofexile*.exe`. This matches Scalpel's `pathofexile-exe` fixture once normalized. The X11 path cannot see it.
  - Sift must detect "no X11 game window, but a Wayland toplevel matches" and switch to R3's tracker. Report the game's display mode explicitly, as Scalpel does with `reportLinuxGameDisplayMode` (`game-display-mode.ts:49-58`).

### 2.10 Rust ecosystem

Versions verified against the crates.io API on 2026-12-21.

| Crate | Latest | Relevant facts |
|---|---|---|
| `x11rb` | 0.14.0 (2026-07-16) | Extensions are feature flags: `shape`, `xfixes`, `xinput`, `xtest`, `randr`, `composite`, `record`, `xkb`, `res`, `present`. `RustConnection` is pure Rust; `XCBConnection` needs `allow-unsafe-code` and `dl-libxcb` or a link to libxcb |
| `x11rb` | 0.13.2 | Used by winit 0.30.13, arboard 3.7.0, `clipboard_x11` 0.4.3 (iced's `window_clipboard` 0.5.1) and x11-clipboard 0.9.3 (`cargo tree -i x11rb@0.13.2` in the probe). Depending on 0.14 gives two copies |
| `winit` | 0.30.13 stable; 0.31.0-beta.5 | iced_winit 0.14.1 requires `winit ^0.30` from crates.io. `winit-x11` 0.31.0-beta.5 requires `x11rb ^0.14.0` |
| `iced` | 0.14.0; `iced_winit` 0.14.1 | Linux `PlatformSpecific { application_id, override_redirect }` (`iced_core-0.14.0/src/window/settings/linux.rs:10-16`), applied through winit's `with_override_redirect` and `with_name` (`iced_winit-0.14.1/src/conversion.rs:143-152`). `transparent`, `decorations`, `level`, `visible` are mapped (`conversion.rs:43-56`). No `_NET_WM_WINDOW_TYPE`, no `WM_TRANSIENT_FOR`, no input-shape region API |
| `iced::window::raw_id` | | Returns the windowing system's id (`iced_runtime-0.14.0/src/window.rs:449-453`); on X11 the winit `WindowId` is the X window id (`iced_winit lib.rs:1628-1631`). `window::run(id, f)` gives `&dyn Window` with `HasWindowHandle` and `HasDisplayHandle` (`window.rs:195-198`, `:463-479`) for `RawWindowHandle::Xlib`/`Xcb` |
| winit X11 extension trait | | `with_x11_visual`, `with_x11_screen`, `with_name`, `with_override_redirect`, `with_x11_window_type`, `with_base_size`, `with_embed_parent_window` (`winit-0.30.13/src/platform/x11.rs:147-195`); iced only forwards two of them |
| `arboard` | 3.7.0 | See 2.7 |
| `x11-clipboard` | 0.9.3 | See 2.7 |
| `xkeysym` | 0.2.1 | Pure-Rust keysym constants |
| `xkbcommon` | 0.9.0 | Needs libxkbcommon. Its X11 feature needs a raw xcb connection, which forces `XCBConnection` and unsafe code. Avoid unless Sift needs full XKB compose and layouts |

**Getting from an iced window to X11 properties** (inference, verified API shapes):

1. Create the overlay with `visible: false`, `transparent: true`, `decorations: false`, `platform_specific.override_redirect = true` (default mode) and `application_id = "sift"`.
2. `window::raw_id(id)` gives the X window id. On Sift's own x11rb connection, set before mapping: `_NET_WM_WINDOW_TYPE`, `_NET_WM_STATE` (skip taskbar and pager), `WM_HINTS` (input false, managed mode), `WM_TRANSIENT_FOR` (managed mode), `_NET_WM_BYPASS_COMPOSITOR = 2`, an empty `ShapeInput`, and `GAMESCOPE_EXTERNAL_OVERLAY` only if a gamescope HUD is ever built.
3. Map by making the window visible through iced. Override-redirect must be set before the first map, which iced's attribute already does.
4. Because winit and Sift use separate connections, order matters. Sift's requests must reach the server before winit's map. Sift flushes and does a round trip (`GetInputFocus`) before telling iced to show the window.

## 3. Recommendations

### 3.1 Architecture

```text
sift-platform (traits, pure types)        WindowTracker, OverlaySurface, InputRegion,
                                          FocusBroker (new), Clipboard, HotkeySource,
                                          InputInjector, Capabilities
sift-platform-x11 (cfg linux, x11rb)
  conn      dedicated thread, RustConnection, poll(x fd, wake fd), request/reply API, atom_manager!
  probe     EWMH support (_NET_SUPPORTED), WM name (_NET_SUPPORTING_WM_CHECK), compositor (_NET_WM_CM_Sn),
            Xwayland detection (XWAYLAND randr output names / vendor), extension versions
  identity  pure: WindowFacts -> GameMatch (title, WM_CLASS, pid cmdline/environ, launcher rules)
  tracker   WindowTracker: _NET_ACTIVE_WINDOW + PropertyNotify, QueryTree fallback, frame + client
            ConfigureNotify, _NET_WM_STATE, RandR monitors, DestroyNotify
  surface   OverlaySurface: applies properties to the iced window id, restack watchdog, unmap when idle,
            bounding-shape fallback without a compositor
  region    InputRegion: ShapeInput rectangles, diffed
  focus     FocusBroker: KeyboardGrab | ActiveWindowHandoff | SetFocus, with restore-on-every-exit
  hotkeys   HotkeySource: XI2 raw (default), XGrabKey (exclusive opt-in), modifier tracking
  inject    InputInjector: XTest, keysym->keycode, modifier diff, pacing, own-event filtering
  clipboard Clipboard: XFixes watch, ConvertSelection, INCR, timeouts; arboard for writes
```

- **Trait shape.** Events flow out as an enum on one channel (`X11Event::GameAttached { id, facts, rect, monitor }`, `Focus`, `Blur`, `Geometry`, `Fullscreen`, `Detached`, `ClipboardOwnerChanged { owner, timestamp }`, `RawKey { keycode, pressed, device, time }`). Commands go in on another. No X types leak past `sift-platform-x11`; ids are opaque newtypes. Shared views never see platform types, as the plan requires.
- **Game-side versus surface split.** `GameBackend::X11` provides tracker, hotkeys, injector, clipboard and focus broker. `SurfaceBackend::X11` or `SurfaceBackend::LayerShell` provides surface and region. A `Session` combines one of each from probe results and settings, and records the decision in diagnostics.
- **Testing.** `identity`, the focus-broker state machine, the copy-flow state machine and region diffing are pure and unit-testable on macOS. Fixtures are recorded `xprop`/`xwininfo` dumps and `/proc` snapshots from ghost. The `conn` layer gets an integration suite under Xvfb in CI (R10) and in rootless Podman on ghost with lavapipe: Xvfb plus a window manager such as Openbox, plus a tiny test client that sets `WM_CLASS`/title and grabs the pointer like Wine does. The real Wine variant runs the Win32 test program under Wine 10 and 11+.
- **Unsafe and Clippy.** `RustConnection` and the pure-Rust x11rb features need no `unsafe`, which fits Sift's strict lint set. `XCBConnection` is only needed if `xkbcommon-x11` is adopted; avoid it.

### 3.2 Decisions with alternatives

| Decision | Chosen | Alternatives | Tradeoff |
|---|---|---|---|
| X11 binding | x11rb 0.13.2 `RustConnection` | x11rb 0.14 (duplicate crate until iced moves to winit 0.31); `x11-dl`/Xlib (unsafe, C); `xcb` crate (unsafe bindings) | 0.13 → 0.14 later is mechanical; the generated APIs barely change |
| Surface mode | Override-redirect ARGB plus ShapeInput | Managed with transient or OSD type; layer-shell under XWayland | Override-redirect gives exact placement and top stacking on KWin and sway but needs a focus broker and a restack watchdog on Xorg |
| Click-through | Own ShapeInput rectangles | iced passthrough (whole window only); a separate window per panel (more windows, harder stacking and atlas sharing) | One window keeps a single wgpu surface (R2, R8) |
| Pointer-grab release | FocusBroker A (keyboard grab) or B (property handoff), chosen by PoC | C (SetInputFocus); D (managed activation) | See 2.4 |
| Hotkeys | XI2 raw plus optional XGrabKey | XRecord; evdev (permissions, not X-scoped); portal (Wayland only) | XI2 needs Sift's own modifier tracking |
| Injection | XTest | uinput/ydotool (root or daemon, works anywhere); libei through the portal directly (Wayland future) | XTest may prompt via the EI portal on KWin 6.1 to 6.3 |
| Clipboard read | Custom x11rb | arboard (no change events), x11-clipboard (polling, no owner identity) | Roughly 400 lines of owned code, but the copy flow is Sift's core loop |
| Keymaps | `xkeysym` + core mapping | `xkbcommon` (C dependency, unsafe interop) | Enough for single-key injection and hotkey names |

### 3.3 Port or rewrite

- **Port from EOW (MIT) with attribution:** the worker loop and stop and retarget design (`x11.c:39-66`, `:544-570`, `:575-626`), the batched viewable-window search (`:154-249`), translate-coordinates bounds (`:108-126`) and event-mask hygiene (`:374-383`, `:477-485`). This is worth it; these are subtle and already debugged.
- **Re-derive from behavior, never copy (Scalpel, AGPL):** identity rules, handoff restore semantics, transient linking. The test descriptions in `active-window.test.ts:56-114` are a good behavior checklist to rewrite as Sift's own tests.

## 4. Risks and unknowns

| Risk | Likelihood | Impact | How to retire |
|---|---|---|---|
| The Wine clip grab blocks overlay clicks on single-monitor fullscreen or with "Confine mouse" | High (verified mechanism, field reports) | High (overlay unusable) | PoC 2 on Wine 10, Wine 11+ and Proton 10/11 |
| Keyboard-grab strategy has side effects in the game (stuck keys, missed releases, alt-tab blocked on Xorg) | Medium | Medium | PoC 2 with held movement keys; Escape and blur watchdog |
| The property handoff is overwritten by the window manager or races with user alt-tab | Medium | Medium | Keep it as a fallback; restore on every exit path; log `xprop -root _NET_ACTIVE_WINDOW` in diagnostics |
| XTest triggers a RemoteDesktop portal prompt on KWin 6.1 to 6.3 (Debian 13) | Medium | Medium (one-time consent, or broken without a portal) | PoC 3 on ghost KDE; fall back to uinput |
| KWin 6.3 (ghost) behaves differently from 6.8 (where users are) | High | Medium | Rootless Podman images with current KWin, Xwayland and Wine as in PR #695; ask the user to test on their main machine at Gate 1 |
| Headless containers with lavapipe and synthetic input miss real-seat behavior (GPU alpha, Wayland pointer routing under a Wine grab, portal prompts) | High | Medium | Treat container results as necessary but not sufficient; every grab, transparency and injection verdict needs a manual physical-seat run with a diagnostics bundle |
| Hyprland and niri Xwayland override-redirect stacking or placement | Medium | Medium | Test matrix; layer-shell surface with the X11 game backend for niri |
| Overlay under no compositor on Xorg (i3 without picom) renders black | Medium | Low | Bounding-shape fallback; opaque theme flag |
| NVIDIA proprietary Vulkan lacks alpha compositing on X11 | Medium | Medium | R2 probe; X11 adapter exposes `transparent: false` |
| Flatpak Steam PID namespace breaks PID confirmation | Medium | Low | XRes `LOCAL_CLIENT_PID`; fall back to title plus class |
| Mixed-DPI Xwayland coordinate policies differ per compositor | High | Medium | Keep X root pixels end to end in the X11 surface path; R6/thread 6 handles conversion only when mixing with Wayland |
| PoE2 title or class changes after the 2026-12-11 full launch | Low | Medium | Fixture-driven identity; user alias setting as in Scalpel |
| winewayland adoption grows (GE-Proton defaults) | Medium over time | Medium | Game display-mode detection and a clean handoff to R3's tracker |
| Restacking battles with Xorg window managers cause flicker | Low | Low | Re-raise only on observed restack, rate-limited |

## 5. Proof-of-concept candidates

All PoCs live outside the Sift repo until a thread is authorized. Each lists scope, success criteria and platform.

1. **PoC 1: X11 tracker and override-redirect surface.**
   - Scope: an iced 0.14 window with `override_redirect` and transparency. A separate x11rb thread tracks a target by title and class, follows `ConfigureNotify` of client and frame, applies ShapeInput rectangles for one panel, and re-raises on restack.
   - Success: the overlay follows the game across moves and fullscreen toggles within one frame. Clicks outside the panel reach the game and clicks inside never leak. Works on KWin X11, KWin Wayland plus Xwayland, sway plus Xwayland, Openbox and i3 (with and without picom).
   - Platform: compiles on macOS (cfg-gated). Automated on ghost in Podman: Xvfb plus Openbox or i3, and headless sway with Xwayland; iced renders through lavapipe; a test client stands in for the game; XTest drives pointer clicks. Manual on the physical seat for KWin and real PoE.
2. **PoC 2: FocusBroker against a real Wine pointer grab.**
   - Scope: a tiny Win32 test program (fullscreen borderless window, optional `ClipCursor`) run under Wine 10.0 (Debian), Wine 11+ (container) and Proton 10/11 (Steam), then real PoE. Compare strategies A (GrabKeyboard), B (property handoff) and C (SetInputFocus).
   - Success: the overlay panel takes clicks and typing; the game regains clip and input on exit; no stuck keys when movement keys are held during entry or exit; the game is never minimized or paused; recovery after `kill -9` of Sift.
   - Platform: Linux only. Stage 1, automated in rootless Podman: Xvfb plus Openbox with Debian's Wine 10.0, and an image with Wine 11+ and current KWin (`kwin_wayland --virtual` with Xwayland). Pointer input comes from XTest, which the X server routes through active grabs like device input. Assert grab state with `xinput`/`xdotool`, Wine `+cursor` traces and `xprop -root _NET_ACTIVE_WINDOW`. Stage 2, manual on the physical seat: Proton 10/11 through Steam with real PoE, single monitor, both fullscreen modes and "Confine mouse to window".
3. **PoC 3: hotkeys and injection.**
   - Scope: XI2 raw hotkey detection with modifier tracking; an optional XGrabKey binding; XTest Ctrl+C and Ctrl+Alt+C with a modifier diff while the hotkey's Ctrl is held.
   - Success: PoE copies the hovered item on 100 of 100 presses; injected events are filtered from hotkey detection; no portal prompt, or a documented one-time prompt, on KDE 6.3.
   - Platform: Linux. Hotkey matching, modifier diff and own-event filtering run automated in Podman (Xvfb, with a Win32 Notepad-like test program under Wine acting as copy target). The portal-prompt question and real PoE copy need the physical KDE seat, because the headless containers run no portal.
4. **PoC 4: copy-flow clipboard.**
   - Scope: XFixes owner watch, owner-PID check, `UTF8_STRING` conversion, INCR with a 1 MB synthetic payload, timeouts, cancellation, plus a concurrent clipboard change from another client.
   - Success: correct text on the same-item-twice case (new owner window each time); a stale clipboard is never accepted; p99 latency from injection to text under 150 ms on ghost.
   - Platform: logic and fixtures on macOS. X11 behavior, including Wine as clipboard owner and INCR, runs fully automated in Podman. The latency target is measured on the physical seat.
5. **PoC 5: environment probe and fixtures.**
   - Scope: a CLI that dumps `_NET_SUPPORTED`, the WM name, compositor selection owner, Xwayland detection, RandR monitors and the PoE window's properties and `/proc` identity.
   - Success: fixtures recorded for PoE1 and PoE2 under Steam Proton, umu or Heroic, and Lutris plain Wine, in windowed, windowed-fullscreen and fullscreen modes. These feed thread 2's detector contracts.
   - Platform: Linux, physical seat. The tester runs it in their own session and writes JSON to a directory `t3code` can read, because `t3code` cannot reach that user's X display or `/proc` entries.
6. **PoC 6 (optional): gamescope external overlay HUD.**
   - Scope: set `GAMESCOPE_EXTERNAL_OVERLAY` on an iced window inside gamescope.
   - Success: renders above the game; document that it gets no input.
   - Platform: Linux with gamescope from trixie-backports (3.16.22).

## 6. Platform verification matrix

ghost is headless for agents. User `t3code` runs automated tests in rootless Podman with lavapipe (Mesa's CPU Vulkan driver). Live overlay and game tests run manually on the physical seat under another user.

| Item | macOS now | ghost: rootless Podman, lavapipe (automated, `t3code`) | ghost: physical seat (manual, other user) | Windows |
|---|---|---|---|---|
| `sift-platform-x11` compiles (cfg linux) | x11rb code type-checks on the macOS host (verified with `cargo check`, `dl-libxcb` variant). Cross `cargo check --target x86_64-unknown-linux-gnu` should work once that target is installed, since checking does not link (not run) | Build, Clippy and nextest | Release build only | n/a |
| Identity rules, focus-broker and copy-flow state machines, region diffing | Unit tests with fixtures | Same | n/a | Same (pure crates) |
| X protocol integration (tracker, ShapeInput, XFixes, XI2, XTest, RandR via `xrandr --setmonitor`) | Not representative; skip | Xvfb plus Openbox, i3 and xfwm4; headless sway/labwc (`WLR_BACKENDS=headless`) and `kwin_wayland --virtual` with Xwayland | Spot checks only | n/a |
| iced override-redirect transparent window | No (no X11 path on macOS; the iced desktop window exercises shared UI only) | Renders through lavapipe; checks mapping, placement, shapes and readback of pixel alpha with Composite. Alpha on Xvfb needs a compositor in the container (picom) | Visual quality, real GPU alpha (AMD, Intel, NVIDIA), compositor unredirect cost | n/a |
| Wine grab behavior | No | Wine 10.0 (Debian) and Wine 11+ (pinned image) with a Win32 `ClipCursor` and fullscreen test program, XTest-driven clicks | Proton 10/11 through Steam with real PoE1 and PoE2 | n/a |
| XTest through the EI portal (KDE 6.1 to 6.3) | No | Cannot be checked (no portal or D-Bus session in headless containers) | KDE Plasma 6.3.6 session | n/a |
| Compositors and window managers | No | sway 1.10.1, labwc 0.8.3, i3 4.24, Openbox 3.6.1, xfwm4 4.20, KWin 6.8 image; Hyprland and niri plus xwayland-satellite in headless mode if their headless backends work (**unknown**) | KDE Plasma 6.3.6 Wayland and X11, sway, i3 with and without picom, Hyprland 0.55 (trixie-backports), niri (built from source) | n/a |
| Gamescope | No | `gamescope --backend headless` external-overlay stacking check (**unknown** whether it runs under lavapipe) | gamescope 3.16.22 nested with real PoE | Steam Deck if available |
| Live gates (Gate 1, Gate 2) | No | No | User validation on PoE1 and PoE2 | R5 |

Constraints from this setup:

- **Separate sessions.** `t3code` cannot reach the seat user's X display, Wayland socket or `/proc` entries. Manual runs therefore rely on a Sift diagnostics bundle and the PoC 5 probe, which write JSON to a shared directory. The bundle holds the environment snapshot, the strategy chosen, X property dumps and timing.
- **Synthetic input versus real input.** Containers can drive X-level input with XTest, which goes through grabs the same way device input does. Wayland-level input into a headless compositor needs virtual-pointer protocols (wlroots `zwlr_virtual_pointer_v1`; KWin fake input, whose authorization in `--virtual` mode is **unknown**). Real Wayland pointer routing over an XWayland game with an active Wine grab, which is what PR #695 checked, is only conclusive with real input, so its final check is manual.
- **Renderer.** lavapipe proves the render path and pixel output, not GPU-specific alpha modes or performance. Every transparency and idle-cost verdict comes from the physical seat.

Recommended order:

1. Automated: Xvfb plus Openbox with Wine 10.0, then the Wine 11+ and KWin 6.8 image (reproduce #658 with the test program, then each `FocusBroker` strategy), then headless sway.
2. Manual on the physical seat: KDE Wayland plus Xwayland with Proton and real PoE, single monitor, both fullscreen modes, since that is where users report breakage. Then KDE X11, sway, i3 without a compositor, Hyprland, niri.

Record OS, compositor and version, Xwayland version, Wine or Proton version, game display mode, monitor count, GPU, scale and the `FocusBroker` strategy for every run, as the plan's overlay verification section requires. Mark untested combinations as pending.

## 7. Cross-track implications

- **R2 (Iced):** needs a per-frame list of interactive widget rectangles in window pixels (feeds `InputRegion`). Must expose "create hidden, then show" sequencing. Must report surface alpha capability. Must not use `enable_mouse_passthrough` on X11.
- **R3 (Wayland):** consume the X11 game-side backend for XWayland games (tracking, clipboard, hotkeys, injection). Test whether the Wine clip grab blocks layer-shell input on single-monitor fullscreen; if so, call the X11 `FocusBroker` from the layer-shell path. Own the winewayland game case (app id `pathofexile*.exe`).
- **R5 (Windows):** keep the `FocusBroker` trait generic; Windows has its own focus quirks (foreground lock). Keep `GameMatch` shared across platforms.
- **R6 (workspace):** a `sift-platform` traits crate plus a `sift-platform-x11` crate gated on Linux. One owner for the x11rb version so it stays on 0.13 until iced moves to winit 0.31.
- **R7 (item data):** the clipboard adapter delivers `(text, owner_identity, timestamp)`; the parser should reject stale or foreign text. Confirm the third-party tool policy for injected copy.
- **R8 (performance):** measure the composition and unredirection cost of a mapped transparent overlay, and the latency from hotkey to clipboard text. Prefer unmapping when idle.
- **R9 (design system):** provide an opaque fallback theme for X11 without a compositor or without alpha support. Hard-edged shaped windows suggest panel shapes that tolerate 1-bit edges.
- **R10 (testing and CI):** Xvfb plus window manager integration tests on Linux CI. Rootless Podman images on ghost with lavapipe that pin KWin, Xwayland and Wine for grab reproduction, plus a small Win32 test program, built with mingw in the image, that performs `ClipCursor` and fullscreen. A fixture format for recorded window facts. A diagnostics bundle format, because manual seat runs happen in another user's session.
- **Plan thread 4 acceptance:** add "works with Wine 11+ and Proton 10+ pointer clip on a single monitor and with 'Confine mouse to window'", and "no stuck keys when entering or leaving interactive mode".

## 8. Sources

Local source (read-only references and downloaded upstream files):

- Scalpel fork: `FORK.md`; `packages/platform/src/linux/common/x11-xwayland/{active-window.ts,active-window.test.ts,transient.ts,xcb.ts,dip.ts}`; `packages/platform/src/overlay-window-backend.ts`; `packages/platform/src/common/game-window-identity.ts` and its test; `packages/platform/src/linux/common/{key-injection.ts,clipboard.ts,game-display-mode.ts}`; commit `08026c2`.
- electron-overlay-window fork: `FORK.md`, `LICENSE` (MIT), `src/lib/x11.c`, `src/index.ts`, `src/wayland/tracker.ts`; commits `1884428`, `131dba9`.
- Wine (wine-mirror master, 12.0-rc3): `dlls/winex11.drv/{mouse.c,event.c,window.c,clipboard.c,x11drv_main.c}`, `dlls/win32u/input.c`, `dlls/winewayland.drv/{wayland_surface.c,waylanddrv_main.c}`, `programs/explorer/desktop.c`. Tags `wine-10.0` and `wine-11.0` for `event.c` and `window.c`. https://github.com/wine-mirror/wine
- Valve Wine branches `proton_10.0`, `proton_11.0`, `experimental_10.0`, `bleeding-edge`: `dlls/winex11.drv/{window.c,event.c,x11drv_main.c}`, `dlls/win32u/input.c`. https://github.com/ValveSoftware/wine
- KWin master and tags `v6.1.0`, `v6.3.6`, `v6.8.4`: `src/window.cpp`, `src/effect/globals.h`, `src/xwayland/xwaylandlauncher.cpp`. https://github.com/KDE/kwin
- sway master: `sway/tree/root.c`. https://github.com/swaywm/sway
- gamescope master: `src/steamcompmgr.cpp`. https://github.com/ValveSoftware/gamescope
- umu-launcher: `umu/umu_run.py`. https://github.com/Open-Wine-Components/umu-launcher
- Rust crates (cargo registry sources): `iced_core-0.14.0`, `iced_runtime-0.14.0`, `iced_winit-0.14.1`, `iced_wgpu-0.14.0`, `winit-0.30.13`, `arboard-3.7.0`, `x11-clipboard-0.9.3`. Throwaway probes in `/private/tmp/sift-research-r4/{probe,x11probe}` (`cargo fetch`, `cargo tree`, `cargo check` with toolchain 1.100.0).

GitHub (read-only via `gh`):

- Scalpel issue #658: https://github.com/scalpelpoe/scalpel/issues/658
- Scalpel PR #695: https://github.com/scalpelpoe/scalpel/pull/695
- Scalpel issues #489, #632, #639, #648, #709, #310: https://github.com/scalpelpoe/scalpel/issues

Web:

- crates.io API for x11rb, x11rb-protocol, arboard, x11-clipboard, winit, winit-x11, iced, iced_winit, raw-window-handle, xkbcommon, xkeysym: https://crates.io/
- SteamDB, PoE2 app 2694490: https://steamdb.info/app/2694490
- Steam store, Path of Exile 2: https://store.steampowered.com/app/2694490/Path_of_Exile_2/
- KWin MR 5619 "xwayland: Enable xtest libei integration" (merged 2024-05-15): https://invent.kde.org/plasma/kwin/-/merge_requests/5619
- Debian sources API (trixie versions of kwin, xwayland, xorg-server, sway, labwc, i3-wm, openbox, xfwm4, wine, hyprland, gamescope): https://sources.debian.org/
- proton-cachyos (winewayland status): https://github.com/CachyOS/proton-cachyos and https://github.com/CachyOS/proton-cachyos/issues/369
- gogo #292 (GE-Proton ships winewayland.drv): https://github.com/noosxe/gogo/issues/292
- Wine 11.0 release notes (Wayland driver experimental): https://gitlab.winehq.org/wine/wine/-/releases/wine-11.0
- Valve Wine fullscreen grab hack commit: https://github.com/ValveSoftware/wine/commit/2ae5df5246290f68ccd66b4ccaa0a4067fdd178b
- mangoapp man page (gamescope external overlay usage): https://man.archlinux.org/man/mangoapp.1.en
- niri discussion on xwayland-satellite override-redirect windows: https://github.com/niri-wm/niri/discussions/3986
- Global hotkeys under XWayland (secondary source): https://github.com/joeleaver/rinch/issues/1521
- libei background: https://lists.freedesktop.org/archives/wayland-devel/2020-July/041556.html
