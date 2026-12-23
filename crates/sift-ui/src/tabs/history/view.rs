//! The history tab's widgets, laid out as in its mock

use iced::{
    Alignment, Length, Padding,
    alignment::Horizontal,
    widget::{button, column, container, responsive, row, sensor, space},
};
use sift_core::history::{Checks, PastCheck, Problem};
use sift_theme::Px;
use sift_widgets::{
    Element,
    fonts::FontRole,
    icons,
    theme::{ButtonClass, ContainerClass, SiftTheme, TextClass},
    widget::{Fill, FocusWalk, Focusable, Keyed, Label, hairline},
};

use crate::tabs::{
    Context,
    history::{Event, SEARCH, State, days::Today},
    parts::{message, scroll, search_field},
    price::{metrics::Metrics, text},
    reveal,
};

/// Smallest height of the list before the whole tab scrolls: a day and its
/// first two rows
const MIN_LIST: f32 = 125.0;

/// The well of an item's art, as in the mock
const WELL_WIDTH: f32 = 32.0;
const WELL_HEIGHT: f32 = 36.0;
const ART_WIDTH: Px = Px(24.0);
const ART_HEIGHT: Px = Px(29.0);

/// Widths of the price and age columns, as in the mock
const COST_WIDTH: f32 = 108.0;
const AGE_WIDTH: f32 = 75.0;

/// The selected game's checks
pub(super) fn history(state: &State, context: Context) -> Element<'_, Event> {
    let theme = context.theme;
    let game = theme.game();
    let view = responsive(move |size| {
        let metrics = Metrics::new(theme.tokens(), size.width);
        let header = sensor(header(&theme, metrics, state))
            .key(game)
            .on_show(|_| Event::Refresh);
        let header = sensor(header).key(game).on_show(|_| Event::Shown);
        let body: Element<'_, Event> = match state.history.checks(game) {
            Checks::Loading => {
                column![header, message(&theme, "Loading recent checks…", None)].into()
            }
            Checks::Failed => {
                let retry = ("Try again", Event::Refresh);
                let text = "Couldn’t read recent checks.";
                column![header, message(&theme, text, Some(retry))].into()
            }
            Checks::Ready(checks) if checks.is_empty() => {
                let check = ("Price check", Event::PriceCheck);
                let text = "Check an item to see it here.";
                column![header, message(&theme, text, Some(check))].into()
            }
            Checks::Ready(_) => {
                let list = list(&theme, metrics, state, context.now);
                Fill::new(header, list, size.height, MIN_LIST).into()
            }
        };
        scroll(&theme, body).into()
    });
    FocusWalk::new(view).into()
}

/// The search field, and what went wrong last
fn header<'a>(theme: &SiftTheme, metrics: Metrics, state: &'a State) -> Element<'a, Event> {
    let t = theme.tokens();
    let ty = &t.typography;
    let label = |text| Label::new(theme, FontRole::Body, ty.label_size.0, text);
    let search = search_field(
        theme,
        SEARCH,
        "Find an item or base type",
        state.search(theme.game()),
        Event::Search,
    );
    let title = Label::new(theme, FontRole::Value, ty.title_size.0, "History");
    let find = row![title, search]
        .spacing(t.space.md.0)
        .align_y(Alignment::Center);
    let problem = state.history.problem.map(|problem| {
        let text = match problem {
            Problem::NotSaved => "Couldn’t save the last check",
            Problem::NotOpened => "Couldn’t open that item",
        };
        label(text).class(TextClass::Warning)
    });
    let about = label("Recent price checks").class(TextClass::Dim);
    let about = row![about.width(Length::Fill), problem].spacing(t.space.md.0);
    column![find, about]
        .spacing(t.space.md.0)
        .padding(Padding::from([t.space.md.0, metrics.pad_x]).bottom(t.space.sm.0))
        .into()
}

