//! The suggested changes, with the boxes that tick them

use iced::{
    Alignment, Length, Padding,
    alignment::Horizontal,
    widget::{
        Button, button, checkbox, column, container, row,
        text::{LineHeight, Shaping},
    },
};
use sift_core::audit::{Audit, Category, Change, Direction};
use sift_widgets::{
    Element,
    fonts::FontRole,
    theme::{ButtonClass, ContainerClass, SiftTheme, TextClass},
    widget::{Keyed, Label, hairline},
};

use crate::tabs::{
    economy::{Event, view::Show, wording},
    parts::{control, message, scroll},
};

/// Height of an item's row, as in the mock
const ROW_HEIGHT: f32 = 34.0;

/// The suggested changes in the height that is left, raises first
pub(super) fn changes<'a>(
    show: Show<'_>,
    list: &Audit,
    category: Option<&Category>,
) -> Element<'a, Event> {
    let shown = category.filter(|category| !category.changes.is_empty());
    let Some(category) = shown else {
        let text = wording::nothing(category, &list.categories);
        return container(message(show.theme, text, None))
            .height(Length::Fill)
            .into();
    };
    let groups = [Direction::Raise, Direction::Lower].map(|direction| {
        let of = |change: &&Change| change.direction == direction;
        let changes: Vec<_> = category.changes.iter().filter(of).collect();
        let heading = (!changes.is_empty()).then(|| group(show, category, direction, &changes));
        let rows = changes.into_iter().enumerate().map(|(index, change)| {
            let row = change_row(show, category, change);
            let striped = index % 2 == 1;
            let class = if striped {
                ContainerClass::Stripe
            } else {
                ContainerClass::Transparent
            };
            container(row).class(class).into()
        });
        column(heading.into_iter().chain(rows)).into()
    });
    let list = column(groups).spacing(show.theme.tokens().space.md.0);
    // Keyed, so another category starts at the top
    let key = (show.theme.game(), category.kind.clone());
    let list = Keyed::new(key, scroll(show.theme, list));
    let list = container(list)
        .height(Length::Fill)
        .padding([0.0, show.metrics.pad_x]);
    column![headings(show, category), list]
        .height(Length::Fill)
        .into()
}

/// How many of some changes are ticked
fn ticked(show: Show<'_>, category: &Category, changes: &[&Change]) -> usize {
    let is_ticked = |change: &&&Change| show.board.is_ticked(&category.kind, change);
    changes.iter().filter(is_ticked).count()
}

/// The box that ticks everything, and the names of the columns
fn headings<'a>(show: Show<'_>, category: &Category) -> Element<'a, Event> {
    let t = show.theme.tokens();
    let metrics = show.metrics;
    let all: Vec<_> = category.changes.iter().collect();
    let on = ticked(show, category, &all);
    let every = on == all.len();
    let press = Event::TickAll {
        only: None,
        on: !every,
    };
    let heading = |text| show.caption(TextClass::Dim, text);
    let item = row![tick(show, on > 0, every, &press), heading("Item")]
        .spacing(metrics.gap)
        .align_y(Alignment::Center);
    let item = switch(item, metrics.row(0.0), t.control.row_height.0);
    let column = |text, width| heading(text).width(width).align(Horizontal::Center);
    let price = metrics
        .price
        .map(|width| heading("Price").width(width).align(Horizontal::Right));
    let names = row![
        control(item, Some(press)),
        price,
        column("Current", metrics.current),
        column("Suggested", metrics.suggested),
    ]
    .spacing(metrics.gap)
    .align_y(Alignment::Center)
    .padding(Padding::ZERO.right(metrics.row_pad[1]));
    container(column![names, hairline(show.theme)])
        .padding([0.0, metrics.pad_x])
        .into()
}

