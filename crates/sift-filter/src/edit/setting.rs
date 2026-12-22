//! Style properties and the action lines that set them

use crate::{
    edit::style::{AlertSound, Beam, Color, CustomSound, FontSize, MinimapIcon, OFF},
    keyword::Action,
};

/// A style property of a block
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Property {
    TextColor,
    BorderColor,
    BackgroundColor,
    FontSize,
    MinimapIcon,
    Beam,
    /// Alert and custom sounds together
    Sound,
}

impl Property {
    pub(super) const fn actions(self) -> &'static [Action] {
        match self {
            Self::TextColor => &[Action::SetTextColor],
            Self::BorderColor => &[Action::SetBorderColor],
            Self::BackgroundColor => &[Action::SetBackgroundColor],
            Self::FontSize => &[Action::SetFontSize],
            Self::MinimapIcon => &[Action::MinimapIcon],
            Self::Beam => &[Action::PlayEffect],
            Self::Sound => &[
                Action::CustomAlertSound,
                Action::CustomAlertSoundOptional,
                Action::PlayAlertSound,
                Action::PlayAlertSoundPositional,
            ],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Sound {
    Alert(AlertSound),
    Custom(CustomSound),
}

/// A style property and its new value
///
/// For effects, `None` writes the action that turns the effect off, which
/// also silences one that an earlier `Continue` block set.
/// [`Edit::Unset`](crate::Edit::Unset) deletes the line instead and lets the
/// earlier value through.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Setting {
    TextColor(Color),
    BorderColor(Color),
    BackgroundColor(Color),
    FontSize(FontSize),
    MinimapIcon(Option<MinimapIcon>),
    Beam(Option<Beam>),
    Sound(Option<Sound>),
}

/// An action line without its indentation
pub(super) struct ActionLine {
    pub(super) action: Action,
    pub(super) args: String,
}

impl ActionLine {
    fn new(action: Action, args: &impl ToString) -> Self {
        Self {
            action,
            args: args.to_string(),
        }
    }
}

impl Setting {
    /// Actions whose lines the setting replaces
    ///
    /// An optional custom sound keeps the alert sound it falls back to.
    pub(super) const fn replaces(&self) -> &'static [Action] {
        match self {
            Self::TextColor(_) => Property::TextColor.actions(),
            Self::BorderColor(_) => Property::BorderColor.actions(),
            Self::BackgroundColor(_) => Property::BackgroundColor.actions(),
            Self::FontSize(_) => Property::FontSize.actions(),
            Self::MinimapIcon(_) => Property::MinimapIcon.actions(),
            Self::Beam(_) => Property::Beam.actions(),
            Self::Sound(Some(Sound::Custom(sound))) if sound.optional => {
                &[Action::CustomAlertSound, Action::CustomAlertSoundOptional]
            }
            Self::Sound(_) => Property::Sound.actions(),
        }
    }

    /// Lines that set the value
    ///
    /// A custom sound wins over an alert sound even when an earlier
    /// `Continue` block set it. With `mute_custom`, an alert sound or silence
    /// turns it off too.
    pub(super) fn lines(&self, mute_custom: bool) -> Vec<ActionLine> {
        let line = match self {
            Self::TextColor(color) => ActionLine::new(Action::SetTextColor, color),
            Self::BorderColor(color) => ActionLine::new(Action::SetBorderColor, color),
            Self::BackgroundColor(color) => ActionLine::new(Action::SetBackgroundColor, color),
            Self::FontSize(size) => ActionLine::new(Action::SetFontSize, size),
            Self::MinimapIcon(None) => ActionLine::new(Action::MinimapIcon, &MinimapIcon::OFF),
            Self::MinimapIcon(Some(icon)) => ActionLine::new(Action::MinimapIcon, icon),
            Self::Beam(None) => ActionLine::new(Action::PlayEffect, &OFF),
            Self::Beam(Some(beam)) => ActionLine::new(Action::PlayEffect, beam),
            Self::Sound(Some(Sound::Alert(sound))) => {
                let action = if sound.positional {
                    Action::PlayAlertSoundPositional
                } else {
                    Action::PlayAlertSound
                };
                ActionLine::new(action, sound)
            }
            Self::Sound(Some(Sound::Custom(sound))) => {
                let action = if sound.optional {
                    Action::CustomAlertSoundOptional
                } else {
                    Action::CustomAlertSound
                };
                ActionLine::new(action, sound)
            }
            Self::Sound(None) => ActionLine::new(Action::PlayAlertSound, &OFF),
        };
        let mut lines = vec![line];
        if mute_custom && matches!(self, Self::Sound(None | Some(Sound::Alert(_)))) {
            let off = format!("\"{OFF}\"");
            lines.push(ActionLine::new(Action::CustomAlertSound, &off));
        }
        lines
    }
}
