//! The search string with its length, and the buttons that use it

use iced::{
    Alignment, Length,
    alignment::Horizontal,
    widget::{button, column, container, row},
};
use sift_regex::{Engine, SearchText, Tool};
use sift_widgets::{
    Element,
    fonts::FontRole,
    icons,
    theme::{ButtonClass, ContainerClass, SiftTheme, TextClass},
    widget::Label,
};

use crate::tabs::{
    parts::{control, field, scroll, text_button},
    regex::{
        Event,
        board::{self, Board},
        draft::Draft,
        naming::Naming,
        status,
        view::Metrics,
    },
};

/// Most lines of the string that show without scrolling
const MAX_LINES: f32 = 5.0;

/// Everything below the mod list
pub(super) fn result<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    board: &'a Board,
    engine: &'a Engine,
) -> Element<'a, Event> {
    let t = theme.tokens();
    let size = t.typography.label_size.0;
    let draft = &board.draft;
    let result = draft.result();
    let search = result.and_then(status::search);
    let text = (draft.tool == Tool::Custom).then(|| {
        field(theme, "Type a stash search", &draft.text, t.space.md.0).on_input(Event::Text)
    });
    let problems = result.map_or_else(Vec::new, |result| status::problems(result, engine));
    let problems = problems.into_iter().map(|(line, class)| {
        Label::new(theme, FontRole::Body, size, line)
            .class(class)
            .wrapping()
            .into()
    });
    let string = column![
        title(theme, board, search, engine.limit()),
        text,
        string(theme, draft, search),
    ]
    .extend(problems)
    .spacing(t.space.xs.0);
    let naming = board
        .naming
        .as_ref()
        .map(|naming| name_row(theme, naming, board.overwrites()));
    column![string, actions(theme, draft), naming]
        .spacing(t.space.md.0)
        .padding([t.space.md.0, metrics.pad_x])
        .into()
}

/// The heading, what the last action did, and the length against the limit
fn title<'a>(
    theme: &SiftTheme,
    board: &Board,
    search: Option<&SearchText>,
    limit: usize,
) -> Element<'a, Event> {
    let t = theme.tokens();
    let size = t.typography.label_size.0;
    let heading = Label::new(theme, FontRole::Value, size, "Search string").class(TextClass::Body);
    let notice = board.notice.map(status::notice).or_else(|| {
        board
            .presets_failed
            .then_some(("Couldn’t read the presets", TextClass::Negative))
    });
    let (notice, class) = notice.unwrap_or_default();
    let notice = Label::new(theme, FontRole::Body, size, notice)
        .class(class)
        .width(Length::Fill)
        .align(Horizontal::Center);
    let length = search.map_or(0, SearchText::length);
    let class = if length > limit {
        TextClass::Negative
    } else {
        TextClass::Dim
    };
    let count = Label::new(
        theme,
        FontRole::Numeric,
        size,
        format!("{length} / {limit}"),
    );
    row![heading, notice, count.class(class)]
        .spacing(t.space.md.0)
        .into()
}

/// The recessed box with the search string
fn string<'a>(theme: &SiftTheme, draft: &Draft, search: Option<&SearchText>) -> Element<'a, Event> {
    let t = theme.tokens();
    let size = t.typography.label_size.0;
    let (text, class) = match (search, draft.result()) {
        (Some(search), _) => (search.as_str(), TextClass::Accent),
        (None, Some(Err(_))) => ("No search finds this.", TextClass::Dim),
        (None, _) => (status::placeholder(draft.tool), TextClass::Dim),
    };
    let text = Label::new(theme, FontRole::Body, size, text)
        .line_height(t.typography.line_body)
        .class(class)
        .width(Length::Fill)
        .wrapping();
    let height = size * t.typography.line_body * MAX_LINES;
    container(container(scroll(theme, text).height(Length::Shrink)).max_height(height))
        .padding(t.space.md.0)
        .width(Length::Fill)
        .class(ContainerClass::Well)
        .into()
}

/// Copy search, as wide as it can be, and Save preset
fn actions<'a>(theme: &SiftTheme, draft: &Draft) -> Element<'a, Event> {
    let t = theme.tokens();
    let action = |icon, text, class, press: Option<Event>, width| {
        // Disabled text says more than its colour alone
        let tint = match (class, &press) {
            (_, None) => TextClass::Disabled,
            (ButtonClass::Primary, _) => TextClass::OnAccent,
            _ => TextClass::Body,
        };
        let label = Label::new(theme, FontRole::Value, t.typography.label_size.0, text);
        let content = row![icons::icon(icon, t.icon.sm, tint), label]
            .spacing(t.space.sm.0)
            .align_y(Alignment::Center);
        let button = button(container(content).center_x(width).center_y(Length::Fill))
            .padding([0.0, t.space.xl.0])
            .height(t.control.action_height.0)
            .class(class);
        control(button, press)
    };
    // Stays as it is while the string of a change is on its way, which takes
    // less than a blink; pressing it then does nothing
    let fits = draft.result().is_some_and(status::fits);
    let copy = action(
        icons::copy(),
        "Copy search",
        ButtonClass::Primary,
        fits.then_some(Event::Copy),
        Length::Fill,
    );
    let save = action(
        icons::save(),
        "Save preset",
        ButtonClass::Secondary,
        (!draft.is_empty()).then_some(Event::NamePreset),
        Length::Shrink,
    );
    row![copy, save.id(board::SAVE)]
        .spacing(t.space.md.0)
        .into()
}

/// The field for a preset's name; saving over a preset says so
fn name_row<'a>(theme: &SiftTheme, naming: &'a Naming, overwrites: bool) -> Element<'a, Event> {
    let t = theme.tokens();
    let save = naming.name().map(|_| Event::SavePreset);
    let field = field(theme, "Preset name", &naming.typed, t.space.md.0)
        .id(board::NAME)
        .on_input(Event::Name)
        .on_submit_maybe(save.clone());
    let label = if overwrites { "Overwrite" } else { "Save" };
    row![
        field,
        control(text_button(theme, label, ButtonClass::Primary), save),
        control(
            text_button(theme, "Cancel", ButtonClass::Secondary),
            Some(Event::CancelName)
        ),
    ]
    .spacing(t.space.md.0)
    .align_y(Alignment::Center)
    .into()
}
