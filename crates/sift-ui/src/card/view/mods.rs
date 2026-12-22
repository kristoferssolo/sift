//! The mod list: a checkbox, the mod text and its bounds on every row, or
//! only the text of a mod the search ignores

use iced::{
    Alignment, Length, Padding,
    alignment::Horizontal,
    widget::{TextInput, checkbox, column, container, mouse_area, row, space, text_input},
};
use sift_widgets::{
    Element,
    fonts::FontRole,
    theme::{ContainerClass, SiftTheme, TextClass},
    widget::Label,
};

use crate::card::{
    CardMessage,
    metrics::Metrics,
    model::{ModEntry, ModLine, ModRow},
};

/// The sunken list of `mods`
pub(super) fn mods<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    mods: impl Iterator<Item = ModEntry<'a>>,
) -> Element<'a, CardMessage> {
    let t = theme.tokens();
    let rows = mods.map(|entry| match entry {
        ModEntry::Filter {
            index,
            included,
            row,
        } => mod_row(theme, metrics, index, included, row),
        ModEntry::Unsearchable(lines) => unsearchable_row(theme, metrics, lines),
    });
    container(column(rows))
        .padding([t.space.xs.0, t.space.md.0])
        .class(ContainerClass::Sunken)
        .into()
}

/// One mod: a checkbox and the mod text, then its min and max bounds
fn mod_row<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    index: usize,
    included: bool,
    line: &'a ModRow,
) -> Element<'a, CardMessage> {
    let t = theme.tokens();
    let text = mod_text(theme, included, &line.lines);
    let toggle = checkbox(included)
        .size(t.toggle.knob.0)
        .on_toggle(move |_| CardMessage::ToggleMod(index));
    let label = mouse_area(
        row![toggle, text]
            .spacing(t.space.md.0)
            .align_y(Alignment::Center)
            .padding(Padding::ZERO.right(t.space.sm.0))
            .width(Length::Fill),
    )
    .on_press(CardMessage::ToggleMod(index));
    let bounds = row![
        bound(theme, metrics, "min", &line.min)
            .on_input(move |value| CardMessage::Min(index, value)),
        bound(theme, metrics, "max", &line.max)
            .on_input(move |value| CardMessage::Max(index, value)),
    ]
    .spacing(t.space.xs.0);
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
) -> Element<'a, CardMessage> {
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
fn mod_text<'a>(theme: &SiftTheme, included: bool, lines: &[ModLine]) -> Element<'a, CardMessage> {
    let t = theme.tokens();
    let size = t.typography.label_size.0;
    let (role, value_class, class) = if included {
        (FontRole::Value, TextClass::Accent, TextClass::AccentStrong)
    } else {
        (FontRole::Numeric, TextClass::Dim, TextClass::Dim)
    };
    column(lines.iter().map(|line| {
        let value = line
            .value
            .as_deref()
            .map(|value| Label::new(theme, role, size, value).class(value_class));
        let stat = Label::new(theme, FontRole::Body, size, line.text.as_str())
            .class(class)
            .wrapping();
        row![value, stat].spacing(t.space.xs.0).into()
    }))
    .into()
}

/// A bound field: centred and control-height
fn bound<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    placeholder: &str,
    value: &'a str,
) -> TextInput<'a, CardMessage, SiftTheme> {
    let t = theme.tokens();
    let size = t.typography.label_size.0;
    // Text inputs size by their padding; this centres a line of label text
    // in a control-height field
    let pad_y = size.mul_add(-t.typography.line_tight, t.control.height.0) / 2.0;
    text_input(placeholder, value)
        .font(FontRole::Body.font(t))
        .size(size)
        .line_height(t.typography.line_tight)
        .align_x(Horizontal::Center)
        .padding([pad_y.max(0.0), 0.0])
        .width(metrics.bound_width)
}
