//! The item's label on the ground: its size, colours and effects

use iced::{
    Alignment, Length,
    widget::{button, column, container, row, slider, space},
};
use sift_filter::{BlockId, Edit, FontSize, LabelStyle, Setting};
use sift_widgets::{
    Element,
    fonts::FontRole,
    icons,
    theme::{ButtonClass, ContainerClass, TextClass},
    widget::Label,
};

use crate::tabs::{
    filter::{
        Message,
        effects::{self, Effect},
        look::{Channel, Look, Paint, paint},
        view::Show,
    },
    parts::picker,
};

/// The smallest font size the game still draws as asked
const SMALLEST: u8 = 18;
const LARGEST: u8 = 45;

/// Lengths from the mock
const SIZE_WIDTH: f32 = 100.0;
const COMPACT_SIZE_WIDTH: f32 = 65.0;
const STAGE_HEIGHT: f32 = 88.0;
const SWATCH: f32 = 19.0;
const LOOT_PADDING: [f32; 2] = [2.0, 9.0];
const SWATCH_HEIGHT: f32 = 36.0;
/// Room for "Opacity", and for three digits
const CHANNEL_WIDTH: f32 = 52.0;
const VALUE_WIDTH: f32 = 26.0;

/// The item's label as the game would draw it
pub(super) fn loot_label<'a>(show: Show<'_>, look: &Look) -> Element<'a, Message> {
    let text = show.item.map_or("Item", |item| item.label());
    let size = f32::from(look.size);
    let text = Label::new(&show.theme, FontRole::Value, size, text)
        .class(TextClass::Custom(paint(look.text)))
        .wrapping();
    container(text)
        .padding(LOOT_PADDING)
        .class(ContainerClass::Loot {
            background: paint(look.background),
            border: paint(look.border),
        })
        .into()
}

/// The preview with the controls of its size and colours
pub(super) fn label_card<'a>(
    show: Show<'_>,
    rule: BlockId,
    look: &Look,
    open: Option<Paint>,
) -> Element<'a, Message> {
    let t = show.theme.tokens();
    let title = row![show.heading("Label preview"), space::horizontal()]
        .push(font_size(show, rule, look.size))
        .align_y(Alignment::Center);
    let stage = container(loot_label(show, look))
        .center_x(Length::Fill)
        .center_y(STAGE_HEIGHT)
        .class(ContainerClass::Well);
    let swatches = Paint::ALL.map(|part| swatch(show, part, look, open == Some(part)));
    let channels = open.map(|part| channels(show, rule, part, look));
    let content =
        column![title, stage, row(swatches).spacing(t.space.sm.0), channels].spacing(t.space.md.0);
    container(content)
        .padding(t.space.lg.0)
        .class(ContainerClass::Card)
        .into()
}

/// The slider of the font size with its value
fn font_size<'a>(show: Show<'_>, rule: BlockId, size: u8) -> Element<'a, Message> {
    let t = show.theme.tokens();
    let game = show.game;
    let width = if show.metrics.compact {
        COMPACT_SIZE_WIDTH
    } else {
        SIZE_WIDTH
    };
    let slider = slider(SMALLEST.min(size)..=LARGEST, size, move |size| {
        FontSize::new(size).map_or(Message::Settle, |size| Message::Slide {
            game,
            rule,
            setting: Setting::FontSize(size),
        })
    });
    row![
        show.text(TextClass::Dim, "Font size"),
        slider.width(width).on_release(Message::Settle),
        show.text(TextClass::Body, size.to_string())
            .width(VALUE_WIDTH),
    ]
    .spacing(t.space.md.0)
    .align_y(Alignment::Center)
    .into()
}

/// One of the label's colours; a click opens its sliders
fn swatch<'a>(show: Show<'_>, part: Paint, look: &Look, open: bool) -> Element<'a, Message> {
    let t = show.theme.tokens();
    let sample = container(space())
        .width(SWATCH)
        .height(SWATCH)
        .class(ContainerClass::Swatch(paint(part.of(look))));
    let content = row![sample, show.text(TextClass::Inherit, part.label())]
        .spacing(t.space.md.0)
        .align_y(Alignment::Center);
    button(container(content).center(Length::Fill))
        .padding(0)
        .width(Length::Fill)
        .height(SWATCH_HEIGHT)
        .class(ButtonClass::Tag {
            on: true,
            own: open,
        })
        .on_press(Message::TogglePaint(part))
        .into()
}

/// A slider for each channel of one colour
fn channels<'a>(show: Show<'_>, rule: BlockId, part: Paint, look: &Look) -> Element<'a, Message> {
    let t = show.theme.tokens();
    let (game, color) = (show.game, part.of(look));
    let rows = Channel::ALL.map(|channel| {
        let value = channel.of(color);
        let slider = slider(0..=u8::MAX, value, move |value| Message::Slide {
            game,
            rule,
            setting: part.setting(channel.set(color, value)),
        });
        row![
            show.text(TextClass::Dim, channel.label())
                .width(CHANNEL_WIDTH),
            slider.on_release(Message::Settle),
            show.text(TextClass::Body, value.to_string())
                .width(VALUE_WIDTH),
        ]
        .spacing(t.space.md.0)
        .align_y(Alignment::Center)
        .into()
    });
    column(rows).spacing(t.space.xs.0).into()
}

/// Minimap icon, beam and sound behind one line that opens them
pub(super) fn effects<'a>(
    show: Show<'_>,
    rule: BlockId,
    style: &LabelStyle,
    open: bool,
) -> Element<'a, Message> {
    let t = show.theme.tokens();
    let chevron = if open {
        icons::chevron_down()
    } else {
        icons::chevron_right()
    };
    let size = t.typography.label_size.0;
    let title = row![
        icons::icon(chevron, t.icon.sm, TextClass::Dim),
        Label::new(&show.theme, FontRole::Value, size, "Effects").class(TextClass::Body),
        show.text(TextClass::Dim, "Minimap icon, beam, sound"),
    ]
    .spacing(t.space.md.0)
    .align_y(Alignment::Center);
    let title = button(title)
        .padding([t.space.md.0, t.space.xs.0])
        .width(Length::Fill)
        .class(ButtonClass::Ghost)
        .on_press(Message::ToggleEffects);
    let lists = open.then(|| {
        let lists = effects::effects(style).map(|effect| effect_list(show, rule, effect));
        row(lists).spacing(t.space.md.0)
    });
    column![title, lists].into()
}

fn effect_list<'a>(show: Show<'_>, rule: BlockId, effect: Effect) -> Element<'a, Message> {
    let game = show.game;
    let Effect {
        label,
        choices,
        current,
    } = effect;
    let picked = current.clone();
    let list = picker(&show.theme, choices, Some(&current), move |setting| {
        let already = setting == picked;
        let edit = Edit::Set {
            block: rule,
            setting,
        };
        Message::choose(game, already, edit)
    });
    column![show.text(TextClass::Dim, label), list.width(Length::Fill)]
        .spacing(show.theme.tokens().space.xs.0)
        .width(Length::Fill)
        .into()
}
