//! What the user chooses for one game, kept once per profile

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sift_pricing::LeagueChoice;
use thiserror::Error;
use toml::Table;

use crate::settings::Hotkeys;

/// Longest profile name, in characters
pub const PROFILE_NAME_LIMIT: usize = 24;

/// One game's profiles and what they share
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameSettings {
    /// Name of the profile in use
    #[serde(skip_serializing_if = "Option::is_none")]
    active: Option<String>,
    /// Where the user dragged the window to
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<Position>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) profiles: Vec<Profile>,
    /// Keys this version does not know
    #[serde(flatten)]
    rest: Table,
}

/// The keys of [`GameSettings`]
pub(super) const GAME_KEYS: [&str; 3] = ["active", "position", "profiles"];

/// The window's top left corner in logical pixels from the game's
///
/// The monitor or resolution it was saved on may be gone, so it goes through
/// [`sift_platform_api::keep_visible`] before use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Position {
    pub x: i32,
    pub y: i32,
}

/// The choices for one setup of one game
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    name: String,
    #[serde(default)]
    pub sellers: Sellers,
    #[serde(default)]
    pub currency: Currency,
    #[serde(default)]
    pub size: OverlaySize,
    /// The loot filter in use
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<PathBuf>,
    #[serde(default)]
    pub league: LeagueChoice,
    #[serde(default)]
    pub hotkeys: Hotkeys,
    /// Keys this version does not know
    #[serde(flatten)]
    rest: Table,
}

/// Whose listings a search finds
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sellers {
    /// Those who can trade now
    #[default]
    Online,
    All,
}

/// The currency of estimated prices
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Currency {
    /// Chaos orbs in Path of Exile and exalted orbs in Path of Exile 2
    Base,
    /// Divine orbs, and the base currency for less than one
    #[default]
    Divine,
}

/// The window's size in percent
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "u16", into = "u16")]
pub struct OverlaySize(u16);

impl OverlaySize {
    /// The sizes on offer
    pub const ALL: [Self; 6] = [
        Self(75),
        Self(90),
        Self(100),
        Self(110),
        Self(125),
        Self(150),
    ];

    #[must_use]
    pub const fn percent(self) -> u16 {
        self.0
    }
}

impl Default for OverlaySize {
    fn default() -> Self {
        Self(100)
    }
}

/// Keeps a size from a file edited by hand usable
impl From<u16> for OverlaySize {
    fn from(percent: u16) -> Self {
        Self(percent.clamp(50, 200))
    }
}

impl From<OverlaySize> for u16 {
    fn from(size: OverlaySize) -> Self {
        size.0
    }
}

/// Why a profile cannot have a name
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum NameRefused {
    #[error("a profile needs a name of at most {PROFILE_NAME_LIMIT} characters")]
    Unusable,
    #[error("another profile has this name")]
    Taken,
}

impl NameRefused {
    /// The name a new profile gets when the user types `name` while others
    /// have the names `taken`
    ///
    /// # Errors
    ///
    /// Returns why it cannot have it.
    pub fn check<'n, 't>(
        name: &'n str,
        mut taken: impl Iterator<Item = &'t str>,
    ) -> Result<&'n str, Self> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > PROFILE_NAME_LIMIT {
            return Err(Self::Unusable);
        }
        let lower = name.to_lowercase();
        if taken.any(|other| other.to_lowercase() == lower) {
            return Err(Self::Taken);
        }
        Ok(name)
    }
}

impl Profile {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl GameSettings {
    #[must_use]
    pub fn profiles(&self) -> &[Profile] {
        &self.profiles
    }

    pub fn profiles_mut(&mut self) -> &mut [Profile] {
        &mut self.profiles
    }

    /// The profile in use, or the first one when that is gone; `None`
    /// without profiles
    #[must_use]
    pub fn active(&self) -> Option<&Profile> {
        self.profiles.get(self.active_index())
    }

    pub fn active_mut(&mut self) -> Option<&mut Profile> {
        let index = self.active_index();
        self.profiles.get_mut(index)
    }

    fn active_index(&self) -> usize {
        let is_active = |profile: &Profile| Some(&profile.name) == self.active.as_ref();
        self.profiles.iter().position(is_active).unwrap_or_default()
    }

    /// Use the profile with this name; returns whether there is one
    pub fn select(&mut self, name: &str) -> bool {
        let known = self.profiles.iter().any(|profile| profile.name == name);
        if known {
            self.active = Some(name.to_owned());
        }
        known
    }

    /// Add a profile and use it
    ///
    /// It starts with the choices of the profile in use, so that the user
    /// only changes what differs.
    ///
    /// # Errors
    ///
    /// Returns [`NameRefused`] and changes nothing for an empty, long or
    /// taken name.
    pub fn create(&mut self, name: &str) -> Result<(), NameRefused> {
        let name = NameRefused::check(name, self.profiles.iter().map(Profile::name))?;
        let choices = self.active().cloned().unwrap_or_default();
        self.profiles.push(Profile {
            name: name.to_owned(),
            ..choices
        });
        self.active = Some(name.to_owned());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(settings: &GameSettings) -> Vec<&str> {
        settings.profiles().iter().map(Profile::name).collect()
    }

    #[test]
    fn a_new_profile_starts_from_the_one_in_use() {
        let mut settings = GameSettings::default();
        assert_eq!(settings.active(), None);
        settings.create(" Mapping ").unwrap();
        settings.active_mut().unwrap().sellers = Sellers::All;
        settings.create("Hardcore").unwrap();
        assert_eq!(names(&settings), ["Mapping", "Hardcore"]);
        let active = settings.active().unwrap();
        assert_eq!((active.name(), active.sellers), ("Hardcore", Sellers::All));
        assert!(settings.select("Mapping"));
        assert_eq!(settings.active().unwrap().name(), "Mapping");
    }

    #[test]
    fn unusable_names_change_nothing() {
        let mut settings = GameSettings::default();
        settings.create("Mapping").unwrap();
        let before = settings.clone();
        let long = "x".repeat(PROFILE_NAME_LIMIT + 1);
        for (name, refused) in [
            ("  ", NameRefused::Unusable),
            (long.as_str(), NameRefused::Unusable),
            ("mapping", NameRefused::Taken),
        ] {
            assert_eq!(settings.create(name), Err(refused));
        }
        assert!(!settings.select("Hardcore"));
        assert_eq!(settings, before);
    }

    #[test]
    fn a_missing_active_profile_falls_back_to_the_first() {
        let raw = "active = 'Gone'\n[[profiles]]\nname = 'A'\n[[profiles]]\nname = 'B'";
        let mut settings: GameSettings = toml::from_str(raw).unwrap();
        assert_eq!(settings.active().unwrap().name(), "A");
        settings.active_mut().unwrap().size = 500.into();
        let sizes = settings.profiles().iter().map(|it| it.size.percent());
        assert!(sizes.eq([200, 100]));
    }
}
