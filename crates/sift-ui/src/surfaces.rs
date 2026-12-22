//! The overlay surface and the price card inside it
//!
//! One overlay covers the game, as ADR 0004's default layout. It takes
//! clicks only on the card, the one interactive region, and keyboard focus
//! only after the user clicks a control, so showing or updating the card
//! never takes focus from the game. Without a card the overlay is blank and
//! its region empty.
use iced::widget::{container, space};
use sift_core::{AppSnapshot, price_check::PriceCheckState};
use sift_platform_api::{
    InputMode, KeyboardMode, SurfaceId, SurfacePlacement, SurfaceRole, SurfaceSpec,
};
use sift_widgets::{Element, theme::SiftTheme};

use crate::{
    card::{Action, Card, CardMessage},
    regions::{interactive, surface},
};

/// The overlay covering the game
pub const OVERLAY: SurfaceId = SurfaceId(0);

/// What the user did in a view
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    Card(CardMessage),
}

/// View state shared by every surface
#[derive(Debug, Default)]
pub struct Ui {
    /// The newest check's card, kept after a dismissal so its prices still
    /// land
    card: Option<Card>,
    /// Whether the card shows; a new check shows it again
    open: bool,
}

impl Ui {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Take the newest price check from the core; returns whether the view
    /// changed
    ///
    /// A new check replaces the card and shows it. New prices for the shown
    /// check update the card in place and keep what the user typed.
    pub fn price_check(&mut self, state: &PriceCheckState) -> bool {
        let PriceCheckState::Active(check) = state else {
            return false;
        };
        match &mut self.card {
            Some(card) if card.id() == check.id => card.set_prices(&check.prices) && self.open,
            _ => {
                self.card = Some(Card::new(check));
                self.open = true;
                true
            }
        }
    }

    /// Apply a message; returns whether the view changed
    pub fn update(&mut self, message: &Message) -> bool {
        let Message::Card(message) = message;
        let action = self.card.as_mut().and_then(|card| card.update(message));
        match action {
            Some(Action::Close) => {
                let was_open = self.open;
                self.open = false;
                was_open
            }
            None => false,
        }
    }

    /// The shown card
    #[must_use]
    pub fn card(&self) -> Option<&Card> {
        self.card.as_ref().filter(|_| self.open)
    }

    /// The surfaces the UI wants
    #[must_use]
    pub fn surfaces(&self) -> [SurfaceSpec; 1] {
        let keyboard = if self.card().is_some() {
            KeyboardMode::OnDemand
        } else {
            KeyboardMode::None
        };
        [SurfaceSpec {
            id: OVERLAY,
            role: SurfaceRole::Overlay,
            placement: SurfacePlacement::CoverGame,
            input: InputMode::Regions,
            keyboard,
            visible: true,
        }]
    }

    /// The theme of every surface: the shown card's game, or else the
    /// selected game
    #[must_use]
    pub fn theme(&self, snapshot: AppSnapshot) -> SiftTheme {
        SiftTheme::new(self.card().map_or(snapshot.game, Card::game))
    }

    /// The view of one surface
    #[must_use]
    pub fn view(&self, snapshot: AppSnapshot, id: SurfaceId) -> Element<'_, Message> {
        let theme = self.theme(snapshot);
        let tokens = theme.tokens();
        let content: Element<'_, Message> = match (id, self.card()) {
            (OVERLAY, Some(card)) => {
                let card = container(card.view().map(Message::Card)).max_width(tokens.card.width.0);
                container(interactive(card))
                    .padding(tokens.space.xxl.0)
                    .into()
            }
            _ => space().into(),
        };
        surface(id, content)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sift_core::price_check::{CheckId, GameData, PriceCheck, Prices, Results};
    use sift_game::{Game, LeagueId};

    use super::*;

    const RING: &str =
        include_str!("../../sift-item/tests/fixtures/poe2/ee2-rare-with-implicit.txt");

    fn active(id: u64, prices: Prices) -> PriceCheckState {
        let data = GameData::baseline(Game::Poe2).unwrap();
        PriceCheckState::Active(Arc::new(PriceCheck {
            id: CheckId(id),
            league: LeagueId("Standard".to_owned()),
            card: data.prepare(RING).unwrap(),
            prices,
        }))
    }

    fn listed() -> Prices {
        Prices::Listed(Results {
            total: 18,
            inexact: false,
            listings: Vec::new(),
            checked_at: 0,
        })
    }

    fn overlay(ui: &Ui) -> SurfaceSpec {
        let [overlay] = ui.surfaces();
        overlay
    }

    #[test]
    fn without_a_card_the_overlay_is_blank_and_takes_no_keys() {
        let ui = Ui::new();
        let spec = overlay(&ui);
        assert_eq!(spec.id, OVERLAY);
        assert_eq!(spec.input, InputMode::Regions);
        assert_eq!(spec.keyboard, KeyboardMode::None);
        assert!(ui.card().is_none());
        let snapshot = AppSnapshot { game: Game::Poe1 };
        assert_eq!(ui.theme(snapshot), SiftTheme::new(Game::Poe1));
    }

    #[test]
    fn a_check_shows_its_card_without_taking_focus() {
        let mut ui = Ui::new();
        assert!(ui.price_check(&active(1, Prices::Loading)));
        let spec = overlay(&ui);
        assert_eq!(spec.input, InputMode::Regions, "clicks only on the card");
        assert_eq!(
            spec.keyboard,
            KeyboardMode::OnDemand,
            "keys only on request"
        );
        let card = ui.card().expect("the card shows");
        assert_eq!(card.id(), CheckId(1));
        let snapshot = AppSnapshot { game: Game::Poe1 };
        assert_eq!(
            ui.theme(snapshot),
            SiftTheme::new(Game::Poe2),
            "the item's game"
        );
    }

    #[test]
    fn unchanged_state_asks_for_no_redraw() {
        let mut ui = Ui::new();
        assert!(!ui.price_check(&PriceCheckState::Idle));
        let loading = active(1, Prices::Loading);
        assert!(ui.price_check(&loading));
        assert!(!ui.price_check(&loading));
        assert!(ui.price_check(&active(1, listed())));
        assert!(!ui.price_check(&active(1, listed())));
        let stub = Message::Card(CardMessage::ToggleMod(0));
        assert!(!ui.update(&stub), "U2 controls change nothing yet");
    }

    #[test]
    fn a_dismissed_card_stays_hidden_until_the_next_check() {
        let mut ui = Ui::new();
        ui.price_check(&active(1, Prices::Loading));
        assert!(ui.update(&Message::Card(CardMessage::Close)));
        assert!(ui.card().is_none());
        assert_eq!(overlay(&ui).keyboard, KeyboardMode::None);
        assert!(!ui.update(&Message::Card(CardMessage::Close)));

        assert!(
            !ui.price_check(&active(1, listed())),
            "late prices stay hidden"
        );
        assert!(ui.card().is_none());
        assert!(ui.price_check(&active(2, Prices::Loading)));
        assert_eq!(ui.card().map(Card::id), Some(CheckId(2)));
    }
}