/// The heading of the changes that go one way, which ticks all of them
fn group<'a>(
    show: Show<'_>,
    category: &Category,
    direction: Direction,
    changes: &[&Change],
) -> Element<'a, Event> {
    let t = show.theme.tokens();
    let on = ticked(show, category, changes);
    let every = on == changes.len();
    let press = Event::TickAll {
        only: Some(direction),
        on: !every,
    };
    let name = match direction {
        Direction::Raise => "Raise tier",
        Direction::Lower => "Lower tier",
    };
    let count = format!("{on} / {}", changes.len());
    let content = row![
        tick(show, on > 0, every, &press),
        show.value(TextClass::Body, name).width(Length::Fill),
        show.caption(TextClass::Body, count),
    ]
    .spacing(show.metrics.gap)
    .align_y(Alignment::Center);
    let padding = show.metrics.row(t.space.sm.0);
    container(control(
        switch(content, padding, Length::Shrink),
        Some(press),
    ))
    .class(ContainerClass::Sunken)
    .into()
}

/// Name, price, current and suggested tier; pressing the row ticks it
fn change_row<'a>(show: Show<'_>, category: &Category, change: &Change) -> Element<'a, Event> {
    let t = show.theme.tokens();
    let metrics = show.metrics;
    let on = show.board.is_ticked(&category.kind, change);
    let press = Event::Tick {
        base: change.base.clone(),
        on: !on,
    };
    let hides = wording::hides(change.hides).map(|text| show.caption(TextClass::Warning, text));
    let name = show.text(TextClass::Body, change.base.as_str()).wrapping();
    let name = row![name, hides]
        .spacing(t.space.md.0)
        .align_y(Alignment::Center)
        .wrap();
    let unit = wording::unit(show.theme.game());
    let price = format!("{} {unit}", wording::amount(change.price));
    let price = show.value(TextClass::Accent, price);
    let (below, beside) = match metrics.price {
        Some(width) => (
            None,
            Some(price.width(width).align(Horizontal::Right).wrapping()),
        ),
        None => (Some(price), None),
    };
    let (arrow, class) = match change.direction {
        Direction::Raise => ('↑', TextClass::Positive),
        Direction::Lower => ('↓', TextClass::Negative),
    };
    let centred = |label: Label, width| label.width(width).align(Horizontal::Center);
    let content = row![
        tick(show, on, true, &press),
        column![name, below].width(Length::Fill),
        beside,
        centred(
            show.text(TextClass::Dim, change.from.as_str()),
            metrics.current
        ),
        centred(
            show.value(class, format!("{arrow} {}", change.to)),
            metrics.suggested
        ),
    ]
    .spacing(metrics.gap)
    .align_y(Alignment::Center);
    // At its smallest a row is as high as in the mock
    let line = t.typography.label_size.0 * t.typography.line_tight;
    let pad_y = ((ROW_HEIGHT - line) / 2.0).max(t.space.xs.0);
    let row = switch(content, metrics.row(pad_y), Length::Shrink);
    control(row, Some(press)).into()
}

/// The box of a switch: ticked, or crossed by a line unless `every` change
/// it stands for is
fn tick<'a>(show: Show<'_>, on: bool, every: bool, press: &Event) -> Element<'a, Event> {
    let t = show.theme.tokens();
    let press = press.clone();
    let mark = checkbox(on)
        .size(t.toggle.knob.0)
        .spacing(0)
        .on_toggle(move |_| press.clone());
    if every {
        return mark.into();
    }
    mark.icon(checkbox::Icon {
        font: FontRole::Value.font(t),
        code_point: '–',
        size: Some(t.toggle.knob.0.into()),
        line_height: LineHeight::default(),
        shaping: Shaping::Basic,
    })
    .into()
}

/// A whole row that is one switch
fn switch<'a>(
    content: impl Into<Element<'a, Event>>,
    padding: impl Into<Padding>,
    height: impl Into<Length>,
) -> Button<'a, Event, SiftTheme> {
    button(container(content).align_y(Alignment::Center))
        .padding(padding)
        .height(height)
        .width(Length::Fill)
        .class(ButtonClass::Row { open: false })
}
