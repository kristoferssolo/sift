//! The history tab: recent price checks by day, to open again
//!
//! The checks come from the core's history service. Opening one shows its
//! item in the price tab with the price of that time; only a search from
//! there asks the trade site.

mod days;
mod view;

use iced::advanced::widget::Id;
use sift_core::{
    Command,
    history::{Checks, EntryId, HistoryState, PastCheck, Request},
    price_check::{CheckId, PriceCheckState},
};
use sift_game::Game;
use sift_widgets::Element;

use crate::tabs::{Action, Context, Tab, TabModule, history::days::Today};

/// The search field
const SEARCH: Id = Id::new("history-search");

/// What the user did in the tab while it showed `game`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub game: Game,
    pub event: Event,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The tab shows, or the user wants to try reading the checks again
    Refresh,
    /// The tab shows its list from the top
    Shown,
    /// The text that filters the checks, as typed
    Search(String),
    ClearSearch,
    /// Show the item of this check in the price tab
    Open(EntryId),
    /// Go to the price tab
    PriceCheck,
}

/// The past checks and each game's search text, kept while another tab or
/// game shows
#[derive(Debug, Default)]
pub struct State {
    history: HistoryState,
    poe1_search: String,
    poe2_search: String,
    /// The check in the price tab
    check: Option<CheckId>,
}

impl State {
    /// Take the newest past checks from the core; returns whether they
    /// changed
    pub fn take(&mut self, history: &HistoryState) -> bool {
        let changed = self.history != *history;
        self.history.clone_from(history);
        changed
    }

    /// Follow which check the price tab shows
    pub fn price_check(&mut self, state: &PriceCheckState) {
        self.check = match state {
            PriceCheckState::Active(check) => Some(check.id),
            PriceCheckState::Idle => None,
        };
    }

    fn search(&self, game: Game) -> &str {
        match game {
            Game::Poe1 => &self.poe1_search,
            Game::Poe2 => &self.poe2_search,
        }
    }

    const fn search_mut(&mut self, game: Game) -> &mut String {
        match game {
            Game::Poe1 => &mut self.poe1_search,
            Game::Poe2 => &mut self.poe2_search,
        }
    }

    /// The row of the check in the price tab
    fn current(&self) -> Option<EntryId> {
        let (check, entry) = self.history.current?;
        (self.check == Some(check)).then_some(entry)
    }

    fn today(&self, now: u64) -> Today {
        Today::new(now, self.history.utc_offset)
    }

    /// The checks of `game` whose name and base type have every word of the
    /// search text, newest first
    fn found(&self, game: Game) -> impl Iterator<Item = &PastCheck> {
        let checks = match self.history.checks(game) {
            Checks::Ready(checks) => &**checks,
            Checks::Loading | Checks::Failed => &[],
        };
        let search = self.search(game).to_lowercase();
        checks.iter().filter(move |check| {
            let base = check.base.as_deref().unwrap_or_default();
            let text = format!("{} {base}", check.name).to_lowercase();
            search.split_whitespace().all(|word| text.contains(word))
        })
    }
}

impl TabModule for State {
    type Message = Message;

    fn update(&mut self, Message { game, event }: Message) -> Option<Action> {
        let ask = |request| Some(Action::Command(Command::History(request)));
        match event {
            Event::Refresh => ask(Request::Refresh),
            Event::Shown => Some(Action::Reveal),
            Event::Search(text) => {
                *self.search_mut(game) = text;
                None
            }
            Event::ClearSearch => {
                self.search_mut(game).clear();
                Some(Action::Focus(SEARCH))
            }
            // The price tab still has its listings and the user's changes
            Event::Open(entry) if self.current() == Some(entry) => Some(Action::Show(Tab::Price)),
            Event::Open(entry) => ask(Request::Open {
                entry,
                over: self.check,
            }),
            Event::PriceCheck => Some(Action::Show(Tab::Price)),
        }
    }

