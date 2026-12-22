//! The mod list: a checkbox, the mod text and its bounds on every row

use iced::{
    Alignment, Length, Padding,
    alignment::Horizontal,
    widget::{TextInput, checkbox, column, container, mouse_area, row, text_input},
};
use sift_widgets::{
    Element,
    fonts::FontRole,
    theme::{ContainerClass, SiftTheme, TextClass},
    widget::Label,
};

use crate::card::{CardMessage, metrics::Metrics, model::ModRow};

/// The sunken list of `mods`, each with whether the search includes it
pub(super) fn mods<'a>(
    theme: &SiftTheme,
    metrics: Metrics,
    mods: impl Iterator<Item = (bool, &'a ModRow)>,
) -> Element<'a, CardMessage> {
    let t = theme.tokens();
    let rows = mods
        .enumerate()
        .map(|(index, (included, line))| mod_row(theme, metrics, index, included, line));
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
    let size = t.typography.label_size.0;
    let (role, value_class, class) = if included {
        (FontRole::Value, TextClass::Accent, TextClass::AccentStrong)
    } else {
        (FontRole::Numeric, TextClass::Dim, TextClass::Dim)
    };
    let text = column(line.lines.iter().map(|line| {
        let value = line
            .value
            .as_deref()
            .map(|value| Label::new(theme, role, size, value).class(value_class));
        let stat = Label::new(theme, FontRole::Body, size, line.text.as_str())
            .class(class)
            .wrapping();
        row![value, stat].spacing(t.space.xs.0).into()
    }));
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
