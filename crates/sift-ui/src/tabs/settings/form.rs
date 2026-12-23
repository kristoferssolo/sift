//! What the tab of one game shows besides the settings themselves

use sift_core::settings::{Change, HotkeyAction, HotkeyRefused, NameRefused, SaveState};
use sift_widgets::theme::TextClass;

/// Controls in use and answers to wait for
#[derive(Debug, Default, PartialEq)]
pub(super) struct Form {
    /// The name of a new profile, as typed
    pub(super) naming: Option<String>,
    /// The action that gets the next key press as its hotkey
    pub(super) binding: Option<HotkeyAction>,
    pub(super) notice: Option<Notice>,
    /// A choice that opens another filter, held back until the user answers
    /// for the unsaved edits of the open one
    pub(super) switch: Option<Change>,
    /// The profile that was scrolled last, and how far
    pub(super) scrolled: Option<(String, f32)>,
}

impl Form {
    /// Where the settings of `profile` start
    pub(super) fn offset(&self, profile: &str) -> f32 {
        let scrolled = self.scrolled.as_ref();
        scrolled
            .filter(|(scrolled, _)| scrolled == profile)
            .map_or(0.0, |(_, offset)| *offset)
    }
}

/// Why nothing changed, or what to do next
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Notice {
    PressKeys,
    Hotkey(HotkeyRefused),
    Name(NameRefused),
}

impl Notice {
    const fn text(self) -> &'static str {
        match self {
            Self::PressKeys => "Press a shortcut or Esc to cancel.",
            Self::Hotkey(HotkeyRefused::Taken(_)) => "That hotkey is already in use.",
            Self::Hotkey(HotkeyRefused::NeedsModifier) => "Add Ctrl or Alt to that key.",
            Self::Hotkey(HotkeyRefused::Reserved) => "The game or the system needs that hotkey.",
            Self::Hotkey(HotkeyRefused::Unnamed) => "That key can’t be a hotkey.",
            Self::Name(NameRefused::Taken) => "Choose a different name.",
            Self::Name(NameRefused::Unusable) => "Use a name of 1 to 24 characters.",
        }
    }

    /// A refusal stands out, as what the user asked for did not happen
    const fn class(self) -> TextClass {
        match self {
            Self::PressKeys => TextClass::Body,
            Self::Hotkey(_) | Self::Name(_) => TextClass::Warning,
        }
    }
}

/// The lines at the bottom: what the last request came to, or whether the
/// changes are saved
///
/// Nothing hides that they are not.
pub(super) fn status(notice: Option<Notice>, save: SaveState) -> Vec<(&'static str, TextClass)> {
    let saved = match save {
        SaveState::Unchanged => ("Changes save immediately", TextClass::Dim),
        SaveState::Saving => ("Saving…", TextClass::Dim),
        SaveState::Saved => ("Saved", TextClass::Dim),
        SaveState::Failed => ("Couldn’t save the last changes", TextClass::Negative),
    };
    match (notice.map(|notice| (notice.text(), notice.class())), save) {
        (Some(notice), SaveState::Failed) => vec![notice, saved],
        (Some(notice), _) => vec![notice],
        (None, _) => vec![saved],
    }
}

#[cfg(test)]
mod tests {
    use sift_core::settings::PROFILE_NAME_LIMIT;

    use super::*;

    fn texts(notice: Option<Notice>, save: SaveState) -> Vec<&'static str> {
        let lines = status(notice, save).into_iter();
        lines.map(|(text, _)| text).collect()
    }

    #[test]
    fn a_refused_name_says_how_long_it_may_be() {
        let text = Notice::Name(NameRefused::Unusable).text();
        assert!(text.contains(&PROFILE_NAME_LIMIT.to_string()), "{text}");
    }

    #[test]
    fn only_a_finished_write_reads_as_saved() {
        let failed = "Couldn’t save the last changes";
        for (save, text) in [
            (SaveState::Unchanged, "Changes save immediately"),
            (SaveState::Saving, "Saving…"),
            (SaveState::Saved, "Saved"),
            (SaveState::Failed, failed),
        ] {
            assert_eq!(texts(None, save), [text]);
        }
        let refused = Some(Notice::Hotkey(HotkeyRefused::Unnamed));
        let notice = "That key can’t be a hotkey.";
        assert_eq!(texts(refused, SaveState::Saved), [notice]);
        assert_eq!(texts(refused, SaveState::Failed), [notice, failed]);
    }
}
