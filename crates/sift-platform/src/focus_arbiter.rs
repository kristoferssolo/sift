//! Focus arbitration between the game and Sift's own surfaces
//!
//! Ported from `FocusArbiter` in `src/wayland/tracker.ts` of
//! electron-overlay-window, MIT licensed, Copyright (c) 2020 Alexander
//! Drozdov. The Wayland tracker comes from the layer-shell pull request
//! (scalpelpoe/electron-overlay-window#14), read at commit
//! `d4b817f246667888d89e26ed86695aa29ececf75` of
//! <https://github.com/kristoferssolo/electron-overlay-window>. See
//! `THIRD-PARTY-NOTICES.md`.
//!
//! The original runs a JavaScript timer. This port is a sans-IO state
//! machine: callers pass the current instant, read [`FocusArbiter::deadline`]
//! and call [`FocusArbiter::poll`] when it passes, so replayed fixtures and
//! tests drive it with virtual time.
use std::time::{Duration, Instant};

/// An arbitrated focus change for `sift-core`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FocusChange {
    /// The game context became active
    Focused,
    /// The game context stayed inactive for the whole grace period
    Blurred,
}

/// Turns raw game-focus changes into focus and blur, treating keyboard focus
/// in one of Sift's surfaces as still being in the game
///
/// Focus moving from the game into a Sift surface arrives as two independent
/// changes: the game deactivates, then the surface gains focus. A blur is
/// reported only after [`FocusArbiter::BLUR_GRACE`] passes with neither the
/// game nor a Sift surface focused. This matches X11, where Sift takes input
/// focus without the window manager deactivating the game.
#[derive(Debug, Clone)]
pub struct FocusArbiter {
    grace: Duration,
    game_focused: bool,
    overlay_focused: bool,
    active: bool,
    blur_at: Option<Instant>,
}

impl Default for FocusArbiter {
    fn default() -> Self {
        Self::new(Self::BLUR_GRACE)
    }
}

impl FocusArbiter {
    /// How long a deactivation waits before it counts as leaving the game
    pub const BLUR_GRACE: Duration = Duration::from_millis(100);

    #[must_use]
    pub const fn new(grace: Duration) -> Self {
        Self {
            grace,
            game_focused: false,
            overlay_focused: false,
            active: false,
            blur_at: None,
        }
    }

    /// Whether the game context is active: the game or a Sift surface has
    /// focus, or lost it less than the grace period ago
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active
    }

    /// When [`FocusArbiter::poll`] may next report a blur
    #[must_use]
    pub const fn deadline(&self) -> Option<Instant> {
        self.blur_at
    }

    /// Records whether the game window has keyboard focus
    pub fn set_game_focused(&mut self, focused: bool, now: Instant) -> Option<FocusChange> {
        self.game_focused = focused;
        self.update(now)
    }

    /// Records whether one of Sift's surfaces has keyboard focus
    pub fn set_overlay_focused(&mut self, focused: bool, now: Instant) -> Option<FocusChange> {
        self.overlay_focused = focused;
        self.update(now)
    }

    /// Forgets focus without reporting, for attach and detach transitions
    /// that report their own events
    ///
    /// Sift's own surface focus survives: it does not depend on the game.
    pub const fn reset(&mut self, active: bool) {
        self.blur_at = None;
        self.game_focused = active;
        self.active = active;
    }

    /// Reports the pending blur once its deadline has passed
    pub fn poll(&mut self, now: Instant) -> Option<FocusChange> {
        self.blur_at.filter(|at| *at <= now)?;
        self.blur_at = None;
        if self.wanted() || !self.active {
            return None;
        }
        self.active = false;
        Some(FocusChange::Blurred)
    }

    const fn wanted(&self) -> bool {
        self.game_focused || self.overlay_focused
    }

    fn update(&mut self, now: Instant) -> Option<FocusChange> {
        if self.wanted() {
            self.blur_at = None;
            if self.active {
                return None;
            }
            self.active = true;
            return Some(FocusChange::Focused);
        }
        if self.active && self.blur_at.is_none() {
            // An instant this far out is unreachable; never blurring is the
            // safe reading of an overflow
            self.blur_at = now.checked_add(self.grace);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start.checked_add(Duration::from_millis(ms)).unwrap()
    }

    #[test]
    fn gaining_focus_reports_once() {
        let t = Instant::now();
        let mut arbiter = FocusArbiter::default();
        assert_eq!(
            arbiter.set_game_focused(true, t),
            Some(FocusChange::Focused)
        );
        assert_eq!(arbiter.set_game_focused(true, t), None);
        assert_eq!(arbiter.set_overlay_focused(true, t), None);
        assert!(arbiter.is_active());
    }

    #[test]
    fn a_deactivation_blurs_only_after_the_grace_period() {
        let t = Instant::now();
        let mut arbiter = FocusArbiter::default();
        arbiter.set_game_focused(true, t);
        assert_eq!(arbiter.set_game_focused(false, at(t, 10)), None);
        assert_eq!(arbiter.deadline(), Some(at(t, 110)));
        assert_eq!(arbiter.poll(at(t, 109)), None);
        assert!(arbiter.is_active());
        assert_eq!(arbiter.poll(at(t, 110)), Some(FocusChange::Blurred));
        assert_eq!(arbiter.deadline(), None);
        assert!(!arbiter.is_active());
    }

    #[test]
    fn focus_moving_into_an_overlay_is_not_a_blur() {
        let t = Instant::now();
        let mut arbiter = FocusArbiter::default();
        arbiter.set_game_focused(true, t);
        arbiter.set_game_focused(false, at(t, 5));
        assert_eq!(arbiter.set_overlay_focused(true, at(t, 30)), None);
        assert_eq!(arbiter.deadline(), None);
        assert_eq!(arbiter.poll(at(t, 500)), None);
        assert!(arbiter.is_active());
    }

    #[test]
    fn repeated_deactivations_keep_the_first_deadline() {
        let t = Instant::now();
        let mut arbiter = FocusArbiter::default();
        arbiter.set_game_focused(true, t);
        arbiter.set_game_focused(false, t);
        arbiter.set_overlay_focused(false, at(t, 60));
        assert_eq!(arbiter.deadline(), Some(at(t, 100)));
    }

    #[test]
    fn reset_drops_a_pending_blur_silently() {
        let t = Instant::now();
        let mut arbiter = FocusArbiter::default();
        arbiter.set_game_focused(true, t);
        arbiter.set_game_focused(false, t);
        arbiter.reset(false);
        assert_eq!(arbiter.poll(at(t, 200)), None);
        assert_eq!(
            arbiter.set_game_focused(true, at(t, 300)),
            Some(FocusChange::Focused)
        );
    }

    #[test]
    fn an_inactive_arbiter_never_schedules_a_blur() {
        let t = Instant::now();
        let mut arbiter = FocusArbiter::default();
        assert_eq!(arbiter.set_game_focused(false, t), None);
        assert_eq!(arbiter.deadline(), None);
    }
}
