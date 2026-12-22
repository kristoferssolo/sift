//! The Sift look for both games, at a choice of UI scales: a price card,
//! every font role and text class, and the control states
//!
//! Build with `cargo build --examples`; run with
//! `cargo run -p sift-widgets --example gallery`. All item data is invented.
pub mod card;

use card::{Card, CardMessage};
use iced::{
    Alignment, Font, Length, Size, Task,
    theme::{Base as _, Style},
    widget::{button, checkbox, column, container, row, text, text_input},
};
use sift_game::Game;
use sift_theme::{Em, ModKind, Rarity};
use sift_widgets::{
    Element,
    fonts::{self, FontRole},
    theme::{ButtonClass, SiftTheme, TextClass, color},
    widget::{Label, hairline, panel},
};

const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

#[derive(Clone, Debug)]
enum Message {
    Game(Game),
    Scale(f32),
    Card(CardMessage),
    Checked(bool),
    Note(String),
}

struct Gallery {
    game: Game,
    scale: f32,
    card: Card,
    checked: bool,
    note: String,
}

impl Gallery {
    fn new() -> Self {
        Self {
            game: Game::Poe1,
            scale: 1.0,
            card: Card::new(Game::Poe1),
            checked: true,
            note: String::new(),
        }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Game(game) => {
                self.game = game;
                self.card = Card::new(game);
            }
            Message::Scale(scale) => self.scale = scale,
            Message::Card(message) => self.card.update(message),
            Message::Checked(checked) => self.checked = checked,
            Message::Note(note) => self.note = note,
        }
        Task::none()
    }

    const fn theme(&self) -> SiftTheme {
        SiftTheme::new(self.game)
    }

    fn view(&self) -> Element<'_, Message> {
        let theme = self.theme();
        let content = column![
            toolbar(&theme, self.game, self.scale),
            row![
                self.card.view().map(Message::Card),
                specimens(&theme),
                controls(&theme, self.checked, &self.note),
            ]
            .spacing(48)
            .align_y(Alignment::Start),
        ]
        .spacing(40)
        .padding(48);
        container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}

fn choice(label: &str, selected: bool, message: Message) -> Element<'_, Message> {
    let class = if selected {
        ButtonClass::Primary
    } else {
        ButtonClass::Ghost
    };
    button(text(label)).class(class).on_press(message).into()
}

fn toolbar(theme: &SiftTheme, game: Game, scale: f32) -> Element<'static, Message> {
    let games = [("PoE 1", Game::Poe1), ("PoE 2", Game::Poe2)]
        .into_iter()
        .map(|(label, value)| choice(label, game == value, Message::Game(value)));
    let scales = ["1.0x", "1.25x", "1.5x", "2.0x"]
        .into_iter()
        .zip(SCALES)
        .map(|(label, value)| {
            let selected = (scale - value).abs() < f32::EPSILON;
            choice(label, selected, Message::Scale(value))
        });
    row![
        Label::title(theme, "Sift widget gallery"),
        row(games).spacing(8),
        row(scales).spacing(8),
    ]
    .spacing(32)
    .align_y(Alignment::Center)
    .into()
}

/// A dim caption naming the sample below it
fn caption(theme: &SiftTheme, content: String) -> Element<'static, Message> {
    let size = theme.tokens().typography.caption_size.0;
    Label::new(theme, FontRole::Body, size, content)
        .class(TextClass::Dim)
        .into()
}

