//! Raw backend events to the core-facing event stream
use std::time::Instant;

use sift_platform_api::{GameWindowId, Placement, PlatformEvent, WindowEvent};

use crate::focus_arbiter::{FocusArbiter, FocusChange};

/// Follows one game window and turns what a backend reports into what
/// `sift-core` sees
///
/// - Focus goes through the [`FocusArbiter`], so focus moving into a Sift
///   surface is not a blur, and [`PlatformEvent::OverlayFocus`] is consumed.
/// - Attaching a second window detaches the first.
/// - A detach of an active window reports the blur first.
/// - Events about other windows and repeats of the current state are
///   dropped.
#[derive(Debug, Clone, Default)]
pub struct GameSession {
    arbiter: FocusArbiter,
    game: Option<Tracked>,
}

/// The fields of [`WindowEvent::Attached`]
struct Found {
    window: GameWindowId,
    title: String,
    placement: Placement,
    fullscreen: Option<bool>,
}

#[derive(Debug, Clone, Copy)]
struct Tracked {
    window: GameWindowId,
    placement: Placement,
    fullscreen: Option<bool>,
    minimized: bool,
}

impl GameSession {
    #[must_use]
    pub const fn new(arbiter: FocusArbiter) -> Self {
        Self {
            arbiter,
            game: None,
        }
    }

    /// The tracked game window
    #[must_use]
    pub fn window(&self) -> Option<GameWindowId> {
        self.game.map(|game| game.window)
    }

    /// Where the tracked game window is
    #[must_use]
    pub fn placement(&self) -> Option<Placement> {
        self.game.map(|game| game.placement)
    }

    /// Whether the game context is active (see [`FocusArbiter::is_active`])
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.game.is_some() && self.arbiter.is_active()
    }

    /// When [`GameSession::poll`] must next run
    #[must_use]
    pub const fn deadline(&self) -> Option<Instant> {
        self.arbiter.deadline()
    }

    /// Handles one backend event, appending core-facing events to `out`
    pub fn handle(&mut self, event: PlatformEvent, now: Instant, out: &mut Vec<PlatformEvent>) {
        match event {
            PlatformEvent::Window(event) => self.window_event(event, now, out),
            PlatformEvent::OverlayFocus { focused } => {
                let change = self.arbiter.set_overlay_focused(focused, now);
                self.report(change, out);
            }
            other => out.push(other),
        }
    }

    /// Reports a blur whose grace period has passed
    pub fn poll(&mut self, now: Instant, out: &mut Vec<PlatformEvent>) {
        let change = self.arbiter.poll(now);
        self.report(change, out);
    }

    fn window_event(&mut self, event: WindowEvent, now: Instant, out: &mut Vec<PlatformEvent>) {
        if let WindowEvent::Attached {
            window,
            title,
            placement,
            fullscreen,
        } = event
        {
            let found = Found {
                window,
                title,
                placement,
                fullscreen,
            };
            self.attach(found, now, out);
            return;
        }
        let Some(game) = self
            .game
            .as_mut()
            .filter(|game| game.window == event.window())
        else {
            return;
        };
        match event {
            WindowEvent::Moved { placement, .. } if placement != game.placement => {
                game.placement = placement;
                out.push(PlatformEvent::Window(event));
            }
            WindowEvent::Minimized { minimized, .. } if minimized != game.minimized => {
                game.minimized = minimized;
                out.push(PlatformEvent::Window(event));
            }
            WindowEvent::Fullscreen { fullscreen, .. } if Some(fullscreen) != game.fullscreen => {
                game.fullscreen = Some(fullscreen);
                out.push(PlatformEvent::Window(event));
            }
            WindowEvent::Focus { focused, .. } => {
                let change = self.arbiter.set_game_focused(focused, now);
                self.report(change, out);
            }
            WindowEvent::Detached { .. } => self.detach(out),
            WindowEvent::Attached { .. }
            | WindowEvent::Moved { .. }
            | WindowEvent::Minimized { .. }
            | WindowEvent::Fullscreen { .. } => {}
        }
    }

    fn attach(&mut self, found: Found, now: Instant, out: &mut Vec<PlatformEvent>) {
        let Found {
            window,
            title,
            placement,
            fullscreen,
        } = found;
        if let Some(game) = self.game.filter(|game| game.window == window) {
            // The same window found again: report only what changed
            let moved = WindowEvent::Moved { window, placement };
            let fullscreen = fullscreen
                .filter(|now| Some(*now) != game.fullscreen)
                .map(|fullscreen| WindowEvent::Fullscreen { window, fullscreen });
            for event in [Some(moved), fullscreen].into_iter().flatten() {
                self.window_event(event, now, out);
            }
            return;
        }
        self.detach(out);
        self.arbiter.reset(false);
        self.game = Some(Tracked {
            window,
            placement,
            fullscreen,
            minimized: false,
        });
        out.push(PlatformEvent::Window(WindowEvent::Attached {
            window,
            title,
            placement,
            fullscreen,
        }));
    }

    fn detach(&mut self, out: &mut Vec<PlatformEvent>) {
        let Some(game) = self.game.take() else {
            return;
        };
        if self.arbiter.is_active() {
            out.push(focus(game.window, false));
        }
        self.arbiter.reset(false);
        out.push(PlatformEvent::Window(WindowEvent::Detached {
            window: game.window,
        }));
    }

    fn report(&self, change: Option<FocusChange>, out: &mut Vec<PlatformEvent>) {
        let (Some(game), Some(change)) = (self.game, change) else {
            return;
        };
        out.push(focus(game.window, change == FocusChange::Focused));
    }
}

