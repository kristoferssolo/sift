//! Settings for the window tests, and requests of the settings tab

use std::{path::PathBuf, sync::Arc};

use sift_core::{
    filter_editor::{FilterState, FilterView},
    settings::{
        Change, FileState, Filters, GamePreferences, GameState, LeagueChoice, Leagues,
        ProfileEntry, SettingsState,
    },
};
use sift_game::{Game, LeagueId};
use sift_pricing::{League, LeagueKind};
use sift_ui::{
    Effect, Message, Ui,
    tabs::{
        Message as TabMessage, Tab,
        settings::{Event, Message as SettingsMessage},
    },
};

use crate::common::{NOW, active, check, filter::Desk, listed};

/// The path of a filter in the folder of the game
#[must_use]
pub fn filter(name: &str) -> PathBuf {
    ["filters", name].iter().collect()
}

#[must_use]
pub fn leagues(ids: &[&str]) -> Leagues {
    let leagues = ids.iter().map(|id| League {
        id: LeagueId((*id).to_owned()),
        text: (*id).to_owned(),
        kind: LeagueKind::of(id),
    });
    Leagues::Listed(Arc::new(leagues.collect()))
}

/// The profile Mapping of two, with a league and a filter in the middle of
/// their lists
#[must_use]
pub fn mapping() -> GameState {
    let profile = |name: &str| ProfileEntry {
        name: name.to_owned(),
        filter: Some(filter(&format!("{name}.filter"))),
    };
    let files = ["Bossing", "Mapping", "Strict"];
    let files = files.map(|name| filter(&format!("{name}.filter")));
    GameState {
        profiles: vec![profile("Mapping"), profile("Bossing")],
        active: Some("Mapping".to_owned()),
        chosen: GamePreferences {
            league: LeagueId("Standard".to_owned()),
            filter: Some(filter("Mapping.filter")),
            ..GamePreferences::default()
        },
        league: LeagueChoice::Fixed(LeagueId("Standard".to_owned())),
        current_league: Some("Keepers".to_owned()),
        leagues: leagues(&["Keepers", "Standard", "Hardcore"]),
        filters: Filters::Listed(Arc::new(files.into())),
        filter_missing: false,
        taken: Vec::new(),
    }
}

/// Settings that were read, with these of `game`
#[must_use]
pub fn ready(game: Game, state: GameState) -> SettingsState {
    let mut settings = SettingsState::default();
    settings.file = FileState::Ready;
    settings.set_game(game, state);
    settings
}

/// The window on the settings tab of `game`
#[must_use]
pub fn window(game: Game, settings: &SettingsState) -> Ui {
    let mut ui = Ui::new(game, NOW);
    ui.settings(settings);
    ui.price_check(&active(check(1, game, listed())), NOW);
    ui.update(Message::Open(Tab::Settings), NOW);
    ui
}

#[must_use]
pub const fn message(game: Game, event: Event) -> Message {
    Message::Tab(TabMessage::Settings(SettingsMessage { game, event }))
}

/// What the tab sends when the user chooses `change`
#[must_use]
pub const fn choice(game: Game, change: Change) -> Message {
    message(game, Event::Choose(change))
}

pub fn send(ui: &mut Ui, game: Game, event: Event) -> Option<Effect> {
    ui.update(message(game, event), NOW).effect
}

/// The mapping profile in the tab of `game`
#[must_use]
pub fn mapped(game: Game) -> Ui {
    window(game, &ready(game, mapping()))
}

/// Give the window the state of the filter `Mapping.filter`
pub fn open_filter(ui: &mut Ui, game: Game, view: impl FnOnce(&mut FilterView)) {
    let mut filter = Desk::new(game).view;
    view(&mut filter);
    let mut filters = FilterState::default();
    filters.set(game, Some(filter));
    ui.filter(&filters, NOW);
}
