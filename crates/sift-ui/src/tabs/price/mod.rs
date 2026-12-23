//! The price check tab: the item and its verdict, chips and mods that shape
//! the search, and the listings
//!
//! The tab renders from the item as soon as a check starts and takes its
//! prices when they arrive.
//!
//! Changing a chip or a mod sends nothing: the trade API allows about one
//! search every ten seconds over time and locks a client out for up to half
//! an hour beyond that. The listings are marked as out of date instead, until
//! Search or Enter runs the search that the controls show.

mod bounds;
mod card;
mod chips;
pub(super) mod clock;
mod line;
mod listing;
pub(super) mod metrics;
mod mods;
mod scroll;
pub(super) mod text;
mod view;

use iced::widget::responsive;
use sift_core::price_check::{CheckId, PriceCheckState};
use sift_game::Game;
use sift_trade::ListingId;
use sift_widgets::{Element, widget::Keyed};

pub use crate::tabs::price::{bounds::Side, chips::ChipFilter, mods::ModChange};
use crate::tabs::{Action, Context, TabModule, note, price::card::Card};

/// What the user did in the tab
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// Use or leave out the part of a check's search behind a chip
    ToggleChip(CheckId, ChipFilter),
    /// Change the mod at `index` of the query's stats
    ///
    /// Edits name their check, so one made while a new item arrives never
    /// changes that item.
    Mod {
        check: CheckId,
        index: usize,
        change: ModChange,
    },
    /// Search again with the query the controls show
    Search,
    /// Open that query on the official trade site
    OpenTrade,
    /// Go back to the past checks
    History,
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
    New {
        game: Game,
        /// It is a past check, opened again
        reopened: bool,
    },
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
                Taken::New {
                    game: check.card.item.game(),
                    reopened: check.reopened.is_some(),
                }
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
        Keyed::new(card.id, view).into()
    }

    fn next_tick(&self, context: Context) -> Option<u64> {
        self.card(context)?.next_tick(context.now)
    }
}
