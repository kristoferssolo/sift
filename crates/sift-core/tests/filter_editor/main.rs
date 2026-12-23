//! The filter editor on hand-written filters in temporary folders
#![cfg(test)]

mod files;
mod queue;
mod session;
mod switching;

use std::{fs, path::PathBuf, sync::Arc, time::Duration};

use sift_core::{
    CoreHandle, channels,
    filter_editor::{self, FilterAction, FilterEditor, FilterRequest, FilterView, Focus, RuleView},
    price_check::{CheckId, GameData, PriceCheck, PriceCheckState, Prices, SearchId, SearchTerms},
    settings::{GamePreferences, Preferences},
};
use sift_filter::{BlockId, Edit, Visibility};
use sift_game::{Game, LeagueId};
use sift_item::{Item, Language};
use tempfile::TempDir;
use tokio::{sync::watch, task::JoinHandle, time::timeout};

fn read(path: &str) -> String {
    let path = format!("{}/{path}", env!("CARGO_MANIFEST_DIR"));
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// The fixture filter of `game`
fn filter(game: Game) -> String {
    match game {
        Game::Poe1 => read("tests/fixtures/filter_editor/poe1.filter"),
        Game::Poe2 => read("tests/fixtures/filter_editor/poe2.filter"),
    }
}

/// The body armour its second tier lists
fn armour_text(game: Game) -> String {
    match game {
        Game::Poe1 => read("../sift-item/tests/fixtures/poe1/rare-body-armour-advanced.txt"),
        Game::Poe2 => read("../sift-item/tests/fixtures/poe2/ee2-armour-high-value-rare-item.txt"),
    }
}

fn ring_text() -> String {
    read("../sift-item/tests/fixtures/poe1/rare-ring-basic.txt")
}

fn item(game: Game, text: &str) -> Item {
    sift_item::parse(text, game, Language::English).unwrap()
}

fn data(game: Game) -> GameData {
    GameData::baseline(game).unwrap()
}

#[track_caller]
fn rule(focus: &Focus) -> Arc<RuleView> {
    match focus {
        Focus::Rule(rule) => Arc::clone(rule),
        other => panic!("no rule shows: {other:?}"),
    }
}

/// The service on a copy of the fixture filter, behind the core's channels
struct Bench {
    dir: TempDir,
    core: CoreHandle,
    price_check: watch::Sender<PriceCheckState>,
    preferences: watch::Sender<Preferences>,
    data: GameData,
    checks: u64,
    running: JoinHandle<()>,
}

const GAME: Game = Game::Poe1;

impl Bench {
    /// `text` in the filter file, or no file at all, and no item yet
    fn start(text: Option<&str>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        if let Some(text) = text {
            fs::write(dir.path().join("Mapping.filter"), text).unwrap();
        }
        Self::in_dir(dir)
    }

    /// Quit as the app does and start again on the same files
    async fn restart(self) -> Self {
        let Self {
            core, running, dir, ..
        } = self;
        drop(core);
        running.await.unwrap();
        Self::in_dir(dir)
    }

    fn in_dir(dir: TempDir) -> Self {
        let path = dir.path().join("Mapping.filter");
        let data = data(GAME);
        let (core, mut channels) = channels(GAME);
        let (requests, received) = filter_editor::requests();
        channels.services.filter = Some(requests);
        let price_check = channels.price_check.clone();
        let preferences = watch::Sender::new(opening(Some(path)));
        let editor = FilterEditor::new(channels.filter.clone(), price_check.clone())
            .with_filter(data.filter(), dir.path().join("data"))
            .with_preferences(preferences.subscribe());
        tokio::spawn(sift_core::run(channels));
        let running = tokio::spawn(editor.serve(received));
        Self {
            dir,
            core,
            price_check,
            preferences,
            data,
            checks: 0,
            running,
        }
    }

    /// The service with the armour checked and its rule on show
    async fn with_armour() -> (Self, BlockId) {
        let mut bench = Self::start(Some(&filter(GAME)));
        bench.check(&armour_text(GAME));
        let view = bench.until(has_rule).await;
        (bench, rule(&view.focus).id)
    }

    fn path(&self) -> PathBuf {
        self.dir.path().join("Mapping.filter")
    }

    fn on_disk(&self) -> String {
        fs::read_to_string(self.path()).unwrap()
    }

    fn check(&mut self, text: &str) {
        self.checks = self.checks.wrapping_add(1);
        let card = self.data.prepare(text).unwrap();
        let check = PriceCheck {
            id: CheckId(self.checks),
            league: LeagueId("Standard".to_owned()),
            terms: SearchTerms::from(&GamePreferences::default()),
            searched: card.query.clone(),
            card,
            estimate: None,
            search: SearchId(self.checks),
            prices: Prices::Loading,
            reopened: None,
        };
        self.price_check
            .send_replace(PriceCheckState::Active(Arc::new(check)));
    }

    fn send(&self, action: FilterAction) {
        let request = FilterRequest { game: GAME, action };
        self.core.filter_requests.push(request).unwrap();
    }

    /// The first view that `fits`
    async fn until(&mut self, fits: impl Fn(&FilterView) -> bool + Send + Sync) -> Arc<FilterView> {
        let found = self
            .core
            .filter
            .wait_for(|state| state.get(GAME).is_some_and(|view| fits(view)));
        let state = timeout(Duration::from_secs(10), found).await;
        let state = state.expect("the view arrives").expect("the service runs");
        Arc::clone(state.get(GAME).unwrap())
    }

    /// The verdict on the price check's card, once it is `wanted`
    async fn verdict(&mut self, wanted: Visibility) {
        let found = self.core.price_check.wait_for(|state| match state {
            PriceCheckState::Active(check) => check.card.verdict == Some(wanted),
            PriceCheckState::Idle => false,
        });
        let shown = timeout(Duration::from_secs(10), found).await.is_ok();
        assert!(shown, "the card never shows {wanted:?}");
    }
}

/// The default settings with the filter at `path`
fn opening(path: Option<PathBuf>) -> Preferences {
    let mut preferences = Preferences::default();
    let chosen = GamePreferences {
        filter: path,
        ..GamePreferences::default()
    };
    preferences.set_game(GAME, chosen);
    preferences
}

const fn has_rule(view: &FilterView) -> bool {
    matches!(view.focus, Focus::Rule(_))
}

fn run(test: impl Future<Output = ()>) {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(test);
}

const fn hide(block: BlockId) -> FilterAction {
    FilterAction::Edit {
        edit: Edit::Visibility {
            block,
            to: Visibility::Hide,
        },
        drag: None,
    }
}
