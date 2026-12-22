//! The filter file with its history, and the item with Save

use iced::{
    Alignment, Length,
    widget::{button, container, row},
};
use sift_core::filter_editor::{FilterAction, FilterView};
use sift_widgets::{
    Element,
    fonts::FontRole,
    icons,
    theme::{ButtonClass, ContainerClass, TextClass},
    widget::Label,
};

use crate::tabs::{
    filter::{ItemHead, Message, prompt::backup_age, view::Show},
    parts::{self, Choice, icon_button, picker},
};

/// Room for "Saved" beside its icon, as in the mock
const SAVE_WIDTH: f32 = 85.0;

/// The file's name, whether it has unsaved edits, undo and redo, and the
/// versions to go back to
pub(super) fn file_bar<'a>(show: Show<'_>, filter: &FilterView) -> Element<'a, Message> {
    let t = show.theme.tokens();
    let name = show
        .text(TextClass::Dim, filter.file.as_str())
        .wrapping()
        .width(Length::Fill);
    let unsaved = if show.metrics.compact {
        "Unsaved"
    } else {
        "Unsaved changes"
    };
    let unsaved = filter
        .modified
        .then(|| show.text(TextClass::Warning, unsaved));
    let step = |icon, name, action, enabled: bool| {
        let message = enabled.then(|| Message::ask(show.game, action));
        icon_button(&show.theme, t.control.row_height, icon, name, message)
    };
    let bar = row![
        icons::icon(icons::file(), t.icon.md, TextClass::Dim),
        name,
        unsaved,
        step(icons::undo(), "Undo", FilterAction::Undo, filter.can_undo),
        step(icons::redo(), "Redo", FilterAction::Redo, filter.can_redo),
        backups(show, filter),
    ]
    .spacing(t.space.md.0)
    .align_y(Alignment::Center);
    container(bar)
        .padding([t.space.xs.0, show.metrics.pad_x])
        .class(ContainerClass::Sunken)
        .into()
}

/// The versions that saves replaced, once there are any
fn backups<'a>(show: Show<'_>, filter: &FilterView) -> Option<Element<'a, Message>> {
    if filter.backups.is_empty() {
        return None;
    }
    let choices = filter
        .backups
        .iter()
        .map(|&taken| Choice {
            value: taken,
            label: backup_age(taken, show.now),
        })
        .collect();
    let game = show.game;
    let list = picker(&show.theme, choices, None, move |taken| {
        Message::PickBackup(game, taken)
    });
    Some(
        list.placeholder("Backups")
            .on_open(Message::ListBackups)
            .into(),
    )
}

/// The item as on the price tab, with Save in place of the verdict
pub(super) fn item_band<'a>(
    show: Show<'_>,
    item: &ItemHead,
    modified: bool,
) -> Element<'a, Message> {
    let theme = &show.theme;
    let t = theme.tokens();
    let price = item
        .estimate
        .as_ref()
        .map(|price| parts::estimate(theme, price));
    let band = row![
        parts::art(theme, show.metrics),
        parts::names(theme, &item.name, item.rarity, item.base.as_deref()),
        price,
        save(show, modified),
    ]
    .spacing(t.space.lg.0)
    .align_y(Alignment::Center)
    .padding([t.space.md.0, show.metrics.pad_x]);
    container(band).class(ContainerClass::Raised).into()
}

/// Save, which reads "Saved" while there is nothing to write
fn save<'a>(show: Show<'_>, modified: bool) -> Element<'a, Message> {
    let t = show.theme.tokens();
    let (label, tint) = if modified {
        ("Save", TextClass::OnAccent)
    } else {
        ("Saved", TextClass::Disabled)
    };
    let size = t.typography.label_size.0;
    let content = row![
        icons::icon(icons::save(), t.icon.md, tint),
        Label::new(&show.theme, FontRole::Value, size, label),
    ]
    .spacing(t.space.sm.0)
    .align_y(Alignment::Center);
    let save = modified.then(|| Message::ask(show.game, FilterAction::Save));
    button(container(content).center(Length::Fill))
        .padding(0)
        .width(SAVE_WIDTH)
        .height(t.control.action_height.0)
        .class(ButtonClass::Primary)
        .on_press_maybe(save)
        .into()
}
