//! The overlay surface and the window inside it
//!
//! One overlay covers the game, as ADR 0004's default layout. It takes
//! clicks only on the window, the one interactive region, and keyboard focus
//! only after the user clicks a control, so showing or updating the window
//! never takes focus from the game. While the window is closed the overlay
//! is blank and its region empty.

mod placement;
mod window;

use iced::{Point, Task, advanced::widget::Id, widget::space};
use sift_core::{
    Command, PerGame,
    audit::AuditState,
    filter_editor::FilterState,
    history::HistoryState,
    price_check::PriceCheckState,
    regex::RegexState,
    settings::{Change, Request, SettingsState},
};
use sift_game::Game;
use sift_platform_api::{
    InputMode, KeyboardMode, SurfaceId, SurfacePlacement, SurfaceRole, SurfaceSpec,
};
use sift_widgets::{Element, theme::SiftTheme};

use crate::{
    regions::{RegionMap, collect, surface},
    surfaces::{placement::Placement, window::window},
    tabs::{self, Action, Context, Tab, Tabs, price::Taken},
};

/// The overlay covering the game
pub const OVERLAY: SurfaceId = SurfaceId(0);

/// What the user did in a view
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// Something inside a tab
    Tab(tabs::Message),
    /// Open a tab
    Open(Tab),
    SelectGame(Game),
    /// Dragged the window to this place on its surface
    Moved(Point),
    Close,
}

/// What a message asks of the shell
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Send this to the core
    Command(Command),
    /// Send these to the core in this order
    Commands(Vec<Command>),
    /// Open this web page in the user's browser
    OpenLink(String),
    /// Run [`tabs::reveal`] once the view shows the new state
    Reveal,
    /// Put this text on the clipboard, exactly as it is
    Copy(String),
    /// Focus the control with this id once the view shows the new state
    Focus(Id),
}

/// The outcome of a message
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Response {
    /// Whether the window closed, moved or shows another game, so that its surfaces and regions
    /// are no longer what they were
    pub reshaped: bool,
    pub effect: Option<Effect>,
}

/// View state shared by every surface
#[derive(Debug)]
pub struct Ui {
    /// The selected game, which themes the window
    game: Game,
    /// The time the view shows, in Unix seconds
    now: u64,
    /// Whether the window shows; a new check shows it again
    open: bool,
    tab: Tab,
    tabs: Tabs,
    placements: PerGame<Placement>,
}

impl Ui {
    /// A closed window for `game` at the Unix time `now`
    #[must_use]
    pub fn new(game: Game, now: u64) -> Self {
        Self {
            game,
            now,
            open: false,
            tab: Tab::default(),
            tabs: Tabs::default(),
            placements: PerGame::default(),
        }
    }

    /// Take the newest price check from the core; returns whether the view
    /// changed
    ///
    /// A new check opens the window on the price tab of its game. New prices
    /// for the shown check update it in place and keep what the user
    /// changed. A past check opened again does not open a window that the
    /// user closed meanwhile.
    pub fn price_check(&mut self, state: &PriceCheckState, now: u64) -> bool {
        self.tabs.filter.price_check(state);
        self.tabs.history.price_check(state);
        match self.tabs.price.price_check(state) {
            Taken::New { game, reopened } => {
                self.game = game;
                self.tab = Tab::Price;
                self.open |= !reopened;
            }
            Taken::Prices => {}
            Taken::Unchanged => return false,
        }
        self.now = now;
        self.open
    }

    /// Take the newest loot filters from the core; returns whether the view
    /// changed
    pub fn filter(&mut self, state: &FilterState, now: u64) -> bool {
        let shows = self.open && matches!(self.tab, Tab::Filter | Tab::Economy);
        self.tabs.economy.filter(state);
        self.tabs.settings.filter(state);
        let changed = self.tabs.filter.filter(state) && shows;
        if changed {
            self.now = now;
        }
        changed
    }

    /// Take the newest mod lists, search strings and presets from the core;
    /// returns whether the view changed
    pub fn regex(&mut self, state: &RegexState) -> bool {
        self.tabs.regex.take(state) && self.open && self.tab == Tab::Regex
    }

    /// Take the newest past checks from the core; returns whether the view
    /// changed
    pub fn history(&mut self, state: &HistoryState, now: u64) -> bool {
        let shows = self.open && self.tab == Tab::History;
        let changed = self.tabs.history.take(state) && shows;
        if changed {
            self.now = now;
        }
        changed
    }

    /// Take the newest economy audits from the core; returns whether the
    /// view changed
    pub fn audit(&mut self, state: &AuditState, now: u64) -> bool {
        let changed = self.tabs.economy.take(state) && self.audit_shown().is_some();
        if changed {
            self.now = now;
        }
        changed
    }

