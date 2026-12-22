//! Which hotkey keys the user still holds after an injection released them
//!
//! An injection releases the hotkey's own key while the user may still hold
//! it. Windows then takes the next auto-repeat for a new press, which
//! `MOD_NOREPEAT` no longer filters, and one long press would copy over and
//! over. Each key keeps the time the user really let go, because hotkey
//! messages can be handled newest first: a repeat from before the release
//! must stay a repeat even after a newer press was accepted.

/// How long before a release a press still counts as belonging to it, in
/// message milliseconds
///
/// Bounded so that a release from long ago means nothing once message times
/// wrap around.
const SAME_HOLD: u32 = 60_000;

#[derive(Debug, Clone, Copy)]
struct HeldKey {
    key: u16,
    /// The message time of the user's key-up; `None` while held
    released: Option<u32>,
}

/// The keys of past injections by virtual key, one entry each
#[derive(Debug, Default)]
pub struct HeldKeys {
    keys: Vec<HeldKey>,
}

impl HeldKeys {
    /// Notes that the user holds `key` while an injection releases it
    pub fn hold(&mut self, key: u16) {
        self.keys.retain(|held| held.key != key);
        self.keys.push(HeldKey {
            key,
            released: None,
        });
    }

    /// Notes the user's own key-up at message time `time`
    pub fn release(&mut self, key: u16, time: u32) {
        for held in &mut self.keys {
            if held.key == key && held.released.is_none() {
                held.released = Some(time);
            }
        }
    }

    /// Whether a press of `key` at message time `time` is a held key
    /// repeating rather than a new press
    #[must_use]
    pub fn is_repeat(&self, key: u16, time: u32) -> bool {
        self.keys
            .iter()
            .find(|held| held.key == key)
            .is_some_and(|held| {
                held.released
                    .is_none_or(|released| (1..=SAME_HOLD).contains(&released.wrapping_sub(time)))
            })
    }

    /// Whether any key still waits for the user's key-up
    #[must_use]
    pub fn any_held(&self) -> bool {
        self.keys.iter().any(|held| held.released.is_none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: u16 = 0x41;
    const B: u16 = 0x42;

    #[test]
    fn a_held_key_repeats_until_the_user_lets_go() {
        let mut keys = HeldKeys::default();
        assert!(!keys.is_repeat(A, 100));
        keys.hold(A);
        assert!(keys.is_repeat(A, 200));
        keys.release(A, 300);
        assert!(!keys.is_repeat(A, 400));
        assert!(!keys.any_held());
    }

    #[test]
    fn another_hotkey_never_ends_the_first_keys_hold() {
        let mut keys = HeldKeys::default();
        keys.hold(A);
        keys.hold(B);
        keys.release(B, 200);
        assert!(keys.is_repeat(A, 300));
        assert!(!keys.is_repeat(B, 300));
        assert!(keys.any_held());
    }

    #[test]
    fn an_old_repeat_handled_after_a_newer_press_stays_a_repeat() {
        let mut keys = HeldKeys::default();
        keys.hold(A);
        keys.release(A, 300);
        assert!(!keys.is_repeat(A, 350));
        assert!(keys.is_repeat(A, 250));
    }

    #[test]
    fn message_times_wrap_around() {
        let mut keys = HeldKeys::default();
        keys.hold(A);
        keys.release(A, 5);
        assert!(keys.is_repeat(A, u32::MAX));
        assert!(!keys.is_repeat(A, 10));
        // Weeks later, half the clock away from the old release
        assert!(!keys.is_repeat(A, 0x9000_0000));
    }
}