    fn view(&self, context: Context) -> Element<'_, Message> {
        let game = context.theme.game();
        view::history(self, context).map(move |event| Message { game, event })
    }

    fn next_tick(&self, context: Context) -> Option<u64> {
        let game = context.theme.game();
        self.today(context.now).next_tick(self.found(game))
    }
}

#[cfg(test)]
mod tests {
    use sift_widgets::theme::SiftTheme;

    use super::*;

    /// 2026-12-21 16:20 UTC
    const NOW: u64 = 1_797_870_000;
    const GAME: Game = Game::Poe1;

    fn past(id: i64, name: &str, base: Option<&str>) -> PastCheck {
        PastCheck {
            id: EntryId(id),
            name: name.to_owned(),
            base: base.map(str::to_owned),
            price: None,
            at: NOW,
            utc_offset: 0,
            unreadable: false,
        }
    }

    fn state(checks: Vec<PastCheck>) -> State {
        let mut history = HistoryState::default();
        history.set_checks(GAME, Checks::Ready(checks.into()));
        let mut state = State::default();
        assert!(state.take(&history));
        assert!(!state.take(&history), "nothing new");
        state
    }

    fn send(state: &mut State, event: Event) -> Option<Action> {
        state.update(Message { game: GAME, event })
    }

    fn found(state: &mut State, search: &str) -> Vec<i64> {
        assert_eq!(send(state, Event::Search(search.to_owned())), None);
        state.found(GAME).map(|check| check.id.0).collect()
    }

    #[test]
    fn search_finds_every_word_in_the_name_or_base_type() {
        let mut state = state(vec![
            past(3, "Carrion Shell", Some("Vaal Regalia")),
            past(2, "Maelström Song", Some("Spine Bow")),
            past(1, "Divine Orb", None),
        ]);
        for (search, expected) in [
            ("", vec![3, 2, 1]),
            ("  ", vec![3, 2, 1]),
            ("regalia", vec![3]),
            ("VAAL carrion", vec![3]),
            ("vaal bow", vec![]),
            ("MAELSTRÖM", vec![2]),
            ("orb", vec![1]),
        ] {
            assert_eq!(found(&mut state, search), expected, "{search}");
        }
    }

    #[test]
    fn each_game_keeps_its_own_search() {
        let mut state = state(vec![past(1, "Divine Orb", None)]);
        assert_eq!(found(&mut state, "ring"), Vec::<i64>::new());
        assert_eq!(state.search(Game::Poe2), "");
        let cleared = send(&mut state, Event::ClearSearch);
        assert_eq!(cleared, Some(Action::Focus(SEARCH)));
        assert_eq!(state.found(GAME).count(), 1);
    }

    #[test]
    fn opening_the_item_in_the_price_tab_only_goes_there() {
        let mut state = state(vec![past(2, "New", None), past(1, "Old", None)]);
        let open = |entry, over| {
            let request = Request::Open {
                entry: EntryId(entry),
                over,
            };
            Some(Action::Command(Command::History(request)))
        };
        assert_eq!(send(&mut state, Event::Open(EntryId(2))), open(2, None));
        state.check = Some(CheckId(7));
        state.history.current = Some((CheckId(7), EntryId(2)));
        let show = Some(Action::Show(Tab::Price));
        assert_eq!(send(&mut state, Event::Open(EntryId(2))), show);
        let over = Some(CheckId(7));
        assert_eq!(send(&mut state, Event::Open(EntryId(1))), open(1, over));
        state.check = Some(CheckId(8));
        assert_eq!(state.current(), None, "a newer check is not recorded yet");
    }

    #[test]
    fn only_shown_checks_set_a_timer() {
        let mut state = state(vec![past(1, "Divine Orb", None)]);
        let context = |game| Context {
            theme: SiftTheme::new(game),
            now: NOW,
        };
        assert!(state.next_tick(context(GAME)).is_some());
        assert_eq!(state.next_tick(context(Game::Poe2)), None);
        assert_eq!(found(&mut state, "ring"), Vec::<i64>::new());
        assert_eq!(state.next_tick(context(GAME)), None);
    }
}
