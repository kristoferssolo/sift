//! The settings tab: a profile per setup, saved with every change
//!
//! The settings come from the core's settings service, and every change goes
//! back to it at once. The tab keeps only what is not a setting: the name
//! being typed, the hotkey being chosen and how far it is scrolled.

mod choices;
mod form;
mod keys;
mod view;

use std::path::Path;

use iced::advanced::widget::Id;
use sift_core::{
    Command, PerGame,
    filter_editor::{FilterAction, FilterRequest, FilterState, FilterView, Focus, Wanted},
    settings::{
        Change, GameState, HotkeyAction, HotkeyRefused, NameRefused, ProfileEntry, Request,
        SettingsState,
    },
};
use sift_game::Game;
use sift_platform_api::Chord;
use sift_widgets::Element;

use crate::tabs::{
    Action, Context, Tab, TabModule,
    settings::form::{Form, Notice},
};

/// The field for a new profile's name
const NAME: Id = Id::new("profile-name");

/// What the user did in the tab while it showed `game`
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub game: Game,
    pub event: Event,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The tab shows, or the user wants to try saving again
    Refresh,
    /// Try to read the settings file again
    Reload,
    /// Give up the damaged settings file
    StartOver,
    /// Choose a value of the profile in use, or another profile
    Choose(Change),
    /// Save the edits of the open filter, then open the chosen one
    SaveAndSwitch,
    CancelSwitch,
    /// Look at what keeps the open filter from being saved
    ShowFilter,
    /// Ask for a new profile's name
    NewProfile,
    /// The name, as typed
    Name(String),
    CreateProfile,
    CancelName,
    /// Give this action the next key press as its hotkey
    Bind(HotkeyAction),
    /// The next key press; `None` for a key no hotkey can have
    Pressed(Option<Chord>),
    CancelBind,
    /// How far this profile's settings are scrolled now
    Scrolled(String, f32),
}

/// The settings, and each game's controls, kept while another tab or game
/// shows
#[derive(Debug, Default)]
pub struct State {
    settings: SettingsState,
    filters: FilterState,
    forms: PerGame<Form>,
}

impl State {
    /// Take the newest settings from the core
    pub fn take(&mut self, settings: &SettingsState) {
        self.settings.clone_from(settings);
    }

    /// Follow which filters are open and have unsaved edits
    pub fn filter(&mut self, filters: &FilterState) {
        self.filters.clone_from(filters);
        for game in [Game::Poe1, Game::Poe2] {
            if self.edited(game).is_none() {
                // The question is settled, and must not come back with the
                // next edits
                self.forms.get_mut(game).switch = None;
            }
        }
    }

    fn game(&self, game: Game) -> &GameState {
        self.settings.game(game)
    }

    /// The open filter, if it has unsaved edits
    fn edited(&self, game: Game) -> Option<&FilterView> {
        let filter = self.filters.get(game)?;
        filter.modified.then_some(filter)
    }

    /// Whether `change` would open another filter than the edited one
    fn abandons_edits(&self, game: Game, change: &Change) -> bool {
        let Some(edited) = self.edited(game) else {
            return false;
        };
        let state = self.game(game);
        let next: Option<&Path> = match change {
            Change::Filter(path) => Some(path),
            Change::SelectProfile(name) => {
                let mut profiles = state.profiles.iter();
                let Some(profile) = profiles.find(|profile| profile.name == *name) else {
                    return false;
                };
                profile.filter.as_deref()
            }
            _ => return false,
        };
        match edited.wanted {
            Wanted::Open => next != state.chosen.filter.as_deref(),
            // Its path is not known here, as the settings name the next one
            Wanted::Other => {
                let name = next.and_then(Path::file_name).unwrap_or_default();
                name.to_string_lossy() != edited.file
            }
        }
    }

    /// Look for new files and leagues, and for a filter that did not open
    fn refresh(&self, game: Game) -> Action {
        let look = Command::Settings(Request::Refresh(game));
        let unread = self.filters.get(game).is_some_and(|filter| {
            filter.wanted == Wanted::Open && matches!(filter.focus, Focus::Unreadable(_))
        });
        if !unread {
            return Action::Command(look);
        }
        let action = FilterAction::Reload;
        let open = Command::Filter(FilterRequest { game, action });
        Action::Commands(vec![look, open])
    }