/// The checks that match the search text, below a heading for each day
fn list<'a>(theme: &SiftTheme, metrics: Metrics, state: &'a State, now: u64) -> Element<'a, Event> {
    let t = theme.tokens();
    let game = theme.game();
    let today = state.today(now);
    let current = state.current();
    let found: Vec<_> = state.found(game).collect();
    if found.is_empty() {
        let clear = ("Clear search", Event::ClearSearch);
        return message(theme, "No items found.", Some(clear));
    }
    let days = found
        .chunk_by(|check, next| today.day_of(check) == today.day_of(next))
        .flat_map(|checks| {
            let day = checks.first().map(|check| today.day_of(check));
            let heading = day.map(|day| heading(theme, today.heading(day)));
            let rows = checks.iter().enumerate().map(|(index, check)| {
                let look = Look {
                    open: current == Some(check.id),
                    striped: index % 2 == 1,
                };
                check_row(theme, metrics, check, look, today)
            });
            heading.into_iter().chain(rows)
        });
    let list = scroll(theme, column(days)).id(reveal::LIST);
    // Keyed, so what another search finds starts at the top
    let list = Keyed::new((game, state.search(game).to_owned()), list);
    container(list)
        .height(Length::Fill)
        .padding(Padding::from([0.0, metrics.pad_x]).bottom(t.space.xs.0))
        .into()
}

fn heading<'a>(theme: &SiftTheme, day: String) -> Element<'a, Event> {
    let t = theme.tokens();
    let day = Label::new(theme, FontRole::Value, t.typography.caption_size.0, day);
    let day = container(day.class(TextClass::Dim))
        .padding([t.space.sm.0, t.space.md.0])
        .width(Length::Fill)
        .class(ContainerClass::Sunken);
    column![hairline(theme), day, hairline(theme)].into()
}

/// How a check's row shows
#[derive(Clone, Copy)]
struct Look {
    /// Its item is the one in the price tab
    open: bool,
    striped: bool,
}

/// Name, base type, price and age; the row opens the item
fn check_row<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    check: &PastCheck,
    Look { open, striped }: Look,
    today: Today,
) -> Element<'a, Event> {
    let t = theme.tokens();
    let ty = &t.typography;
    let class = |class| {
        if check.unreadable {
            TextClass::Disabled
        } else {
            class
        }
    };
    let art = container(icons::art(ART_WIDTH, ART_HEIGHT))
        .center_x(WELL_WIDTH)
        .center_y(WELL_HEIGHT)
        .class(ContainerClass::Well);
    let name = Label::new(theme, FontRole::Value, ty.label_size.0, check.name.as_str())
        .class(class(TextClass::Body))
        .wrapping();
    let caption = |text| Label::new(theme, FontRole::Body, ty.caption_size.0, text);
    let base = check.base.clone();
    let base = base.map(|base| caption(base).class(class(TextClass::Dim)).wrapping());
    let price = match &check.price {
        Some(_) => TextClass::Accent,
        None => TextClass::Dim,
    };
    let cost = text::shown(check.price.as_ref());
    let cost = Label::new(theme, FontRole::Price, ty.title_size.0, cost)
        .class(class(price))
        .width(COST_WIDTH)
        .align(Horizontal::Right)
        .wrapping();
    let age = caption(today.time(check))
        .class(class(TextClass::Dim))
        .align(Horizontal::Right);
    let names = column![name, base].width(Length::Fill);
    let content = if metrics.compact {
        row![art, names, column![cost, age].align_x(Alignment::End)]
    } else {
        // A row that does not open keeps its columns in place
        let leads_on: Element<'a, Event> = if check.unreadable {
            space().width(t.icon.sm.0).into()
        } else {
            icons::icon(icons::chevron_right(), t.icon.sm, TextClass::Dim)
        };
        row![art, names, cost, age.width(AGE_WIDTH), leads_on]
    };
    let pad_y = (t.listing.row_height.0 - WELL_HEIGHT) / 2.0;
    let press = (!check.unreadable).then_some(Event::Open(check.id));
    let content = content.spacing(t.space.md.0).align_y(Alignment::Center);
    let button = button(content)
        .padding([pad_y, t.space.md.0])
        .width(Length::Fill)
        .class(ButtonClass::Row { open })
        .on_press_maybe(press.clone());
    let row = container(Focusable::button(button, press)).class(if striped {
        ContainerClass::Stripe
    } else {
        ContainerClass::Transparent
    });
    if open {
        row.id(reveal::OPEN_ROW).into()
    } else {
        row.into()
    }
}
