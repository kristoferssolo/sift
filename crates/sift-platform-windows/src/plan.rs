//! The key sequence behind each [`Injection`], as a pure plan
//!
//! The input thread executes a plan with `SendInput` and sleeps for the
//! waits. Planning from a snapshot of the physical modifiers keeps the
//! timing rules testable:
//!
//! - The hotkey's own key goes up first, so a movement key that doubles as
//!   a hotkey does not keep the character walking.
//! - Modifiers the copy shortcut must not carry (Shift and Win always, Alt
//!   for the basic copy) go up, then the plan waits [`MODIFIER_SETTLE`],
//!   because the game ignores a copy that arrives while Shift is still
//!   settling.
//! - Ctrl, and Alt for the advanced copy, are reused when the user already
//!   holds them and pressed otherwise.
//! - The copy key is tapped, the modifiers stay down for [`MODIFIER_HOLD`]
//!   so the game sees the chord, and then only what the plan pressed goes
//!   up again, in reverse order.
use std::time::Duration;

use sift_platform_api::{Chord, Injection, Key};

use crate::keys::{ScanCode, virtual_key};

/// Pause after releasing a held modifier before the copy key goes down
pub const MODIFIER_SETTLE: Duration = Duration::from_millis(30);

/// How long pressed modifiers stay down after the copy key goes up
pub const MODIFIER_HOLD: Duration = Duration::from_millis(10);

/// A key as the plan names it
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlanKey {
    /// A physical key position
    Scan(ScanCode),
    /// A virtual key the executor maps to its scan code with the active
    /// layout, used for the hotkey's own key
    Virtual(u16),
    /// One UTF-16 unit typed as text
    Unicode(u16),
}

/// One step of a plan
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stroke {
    Down(PlanKey),
    Up(PlanKey),
    Wait(Duration),
}

/// The strokes that type `injection`
///
/// `trigger` is the chord of the hotkey press that pays for the injection,
/// when the backend delivered it. `held` names each modifier key the user
/// physically holds, left and right apart, because only the held key's own
/// scan code releases it.
#[must_use]
pub fn plan(injection: &Injection, trigger: Option<Chord>, held: &[ScanCode]) -> Vec<Stroke> {
    let mut strokes = Vec::new();
    if let Some(key) = trigger.and_then(|chord| trigger_key(chord.key)) {
        strokes.push(Stroke::Up(key));
    }
    match injection {
        Injection::CopyItem => copy(&mut strokes, held, false),
        Injection::CopyItemAdvanced => copy(&mut strokes, held, true),
        Injection::ChatText(text) => chat(&mut strokes, held, text),
    }
    strokes
}

/// The hotkey's own key, when it has a virtual key
fn trigger_key(key: Key) -> Option<PlanKey> {
    virtual_key(key).map(PlanKey::Virtual)
}

const CTRL: PlanKey = PlanKey::Scan(ScanCode::CONTROL);
const ALT: PlanKey = PlanKey::Scan(ScanCode::ALT);
const COPY: PlanKey = PlanKey::Scan(ScanCode::C);
const ENTER: PlanKey = PlanKey::Scan(ScanCode::ENTER);

const CTRL_KEYS: [ScanCode; 2] = [ScanCode::CONTROL, ScanCode::RIGHT_CONTROL];
const ALT_KEYS: [ScanCode; 2] = [ScanCode::ALT, ScanCode::RIGHT_ALT];

fn copy(strokes: &mut Vec<Stroke>, held: &[ScanCode], advanced: bool) {
    release(strokes, held, |key| {
        !(CTRL_KEYS.contains(&key) || (advanced && ALT_KEYS.contains(&key)))
    });
    // Releasing AltGr also releases the left Ctrl Windows pairs with it
    let alt_gr_released = !advanced && held.contains(&ScanCode::RIGHT_ALT);
    let ctrl_held = !alt_gr_released && held.iter().any(|key| CTRL_KEYS.contains(key));
    let alt_held = held.iter().any(|key| ALT_KEYS.contains(key));
    let wanted = [(!ctrl_held, CTRL), (advanced && !alt_held, ALT)];
    let pressed: Vec<PlanKey> = wanted
        .into_iter()
        .filter_map(|(press, key)| press.then_some(key))
        .collect();
    strokes.extend(pressed.iter().copied().map(Stroke::Down));
    strokes.extend([
        Stroke::Down(COPY),
        Stroke::Up(COPY),
        Stroke::Wait(MODIFIER_HOLD),
    ]);
    strokes.extend(pressed.iter().rev().copied().map(Stroke::Up));
}

fn chat(strokes: &mut Vec<Stroke>, held: &[ScanCode], text: &str) {
    release(strokes, held, |_| true);
    strokes.extend([Stroke::Down(ENTER), Stroke::Up(ENTER)]);
    for unit in text.encode_utf16() {
        let key = PlanKey::Unicode(unit);
        strokes.extend([Stroke::Down(key), Stroke::Up(key)]);
    }
    strokes.extend([Stroke::Down(ENTER), Stroke::Up(ENTER)]);
}

/// Releases the held modifiers that are `unwanted`, then waits for the game
/// to see it when any went up
fn release(strokes: &mut Vec<Stroke>, held: &[ScanCode], unwanted: impl Fn(ScanCode) -> bool) {
    let before = strokes.len();
    strokes.extend(
        held.iter()
            .filter(|key| unwanted(**key))
            .map(|key| Stroke::Up(PlanKey::Scan(*key))),
    );
    if strokes.len() > before {
        strokes.push(Stroke::Wait(MODIFIER_SETTLE));
    }
}

