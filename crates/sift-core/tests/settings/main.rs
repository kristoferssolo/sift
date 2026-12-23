//! The settings service on files in a temporary folder
#![cfg(test)]

mod choices;
mod saving;

use std::{
    fs,
    future::{Future, ready},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use sift_core::{
    CoreHandle, channels, run,
    settings::{
        Change, FileState, GameState, LeagueLists, Request, SaveState, SettingsService,
        SettingsState, requests,
    },
};
use sift_game::{Game, LeagueId};
use sift_pricing::{League, LeagueChoice, LeagueKind};
use sift_store::Settings;
use tempfile::TempDir;
use tokio::{runtime::Builder, task::JoinHandle, time::timeout};

const GAME: Game = Game::Poe1;

/// The leagues of the trade site, and the choices the service passed on
#[derive(Default)]
struct Lists {
    leagues: Mutex<Option<Arc<Vec<League>>>>,
    selected: Mutex<Vec<(Game, LeagueChoice)>>,
}

impl Lists {
    fn set(&self, ids: Option<&[&str]>) {
        *self.leagues.lock().unwrap() = ids.map(|ids| {
            let league = |id: &&str| League {
                id: LeagueId((*id).to_owned()),
                text: (*id).to_owned(),
                kind: LeagueKind::of(id),
            };
            Arc::new(ids.iter().map(league).collect())
        });
    }
}

impl LeagueLists for Lists {
    fn leagues(&self, _: Game) -> impl Future<Output = Option<Arc<Vec<League>>>> + Send {
        ready(self.leagues.lock().unwrap().clone())
    }

    fn select(&self, game: Game, choice: &LeagueChoice) {
        self.selected.lock().unwrap().push((game, choice.clone()));
    }
}

/// The running service behind the core's channels
struct Bench {
    dir: TempDir,
    core: CoreHandle,
    lists: Arc<Lists>,
    running: JoinHandle<()>,
}

impl Bench {
    /// Start with `text` as the settings file, or without one
    async fn start(text: Option<&str>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        if let Some(text) = text {
            fs::create_dir_all(dir.path().join("config")).unwrap();
            fs::write(dir.path().join("config/settings.toml"), text).unwrap();
        }
        Self::in_dir(dir).await
    }

    /// Start with one profile in use
    async fn with_profile() -> Self {
        let mut bench = Self::start(None).await;
        bench.change(Change::NewProfile("Mapping".to_owned()));
        bench.until(|state| state.save == SaveState::Saved).await;
        bench
    }

    async fn in_dir(dir: TempDir) -> Self {
        let lists = Arc::new(Lists::default());
        lists.set(Some(&["Keepers", "Standard"]));
        let (core, mut channels) = channels(GAME);
        let (sender, inbox) = requests();
        channels.services.settings = Some(sender);
        let folder = dir.path().join("filters");
        let service = SettingsService::new(
            dir.path().join("config"),
            Arc::clone(&lists),
            channels.settings.clone(),
            channels.preferences.clone(),
        )
        .with_folders(move |game| match game {
            Game::Poe1 => vec![folder.clone()],
            Game::Poe2 => Vec::new(),
        });
        let running = tokio::spawn(service.serve(inbox));
        tokio::spawn(run(channels));
        let mut bench = Self {
            dir,
            core,
            lists,
            running,
        };
        bench.until(|state| state.file != FileState::Loading).await;
        bench
    }

    /// Quit as the app does, which waits for the last write
    async fn quit(self) -> TempDir {
        let Self {
            dir, core, running, ..
        } = self;
        drop(core);
        let ended = timeout(Duration::from_secs(10), running).await;
        ended.expect("the service ends").unwrap();
        dir
    }

    fn send(&self, request: Request) {
        self.core.settings_requests.send(request).unwrap();
    }

    fn change(&self, change: Change) {
        self.send(Request::Change { game: GAME, change });
    }

    /// The first state that `fits`
    async fn until(
        &mut self,
        fits: impl Fn(&SettingsState) -> bool + Send + Sync,
    ) -> SettingsState {
        let found = self.core.settings.wait_for(fits);
        let state = timeout(Duration::from_secs(10), found).await;
        state
            .expect("the state arrives")
            .expect("the service runs")
            .clone()
    }

    /// The first state of the game that `fits`
    async fn until_game(
        &mut self,
        fits: impl Fn(&GameState) -> bool + Send + Sync,
    ) -> Arc<GameState> {
        let state = self.until(|state| fits(state.game(GAME))).await;
        Arc::clone(state.game(GAME))
    }

    fn path(&self) -> PathBuf {
        self.dir.path().join("config/settings.toml")
    }

    fn on_disk(&self) -> String {
        fs::read_to_string(self.path()).unwrap()
    }

    fn saved(&self) -> Settings {
        Settings::load(&self.dir.path().join("config")).unwrap()
    }

    /// Make every write fail until [`Self::unblock`]
    fn block(&self) {
        // The backup cannot replace a folder
        let backup = self.dir.path().join("config/settings.toml.bak");
        let _ = fs::remove_file(&backup);
        fs::create_dir(backup).unwrap();
    }

    fn unblock(&self) {
        fs::remove_dir(self.dir.path().join("config/settings.toml.bak")).unwrap();
    }
}

fn block_on(test: impl Future<Output = ()>) {
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(test);
}
