//! The service that runs the filter editor

use std::{path::PathBuf, sync::Arc};

use sift_game::Game;
use tokio::{sync::watch, task::spawn_blocking};

use crate::{
    filter_editor::{FilterRequest, FilterState, Inbox, OpenFilters, SavedFilter, desk::Desk},
    price_check::{CheckId, PriceCheckState},
    settings::Preferences,
};

/// Loads, edits and saves the loot filters
pub struct FilterEditor {
    games: Vec<Desk>,
    state: watch::Sender<FilterState>,
    /// Read for the item the editor is about, and written when a save
    /// changes that item's verdict
    price_check: watch::Sender<PriceCheckState>,
    open: watch::Sender<OpenFilters>,
    /// Tells which files to open
    preferences: watch::Receiver<Preferences>,
}

enum Event {
    Check(PriceCheckState),
    Requests(Vec<FilterRequest>),
    Preferences(Preferences),
}

impl FilterEditor {
    /// An editor without filters that publishes to `state` and follows the
    /// checks of `price_check`
    #[must_use]
    pub fn new(
        state: watch::Sender<FilterState>,
        price_check: watch::Sender<PriceCheckState>,
    ) -> Self {
        Self {
            games: Vec::new(),
            state,
            price_check,
            open: watch::Sender::default(),
            preferences: Preferences::unchanging(),
        }
    }

    /// The filters with their edits, for the economy audit
    #[must_use]
    pub fn open_filters(&self) -> watch::Receiver<OpenFilters> {
        self.open.subscribe()
    }

    /// Open the filters `preferences` name, also after they change
    #[must_use]
    pub fn with_preferences(mut self, preferences: watch::Receiver<Preferences>) -> Self {
        self.preferences = preferences;
        self
    }

    /// Edit the filters of `filter`'s game
    ///
    /// `filter` is shared with the price checker's
    /// [`GameData`](crate::price_check::GameData). Checkpoints go under
    /// `data`, the application's data directory. Nothing is read before
    /// [`FilterEditor::serve`].
    #[must_use]
    pub fn with_filter(mut self, filter: SavedFilter, data: PathBuf) -> Self {
        self.games.retain(|desk| desk.game() != filter.game());
        self.games.push(Desk::new(filter, data));
        self
    }

    /// Load the filters, then run requests until every sender is dropped
    pub async fn serve(self, mut requests: Inbox) {
        let mut checks = self.price_check.subscribe();
        let start = checks.borrow_and_update().clone();
        let mut seen = check_id(&start);
        let mut preferences = self.preferences.clone();
        let chosen = preferences.borrow_and_update().clone();
        let opened = blocking(self, move |editor| {
            editor.handle(Event::Preferences(chosen));
            editor.handle(Event::Check(start));
        });
        let Some(mut editor) = opened.await else {
            return;
        };
        loop {
            let event = tokio::select! {
                requests = requests.recv_all() => match requests {
                    Some(requests) => Event::Requests(requests),
                    None => return,
                },
                Ok(()) = preferences.changed() => {
                    Event::Preferences(preferences.borrow_and_update().clone())
                }
                changed = checks.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    let check = checks.borrow_and_update().clone();
                    // New prices of the same item are none of the editor's
                    // business
                    let id = check_id(&check);
                    if id == seen {
                        continue;
                    }
                    seen = id;
                    Event::Check(check)
                }
            };
            let Some(handled) = blocking(editor, |editor| editor.handle(event)).await else {
                return;
            };
            editor = handled;
        }
    }

    fn handle(&mut self, event: Event) {
        match event {
            Event::Check(PriceCheckState::Active(check)) => {
                let item = &check.card.item;
                if let Some(desk) = self.desk(item.game()) {
                    desk.check(item.clone());
                }
            }
            Event::Check(PriceCheckState::Idle) => {}
            Event::Requests(requests) => {
                for FilterRequest { game, action } in requests {
                    if let Some(desk) = self.desk(game) {
                        desk.run(action);
                    }
                }
            }
            Event::Preferences(preferences) => {
                for desk in &mut self.games {
                    let chosen = preferences.game(desk.game());
                    desk.want(chosen.filter.clone());
                }
            }
        }
        self.publish();
    }

    fn desk(&mut self, game: Game) -> Option<&mut Desk> {
        self.games.iter_mut().find(|desk| desk.game() == game)
    }

    fn publish(&self) {
        // The verdict of a check that raced a save may be from before it
        self.price_check.send_if_modified(|state| {
            let PriceCheckState::Active(check) = state else {
                return false;
            };
            let item = &check.card.item;
            let desk = self.games.iter().find(|desk| desk.game() == item.game());
            let Some(verdict) = desk.map(|desk| desk.verdict(item)) else {
                return false;
            };
            let changed = check.card.verdict != verdict;
            if changed {
                Arc::make_mut(check).card.verdict = verdict;
            }
            changed
        });
        self.open.send_if_modified(|open| {
            let mut changed = false;
            for desk in &self.games {
                changed |= desk.show_edits(open.get_mut(desk.game()));
            }
            changed
        });
        let views = self.games.iter().map(|desk| (desk.game(), desk.view()));
        let views: Vec<_> = views.collect();
        self.state.send_if_modified(|state| {
            views.into_iter().fold(false, |changed, (game, view)| {
                state.set(game, view) || changed
            })
        });
    }
}

fn check_id(state: &PriceCheckState) -> Option<CheckId> {
    match state {
        PriceCheckState::Active(check) => Some(check.id),
        PriceCheckState::Idle => None,
    }
}

/// Run `work` on a thread that may block; `None` when it panicked or the
/// runtime is shutting down
async fn blocking(
    mut editor: FilterEditor,
    work: impl FnOnce(&mut FilterEditor) + Send + 'static,
) -> Option<FilterEditor> {
    let task = spawn_blocking(move || {
        work(&mut editor);
        editor
    });
    task.await
        .inspect_err(|error| tracing::error!(%error, "the filter editor stopped"))
        .ok()
}
