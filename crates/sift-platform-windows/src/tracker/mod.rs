//! Game window tracking as a sans-IO state machine
//!
//! Ported from `src/lib/windows.c` of electron-overlay-window, MIT licensed,
//! Copyright (c) 2020 Alexander Drozdov, read at commit
//! `0c5fdd4cbb6b17dadeecbc7405b6b97a95b92ae2` of
//! <https://github.com/SnosMe/electron-overlay-window>. See
//! `THIRD-PARTY-NOTICES.md`.
//!
//! The original keeps its state in globals mutated from `WinEvent` callbacks.
//! This port takes each hook callback and timer tick as a [`Signal`], asks a
//! [`Desktop`] for what it needs to know and appends platform events, so it
//! runs against a fake desktop in tests. Kept from the original:
//!
//! - A foreground event counts only when the window really is in the
//!   foreground, because fast switches report windows that never got focus.
//!   The original also asks MSAA; Sift relies on the fallback tick instead.
//! - A slow fallback tick recovers from missed foreground events.
//! - Hung "ghost" windows are ignored.
//! - Move and destroy hooks follow only the game's thread, and a name-change
//!   hook follows the foreground thread, so a window renamed into the game
//!   while focused still attaches.
//!
//! Added for Sift: minimise start and end, fullscreen from the monitor
//! rectangle, explicit detach when the title stops matching, discovery of a
//! game that is already running, and the output list.
use sift_platform_api::{GameWindowId, Output, Placement, PlatformEvent, WindowEvent};

use crate::{
    classify::{Candidate, is_game},
    geometry::Monitor,
};

/// A native top-level window handle as an integer
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RawWindow(pub usize);

impl RawWindow {
    /// The opaque id platform events carry for this window
    #[must_use]
    pub fn id(self) -> GameWindowId {
        GameWindowId(u64::try_from(self.0).unwrap_or(u64::MAX))
    }
}

/// What a window is and who owns it
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub class: String,
    pub title: String,
    /// The owning process image, `None` when the process denied the query
    pub executable: Option<String>,
    pub thread: u32,
    pub process: u32,
    /// The window belongs to Sift's own process
    pub own: bool,
    /// The window stopped answering messages
    pub hung: bool,
}

impl Identity {
    fn is_game(&self) -> bool {
        !self.own
            && is_game(&Candidate {
                class: &self.class,
                title: &self.title,
                executable: self.executable.as_deref(),
            })
    }
}

/// Where a window's client area is
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geometry {
    /// The client area in physical virtual-screen pixels
    pub client: sift_platform_api::PhysicalRect,
    /// The monitor that holds most of it
    pub monitor: Monitor,
}

/// The queries the tracker makes of the window system
pub trait Desktop {
    /// The window with keyboard focus
    fn foreground(&mut self) -> Option<RawWindow>;
    /// Who a window is, or `None` once it is gone
    fn identify(&mut self, window: RawWindow) -> Option<Identity>;
    /// The client area, or `None` while the window is minimised or gone
    fn geometry(&mut self, window: RawWindow) -> Option<Geometry>;
    fn is_minimized(&mut self, window: RawWindow) -> bool;
    /// Every monitor, in a stable order
    fn monitors(&mut self) -> Vec<Monitor>;
}

/// One hook callback or timer tick
///
/// Object events are filtered to the window itself (`OBJID_WINDOW`,
/// `CHILDID_SELF`) before they become signals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    /// `EVENT_SYSTEM_FOREGROUND`
    Foreground(RawWindow),
    /// `EVENT_SYSTEM_MINIMIZESTART`
    MinimizeStart(RawWindow),
    /// `EVENT_SYSTEM_MINIMIZEEND`
    MinimizeEnd(RawWindow),
    /// `EVENT_OBJECT_LOCATIONCHANGE`
    Location(RawWindow),
    /// `EVENT_OBJECT_DESTROY`
    Destroyed(RawWindow),
    /// `EVENT_OBJECT_NAMECHANGE`
    NameChanged(RawWindow),
    /// A window found by enumeration when tracking starts
    Candidate(RawWindow),
    /// The fallback timer
    Tick,
}

/// The threads the per-thread hooks should follow
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hooks {
    /// Move, minimise and destroy hooks
    pub game_thread: Option<u32>,
    /// The name-change hook
    pub foreground_thread: Option<u32>,
}

