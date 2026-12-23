//! Settings files of every age and state
#![cfg(test)]

use std::{fs, path::PathBuf};

use sift_game::{Game, LeagueId};
use sift_pricing::LeagueChoice;
use sift_store::{Currency, Error, HotkeyAction, Position, Sellers, Settings};
use tempfile::{TempDir, tempdir};
use toml::Table;

const GAMES: [Game; 2] = [Game::Poe1, Game::Poe2];

struct Folder(TempDir);

impl Folder {
    fn new() -> Self {
        Self(tempdir().unwrap())
    }

    fn with(raw: &str) -> Self {
        let folder = Self::new();
        fs::write(folder.path("settings.toml"), raw).unwrap();
        folder
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap()
    }

    fn load(&self) -> Result<Settings, Error> {
        Settings::load(self.0.path())
    }

    fn save(&self, settings: &Settings) -> Result<(), Error> {
        settings.save(self.0.path())
    }

    /// The values in the file, whatever their order and layout
    fn table(&self) -> Table {
        self.read("settings.toml").parse().unwrap()
    }
}

/// Settings with every choice of both games changed
fn chosen() -> Settings {
    let mut settings = Settings::default();
    for (game, x) in GAMES.into_iter().zip([-3, 40]) {
        let game = settings.game_mut(game);
        game.create("Mapping").unwrap();
        game.create("Hardcore").unwrap();
        game.position = Some(Position { x, y: 7 });
        let profile = game.active_mut().unwrap();
        profile.league = LeagueChoice::Fixed(LeagueId("Hardcore Keepers".to_owned()));
        profile.sellers = Sellers::All;
        profile.currency = Currency::Base;
        profile.size = 125.into();
        profile.filter = Some("folder/It's “strict”.filter".into());
        let chord = "Ctrl + Shift + F7".parse().unwrap();
        profile.hotkeys.set(HotkeyAction::History, chord).unwrap();
    }
    settings
}

#[test]
fn every_choice_survives_a_save() {
    let folder = Folder::new();
    let settings = chosen();
    folder.save(&settings).unwrap();
    assert_eq!(folder.load().unwrap(), settings);
    assert!(!folder.path("settings.toml.bak").exists());
}

#[test]
fn a_missing_file_has_no_profiles() {
    let settings = Folder::new().load().unwrap();
    assert_eq!(settings, Settings::default());
    assert_eq!(settings.game(Game::Poe1).active(), None);
}

#[test]
fn the_oldest_file_migrates_without_loss_and_leaves_a_backup() {
    let raw = "# old\nschema = 1\n[game]\nscale = 2\n[global]\nlocale = 'en'";
    let folder = Folder::with(raw);
    let mut settings = folder.load().unwrap();
    assert_eq!(folder.read("settings.toml"), raw, "loading writes nothing");
    settings.game_mut(Game::Poe2).create("Atlas").unwrap();
    folder.save(&settings).unwrap();
    assert_eq!(folder.read("settings.toml.bak"), raw);
    assert_eq!(folder.load().unwrap(), settings);

    let table = folder.table();
    assert_eq!(table["schema"].as_integer(), Some(4));
    assert_eq!(table["locale"].as_str(), Some("en"));
    for game in ["poe1", "poe2"] {
        assert_eq!(table[game]["scale"].as_integer(), Some(2), "{game}");
    }
    assert_eq!(table["poe2"]["active"].as_str(), Some("Atlas"));
}

#[test]
fn a_file_of_the_untyped_schema_keeps_every_key() {
    let rest = "seen = 2026-12-23\n[poe1]\n[poe2.trade]\nlisted = [1, 09:30:00]";
    let folder = Folder::with(&format!("schema = 3\n{rest}"));
    folder.save(&folder.load().unwrap()).unwrap();
    let expected = format!("schema = 4\n{rest}");
    assert_eq!(folder.table(), expected.parse().unwrap());
}

#[test]
fn unknown_keys_survive_at_every_level() {
    let raw = "\
schema = 4
later = 1
at = 2026-12-23
[poe1]
later = 2
at = 2026-12-23T10:00:00Z
active = 'Mapping'
[[poe1.profiles]]
name = 'Mapping'
later = 3
at = 2026-12-23T10:00:00
[poe1.profiles.hotkeys]
later = 'Ctrl + 4'
at = 09:30:00
[poe2.later]
deep = [5, 2026-12-23T10:00:00Z, { at = 2026-12-23 }]
";
    let folder = Folder::with(raw);
    let mut settings = folder.load().unwrap();
    let profile = settings.game_mut(Game::Poe1).active_mut().unwrap();
    profile.sellers = Sellers::All;
    folder.save(&settings).unwrap();
    let table = folder.table();
    assert_eq!(table["later"].as_integer(), Some(1));
    assert_eq!(table["poe1"]["later"].as_integer(), Some(2));
    // Dates stay dates
    let before = raw.parse::<Table>().unwrap();
    assert_eq!(table["at"], before["at"]);
    assert_eq!(table["poe1"]["at"], before["poe1"]["at"]);
    assert_eq!(table["poe2"], before["poe2"]);
    let profile = &table["poe1"]["profiles"][0];
    let profile_before = &before["poe1"]["profiles"][0];
    assert_eq!(profile["at"], profile_before["at"]);
    assert_eq!(profile["hotkeys"]["at"], profile_before["hotkeys"]["at"]);
    assert_eq!(profile["later"].as_integer(), Some(3));
    assert_eq!(profile["sellers"].as_str(), Some("all"));
    assert_eq!(profile["hotkeys"]["later"].as_str(), Some("Ctrl + 4"));
}

#[test]
fn a_newer_file_is_neither_read_nor_replaced() {
    let raw = "schema = 9\npoe1 = 'something else'";
    let folder = Folder::with(raw);
    assert!(matches!(folder.load(), Err(Error::NewerSettings(9))));
    let saved = folder.save(&chosen());
    assert!(matches!(saved, Err(Error::NewerSettings(9))));
    assert_eq!(folder.read("settings.toml"), raw);
}

#[test]
fn a_damaged_file_stays_until_it_is_set_aside() {
    for raw in [
        "schema = [",
        "no schema",
        "schema = 0",
        "schema = 3\n[poe1]\nprofiles = 1",
        "schema = 4\n[[poe1.profiles]]\nname = 'A'\nsellers = 'nobody'",
    ] {
        let folder = Folder::with(raw);
        assert!(folder.load().is_err(), "{raw}");
        assert!(folder.save(&chosen()).is_err(), "{raw}");
        assert_eq!(folder.read("settings.toml"), raw);

        // An older damaged file keeps its place too
        fs::write(folder.path("settings.damaged-1.toml"), "older").unwrap();
        let aside = Settings::set_aside(folder.0.path()).unwrap().unwrap();
        assert_eq!(aside, folder.path("settings.damaged-2.toml"));
        assert_eq!(folder.read("settings.damaged-2.toml"), raw);
        assert_eq!(folder.read("settings.damaged-1.toml"), "older");
        folder.save(&chosen()).unwrap();
        assert_eq!(folder.load().unwrap(), chosen());
    }
}

#[test]
fn setting_aside_nothing_is_fine() {
    let folder = Folder::new();
    assert_eq!(Settings::set_aside(folder.0.path()).unwrap(), None);
}