    /// The game whose economy audit is on screen, which the core keeps up to
    /// date
    #[must_use]
    pub fn audit_shown(&self) -> Option<Game> {
        (self.open && self.tab == Tab::Economy).then_some(self.game)
    }

    /// Take the newest settings from the core; returns whether the window
    /// has another size or place now
    pub fn settings(&mut self, state: &SettingsState) -> bool {
        self.tabs.settings.take(state);
        let before = *self.placements.get(self.game);
        for game in [Game::Poe1, Game::Poe2] {
            let chosen = &state.game(game).chosen;
            self.placements.get_mut(game).follow(chosen);
        }
        self.open && *self.placements.get(self.game) != before
    }

    /// How much larger the surfaces' content is drawn than it is laid out,
    /// which is the size the user chose for the game
    #[must_use]
    pub fn scale(&self) -> f32 {
        self.placements.get(self.game).scale()
    }

    /// Read the interactive regions of the views as they show, in the logical
    /// pixels of their surfaces
    pub fn collect_regions(&self) -> Task<RegionMap> {
        collect(self.scale())
    }

    /// Follow the game selected in the core; returns whether the view
    /// changed
    pub fn select_game(&mut self, game: Game) -> bool {
        let changed = self.game != game;
        self.game = game;
        changed && self.open
    }

    /// Show the time `now` in ages and countdowns
    pub const fn tick(&mut self, now: u64) {
        self.now = now;
    }

    /// The Unix second at which the view next changes by itself
    ///
    /// `None` while the window is closed or its tab shows nothing that
    /// counts, so the shell needs no timer then.
    #[must_use]
    pub fn next_tick(&self) -> Option<u64> {
        self.open
            .then(|| self.tabs.next_tick(self.tab, self.context()))
            .flatten()
    }

    /// Apply a message at the Unix time `now`
    pub fn update(&mut self, message: Message, now: u64) -> Response {
        self.now = now;
        // Another game's window can have another size and place
        let reshaped = matches!(
            message,
            Message::Moved(_) | Message::Close | Message::SelectGame(_)
        );
        let action = match message {
            Message::Tab(message) => self.tabs.update(message),
            Message::Open(tab) => Some(Action::Show(tab)),
            Message::SelectGame(game) => {
                self.game = game;
                Some(Action::Command(Command::SelectGame(game)))
            }
            Message::Moved(corner) => {
                let game = self.game;
                let position = self.placements.get_mut(game).move_to(corner);
                let change = Change::Move(position);
                let request = Request::Change { game, change };
                Some(Action::Command(Command::Settings(request)))
            }
            Message::Close => {
                self.open = false;
                None
            }
        };
        let effect = action.and_then(|action| match action {
            Action::Command(command) => Some(Effect::Command(command)),
            Action::Commands(commands) => Some(Effect::Commands(commands)),
            Action::OpenLink(url) => Some(Effect::OpenLink(url)),
            Action::Reveal => Some(Effect::Reveal),
            Action::Copy(text) => Some(Effect::Copy(text)),
            Action::Focus(id) => Some(Effect::Focus(id)),
            Action::Show(tab) => {
                self.tab = tab;
                None
            }
        });
        Response { reshaped, effect }
    }

    /// Whether the window shows
    #[must_use]
    pub const fn is_open(&self) -> bool {
        self.open
    }

    /// The tab that shows while the window is open
    #[must_use]
    pub const fn tab(&self) -> Tab {
        self.tab
    }

    /// The surfaces the UI wants
    #[must_use]
    pub const fn surfaces(&self) -> [SurfaceSpec; 1] {
        let keyboard = if self.open {
            KeyboardMode::OnDemand
        } else {
            KeyboardMode::None
        };
        [SurfaceSpec {
            id: OVERLAY,
            role: SurfaceRole::Overlay,
            placement: SurfacePlacement::CoverGame,
            input: InputMode::Regions,
            keyboard,
            visible: true,
        }]
    }

    /// The theme of every surface: the selected game's
    #[must_use]
    pub const fn theme(&self) -> SiftTheme {
        SiftTheme::new(self.game)
    }

    const fn context(&self) -> Context {
        Context {
            theme: self.theme(),
            now: self.now,
        }
    }

    /// The view of one surface
    #[must_use]
    pub fn view(&self, id: SurfaceId) -> Element<'_, Message> {
        let content = if id == OVERLAY && self.open {
            let context = self.context();
            let margin = context.theme.tokens().space.xxl.0;
            let position = self.placements.get(self.game).corner(margin);
            let tab = self.tabs.view(self.tab, context).map(Message::Tab);
            window(&context.theme, position, self.tab, tab)
        } else {
            space().into()
        };
        surface(id, content)
    }
}
