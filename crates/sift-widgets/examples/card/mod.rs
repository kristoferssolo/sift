//! A static price card built from `sift-widgets` parts, shared by the
//! gallery and the render benchmark. All item and listing data is invented;
//! the real card is U1's and the tabbed window is U3's
use iced::{
    Alignment, Length, Padding,
    alignment::Horizontal,
    widget::{button, checkbox, column, container, mouse_area, row, space, text_input},
};
use sift_game::Game;
use sift_theme::Rarity;
use sift_widgets::{
    Element,
    fonts::FontRole,
    theme::{ButtonClass, ContainerClass, SiftTheme, TextClass, TextInputClass},
    widget::{Label, hairline, panel},
};

/// One mod line: its rolled value, its text and the filter the user set
#[derive(Clone, Debug)]
struct ModLine {
    value: &'static str,
    text: &'static str,
    included: bool,
    min: String,
    max: String,
}

impl ModLine {
    fn new(value: &'static str, text: &'static str, min: Option<&str>) -> Self {
        Self {
            value,
            text,
            included: min.is_some(),
            min: min.unwrap_or_default().to_owned(),
            max: String::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum CardMessage {
    Include(usize),
    Min(usize, String),
    Max(usize, String),
    OnlineOnly(bool),
    /// A header or trade control the static card does not act on
    Pressed,
}

/// The card's state: an invented item for one game
#[derive(Clone, Debug)]
pub struct Card {
    game: Game,
    name: &'static str,
    base: &'static str,
    mods: Vec<ModLine>,
    matches: u32,
    online_only: bool,
}

/// Price, item level and age of one invented listing
const LISTINGS: [(&str, &str, &str); 4] = [
    ("2", "78", "6 min ago"),
    ("2", "81", "24 min ago"),
    ("3", "79", "1 hr ago"),
    ("4", "80", "3 hr ago"),
];

impl Card {
    #[must_use]
    pub fn new(game: Game) -> Self {
        let (name, base, matches, mods) = match game {
            Game::Poe1 => (
                "Storm Coil",
                "Two-Stone Ring",
                31,
                vec![
                    ModLine::new("+46", "Maximum Life", Some("37")),
                    ModLine::new("+33%", "Cold Resistance", Some("26")),
                    ModLine::new("+18%", "Lightning Resistance", None),
                    ModLine::new("+11%", "Fire and Cold Resistances", None),
                    ModLine::new("+21", "Dexterity", None),
                ],
            ),
            Game::Poe2 => (
                "Hollow Band",
                "Prismatic Ring",
                18,
                vec![
                    ModLine::new("+128", "Evasion Rating", Some("102")),
                    ModLine::new("+14", "Intelligence", Some("11")),
                    ModLine::new("+19%", "Fire Resistance", None),
                    ModLine::new("+7%", "All Elemental Resistances", None),
                    ModLine::new("9%", "Mana Regeneration Rate", None),
                ],
            ),
        };
        Self {
            game,
            name,
            base,
            mods,
            matches,
            online_only: true,
        }
    }

    pub fn update(&mut self, message: CardMessage) {
        match message {
            CardMessage::Include(index) => {
                if let Some(line) = self.mods.get_mut(index) {
                    line.included = !line.included;
                }
            }
            CardMessage::Min(index, value) => {
                if let Some(line) = self.mods.get_mut(index) {
                    line.min = value;
                }
            }
            CardMessage::Max(index, value) => {
                if let Some(line) = self.mods.get_mut(index) {
                    line.max = value;
                }
            }
            CardMessage::OnlineOnly(online_only) => self.online_only = online_only,
            CardMessage::Pressed => {}
        }
    }

    /// The card at the token card width, the width of the tabbed window
    #[must_use]
    pub fn view(&self) -> Element<'_, CardMessage> {
        let theme = SiftTheme::new(self.game);
        let t = theme.tokens();
        let pad_x = t.density.pad_x.0;
        let body = column![
            item(&theme, self.name, self.base),
            hairline(&theme),
            column(
                self.mods
                    .iter()
                    .enumerate()
                    .map(|(i, line)| mod_row(&theme, i, line))
            ),
            market(&theme, self.matches, self.online_only),
            listings(&theme),
        ]
        .padding(Padding::from([0.0, pad_x]).bottom(pad_x));
        panel(&theme, column![header(&theme, self.game), body])
            .padding(0)
            .width(t.card.width.0)
            .into()
    }
}

/// A control-height button with the mock's horizontal padding
fn control<'a>(theme: &SiftTheme, label: &'a str, class: ButtonClass) -> Element<'a, CardMessage> {
    let t = theme.tokens();
    let label = Label::new(theme, FontRole::Value, t.typography.label_size.0, label);
    button(container(label).center_y(Length::Fill))
        .height(t.control.height.0)
        .padding([0.0, t.space.md.0])
        .class(class)
        .on_press(CardMessage::Pressed)
        .into()
}

