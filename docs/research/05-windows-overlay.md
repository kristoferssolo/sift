# R5: Native Windows overlay integration

Research track R5 for Sift. Date: 2026-12-21. Author: research subagent (Claude Opus 5.5).
Scope: how Sift tracks the Path of Exile window on Windows, presents a transparent, click-through,
non-activating overlay above it, handles hotkeys, key injection and the clipboard, and what
operational work Windows needs. Nothing here was run on Windows. Every Windows-only claim is
marked as verified from source or docs, or as inference that needs a PoC.

Conventions: `eow` is electron-overlay-window (MIT, fork at the reference path). `Scalpel` is the
AGPL-3.0 Scalpel fork; only behavior and lessons are described, no code is reused. Line references
are to those checkouts unless a crate or URL is named.

## 1. Summary

1. **Render with wgpu DX12 through DirectComposition, not the iced 0.14 defaults.** Stock iced 0.14
   on Windows picks Vulkan when a Vulkan driver exists, and both Vulkan (on AMD since driver 23.10)
   and DX12-from-HWND report only `Opaque`. wgpu 27 (used by iced 0.14) already ships
   `Dx12SwapchainKind::DxgiFromVisual`, which reports `PreMultiplied`. iced 0.14 hardcodes a default
   `InstanceDescriptor`, so turning it on takes a small patch to `iced_wgpu` (and to `iced_winit`
   for `WS_EX_NOREDIRECTIONBITMAP`). Carry it as a `[patch]` and upstream it.
2. **Keep a custom Win32 shell as the planned fallback.** If subclassing winit's HWND (item 4)
   proves fragile, host iced as a library in a Sift-owned Win32 window, the way `iced_layershell`
   already does on Wayland. Decide after PoC W2/W3, not before.
3. **Track the game with `SetWinEventHook` on a dedicated thread**, porting eow's proven logic
   (with MIT attribution): global `EVENT_SYSTEM_FOREGROUND` and `MINIMIZEEND`, per-game-thread
   `LOCATIONCHANGE`, `DESTROY`, `NAMECHANGE`, an MSAA false-positive filter and a slow fallback
   timer. Add `MINIMIZESTART`, which eow lacks, and fullscreen detection, which eow never
   reports on Windows.
4. **Overlay windows are `WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`, enforced in a
   subclass proc** (`WM_STYLECHANGING`, `WM_MOUSEACTIVATE`, `WM_GETDPISCALEDSIZE`), because winit
   rewrites `GWL_EXSTYLE` on every flag change. Keyboard focus moves to Sift only on explicit
   interaction (text field, hotkey-opened modal) and goes back with `SetForegroundWindow(game)`.
5. **Identify the game by class, executable and title together**: class `POEWindowClass`; exe in
   {`PathOfExile`, `PathOfExile_x64`, `PathOfExileSteam`, `PathOfExile_x64Steam`, `PathOfExileEGS`,
   `PathOfExile_x64EGS`, `PathOfExile_KG`, `PathOfExile_x64_KG`}; variant from the title, then the
   install directory. Steam uses the same exe for PoE1 and PoE2. The class and exe lists come from
   community tools and must be confirmed on hardware.
6. **Click-through: prototype window regions (`SetWindowRgn`) against `WS_EX_TRANSPARENT |
   WS_EX_LAYERED` toggling.** `WM_NCHITTEST`/`HTTRANSPARENT` is rejected because it only passes
   clicks within the same thread. Whichever wins, the shared contract is "a list of interactive
   rectangles", the same one Wayland input regions and X11 shapes need.
7. **Hotkeys: `RegisterHotKey`, registered only while the game or Sift has focus.** It consumes the
   key, grants foreground rights and costs nothing per keystroke. A `WH_KEYBOARD_LL` hook on its
   own thread is optional and limited to observing Esc and modifiers while an overlay is visible.
8. **Copy flow: `SendInput` with scancodes and Scalpel's timing lessons, then wait for
   `GetClipboardSequenceNumber` to change** (fed by `AddClipboardFormatListener`). Do not clear
   the user's clipboard. Open it with bounded retries. Mark our own writes as excluded from
   clipboard history. One injected copy per keypress by default.
9. **Hide with `DWMWA_CLOAK`, not by drawing a transparent frame.** Cloak the overlay whenever
   nothing is shown, so the game can stay in independent flip, and disable DWM transitions.
   Detect exclusive fullscreen and tell the user to use Windowed Fullscreen.
10. **Ops: an embedded PerMonitorV2 manifest, a named-mutex single instance with pipe forwarding,
    an HKCU Run key, `tray-icon`, and signing planned early.** Azure Artifact Signing serves
    individuals only in the US and Canada, and no certificate type gives instant SmartScreen
    reputation. Hooks plus `SendInput` also invite Defender false positives.

## 2. Findings

### 2.1 Reference implementations

#### electron-overlay-window `src/lib/windows.c` (465 lines, MIT)

The whole Windows tracker is one C file running a dedicated hook thread with a message loop.

- **Hook thread.** `hook_thread` (windows.c:322-349) installs global out-of-context WinEvent hooks
  for `EVENT_SYSTEM_FOREGROUND` and `EVENT_SYSTEM_MINIMIZEEND` (325-330). It also starts an 83 ms
  timer (`OW_FOREGROUND_TIMER_MS`, windows.c:9 and 333), commented as a fix for
  `ForegroundLockTimeout` and apps that steal the foreground. The comment notes that `WH_SHELL`
  and `WH_CBT` would need DLL injection, so polling is used instead (331-332).
- **Foreground false positives.** When windows switch quickly, Windows can send
  `EVENT_SYSTEM_FOREGROUND` for a window that never actually gets focus. eow accepts the event only
  if `GetForegroundWindow() == hwnd` or MSAA `get_accState` reports `STATE_SYSTEM_FOCUSED`
  (285-306, helper at 108-130). This is the most valuable non-obvious lesson in the file.
- **Target matching.** `check_and_handle_window` (145-235) skips hung "ghost" windows with
  `IsHungAppWindow` (147), matches the exact UTF-8 title against a list (176-190), then installs
  per-thread `EVENT_OBJECT_LOCATIONCHANGE` and `EVENT_OBJECT_DESTROY` hooks on the game's thread
  (205-212), so moves are not observed system-wide. Location and destroy events are filtered to
  `OBJID_WINDOW`/`CHILDID_SELF` (266-278).
- **Title changes.** A `NAMECHANGE` hook follows whatever window is in the foreground (237-251,
  279-283), so a window that is renamed into "Path of Exile" while focused still attaches.
- **Geometry.** `get_content_bounds` uses `GetClientRect` plus `ClientToScreen` (87-106), so it
  reports the client area, not the frame. Electron then converts to DIPs and calls `setBounds`
  twice, because the first call can land on a monitor with a different DPI (index.ts:345-365).
- **UIPI probe.** `has_uipi_access` posts a registered message to the game and checks for
  `ERROR_ACCESS_DENIED` (49-53). The result goes out as `hasAccess` on attach (222). This is how
  an elevated game is detected without opening its token.
- **Fullscreen.** The Windows attach event always sends `is_fullscreen = -1` (218). eow never
  detects fullscreen on Windows.
- **Focus handoff.** `ow_activate_overlay` and `ow_focus_target` are plain `SetForegroundWindow`
  calls (432-438). There is no AttachThreadInput or fake Alt press. They work because the caller
  holds foreground rights at the time (see 2.6).
- **Overlay window options** (index.ts:113-124): frameless, transparent, `skipTaskbar`, not
  always-on-top by default on Windows. On attach, eow calls `setIgnoreMouseEvents(true)`,
  `showInactive()` and `setAlwaysOnTop(true, 'screen-saver')` (index.ts:265-270).
- **Screenshot.** `BitBlt` from the desktop DC over the client rect (440-465). It captures the
  composed desktop, so it would include our own overlay.

Worth porting (with MIT notice): the false-positive filter, the fallback timer, the ghost-window
filter, per-thread location hooks, foreground name-change tracking and the UIPI probe. All of it is
small enough to rewrite idiomatically in Rust as a sans-IO state machine (see 2.8 and 5).

