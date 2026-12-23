//! Chords as text, such as `Ctrl + Shift + D`, for settings files and views
use std::{
    fmt::{self, Display, Formatter},
    str::FromStr,
};

use thiserror::Error;

use crate::input::{Chord, Key, Modifiers};

/// The name of the Windows, Command or Super key on this system
const SUPER: &str = if cfg!(windows) {
    "Win"
} else if cfg!(target_os = "macos") {
    "Cmd"
} else {
    "Super"
};

/// Every modifier in the order it shows
const MODIFIERS: [(Modifiers, &str); 4] = [
    (Modifiers::CTRL, "Ctrl"),
    (Modifiers::SUPER, SUPER),
    (Modifiers::ALT, "Alt"),
    (Modifiers::SHIFT, "Shift"),
];

/// Keys with a name instead of a character or number
const NAMED: [(Key, &str); 16] = [
    (Key::Escape, "Esc"),
    (Key::Enter, "Enter"),
    (Key::Space, "Space"),
    (Key::Tab, "Tab"),
    (Key::Backspace, "Backspace"),
    (Key::Delete, "Delete"),
    (Key::Insert, "Insert"),
    (Key::Home, "Home"),
    (Key::End, "End"),
    (Key::PageUp, "PageUp"),
    (Key::PageDown, "PageDown"),
    (Key::Up, "Up"),
    (Key::Down, "Down"),
    (Key::Left, "Left"),
    (Key::Right, "Right"),
    // Not a name, but it would read as a separator
    (Key::Character('+'), "Plus"),
];

/// The text names no chord
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("expected modifiers and a key, such as Ctrl + D")]
pub struct UnknownChord;

impl Display for Key {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        if let Some((_, name)) = NAMED.iter().find(|(key, _)| key == self) {
            return f.write_str(name);
        }
        match self {
            Self::Character(character) => write!(f, "{}", character.to_uppercase()),
            Self::Function(number) => write!(f, "F{number}"),
            other => write!(f, "{other:?}"),
        }
    }
}

impl FromStr for Key {
    type Err = UnknownChord;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let named = NAMED
            .iter()
            .find(|(_, name)| name.eq_ignore_ascii_case(text));
        if let Some((key, _)) = named {
            return Ok(*key);
        }
        let mut characters = text.chars();
        match (characters.next(), characters.as_str()) {
            (Some(character), "") if character.is_ascii_graphic() => {
                Ok(Self::Character(character.to_ascii_lowercase()))
            }
            (Some('F' | 'f'), number) => match number.parse() {
                Ok(number @ 1..=24) => Ok(Self::Function(number)),
                _ => Err(UnknownChord),
            },
            _ => Err(UnknownChord),
        }
    }
}

impl Display for Chord {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        for (modifier, name) in MODIFIERS {
            if self.modifiers.contains(modifier) {
                write!(f, "{name} + ")?;
            }
        }
        self.key.fmt(f)
    }
}

/// Reads what [`Display`] writes, in any case and order, with or without
/// spaces; the names of the Super key on every system mean the same key
impl FromStr for Chord {
    type Err = UnknownChord;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut parts = text.rsplit('+').map(str::trim);
        let key = parts.next().ok_or(UnknownChord)?.parse()?;
        let modifiers = parts.try_fold(Modifiers::NONE, |modifiers, name| {
            modifier(name).map(|modifier| modifiers | modifier)
        })?;
        Ok(Self { modifiers, key })
    }
}

fn modifier(name: &str) -> Result<Modifiers, UnknownChord> {
    match name.to_ascii_lowercase().as_str() {
        "ctrl" => Ok(Modifiers::CTRL),
        "alt" => Ok(Modifiers::ALT),
        "shift" => Ok(Modifiers::SHIFT),
        "super" | "win" | "cmd" => Ok(Modifiers::SUPER),
        _ => Err(UnknownChord),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn chord(modifiers: Modifiers, key: Key) -> Chord {
        Chord { modifiers, key }
    }

    #[test]
    fn chords_read_back_what_they_write() {
        let all = Modifiers::CTRL | Modifiers::ALT | Modifiers::SHIFT | Modifiers::SUPER;
        let named = NAMED.iter().map(|(key, _)| *key);
        let keys = named.chain([
            Key::Character('d'),
            Key::Character('7'),
            Key::Character('-'),
            Key::Function(1),
            Key::Function(24),
        ]);
        for key in keys {
            for modifiers in [Modifiers::NONE, Modifiers::CTRL, all] {
                let chord = chord(modifiers, key);
                assert_eq!(chord.to_string().parse(), Ok(chord), "{chord}");
            }
        }
    }

    #[test]
    fn chords_read_as_people_write_them() {
        let expected = chord(Modifiers::CTRL | Modifiers::ALT, Key::Character('d'));
        assert_eq!(expected.to_string(), "Ctrl + Alt + D");
        for text in ["Ctrl+Alt+D", "alt + ctrl + d", " CTRL +ALT+ D "] {
            assert_eq!(text.parse(), Ok(expected), "{text}");
        }
        for name in ["Super", "Win", "Cmd"] {
            let expected = chord(Modifiers::SUPER, Key::Function(5));
            assert_eq!(format!("{name}+F5").parse(), Ok(expected));
        }
    }

    #[test]
    fn text_without_exactly_one_key_is_no_chord() {
        for text in ["", "Ctrl", "Ctrl +", "D + Ctrl", "A + B", "F0", "F25", "ä"] {
            assert_eq!(text.parse::<Chord>(), Err(UnknownChord), "{text}");
        }
    }
}