#[derive(Debug, Clone, Copy)]
struct Game {
    window: RawWindow,
    thread: u32,
    process: u32,
    focused: bool,
    minimized: bool,
    fullscreen: Option<bool>,
    placement: Placement,
}

/// The tracker state
#[derive(Debug, Clone, Default)]
pub struct Tracker {
    game: Option<Game>,
    foreground: Option<RawWindow>,
    foreground_thread: Option<u32>,
    foreground_own: bool,
    outputs: Vec<Output>,
}

impl Tracker {
    /// Handles one signal, appending what changed to `out`
    pub fn handle<D: Desktop>(
        &mut self,
        signal: Signal,
        desktop: &mut D,
        out: &mut Vec<PlatformEvent>,
    ) {
        match signal {
            Signal::Foreground(window) => self.foreground_event(window, desktop, out),
            Signal::MinimizeEnd(window) => {
                if let Some(game) = self.game_mut(window).filter(|game| game.minimized) {
                    game.minimized = false;
                    out.push(window_event(WindowEvent::Minimized {
                        window: window.id(),
                        minimized: false,
                    }));
                    self.refresh(desktop, out);
                }
                self.foreground_event(window, desktop, out);
            }
            Signal::MinimizeStart(window) => {
                if let Some(game) = self.game_mut(window).filter(|game| !game.minimized) {
                    game.minimized = true;
                    out.push(window_event(WindowEvent::Minimized {
                        window: window.id(),
                        minimized: true,
                    }));
                }
            }
            Signal::Location(window) if self.is_game(window) => self.refresh(desktop, out),
            Signal::Destroyed(window) if self.is_game(window) => self.detach(out),
            Signal::NameChanged(window) if Some(window) == self.foreground => {
                let identity = desktop.identify(window);
                let stopped =
                    self.is_game(window) && !identity.as_ref().is_some_and(Identity::is_game);
                if stopped {
                    self.detach(out);
                }
                self.check(Some(window), identity, desktop, out);
            }
            Signal::Candidate(window) if self.game.is_none() => {
                let Some(identity) = desktop.identify(window).filter(Identity::is_game) else {
                    return;
                };
                let focused = desktop.foreground() == Some(window);
                self.attach(window, &identity, focused, desktop, out);
            }
            Signal::Tick => self.tick(desktop, out),
            Signal::Location(_)
            | Signal::Destroyed(_)
            | Signal::NameChanged(_)
            | Signal::Candidate(_) => {}
        }
    }

    /// The threads the per-thread hooks should follow now
    #[must_use]
    pub fn hooks(&self) -> Hooks {
        Hooks {
            game_thread: self.game.map(|game| game.thread),
            foreground_thread: self.foreground_thread,
        }
    }

    /// Whether the game or one of Sift's own windows is in the foreground,
    /// which is when game-scoped hotkeys are registered
    #[must_use]
    pub fn scope(&self) -> bool {
        self.foreground_own || self.game.is_some_and(|game| game.focused)
    }

    /// The tracked game window and its process id
    #[must_use]
    pub fn game(&self) -> Option<(RawWindow, u32)> {
        self.game.map(|game| (game.window, game.process))
    }

    fn is_game(&self, window: RawWindow) -> bool {
        self.game.is_some_and(|game| game.window == window)
    }

    fn game_mut(&mut self, window: RawWindow) -> Option<&mut Game> {
        self.game.as_mut().filter(|game| game.window == window)
    }

    fn foreground_event<D: Desktop>(
        &mut self,
        window: RawWindow,
        desktop: &mut D,
        out: &mut Vec<PlatformEvent>,
    ) {
        // Fast switches report windows that never got focus; the tick
        // catches up with the real foreground window
        if desktop.foreground() == Some(window) {
            self.new_foreground(Some(window), desktop, out);
        }
    }

    fn tick<D: Desktop>(&mut self, desktop: &mut D, out: &mut Vec<PlatformEvent>) {
        if let Some(game) = self.game
            && desktop.identify(game.window).is_none()
        {
            self.detach(out);
        }
        let foreground = desktop.foreground();
        if foreground != self.foreground {
            self.new_foreground(foreground, desktop, out);
        }
    }

