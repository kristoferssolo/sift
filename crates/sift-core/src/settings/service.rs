//! The service that owns the settings file

use std::{io::ErrorKind, mem, path::PathBuf, sync::Arc};

use sift_game::Game;
use sift_pricing::{League, LeagueChoice};
use sift_store::{Error, GameSettings, Profile, Settings, filter_folders, list_filters};
use tokio::{
    sync::watch,
    task::{JoinError, JoinSet, spawn_blocking},
};

use crate::{
    PerGame,
    settings::{
        Change, FileState, Filters, GamePreferences, GameState, HotkeyAction, Inbox, LeagueLists,
        Leagues, Preferences, ProfileEntry, Request, SaveState, SettingsState, Unusable, leagues,
    },
};

/// Gives the folders where a game keeps its filters
type Folders = Arc<dyn Fn(Game) -> Vec<PathBuf> + Send + Sync>;

/// Keeps the settings, their file and what there is to choose from
pub struct SettingsService<L> {
    /// The folder of the settings file
    config: PathBuf,
    folders: Folders,
    lists: Arc<L>,
    state: watch::Sender<SettingsState>,
    preferences: watch::Sender<Preferences>,
    settings: Settings,
    file: FileState,
    save: SaveState,
    /// The settings have changes that no write took yet
    changed: bool,
    known: PerGame<Known>,
    tasks: JoinSet<Done>,
}

/// What the service found out about one game
#[derive(Default)]
struct Known {
    leagues: Leagues,
    filters: Filters,
    /// The chosen filter, if it was not on the disk
    missing: Option<PathBuf>,
    taken: Vec<HotkeyAction>,
    /// The league that the pricing service knows
    selected: Option<LeagueChoice>,
    fetching: bool,
    /// A newer list may have arrived after the running fetch read one
    outdated: bool,
    searching: bool,
}

/// The result of work that runs beside the requests
enum Done {
    Saved(Result<(), Error>),
    Leagues(Game, Option<Arc<Vec<League>>>),
    Filters(Game, Found),
}

/// What a look at the disk found
#[derive(Default)]
struct Found {
    /// `None` without a folder
    filters: Option<Vec<PathBuf>>,
    missing: Option<PathBuf>,
}

const GAMES: [Game; 2] = [Game::Poe1, Game::Poe2];

impl<L: LeagueLists> SettingsService<L> {
    /// A service for the settings file in `config` that publishes what the
    /// tab shows to `state` and the choices in use to `preferences`
    ///
    /// Nothing is read before [`Self::serve`].
    #[must_use]
    pub fn new(
        config: PathBuf,
        lists: Arc<L>,
        state: watch::Sender<SettingsState>,
        preferences: watch::Sender<Preferences>,
    ) -> Self {
        Self {
            config,
            folders: Arc::new(filter_folders),
            lists,
            state,
            preferences,
            settings: Settings::default(),
            file: FileState::Loading,
            save: SaveState::Unchanged,
            changed: false,
            known: PerGame::default(),
            tasks: JoinSet::new(),
        }
    }

    /// Look for filters in `folders` instead of the games' usual ones
    #[must_use]
    pub fn with_folders(
        mut self,
        folders: impl Fn(Game) -> Vec<PathBuf> + Send + Sync + 'static,
    ) -> Self {
        self.folders = Arc::new(folders);
        self
    }

    /// Load the settings, then run requests until every sender is dropped
    ///
    /// Changes made by then are still written, so an app that waits for this
    /// before it quits loses none.
    pub async fn serve(mut self, mut requests: Inbox) {
        let mut renewals = self.lists.renewals();
        self.load().await;
        for game in GAMES {
            self.fetch(game);
        }
        loop {
            tokio::select! {
                request = requests.recv() => {
                    let Some(request) = request else { break };
                    self.run(request).await;
                    while let Ok(request) = requests.try_recv() {
                        self.run(request).await;
                    }
                    self.write();
                }
                Some(done) = self.tasks.join_next() => self.finish(done),
                Ok(()) = renewals.changed() => {
                    for game in GAMES {
                        self.known.get_mut(game).outdated = true;
                        self.fetch(game);
                    }
                }
            }
            self.publish();
        }
        self.changed |= self.save == SaveState::Failed;
        self.write();
        while self.save == SaveState::Saving
            && let Some(done) = self.tasks.join_next().await
        {
            self.finish(done);
        }
    }

