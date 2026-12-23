//! What the tab of one game shows besides the settings themselves

use sift_core::settings::{
    Change, HotkeyAction, HotkeyRefused, NameRefused, PROFILE_NAME_LIMIT, SaveState,
};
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
    /// Take the name as typed, up to the longest one a profile can have
    ///
    /// A full name takes no more keys, rather than lose its end to one in
    /// its middle.
    pub(super) fn type_name(&mut self, typed: &str) {
        let is_full = |name: &str| name.chars().count() >= PROFILE_NAME_LIMIT;
        let longer = typed.chars().count() > PROFILE_NAME_LIMIT;
        if longer && self.naming.as_deref().is_some_and(is_full) {
            return;
        }
        self.naming = Some(typed.chars().take(PROFILE_NAME_LIMIT).collect());
    }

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
            Self::Name(NameRefused::Unusable) => "Choose a name.",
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
    use super::*;

    fn texts(notice: Option<Notice>, save: SaveState) -> Vec<&'static str> {
        let lines = status(notice, save).into_iter();
        lines.map(|(text, _)| text).collect()
    }

    #[test]
    fn a_full_name_takes_no_more_keys() {
        let mut form = Form::default();
        let full = "abcdefghijklmnopqrstuvwx";
        form.type_name(&format!("{full}yz"));
        assert_eq!(form.naming.as_deref(), Some(full), "a long paste is cut");
        form.type_name(&format!("X{full}"));
        assert_eq!(form.naming.as_deref(), Some(full));
        form.type_name("abc");
        assert_eq!(form.naming.as_deref(), Some("abc"));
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