    fn new_foreground<D: Desktop>(
        &mut self,
        foreground: Option<RawWindow>,
        desktop: &mut D,
        out: &mut Vec<PlatformEvent>,
    ) {
        self.foreground = foreground;
        let identity = foreground.and_then(|window| desktop.identify(window));
        self.foreground_thread = identity.as_ref().map(|identity| identity.thread);
        self.check(foreground, identity, desktop, out);
    }

    fn check<D: Desktop>(
        &mut self,
        foreground: Option<RawWindow>,
        identity: Option<Identity>,
        desktop: &mut D,
        out: &mut Vec<PlatformEvent>,
    ) {
        if identity.as_ref().is_some_and(|identity| identity.hung) {
            return;
        }
        self.foreground_own = identity.as_ref().is_some_and(|identity| identity.own);
        if let Some(game) = self.game.as_mut() {
            let focused = Some(game.window) == foreground;
            if focused != game.focused {
                game.focused = focused;
                out.push(focus(game.window, focused));
            }
            if focused {
                return;
            }
        }
        if let (Some(window), Some(identity)) = (foreground, identity.filter(Identity::is_game)) {
            self.attach(window, &identity, true, desktop, out);
        }
    }

    fn attach<D: Desktop>(
        &mut self,
        window: RawWindow,
        identity: &Identity,
        focused: bool,
        desktop: &mut D,
        out: &mut Vec<PlatformEvent>,
    ) {
        self.detach(out);
        let geometry = desktop.geometry(window);
        let minimized = desktop.is_minimized(window);
        self.refresh_outputs(desktop, out);
        let game = Game {
            window,
            thread: identity.thread,
            process: identity.process,
            focused,
            minimized,
            fullscreen: geometry.map(fullscreen),
            placement: geometry.map_or(Placement::Unknown, placement),
        };
        self.game = Some(game);
        out.push(window_event(WindowEvent::Attached {
            window: window.id(),
            title: identity.title.clone(),
            placement: game.placement,
            fullscreen: game.fullscreen,
        }));
        if minimized {
            out.push(window_event(WindowEvent::Minimized {
                window: window.id(),
                minimized: true,
            }));
        }
        if focused {
            out.push(focus(window, true));
        }
    }

    fn detach(&mut self, out: &mut Vec<PlatformEvent>) {
        let Some(game) = self.game.take() else {
            return;
        };
        if game.focused {
            out.push(focus(game.window, false));
        }
        out.push(window_event(WindowEvent::Detached {
            window: game.window.id(),
        }));
    }

    /// Re-reads the game's client area after a move or restore
    fn refresh<D: Desktop>(&mut self, desktop: &mut D, out: &mut Vec<PlatformEvent>) {
        let Some(game) = self.game.filter(|game| !game.minimized) else {
            return;
        };
        let Some(geometry) = desktop.geometry(game.window) else {
            return;
        };
        self.refresh_outputs(desktop, out);
        let (placement, fullscreen) = (placement(geometry), fullscreen(geometry));
        let id = game.window.id();
        if placement != game.placement {
            out.push(window_event(WindowEvent::Moved {
                window: id,
                placement,
            }));
        }
        if Some(fullscreen) != game.fullscreen {
            out.push(window_event(WindowEvent::Fullscreen {
                window: id,
                fullscreen,
            }));
        }
        self.game = Some(Game {
            placement,
            fullscreen: Some(fullscreen),
            ..game
        });
    }

    fn refresh_outputs<D: Desktop>(&mut self, desktop: &mut D, out: &mut Vec<PlatformEvent>) {
        let outputs: Vec<Output> = desktop
            .monitors()
            .iter()
            .filter_map(Monitor::output)
            .collect();
        if outputs != self.outputs {
            self.outputs.clone_from(&outputs);
            out.push(PlatformEvent::Outputs(outputs));
        }
    }
}

fn placement(geometry: Geometry) -> Placement {
    geometry
        .monitor
        .to_logical(geometry.client)
        .map_or(Placement::Unknown, |rect| Placement::Exact {
            rect,
            output: Some(geometry.monitor.id),
        })
}

fn fullscreen(geometry: Geometry) -> bool {
    geometry.monitor.is_covered_by(geometry.client)
}

const fn window_event(event: WindowEvent) -> PlatformEvent {
    PlatformEvent::Window(event)
}

fn focus(window: RawWindow, focused: bool) -> PlatformEvent {
    window_event(WindowEvent::Focus {
        window: window.id(),
        focused,
    })
}
