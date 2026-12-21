//! Every `sift-widgets` primitive for both games, at a choice of UI scales
//!
//! Build with `cargo build --examples`; run with
//! `cargo run -p sift-widgets --example gallery`. All item data is invented.
use iced::{
    Alignment, Color, Length, Size, Task, Vector,
    alignment::Horizontal,
    theme::{Base as _, Style},
    widget::{button, column, container, row, text},
};
use sift_game::Game;
use sift_theme::{ModKind, Rarity};
use sift_widgets::{
    Element,
    fonts::{self, FontRole},
    glow::{Glow, glow},
    theme::{ButtonClass, SiftTheme, TextClass, color},
    widget::{Label, TextShadow, glowing, panel, separator},
};

const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 2.0];

#[derive(Clone, Copy, Debug)]
enum Message {
    Game(Game),
    Scale(f32),
}

struct Gallery {
    game: Game,
    scale: f32,
}

impl Gallery {
    const fn new() -> Self {
        Self {
            game: Game::Poe1,
            scale: 1.0,
        }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Game(game) => self.game = game,
            Message::Scale(scale) => self.scale = scale,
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
            row![item_card(&theme), specimens(&theme), small_panels(&theme)]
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
    let scales = [("1.0x", 1.0), ("1.25x", 1.25), ("1.5x", 1.5), ("2.0x", 2.0)]
        .into_iter()
        .zip(SCALES)
        .map(|((label, _), value)| {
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

fn centred(label: Label) -> Label {
    label.width(Length::Fill).align(Horizontal::Center)
}

/// A unique item card: glowing name, rarity separators, mod lines and price
fn item_card(theme: &SiftTheme) -> Element<'static, Message> {
    let t = theme.tokens();
    let ty = &t.typography;
    let unique = color(t.rarity.get(Rarity::Unique));
    // The mock's name halo is a 30% text-shadow; around glyphs that covers
    // far less than a solid pill, so the pill is fainter
    let halo = Glow {
        color: unique.scale_alpha(0.12),
        blur: t.space.lg.0,
        radius: ty.display_size.0,
    };
    let name = Label::display(theme, "Wraithstep Treads").class(TextClass::Rarity(Rarity::Unique));
    let body = |content: &'static str, kind: ModKind| {
        centred(Label::new(theme, FontRole::Body, ty.body_size.0, content))
            .class(TextClass::Mod(kind))
    };
    let rule = || separator(theme).tint(unique);
    let header = column![
        centred(Label::small_caps(theme, "Unique Boots")),
        container(glowing(halo, name)).center_x(Length::Fill),
        centred(
            Label::new(
                theme,
                FontRole::Heading,
                ty.title_size.0,
                "Shadowhide Boots"
            )
            .tracking(ty.display_tracking)
            .class(TextClass::Rarity(Rarity::Unique))
        ),
    ]
    .align_x(Alignment::Center);
    let price = column![
        centred(Label::small_caps(theme, "Estimate")),
        centred(
            Label::new(theme, FontRole::Price, ty.display_size.0, "3.8 div")
                .class(TextClass::Accent)
                .shadow(TextShadow {
                    offset: Vector::new(0.0, 1.0),
                    color: Color::BLACK.scale_alpha(0.6),
                })
        ),
        centred(Label::new(
            theme,
            FontRole::BodyItalic,
            ty.caption_size.0,
            "6 of 38 listings"
        ))
        .class(TextClass::Dim),
    ]
    .spacing(t.space.xxs.0);
    let card = column![
        header,
        rule(),
        body("+11% to Fire and Cold Resistances", ModKind::Implicit),
        rule(),
        body("+38% to Chaos Resistance", ModKind::Fractured),
        body("30% increased Movement Speed", ModKind::Explicit),
        body("+16% to Fire and Chaos Resistances", ModKind::Crafted),
        rule(),
        price,
    ]
    .spacing(t.density.row_gap.0);
    panel(theme, card).width(t.card.width.0).into()
}

/// Every font role, labelled
fn specimens(theme: &SiftTheme) -> Element<'static, Message> {
    let t = theme.tokens();
    let ty = &t.typography;
    let roles = FontRole::ALL.into_iter().map(|role| {
        let (size, sample) = match role {
            FontRole::Display => (ty.display_size.0, "Gilded Reliquary"),
            FontRole::Heading => (ty.title_size.0, "Price Check"),
            FontRole::SmallCaps => (ty.label_size.0, "Item Level · Requires"),
            FontRole::Price => (ty.display_size.0, "1,240 chaos"),
            FontRole::Value => (ty.body_size.0, "+38% to Chaos Resistance"),
            FontRole::BodyItalic => (ty.caption_size.0, "online sellers, 4 min ago"),
            FontRole::Body | FontRole::Numeric => (ty.body_size.0, "0123456789 listed"),
        };
        let tracking = match role {
            FontRole::SmallCaps => ty.label_tracking,
            FontRole::Display | FontRole::Heading => ty.display_tracking,
            _ => sift_theme::Em(0.0),
        };
        let sample = Label::new(theme, role, size, sample).tracking(tracking);
        column![
            text(format!("{role:?}"))
                .size(ty.caption_size.0)
                .class(TextClass::Dim),
            sample.class(TextClass::Body),
        ]
        .spacing(t.space.xxs.0)
        .into()
    });
    let body = column![
        centred(Label::title(theme, "Font roles")),
        separator(theme),
        column(roles).spacing(t.space.md.0),
        separator(theme),
        centred(Label::new(
            theme,
            FontRole::Body,
            ty.body_size.0,
            "corrupted · small caps"
        ))
        .small_caps_feature(true)
        .class(TextClass::Mod(ModKind::Corrupted)),
    ]
    .spacing(t.space.sm.0);
    panel(theme, body).width(t.panel.lg_width.0).into()
}

/// A small panel and the bare glow primitive as a shader widget
fn small_panels(theme: &SiftTheme) -> Element<'static, Message> {
    let t = theme.tokens();
    let ty = &t.typography;
    let note = column![
        centred(Label::small_caps(theme, "Hotkey")),
        centred(Label::new(
            theme,
            FontRole::BodyItalic,
            ty.caption_size.0,
            "Ctrl + D checks the price"
        ))
        .class(TextClass::Dim),
    ]
    .spacing(t.space.xs.0);
    let accent = Glow::from_shadow(t.glow.accent).radius(t.radius.md.0);
    let glow_demo = column![
        text("Glow primitive (shader widget)")
            .size(ty.caption_size.0)
            .class(TextClass::Dim),
        glow(accent).width(160).height(64),
        glow(Glow {
            color: color(t.color.positive),
            blur: 20.0,
            radius: 32.0
        })
        .width(96)
        .height(96),
    ]
    .spacing(t.space.md.0);
    column![panel(theme, note).width(t.panel.sm_width.0), glow_demo]
        .spacing(48)
        .into()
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
        .window_size(Size::new(1320.0, 900.0));
    for bytes in fonts::ALL {
        app = app.font(bytes);
    }
    app.run()
}
