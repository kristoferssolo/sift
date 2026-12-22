//! Pieces that more than one tab shows

use std::fmt;

use iced::{
    Alignment, Length,
    widget::{
        Button, Column, PickList, button, column, container, pick_list,
        scrollable::{Direction, Scrollable, Scrollbar},
        svg::Handle,
        tooltip,
    },
};
use sift_core::price_check::Estimate;
use sift_theme::Px;
use sift_widgets::{
    Element,
    fonts::FontRole,
    icons,
    theme::{ButtonClass, ContainerClass, SiftTheme, TextClass},
    widget::Label,
};

use crate::tabs::price::{metrics::Metrics, text};

/// The item's art in its well; a narrow tab has no room for it
pub(super) fn art<'a, Message: 'a>(
    theme: &SiftTheme,
    metrics: Metrics,
) -> Option<Element<'a, Message>> {
    let art = &theme.tokens().art;
    (!metrics.compact).then(|| {
        container(icons::art(art.item_width, art.item_height))
            .center_x(art.well_width.0)
            .center_y(art.well_height.0)
            .class(ContainerClass::Well)
            .into()
    })
}

/// The item's name in the colour of its rarity above its base type
pub(super) fn names<'a, Message: 'a>(
    theme: &SiftTheme,
    name: &str,
    rarity: TextClass,
    base: Option<&str>,
) -> Column<'a, Message, SiftTheme> {
    let name = Label::display(theme, name).class(rarity).wrapping();
    let size = theme.tokens().typography.label_size.0;
    let base = base.map(|base| {
        Label::new(theme, FontRole::Body, size, base)
            .class(TextClass::Dim)
            .wrapping()
    });
    column![name, base].width(Length::Fill)
}

/// The estimated price above the source it must credit
pub(super) fn estimate<'a, Message: 'a>(
    theme: &SiftTheme,
    estimate: &Estimate,
) -> Element<'a, Message> {
    let ty = &theme.tokens().typography;
    let value = text::estimate(estimate);
    column![
        Label::new(theme, FontRole::Price, ty.estimate_size.0, value).class(TextClass::Accent),
        Label::new(theme, FontRole::Body, ty.caption_size.0, estimate.credit)
            .class(TextClass::Disabled),
    ]
    .align_x(Alignment::End)
    .into()
}

/// `content` behind a thin vertical scrollbar
pub(super) fn scroll<'a, Message>(
    theme: &SiftTheme,
    content: impl Into<Element<'a, Message>>,
) -> Scrollable<'a, Message, SiftTheme> {
    let width = theme.tokens().space.sm.0;
    let bar = Scrollbar::new().width(width).scroller_width(width);
    Scrollable::with_direction(content, Direction::Vertical(bar)).height(Length::Fill)
}

/// A square button that is only an icon, named by its tooltip; without a
/// message it is disabled
pub(super) fn icon_button<'a, Message: Clone + 'a>(
    theme: &SiftTheme,
    side: Px,
    icon: Handle,
    name: &'static str,
    message: Option<Message>,
) -> Element<'a, Message> {
    let t = theme.tokens();
    let tint = message
        .as_ref()
        .map_or(TextClass::Disabled, |_| TextClass::Dim);
    let icon = container(icons::icon(icon, t.icon.sm, tint)).center(Length::Fill);
    let button: Button<'a, Message, SiftTheme> = button(icon)
        .padding(0)
        .width(side.0)
        .height(side.0)
        .class(ButtonClass::Secondary)
        .on_press_maybe(message);
    let name = Label::new(theme, FontRole::Body, t.typography.caption_size.0, name);
    let name = container(name.class(TextClass::Body))
        .padding([t.space.xs.0, t.space.md.0])
        .class(ContainerClass::Well);
    tooltip(button, name, tooltip::Position::Bottom)
        .gap(t.space.xs.0)
        .into()
}

/// A value under the name a pick list shows for it
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Choice<T> {
    pub(super) value: T,
    pub(super) label: String,
}

impl<T> fmt::Display for Choice<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

/// A pick list that shows the choice whose value is `selected`
pub(super) fn picker<'a, T, Message>(
    theme: &SiftTheme,
    choices: Vec<Choice<T>>,
    selected: Option<&T>,
    on_pick: impl Fn(T) -> Message + 'a,
) -> PickList<'a, Choice<T>, Vec<Choice<T>>, Choice<T>, Message, SiftTheme>
where
    T: Clone + PartialEq + 'a,
    Message: Clone + 'a,
{
    let t = theme.tokens();
    let selected = choices
        .iter()
        .find(|choice| Some(&choice.value) == selected)
        .cloned();
    pick_list(choices, selected, move |choice| on_pick(choice.value))
        .font(FontRole::Body.font(t))
        .text_size(t.typography.label_size.0)
        .text_line_height(t.typography.line_tight)
        .padding([t.space.sm.0, t.space.md.0])
}