/// Every font role and text class, labelled
fn specimens(theme: &SiftTheme) -> Element<'static, Message> {
    let t = theme.tokens();
    let ty = &t.typography;
    let roles = FontRole::ALL.into_iter().map(|role| {
        let (size, sample) = match role {
            FontRole::Display => (ty.display_size.0, "Storm Coil"),
            FontRole::Heading => (ty.title_size.0, "Price check"),
            FontRole::SmallCaps => (ty.label_size.0, "Item level · Requires"),
            FontRole::Price => (ty.title_size.0, "1,240 chaos"),
            FontRole::Value => (ty.body_size.0, "+38% to Chaos Resistance"),
            FontRole::Body | FontRole::Numeric => (ty.body_size.0, "0123456789 listed"),
        };
        let tracking = match role {
            FontRole::SmallCaps => ty.label_tracking,
            FontRole::Display | FontRole::Heading => ty.display_tracking,
            _ => Em(0.0),
        };
        let sample = Label::new(theme, role, size, sample)
            .tracking(tracking)
            .small_caps_feature(role == FontRole::SmallCaps)
            .class(TextClass::Body);
        column![caption(theme, format!("{role:?}")), sample]
            .spacing(t.space.xxs.0)
            .into()
    });
    let classes = [
        ("Body", TextClass::Body),
        ("Dim", TextClass::Dim),
        ("Disabled", TextClass::Disabled),
        ("Accent strong", TextClass::AccentStrong),
        ("Positive", TextClass::Positive),
        ("Negative", TextClass::Negative),
        ("Warning", TextClass::Warning),
    ]
    .into_iter()
    .chain(
        Rarity::ALL
            .into_iter()
            .map(|rarity| (rarity_name(rarity), TextClass::Rarity(rarity))),
    )
    .chain([("Corrupted", TextClass::Mod(ModKind::Corrupted))])
    .map(|(name, class)| {
        Label::new(theme, FontRole::Body, ty.label_size.0, name)
            .small_caps_feature(true)
            .class(class)
            .into()
    });
    let body = column![
        Label::title(theme, "Font roles"),
        column(roles).spacing(t.space.md.0),
        hairline(theme),
        Label::title(theme, "Text classes"),
        column(classes).spacing(t.space.xxs.0),
    ]
    .spacing(t.space.md.0);
    panel(theme, body).width(t.panel.lg_width.0).into()
}

const fn rarity_name(rarity: Rarity) -> &'static str {
    match rarity {
        Rarity::Normal => "Normal",
        Rarity::Magic => "Magic",
        Rarity::Rare => "Rare",
        Rarity::Unique => "Unique",
        Rarity::Gem => "Gem",
        Rarity::Currency => "Currency",
    }
}

/// Buttons, checkboxes and a text field in each state
fn controls<'a>(theme: &SiftTheme, checked: bool, note: &'a str) -> Element<'a, Message> {
    let t = theme.tokens();
    let size = t.typography.label_size.0;
    let font = FontRole::Body.font(t);
    let pressable = |label, class| -> Element<'a, Message> {
        button(text(label).size(size).font(font))
            .class(class)
            .on_press(Message::Checked(checked))
            .into()
    };
    let buttons = row![
        pressable("Primary", ButtonClass::Primary),
        pressable("Secondary", ButtonClass::Secondary),
        pressable("Sunken", ButtonClass::Sunken),
        pressable("Ghost", ButtonClass::Ghost),
    ]
    .spacing(t.space.md.0);
    let more_buttons = row![
        pressable("Chip on", ButtonClass::Chip { on: true }),
        pressable("Chip off", ButtonClass::Chip { on: false }),
        button(text("Disabled").size(size).font(font)).class(ButtonClass::Primary),
    ]
    .spacing(t.space.md.0);
    let check = |label, is_checked| {
        checkbox(is_checked)
            .label(label)
            .font(font)
            .text_size(size)
            .size(t.toggle.knob.0)
            .spacing(t.space.md.0)
    };
    let checkboxes = column![
        check("Include this mod", checked).on_toggle(Message::Checked),
        check("Disabled, checked", true),
        check("Disabled, unchecked", false),
    ]
    .spacing(t.space.sm.0);
    let field = text_input("Search mods", note)
        .on_input(Message::Note)
        .font(font)
        .size(size)
        .padding([t.space.xs.0, t.space.md.0]);
    let body = column![
        Label::title(theme, "Controls"),
        caption(theme, "Buttons".to_owned()),
        buttons,
        more_buttons,
        caption(theme, "Checkboxes".to_owned()),
        checkboxes,
        caption(theme, "Text field".to_owned()),
        field,
    ]
    .spacing(t.space.md.0);
    panel(theme, body).width(t.panel.lg_width.0).into()
}

fn main() -> iced::Result {
    let mut app = iced::application(Gallery::new, Gallery::update, Gallery::view)
        .title("Sift widget gallery")
        .theme(Gallery::theme)
        .style(|_, theme: &SiftTheme| Style {
            background_color: color(theme.tokens().backdrop.base),
            ..theme.base()
        })
        .scale_factor(|gallery: &Gallery| gallery.scale)
        .default_font(Font::with_name("Source Sans 3"))
        .window_size(Size::new(1480.0, 900.0));
    for bytes in fonts::ALL {
        app = app.font(bytes);
    }
    app.run()
}
