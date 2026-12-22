//! The price check tab: the item and its verdict, chips and mods that shape
//! the search, and the listings
//!
//! The tab renders from the item as soon as a check starts and takes its
//! prices when they arrive. Toggling mods and editing their bounds arrives
//! with U2, so those messages change nothing yet.

mod card;
mod chips;
mod clock;
mod listing;
mod metrics;
mod mods;
mod text;
mod view;

use iced::widget::{keyed_column, responsive};
use sift_core::price_check::PriceCheckState;
use sift_trade::ListingId;
use sift_widgets::Element;

pub use crate::tabs::price::{chips::ChipFilter, view::reveal};
use crate::tabs::{Action, Context, TabModule, note, price::card::Card};

/// What the user did in the tab
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// Use or leave out the part of the search behind a chip
    ToggleChip(ChipFilter),
    /// Include or leave out the mod at this index of the query's stats
    ToggleMod(usize),
    /// The minimum bound of a mod as typed
    Min(usize, String),
    /// The maximum bound of a mod as typed
    Max(usize, String),
    /// Search again with the query the controls show
    Search,
    /// Open that query on the official trade site
    OpenTrade,
    /// Edit the loot filter rule that decided the verdict
    EditRule,
    /// Show or hide a listing's full item
    ToggleListing(ListingId),
    /// Ask a listing's seller to trade
    Whisper(ListingId),
    /// Fetch the next listings
    More,
    /// The listings were scrolled to `offset`
    Scrolled { offset: f32, near_end: bool },
}

/// The newest check's card, kept while the window is closed so its prices
/// still land
#[derive(Debug, Default)]
pub struct State {
    card: Option<Card>,
}

/// What a price check update did to the tab
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    /// A new check replaced the card
    New(sift_game::Game),
    /// The card has new prices
    Prices,
    Unchanged,
}

impl State {
    /// Take the newest price check from the core
    ///
    /// New prices for the shown check update the card in place and keep what
    /// the user changed.
    pub fn price_check(&mut self, state: &PriceCheckState) -> Taken {
        let PriceCheckState::Active(check) = state else {
            return Taken::Unchanged;
        };
        match &mut self.card {
            Some(card) if card.id == check.id => {
                if card.refresh(check) {
                    Taken::Prices
                } else {
                    Taken::Unchanged
                }
            }
            _ => {
                self.card = Some(Card::new(check));
                Taken::New(check.card.item.game())
            }
        }
    }

    fn card(&self, context: Context) -> Option<&Card> {
        let game = context.theme.game();
        self.card.as_ref().filter(|card| card.game == game)
    }
}

impl TabModule for State {
    type Message = Message;

    fn update(&mut self, message: Message) -> Option<Action> {
        self.card.as_mut()?.update(message)
    }

    fn view(&self, context: Context) -> Element<'_, Message> {
        let Some(card) = self.card(context) else {
            return note(&context.theme, "No price check yet");
        };
        let view = responsive(move |size| card.view(&context.theme, context.now, size));
        // Keyed, so a new item starts scrolled to the top
        keyed_column([(card.id, view.into())]).into()
    }

    fn next_tick(&self, context: Context) -> Option<u64> {
        self.card(context)?.next_tick(context.now)
    }
}
