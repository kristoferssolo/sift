//! The key combinations that open Sift's tabs, and which ones it refuses

use serde::{Deserialize, Serialize};
use sift_platform_api::{Chord, HotkeyBinding, HotkeyId, Key, Modifiers};
use thiserror::Error;
use toml::Table;

/// Something a hotkey does
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HotkeyAction {
    PriceCheck,
    FilterEditor,
    Regex,
    History,
}

impl HotkeyAction {
    pub const ALL: [Self; 4] = [
        Self::PriceCheck,
        Self::FilterEditor,
        Self::Regex,
        Self::History,
    ];

    /// The id this action has in a [`HotkeyBinding`]
    #[must_use]
    pub const fn id(self) -> HotkeyId {
        HotkeyId(match self {
            Self::PriceCheck => 0,
            Self::FilterEditor => 1,
            Self::Regex => 2,
            Self::History => 3,
        })
    }

    /// The action of a press that names `id`
    #[must_use]
    pub fn of(id: HotkeyId) -> Option<Self> {
        Self::ALL.into_iter().find(|action| action.id() == id)
    }
}

/// One profile's hotkeys
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkeys {
    #[serde(with = "text")]
    price_check: Chord,
    #[serde(with = "text")]
    filter_editor: Chord,
    #[serde(with = "text")]
    regex: Chord,
    #[serde(with = "text")]
    history: Chord,
    /// Keys this version does not know
    #[serde(flatten)]
    rest: Table,
}

impl Default for Hotkeys {
    fn default() -> Self {
        let letter = |modifiers, character| Chord {
            modifiers,
            key: Key::Character(character),
        };
        Self {
            price_check: letter(Modifiers::CTRL, 'd'),
            // Ctrl + F searches the stash in both games
            filter_editor: letter(Modifiers::ALT, 'f'),
            regex: letter(Modifiers::ALT, 'r'),
            history: letter(Modifiers::ALT, 'h'),
            rest: Table::new(),
        }
    }
}

/// Why a chord cannot be a hotkey
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum HotkeyRefused {
    #[error("the hotkey already belongs to {0:?}")]
    Taken(HotkeyAction),
    /// The game or its chat needs the key by itself
    #[error("the key needs Ctrl or Alt")]
    NeedsModifier,
    /// The game or the system uses the chord
    #[error("the game or the system uses the hotkey")]
    Reserved,
    /// Not a key of a US layout, so the settings file has no name for it
    #[error("the key has no name")]
    Unnamed,
}

impl Hotkeys {
    #[must_use]
    pub const fn get(&self, action: HotkeyAction) -> Chord {
        match action {
            HotkeyAction::PriceCheck => self.price_check,
            HotkeyAction::FilterEditor => self.filter_editor,
            HotkeyAction::Regex => self.regex,
            HotkeyAction::History => self.history,
        }
    }

    /// Give `action` the hotkey `chord`
    ///
    /// # Errors
    ///
    /// Returns [`HotkeyRefused`] and changes nothing when another action has
    /// the chord or it would break normal play.
    pub fn set(&mut self, action: HotkeyAction, chord: Chord) -> Result<(), HotkeyRefused> {
        self.check(action, chord)?;
        let slot = match action {
            HotkeyAction::PriceCheck => &mut self.price_check,
            HotkeyAction::FilterEditor => &mut self.filter_editor,
            HotkeyAction::Regex => &mut self.regex,
            HotkeyAction::History => &mut self.history,
        };
        *slot = chord;
        Ok(())
    }

    /// Whether [`Self::set`] would take `chord`
    ///
    /// # Errors
    ///
    /// Returns the reason why not.
    pub fn check(&self, action: HotkeyAction, chord: Chord) -> Result<(), HotkeyRefused> {
        playable(chord)?;
        if chord.to_string().parse() != Ok(chord) {
            return Err(HotkeyRefused::Unnamed);
        }
        HotkeyAction::ALL
            .into_iter()
            .find(|other| *other != action && self.get(*other) == chord)
            .map_or(Ok(()), |other| Err(HotkeyRefused::Taken(other)))
    }

    /// What to register with the system
    ///
    /// A settings file edited by hand can hold chords that [`Self::set`]
    /// refuses. Those are left out, as is the later one of two equal chords.
    #[must_use]
    pub fn bindings(&self) -> Vec<HotkeyBinding> {
        let mut bindings = Vec::<HotkeyBinding>::new();
        for action in HotkeyAction::ALL {
            let chord = self.get(action);
            let bound = bindings.iter().any(|binding| binding.chord == chord);
            if playable(chord).is_ok() && !bound {
                let id = action.id();
                bindings.push(HotkeyBinding { id, chord });
            }
        }
        bindings
    }
}

