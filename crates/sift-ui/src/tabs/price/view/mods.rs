//! The mod list: a checkbox, the mod text and its bounds on every row, or
//! only the text of a mod the search ignores

use iced::{
    Alignment, Length, Padding,
    alignment::Horizontal,
    widget::{checkbox, column, container, row, space, text_input},
};
use sift_widgets::{
    Element,
    fonts::FontRole,
    theme::{ContainerClass, SiftTheme, TextClass, TextInputClass},
    widget::{FieldActions, Label, NumberField, SwitchRow},
};

use crate::tabs::price::{
    Message, Side,
    card::Card,
    line::ModLine,
    metrics::Metrics,
    mods::{ModChange, ModEntry, ModRow},
};

/// The recessed list of the item's mods
pub(super) fn mods<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    card: &'a Card,
) -> Element<'a, Message> {
    let t = theme.tokens();
    let rows = card.mod_entries().map(|entry| match entry {
        ModEntry::Filter {
            index,
            included,
            row,
            edited,
        } => {
            let send = move |change| card.change(index, change);
            mod_row(theme, metrics, send, included, row, edited)
        }
        ModEntry::Unsearchable(lines) => unsearchable_row(theme, metrics, lines),
    });
    container(column(rows))
        .padding([t.space.xs.0, t.space.md.0])
        .class(ContainerClass::Well)
        .into()
}

/// One mod: a checkbox and the mod text, then its min and max bounds if it
/// has a roll
fn mod_row<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    send: impl Fn(ModChange) -> Message + Copy + 'a,
    included: bool,
    line: &'a ModRow,
    edited: Option<Side>,
) -> Element<'a, Message> {
    let t = theme.tokens();
    let text = mod_text(theme, included, &line.lines);
    let toggle = checkbox(included)
        .size(t.toggle.knob.0)
        .on_toggle(move |_| send(ModChange::Toggle));
    let label = SwitchRow::new(
        row![toggle, text]
            .spacing(t.space.md.0)
            .align_y(Alignment::Center)
            .padding(Padding::ZERO.right(t.space.sm.0))
            .width(Length::Fill),
        send(ModChange::Toggle),
    );
    let bound = |side| bound(theme, metrics, send, line, side, edited == Some(side));
    let bounds: Element<'a, Message> = if line.rolls {
        row![bound(Side::Min), bound(Side::Max)]
            .spacing(t.space.xs.0)
            .into()
    } else {
        space().height(t.control.height.0).into()
    };
    row![label, bounds]
        .align_y(Alignment::Center)
        .padding([t.space.xxs.0, 0.0])
        .into()
}

/// A mod the search ignores: its text, aligned with the other mods, and a
/// note where the bounds would be
fn unsearchable_row<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    lines: &[ModLine],
) -> Element<'a, Message> {
    let t = theme.tokens();
    let note = Label::new(
        theme,
        FontRole::Body,
        t.typography.caption_size.0,
        "Not searchable",
    )
    .class(TextClass::Dim)
    .wrapping();
    let bounds_width = metrics.bound_width.mul_add(2.0, t.space.xs.0);
    row![
        space().width(t.toggle.knob.0).height(t.control.height.0),
        container(mod_text(theme, false, lines))
            .width(Length::Fill)
            .padding(Padding::ZERO.left(t.space.md.0).right(t.space.sm.0)),
        container(note).center_x(bounds_width),
    ]
    .align_y(Alignment::Center)
    .padding([t.space.xxs.0, 0.0])
    .into()
}

/// The lines of a mod, each with its roll emphasised when `included`
fn mod_text<'a>(theme: &SiftTheme, included: bool, lines: &[ModLine]) -> Element<'a, Message> {
    let t = theme.tokens();
    let text_size = t.typography.label_size.0;
    let (role, value_class, class) = if included {
        (FontRole::Value, TextClass::Accent, TextClass::AccentStrong)
    } else {
        (FontRole::Numeric, TextClass::Dim, TextClass::Dim)
    };
    column(lines.iter().map(|line| {
        let value = line
            .value
            .as_deref()
            .map(|value| Label::new(theme, role, text_size, value).class(value_class));
        let stat = Label::new(theme, FontRole::Body, text_size, line.text.as_str())
            .class(class)
            .wrapping();
        row![value, stat].spacing(t.space.xs.0).into()
    }))
    .into()
}

/// The field of one bound: centred and control-height, and outlined while
/// its text is no bound
fn bound<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    send: impl Fn(ModChange) -> Message + Copy + 'a,
    row: &'a ModRow,
    side: Side,
    edited: bool,
) -> Element<'a, Message> {
    let t = theme.tokens();
    let text_size = t.typography.label_size.0;
    // Text inputs size by their padding; this centres a line of label text
    // in a control-height field
    let pad_y = text_size.mul_add(-t.typography.line_tight, t.control.height.0) / 2.0;
    let placeholder = match side {
        Side::Min => "min",
        Side::Max => "max",
    };
    let value = row.bounds.text(side);
    let class = if row.bounds.is_unusable(side) {
        TextInputClass::Invalid
    } else {
        TextInputClass::Field
    };
    let input = text_input(placeholder, value)
        .on_input(move |text| send(ModChange::Type(side, text)))
        .font(FontRole::Body.font(t))
        .size(text_size)
        .line_height(t.typography.line_tight)
        .align_x(Horizontal::Center)
        .padding([pad_y.max(0.0), 0.0])
        .width(metrics.bound_width)
        .class(class);
    let actions = FieldActions {
        focus: send(ModChange::Focus(side)),
        step: Box::new(move |steps| send(ModChange::Step(side, steps))),
        clear: send(ModChange::Type(side, String::new())),
        switch: send(ModChange::Toggle),
        cancel: edited.then(|| send(ModChange::Cancel)),
    };
    NumberField::new(input, value, actions).into()
}
