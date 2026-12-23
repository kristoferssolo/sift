//! The profile selector, and the questions below it

use iced::{
    Alignment, Length, Padding,
    widget::{column, container, row, space},
};
use sift_core::{filter_editor::Wanted, settings::Change};
use sift_widgets::{
    Element,
    fonts::FontRole,
    theme::{ButtonClass, ContainerClass, SiftTheme, TextClass},
    widget::{Focusable, Label},
};

use crate::tabs::{
    parts::{Choice, control, field, neighbours, picker, text_button},
    price::metrics::Metrics,
    settings::{Event, NAME, State, choices::file_name},
};

/// Widths of the profile selector, as the regex tab's presets
const PROFILE_WIDTH: f32 = 170.0;
const COMPACT_PROFILE_WIDTH: f32 = 116.0;

pub(super) fn header<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    state: &'a State,
) -> Element<'a, Event> {
    let form = state.forms.get(theme.game());
    let naming = form.naming.as_deref();
    column![
        profiles(theme, metrics, state),
        naming.map(|typed| below(theme, metrics, name_row(theme, typed))),
        question(theme, metrics, state).map(|question| below(theme, metrics, question)),
    ]
    .into()
}

fn below<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    content: Element<'a, Event>,
) -> Element<'a, Event> {
    let padding = Padding::from([0.0, metrics.pad_x]).top(theme.tokens().space.md.0);
    container(content).padding(padding).into()
}

/// The band with the profile in use
fn profiles<'a>(theme: &SiftTheme, metrics: Metrics, state: &State) -> Element<'a, Event> {
    let t = theme.tokens();
    let shown = state.game(theme.game());
    let label = Label::new(theme, FontRole::Value, t.typography.label_size.0, "Profile");
    let select = |name| Event::Choose(Change::SelectProfile(name));
    let list = shown.active.as_ref().map(|active| {
        let names: Vec<_> = shown.profiles.iter().map(|it| it.name.clone()).collect();
        let [previous, next] = neighbours(&names, active).map(|name| name.map(select));
        let choices = names.into_iter().map(|name| Choice {
            label: name.clone(),
            value: name,
        });
        let list = picker(theme, choices.collect(), Some(active), select);
        let list = list.width(if metrics.compact {
            COMPACT_PROFILE_WIDTH
        } else {
            PROFILE_WIDTH
        });
        Focusable::selector(list, previous, next)
    });
    let new = control(
        text_button(theme, "New profile", ButtonClass::Secondary),
        Some(Event::NewProfile),
    );
    let row = row![label.class(TextClass::Dim), list, space::horizontal(), new];
    container(row.spacing(t.space.md.0).align_y(Alignment::Center))
        .padding([t.space.md.0, metrics.pad_x])
        .width(Length::Fill)
        .class(ContainerClass::Sunken)
        .into()
}

/// The field for a new profile's name
fn name_row<'a>(theme: &SiftTheme, typed: &str) -> Element<'a, Event> {
    let t = theme.tokens();
    let field = field(theme, "Profile name", typed, t.space.md.0)
        .id(NAME)
        .on_input(Event::Name)
        .on_submit(Event::CreateProfile);
    let button = |label, class, event| control(text_button(theme, label, class), Some(event));
    row![
        field,
        button("Create", ButtonClass::Primary, Event::CreateProfile),
        button("Cancel", ButtonClass::Secondary, Event::CancelName),
    ]
    .spacing(t.space.md.0)
    .align_y(Alignment::Center)
    .into()
}

/// What to do about unsaved edits that keep another filter from opening
fn question<'a>(theme: &SiftTheme, metrics: Metrics, state: &State) -> Option<Element<'a, Event>> {
    let t = theme.tokens();
    let game = theme.game();
    let edited = state.edited(game)?;
    let file = &edited.file;
    let asked = state.forms.get(game).switch.is_some();
    let save = (
        "Save and switch",
        ButtonClass::Primary,
        Event::SaveAndSwitch,
    );
    let (text, answers) = match (asked, edited.wanted, &edited.notice) {
        (true, ..) => {
            let cancel = ("Cancel", ButtonClass::Secondary, Event::CancelSwitch);
            (format!("{file} has unsaved changes."), vec![save, cancel])
        }
        (false, Wanted::Open, _) => return None,
        // The filter editor says why and what to do about it
        (false, Wanted::Other, Some(_)) => {
            let show = (
                "Open filter editor",
                ButtonClass::Secondary,
                Event::ShowFilter,
            );
            (format!("{file} is not saved yet."), vec![show])
        }
        (false, Wanted::Other, None) => {
            let next = state.game(game).chosen.filter.as_deref().map(file_name);
            let next = next.unwrap_or_else(|| "The next filter".to_owned());
            let text = format!("{next} opens once the changes to {file} are saved.");
            (text, vec![save])
        }
    };
    let text = Label::new(theme, FontRole::Body, t.typography.label_size.0, text)
        .class(TextClass::Warning)
        .width(Length::Fill)
        .wrapping();
    let answers = answers
        .into_iter()
        .map(|(label, class, event)| control(text_button(theme, label, class), Some(event)).into());
    let answers = row(answers).spacing(t.space.md.0);
    Some(if metrics.compact {
        column![text, answers].spacing(t.space.sm.0).into()
    } else {
        row![text, answers]
            .spacing(t.space.md.0)
            .align_y(Alignment::Center)
            .into()
    })
}
