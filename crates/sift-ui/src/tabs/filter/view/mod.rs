//! The filter tab's widgets, laid out as in the tabbed layout mock

mod header;
mod label;
mod rule;

use iced::{
    Alignment, Length, Padding, Size,
    widget::{button, column, container, keyed_column, row},
};
use sift_core::filter_editor::{FilterAction, FilterView, Focus, RuleView};
use sift_game::Game;
use sift_widgets::{
    Element,
    fonts::FontRole,
    theme::{ButtonClass, SiftTheme, TextClass},
    widget::{Label, hairline},
};

use crate::tabs::{
    Context,
    filter::{
        ItemHead, Message, State,
        look::Look,
        prompt::{self, Prompt},
        view::{
            header::{file_bar, item_band},
            label::{effects, label_card},
            rule::{conditions, modes, tier},
        },
        wording,
    },
    note,
    parts::scroll,
    price::metrics::Metrics,
};

/// What every part of the tab draws with
#[derive(Clone, Copy)]
struct Show<'a> {
    theme: SiftTheme,
    metrics: Metrics,
    now: u64,
    game: Game,
    item: Option<&'a ItemHead>,
}

impl Show<'_> {
    /// Body text in the size of labels
    fn text(&self, class: TextClass, text: impl Into<String>) -> Label {
        let size = self.theme.tokens().typography.label_size.0;
        Label::new(&self.theme, FontRole::Body, size, text).class(class)
    }

    /// The heading of a card
    fn heading(&self, text: &str) -> Label {
        let size = self.theme.tokens().typography.title_size.0;
        Label::new(&self.theme, FontRole::Heading, size, text).class(TextClass::Body)
    }
}

/// The tab in a space of `size`: the file and the item stay in place, the
/// rule scrolls below them
pub(super) fn tab<'a>(
    state: &'a State,
    filter: &'a FilterView,
    context: Context,
    size: Size,
) -> Element<'a, Message> {
    let game = context.theme.game();
    let theme = context.theme;
    let t = theme.tokens();
    let show = Show {
        theme,
        metrics: Metrics::new(t, size.width),
        now: context.now,
        game,
        item: state.items.iter().find(|item| item.game == game),
    };
    let restoring = state
        .restoring
        .filter(|(restoring, _)| *restoring == game)
        .map(|(_, taken)| prompt::restore(game, taken, show.now));
    let message = restoring.or_else(|| prompt::notice(game, filter));
    let fit = match &filter.focus {
        Focus::Rule(rule) => prompt::fit(game, rule),
        _ => None,
    };
    let body = match &filter.focus {
        Focus::Rule(shown) => rule_view(show, state, shown),
        Focus::NoItem => note(&theme, "Copy an item in game to see its rule"),
        Focus::Unmatched => note(&theme, "No rule matches this item"),
        Focus::Import { line, file } => {
            let file = file.as_deref().unwrap_or("another file");
            note(
                &theme,
                &format!("Line {line} imports {file}, which decides about this item"),
            )
        }
        Focus::Unreadable(error) => unreadable(show, wording::unreadable(*error)),
    };
    column![
        file_bar(show, filter),
        show.item.map(|item| item_band(show, item, filter.modified)),
        hairline(&theme),
        // In a column of their own: a line that comes or goes would move the
        // rule to another place in this one, where it loses its scroll offset
        // and the drag of a slider
        column![
            message.map(|line| prompt_line(show, line)),
            fit.map(|line| prompt_line(show, line)),
        ],
        body,
    ]
    .into()
}

/// The controls of `rule` below each other
fn rule_view<'a>(show: Show<'a>, state: &'a State, rule: &'a RuleView) -> Element<'a, Message> {
    let t = show.theme.tokens();
    let style = state.style(show.game, rule);
    let rarity = show.item.map_or(TextClass::Body, |item| item.rarity);
    let look = Look::new(&style, t, rarity);
    let content = column![
        tier(show, rule, &look),
        modes(show, rule),
        conditions(show, rule),
        label_card(show, rule.id, &look, state.paint),
        effects(show, rule.id, &style, state.effects),
    ]
    .spacing(t.space.md.0)
    .padding(Padding::from([t.space.md.0, show.metrics.pad_x]));
    // Keyed, so a new item starts scrolled to the top
    let check = show.item.map(|item| item.check);
    keyed_column([(check, scroll(&show.theme, content).into())])
        .height(Length::Fill)
        .into()
}

/// Says why there is no rule to show and offers another try
fn unreadable<'a>(show: Show<'_>, text: &str) -> Element<'a, Message> {
    let reload = Message::ask(show.game, FilterAction::Reload);
    let content = column![
        show.text(TextClass::Dim, text),
        text_button(show, "Try again", reload)
    ]
    .spacing(show.theme.tokens().space.lg.0)
    .align_x(Alignment::Center);
    container(content).center(Length::Fill).into()
}

fn prompt_line<'a>(show: Show<'_>, prompt: Prompt) -> Element<'a, Message> {
    let t = show.theme.tokens();
    let answers = prompt
        .answers
        .into_iter()
        .map(|(label, message)| text_button(show, label, message));
    let text = show
        .text(prompt.class, prompt.text)
        .wrapping()
        .width(Length::Fill);
    let answers = row(answers).spacing(t.space.sm.0);
    let line: Element<'a, Message> = if show.metrics.compact {
        column![text, answers].spacing(t.space.sm.0).into()
    } else {
        row![text, answers]
            .spacing(t.space.md.0)
            .align_y(Alignment::Center)
            .into()
    };
    container(line)
        .padding(Padding::from([0.0, show.metrics.pad_x]).top(t.space.md.0))
        .into()
}

fn text_button<'a>(show: Show<'_>, label: &'static str, message: Message) -> Element<'a, Message> {
    let t = show.theme.tokens();
    button(show.text(TextClass::Inherit, label))
        .padding([t.space.sm.0, t.space.md.0])
        .class(ButtonClass::Secondary)
        .on_press(message)
        .into()
}
