//! The settings tab's widgets, laid out as in its mock

mod fields;
mod header;

use iced::{
    Alignment, Length, Padding,
    widget::{column, container, responsive, row, sensor, space},
};
use sift_core::settings::{FileState, SaveState, Unusable};
use sift_game::Game;
use sift_widgets::{
    Element,
    fonts::FontRole,
    theme::{ButtonClass, SiftTheme, TextClass},
    widget::{FocusWalk, KeyCapture, Keyed, Label, StartAt, hairline},
};

use crate::tabs::{
    parts::{control, message, scroll, text_button},
    price::metrics::Metrics,
    settings::{
        Event, State,
        form::{Form, status},
        keys,
        view::header::header,
    },
};

/// The selected game's settings
pub(super) fn settings(state: &State, theme: SiftTheme) -> Element<'_, Event> {
    let game = theme.game();
    let view = responsive(move |size| {
        let metrics = Metrics::new(theme.tokens(), size.width);
        let content = match state.settings.file {
            FileState::Loading => message(&theme, "Loading profiles…", None),
            FileState::Unusable(why) => unusable(&theme, why),
            FileState::Ready => ready(&theme, metrics, state),
        };
        // Showing the tab looks for new filter files and leagues
        sensor(container(content).height(Length::Fill))
            .key(game)
            .on_show(|_| Event::Refresh)
            .into()
    });
    let view = KeyCapture::new(FocusWalk::new(view));
    let form = state.forms.get(game);
    match form {
        Form {
            binding: Some(_), ..
        } => view.capturing(keys::event, Event::CancelBind).into(),
        Form {
            naming: Some(_), ..
        } => view.on_escape(Event::CancelName).into(),
        _ => view.into(),
    }
}

/// The settings file as it is stays on disk
fn unusable<'a>(theme: &SiftTheme, why: Unusable) -> Element<'a, Event> {
    let text = match why {
        Unusable::Newer => "A newer Sift wrote these settings. They are unchanged.",
        Unusable::Damaged | Unusable::Refused => {
            "Couldn’t read profiles. Your settings are unchanged."
        }
    };
    let retry = message(theme, text, Some(("Try again", Event::Reload)));
    let start_over = (why == Unusable::Damaged).then(|| {
        let space = &theme.tokens().space;
        let text = "Or keep the damaged file under another name and use new settings.";
        let start = message(theme, text, Some(("Start over", Event::StartOver)));
        container(start).padding(Padding::ZERO.bottom(space.xxl.0))
    });
    column![retry, start_over].into()
}

fn ready<'a>(theme: &SiftTheme, metrics: Metrics, state: &'a State) -> Element<'a, Event> {
    let game = theme.game();
    let form = state.forms.get(game);
    let shown = state.game(game);
    let header = header(theme, metrics, state);
    let Some(active) = &shown.active else {
        let new = form
            .naming
            .is_none()
            .then_some(("New profile", Event::NewProfile));
        let text = "Create a profile for this game.";
        let empty = message(theme, text, new);
        return column![
            header,
            empty,
            space::vertical(),
            footer(theme, metrics, state)
        ]
        .into();
    };
    let fields = fields::fields(theme, metrics, state);
    let profile = active.clone();
    let list = scroll(theme, fields)
        .on_scroll(move |view| Event::Scrolled(profile.clone(), view.absolute_offset().y));
    // Keyed, so each profile starts where the form says
    let list = StartAt::new(form.offset(active), list);
    let list = Keyed::new((game, active.clone()), list);
    column![header, list, footer(theme, metrics, state)].into()
}

/// Whether the changes are saved, or what the last request came to
fn footer<'a>(theme: &SiftTheme, metrics: Metrics, state: &State) -> Element<'a, Event> {
    let t = theme.tokens();
    let game = theme.game();
    let caption = |text: String, class| {
        Label::new(theme, FontRole::Body, t.typography.caption_size.0, text).class(class)
    };
    let save = state.settings.save;
    let retry = (save == SaveState::Failed).then(|| {
        let button = text_button(theme, "Try again", ButtonClass::Secondary);
        control(button, Some(Event::Refresh))
    });
    let label = match game {
        Game::Poe1 => "PoE 1",
        Game::Poe2 => "PoE 2",
    };
    let active = state.game(game).active.as_deref();
    let about = active.map_or_else(|| label.to_owned(), |name| format!("{label} · {name}"));
    let status = status(state.forms.get(game).notice, save).into_iter();
    let status = status.map(|(text, class)| caption(text.to_owned(), class).wrapping().into());
    let line = row![
        column(status).width(Length::Fill),
        retry,
        caption(about, TextClass::Dim)
    ]
    .spacing(t.space.md.0)
    .align_y(Alignment::Center);
    column![
        hairline(theme),
        container(line).padding([t.space.md.0, metrics.pad_x])
    ]
    .into()
}