/// The sunken band with the game and league selectors and the close button
fn header(theme: &SiftTheme, game: Game) -> Element<'static, CardMessage> {
    let game = match game {
        Game::Poe1 => "PoE 1",
        Game::Poe2 => "PoE 2",
    };
    let cell = |content, align| container(content).width(Length::Fill).align_x(align);
    let close = Label::new(
        theme,
        FontRole::Value,
        theme.tokens().typography.title_size.0,
        "×",
    )
    .width(theme.tokens().toggle.width.0)
    .align(Horizontal::Center);
    container(row![
        cell(
            control(theme, game, ButtonClass::Secondary),
            Horizontal::Left
        ),
        cell(
            control(theme, "Standard", ButtonClass::Secondary),
            Horizontal::Center
        ),
        cell(
            button(close)
                .padding(0)
                .class(ButtonClass::Ghost)
                .on_press(CardMessage::Pressed)
                .into(),
            Horizontal::Right
        ),
    ])
    .class(ContainerClass::Sunken)
    .into()
}

/// The item name and base type, with the loot filter verdict beside them
fn item(
    theme: &SiftTheme,
    name: &'static str,
    base: &'static str,
) -> Element<'static, CardMessage> {
    let t = theme.tokens();
    let ty = &t.typography;
    let name = Label::display(theme, name).class(TextClass::Rarity(Rarity::Rare));
    let base = Label::new(theme, FontRole::Body, ty.label_size.0, base)
        .small_caps_feature(true)
        .class(TextClass::Dim);
    let verdict = Label::new(theme, FontRole::Body, ty.label_size.0, "Shown")
        .small_caps_feature(true)
        .class(TextClass::Positive);
    row![
        column![name, base].spacing(t.space.xxs.0),
        space::horizontal(),
        verdict
    ]
    .align_y(Alignment::Center)
    .padding([t.space.lg.0, 0.0])
    .into()
}

/// One mod: a checkbox and the mod text, then editable min and max bounds
fn mod_row<'a>(theme: &SiftTheme, index: usize, line: &'a ModLine) -> Element<'a, CardMessage> {
    let t = theme.tokens();
    let ty = &t.typography;
    let (value_class, class) = if line.included {
        (TextClass::Accent, TextClass::AccentStrong)
    } else {
        (TextClass::Dim, TextClass::Dim)
    };
    let mod_text = row![
        Label::new(theme, FontRole::Value, ty.body_size.0, line.value).class(value_class),
        Label::new(theme, FontRole::Body, ty.body_size.0, line.text)
            .small_caps_feature(true)
            .class(class),
    ]
    .spacing(t.space.xs.0);
    let toggle = checkbox(line.included)
        .size(t.toggle.knob.0)
        .on_toggle(move |_| CardMessage::Include(index));
    let label = mouse_area(
        row![toggle, mod_text]
            .spacing(t.space.md.0)
            .align_y(Alignment::Center)
            .width(Length::Fill),
    )
    .on_press(CardMessage::Include(index));
    let width = t.toggle.width.0 + t.space.xl.0;
    let bound = |placeholder, value: &'a str, class| {
        text_input(placeholder, value)
            .size(ty.label_size.0)
            .align_x(Horizontal::Center)
            .padding([ty.label_size.0.mul_add(-1.3, t.control.height.0) / 2.0, 0.0])
            .width(width)
            .class(class)
    };
    let bounds = row![
        bound("min", &line.min, TextInputClass::Min)
            .on_input(move |value| CardMessage::Min(index, value)),
        bound("max", &line.max, TextInputClass::Max)
            .on_input(move |value| CardMessage::Max(index, value)),
    ]
    .spacing(t.border.hairline.0);
    column![
        row![label, bounds]
            .height(t.control.row_height.0)
            .align_y(Alignment::Center),
        hairline(theme),
    ]
    .into()
}

