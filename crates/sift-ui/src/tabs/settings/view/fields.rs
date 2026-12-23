//! The settings of the profile in use

use iced::{
    Alignment, Length, Padding,
    widget::{Column, button, column, container, row},
};
use sift_core::settings::{Change, GameState, HotkeyAction};
use sift_widgets::{
    Element,
    fonts::FontRole,
    theme::{ButtonClass, ContainerClass, SiftTheme, TextClass},
    widget::{Focusable, Label},
};

use crate::tabs::{
    parts::{Choice, control, neighbours, picker},
    price::metrics::Metrics,
    settings::{Event, State, choices, form::Form},
};

/// The control takes this much of a row's width, as in the mock
const LABEL_PORTION: u16 = 55;
const CONTROL_PORTION: u16 = 45;

pub(super) fn fields<'a>(theme: &SiftTheme, metrics: Metrics, state: &State) -> Element<'a, Event> {
    let game = theme.game();
    let shown = state.game(game);
    let chosen = &shown.chosen;
    let league = choices::league_problem(shown);
    let file = choices::filter_problem(shown, state.filters.get(game).map(AsRef::as_ref));
    let trade = [
        field(
            theme,
            ("League", league),
            select(
                theme,
                choices::leagues(shown),
                Some(&chosen.league),
                Change::League,
            ),
        ),
        field(
            theme,
            ("Sellers", None),
            select(
                theme,
                choices::sellers(),
                Some(&chosen.sellers),
                Change::Sellers,
            ),
        ),
        field(
            theme,
            ("Show prices in", None),
            select(
                theme,
                choices::currencies(game),
                Some(&chosen.currency),
                Change::Currency,
            ),
        ),
    ];
    let filter = [field(
        theme,
        ("Filter file", file),
        select(
            theme,
            choices::filters(shown),
            chosen.filter.as_ref(),
            Change::Filter,
        ),
    )];
    let hotkeys =
        HotkeyAction::ALL.map(|action| hotkey(theme, state.forms.get(game), shown, action));
    let overlay = [field(
        theme,
        ("Size", None),
        select(
            theme,
            choices::sizes(chosen.size),
            Some(&chosen.size),
            Change::Size,
        ),
    )];
    column![
        section(theme, "League and trade", trade),
        section(theme, "Loot filter", filter),
        section(theme, "Hotkeys", hotkeys),
        section(theme, "Overlay", overlay),
    ]
    .spacing(theme.tokens().space.lg.0)
    .padding([theme.tokens().space.lg.0, metrics.pad_x])
    .into()
}

fn section<'a, const N: usize>(
    theme: &SiftTheme,
    title: &str,
    fields: [Element<'a, Event>; N],
) -> Column<'a, Event, SiftTheme> {
    let t = theme.tokens();
    let title = Label::new(theme, FontRole::Value, t.typography.title_size.0, title);
    let title =
        container(title.class(TextClass::Body)).padding(Padding::ZERO.bottom(t.space.xxs.0));
    column![title].extend(fields).spacing(t.space.xs.0)
}

/// A setting's name, with what is wrong with its value, and its control
fn field<'a>(
    theme: &SiftTheme,
    (name, problem): (&str, Option<&str>),
    control: impl Into<Element<'a, Event>>,
) -> Element<'a, Event> {
    let t = theme.tokens();
    let ty = &t.typography;
    let name = Label::new(theme, FontRole::Body, ty.label_size.0, name).class(TextClass::Dim);
    let problem = problem.map(|problem| {
        Label::new(theme, FontRole::Body, ty.caption_size.0, problem)
            .class(TextClass::Warning)
            .wrapping()
    });
    let row = row![
        column![name.wrapping(), problem].width(Length::FillPortion(LABEL_PORTION)),
        container(control).width(Length::FillPortion(CONTROL_PORTION)),
    ]
    .spacing(t.space.md.0)
    .align_y(Alignment::Center);
    container(row)
        .padding(Padding::from(t.space.xxs.0).left(t.control.pad_x.0))
        .width(Length::Fill)
        .class(ContainerClass::Well)
        .into()
}

/// A selector as wide as its field that sends each choice as a change
fn select<'a, T: Clone + PartialEq + 'a>(
    theme: &SiftTheme,
    choices: Vec<Choice<T>>,
    selected: Option<&T>,
    change: impl Fn(T) -> Change + Copy + 'a,
) -> Element<'a, Event> {
    let choose = move |value| Event::Choose(change(value));
    let values: Vec<_> = choices.iter().map(|choice| choice.value.clone()).collect();
    // Without a choice, Down starts with the first one
    let [previous, next] = selected.map_or_else(
        || [None, values.first().cloned()],
        |selected| neighbours(&values, selected),
    );
    let list = picker(theme, choices, selected, choose)
        .placeholder("None")
        .width(Length::Fill);
    Focusable::selector(list, previous.map(choose), next.map(choose)).into()
}

fn hotkey<'a>(
    theme: &SiftTheme,
    form: &Form,
    state: &GameState,
    action: HotkeyAction,
) -> Element<'a, Event> {
    let t = theme.tokens();
    let name = match action {
        HotkeyAction::PriceCheck => "Price check",
        HotkeyAction::FilterEditor => "Filter editor",
        HotkeyAction::Regex => "Regex",
        HotkeyAction::History => "History",
    };
    let binding = form.binding == Some(action);
    let text = if binding {
        "Press keys…".to_owned()
    } else {
        state.chosen.hotkeys.get(action).to_string()
    };
    let label = Label::new(theme, FontRole::Body, t.typography.label_size.0, text);
    let button = button(container(label).center(Length::Fill))
        .padding([0.0, t.space.md.0])
        .width(Length::Fill)
        .height(t.control.row_height.0)
        .class(ButtonClass::Secondary);
    let problem = choices::hotkey_problem(state, action).filter(|_| !binding);
    field(
        theme,
        (name, problem),
        control(button, Some(Event::Bind(action))),
    )
}