const fn focus(window: GameWindowId, focused: bool) -> PlatformEvent {
    PlatformEvent::Window(WindowEvent::Focus { window, focused })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use sift_platform_api::{LogicalRect, OutputId};

    use super::*;

    const GAME: GameWindowId = GameWindowId(7);

    fn attached(window: GameWindowId) -> PlatformEvent {
        PlatformEvent::Window(WindowEvent::Attached {
            window,
            title: "Path of Exile".into(),
            placement: Placement::OutputOnly(OutputId(1)),
            fullscreen: Some(true),
        })
    }

    fn run(
        session: &mut GameSession,
        events: Vec<PlatformEvent>,
        now: Instant,
    ) -> Vec<PlatformEvent> {
        let mut out = Vec::new();
        for event in events {
            session.handle(event, now, &mut out);
        }
        out
    }

    #[test]
    fn attaching_another_window_blurs_and_detaches_the_first() {
        let t = Instant::now();
        let mut session = GameSession::default();
        run(&mut session, vec![attached(GAME), focus(GAME, true)], t);
        let other = GameWindowId(8);
        assert_eq!(
            run(&mut session, vec![attached(other)], t),
            vec![
                focus(GAME, false),
                PlatformEvent::Window(WindowEvent::Detached { window: GAME }),
                attached(other),
            ]
        );
        assert_eq!(session.window(), Some(other));
        assert!(!session.is_active());
    }

    #[test]
    fn events_for_other_windows_and_repeats_are_dropped() {
        let t = Instant::now();
        let mut session = GameSession::default();
        run(&mut session, vec![attached(GAME)], t);
        let repeats = vec![
            PlatformEvent::Window(WindowEvent::Fullscreen {
                window: GAME,
                fullscreen: true,
            }),
            PlatformEvent::Window(WindowEvent::Moved {
                window: GAME,
                placement: Placement::OutputOnly(OutputId(1)),
            }),
            PlatformEvent::Window(WindowEvent::Minimized {
                window: GAME,
                minimized: false,
            }),
            focus(GameWindowId(9), true),
            PlatformEvent::Window(WindowEvent::Detached {
                window: GameWindowId(9),
            }),
        ];
        assert_eq!(run(&mut session, repeats, t), vec![]);
    }

    #[test]
    fn finding_the_same_window_again_reports_only_changes() {
        let t = Instant::now();
        let mut session = GameSession::default();
        run(&mut session, vec![attached(GAME)], t);
        let placement = Placement::Exact {
            rect: LogicalRect {
                x: 0,
                y: 0,
                width: 800,
                height: 600,
            },
            output: Some(OutputId(1)),
        };
        let again = PlatformEvent::Window(WindowEvent::Attached {
            window: GAME,
            title: "Path of Exile".into(),
            placement,
            fullscreen: Some(false),
        });
        assert_eq!(
            run(&mut session, vec![again], t),
            vec![
                PlatformEvent::Window(WindowEvent::Moved {
                    window: GAME,
                    placement
                }),
                PlatformEvent::Window(WindowEvent::Fullscreen {
                    window: GAME,
                    fullscreen: false
                }),
            ]
        );
    }

    #[test]
    fn overlay_focus_without_a_game_reports_nothing() {
        let t = Instant::now();
        let mut session = GameSession::default();
        let mut out = Vec::new();
        session.handle(PlatformEvent::OverlayFocus { focused: true }, t, &mut out);
        session.handle(PlatformEvent::OverlayFocus { focused: false }, t, &mut out);
        session.poll(t.checked_add(Duration::from_secs(1)).unwrap(), &mut out);
        assert_eq!(out, vec![]);
    }
}
