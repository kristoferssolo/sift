//! Runtime backend selection as a pure function of probed capabilities
//!
//! The rules follow ADR 0006 and research tracks R3 (Wayland) and R4 (X11):
//!
//! - Windows presents a Win32 overlay and tracks the game with `WinEvent`
//!   hooks.
//! - macOS runs the regular window only (ADR 0012).
//! - An X11 session presents an X11 overlay and reaches the game over X11.
//! - A Wayland session with layer-shell v4 or newer presents through
//!   layer-shell. An Xwayland game (every Proton game) is reached over X11:
//!   the Xwayland hybrid. A native Wayland game is tracked through compositor
//!   IPC, else foreign-toplevel, else not at all.
//! - Without layer-shell, an Xwayland game gets an X11 overlay, except on
//!   GNOME, which falls back to the regular window.
use std::fmt;

/// The operating system
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Os {
    Windows,
    MacOs,
    Linux,
    Other,
}

/// The display session on Linux
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionType {
    X11,
    Wayland,
    /// No display server is reachable
    Headless,
}

/// The Wayland compositor, confirmed by its IPC where it has one
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Compositor {
    KWin,
    Hyprland,
    Sway,
    Niri,
    /// Another wlroots compositor, such as labwc, Wayfire or river
    Wlroots,
    Cosmic,
    Gnome,
    Unknown,
}

impl Compositor {
    /// Whether Sift has an IPC game tracker for this compositor
    #[must_use]
    pub const fn has_ipc_tracker(self) -> bool {
        matches!(self, Self::KWin | Self::Hyprland | Self::Sway | Self::Niri)
    }
}

/// Wayland globals that change the choice
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Protocols {
    /// `zwlr_layer_shell_v1` version, if advertised
    pub layer_shell: Option<u32>,
    /// `zwlr_foreign_toplevel_manager_v1`, which reports activation
    pub wlr_foreign_toplevel: bool,
}

/// How the game talks to the display server, once known
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum GameDisplay {
    /// Not found yet; Proton games are Xwayland clients, so assume that when
    /// Xwayland is reachable
    #[default]
    Unknown,
    XWayland,
    /// `winewayland.drv`, opt-in in some Proton forks
    NativeWayland,
}

/// What the startup probe found
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Environment {
    pub os: Os,
    /// Ignored outside Linux
    pub session: SessionType,
    /// Ignored outside Wayland sessions
    pub compositor: Compositor,
    pub protocols: Protocols,
    /// An X server (Xorg or Xwayland) is reachable through `DISPLAY`
    pub x_server: bool,
    pub game: GameDisplay,
}

/// What presents Sift's surfaces
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Surface {
    RegularWindow,
    Win32Overlay,
    X11Overlay,
    LayerShell,
}

/// How Sift reaches the game window
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GameLink {
    /// No tracking, injection or game-scoped hotkeys
    None,
    Win32,
    /// Tracking, hotkeys, injection and clipboard over X11
    X11,
    /// Tracking through the compositor's IPC
    CompositorIpc(Compositor),
    /// Focus-only tracking through `zwlr_foreign_toplevel_manager_v1`
    ForeignToplevel,
}

/// Why a backend was chosen, logged as one structured event
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    Windows,
    MacOsDevelopment,
    UnsupportedOs,
    NoDisplay,
    X11Session,
    XWaylandHybrid,
    NativeWaylandGame,
    NativeWaylandUntracked,
    NoLayerShellXWayland,
    GnomeFallback,
    NoOverlayPath,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Windows => "Windows overlay with WinEvent tracking",
            Self::MacOsDevelopment => "macOS runs the regular window only",
            Self::UnsupportedOs => "unsupported operating system; regular window",
            Self::NoDisplay => "no display server is reachable; regular window",
            Self::X11Session => "X11 session; X11 overlay and X11 game link",
            Self::XWaylandHybrid => "layer-shell overlay; the XWayland game is reached over X11",
            Self::NativeWaylandGame => "layer-shell overlay; native Wayland game tracking",
            Self::NativeWaylandUntracked => {
                "layer-shell overlay; this compositor offers no way to track a native Wayland game"
            }
            Self::NoLayerShellXWayland => "no layer-shell v4; X11 overlay through XWayland",
            Self::GnomeFallback => "GNOME has no layer-shell; regular window",
            Self::NoOverlayPath => "no layer-shell v4 and no XWayland game; regular window",
        })
    }
}

/// The selected backend
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BackendChoice {
    pub surface: Surface,
    pub game: GameLink,
    pub reason: Reason,
}

/// The oldest layer-shell with on-demand keyboard interactivity
pub const MIN_LAYER_SHELL: u32 = 4;

/// Picks the backend for a probed environment
#[must_use]
pub fn select_backend(env: &Environment) -> BackendChoice {
    match env.os {
        Os::Windows => choice(Surface::Win32Overlay, GameLink::Win32, Reason::Windows),
        Os::MacOs => choice(
            Surface::RegularWindow,
            GameLink::None,
            Reason::MacOsDevelopment,
        ),
        Os::Other => choice(
            Surface::RegularWindow,
            GameLink::None,
            Reason::UnsupportedOs,
        ),
        Os::Linux => linux(env),
    }
}

fn linux(env: &Environment) -> BackendChoice {
    match env.session {
        SessionType::Headless => choice(Surface::RegularWindow, GameLink::None, Reason::NoDisplay),
        SessionType::X11 => choice(Surface::X11Overlay, GameLink::X11, Reason::X11Session),
        SessionType::Wayland => wayland(env),
    }
}

fn wayland(env: &Environment) -> BackendChoice {
    let layer_shell = env
        .protocols
        .layer_shell
        .is_some_and(|version| version >= MIN_LAYER_SHELL);
    let xwayland_game = env.x_server && env.game != GameDisplay::NativeWayland;
    match (layer_shell, xwayland_game) {
        (true, true) => choice(Surface::LayerShell, GameLink::X11, Reason::XWaylandHybrid),
        (true, false) => native_wayland(env),
        (false, _) if env.compositor == Compositor::Gnome => choice(
            Surface::RegularWindow,
            GameLink::None,
            Reason::GnomeFallback,
        ),
        (false, true) => choice(
            Surface::X11Overlay,
            GameLink::X11,
            Reason::NoLayerShellXWayland,
        ),
        (false, false) => choice(
            Surface::RegularWindow,
            GameLink::None,
            Reason::NoOverlayPath,
        ),
    }
}

const fn native_wayland(env: &Environment) -> BackendChoice {
    let link = match env.compositor {
        compositor if compositor.has_ipc_tracker() => GameLink::CompositorIpc(compositor),
        _ if env.protocols.wlr_foreign_toplevel => GameLink::ForeignToplevel,
        _ => GameLink::None,
    };
    let reason = match link {
        GameLink::None => Reason::NativeWaylandUntracked,
        _ => Reason::NativeWaylandGame,
    };
    choice(Surface::LayerShell, link, reason)
}

const fn choice(surface: Surface, game: GameLink, reason: Reason) -> BackendChoice {
    BackendChoice {
        surface,
        game,
        reason,
    }
}
