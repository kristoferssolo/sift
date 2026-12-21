# G0: ghost Linux environment probe

Probe run on 2026-12-21 by a read-only agent as user `t3code`. Nothing was installed or changed.

## Machine

- Debian 13 (trixie), kernel 6.12.115, TUXEDO Aura 15 Gen1 laptop, AMD Ryzen 5 4500U (6 cores), 15 GiB RAM, 22 GB free on `/`.
- GPU: AMD Renoir (Radeon Vega Mobile), `amdgpu`, Mesa 25.0.7 with RADV and lavapipe ICDs. `t3code` is not in `video` or `render`, so it has no hardware GPU access. `vulkaninfo` is not installed.

## Sessions and compositors

- One non-graphical `t3code` manager session; no display manager service; `DISPLAY` and `WAYLAND_DISPLAY` unset.
- No compositor or X server is installed on the host (no kwin, sway, Hyprland, niri, labwc, Xorg, Xwayland, Xvfb, gamescope, weston, cage).
- Podman images present: `localhost/scalpel-kwin68` and `localhost/scalpel-kwin-repro` (KWin 6.8 test images from earlier Scalpel work) and `archlinux:latest`.

## Gaming stack

- No Steam (native or Flatpak), no Proton, no Wine, Lutris, Bottles or Heroic for `t3code`.

## Input and permissions

- `t3code` groups: only `t3code`. `/dev/uinput` is `root:root 0600`; `/dev/input/event*` are `root:input 0660`; `/dev/kvm` is `root:kvm 0660`.
- No ydotool, wtype, wl-clipboard, xdotool or xdg-desktop-portal.

## Tooling

- rustup with 1.100.0 active through `rust-toolchain.toml`; cargo-nextest, sccache, clippy, rustfmt in `~/.cargo/bin`. mise 2026.11.12 is installed, but the repo's mise tools (just, nextest pin, bacon, cargo-audit, git-cliff) are not.
- Podman 5.4.2 rootless with overlay storage and cgroups v2. gcc and pkg-config present; clang, mold and lld absent.
- pkg-config present: wayland-client, wayland-cursor, wayland-egl, xkbcommon, xcb, x11, xi, xrandr, dbus-1, libei-1.0. Missing: wayland-protocols, xkbcommon-x11, xcursor, vulkan, libudev, fontconfig, freetype2, egl, gl, libdrm, gbm.

## What it can verify

| Task | Possible | How |
| --- | --- | --- |
| Headless build, Clippy, tests of pure crates | Yes | Host toolchain after `mise install` |
| Crates linking vulkan, udev, fontconfig, freetype | Not on host | Podman image with -dev packages |
| X11 tests | Container only | Xvfb plus a window manager and lavapipe |
| Wayland layer-shell tests | Container only | Headless Sway (R10 verified layer-shell, foreign-toplevel, data-control, virtual-keyboard globals and scale 1.5) |
| Hardware GPU rendering | No | `t3code` lacks `render` |
| Live overlay on a real display | No (as `t3code`) | ghost's physical seat under user `kristofers`, run manually by the user |
| Input injection, evdev hotkeys | No (as `t3code`) | Containerized compositor tests, or the physical seat |
| Live game tests | No (as `t3code`) | Physical seat with Steam, Proton, PoE1 and PoE2 installed by the user |

Decision recorded in [ADR 0012](../adr/0012-verification-model.md): live gates run on ghost's physical seat under `kristofers`, operated by the user.
