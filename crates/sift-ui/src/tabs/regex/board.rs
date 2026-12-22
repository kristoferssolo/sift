//! One game's tools and presets, and what each action does to them

use std::mem;

use iced::advanced::widget::Id;
use sift_core::{
    Command,
    regex::{Change, ChangeId, Outcome, QueryId, RegexState, Request, SavedPreset, ToolId},
};
use sift_game::Game;
use sift_regex::{Preset, Tool};

use crate::tabs::{
    Action,
    regex::{Event, draft::Draft, naming::Naming},
};

/// The field for a preset's name
pub(super) const NAME: Id = Id::new("regex-preset-name");

/// The button that opens that field
pub(super) const SAVE: Id = Id::new("regex-save-preset");

/// A short word on what the last action did
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Notice {
    Copied,
    Saved,
    NameTaken,
    SaveFailed,
    Deleted,
    DeleteFailed,
    /// The chosen preset is from a newer version
    Unreadable,
}

/// A change to the presets that has not ended yet
#[derive(Debug)]
enum Pending {
    Save(ChangeId, Preset),
    Delete(ChangeId, String),
}

#[derive(Debug)]
pub(super) struct Board {
    game: Game,
    /// The tool that shows
    pub(super) draft: Draft,
    /// The game's other tools
    others: Vec<Draft>,
    /// `None` until the core reads them, or when it cannot
    pub(super) presets: Option<Vec<SavedPreset>>,
    /// Whether the core tried to read the presets and could not
    pub(super) presets_failed: bool,
    /// The open name field
    pub(super) naming: Option<Naming>,
    pub(super) notice: Option<Notice>,
    pending: Option<Pending>,
    /// The last number given to a query or a change
    last_id: u64,
}

impl Board {
    pub(super) fn new(game: Game) -> Self {
        let mut tools = tools(game).map(Draft::new);
        // Every game has the custom tool, so the list is never empty
        let draft = tools.next().unwrap_or(const { Draft::new(Tool::Custom) });
        Self {
            game,
            draft,
            others: tools.collect(),
            presets: None,
            presets_failed: false,
            naming: None,
            notice: None,
            pending: None,
            last_id: 0,
        }
    }

    pub(super) const fn game(&self) -> Game {
        self.game
    }

    /// The tools of this game, in display order
    pub(super) fn tools(&self) -> impl Iterator<Item = Tool> + use<> {
        tools(self.game)
    }

    /// Take the core's newest state; returns whether anything changed
    pub(super) fn take(&mut self, state: &RegexState) -> bool {
        let game = self.game;
        let mut changed = false;
        for draft in self.others.iter_mut().chain([&mut self.draft]) {
            let id = ToolId {
                game,
                tool: draft.tool,
            };
            changed |= state.tool(id).is_some_and(|state| draft.take(state));
        }
        let Some(presets) = state.presets(game) else {
            return changed;
        };
        let failed = presets.saved.is_none();
        if self.presets != presets.saved || self.presets_failed != failed {
            self.presets.clone_from(&presets.saved);
            self.presets_failed = failed;
            changed = true;
        }
        presets.last.is_some_and(|last| self.finish(last)) || changed
    }

    /// Show how the change the board waits for ended
    fn finish(&mut self, Change { id, outcome }: Change) -> bool {
        let Some(pending) = self.pending.take_if(|pending| pending.id() == id) else {
            return false;
        };
        self.notice = Some(match (pending, outcome) {
            (Pending::Save(_, preset), Outcome::Done) => {
                self.naming = None;
                // Another tool may hold what the name stood for until now
                self.forget(&preset.name);
                let tool = preset.tool;
                if let Some(draft) = self.drafts().find(|draft| draft.tool == tool) {
                    draft.preset = Some(preset);
                }
                Notice::Saved
            }
            (Pending::Save(..), Outcome::Taken) => Notice::NameTaken,
            (Pending::Save(..), Outcome::Failed) => Notice::SaveFailed,
            (Pending::Delete(_, name), Outcome::Done) => {
                self.forget(&name);
                Notice::Deleted
            }
            (Pending::Delete(..), _) => Notice::DeleteFailed,
        });
        true
    }

    /// No selection is the preset `name` any more
    fn forget(&mut self, name: &str) {
        for draft in self.drafts() {
            draft.preset.take_if(|preset| preset.name == name);
        }
    }

    fn drafts(&mut self) -> impl Iterator<Item = &mut Draft> {
        self.others.iter_mut().chain([&mut self.draft])
    }

