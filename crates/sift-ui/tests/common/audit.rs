//! Economy audits for the window tests

use std::sync::Arc;

use sift_core::{
    audit::{
        Audit, AuditState, Category, Change, Direction, GameAudit, Hides, Request, Status,
        TierLimit,
    },
    filter_editor::{FilterState, FilterView, Focus, Wanted},
};
use sift_filter::Document;
use sift_game::Game;
use sift_pricing::Source;
use sift_ui::{
    Effect, Message, Ui,
    tabs::{
        Message as TabMessage, Tab,
        economy::{Event, Message as EconomyMessage},
    },
};

use crate::common::{NOW, active, check, listed};

pub const FILE: &str = "Economy.filter";

/// A move of `base` worth `price` from the second tier, up or down
///
/// # Panics
///
/// Never, as the filter it reads has two rules.
#[must_use]
pub fn change(base: &str, price: f64, direction: Direction, hides: Hides) -> Change {
    let document = Document::parse("Show\nHide\n", Game::Poe1);
    let mut rules = document.blocks().map(|block| block.id());
    let route = (rules.next().unwrap(), rules.next().unwrap());
    let to = match direction {
        Direction::Raise => "T1",
        Direction::Lower => "T3",
    };
    Change {
        base: base.to_owned(),
        price,
        from: "T2".to_owned(),
        to: to.to_owned(),
        direction,
        hides,
        route,
    }
}

#[must_use]
pub fn category(kind: &str, changes: Vec<Change>) -> Category {
    let tiers = [("T1", Some(100.0)), ("T2", Some(10.0)), ("T3", None)];
    let tiers = tiers.map(|(name, from)| TierLimit {
        name: name.to_owned(),
        from,
    });
    Category {
        kind: kind.to_owned(),
        tiers: tiers.into(),
        changes,
        too_new: false,
    }
}

/// Two raises and three lowers, one of which hides its item
#[must_use]
pub fn orbs() -> Category {
    use Direction::{Lower, Raise};
    let changes = vec![
        change("Orb of Annulment", 320.0, Raise, Hides::Nothing),
        change("Orb of Dominance", 240.0, Raise, Hides::Nothing),
        change("Regal Orb", 4.0, Lower, Hides::Nothing),
        change("Vaal Orb", 1.5, Lower, Hides::SingleDrops),
        change("Orb of Regret", 0.4, Lower, Hides::Everything),
    ];
    category("currency->orbs", changes)
}

#[must_use]
pub fn ready(categories: Vec<Category>) -> GameAudit {
    GameAudit {
        status: Status::Ready(Arc::new(Audit {
            categories,
            divine: Some(200.0),
            fetched_at: NOW - 180,
            credit: Source::PoeNinja.credit(),
        })),
        ..GameAudit::default()
    }
}

/// The window on the economy tab of a game
pub struct Tester {
    pub ui: Ui,
    pub game: Game,
    audits: AuditState,
}

impl Tester {
    #[must_use]
    pub fn new(game: Game, audit: &GameAudit) -> Self {
        let mut ui = Ui::new(game, NOW);
        ui.price_check(&active(check(1, game, listed())), NOW);
        ui.update(Message::Open(Tab::Economy), NOW);
        let mut tester = Self {
            ui,
            game,
            audits: AuditState::default(),
        };
        tester.file(false, None);
        tester.publish(audit);
        tester
    }

    /// The state of the filter file
    pub fn file(&mut self, modified: bool, notice: Option<sift_core::filter_editor::Notice>) {
        let view = FilterView {
            file: FILE.to_owned(),
            modified,
            wanted: Wanted::Open,
            can_undo: modified,
            can_redo: false,
            backups: Vec::new(),
            notice,
            focus: Focus::NoItem,
        };
        let mut state = FilterState::default();
        state.set(self.game, Some(view));
        self.ui.filter(&state, NOW);
    }

    /// The core publishes `audit`; returns whether the view changed
    pub fn publish(&mut self, audit: &GameAudit) -> bool {
        self.audits.get_mut(self.game).clone_from(audit);
        self.ui.audit(&self.audits, NOW)
    }

    #[must_use]
    pub const fn message(&self, event: Event) -> Message {
        let game = self.game;
        Message::Tab(TabMessage::Economy(EconomyMessage { game, event }))
    }

    pub fn send(&mut self, event: Event) -> Option<Effect> {
        let message = self.message(event);
        self.ui.update(message, NOW).effect
    }

    pub fn tick(&mut self, base: &str, on: bool) {
        let base = base.to_owned();
        self.send(Event::Tick { base, on });
    }

    /// The category and items that Apply moves
    ///
    /// # Panics
    ///
    /// Panics when Apply asks for anything else.
    pub fn apply(&mut self) -> Option<(String, Vec<String>)> {
        use sift_core::Command::Audit;
        match self.send(Event::Apply)? {
            Effect::Command(Audit(Request::Apply { kind, bases, .. })) => Some((kind, bases)),
            effect => panic!("Apply sent {effect:?}"),
        }
    }
}
