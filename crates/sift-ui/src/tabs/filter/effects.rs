//! What the effect pick lists offer and what a pick sets

use sift_filter::{
    AlertSound, Beam, EffectColor, IconShape, IconSize, LabelStyle, MinimapIcon, Setting, Sound,
    SoundId,
};

use crate::tabs::{filter::wording::words, parts::Choice};

/// One effect: its choices, the current one, and nothing for "off"
pub(super) struct Effect {
    pub(super) label: &'static str,
    pub(super) choices: Vec<Choice<Setting>>,
    pub(super) current: Setting,
}

/// The effects of `style`, each choice keeping what the lists do not show,
/// such as an icon's size and a sound's volume
pub(super) fn effects(style: &LabelStyle) -> [Effect; 3] {
    [icon(style), beam(style), sound(style)]
}

fn choice(label: impl Into<String>, value: Setting) -> Choice<Setting> {
    Choice {
        value,
        label: label.into(),
    }
}

fn icon(style: &LabelStyle) -> Effect {
    let start = style.minimap_icon.unwrap_or_else(|| MinimapIcon {
        size: IconSize::Medium,
        color: style.beam.map_or(EffectColor::White, |beam| beam.color),
        shape: IconShape::Circle,
    });
    let shapes = IconShape::ALL.iter().map(|&shape| {
        let icon = MinimapIcon { shape, ..start };
        choice(words(shape.name()), Setting::MinimapIcon(Some(icon)))
    });
    Effect {
        label: "Minimap icon",
        choices: shapes
            .chain([choice("Off", Setting::MinimapIcon(None))])
            .collect(),
        current: Setting::MinimapIcon(style.minimap_icon),
    }
}

fn beam(style: &LabelStyle) -> Effect {
    let temporary = style.beam.is_some_and(|beam| beam.temporary);
    let colors = EffectColor::ALL.iter().map(|&color| {
        let beam = Beam { color, temporary };
        choice(color.name(), Setting::Beam(Some(beam)))
    });
    Effect {
        label: "Beam",
        choices: colors.chain([choice("Off", Setting::Beam(None))]).collect(),
        current: Setting::Beam(style.beam),
    }
}

/// The built-in sounds, and the rule's own file while it has one
fn sound(style: &LabelStyle) -> Effect {
    let custom = style.custom_sound.clone().map(Sound::Custom);
    let file = style.custom_sound.as_ref().map(|sound| {
        let path = sound.file.as_str();
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        choice(name, Setting::Sound(custom.clone()))
    });
    let alert = |id| AlertSound {
        id,
        volume: style.alert_sound.and_then(|sound| sound.volume),
        positional: style.alert_sound.is_some_and(|sound| sound.positional),
    };
    let built_in = (1..=16).filter_map(|id| SoundId::new(id).ok()).map(|id| {
        choice(
            format!("Sound {id}"),
            Setting::Sound(Some(Sound::Alert(alert(id)))),
        )
    });
    Effect {
        label: "Sound",
        choices: file
            .into_iter()
            .chain(built_in)
            .chain([choice("Off", Setting::Sound(None))])
            .collect(),
        current: Setting::Sound(custom.or_else(|| style.alert_sound.map(Sound::Alert))),
    }
}

#[cfg(test)]
mod tests {
    use sift_filter::{Document, Volume};
    use sift_game::Game;

    use super::*;

    fn effects_of(actions: &str) -> [Effect; 3] {
        let document = Document::parse(format!("Show\n{actions}"), Game::Poe1);
        effects(&document.blocks().next().unwrap().label())
    }

    /// The label of the current choice
    fn current(effect: &Effect) -> &str {
        let mut choices = effect.choices.iter();
        let choice = choices.find(|choice| choice.value == effect.current);
        &choice.expect("the current value is on offer").label
    }

    #[test]
    fn every_current_value_is_on_offer() {
        let labels = |actions| {
            effects_of(actions)
                .each_ref()
                .map(|e| current(e).to_owned())
        };
        assert_eq!(labels(""), ["Off", "Off", "Off"]);
        assert_eq!(
            labels("MinimapIcon 0 Red UpsideDownHouse\nPlayEffect Blue Temp\nPlayAlertSound 6 300"),
            ["Upside down house", "Blue", "Sound 6"]
        );
        let custom = labels("PlayAlertSound 1\nCustomAlertSound \"sounds\\drop.mp3\" 200");
        assert_eq!(custom[2], "drop.mp3");
    }

    #[test]
    fn a_pick_keeps_what_the_lists_do_not_show() {
        let [icon, beam, sound] = effects_of(
            "MinimapIcon 0 Red Star\nPlayEffect Blue Temp\nPlayAlertSoundPositional 6 300",
        );
        for choice in &icon.choices {
            if let Setting::MinimapIcon(Some(icon)) = &choice.value {
                assert_eq!((icon.size, icon.color), (IconSize::Large, EffectColor::Red));
            }
        }
        for choice in &beam.choices {
            assert!(!matches!(&choice.value, Setting::Beam(Some(beam)) if !beam.temporary));
        }
        for choice in &sound.choices {
            if let Setting::Sound(Some(Sound::Alert(sound))) = &choice.value {
                assert!(sound.positional);
                assert_eq!(sound.volume.map(Volume::get), Some(300));
            }
        }
    }
}
