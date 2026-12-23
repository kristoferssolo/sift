//! The economy audit tab: items of the open filter whose tier no longer
//! fits their price
//!
//! The core's audit service compares and applies. The tab keeps what the
//! user chose: a category and the ticks of each game. Raises start ticked.
//! Whatever lowers or hides an item starts unticked.

mod view;
mod wording;

use std::{collections::HashMap, sync::Arc};

use sift_core::{
    Command, PerGame,
    audit::{Audit, AuditState, Category, Change, Direction, GameAudit, Hides, Request, Status},
    filter_editor::{FilterAction, FilterRequest, FilterState, FilterView},
};
use sift_game::Game;
use sift_widgets::Element;

use crate::tabs::{Action, Context, Tab, TabModule, price::clock};

/// What the user did in the tab while it showed `game`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub game: Game,
    pub event: Event,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Show the category with this `$type`
    Category(String),
    /// Tick the change of `base`, or take its tick away
    Tick { base: String, on: bool },
    /// The same for every change of the category, or for those that go one
    /// way
    TickAll { only: Option<Direction>, on: bool },
    /// Move what is ticked
    Apply,
    /// Take the latest moves back
    Undo,
    /// Write the filter with all its edits to the file
    Save,
    /// Ask for the prices again
    Retry,
    /// Load the filter file again
    Reload,
    /// Go to the filter editor
    ShowFilter,
    /// Open the site the prices are from
    ShowSource,
}

/// The audits, and what the user chose in each game while another tab or
/// game shows
#[derive(Debug, Default)]
pub struct State {
    filters: FilterState,
    boards: PerGame<Board>,
}

/// The audit of one game
#[derive(Clone, Debug, Default, PartialEq)]
struct Board {
    audit: GameAudit,
    /// The `$type` that shows
    kind: Option<String>,
    /// By `$type` and base type
    ticks: HashMap<String, HashMap<String, Tick>>,
    /// Whether moves are on their way to the filter
    applying: bool,
}

/// The user's choice for a change that does this much to the item
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Tick {
    direction: Direction,
    hides: Hides,
    on: bool,
}

impl Tick {
    /// Whether the choice was made for a change like this one
    fn fits(self, change: &Change) -> bool {
        self.direction == change.direction && self.hides == change.hides
    }
}

impl Board {
    fn take(&mut self, audit: &GameAudit) -> bool {
        let changed = self.audit != *audit;
        if !changed {
            return false;
        }
        self.audit = audit.clone();
        self.applying = false;
        // A list on its way out says nothing about what is still suggested
        if !audit.busy
            && let Status::Ready(list) = &audit.status
        {
            self.follow(list);
        }
        true
    }

    /// Keep the category and the ticks that `list` still has
    fn follow(&mut self, list: &Audit) {
        let offered = |kind: &String| list.categories.iter().any(|of| of.kind == *kind);
        self.kind = self.kind.take().filter(offered).or_else(|| {
            let mut kinds = list.categories.iter();
            let first = kinds.clone().next();
            let busy = kinds.find(|category| !category.changes.is_empty());
            busy.or(first).map(|category| category.kind.clone())
        });
        // Undo brings its moves back as they were
        let undo = self.audit.undo.as_ref();
        self.ticks.retain(|kind, ticks| {
            let category = list.categories.iter().find(|of| of.kind == *kind);
            let undo = undo.filter(|undo| undo.kind == *kind);
            ticks.retain(|base, tick| {
                let moved = undo.is_some_and(|undo| undo.moves.iter().any(|of| of.base == *base));
                let suggested = category
                    .and_then(|category| category.changes.iter().find(|of| of.base == *base));
                moved || suggested.is_some_and(|change| tick.fits(change))
            });
            !ticks.is_empty()
        });
    }

    const fn list(&self) -> Option<&Arc<Audit>> {
        match &self.audit.status {
            Status::Ready(list) => Some(list),
            _ => None,
        }
    }

    /// The category that shows
    fn category(&self) -> Option<&Category> {
        let kind = self.kind.as_ref()?;
        let mut categories = self.list()?.categories.iter();
        categories.find(|category| category.kind == *kind)
    }