    async fn load(&mut self) {
        let config = self.config.clone();
        let loaded = spawn_blocking(move || Settings::load(&config)).await;
        self.file = match loaded {
            Ok(Ok(settings)) => {
                self.settings = settings;
                FileState::Ready
            }
            Ok(Err(error)) => {
                tracing::warn!(%error, "could not use the settings file");
                FileState::Unusable(match error {
                    Error::NewerSettings(_) => Unusable::Newer,
                    // Not UTF-8, which is no better than wrong TOML
                    Error::Io(error) if error.kind() == ErrorKind::InvalidData => Unusable::Damaged,
                    Error::Io(_) => Unusable::Refused,
                    _ => Unusable::Damaged,
                })
            }
            Err(error) => {
                tracing::error!(%error, "loading the settings stopped");
                FileState::Unusable(Unusable::Refused)
            }
        };
        self.publish();
    }

    async fn run(&mut self, request: Request) {
        match request {
            Request::Refresh(game) => {
                self.search(game);
                self.fetch(game);
                self.changed |= self.save == SaveState::Failed;
            }
            Request::Reload => {
                if matches!(self.file, FileState::Unusable(_)) {
                    self.load().await;
                }
            }
            Request::StartOver => {
                if self.file == FileState::Unusable(Unusable::Damaged) {
                    self.start_over().await;
                }
            }
            Request::Change { game, change } => {
                // The file must never lose what this version cannot read
                if self.file == FileState::Ready {
                    self.change(game, change);
                }
            }
            Request::HotkeysTaken { game, actions } => self.known.get_mut(game).taken = actions,
        }
    }

    async fn start_over(&mut self) {
        let config = self.config.clone();
        let renamed = spawn_blocking(move || Settings::set_aside(&config)).await;
        match renamed {
            Ok(Ok(_)) => {
                self.settings = Settings::default();
                self.file = FileState::Ready;
            }
            Ok(Err(error)) => tracing::warn!(%error, "could not rename the damaged settings"),
            Err(error) => tracing::error!(%error, "renaming the damaged settings stopped"),
        }
    }

    /// Apply `change`, unless a rule of the settings refuses it, which the
    /// tab checks before it asks
    fn change(&mut self, game: Game, change: Change) {
        let before = self.settings.game(game).clone();
        let settings = self.settings.game_mut(game);
        match change {
            Change::SelectProfile(name) => {
                settings.select(&name);
            }
            Change::NewProfile(name) => {
                if let Err(error) = settings.create(&name) {
                    tracing::warn!(%error, "refused a profile name");
                }
            }
            Change::Move(position) => settings.position = Some(position),
            change => {
                if let Some(profile) = settings.active_mut() {
                    choose(profile, change);
                }
            }
        }
        if *settings == before {
            return;
        }
        self.changed = true;
        let chord = |settings: &GameSettings, action| {
            let profile = settings.active();
            profile.map(|profile| profile.hotkeys.get(action))
        };
        let moved: Vec<_> = HotkeyAction::ALL
            .into_iter()
            .filter(|action| chord(settings, *action) != chord(&before, *action))
            .collect();
        let known = self.known.get_mut(game);
        // The platform layer tries those again and reports what it finds
        known.taken.retain(|action| !moved.contains(action));
        let filter = |settings: &GameSettings| settings.active().and_then(|it| it.filter.clone());
        if filter(settings) != filter(&before) {
            // The filter editor looks for the new one, and for this one
            // when it is chosen again
            known.missing = None;
        }
    }

    /// Start writing the newest settings, unless a write still runs; its end
    /// comes back here
    fn write(&mut self) {
        if self.save == SaveState::Saving || !mem::take(&mut self.changed) {
            return;
        }
        self.save = SaveState::Saving;
        let (settings, config) = (self.settings.clone(), self.config.clone());
        self.tasks.spawn(async move {
            // A crash is a failed write, or no other would ever start
            let saved = spawn_blocking(move || settings.save(&config)).await;
            Done::Saved(saved.unwrap_or_else(|error| Err(Error::Io(error.into()))))
        });
    }

    /// Look for the leagues of `game`, once at a time
    fn fetch(&mut self, game: Game) {
        let known = self.known.get_mut(game);
        if !mem::replace(&mut known.fetching, true) {
            known.outdated = false;
            let lists = Arc::clone(&self.lists);
            self.tasks
                .spawn(async move { Done::Leagues(game, lists.leagues(game).await) });
        }
    }

    /// Look for the filter files of `game`, once at a time
    fn search(&mut self, game: Game) {
        if !mem::replace(&mut self.known.get_mut(game).searching, true) {
            let folders = Arc::clone(&self.folders);
            let active = self.settings.game(game).active();
            let chosen = active.and_then(|profile| profile.filter.clone());
            self.tasks.spawn(async move {
                let look = move || Found {
                    filters: list_filters(&folders(game)),
                    // One that cannot be looked at may still be there
                    missing: chosen.filter(|path| matches!(path.try_exists(), Ok(false))),
                };
                Done::Filters(game, spawn_blocking(look).await.unwrap_or_default())
            });
        }
    }

