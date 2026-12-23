//! Pressed keys as chords

use iced::keyboard::{
    Key as Pressed, Modifiers as Held,
    key::{Named, Physical},
};
use sift_platform_api::{Chord, Key, Modifiers};

use crate::tabs::settings::Event;

/// What a key press means while the user chooses a hotkey; `None` for a
/// modifier, which waits for its key
pub(super) fn event(key: &Pressed, physical: Physical, held: Held) -> Option<Event> {
    let key = match key {
        Pressed::Named(Named::Escape) => return Some(Event::CancelBind),
        Pressed::Named(named) if is_modifier(*named) => return None,
        Pressed::Named(named) => named_key(*named),
        // The Latin letter of the key where the layout has another script
        character => character
            .to_latin(physical)
            .map(|character| Key::Character(character.to_ascii_lowercase())),
    };
    let modifiers = modifiers(held);
    Some(Event::Pressed(key.map(|key| Chord { modifiers, key })))
}

const fn is_modifier(named: Named) -> bool {
    matches!(
        named,
        Named::Control
            | Named::Shift
            | Named::Alt
            | Named::AltGraph
            | Named::Super
            | Named::Meta
            | Named::Hyper
            | Named::Fn
            | Named::FnLock
            | Named::Symbol
            | Named::SymbolLock
            | Named::CapsLock
            | Named::NumLock
            | Named::ScrollLock
    )
}

fn modifiers(held: Held) -> Modifiers {
    [
        (held.control(), Modifiers::CTRL),
        (held.alt(), Modifiers::ALT),
        (held.shift(), Modifiers::SHIFT),
        (held.logo(), Modifiers::SUPER),
    ]
    .into_iter()
    .filter(|(held, _)| *held)
    .fold(Modifiers::NONE, |all, (_, modifier)| all | modifier)
}

/// `None` for a key no hotkey can have
fn named_key(named: Named) -> Option<Key> {
    const FUNCTION: [Named; 24] = [
        Named::F1,
        Named::F2,
        Named::F3,
        Named::F4,
        Named::F5,
        Named::F6,
        Named::F7,
        Named::F8,
        Named::F9,
        Named::F10,
        Named::F11,
        Named::F12,
        Named::F13,
        Named::F14,
        Named::F15,
        Named::F16,
        Named::F17,
        Named::F18,
        Named::F19,
        Named::F20,
        Named::F21,
        Named::F22,
        Named::F23,
        Named::F24,
    ];
    let key = match named {
        Named::Enter => Key::Enter,
        Named::Space => Key::Space,
        Named::Tab => Key::Tab,
        Named::Backspace => Key::Backspace,
        Named::Delete => Key::Delete,
        Named::Insert => Key::Insert,
        Named::Home => Key::Home,
        Named::End => Key::End,
        Named::PageUp => Key::PageUp,
        Named::PageDown => Key::PageDown,
        Named::ArrowUp => Key::Up,
        Named::ArrowDown => Key::Down,
        Named::ArrowLeft => Key::Left,
        Named::ArrowRight => Key::Right,
        function => {
            let number = (1..).zip(FUNCTION).find(|(_, key)| *key == function)?.0;
            Key::Function(number)
        }
    };
    Some(key)
}

#[cfg(test)]
mod tests {
    use iced::keyboard::key::{Code, NativeCode};

    use super::*;

    const UNKNOWN: Physical = Physical::Unidentified(NativeCode::Unidentified);

    fn chord(text: &str) -> Event {
        Event::Pressed(Some(text.parse().unwrap()))
    }

    #[test]
    fn keys_with_their_modifiers_make_a_chord() {
        let d = Pressed::Character("d".into());
        assert_eq!(event(&d, UNKNOWN, Held::CTRL), Some(chord("Ctrl+D")));
        let all = Held::CTRL | Held::ALT | Held::SHIFT | Held::LOGO;
        assert_eq!(
            event(&d, UNKNOWN, all),
            Some(chord("Ctrl+Super+Alt+Shift+D"))
        );
        let named = |key| event(&Pressed::Named(key), UNKNOWN, Held::ALT);
        assert_eq!(named(Named::F1), Some(chord("Alt+F1")));
        assert_eq!(named(Named::F24), Some(chord("Alt+F24")));
        assert_eq!(named(Named::Space), Some(chord("Alt+Space")));
        assert_eq!(named(Named::MediaPlay), Some(Event::Pressed(None)));
    }

    #[test]
    fn a_modifier_waits_for_its_key_and_escape_cancels() {
        for modifier in [Named::Control, Named::Shift, Named::Alt, Named::Super] {
            let pressed = Pressed::Named(modifier);
            assert_eq!(event(&pressed, UNKNOWN, Held::CTRL), None);
        }
        for held in [Held::empty(), Held::CTRL] {
            let escape = event(&Pressed::Named(Named::Escape), UNKNOWN, held);
            assert_eq!(escape, Some(Event::CancelBind));
        }
    }

    #[test]
    fn other_scripts_give_the_latin_letter_of_the_key() {
        let cyrillic = Pressed::Character("в".into());
        let pressed = event(&cyrillic, Physical::Code(Code::KeyD), Held::CTRL);
        assert_eq!(pressed, Some(chord("Ctrl+D")));
    }
}
