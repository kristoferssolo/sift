//! Runs a stroke plan against a keyboard, never leaving a key down
//!
//! A plan takes tens of milliseconds, long enough for the user to switch
//! windows, and Windows delivers input to whatever is in the foreground.
//! The executor therefore checks the game's focus before every stroke and
//! gives up when it is lost or a stroke fails, so half a chord never types
//! a letter. Whatever it pressed is released either way, and a key whose
//! release fails stays owned until a later release succeeds.
use std::time::Duration;

use crate::plan::{PlanKey, Stroke};

/// What the executor needs from the system
pub trait Keyboard {
    /// Presses or releases `key`; returns whether the system accepted it
    fn send(&mut self, key: PlanKey, down: bool) -> bool;

    fn pause(&mut self, duration: Duration);

    /// Whether the tracked game has the foreground now
    fn game_focused(&mut self) -> bool;
}

/// Executes plans and remembers the keys it still holds
#[derive(Debug, Default)]
pub struct Executor {
    /// Keys pressed and not yet released, in press order
    owned: Vec<PlanKey>,
}

impl Executor {
    /// Runs `strokes` while the game keeps focus, then releases every key
    /// it pressed; returns whether the whole plan ran
    pub fn run(&mut self, strokes: &[Stroke], keyboard: &mut impl Keyboard) -> bool {
        let completed = strokes
            .iter()
            .all(|stroke| keyboard.game_focused() && self.step(*stroke, keyboard));
        self.release(keyboard);
        completed
    }

    /// Releases the keys still held, last pressed first, and keeps those
    /// the system refused to release
    pub fn release(&mut self, keyboard: &mut impl Keyboard) {
        for key in std::mem::take(&mut self.owned).into_iter().rev() {
            if !keyboard.send(key, false) {
                self.owned.insert(0, key);
            }
        }
    }

    fn step(&mut self, stroke: Stroke, keyboard: &mut impl Keyboard) -> bool {
        match stroke {
            Stroke::Down(key) => {
                let sent = keyboard.send(key, true);
                if sent {
                    self.owned.push(key);
                }
                sent
            }
            Stroke::Up(key) => {
                let sent = keyboard.send(key, false);
                if sent {
                    self.owned.retain(|owned| *owned != key);
                }
                sent
            }
            Stroke::Wait(duration) => {
                keyboard.pause(duration);
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use sift_platform_api::Injection;

    use super::*;
    use crate::{
        keys::ScanCode,
        plan::{MODIFIER_SETTLE, plan},
    };

    const CTRL: PlanKey = PlanKey::Scan(ScanCode::CONTROL);
    const COPY: PlanKey = PlanKey::Scan(ScanCode::C);

    /// Records accepted strokes; can lose focus at a pause and refuse one
    /// stroke once
    #[derive(Default)]
    struct FakeKeyboard {
        sent: Vec<(PlanKey, bool)>,
        unfocused: bool,
        blur_on_pause: bool,
        refuse: Option<(PlanKey, bool)>,
    }

    impl Keyboard for FakeKeyboard {
        fn send(&mut self, key: PlanKey, down: bool) -> bool {
            if self.refuse == Some((key, down)) {
                self.refuse = None;
                return false;
            }
            self.sent.push((key, down));
            true
        }

        fn pause(&mut self, _duration: Duration) {
            self.unfocused |= self.blur_on_pause;
        }

        fn game_focused(&mut self) -> bool {
            !self.unfocused
        }
    }

    #[test]
    fn a_queued_plan_types_nothing_once_the_game_lost_focus() {
        let mut keyboard = FakeKeyboard {
            unfocused: true,
            ..FakeKeyboard::default()
        };
        let strokes = plan(&Injection::CopyItem, None, &[]);
        assert!(!Executor::default().run(&strokes, &mut keyboard));
        assert_eq!(keyboard.sent, []);
    }

    #[test]
    fn losing_focus_while_modifiers_settle_stops_before_the_copy() {
        let mut keyboard = FakeKeyboard {
            blur_on_pause: true,
            ..FakeKeyboard::default()
        };
        let shift = ScanCode::SHIFT;
        let strokes = plan(&Injection::CopyItem, None, &[shift]);
        assert!(strokes.contains(&Stroke::Wait(MODIFIER_SETTLE)));
        assert!(!Executor::default().run(&strokes, &mut keyboard));
        assert_eq!(keyboard.sent, [(PlanKey::Scan(shift), false)]);
    }

    #[test]
    fn losing_focus_mid_chord_still_releases_the_pressed_keys() {
        let mut keyboard = FakeKeyboard {
            blur_on_pause: true,
            ..FakeKeyboard::default()
        };
        let strokes = [
            Stroke::Down(CTRL),
            Stroke::Down(COPY),
            Stroke::Wait(MODIFIER_SETTLE),
            Stroke::Up(COPY),
        ];
        assert!(!Executor::default().run(&strokes, &mut keyboard));
        assert_eq!(
            keyboard.sent,
            [(CTRL, true), (COPY, true), (COPY, false), (CTRL, false)]
        );
    }

    #[test]
    fn a_refused_modifier_never_leaves_a_bare_letter() {
        let mut keyboard = FakeKeyboard {
            refuse: Some((CTRL, true)),
            ..FakeKeyboard::default()
        };
        let strokes = plan(&Injection::CopyItem, None, &[]);
        assert!(!Executor::default().run(&strokes, &mut keyboard));
        assert_eq!(keyboard.sent, []);
    }

    #[test]
    fn a_failed_release_stays_owned_until_it_succeeds() {
        let mut executor = Executor {
            owned: vec![CTRL, COPY],
        };
        let mut keyboard = FakeKeyboard {
            refuse: Some((CTRL, false)),
            ..FakeKeyboard::default()
        };
        executor.release(&mut keyboard);
        assert_eq!(keyboard.sent, [(COPY, false)]);
        executor.release(&mut keyboard);
        assert_eq!(keyboard.sent, [(COPY, false), (CTRL, false)]);
        assert_eq!(executor.owned, []);
    }
}