    fn choose(&mut self, game: Game, change: Change) -> Option<Action> {
        let asks = self.abandons_edits(game, &change);
        let form = self.forms.get_mut(game);
        form.switch = None;
        if matches!(change, Change::SelectProfile(_)) {
            form.naming = None;
        }
        if asks {
            form.switch = Some(change);
            return None;
        }
        Some(Action::Command(send(game, change)))
    }

    /// Save the open filter and open the chosen one
    ///
    /// The editor opens it only once the edits are saved, so they are safe
    /// even if the save fails.
    fn save_and_switch(&mut self, game: Game) -> Action {
        let action = FilterAction::Save;
        let save = Command::Filter(FilterRequest { game, action });
        let switch = self.forms.get_mut(game).switch.take();
        let change = switch.map(|change| send(game, change));
        Action::Commands([Some(save), change].into_iter().flatten().collect())
    }

    fn create(&mut self, game: Game) -> Option<Action> {
        let taken = self.game(game).profiles.iter();
        let taken = taken.map(|ProfileEntry { name, .. }| name.as_str());
        let typed = self.forms.get(game).naming.as_deref()?;
        match NameRefused::check(typed, taken).map(str::to_owned) {
            Ok(name) => {
                let form = self.forms.get_mut(game);
                form.naming = None;
                // It was about the former profile
                form.switch = None;
                Some(Action::Command(send(game, Change::NewProfile(name))))
            }
            Err(refused) => {
                self.forms.get_mut(game).notice = Some(Notice::Name(refused));
                Some(Action::Focus(NAME))
            }
        }
    }

    fn bind(&mut self, game: Game, chord: Option<Chord>) -> Option<Action> {
        let action = self.forms.get_mut(game).binding.take()?;
        let hotkeys = &self.game(game).chosen.hotkeys;
        let checked = chord
            .ok_or(HotkeyRefused::Unnamed)
            .and_then(|chord| hotkeys.check(action, chord).map(|()| chord));
        match checked {
            Ok(chord) if chord == hotkeys.get(action) => None,
            Ok(chord) => {
                let change = Change::Hotkey(action, chord);
                Some(Action::Command(send(game, change)))
            }
            Err(refused) => {
                self.forms.get_mut(game).notice = Some(Notice::Hotkey(refused));
                None
            }
        }
    }
}

const fn send(game: Game, change: Change) -> Command {
    Command::Settings(Request::Change { game, change })
}

impl TabModule for State {
    type Message = Message;

    fn update(&mut self, Message { game, event }: Message) -> Option<Action> {
        let ask = |request| Some(Action::Command(Command::Settings(request)));
        let form = self.forms.get_mut(game);
        if !matches!(event, Event::Scrolled(..)) {
            form.notice = None;
        }
        if !matches!(event, Event::Scrolled(..) | Event::Pressed(_)) {
            form.binding = None;
        }
        match event {
            Event::Refresh => Some(self.refresh(game)),
            Event::Reload => ask(Request::Reload),
            Event::StartOver => ask(Request::StartOver),
            Event::Choose(change) => self.choose(game, change),
            Event::SaveAndSwitch => Some(self.save_and_switch(game)),
            Event::CancelSwitch => {
                form.switch = None;
                None
            }
            Event::ShowFilter => Some(Action::Show(Tab::Filter)),
            Event::NewProfile => {
                form.naming = Some(String::new());
                Some(Action::Focus(NAME))
            }
            Event::Name(name) => {
                form.naming = Some(name);
                None
            }
            Event::CreateProfile => self.create(game),
            Event::CancelName => {
                form.naming = None;
                None
            }
            Event::Bind(action) => {
                form.binding = Some(action);
                form.notice = Some(Notice::PressKeys);
                None
            }
            Event::Pressed(chord) => self.bind(game, chord),
            Event::CancelBind => None,
            Event::Scrolled(profile, offset) => {
                form.scrolled = Some((profile, offset));
                None
            }
        }
    }

    fn view(&self, context: Context) -> Element<'_, Message> {
        let game = context.theme.game();
        view::settings(self, context.theme).map(move |event| Message { game, event })
    }
}
