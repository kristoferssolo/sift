//! Backend selection for every environment the research describes
//!
//! Layer-shell versions follow the late-2026 protocol matrix in research R3
//! section 2.2: `KWin` 6.7, Hyprland, niri and COSMIC advertise v5; Sway,
//! labwc, Wayfire and river v4; GNOME none.
#![cfg(test)]

use std::collections::HashSet;

use Compositor::{Cosmic, Gnome, Hyprland, KWin, Niri, Sway, Unknown, Wlroots};
use GameLink::{CompositorIpc, ForeignToplevel, Win32, X11};
use Surface::{LayerShell, RegularWindow, Win32Overlay, X11Overlay};
use sift_platform::{
    BackendChoice, Compositor, Environment, GameDisplay, GameLink, Os, Protocols, Reason,
    SessionType, Surface, select_backend,
};

/// A Wayland session with Xwayland and the game not yet found
const fn wayland(compositor: Compositor, layer_shell: Option<u32>, toplevel: bool) -> Environment {
    Environment {
        os: Os::Linux,
        session: SessionType::Wayland,
        compositor,
        protocols: Protocols {
            layer_shell,
            wlr_foreign_toplevel: toplevel,
        },
        x_server: true,
        game: GameDisplay::Unknown,
    }
}

/// The same session with the game running on `winewayland.drv`
const fn native(compositor: Compositor, layer_shell: Option<u32>, toplevel: bool) -> Environment {
    Environment {
        game: GameDisplay::NativeWayland,
        ..wayland(compositor, layer_shell, toplevel)
    }
}

/// An Xorg session under any window manager
const fn x11(compositor: Compositor) -> Environment {
    Environment {
        session: SessionType::X11,
        protocols: Protocols {
            layer_shell: None,
            wlr_foreign_toplevel: false,
        },
        ..wayland(compositor, None, false)
    }
}

/// Another OS; the Linux fields are set to make sure they are ignored
const fn on(os: Os) -> Environment {
    Environment {
        os,
        ..wayland(Compositor::KWin, Some(5), true)
    }
}

const fn expect(surface: Surface, game: GameLink, reason: Reason) -> BackendChoice {
    BackendChoice {
        surface,
        game,
        reason,
    }
}

fn check(cases: &[(&str, Environment, BackendChoice)]) {
    for (name, environment, expected) in cases {
        assert_eq!(select_backend(environment), *expected, "{name}");
    }
}

const HYBRID: BackendChoice = expect(LayerShell, X11, Reason::XWaylandHybrid);

const fn ipc(compositor: Compositor) -> BackendChoice {
    expect(
        LayerShell,
        CompositorIpc(compositor),
        Reason::NativeWaylandGame,
    )
}

#[test]
fn other_systems_ignore_the_linux_fields() {
    check(&[
        (
            "windows",
            on(Os::Windows),
            expect(Win32Overlay, Win32, Reason::Windows),
        ),
        (
            "macos",
            on(Os::MacOs),
            expect(RegularWindow, GameLink::None, Reason::MacOsDevelopment),
        ),
        (
            "freebsd",
            on(Os::Other),
            expect(RegularWindow, GameLink::None, Reason::UnsupportedOs),
        ),
        (
            "linux without a display",
            Environment {
                session: SessionType::Headless,
                x_server: false,
                ..wayland(Unknown, None, false)
            },
            expect(RegularWindow, GameLink::None, Reason::NoDisplay),
        ),
        // Xorg sessions, whatever the window manager
        (
            "x11 plasma",
            x11(KWin),
            expect(X11Overlay, X11, Reason::X11Session),
        ),
        (
            "x11 i3",
            x11(Unknown),
            expect(X11Overlay, X11, Reason::X11Session),
        ),
    ]);
}

#[test]
fn xwayland_games_get_the_hybrid_wherever_layer_shell_exists() {
    check(&[
        // Proton games under Xwayland: the hybrid
        ("kde wayland", wayland(KWin, Some(5), false), HYBRID),
        ("hyprland", wayland(Hyprland, Some(5), true), HYBRID),
        ("sway", wayland(Sway, Some(4), true), HYBRID),
        (
            "niri with xwayland-satellite",
            wayland(Niri, Some(5), true),
            HYBRID,
        ),
        ("labwc", wayland(Wlroots, Some(4), true), HYBRID),
        ("cosmic", wayland(Cosmic, Some(5), false), HYBRID),
        (
            "an xwayland game that was found",
            Environment {
                game: GameDisplay::XWayland,
                ..wayland(KWin, Some(5), false)
            },
            HYBRID,
        ),
    ]);
}

#[test]
fn native_wayland_games_use_the_best_tracker_the_compositor_offers() {
    check(&[
        // Games on winewayland.drv
        (
            "native game on kde",
            native(KWin, Some(5), false),
            ipc(KWin),
        ),
        (
            "native game on hyprland",
            native(Hyprland, Some(5), true),
            ipc(Hyprland),
        ),
        (
            "native game on sway",
            native(Sway, Some(4), true),
            ipc(Sway),
        ),
        (
            "native game on niri",
            native(Niri, Some(5), true),
            ipc(Niri),
        ),
        (
            "native game on labwc",
            native(Wlroots, Some(4), true),
            expect(LayerShell, ForeignToplevel, Reason::NativeWaylandGame),
        ),
        (
            "native game on cosmic",
            native(Cosmic, Some(5), false),
            expect(LayerShell, GameLink::None, Reason::NativeWaylandUntracked),
        ),
        (
            "wayland without xwayland",
            Environment {
                x_server: false,
                ..wayland(Sway, Some(4), true)
            },
            ipc(Sway),
        ),
    ]);
}

#[test]
fn sessions_without_layer_shell_fall_back() {
    check(&[
        // No usable layer-shell
        (
            "gnome",
            wayland(Gnome, None, false),
            expect(RegularWindow, GameLink::None, Reason::GnomeFallback),
        ),
        (
            "layer-shell v3",
            wayland(Unknown, Some(3), false),
            expect(X11Overlay, X11, Reason::NoLayerShellXWayland),
        ),
        (
            "no layer-shell and a native game",
            native(Unknown, None, true),
            expect(RegularWindow, GameLink::None, Reason::NoOverlayPath),
        ),
    ]);
}

#[test]
fn every_reason_explains_itself() {
    let reasons = [
        Reason::Windows,
        Reason::MacOsDevelopment,
        Reason::UnsupportedOs,
        Reason::NoDisplay,
        Reason::X11Session,
        Reason::XWaylandHybrid,
        Reason::NativeWaylandGame,
        Reason::NativeWaylandUntracked,
        Reason::NoLayerShellXWayland,
        Reason::GnomeFallback,
        Reason::NoOverlayPath,
    ];
    let texts: HashSet<_> = reasons.iter().map(ToString::to_string).collect();
    assert_eq!(texts.len(), reasons.len());
}