/// Refuse chords that play itself needs
///
/// A hotkey takes its chord away from the game. Keys that type, move or use
/// skills therefore need Ctrl, Alt or Super with them; only function keys
/// work alone.
const fn playable(Chord { modifiers, key }: Chord) -> Result<(), HotkeyRefused> {
    const CTRL_ALT: Modifiers = Modifiers::CTRL.with(Modifiers::ALT);
    const ALT_SHIFT: Modifiers = Modifiers::ALT.with(Modifiers::SHIFT);
    const CTRL_SHIFT: Modifiers = Modifiers::CTRL.with(Modifiers::SHIFT);
    match (modifiers, key) {
        // Closes and cancels, in the game and in Sift
        (_, Key::Escape)
        // The game's copy shortcuts, which a price check sends
        | (Modifiers::CTRL | CTRL_ALT, Key::Character('c'))
        // Searches the stash
        | (Modifiers::CTRL, Key::Character('f'))
        // The game answers the last whisper, and toggles full screen
        | (Modifiers::CTRL | CTRL_SHIFT | Modifiers::ALT, Key::Enter)
        // Switches and closes windows
        | (Modifiers::ALT | ALT_SHIFT, Key::Tab)
        | (Modifiers::ALT, Key::Function(4))
        | (CTRL_ALT, Key::Delete) => Err(HotkeyRefused::Reserved),
        (_, Key::Function(_)) => Ok(()),
        (Modifiers::NONE | Modifiers::SHIFT, _) => Err(HotkeyRefused::NeedsModifier),
        _ => Ok(()),
    }
}

/// Chords as `Ctrl + D`
mod text {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    use sift_platform_api::Chord;

    pub(super) fn serialize<S: Serializer>(
        chord: &Chord,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.collect_str(chord)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Chord, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(D::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(text: &str) -> Chord {
        text.parse().unwrap()
    }

    #[test]
    fn the_defaults_are_all_usable() {
        let hotkeys = Hotkeys::default();
        for action in HotkeyAction::ALL {
            assert_eq!(hotkeys.check(action, hotkeys.get(action)), Ok(()));
            assert_eq!(HotkeyAction::of(action.id()), Some(action));
        }
        assert_eq!(hotkeys.bindings().len(), 4);
        assert_eq!(HotkeyAction::of(HotkeyId(9)), None);
    }

    #[test]
    fn a_chord_belongs_to_one_action() {
        let mut hotkeys = Hotkeys::default();
        let taken = hotkeys.set(HotkeyAction::Regex, chord("Ctrl+D"));
        let owner = HotkeyAction::PriceCheck;
        assert_eq!(taken, Err(HotkeyRefused::Taken(owner)));
        assert_eq!(hotkeys, Hotkeys::default());
        assert_eq!(hotkeys.set(owner, chord("Ctrl+E")), Ok(()));
        assert_eq!(
            hotkeys.set(HotkeyAction::Regex, chord("Ctrl+D")),
            Ok(()),
            "free now"
        );
    }

    #[test]
    fn chords_that_break_play_are_refused() {
        let hotkeys = Hotkeys::default();
        let check = |text| hotkeys.check(HotkeyAction::Regex, chord(text));
        for text in ["Q", "Shift+Q", "1", "Space", "Tab", "Enter", "Shift+Up"] {
            assert_eq!(check(text), Err(HotkeyRefused::NeedsModifier), "{text}");
        }
        for text in [
            "Esc",
            "Ctrl+Esc",
            "Ctrl+C",
            "Ctrl+Alt+C",
            "Ctrl+F",
            "Ctrl+Enter",
            "Alt+Enter",
            "Alt+Tab",
            "Alt+F4",
        ] {
            assert_eq!(check(text), Err(HotkeyRefused::Reserved), "{text}");
        }
        for text in ["F4", "Shift+F2", "Ctrl+Space", "Super+Q", "Ctrl+Shift+C"] {
            assert_eq!(check(text), Ok(()), "{text}");
        }
    }

    #[test]
    fn a_key_the_file_could_not_read_back_is_refused() {
        let mut hotkeys = Hotkeys::default();
        for key in [
            Key::Character('ä'),
            Key::Character('й'),
            Key::Character('ß'),
            Key::Character(' '),
            Key::Function(0),
            Key::Function(25),
        ] {
            let modifiers = Modifiers::CTRL;
            let refused = hotkeys.set(HotkeyAction::Regex, Chord { modifiers, key });
            assert_eq!(refused, Err(HotkeyRefused::Unnamed), "{key}");
        }
        assert_eq!(hotkeys, Hotkeys::default());
    }

    #[test]
    fn bindings_leave_out_what_a_hand_edited_file_gets_wrong() {
        let hotkeys: Hotkeys =
            toml::from_str("price_check = 'q'\nregex = 'F6'\nhistory = 'F6'").unwrap();
        let bindings = hotkeys.bindings();
        let ids: Vec<_> = bindings.iter().map(|binding| binding.id).collect();
        assert_eq!(
            ids,
            [HotkeyAction::FilterEditor.id(), HotkeyAction::Regex.id()]
        );
    }
}