#### Scalpel `packages/platform/src/ms-windows` and `src/main/windowing`

The Windows backend is thin. It wraps eow and adds DIP conversion (`ms-windows/dip.ts:1-8`),
cursor warping through `SetCursorPos` via koffi (`ms-windows/cursor.ts:5-39`), and an elevation
check that shells out to `net session` (`ms-windows/elevation.ts:3-12`). The lessons are in the
app layer:

- **Show/hide animation.** Windows plays a zoom animation on every real show and hide, so Scalpel
  overrides `hide`/`showInactive` to use opacity 0/1 instead (`src/main/overlay.ts:498-556`,
  `windowing/window.ts:52-95`). Sift should get the same effect natively with
  `DWMWA_TRANSITIONS_FORCEDISABLED` and `DWMWA_CLOAK` (2.4).
- **Z-order after restore.** `setAlwaysOnTop` sets the flag but does not raise a window that is
  already buried, so Scalpel calls `moveTop()` after dialogs close and when the game regains focus
  (`windowing/focus.ts:36-48`, `135-155`). Topmost has to be reasserted, not just set once.
- **Native dialogs.** While a file picker is open, Scalpel drops its topmost flag so the dialog is
  not hidden, and counts the dialog as "still in Scalpel" for blur logic (`focus.ts:14-50`).
- **Blur semantics.** It hides secondary overlays only when focus has truly left both the game and
  Scalpel (`focus.ts:110-133`), and restores them on game focus.
- **Click-through.** The overlay starts click-through (`overlay.ts:490-491`). A cursor-over-panel
  handler flips one window at a time to interactive with `setIgnoreMouseEvents(false)`
  (`overlay.ts:244-296`). On Windows, toggling the input shape alone is enough; X11 also needs
  activation (comment at `overlay.ts:274-281`).
- **Identity.** Exact titles "Path of Exile" / "Path of Exile 2" (`shared/contracts/game-variant.ts`),
  plus a scoring classifier with launcher and utility-title rejection
  (`platform/src/common/game-window-identity.ts:118-200`). It notes that `pathofexilesteam.exe` is
  shared by both games, so only the title or install directory decides the variant
  (`game-window-identity.ts:161-163`, `client-log/path-resolver.ts:13-20`).
