//! The filter editor tab: the loot filter rule that decides about the item,
//! with controls for what the rule does and how its label looks
//!
//! The core owns the filter and its edits. The tab draws the newest
//! [`FilterState`] and sends requests, so unsaved edits do not depend on
//! which tab or item shows. Only the value under a dragged slider is kept
//! here, until the core's answer catches up with it.

mod draft;
mod effects;
mod look;
mod prompt;
mod view;
mod wording;

use std::time::SystemTime;

use iced::widget::responsive;
use sift_core::{
    Command,
    filter_editor::{
        FilterAction, FilterRequest, FilterState, FilterView, Focus, Notice, RuleView,
    },
    price_check::{CheckId, Estimate, PriceCheckState},
};
use sift_filter::{BlockId, Edit, LabelStyle, Setting};
use sift_game::Game;
use sift_widgets::{Element, theme::TextClass};

pub use crate::tabs::filter::look::Paint;
use crate::tabs::{Action, Context, TabModule, filter::draft::Draft, note, price::text};

/// What the user did in the tab
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// Ask the core for this
    Send(FilterRequest),
    /// Moved a slider to this value; the values up to [`Message::Settle`]
    /// are one edit
    Slide {
        game: Game,
        rule: BlockId,
        setting: Setting,
    },
    /// Let go of a slider, or picked what is already set
    Settle,
    /// Show or hide the sliders of a colour
    TogglePaint(Paint),
    /// Show or hide the effects
    ToggleEffects,
    /// Opened the list of backups, whose ages must be right
    ListBackups,
    /// Restore a backup, once the user agrees to lose unsaved edits
    ///
    /// Always asks: the core may not have answered the newest edit yet, so
    /// a filter that looks saved can still have something to lose.
    PickBackup(Game, SystemTime),
    /// Leave the picked backup alone
    KeepEdits,
}

impl Message {
    const fn ask(game: Game, action: FilterAction) -> Self {
        Self::Send(FilterRequest { game, action })
    }

    const fn edit(game: Game, edit: Edit) -> Self {
        Self::ask(game, FilterAction::Edit { edit, drag: None })
    }

    /// `edit`, unless the filter `already` says so
    fn choose(game: Game, already: bool, edit: Edit) -> Self {
        if already {
            Self::Settle
        } else {
            Self::edit(game, edit)
        }
    }
}

/// The item of a game's newest check, which the rule is about
#[derive(Debug, Clone, PartialEq)]
struct ItemHead {
    check: CheckId,
    game: Game,
    name: String,
    base: Option<String>,
    rarity: TextClass,
    estimate: Option<Estimate>,
}

impl ItemHead {
    /// The words on the item's label on the ground, as far as they are known
    fn label(&self) -> &str {
        self.base.as_deref().unwrap_or(&self.name)
    }
}

/// Why the filter was not loaded or saved, for a tab that also saves it
pub(super) fn problem(game: Game, filter: &FilterView) -> Option<String> {
    if let Focus::Unreadable(error) = filter.focus {
        return Some(wording::unreadable(error).to_owned());
    }
    match filter.notice {
        // About an edit of this tab
        None | Some(Notice::Refused { .. }) => None,
        Some(_) => prompt::notice(game, filter).map(|prompt| prompt.text),
    }
}

#[derive(Debug, Default)]
pub struct State {
    filters: FilterState,
    /// At most one per game
    items: Vec<ItemHead>,
    draft: Draft,
    /// The colour whose sliders show
    paint: Option<Paint>,
    effects: bool,
    /// The backup that waits for the user's yes
    restoring: Option<(Game, SystemTime)>,
}

impl State {
    /// Take the item of the newest price check
    pub(crate) fn price_check(&mut self, state: &PriceCheckState) {
        let PriceCheckState::Active(check) = state else {
            return;
        };
        let item = &check.card.item;
        let head = ItemHead {
            check: check.id,
            game: item.game(),
            name: item.name().to_owned(),
            base: item.base().map(str::to_owned),
            rarity: text::rarity_class(item.rarity()),
            estimate: check.estimate.clone(),
        };
        self.items.retain(|item| item.game != head.game);
        self.items.push(head);
    }

    /// Take the newest filters from the core; returns whether they changed
    pub(crate) fn filter(&mut self, filters: &FilterState) -> bool {
        if self.filters == *filters {
            return false;
        }
        self.filters = filters.clone();
        self.draft.catch_up(&self.filters);
        true
    }

    fn send(&mut self, request: FilterRequest) -> Action {
        self.draft.settle();
        self.draft.clear();
        self.restoring = None;
        Action::Command(Command::Filter(request))
    }

    /// The rule's label with the value under a dragged slider
    fn style(&self, game: Game, rule: &RuleView) -> LabelStyle {
        self.draft.over(game, rule)
    }
}

impl TabModule for State {
    type Message = Message;

    fn update(&mut self, message: Message) -> Option<Action> {
        match message {
            Message::Send(request) => return Some(self.send(request)),
            Message::Slide {
                game,
                rule,
                setting,
            } => {
                let request = self.draft.slide(game, rule, setting);
                return Some(Action::Command(Command::Filter(request)));
            }
            Message::PickBackup(game, taken) => self.restoring = Some((game, taken)),
            Message::KeepEdits => self.restoring = None,
            Message::Settle => self.draft.settle(),
            Message::TogglePaint(paint) => {
                self.paint = (self.paint != Some(paint)).then_some(paint);
            }
            Message::ToggleEffects => self.effects = !self.effects,
            Message::ListBackups => {}
        }
        None
    }

    fn view(&self, context: Context) -> Element<'_, Message> {
        let game = context.theme.game();
        let Some(filter) = self.filters.get(game) else {
            return note(&context.theme, "No loot filter set");
        };
        responsive(move |size| view::tab(self, filter, context, size)).into()
    }
}
