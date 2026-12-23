//! Pieces that more than one tab shows

use std::fmt;

use iced::{
    Alignment, Length, Padding,
    advanced::widget::Id,
    widget::{
        Button, Column, PickList, TextInput, button, column, container, pick_list, row,
        scrollable::{Direction, Scrollable, Scrollbar},
        stack,
        svg::Handle,
        text_input, tooltip,
    },
};
use sift_core::price_check::Estimate;
use sift_theme::Px;
use sift_widgets::{
    Element,
    fonts::FontRole,
    icons,
    theme::{ButtonClass, ContainerClass, SiftTheme, TextClass, TextInputClass},
    widget::{Focusable, Label},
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
    price(
        theme,
        (text::estimate(estimate), TextClass::Accent),
        estimate.credit,
    )
}

/// A large price above the line that says where it comes from
pub(super) fn price<'a, Message: 'a>(
    theme: &SiftTheme,
    (value, class): (String, TextClass),
    source: impl Into<String>,
) -> Element<'a, Message> {
    let ty = &theme.tokens().typography;
    column![
        Label::new(theme, FontRole::Price, ty.estimate_size.0, value).class(class),
        Label::new(theme, FontRole::Body, ty.caption_size.0, source).class(TextClass::Disabled),
    ]
    .align_x(Alignment::End)
    .into()
}

/// A short line in place of content, with a button to go on
pub(super) fn message<'a, Message: Clone + 'a>(
    theme: &SiftTheme,
    text: &str,
    button: Option<(&str, Message)>,
) -> Element<'a, Message> {
    let t = theme.tokens();
    let text = Label::new(theme, FontRole::Body, t.typography.label_size.0, text);
    let button = button.map(|(label, press)| {
        control(
            text_button(theme, label, ButtonClass::Secondary),
            Some(press),
        )
    });
    let content = column![text.class(TextClass::Dim).wrapping(), button]
        .spacing(t.space.md.0)
        .align_x(Alignment::Center);
    container(content)
        .center_x(Length::Fill)
        .padding([t.space.xxl.0, t.space.md.0])
        .into()
}

/// A button as high as a row of controls
pub(super) fn text_button<'a, Message: Clone + 'a>(
    theme: &SiftTheme,
    label: &str,
    class: ButtonClass,
) -> Button<'a, Message, SiftTheme> {
    let t = theme.tokens();
    let label = Label::new(theme, FontRole::Body, t.typography.label_size.0, label);
    button(container(label).center_y(Length::Fill))
        .padding([0.0, t.control.pad_x.0])
        .height(t.control.row_height.0)
        .class(class)
}

/// A text field as high as a row of controls, with its text
/// `left` away from its left edge
pub(super) fn field<'a, Message: Clone + 'a>(
    theme: &SiftTheme,
    placeholder: &str,
    value: &str,
    left: f32,
) -> TextInput<'a, Message, SiftTheme> {
    let t = theme.tokens();
    let size = t.typography.label_size.0;
    let pad_y = size.mul_add(-t.typography.line_tight, t.control.row_height.0) / 2.0;
    text_input(placeholder, value)
        .font(FontRole::Body.font(t))
        .size(size)
        .line_height(t.typography.line_tight)
        .padding(Padding::from([pad_y.max(0.0), t.space.md.0]).left(left))
        .class(TextInputClass::Sunken)
}

/// A text field behind a magnifying glass, for the text that filters a list
pub(super) fn search_field<'a, Message: Clone + 'a>(
    theme: &SiftTheme,
    id: Id,
    placeholder: &str,
    value: &str,
    on_input: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    let t = theme.tokens();
    let inset = t.space.md.0;
    let left = inset.mul_add(2.0, t.icon.sm.0);
    let field = field(theme, placeholder, value, left)
        .on_input(on_input)
        .id(id);
    let glass = container(icons::icon(icons::search(), t.icon.sm, TextClass::Dim))
        .padding([0.0, inset])
        .center_y(Length::Fill);
    stack![field, glass].into()
}

/// `button` for the pointer and the keyboard; disabled without `press`
pub(super) fn control<'a, Message: Clone + 'a>(
    button: Button<'a, Message, SiftTheme>,
    press: Option<Message>,
) -> Focusable<'a, Message> {
    Focusable::button(button.on_press_maybe(press.clone()), press)
}