- **Copy timing quirks** (`src/main/hotkeys.ts:1239-1311`): release a held Shift about 30 ms before
  tapping C or PoE2 ignores the copy (issue #338). Hold modifiers about 10 ms after the tap or PoE2
  drops the key-ups and leaves Alt "pinned" (Exiled-Exchange-2 #124). Reuse modifiers the user
  already holds instead of releasing and restoring them. Temporarily unregister hotkeys bound to
  C so they do not swallow the injected key (#601). Inject a key-up for the hotkey's letter at
  once, because PoE2 WASD keys would otherwise keep moving the character (`hotkeys.ts:97-104`).
- **Clipboard capture** (`src/main/evaluation.ts:216-305`): clear the clipboard, inject Ctrl+C,
  poll `readText` 3x50 ms, then fall back to re-focusing the game and polling 10x50 ms, then
  optionally probe with Ctrl+Alt+C. After three consecutive failures, if Scalpel is not elevated,
  it shows an "elevation hint".
- **Clipboard preservation** (`src/main/clipboard-preserve.ts:1-65`): reference-counted borrows
  with a 10 s watchdog, so overlapping flows cannot restore each other's scratch values. Only
  text and HTML survive the round trip.
- **Dual hotkey paths.** Scalpel registers Electron `globalShortcut` and also matches the same
  combo in the uiohook low-level hook, deduplicated within 100 ms (`hotkeys.ts:75-82`). The
  comments blame Electron accelerator limits (OEM keys) and an unexplained "Windows blocks hotkey
  delivery from a non-attached PoE". uiohook cannot tell injected keys from physical ones
  (`platform/src/common/input.ts:16-17`). These are Electron and uiohook artifacts. `RegisterHotKey`
  accepts any virtual key, and `KBDLLHOOKSTRUCT.flags & LLKHF_INJECTED` separates injected input.
- **Wheel-click** (`src/main/wheel-click-worker.ts:1-22`): a `WH_MOUSE_LL` hook on a dedicated
  thread turns wheel notches into clicks. It explains why the hook needs its own thread: Windows
  silently removes hooks that miss `LowLevelHooksTimeout`, and the hook is installed only while
  active. Good engineering; questionable policy (2.7).

### 2.2 Foreground tracking via SetWinEventHook

Verified API facts ([SetWinEventHook](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwineventhook)):
out-of-context hooks (`WINEVENT_OUTOFCONTEXT`) need no DLL injection and call back on the
installing thread, which must pump messages. `WINEVENT_SKIPOWNPROCESS` filters our own windows.
Per-thread hooks take the target's thread id.

Event set for Sift (extends eow):

| Event | Scope | Purpose |
| --- | --- | --- |
| `EVENT_SYSTEM_FOREGROUND` | global, skip own process | attach, focus, blur |
| `EVENT_SYSTEM_MINIMIZESTART` | global or game thread | hide at once (eow relies on the next foreground event) |
| `EVENT_SYSTEM_MINIMIZEEND` | global | re-check focus after restore (eow) |
| `EVENT_OBJECT_LOCATIONCHANGE` | game thread, `OBJID_WINDOW` | move and resize |
| `EVENT_SYSTEM_MOVESIZESTART/END` | game thread | optional: hide while dragging, resync at end |
| `EVENT_OBJECT_DESTROY` | game thread, `OBJID_WINDOW` | detach |
| `EVENT_OBJECT_NAMECHANGE` | foreground thread | late title changes (eow) |

Keep a fallback poll, but slower than eow's 83 ms: 250 ms is enough to recover from missed
foreground events and costs one `GetForegroundWindow` call. This is inference; measure in PoC W1.
Minimized windows report a 0x0 client area (Scalpel treats width or height of 0 or less as "no
bounds", `overlay-window-backend.ts:61-63`). Sift's tracker contract should say "bounds unknown"
explicitly, as PLAN.md row 2 already requires.

### 2.3 Game window identification

| Signal | Value | Source and confidence |
| --- | --- | --- |
| Window class | `POEWindowClass` | Used by Exile-UI (supports PoE1 and PoE2), WingmanReloaded, PoE-Overlay, MercuryTrade (GitHub code search). Community-verified, not official. |
| Titles | `Path of Exile`, `Path of Exile 2` | Scalpel `game-variant.ts`, eow title matching. Verified in practice by Scalpel users. |
| Standalone exe | `PathOfExile.exe`, `PathOfExile_x64.exe` | Poe-Lurker `PathOfExileProcessLurker.cs:23-30`, OptiScaler `GameConfigs.cpp:206-207` |
| Steam exe | `PathOfExileSteam.exe`, `PathOfExile_x64Steam.exe` | same, plus Scalpel path-resolver |
| Epic exe | `PathOfExileEGS.exe`, `PathOfExile_x64EGS.exe` | Poe-Lurker, PartyPilot `names.go` |
| Kakao (KR) exe | `PathOfExile_KG.exe`, `PathOfExile_x64_KG.exe` | Poe-Lurker, Gamehelper |
| PoE2 exe | same names as PoE1 (Gamehelper maps all of them to "Path of Exile 2") | community code |
| Variant | title first, then install directory containing `Path of Exile 2` | Scalpel `path-resolver.ts:13-20` |

Recommended algorithm, run on the tracker thread for each candidate foreground HWND:

1. `GetClassNameW == "POEWindowClass"` is the fast filter. It costs no process access.
2. `GetWindowThreadProcessId`, then `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` and
   `QueryFullProcessImageNameW`. That access right is generally granted even for elevated targets
   from medium integrity. Inference, confirm in W7. Match the exe basename case-insensitively
   against the list above.
3. Variant: the title decides (exact canonical title or a user alias). If the title is ambiguous,
   use the install path. If still ambiguous, report `GameVariant::Unknown`.
4. Score like Scalpel: class plus exe plus title is certain. Class plus title without process
   access (access denied) is likely, and also signals elevation. Title alone is rejected unless the
   user configured it. This rejects launcher and browser windows titled "Path of Exile".

Out of scope but worth noting: GeForce NOW streams PoE in `GeForceNOW.exe` (Exile-UI handles it).
Sift could support it later as an explicit "streamed client" mode.

### 2.4 Geometry, DPI and fullscreen

- **Process DPI awareness.** winit sets PerMonitorV2 programmatically at event-loop creation
  (winit 0.30.13 `platform_impl/windows/dpi.rs:24-31`). Microsoft recommends the manifest
  ([DPI awareness](https://learn.microsoft.com/en-us/windows/win32/hidpi/setting-the-default-dpi-awareness-for-a-process)),
  because any window or hook created before the event loop (tray, hotkey or tracker windows on
  other threads) would otherwise run under the wrong awareness. Embed the manifest.
- **Coordinates.** A PerMonitorV2 caller gets physical pixels from `GetClientRect` and
  `ClientToScreen` on other processes' windows. The tracker should report physical pixels plus the
  monitor (`MonitorFromWindow`) and its DPI (`GetDpiForMonitor`). The overlay HWND is positioned in
  physical pixels and iced gets `scale_factor = dpi / 96`. If PoE itself is DPI-unaware, the
  coordinates it sees are virtualized but ours are not. Expected, verify in W5.
- **Monitor moves.** When the overlay crosses into a monitor with a different DPI, Windows sends
  `WM_DPICHANGED` with a suggested rectangle, and winit applies it. That is why eow calls
  `setBounds` twice (index.ts:360-365). Sift should handle `WM_GETDPISCALEDSIZE` in the subclass
  (PerMonitorV2 only) and return the unchanged physical size, then re-apply the tracked game bounds.
  winit has open DPI-move bugs on Windows 11 24H2 (winit #4041, closed 2026-10). Test this
  explicitly.
- **Windowed mode.** For a non-maximized windowed game, use the client rect (what eow does), not
  `DWMWA_EXTENDED_FRAME_BOUNDS`, because the overlay must cover the render area, not the frame.
- **Exclusive vs borderless fullscreen.** Ordinary topmost windows are not composed over a true
  DXGI exclusive-fullscreen swapchain. On Windows 10 and 11, "fullscreen optimizations" often run
  "exclusive" games as flip-model borderless, and a visible topmost window then forces DWM
  composition, so the game leaves independent flip. Inference from DXGI flip-model documentation
  ([DXGI flip model](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/dxgi-flip-model)),
  to measure with PresentMon in W6. Detection: the game window rect equals its monitor rect, and
  `SHQueryUserNotificationState` returns `QUNS_RUNNING_D3D_FULL_SCREEN`
  ([docs](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shqueryusernotificationstate)).
  Report `DisplayMode::{Windowed, Borderless, ExclusiveFullscreen, Unknown}` in the tracker event,
  and tell the user to switch to Windowed Fullscreen when exclusive is detected.
- **Cloaking.** `DwmSetWindowAttribute(DWMWA_CLOAK)` hides a window from composition while it
  stays mapped. `DWMWA_TRANSITIONS_FORCEDISABLED` stops show/hide animations
  ([DWMWINDOWATTRIBUTE](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwmwindowattribute)).
  Together they replace Scalpel's opacity trick, and cloaking an idle overlay should give the game
  back independent flip (W6).

### 2.5 Click-through

| Technique | Cross-process click-through | Notes |
| --- | --- | --- |
| `WS_EX_TRANSPARENT \| WS_EX_LAYERED` | yes | What winit `set_cursor_hittest(false)` sets (winit `window_state.rs:300-302`) and iced's `window::enable_mouse_passthrough` calls (iced_winit 0.14.1 `lib.rs:1655-1663`). The whole window becomes transparent to input, so something else must watch the cursor to flip it back: a global hook (Electron's `forward` option) or `GetCursorPos` polling while visible. winit #2618 (open): a layered window that never gets `SetLayeredWindowAttributes` can stay invisible. Behavior with a DComp swapchain is unverified. |
| `SetWindowRgn(union of panel rects)` | yes | The OS hit-tests the region natively, with no polling and no layered flag. The region also clips painting, which is fine because everything outside panels is transparent anyway. Updated on every layout change. Unverified with DComp content; W3. |
| `WM_NCHITTEST` returning `HTTRANSPARENT` | **no** | Passes the hit only to windows of the same thread ([WM_NCHITTEST](https://learn.microsoft.com/en-us/windows/win32/inputdev/wm-nchittest)). Useful only for regions between Sift's own windows. |
| `UpdateLayeredWindow` per-pixel alpha | yes, per pixel | Fully transparent pixels fall through natively, but every frame needs a GPU-to-CPU readback (2.9). |

Recommendation: the shared platform contract is `set_input_region(&[PhysicalRect])` (empty means
fully click-through). On Windows, implement it with `SetWindowRgn` if W3 confirms it composes
correctly with DComp, otherwise with style toggling driven by a 60 Hz `GetCursorPos` check that
runs only while a panel is visible and the game or Sift is foreground. This matches winit's open
proposal for an input-area abstraction (winit #4368) and the Wayland and X11 tracks.

### 2.6 Focus handoff and z-order

Verified facts:

- `SetForegroundWindow` succeeds only under listed conditions, for example when the caller is the
  foreground process or received the last input event
  ([docs](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setforegroundwindow)).
- Pressing a hotkey registered with `RegisterHotKey` gives the receiving window the right to take
  the foreground (Raymond Chen, "Pressing a registered hotkey gives you the foreground activation
  love", 2009-02-26). A low-level hook gives no such right.
- winit has no attribute for `WS_EX_NOACTIVATE`, and every winit flag change rewrites
  `GWL_STYLE`/`GWL_EXSTYLE` wholesale (winit `window_state.rs:404-407`), so a one-time
  `SetWindowLongPtrW` gets clobbered. winit #2059 (open since 2022) asks for exactly these styles
  for overlays. winit's own hidden thread-message window uses
  `WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOOLWINDOW` (`event_loop.rs:932-940`).
- winit shows a window with `SW_SHOWNOACTIVATE` only the first time it becomes visible
  (`window_state.rs:325-335`).
- `EventLoopBuilderExtWindows::with_msg_hook` only sees posted messages. `WM_NCHITTEST`,
  `WM_MOUSEACTIVATE` and `WM_STYLECHANGING` are sent messages, so intercepting them needs a
  subclass (`SetWindowSubclass`, which needs comctl32 v6 from the manifest).

Design:

1. Each overlay HWND is subclassed right after creation, using the raw handle from iced's
   `window::run(id, |w| w.window_handle())` (iced_runtime 0.14 `window.rs:463-478`). The subclass:
   - ORs `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST` back into `STYLESTRUCT` on
     `WM_STYLECHANGING`, so winit can never drop them;
   - answers `WM_MOUSEACTIVATE` with `MA_NOACTIVATE` unless the panel asks for keyboard focus;
   - handles `WM_GETDPISCALEDSIZE` (2.4).
2. Default state: the game is foreground, overlay panels take clicks and wheel without activating,
   and the game keeps keyboard focus. Whether PoE reacts to losing mouse input to a
   non-activating window (for example if it uses raw input with `RIDEV_INPUTSINK`) is unknown. W3
   checks it with the real game.
3. Text entry: when a text widget gains focus, Sift drops `MA_NOACTIVATE` for that window and calls
   `SetForegroundWindow(overlay)`. This is allowed because the user's click was the last input
   event and went to our thread. For hotkey-opened modals, `WM_HOTKEY` grants the right.
4. Dismissal (Esc, click outside, action done): `SetForegroundWindow(game)` while we are still
   foreground, then restore the no-activate state.
5. Avoid the usual hacks (`AttachThreadInput` with the foreground thread, injecting a fake Alt
   press, `SPI_SETFOREGROUNDLOCKTIMEOUT`). Attaching to the game's input queue couples a hung game
   to Sift. A fake Alt can leave the game believing Alt is held. Keep them only as diagnostic
   fallbacks behind a setting if W3 shows a real need.
6. Z-order: `HWND_TOPMOST` via `SetWindowPos(..., SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE |
   SWP_NOOWNERZORDER)`, reasserted on game foreground, restore, `MOVESIZEEND` and after Sift
   dialogs (Scalpel lesson). Do not make the game the cross-process owner of the overlay: owner
   relationships across processes attach input queues, which has the same hang coupling as
   `AttachThreadInput`. Other topmost windows (NVIDIA overlay, Discord's standalone window) can sit
   above us; reasserting on game focus is the practical answer.
7. When the game loses the foreground to a non-Sift window, cloak every overlay (Scalpel's
   "left the app" semantics). Uncloak on game focus if the overlay was visible.

### 2.7 Input: hotkeys, injection, clipboard, elevation, policy

**Hotkeys.**

| | `RegisterHotKey` | `WH_KEYBOARD_LL` |
| --- | --- | --- |
| Consumes the key | yes, the game never sees it | only if the hook returns non-zero |
| Foreground right on press | yes | no |
| Per-keystroke cost | none | every key system-wide passes through our thread |
| Failure modes | `ERROR_HOTKEY_ALREADY_REGISTERED`; some OS combos reserved | silently removed after missing `LowLevelHooksTimeout`; dropped if the thread stalls |
| Injected vs physical | n/a | `LLKHF_INJECTED`, plus our `dwExtraInfo` tag |
| Elevated foreground | believed to still fire (system-level hotkey table) | UIPI: a medium-IL hook does not see input going to an elevated window (believed; verify in W7) |

Sources: [RegisterHotKey](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey),
[LowLevelKeyboardProc](https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc).

Recommendation: register hotkeys only while the game or a Sift window is foreground, and unregister
on blur, as Scalpel does with its `focusAway` suspension. This stops Sift from stealing Ctrl+D from
other apps. Register with `MOD_NOREPEAT`. If a registration fails because the combo is taken,
report that in the settings UI rather than falling back silently to a hook. Install the LL hook
only while an overlay is visible, only for Esc and modifier tracking, on a dedicated thread that
does nothing but pump messages.

`global-hotkey` 0.11.0 does exactly the `RegisterHotKey` part (message-only window,
`MOD_NOREPEAT` unless repeat is requested, `global-hotkey-0.11.0/src/platform_impl/windows/mod.rs:81-110`)
and adds key-release detection by polling on a timer (`mod.rs:187-200`). It is usable, but it pins
`windows-sys 0.59` and hides the HWND. Writing the ~150 lines directly against `windows` keeps
hotkeys, clipboard listening and the activation-right semantics on one thread Sift controls. Either
is defensible; I lean toward owning it because the clipboard listener wants the same thread.

**Injection.** Use `SendInput` with `KEYEVENTF_SCANCODE` (PoE bindings are layout-sensitive, and
scancodes avoid VK translation surprises), tagging `dwExtraInfo`. Build the sequence as a pure
plan from a snapshot of `GetAsyncKeyState`: release the hotkey's letter key at once (the WASD
lesson), release Shift and wait about 30 ms if it is held, press Ctrl (and Alt for advanced copy)
only if not already held, tap C, hold about 10 ms, then release only what we pressed. Unregister
hotkeys bound to C during the injection. `SendInput` gives no indication when UIPI blocks it
([docs](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput)), so
success is judged only by the clipboard changing.

Stuck modifiers: after each injection and on every game blur, compare the modifiers we pressed with
the physical state and send key-ups for any we still "own". Never send key-ups for modifiers the
user physically holds. `enigo` 0.6.1 (last release 2025-08-28, `windows` 0.61) adds nothing
needed here and hides the timing control. Use `SendInput` directly.

**Clipboard.**

1. Before injecting, read `GetClipboardSequenceNumber`
   ([docs](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getclipboardsequencenumber)).
   Do not clear the clipboard. Scalpel clears it and can restore only text and HTML.
2. Wait for `WM_CLIPBOARDUPDATE` (from `AddClipboardFormatListener` on the input thread's
   message-only window) or a sequence-number change, with a deadline (start with 300 ms and
   tune from W4 data). Ignore updates whose owner is Sift (`GetClipboardOwner`).
3. Open with bounded retries. arboard 3.7.0 tries 5 times with 5 ms sleeps, like Chromium
   (`arboard-3.7.0/src/platform/windows.rs:539-563`). Read `CF_UNICODETEXT`, close at once.
4. If the deadline passes, report `CopyOutcome::NoChange` with diagnostics (game focused? UIPI
   denied? elevated?) instead of retrying automatically (see policy).
5. When Sift writes to the clipboard (trade whispers, regex), also set the registered formats
   `ExcludeClipboardContentFromMonitorProcessing` and `CanIncludeInClipboardHistory = 0`, so
   scratch values do not end up in Win+V history or the cloud clipboard
   ([clipboard formats](https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-formats)).
   If a flow has to borrow the clipboard, keep Scalpel's nested-borrow semantics.

Crates: `clipboard-win` 5.5.0 exposes `seq_num()`, `get_owner()` and a format-listener `Monitor`,
and declares its own FFI with no `windows-sys` dependency (`clipboard-win-5.5.0/src/raw.rs:174-181`,
`src/monitor.rs:51`). arboard 3.7.0 wraps clipboard-win for cross-platform text. Sift's clipboard
trait can use arboard on Linux and macOS and clipboard-win plus the listener on Windows.

**Elevation and UIPI.** If PoE runs elevated and Sift does not, `SendInput`, `PostMessage` and LL
hooks stop working against it, and process queries may be denied. WinEvent out-of-context hooks
are believed to keep working. Detection: Sift's own elevation through
`GetTokenInformation(TokenElevation)` (not `net session` as Scalpel does). For the game, use eow's
UIPI `PostMessage` probe plus access-denied on `OpenProcessToken`. Response: tell the user once,
with the two options of running both at the same level or restarting Sift elevated
(`ShellExecuteW` with `runas`). The `uiAccess="true"` manifest bypasses UIPI but requires a signed
binary installed under Program Files. Not worth it now; keep it on the list for signed MSI builds.

**Policy.** GGG's macro rules, as players quote them and as GGG staff reference them on the forum,
say each key press may perform one action that interacts with the game, and automation of inputs
that affect the game must follow those rules. GGG support declines to certify any third-party
tool ([forum guide thread](https://www.pathofexile.com/forum/view-thread/2077975);
[support stance](https://www.pathofexile.com/forum/view-thread/3474232)). The official terms page
returned HTTP 403 to automated fetches, so its exact wording is not quoted here; a human should read
it. Copying item text is client-side, and the overlay tool category (Awakened PoE Trade,
Exiled Exchange 2, Scalpel) has long sent Ctrl+C per hotkey. Conservative design for Sift:

- one injected copy per hotkey press by default. Scalpel's automatic fallback and the Alt probe can
  inject up to three copies per press (`evaluation.ts:263-284`). Sequence-number detection should
  make a retry rarely needed; offer it as an explicit opt-in;
- chat macros send exactly one chat line per press;
- do not ship Scalpel-style wheel-to-click or any feature that turns one input into repeated game
  inputs without a recorded policy decision;
- keep a short `docs/policy.md` ADR listing every injected sequence.

### 2.8 Rendering: per-pixel transparency on Windows today

Verified from source:

- **iced 0.14.0** depends on `wgpu 27` with `default-features = false` and `std`, `wgsl`
  (`iced_wgpu-0.14.0/Cargo.toml:110-116`); backend features come from `iced_wgpu`'s default
  `wgpu/default`. Its compositor builds the instance from `InstanceDescriptor { backends, flags,
  ..Default::default() }` (`iced_wgpu-0.14.0/src/window/compositor.rs:55-65`), so
  `backend_options` is the derived default. `Backends` come from `Settings::default()`, which is
  `Backends::all()` (`settings.rs:32-41`), overridable by the `WGPU_BACKEND` env var
  (`compositor.rs:275-277`). It prefers `PostMultiplied`, then `PreMultiplied`, then `Auto`
  (`compositor.rs:121-134`).
- **Adapter order.** wgpu-core 27 adds backends in the order Vulkan, Metal, DX12, GL
  (`wgpu-core-27.0.3/src/instance.rs:105-111`) and stable-sorts by device type
  (`instance.rs:508-530`). On a machine with a discrete GPU and a Vulkan driver, iced therefore picks
  **Vulkan** by default.
- **Vulkan on Windows** reports whatever alpha modes the driver gives
  (`wgpu-hal-27.0.4/src/vulkan/adapter.rs:2671`). AMD drivers from 23.10 report only `Opaque`,
  because they build the Vulkan swapchain on DXGI (wgpu #5368, open; maintainer comment). NVIDIA
  has been reported to work (wgpu #5150 comments). This is not something to depend on.
- **DX12.** `Dx12SwapchainKind::DxgiFromHwnd` (the default) reports only `Opaque`.
  `DxgiFromVisual` (and other composition targets) reports `Auto, Inherit, Opaque, PostMultiplied,
  PreMultiplied` (`wgpu-hal-27.0.4/src/dx12/adapter.rs:1006-1017`) and creates the swapchain with
  `CreateSwapChainForComposition` and `DXGI_SWAP_EFFECT_FLIP_DISCARD` (`dx12/mod.rs:1310-1337`),
  bound to a DirectComposition visual over the HWND (`dx12/dcomp.rs`). It is selected only through
  `InstanceDescriptor.backend_options.dx12.presentation_system`, or the
  `WGPU_DX12_PRESENTATION_SYSTEM=visual` env var, but **only if the app calls `from_env`/`with_env`**
  (`wgpu-types-27.0.1/src/instance.rs:351-384, 469-484`). iced 0.14 does not, and wgpu 27's
  `new_instance_with_webgpu_detection` does not apply env either (`wgpu-27.0.1/src/util/init.rs:116-129`).
  Upstream: wgpu PR #7550 "Add support for builtin DComp swapchains" (merged 2025-09-11) and
  #7117 "fix(dx12): map composite alpha mode" (merged 2025-02-12). #11392
  (`DxgiFromTopmostVisual`, open 2026-12-11) matters only for child windows such as WebView2.
- **GL/WGL** reports only `Opaque` (`wgpu-hal-27.0.4/src/gles/adapter.rs:1241`, marked TODO).
- **winit transparency.** `with_transparent(true)` calls `DwmEnableBlurBehindWindow` with an empty
  region, unless `no_redirection_bitmap` is set (`winit-0.30.13/src/platform_impl/windows/window.rs:1231-1246`).
  Blur-behind affects the GDI redirection surface. Flip-model swapchains bypass it, which is why
  Vulkan and DX12-from-HWND come out black (wgpu #5150, #3486). With DComp, the redirection bitmap
  is pure overhead. `WS_EX_NOREDIRECTIONBITMAP` (winit `with_no_redirection_bitmap`,
  `platform/windows.rs:489`) must be set at creation, and iced 0.14 does not forward it
  (`iced_winit-0.14.1/src/conversion.rs:98-115` forwards only drag-and-drop, skip-taskbar, shadow
  and corner preference).
- **Alpha mode mapping.** wgpu maps `PostMultiplied` to `DXGI_ALPHA_MODE_STRAIGHT` and
  `PreMultiplied` to `DXGI_ALPHA_MODE_PREMULTIPLIED` (`wgpu-hal-27.0.4/src/auxil/dxgi/conv.rs:286-295`).
  DirectComposition expects premultiplied content. Whether STRAIGHT is rejected or merely
  composited differently was not confirmed from documentation. iced 0.14 would pick
  `PostMultiplied` first. iced master changed its preference to `PreMultiplied` only
  (`wgpu/src/window/compositor.rs:141-145` on master, 2026-12-11). Sift should force
  `PreMultiplied` and make sure its own shaders and textures output premultiplied color (R9).
- **Newer wgpu.** wgpu 31.0.1 (2026-12-05) adds `VulkanSwapchainKind::DxgiFromVisual`
  (`WGPU_VULKAN_SWAPCHAIN_KIND=dxgi-visual`) as part of #8354 (`wgpu-types-31.0.1/src/backend.rs:800-860`).
  That would give transparency on Vulkan too, but iced master is on wgpu 30 and pins a winit fork
  (`Cargo.toml:247-248` on iced master), so this arrives with iced 0.15 at the earliest.

The minimal change to make iced 0.14 transparent on Windows:

```rust
// iced_wgpu/src/window/compositor.rs, Compositor::request (sketch of the patch)
let instance = wgpu::util::new_instance_with_webgpu_detection(&wgpu::InstanceDescriptor {
    backends: settings.backends, // Sift sets Backends::DX12 on Windows
    flags: /* unchanged */,
    backend_options: wgpu::BackendOptions {
        dx12: wgpu::Dx12BackendOptions {
            presentation_system: wgpu::Dx12SwapchainKind::DxgiFromVisual,
            ..Default::default()
        },
        ..Default::default()
    }
    .with_env(),
    ..Default::default()
}).await;
// and prefer CompositeAlphaMode::PreMultiplied over PostMultiplied
```

plus `with_no_redirection_bitmap(true)` in `iced_winit` conversion when `transparent` is set on
Windows. Upstreaming is realistic: the env-driven variant (`.with_env()`) changes no defaults, and
iced master already moved to `PreMultiplied`.

Costs of a full-screen transparent DComp surface: one premultiplied BGRA swapchain the size of the
game client (about 33 MB per buffer at 3840x2160), and DWM composition over the game whenever the
overlay is uncloaked. Hence the cloak-when-empty rule. iced redraws only on events unless
`unconditional-rendering` is enabled, so a static overlay should cost near zero GPU time (R8 to
confirm).

**UpdateLayeredWindow fallback.** A layered window updated with `UpdateLayeredWindow(ULW_ALPHA)`
gets per-pixel alpha and per-pixel hit testing with no DComp at all. Each frame needs a GPU render,
a readback (about 14.7 MB at 2560x1440), CPU-side premultiplied BGRA and a full ULW blit. Acceptable
for a static panel, too expensive for animation at game resolution. Keep it only as a fallback for
broken drivers, ideally per panel window rather than full screen.

### 2.9 What iced 0.14 exposes on Windows

`window::Settings` has `transparent`, `blur`, `level`, `visible`, `decorations`, and
`platform_specific { drag_and_drop, skip_taskbar, undecorated_shadow, corner_preference }`
(`iced_core-0.14.0/src/window/settings.rs:53-122`, `settings/windows.rs:1-33`). The runtime has
`enable_mouse_passthrough`, `disable_mouse_passthrough`, `set_level`, `gain_focus`, `move_to`,
`resize`, `raw_id` and the generic `run(id, f)`, which hands a `&dyn Window` that implements
`HasWindowHandle` (`iced_runtime-0.14.0/src/window.rs:431-500`, `iced_winit-0.14.1/src/window.rs:307-319`).
Missing for overlays: no-activate, tool window, no redirection bitmap, a compositor instance hook,
input regions, and access to sent messages. The subclass plus the two-file patch covers all of them.

### 2.10 Rust ecosystem (versions verified on crates.io, 2026-12-21)

| Crate | Version | Role and assessment |
| --- | --- | --- |
| `windows` / `windows-sys` / `windows-core` | 0.101.0 (2026-11-30) | `windows` for COM (MSAA `IAccessible`, DComp, shell) and safe-ish wrappers; `windows-sys` is lighter but raw. |
| `winit` | 0.30.13 (2026-12-08) | Used by iced_winit 0.14.1 (`winit = "0.30"`). Has `with_no_redirection_bitmap`, `with_skip_taskbar`, `with_owner_window`, `with_class_name`, `with_msg_hook`, `set_cursor_hittest`; no no-activate or tool-window attributes. |
| `wgpu` | 31.0.1 latest; iced 0.14 uses 27.0.x | DComp in 27; Vulkan DXGI-visual swapchain in 31. |
| `iced` / `iced_wgpu` / `iced_winit` | 0.14.0 / 0.14.0 / 0.14.1 | Needs the patch in 2.8. |
| `global-hotkey` | 0.11.0 (2026-12-03) | `RegisterHotKey` on a hidden window; pins `windows-sys 0.59`. |
| `arboard` | 3.7.0 (2026-10-15) | Cross-platform text clipboard; Windows via clipboard-win, 5x5 ms open retries. |
| `clipboard-win` | 5.5.0 (2026-12-05) | Sequence number, owner, format listener; no windows-sys dependency. |
| `clipboard-master` | 4.1.0 | Clipboard change listener (same author); clipboard-win's `Monitor` covers it. |
| `enigo` | 0.6.1 (2025-08-28) | Not recommended; `SendInput` directly. |
| `tray-icon` / `muda` | 0.28.0 / 0.22.3 | Notification-area icon and menu; needs a Win32 message loop on the creating thread. |
| `single-instance` | 0.3.3 (2021-12-16) | Stale; use a named mutex directly. |
| `interprocess` | 2.4.11 | Named pipes for forwarding second-instance arguments. |
| `auto-launch` | 0.6.1 | HKCU Run key; trivial to replace with `windows-registry` 0.101.0. |
| `embed-manifest` | 1.5.1 | Embeds the application manifest from `build.rs` without `rc.exe`. |
| `winresource` / `tauri-winres` | 0.1.34 / 0.3.7 | Icon and version resources. |
| `cargo-xwin` | 0.25.0 (2026-12-13) | Cross-builds MSVC targets from macOS and Linux. |

Dependency reality check: a throwaway crate in `/private/tmp/sift-research-r5/depcheck` with iced
0.14 (`wgpu`, `tokio`), global-hotkey, arboard, clipboard-win, tray-icon and `windows 0.101`
resolves for `x86_64-pc-windows-msvc` (`cargo tree --target x86_64-pc-windows-msvc -d`). It already
contains `windows` 0.58 and 0.101 and `windows-sys` 0.52, 0.59 and 0.61. Duplicates are
unavoidable (winit pins `windows-sys 0.52`, wgpu-hal 27 pins `windows 0.58`). Sift should pick one
version for its own code, confine it to the Windows platform crate, and accept the duplicates
instead of chasing them.

### 2.11 Windows operational concerns

- **Manifest** (via `embed-manifest`): `dpiAwareness` PerMonitorV2 with a PerMonitor fallback,
  Common Controls v6 (needed for `SetWindowSubclass`), `supportedOS` Windows 10/11, `longPathAware`,
  `activeCodePage` UTF-8, and `requestedExecutionLevel asInvoker`. Add icon and version info with
  `winresource`. Build release binaries with the `windows` subsystem so no console appears.
- **Single instance:** `CreateMutexW(Local\Sift-{per-user-hash})` and check
  `ERROR_ALREADY_EXISTS`. The first instance listens on a named pipe; the second forwards its
  arguments (for example `sift://` deep links) and exits. A `Global\` name is not needed.
- **Start with Windows:** `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. Respect the user
  disabling it in Task Manager (`...\Explorer\StartupApproved\Run`): read it and show the state,
  never overwrite it. An MSIX package would use a `StartupTask` instead.
- **Notification area:** `tray-icon` on the UI thread (winit's loop pumps messages), events bridged
  into an iced subscription. Recreate the icon on the `TaskbarCreated` registered message, which
  Explorer sends after a restart (believed handled by tray-icon; verify).
- **Capture exclusion (optional):** `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` hides the
  overlay from OBS and screenshots. Useful for streamers. Off by default, because users also want
  screenshots of price checks.
- **Code signing and SmartScreen:** unsigned downloads get the "Windows protected your PC"
  interstitial. Microsoft's code signing options page lists Azure Artifact Signing (formerly
  Trusted Signing) for organizations in the US, Canada, EU and UK, but for individuals only in the
  US and Canada, and marks EV certificates as no longer recommended for SmartScreen. Reputation
  builds per file and signer over weeks either way
  ([code signing options](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options)).
  Options for this project: an OV certificate from a CA, Artifact Signing under an eligible
  organization, or an open-source signing program such as SignPath Foundation (not verified for
  2026 terms). Decide before the first public Windows release (R10).
- **Defender heuristics:** a fresh unsigned binary that installs keyboard hooks and calls `SendInput`
  matches keylogger and automation heuristics. Mitigations: install the LL hook only when needed,
  sign builds, submit releases to Microsoft's file submission portal, and avoid packers.

### 2.12 Proposed Windows architecture behind the shared traits

```
sift-platform (shared traits, R6 owns the exact shape)
  GameTracker      -> stream of TrackerEvent { Attached{game, variant, bounds_px, monitor, dpi,
                      display_mode, access}, Focused, Blurred, Moved{..}, Minimized, Restored,
                      Detached }
  OverlayHost      -> set_bounds(PhysicalRect, Dpi), set_input_region(&[PhysicalRect]),
                      set_visible(bool) /* cloak */, request_keyboard_focus(Target::{Game,Overlay}),
                      raise()
  Hotkeys          -> register(scope, chord) -> Result<HotkeyId, Conflict>, events
  Injector         -> copy_item(CopyKind) -> InjectionReport, send_chat(line)
  Clipboard        -> wait_for_change(since: Seq, deadline) -> ClipboardText | Timeout, write_scratch()
  Session          -> elevation(), autostart, single-instance, tray

sift-platform-windows (cfg(windows); all unsafe lives here)
  tracker thread : WinEvent hooks + 250 ms fallback timer -> sans-IO TrackerMachine (ported from eow)
  input thread   : message-only window: WM_HOTKEY, WM_CLIPBOARDUPDATE; SendInput; optional LL hook
  ui thread      : iced/winit; overlay HWND subclass (styles, MA_NOACTIVATE, DPI, region)
  render         : patched iced_wgpu (DX12 + DxgiFromVisual + PreMultiplied)
```

Pure, OS-free pieces that can be built and tested on macOS today:

- `TrackerMachine`: inputs are abstract events (`Foreground(h)`, `LocationChanged(h)`,
  `Destroyed(h)`, `NameChanged(h)`, `TimerTick`, plus query results such as `is_foreground(h)` and
  `msaa_focused(h)`); outputs are `TrackerEvent`s. Feed it recorded traces (fixtures) from PoC W1.
- `GameClassifier`: `(class, exe_path, title, overrides) -> Match`.
- `CopyPlanner`: `(held_modifiers, hotkey_chord, CopyKind) -> Vec<Step{key, dir, delay}>`.
- `ClipboardWaiter` with an injected clock.
- DPI and bounds math (`PhysicalRect` to iced logical units for a given DPI).

## 3. Recommendations, alternatives and tradeoffs

### R-A Rendering backend

| Option | Verdict | Tradeoff |
| --- | --- | --- |
| **DX12 + DComp visual (patched iced_wgpu)** | **Recommended** | Small patch now, likely upstreamable; real per-pixel alpha on every DX12 GPU including WARP. No RenderDoc support (PIX works). Forces Sift to own a `[patch.crates-io]` until iced ships it. |
| iced defaults (Vulkan first) | Rejected | Opaque on AMD; works on some NVIDIA setups; no control. |
| GL/WGL + blur-behind | Rejected | wgpu GLES reports only `Opaque`; WGL is the least maintained path. |
| Vulkan DXGI-visual (wgpu 31) | Later | Only with iced on wgpu 31 or newer. Revisit with iced 0.15. |
| UpdateLayeredWindow readback | Fallback | Works anywhere; readback cost scales with resolution; fine for a static panel. |
| Custom Win32 shell hosting iced | Contingency | Total control (class, styles, DComp tree, messages, input regions) and symmetric with iced_layershell. It means re-implementing winit's input, IME and DPI handling for Windows. Choose it only if W2/W3 show the subclass approach is fragile. |

### R-B Window topology

One full-game-size overlay window per game (canvas model), with panels as rectangles inside it, is
recommended. It matches the Wayland layer-shell and X11 models, keeps one wgpu surface, and the
input region falls out of panel layout. The alternative of one HWND per panel (small surfaces,
natural hit testing, cheaper composition) costs multiple surfaces and window-level coordination of
z-order and focus. Design the panel model so per-panel windows stay possible if W6 shows the
full-size DComp surface hurts game frame pacing.

### R-C Click-through

`SetWindowRgn` input regions if W3 shows they compose correctly with DComp. Otherwise
`WS_EX_TRANSPARENT | WS_EX_LAYERED` toggling with gated cursor polling (call
`SetLayeredWindowAttributes(255, LWA_ALPHA)` once to avoid winit #2618). Rejected: `HTTRANSPARENT`
(same thread only) and an always-on `WH_MOUSE_LL` hook (system-wide cost and timeout risk for a job
that polling at 60 Hz does while visible).

### R-D Focus

Non-activating by default, explicit activation for text input, `SetForegroundWindow` only when we
hold the right. Rejected: AttachThreadInput, fake Alt, cross-process owner, and lowering
`ForegroundLockTimeout`. They are fragile, couple Sift to game hangs, or change global settings.

### R-E Hotkeys

`RegisterHotKey` scoped to game focus. The LL hook is optional and observe-only. Alternatives:
always-on LL hook (Scalpel's uiohook path: sees everything, cannot separate injected keys without
flag checks, costs per key) and `global-hotkey` (fine, less control). Raw Input with
`RIDEV_INPUTSINK` is a further option for observing keys without hooks (no timeout risk, cannot
consume). Worth a look if the LL hook causes trouble.

### R-F Copy and clipboard

Sequence-number detection without clearing, one copy per press, our own writes excluded from
history. The alternative is Scalpel's clear-and-poll with automatic retries: simpler, but it
destroys non-text clipboard contents and sends up to three copies per press.

### R-G Windows bindings

`windows` 0.101 in the Windows platform crate only, because COM (`IAccessible`, DComp, shell) is
much nicer with it. `windows-sys` is the alternative if build times matter more, at the cost of
hand-written COM vtables. Either way, wrap every `unsafe` call in small audited functions and deny
`clippy::undocumented_unsafe_blocks` in that crate. The repo's lint set (`as_conversions`,
`indexing_slicing`, `arithmetic_side_effects`) will need `TryFrom`/checked math around Win32
integer types such as `i32` coordinates, `u32` DPI and `isize` LPARAM.

## 4. Risks and unknowns

| # | Risk | Likelihood | Impact | How to retire |
| --- | --- | --- | --- | --- |
| 1 | The DComp swapchain misbehaves with winit (resize flicker, DPI moves, the redirection bitmap if the iced_winit patch is skipped) | medium | high | W2 on WARP in a VM and CI, then on NVIDIA, AMD and Intel hardware |
| 2 | `SetWindowRgn` does not clip or hit-test DComp content as expected | medium | medium | W3; fall back to style toggling |
| 3 | A layered window plus DComp renders invisible or stale (winit #2618 class of bug) | medium | high | W3; `SetLayeredWindowAttributes` once; regions avoid the layered flag |
| 4 | PoE reacts badly to clicks on a non-activating topmost window (lost input, cursor capture, raw input sink) | low to medium | high | W3 with the real game, PoE1 and PoE2 |
| 5 | A visible overlay drops the game out of independent flip, adding latency or costing FPS, or breaks VRR | medium | medium | W6 with PresentMon (PresentMode column), cloaking when idle, smallest region |
| 6 | Exclusive fullscreen hides the overlay | high in exclusive mode | medium | Detect and advise; no injection |
| 7 | The process and class list is incomplete (new launcher, renamed exe, regional clients) | medium | medium | Classifier is data-driven with user overrides; confirm on hardware |
| 8 | PoE copy timing differs from Scalpel's observed values, or changes with a patch | medium | high | W4 on real games; timings configurable; diagnostics record each step |
| 9 | Elevated game breaks injection | low (rare setup) | high for those users | W7; detect and advise |
| 10 | Defender or SmartScreen friction blocks adoption | high when unsigned | high | Sign early; FP submissions; LL hook only when needed |
| 11 | iced upstream diverges (0.15 on wgpu 30 or 31 with a winit fork) and the patch rots | medium | medium | Upstream the patch; pin; track iced master's compositor |
| 12 | GGG policy view on injected copies or chat macros changes | low | high | One action per press, policy ADR, no repeat automation |
| 13 | No Windows hardware for months | certain now | high | Fake-game harness, VM, CI; hardware gate before Gate 1 |

## 5. Proof-of-concept candidates

| ID | Scope | Success criteria | Platform |
| --- | --- | --- | --- |
| W0 | `sift-fakegame` helper: registers `POEWindowClass`, title "Path of Exile" or "Path of Exile 2", can be copied to any exe name; windowed, borderless and DXGI exclusive modes; answers Ctrl+C with a fixture item (configurable latency, Alt-required mode); logs key state to catch stuck modifiers; can run elevated | Drives W1, W3, W4, W5 and W7 without the real game | Windows (VM, CI) |
| W1 | Tracker thread plus sans-IO `TrackerMachine` (port of eow logic) | Correct attach, focus, blur, move, minimize, restore and detach against W0 and alt-tab storms; traces recorded as fixtures; idle CPU under 0.1% | logic on macOS; hooks on Windows VM and CI |
| W2 | Transparent iced 0.14 window with patched iced_wgpu (DX12, DxgiFromVisual, PreMultiplied, no redirection bitmap) | A 50% alpha gradient blends correctly over another window; no flicker on resize or DPI change; works on WARP and three GPU vendors; near-zero GPU when static | Windows (VM for WARP, hardware for vendors) |
| W3 | Click-through and focus: regions vs style toggling; subclass enforcing NOACTIVATE and TOOLWINDOW; text input activation and return | Clicks outside panels reach W0, then the real game; clicks inside never leak; the game keeps keyboard focus until a text field is clicked; Esc returns focus; no taskbar or alt-tab entry | VM, then hardware with PoE1 and PoE2 |
| W4 | Hotkey to copy to clipboard pipeline | p95 hotkey-to-item under 150 ms on W0; no clipboard clearing; no stuck modifiers after 1,000 runs; Win+V history untouched by scratch writes | VM and CI with W0; hardware for real timings |
| W5 | DPI and multi-monitor | Overlay aligns to within 1 px across 100/150/200% mixed monitors and moves; no WM_DPICHANGED fight | VM (multiple virtual displays), hardware |
| W6 | Performance and fullscreen | PresentMon shows the game in independent flip while the overlay is cloaked; frame-time cost of a visible overlay measured; exclusive mode detected | Hardware only |
| W7 | Elevation matrix (Sift medium or high × game medium or high) | Each cell produces a correct diagnosis and working or explained behavior | VM with W0 |
| W8 | Ops: manifest, single instance with argument forwarding, Run key, tray, signed build on a clean VM | Second launch forwards and exits; autostart respects Task Manager; SmartScreen behavior recorded | VM, CI |

## 6. Platform verification matrix

| Item | macOS now | Linux (ghost) | Windows VM or CI | Real Windows + PoE |
| --- | --- | --- | --- | --- |
| Shared traits, sans-IO tracker, classifier, copy planner, clipboard waiter, DPI math | build and unit test | build and unit test | run | |
| Windows crate type-checks (`cargo check`/`clippy --target x86_64-pc-windows-msvc`) | yes, after `rustup target add x86_64-pc-windows-msvc` (needs authorization: it changes the toolchain) | same | native | |
| Link and cross-build (`cargo xwin build`) | yes, needs cargo-xwin and accepting the MSVC CRT/SDK licence it downloads | same | native | |
| WinEvent tracker against W0 | | | yes | confirm with PoE |
| DComp transparency (WARP) | | | yes (VM; CI if the runner session composes windows, unverified) | vendor GPUs |
| Click-through, NOACTIVATE, z-order | | | yes with W0 | yes, required for Gate 1 |
| Hotkeys, SendInput, clipboard | | | yes with W0 | PoE timing and quirks |
| DPI and mixed monitors | | | partial (VM displays) | yes |
| Exclusive vs borderless, independent flip, VRR, HDR | | | | only here |
| Elevation and UIPI | | | yes with W0 | confirm |
| Installer, signing, SmartScreen, Defender | | | yes (clean VM) | |

VM options on Apple Silicon: Windows 11 on Arm under Parallels Desktop (Microsoft-authorized),
VMware Fusion, or UTM. All are good enough for window-management behavior, DComp on WARP and the
fake game, and Windows 11 on Arm runs x64 builds under emulation. None is a credible place to run
PoE: GPU support is limited (Parallels and VMware expose DirectX 11 class drivers; DX12 support is
uncertain; UTM has no 3D acceleration for Windows guests). GitHub Actions `windows-2025` and
`windows-2022` runners can build, run unit tests and run W0-based integration tests. Whether
hosted runners have an interactive desktop that DWM composes for screenshot-based transparency
assertions is unverified; make that a CI spike in W2.

Proven only on real hardware with the game running: PoE's response to injected copies and modifier
timing, interaction with non-activating clicks, exclusive and borderless fullscreen behavior,
independent flip and frame pacing, GPU vendor driver quirks with DComp, VRR and HDR interplay, and
any anti-cheat or launcher interference. Gate 1 in PLAN.md must stay pending until then.

## 7. Cross-track implications

- **R2 (iced):** Sift needs a patched `iced_wgpu` (instance backend options, `PreMultiplied`) and
  `iced_winit` (`with_no_redirection_bitmap`), or a custom Windows shell. R2 should own the
  patch-or-shell decision and the upstream PR. Raw HWND access goes through `window::run`.
- **R3 and R4 (Wayland, X11):** share the tracker event model (bounds unknown, display mode,
  access) and the input-region contract `set_input_region(&[PhysicalRect])`. The sans-IO tracker
  pattern should apply to all three backends.
- **R6 (workspace):** a `sift-platform-windows` crate, `cfg(windows)`, owning all Win32 `unsafe`
  with `undocumented_unsafe_blocks` denied; three dedicated threads behind channels; pure logic
  in a shared crate so it tests on macOS. Expect duplicate `windows`/`windows-sys` versions in the
  lockfile.
- **R7 (item parsing):** copy produces plain or advanced (Ctrl+Alt+C) text; the injector reports
  which kind it sent so the parser knows what to expect.
- **R8 (performance):** measure the idle cost of the tracker, independent flip with and without a
  visible overlay (PresentMon), and DComp swapchain memory at 4K. Cloak-when-empty is a
  performance feature.
- **R9 (design system):** every shader and texture must produce premultiplied alpha. DWM
  backdrops (Mica, Acrylic) are unavailable for a transparent DComp overlay. Panels should report
  their rectangles to the platform layer for hit testing.
- **R10 (testing, packaging):** a Windows CI job (build, unit tests, W0 integration), optional
  cargo-xwin cross-checks from macOS, an embedded manifest and resources in the build, signing
  plan, Defender submissions, MSI or MSIX choice (MSIX changes autostart and update paths).

## 8. Sources

Local reference code (read-only):

- electron-overlay-window fork: `src/lib/windows.c`, `src/index.ts`, `FORK.md`, `LICENSE` (MIT).
- Scalpel fork: `packages/platform/src/ms-windows/{cursor,dip,elevation}.ts`,
  `packages/platform/src/overlay-window-backend.ts`, `packages/platform/src/common/{input,game-window-identity}.ts`,
  `src/main/windowing/{focus,window}.ts`, `src/main/overlay.ts`, `src/main/hotkeys.ts`,
  `src/main/evaluation.ts`, `src/main/clipboard-preserve.ts`, `src/main/wheel-click{,-worker}.ts`,
  `src/main/client-log/path-resolver.ts`, `src/shared/contracts/game-variant.ts` (AGPL-3.0, behavior only).

Crate sources inspected (downloaded to `/private/tmp/sift-research-r5/crates`):

- iced 0.14.0, iced_wgpu 0.14.0, iced_winit 0.14.1, iced_core 0.14.0, iced_runtime 0.14.0
- wgpu 27.0.1, wgpu-core 27.0.3, wgpu-hal 27.0.4, wgpu-types 27.0.1, wgpu-hal 31.0.1, wgpu-types 31.0.1
- winit 0.30.13, global-hotkey 0.11.0, arboard 3.7.0, clipboard-win 5.5.0, enigo 0.6.1
- Versions: crates.io API, queried 2026-12-21.
- iced master: `wgpu/src/window/compositor.rs`, `Cargo.toml` via GitHub API (latest commit 2026-12-11).

GitHub issues and PRs:

- wgpu [#7550](https://github.com/gfx-rs/wgpu/pull/7550) builtin DComp swapchains;
  [#7117](https://github.com/gfx-rs/wgpu/pull/7117) DX12 composite alpha mapping;
  [#11392](https://github.com/gfx-rs/wgpu/pull/11392) `DxgiFromTopmostVisual`;
  [#3486](https://github.com/gfx-rs/wgpu/issues/3486) portable transparency;
  [#5150](https://github.com/gfx-rs/wgpu/issues/5150) black transparent window on Windows;
  [#5368](https://github.com/gfx-rs/wgpu/issues/5368) AMD Vulkan alpha only Opaque;
  [#7108](https://github.com/gfx-rs/wgpu/issues/7108) DComp transparency;
  [#8354](https://github.com/gfx-rs/wgpu/issues/8354) DXGI swapchain for Vulkan.
- iced [#2087](https://github.com/iced-rs/iced/issues/2087) CompositeAlphaMode and transparency.
- winit [#2618](https://github.com/rust-windowing/winit/issues/2618) hittest and invisible window;
  [#2059](https://github.com/rust-windowing/winit/issues/2059) overlay style flags;
  [#2580](https://github.com/rust-windowing/winit/issues/2580) show without activating;
  [#4368](https://github.com/rust-windowing/winit/issues/4368) input-area abstraction;
  [#4041](https://github.com/rust-windowing/winit/issues/4041) DPI move on 24H2.
- Game identification (community code): Exile-UI `modules/_functions.ahk`, `Exile UI.ahk`
  (`ahk_class POEWindowClass`); C1rdec/Poe-Lurker `PathOfExileProcessLurker.cs`;
  MordWraith/Gamehelper `GameProcessName.cs`; bpup/PartyPilot `internal/clientprocess/names.go`;
  optiscaler/OptiScaler `GameConfigs.cpp`.

Microsoft documentation:

- [SetWinEventHook](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwineventhook)
- [SetForegroundWindow](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setforegroundwindow)
- [RegisterHotKey](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-registerhotkey)
- [LowLevelKeyboardProc](https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc)
- [SendInput](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput)
- [GetClipboardSequenceNumber](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getclipboardsequencenumber)
- [Clipboard formats](https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-formats)
- [WM_NCHITTEST](https://learn.microsoft.com/en-us/windows/win32/inputdev/wm-nchittest)
- [DWMWINDOWATTRIBUTE](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwmwindowattribute)
- [SHQueryUserNotificationState](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shqueryusernotificationstate)
- [Setting the default DPI awareness](https://learn.microsoft.com/en-us/windows/win32/hidpi/setting-the-default-dpi-awareness-for-a-process)
- [DXGI flip model](https://learn.microsoft.com/en-us/windows/win32/direct3ddxgi/dxgi-flip-model)
- [DXGI_ALPHA_MODE](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/ne-dxgi1_2-dxgi_alpha_mode)
- [CreateSwapChainForComposition](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgifactory2-createswapchainforcomposition)
- [Code signing options](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options)
- [Artifact Signing GA announcement](https://techcommunity.microsoft.com/blog/microsoft-security-blog/simplifying-code-signing-for-windows-apps-artifact-signing-ga/4482789)
- [MSIX signing overview](https://learn.microsoft.com/en-sg/windows/msix/package/signing-package-overview)
- Raymond Chen, [Pressing a registered hotkey gives you the foreground activation love](https://devblogs.microsoft.com/oldnewthing/20090226-00/?p=19013)
  and [Foreground activation permission is like love](https://devblogs.microsoft.com/oldnewthing/20090220-00/?p=19083).

Policy:

- [What a macro is allowed to do in Path of Exile (forum guide)](https://www.pathofexile.com/forum/view-thread/2077975)
- [Is Awakened PoE Trade allowed? (forum)](https://www.pathofexile.com/forum/view-thread/3474232)
- The official Terms of Use page returned HTTP 403 to automated fetches; read it manually.
