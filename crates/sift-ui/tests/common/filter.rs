//! A loot filter edited through the window, without files

use std::sync::Arc;

use sift_core::{
    Command,
    filter_editor::{
        FilterAction, FilterRequest, FilterSession, FilterState, FilterView, Focus, Notice,
        RuleView, Wanted,
    },
    price_check::Prices,
};
use sift_filter::{Document, Edit};
use sift_game::Game;
use sift_ui::{
    Effect, Message, Ui,
    tabs::{Message as TabMessage, Tab, filter},
};

use crate::common::{NOW, active, check, data};

const POE1: &str = include_str!("../../../sift-core/tests/fixtures/filter_editor/poe1.filter");
const POE2: &str = include_str!("../../../sift-core/tests/fixtures/filter_editor/poe2.filter");

/// The fixture filter of `game`
#[must_use]
pub const fn fixture(game: Game) -> &'static str {
    match game {
        Game::Poe1 => POE1,
        Game::Poe2 => POE2,
    }
}

/// The window on the filter tab, over a session that answers its requests as
/// the core does
pub struct Desk {
    pub ui: Ui,
    pub session: FilterSession,
    pub game: Game,
    /// What is not the session's: the file's state
    pub view: FilterView,
    /// Every request so far
    pub requests: Vec<FilterRequest>,
}

impl Desk {
    /// The fixture filter with the body armour checked
    #[must_use]
    pub fn new(game: Game) -> Self {
        Self::with(game, fixture(game))
    }

    #[must_use]
    pub fn with(game: Game, text: &str) -> Self {
        let check = check(1, game, Prices::Loading);
        let document = Arc::new(Document::parse(text, game));
        let mut session = FilterSession::new(data(game).filter(), document);
        session.check(check.card.item.clone());
        let mut ui = Ui::new(game, NOW);
        ui.price_check(&active(check), NOW);
        ui.update(Message::Open(Tab::Filter), NOW);
        let view = FilterView {
            file: "Mapping.filter".to_owned(),
            modified: false,
            wanted: Wanted::Open,
            can_undo: false,
            can_redo: false,
            backups: Vec::new(),
            notice: None,
            focus: Focus::NoItem,
        };
        let mut desk = Self {
            ui,
            session,
            game,
            view,
            requests: Vec::new(),
        };
        desk.publish();
        desk
    }

    /// Show the session's state in the window; returns whether it redraws
    pub fn publish(&mut self) -> bool {
        self.view = FilterView {
            modified: self.session.is_modified(),
            can_undo: self.session.can_undo(),
            can_redo: self.session.can_redo(),
            focus: self.session.focus(),
            ..self.view.clone()
        };
        let mut state = FilterState::default();
        state.set(self.game, Some(self.view.clone()));
        self.ui.filter(&state, NOW)
    }

    /// Send the window a message without answering its request
    ///
    /// # Panics
    ///
    /// Panics when the tab asks for anything but filter work.
    pub fn ask(&mut self, message: filter::Message) -> Option<FilterRequest> {
        let message = Message::Tab(TabMessage::Filter(message));
        match self.ui.update(message, NOW).effect {
            Some(Effect::Command(Command::Filter(request))) => {
                self.requests.push(request.clone());
                Some(request)
            }
            effect => {
                assert_eq!(effect, None, "the tab only talks to the filter editor");
                None
            }
        }
    }

    /// Send the window a message and answer its request
    pub fn send(&mut self, message: filter::Message) {
        if let Some(request) = self.ask(message) {
            self.answer(request);
        }
    }

    /// Do what the window asked, except for file work
    ///
    /// # Panics
    ///
    /// Panics when the request is for the other game.
    pub fn answer(&mut self, request: FilterRequest) {
        assert_eq!(request.game, self.game);
        self.view.notice = None;
        match request.action {
            FilterAction::Edit { edit, drag } => {
                if let Err(error) = self.session.apply(&edit, drag) {
                    self.view.notice = Some(Notice::Refused { edit, error });
                }
            }
            FilterAction::Undo => self.session.undo(),
            FilterAction::Redo => self.session.redo(),
            FilterAction::ShowItemRule => self.session.show_item_rule(),
            FilterAction::Save => self.session.mark_saved(),
            _ => {}
        }
        self.publish();
    }

    /// Ask for an edit as a control does
    pub fn edit(&mut self, edit: Edit) {
        self.request(FilterAction::Edit { edit, drag: None });
    }

    pub fn request(&mut self, action: FilterAction) {
        let game = self.game;
        self.send(filter::Message::Send(FilterRequest { game, action }));
    }

    /// The rule that shows
    ///
    /// # Panics
    ///
    /// Panics when there is none.
    #[must_use]
    pub fn rule(&self) -> Arc<RuleView> {
        match &self.view.focus {
            Focus::Rule(rule) => Arc::clone(rule),
            other => panic!("no rule shows: {other:?}"),
        }
    }

    /// The lines the edits added or changed
    #[must_use]
    pub fn changed_lines(&self) -> Vec<String> {
        let before: Vec<&str> = self.session.saved().text().lines().collect();
        let after = self.session.document().text().lines();
        after
            .filter(|line| !before.contains(line))
            .map(|line| line.trim().to_owned())
            .collect()
    }
}