    pub(super) fn update(&mut self, event: Event) -> Option<Action> {
        if event != Event::Load {
            self.notice = None;
        }
        match event {
            Event::Load => Some(send(Request::Open(self.tool_id()))),
            Event::SelectTool(tool) => {
                self.show(tool);
                None
            }
            Event::SelectPreset(None) => {
                // Nothing to leave when the selection already is no preset
                self.draft.saved_as()?;
                self.naming = None;
                self.draft.clear();
                self.ask()
            }
            Event::SelectPreset(Some(name)) => self.load(&name),
            Event::DeletePreset => {
                let name = self.draft.saved_as()?.name.clone();
                let id = ChangeId(self.next_id());
                self.pending = Some(Pending::Delete(id, name.clone()));
                let game = self.game;
                Some(send(Request::Delete { id, game, name }))
            }
            Event::Filter(text) => {
                self.draft.filter = text;
                None
            }
            Event::ToggleSelected => {
                self.draft.only_selected = !self.draft.only_selected;
                None
            }
            Event::ShowAll => {
                self.draft.only_selected = false;
                self.draft.filter.clear();
                None
            }
            Event::Clear => {
                self.draft.clear();
                self.ask()
            }
            Event::Toggle(index, choice) => self.draft.toggle(index, choice).then(|| self.ask())?,
            Event::Text(text) => {
                self.draft.text = text;
                self.ask()
            }
            Event::Copy => {
                let text = self.draft.copyable()?.to_owned();
                self.notice = Some(Notice::Copied);
                Some(Action::Copy(text))
            }
            Event::NamePreset => {
                let name = self.draft.preset.as_ref();
                self.naming = Some(Naming::new(name.map(|preset| preset.name.as_str())));
                Some(Action::Focus(NAME))
            }
            Event::Name(typed) => {
                self.naming.as_mut()?.edit(&typed);
                None
            }
            Event::SavePreset => self.save(),
            Event::CancelName => {
                self.naming = None;
                Some(Action::Focus(SAVE))
            }
        }
    }

    /// Whether a preset has the name in the name field
    pub(super) fn overwrites(&self) -> bool {
        let name = self.naming.as_ref().and_then(Naming::name);
        name.is_some_and(|name| self.saved(name).is_some())
    }

    fn saved(&self, name: &str) -> Option<&SavedPreset> {
        let mut presets = self.presets.iter().flatten();
        presets.find(|preset| preset.name == name)
    }

    const fn tool_id(&self) -> ToolId {
        ToolId {
            game: self.game,
            tool: self.draft.tool,
        }
    }

    const fn next_id(&mut self) -> u64 {
        self.last_id = self.last_id.saturating_add(1);
        self.last_id
    }

    /// Show `tool` with the selection it had
    fn show(&mut self, tool: Tool) {
        if let Some(other) = self.others.iter_mut().find(|draft| draft.tool == tool) {
            mem::swap(other, &mut self.draft);
            self.naming = None;
        }
    }

    fn load(&mut self, name: &str) -> Option<Action> {
        let Some(preset) = self.saved(name)?.preset.clone() else {
            self.notice = Some(Notice::Unreadable);
            return None;
        };
        self.show(preset.tool);
        self.naming = None;
        self.draft.load(preset);
        self.ask()
    }

    /// Ask for the string of the changed selection
    fn ask(&mut self) -> Option<Action> {
        let id = QueryId(self.next_id());
        let of = self.tool_id();
        let request = self.draft.ask(id)?;
        Some(send(Request::Search { of, id, request }))
    }

    /// Save the selection; the name field stays open until that worked
    fn save(&mut self) -> Option<Action> {
        if matches!(self.pending, Some(Pending::Save(..))) {
            return None;
        }
        let overwrite = self.overwrites();
        let name = self.naming.as_ref()?.name()?.to_owned();
        if self.draft.is_empty() {
            return None;
        }
        let preset = Preset {
            name,
            game: self.game,
            tool: self.draft.tool,
            request: self.draft.request(),
        };
        let id = ChangeId(self.next_id());
        self.pending = Some(Pending::Save(id, preset.clone()));
        Some(send(Request::Save {
            id,
            preset,
            overwrite,
        }))
    }
}

impl Pending {
    const fn id(&self) -> ChangeId {
        match self {
            Self::Save(id, _) | Self::Delete(id, _) => *id,
        }
    }
}

fn tools(game: Game) -> impl Iterator<Item = Tool> {
    Tool::ALL
        .into_iter()
        .filter(move |tool| tool.supports(game))
}

const fn send(request: Request) -> Action {
    Action::Command(Command::Regex(request))
}