#[cfg(test)]
mod tests {
    use sift_platform_api::Modifiers;

    use super::*;

    const fn chord(modifiers: Modifiers, key: char) -> Chord {
        Chord {
            modifiers,
            key: Key::Character(key),
        }
    }

    const D: PlanKey = PlanKey::Virtual(0x44);

    #[test]
    fn a_basic_copy_presses_ctrl_taps_c_and_releases_only_ctrl() {
        let strokes = plan(&Injection::CopyItem, Some(chord(Modifiers::NONE, 'd')), &[]);
        assert_eq!(
            strokes,
            [
                Stroke::Up(D),
                Stroke::Down(CTRL),
                Stroke::Down(COPY),
                Stroke::Up(COPY),
                Stroke::Wait(MODIFIER_HOLD),
                Stroke::Up(CTRL),
            ]
        );
    }

    #[test]
    fn held_ctrl_is_reused_and_never_released() {
        let held = &[ScanCode::CONTROL];
        let strokes = plan(
            &Injection::CopyItem,
            Some(chord(Modifiers::CTRL, 'd')),
            held,
        );
        assert_eq!(
            strokes,
            [
                Stroke::Up(D),
                Stroke::Down(COPY),
                Stroke::Up(COPY),
                Stroke::Wait(MODIFIER_HOLD),
            ]
        );
    }

    #[test]
    fn held_shift_goes_up_and_settles_before_the_copy() {
        let held = &[ScanCode::SHIFT];
        let strokes = plan(&Injection::CopyItemAdvanced, None, held);
        assert_eq!(
            strokes,
            [
                Stroke::Up(PlanKey::Scan(ScanCode::SHIFT)),
                Stroke::Wait(MODIFIER_SETTLE),
                Stroke::Down(CTRL),
                Stroke::Down(ALT),
                Stroke::Down(COPY),
                Stroke::Up(COPY),
                Stroke::Wait(MODIFIER_HOLD),
                Stroke::Up(ALT),
                Stroke::Up(CTRL),
            ]
        );
    }

    #[test]
    fn a_basic_copy_drops_a_held_alt_and_an_advanced_copy_reuses_it() {
        let held = &[ScanCode::ALT];
        let basic = plan(&Injection::CopyItem, None, held);
        assert_eq!(basic.first(), Some(&Stroke::Up(ALT)));
        let advanced = plan(&Injection::CopyItemAdvanced, None, held);
        assert!(!advanced.contains(&Stroke::Down(ALT)));
        assert!(!advanced.contains(&Stroke::Up(ALT)));
    }

    #[test]
    fn chat_opens_types_each_unit_and_sends_one_line() {
        let held = &[ScanCode::CONTROL];
        let strokes = plan(&Injection::ChatText("hi".into()), None, held);
        let h = PlanKey::Unicode(u16::from(b'h'));
        let i = PlanKey::Unicode(u16::from(b'i'));
        assert_eq!(
            strokes,
            [
                Stroke::Up(CTRL),
                Stroke::Wait(MODIFIER_SETTLE),
                Stroke::Down(ENTER),
                Stroke::Up(ENTER),
                Stroke::Down(h),
                Stroke::Up(h),
                Stroke::Down(i),
                Stroke::Up(i),
                Stroke::Down(ENTER),
                Stroke::Up(ENTER),
            ]
        );
    }

    #[test]
    fn right_hand_modifiers_go_up_by_their_own_scan_codes() {
        let right_shift = plan(&Injection::CopyItem, None, &[ScanCode::RIGHT_SHIFT]);
        assert_eq!(
            right_shift.first(),
            Some(&Stroke::Up(PlanKey::Scan(ScanCode::RIGHT_SHIFT)))
        );
        let held = [ScanCode::RIGHT_CONTROL, ScanCode::RIGHT_ALT];
        let chat = plan(&Injection::ChatText(String::new()), None, &held);
        assert_eq!(
            chat.get(..2),
            Some(&held.map(|key| Stroke::Up(PlanKey::Scan(key)))[..])
        );
    }

    #[test]
    fn a_held_win_key_goes_up_and_settles_before_anything_is_typed() {
        for key in [ScanCode::WIN, ScanCode::RIGHT_WIN] {
            for injection in [
                Injection::CopyItem,
                Injection::CopyItemAdvanced,
                Injection::ChatText("hi".into()),
            ] {
                let strokes = plan(&injection, None, &[key]);
                assert_eq!(
                    strokes.get(..2),
                    Some(
                        &[
                            Stroke::Up(PlanKey::Scan(key)),
                            Stroke::Wait(MODIFIER_SETTLE)
                        ][..]
                    ),
                    "{injection:?}"
                );
            }
        }
    }

    #[test]
    fn a_basic_copy_presses_ctrl_again_after_releasing_alt_gr() {
        let alt_gr = [ScanCode::CONTROL, ScanCode::RIGHT_ALT];
        let basic = plan(&Injection::CopyItem, None, &alt_gr);
        assert_eq!(
            basic.first(),
            Some(&Stroke::Up(PlanKey::Scan(ScanCode::RIGHT_ALT)))
        );
        assert!(basic.contains(&Stroke::Down(CTRL)));
        let advanced = plan(&Injection::CopyItemAdvanced, None, &alt_gr);
        assert_eq!(advanced.first(), Some(&Stroke::Down(COPY)));
    }
}