/// The match count, the online-only toggle and the trade link
fn market(theme: &SiftTheme, matches: u32, online_only: bool) -> Element<'static, CardMessage> {
    let t = theme.tokens();
    let size = t.typography.label_size.0;
    let count =
        Label::new(theme, FontRole::Body, size, format!("{matches} matches")).class(TextClass::Dim);
    let online = mouse_area(
        row![
            checkbox(online_only)
                .size(t.toggle.knob.0)
                .on_toggle(CardMessage::OnlineOnly),
            Label::new(theme, FontRole::Body, size, "Online only")
                .small_caps_feature(true)
                .class(TextClass::Dim),
        ]
        .spacing(t.space.md.0)
        .align_y(Alignment::Center),
    )
    .on_press(CardMessage::OnlineOnly(!online_only));
    let trade = Label::new(theme, FontRole::Value, size, "Trade");
    let trade = button(container(trade).center_y(Length::Fill))
        .height(t.control.height.0)
        .padding([0.0, t.space.md.0])
        .class(ButtonClass::Secondary)
        .on_press(CardMessage::Pressed);
    row![count, online, space::horizontal(), trade]
        .spacing(t.space.xl.0)
        .align_y(Alignment::Center)
        .padding([t.space.md.0, 0.0])
        .into()
}

/// The listing table: a header and four rows, odd rows raised
fn listings(theme: &SiftTheme) -> Element<'static, CardMessage> {
    let t = theme.tokens();
    let size = t.typography.label_size.0;
    let cell = |content: Element<'static, CardMessage>, portion| {
        container(content)
            .width(Length::FillPortion(portion))
            .padding([t.space.xxs.0, t.space.md.0])
    };
    let cells = |height, price, level, age| {
        row![cell(price, 2), cell(level, 1), cell(age, 2)]
            .height(height)
            .align_y(Alignment::Center)
    };
    let head = |content| -> Element<'static, CardMessage> {
        Label::new(theme, FontRole::Value, size, content)
            .small_caps_feature(true)
            .into()
    };
    let mut rows = vec![
        cells(
            t.control.height.0,
            head("Price"),
            head("iLvl"),
            head("Listed"),
        )
        .into(),
    ];
    rows.extend(
        LISTINGS
            .iter()
            .enumerate()
            .map(|(i, &(price, level, age))| {
                let price = row![
                    Label::new(theme, FontRole::Price, size, price).class(TextClass::Accent),
                    Label::new(theme, FontRole::Body, size, "Exalted").small_caps_feature(true),
                ]
                .spacing(t.space.xs.0);
                let level = Label::new(theme, FontRole::Numeric, size, level).into();
                let age = Label::new(theme, FontRole::Body, size, age).into();
                let class = match i % 2 {
                    0 => ContainerClass::Raised,
                    _ => ContainerClass::Transparent,
                };
                container(cells(t.listing.row_height.0, price.into(), level, age))
                    .class(class)
                    .into()
            }),
    );
    column(rows).into()
}