/// A main action of a tab: a large button with an icon, `width` wide
/// besides its padding; disabled without `press`
pub(super) fn action<'a, Message: Clone + 'a>(
    theme: &SiftTheme,
    icon: Handle,
    text: impl Into<String>,
    class: ButtonClass,
    press: Option<Message>,
    width: Length,
) -> Focusable<'a, Message> {
    let t = theme.tokens();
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
#[derive(Clone, Debug)]
pub(super) struct Choice<T> {
    pub(super) value: T,
    pub(super) label: String,
}

/// The value alone tells which choice it is
impl<T: PartialEq> PartialEq for Choice<T> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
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
    let selected = choices
        .iter()
        .find(|choice| Some(&choice.value) == selected)
        .cloned();
    styled(theme, choices, selected, on_pick)
}

fn styled<'a, T, Message>(
    theme: &SiftTheme,
    choices: Vec<Choice<T>>,
    selected: Option<Choice<T>>,
    on_pick: impl Fn(T) -> Message + 'a,
) -> PickList<'a, Choice<T>, Vec<Choice<T>>, Choice<T>, Message, SiftTheme>
where
    T: Clone + PartialEq + 'a,
    Message: Clone + 'a,
{
    let t = theme.tokens();
    pick_list(choices, selected, move |choice| on_pick(choice.value))
        .font(FontRole::Body.font(t))
        .text_size(t.typography.label_size.0)
        .text_line_height(t.typography.line_tight)
        .padding([t.space.sm.0, t.space.md.0])
}

/// A [`picker`] as wide as `width` that the arrow keys step through
///
/// iced breaks the text of a closed pick list into lines, so this one draws
/// its own, which ends at the arrow.
pub(super) fn selector<'a, T, Message>(
    theme: &SiftTheme,
    choices: Vec<Choice<T>>,
    selected: Option<&T>,
    width: Length,
    on_pick: impl Fn(T) -> Message + Copy + 'a,
) -> Focusable<'a, Message>
where
    T: Clone + PartialEq + 'a,
    Message: Clone + 'a,
{
    let t = theme.tokens();
    let values: Vec<_> = choices.iter().map(|choice| choice.value.clone()).collect();
    // Without a choice, Down starts with the first one
    let [previous, next] = selected.map_or_else(
        || [None, values.first().cloned()],
        |selected| neighbours(&values, selected),
    );
    let shown = choices
        .iter()
        .find(|choice| Some(&choice.value) == selected)
        .map(|choice| {
            let size = t.typography.label_size.0;
            let label = Label::new(theme, FontRole::Body, size, choice.label.clone());
            let label = label.class(TextClass::Body).width(Length::Fill);
            // The arrow is as wide as the text is high
            let right = size.mul_add(1.5, t.space.md.0);
            container(label)
                .padding(Padding::ZERO.left(t.space.md.0).right(right))
                .center_y(Length::Fill)
        });
    let blank = selected.map(|value| Choice {
        value: value.clone(),
        label: String::new(),
    });
    let list = styled(theme, choices, blank, on_pick)
        .placeholder("None")
        .width(Length::Fill);
    let content = stack![list].push(shown).width(width);
    Focusable::selector(content, previous.map(on_pick), next.map(on_pick))
}

/// The options before and after `selected`, for the arrow keys
pub(super) fn neighbours<T: Clone + PartialEq>(options: &[T], selected: &T) -> [Option<T>; 2] {
    let at = options.iter().position(|option| option == selected);
    let near = |at: Option<usize>| options.get(at?).cloned();
    [
        near(at.and_then(|at| at.checked_sub(1))),
        near(at.and_then(|at| at.checked_add(1))),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_its_value_under_any_name() {
        let choice = |value, label: &str| Choice {
            value,
            label: label.to_owned(),
        };
        // The open list highlights the choice whose name shows on top
        assert_eq!(choice(1, "Standard"), choice(1, ""));
        assert_ne!(choice(1, "Standard"), choice(2, "Standard"));
    }

    #[test]
    fn neighbours_stop_at_both_ends() {
        let options = [1, 2, 3];
        assert_eq!(neighbours(&options, &1), [None, Some(2)]);
        assert_eq!(neighbours(&options, &3), [Some(2), None]);
        assert_eq!(neighbours(&options, &4), [None, None]);
    }
}