    fn is_ticked(&self, kind: &str, change: &Change) -> bool {
        let tick = self.ticks.get(kind).and_then(|of| of.get(&change.base));
        tick.filter(|tick| tick.fits(change)).map_or(
            change.direction == Direction::Raise && change.hides == Hides::Nothing,
            |tick| tick.on,
        )
    }

    /// Set the ticks of the shown changes that fit `which`
    fn tick(&mut self, on: bool, which: impl Fn(&Change) -> bool) {
        let Some(category) = self.category() else {
            return;
        };
        let kind = category.kind.clone();
        let changes = category.changes.iter().filter(|change| which(change));
        let ticks: Vec<_> = changes
            .map(|change| {
                let tick = Tick {
                    direction: change.direction,
                    hides: change.hides,
                    on,
                };
                (change.base.clone(), tick)
            })
            .collect();
        self.ticks.entry(kind).or_default().extend(ticks);
    }

    /// The ticked changes of the shown category
    fn ticked(&self) -> impl Iterator<Item = &Change> {
        self.category().into_iter().flat_map(|category| {
            let changes = category.changes.iter();
            changes.filter(|change| self.is_ticked(&category.kind, change))
        })
    }

    /// Whether Apply can do what it says
    fn can_apply(&self) -> bool {
        !self.applying && !self.audit.busy && self.ticked().next().is_some()
    }

    fn apply(&mut self, game: Game) -> Option<Request> {
        if !self.can_apply() {
            return None;
        }
        let request = Request::Apply {
            game,
            audit: Arc::clone(self.list()?),
            kind: self.kind.clone()?,
            bases: self.ticked().map(|change| change.base.clone()).collect(),
        };
        self.applying = true;
        Some(request)
    }

    /// Take the latest moves back and show their category
    fn undo(&mut self, game: Game) -> Option<Request> {
        let undo = self.audit.undo.as_ref()?;
        self.kind = Some(undo.kind.clone());
        Some(Request::Undo(game))
    }
}

impl State {
    /// Take the newest audits from the core; returns whether they changed
    pub fn take(&mut self, audits: &AuditState) -> bool {
        let games = [Game::Poe1, Game::Poe2];
        let changed = games.map(|game| self.boards.get_mut(game).take(audits.get(game)));
        changed.contains(&true)
    }

    /// Take the newest filters from the core
    pub fn filter(&mut self, filters: &FilterState) {
        self.filters.clone_from(filters);
    }

    fn file(&self, game: Game) -> Option<&FilterView> {
        self.filters.get(game).map(|filter| &**filter)
    }
}

impl TabModule for State {
    type Message = Message;

    fn update(&mut self, Message { game, event }: Message) -> Option<Action> {
        let filter = |action| {
            let request = FilterRequest { game, action };
            Some(Action::Command(Command::Filter(request)))
        };
        let board = self.boards.get_mut(game);
        let request = match event {
            Event::Category(kind) => {
                board.kind = Some(kind);
                return None;
            }
            Event::Tick { base, on } => {
                board.tick(on, |change| change.base == base);
                return None;
            }
            Event::TickAll { only, on } => {
                board.tick(on, |change| {
                    only.is_none_or(|only| change.direction == only)
                });
                return None;
            }
            Event::Apply => board.apply(game)?,
            Event::Undo => board.undo(game)?,
            Event::Retry => Request::Retry(game),
            Event::Save => return filter(FilterAction::Save),
            Event::Reload => return filter(FilterAction::Reload),
            Event::ShowFilter => return Some(Action::Show(Tab::Filter)),
            Event::ShowSource => {
                return Some(Action::OpenLink(board.list()?.credit.url.to_owned()));
            }
        };
        Some(Action::Command(Command::Audit(request)))
    }

    fn view(&self, context: Context) -> Element<'_, Message> {
        let game = context.theme.game();
        view::tab(self.boards.get(game), self.file(game), context)
            .map(move |event| Message { game, event })
    }

    /// Only the age of the prices counts
    fn next_tick(&self, context: Context) -> Option<u64> {
        let from = match &self.boards.get(context.theme.game()).audit.status {
            Status::Ready(list) => list.fetched_at,
            Status::Stale(at) => *at,
            Status::NoFilter | Status::Loading | Status::Failed | Status::LeagueEnded => {
                return None;
            }
        };
        clock::ages_change([from].into_iter(), context.now)
    }
}