    fn finish(&mut self, done: Result<Done, JoinError>) {
        let done = match done {
            Ok(done) => done,
            Err(error) => {
                // Only a fetch can crash, and another one may work
                tracing::error!(%error, "a task of the settings stopped");
                for game in GAMES {
                    self.known.get_mut(game).fetching = false;
                }
                return;
            }
        };
        match done {
            Done::Saved(saved) => {
                self.save = match saved {
                    Ok(()) => SaveState::Saved,
                    Err(error) => {
                        tracing::warn!(%error, "could not save the settings");
                        SaveState::Failed
                    }
                };
                self.write();
            }
            Done::Leagues(game, leagues) => {
                let known = self.known.get_mut(game);
                known.fetching = false;
                match (leagues, &known.leagues) {
                    (Some(leagues), _) => known.leagues = Leagues::Listed(leagues),
                    // An older list is better than none
                    (None, Leagues::Listed(_)) => {}
                    (None, _) => known.leagues = Leagues::Failed,
                }
                if known.outdated {
                    self.fetch(game);
                }
            }
            Done::Filters(game, Found { filters, missing }) => {
                let known = self.known.get_mut(game);
                known.searching = false;
                known.filters =
                    filters.map_or(Filters::NoFolder, |filters| Filters::Listed(filters.into()));
                known.missing = missing;
            }
        }
    }

    fn publish(&mut self) {
        let mut state = SettingsState {
            file: self.file,
            save: self.save,
            ..SettingsState::default()
        };
        let mut preferences = Preferences::default();
        for game in GAMES {
            self.select_league(game);
            let shown = self.shown(game);
            preferences.set_game(game, shown.chosen.clone());
            state.set_game(game, shown);
        }
        replace(&self.preferences, preferences);
        replace(&self.state, state);
    }

    fn shown(&self, game: Game) -> GameState {
        let settings = self.settings.game(game);
        let known = self.known.get(game);
        let profiles = settings.profiles().iter().map(|profile| ProfileEntry {
            name: profile.name().to_owned(),
            filter: profile.filter.clone(),
        });
        let chosen = GamePreferences::of(settings, &known.leagues);
        let league = league(settings);
        GameState {
            profiles: profiles.collect(),
            active: settings.active().map(|profile| profile.name().to_owned()),
            current_league: leagues::followed(&league, &known.leagues),
            league,
            leagues: known.leagues.clone(),
            filters: known.filters.clone(),
            filter_missing: chosen.filter.is_some() && chosen.filter == known.missing,
            chosen,
            taken: known.taken.clone(),
        }
    }

    /// Tell the pricing service which league to use from now on
    ///
    /// Its `Refresher` watches a league of its own: whoever starts one has
    /// it follow the league in [`Preferences`], and stop for one that ended.
    fn select_league(&mut self, game: Game) {
        let choice = league(self.settings.game(game));
        if self.known.get(game).selected.as_ref() != Some(&choice) {
            self.lists.select(game, &choice);
            self.known.get_mut(game).selected = Some(choice);
        }
    }
}

/// The league choice in use
fn league(settings: &GameSettings) -> LeagueChoice {
    let active = settings.active();
    active.map_or_else(LeagueChoice::default, |profile| profile.league.clone())
}

/// Apply a change that is about one profile
fn choose(profile: &mut Profile, change: Change) {
    match change {
        Change::League(league) => profile.league = league,
        Change::Sellers(sellers) => profile.sellers = sellers,
        Change::Currency(currency) => profile.currency = currency,
        Change::Size(size) => profile.size = size,
        Change::Filter(path) => {
            // TOML holds only Unicode, so the whole file could not be saved
            if path.to_str().is_some() {
                profile.filter = Some(path);
            } else {
                tracing::warn!("refused a filter whose path is not Unicode");
            }
        }
        Change::Hotkey(action, chord) => {
            if let Err(error) = profile.hotkeys.set(action, chord) {
                tracing::warn!(%error, "refused a hotkey");
            }
        }
        Change::SelectProfile(_) | Change::NewProfile(_) | Change::Move(_) => {}
    }
}

/// Publish `value` if it is new
fn replace<T: PartialEq>(channel: &watch::Sender<T>, value: T) {
    channel.send_if_modified(|current| {
        let changed = *current != value;
        *current = value;
        changed
    });
}
