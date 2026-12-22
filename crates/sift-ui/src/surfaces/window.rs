//! The window's frame: logo, game selector, tabs and close button around
//! the open tab

use std::fmt;

use iced::{
    Alignment, Length, Point,
    widget::{button, column, container, pick_list, responsive, row, space, svg::Handle, tooltip},
};
use sift_game::Game;
use sift_theme::Tokens;
use sift_widgets::{
    Element,
    fonts::FontRole,
    icons,
    theme::{ButtonClass, ContainerClass, SiftTheme, TextClass},
    widget::{Floating, Label, hairline},
};

use crate::{regions::interactive, surfaces::Message, tabs::Tab};

/// The window at `position`, with `content` below its header
///
/// It is as tall as its surface allows, up to the card height, so switching
/// tabs never resizes it. Its header drags it and Escape closes it.
pub(super) fn window<'a>(
    theme: &SiftTheme,
    position: Point,
    tab: Tab,
    content: Element<'a, Message>,
) -> Element<'a, Message> {
    let t = theme.tokens();
    let hairline_width = t.border.hairline.0;
    let theme = *theme;
    let header = responsive(move |size| header(&theme, tab, size.width))
        .height(Length::Fixed(header_height(t)));
    let frame = container(column![header, hairline(&theme), content])
        .padding(hairline_width)
        .max_width(t.card.width.0)
        .max_height(t.card.height.0)
        .height(Length::Fill)
        .class(ContainerClass::Window);
    Floating::new(
        interactive(frame),
        position,
        hairline_width + header_height(t),
        Message::Moved,
        Message::Close,
    )
    .into()
}

const fn header_height(t: &Tokens) -> f32 {
    t.space.sm.0.mul_add(2.0, t.control.action_height.0)
}

fn header<'a>(theme: &SiftTheme, open: Tab, width: f32) -> Element<'a, Message> {
    let t = theme.tokens();
    let compact = width <= t.panel.compact_width.0;
    let inner = t.logo.size;
    let plate = container(icons::picture(
        icons::logo(),
        inner,
        inner,
        TextClass::Inherit,
    ))
    .padding(t.space.xxs.0)
    .class(ContainerClass::Logo);
    let name = (!compact).then(|| Label::display(theme, "Sift").class(TextClass::Body));
    let tabs = Tab::ALL.iter().map(|tab| {
        let class = if *tab == open {
            ButtonClass::Primary
        } else {
            ButtonClass::Secondary
        };
        icon_button(theme, tab.icon(), tab.label(), class, Message::Open(*tab))
    });
    let close = icon_button(
        theme,
        icons::close(),
        "Close (Esc)",
        ButtonClass::Secondary,
        Message::Close,
    );
    row![
        plate,
        name,
        game_selector(theme),
        space::horizontal(),
        row(tabs).push(close).spacing(t.space.xs.0),
    ]
    .spacing(t.space.md.0)
    .align_y(Alignment::Center)
    .height(Length::Fill)
    .padding([
        0.0,
        if compact {
            t.space.md.0
        } else {
            t.density.pad_x.0
        },
    ])
    .into()
}

/// A square button that is only an icon, named by its tooltip
fn icon_button<'a>(
    theme: &SiftTheme,
    handle: Handle,
    name: &'static str,
    class: ButtonClass,
    message: Message,
) -> Element<'a, Message> {
    let t = theme.tokens();
    let side = t.control.action_height.0;
    let tint = if class == ButtonClass::Primary {
        TextClass::OnAccent
    } else {
        TextClass::Dim
    };
    let icon = container(icons::icon(handle, t.icon.lg, tint)).center(Length::Fill);
    let button = button(icon)
        .padding(0)
        .width(side)
        .height(side)
        .class(class)
        .on_press(message);
    let name = Label::new(theme, FontRole::Body, t.typography.caption_size.0, name);
    let name = container(name.class(TextClass::Body))
        .padding([t.space.xs.0, t.space.md.0])
        .class(ContainerClass::Well);
    tooltip(button, name, tooltip::Position::Bottom)
        .gap(t.space.xs.0)
        .into()
}

/// A game as the selector names it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GameChoice(Game);

impl fmt::Display for GameChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            Game::Poe1 => "PoE 1",
            Game::Poe2 => "PoE 2",
        })
    }
}

fn game_selector<'a>(theme: &SiftTheme) -> Element<'a, Message> {
    let t = theme.tokens();
    let choices = [GameChoice(Game::Poe1), GameChoice(Game::Poe2)];
    let selected = Some(GameChoice(theme.game()));
    pick_list(choices, selected, |GameChoice(game)| {
        Message::SelectGame(game)
    })
    .font(FontRole::Value.font(t))
    .text_size(t.typography.label_size.0)
    .text_line_height(t.typography.line_tight)
    .padding([t.space.sm.0, t.space.md.0])
    .into()
}
