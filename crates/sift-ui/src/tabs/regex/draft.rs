//! One tool's selection and the newest string for it

use sift_core::regex::{Answered, Mods, QueryId, ToolState};
use sift_regex::{Answer, Engine, Entry, EntryId, Error, Outcome, Phrase, Preset, Request, Tool};

/// What the user asks of a mod
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Highlight items with it
    Want,
    /// Leave out items with it
    Avoid,
}

/// The selection of one tool, and what the core knows about it
///
/// The selection is an engine request, so parts of a preset that the tab has
/// no controls for, such as thresholds, stay in it.
#[derive(Debug)]
pub(super) struct Draft {
    pub(super) tool: Tool,
    /// Everything but `text`
    request: Request,
    /// The free text of the custom tool, as typed
    pub(super) text: String,
    /// The preset the selection started as
    pub(super) preset: Option<Preset>,
    /// `None` until the core loads them
    pub(super) mods: Option<Mods>,
    /// The string the tab waits for or shows; `None` for an empty selection
    query: Option<QueryId>,
    /// The newest string that arrived, for `query` or an earlier one
    answer: Option<Answered>,
    /// The text that filters the mod list, as typed
    pub(super) filter: String,
    /// Whether only selected mods show
    pub(super) only_selected: bool,
}

impl Draft {
    pub(super) const fn new(tool: Tool) -> Self {
        Self {
            tool,
            request: Request {
                mode: sift_regex::Mode::Any,
                wanted: Vec::new(),
                unwanted: Vec::new(),
                phrases: Vec::new(),
                thresholds: Vec::new(),
            },
            text: String::new(),
            preset: None,
            mods: None,
            query: None,
            answer: None,
            filter: String::new(),
            only_selected: false,
        }
    }

    pub(super) fn engine(&self) -> Option<&Engine> {
        match &self.mods {
            Some(Mods::Ready(engine)) => Some(engine.engine()),
            _ => None,
        }
    }

    /// The whole selection
    pub(super) fn request(&self) -> Request {
        let mut request = self.request.clone();
        if !self.text.trim().is_empty() {
            let phrase = Phrase {
                text: self.text.clone(),
                wanted: true,
            };
            request.phrases.insert(0, phrase);
        }
        request
    }

    pub(super) fn is_empty(&self) -> bool {
        self.request.wanted.is_empty()
            && self.request.unwanted.is_empty()
            && self.request.phrases.is_empty()
            && self.request.thresholds.is_empty()
            && self.text.trim().is_empty()
    }

    /// The preset that holds exactly this selection
    pub(super) fn saved_as(&self) -> Option<&Preset> {
        let preset = self.preset.as_ref()?;
        (sorted(preset.request.clone()) == sorted(self.request())).then_some(preset)
    }

    /// Every mod of `engine` with what the selection asks of it, in the
    /// engine's order
    pub(super) fn choices<'e>(&self, engine: &'e Engine) -> Vec<(&'e Entry, Option<Choice>)> {
        let entries = engine.entries();
        entries
            .iter()
            .map(|entry| (entry, self.choice(entry)))
            .collect()
    }

    fn choice(&self, entry: &Entry) -> Option<Choice> {
        let named = |ids: &[EntryId]| ids.iter().any(|id| entry.is_named(id));
        if named(&self.request.wanted) {
            Some(Choice::Want)
        } else {
            named(&self.request.unwanted).then_some(Choice::Avoid)
        }
    }

    /// Ask `choice` of the mod at `index`, or nothing if it already is; a
    /// mod is never both wanted and avoided. Returns whether there is such a
    /// mod
    pub(super) fn toggle(&mut self, index: usize, choice: Choice) -> bool {
        let Some(entry) = self.engine().and_then(|engine| engine.entries().get(index)) else {
            return false;
        };
        let entry = entry.clone();
        let before = self.choice(&entry);
        for ids in [&mut self.request.wanted, &mut self.request.unwanted] {
            ids.retain(|id| !entry.is_named(id));
        }
        if before != Some(choice) {
            let ids = match choice {
                Choice::Want => &mut self.request.wanted,
                Choice::Avoid => &mut self.request.unwanted,
            };
            ids.push(entry.id().clone());
        }
        true
    }

    /// Select nothing, and show every mod again
    pub(super) fn clear(&mut self) {
        self.request = Request::default();
        self.text.clear();
        self.preset = None;
        self.only_selected = false;
    }

    /// Select what `preset` holds, and show every mod again
    pub(super) fn load(&mut self, preset: Preset) {
        self.clear();
        self.filter.clear();
        self.request = preset.request.clone();
        if self.tool == Tool::Custom
            && let Some(at) = self.request.phrases.iter().position(|phrase| phrase.wanted)
        {
            self.text = self.request.phrases.remove(at).text;
        }
        self.preset = Some(preset);
    }

    /// Wait for the string of the changed selection, which gets `id`; returns
    /// what to ask for, unless nothing is selected
    pub(super) fn ask(&mut self, id: QueryId) -> Option<Request> {
        if self.is_empty() {
            self.query = None;
            self.answer = None;
            return None;
        }
        self.query = Some(id);
        Some(self.request())
    }

    /// Take what the core knows about the tool; returns whether anything
    /// changed. Only the answer to the newest selection counts
    pub(super) fn take(&mut self, state: &ToolState) -> bool {
        let mods = self.mods.as_ref() != Some(&state.mods);
        if mods {
            self.mods = Some(state.mods.clone());
        }
        let answer = state
            .answer
            .as_ref()
            .filter(|new| Some(new.id) == self.query && self.answer.as_ref() != Some(new));
        if let Some(answer) = answer {
            self.answer = Some(answer.clone());
        }
        mods || answer.is_some()
    }

    /// The newest string or failure; after a change the previous one, until
    /// the new one arrives
    pub(super) fn result(&self) -> Option<&Result<Answer, Error>> {
        self.answer.as_ref().map(|answer| &answer.result)
    }

    /// The string for exactly this selection, if the game accepts it
    pub(super) fn copyable(&self) -> Option<&str> {
        let answer = self.answer.as_ref()?;
        match &answer.result {
            Ok(Answer {
                outcome: Outcome::Fits(search),
                ..
            }) if Some(answer.id) == self.query => Some(search.as_str()),
            _ => None,
        }
    }
}

/// `request` in an order that does not depend on how it was put together
fn sorted(mut request: Request) -> Request {
    request.wanted.sort();
    request.unwanted.sort();
    request
        .phrases
        .sort_by(|a, b| (a.wanted, &a.text).cmp(&(b.wanted, &b.text)));
    request
        .thresholds
        .sort_by_key(|limit| (limit.property, limit.min));
    request
}

#[cfg(test)]
mod tests {
    use std::slice;

    use sift_core::regex::SharedEngine;
    use sift_data::baseline;
    use sift_game::Game;
    use sift_regex::{Mode, Property, Threshold};

    use super::*;

    fn draft(game: Game, tool: Tool) -> Draft {
        let engine = Engine::new(game, tool, &baseline(game).unwrap()).unwrap();
        let mut draft = Draft::new(tool);
        draft.mods = Some(Mods::Ready(SharedEngine::from(engine)));
        draft
    }

    fn answered(id: u64, draft: &Draft) -> ToolState {
        let result = draft.engine().unwrap().search(&draft.request());
        ToolState {
            mods: draft.mods.clone().unwrap(),
            answer: Some(Answered {
                id: QueryId(id),
                result,
            }),
        }
    }

    #[test]
    fn a_mod_is_wanted_or_avoided_but_never_both() {
        for (game, tool) in [(Game::Poe1, Tool::Maps), (Game::Poe2, Tool::Waystones)] {
            let mut draft = draft(game, tool);
            let id = draft.engine().unwrap().entries()[3].id().clone();
            assert!(draft.toggle(3, Choice::Want));
            assert_eq!(draft.request().wanted, slice::from_ref(&id));
            draft.toggle(3, Choice::Avoid);
            let request = draft.request();
            assert_eq!((request.wanted, request.unwanted), (vec![], vec![id]));
            draft.toggle(3, Choice::Avoid);
            assert!(draft.is_empty());
            assert!(!draft.toggle(usize::MAX, Choice::Want));
        }
    }

    #[test]
    fn free_text_is_one_wanted_phrase() {
        let mut draft = draft(Game::Poe2, Tool::Custom);
        draft.text = "  ".to_owned();
        assert!(draft.is_empty());
        draft.text = "life regen".to_owned();
        let phrase = Phrase {
            text: "life regen".to_owned(),
            wanted: true,
        };
        assert_eq!(draft.request().phrases, [phrase]);
    }

    #[test]
    fn a_preset_keeps_what_the_tab_has_no_controls_for() {
        let phrase = |text: &str, wanted| Phrase {
            text: text.to_owned(),
            wanted,
        };
        let request = Request {
            mode: Mode::All,
            unwanted: vec![EntryId::new("a_mod_the_game_lost")],
            phrases: vec![phrase("fire", false), phrase("cold", true)],
            thresholds: vec![Threshold {
                property: Property::ItemLevel,
                min: 80,
            }],
            ..Request::default()
        };
        for tool in [Tool::Flasks, Tool::Custom] {
            let mut draft = draft(Game::Poe1, tool);
            draft.load(Preset {
                name: "All of it".to_owned(),
                game: Game::Poe1,
                tool,
                request: request.clone(),
            });
            assert!(draft.saved_as().is_some(), "unchanged");
            assert_eq!(sorted(draft.request()), sorted(request.clone()));
            match tool {
                Tool::Custom => draft.text.push('!'),
                _ => assert!(draft.toggle(0, Choice::Want)),
            }
            assert_eq!(draft.saved_as(), None, "changed");
            let changed = draft.request();
            assert_eq!(changed.mode, request.mode);
            assert_eq!(changed.unwanted, request.unwanted);
            assert_eq!(changed.thresholds, request.thresholds);
            assert_eq!(changed.phrases.len(), 2);
        }
    }

    #[test]
    fn an_old_answer_never_replaces_a_newer_one() {
        let mut draft = draft(Game::Poe1, Tool::Maps);
        draft.toggle(0, Choice::Want);
        assert!(draft.ask(QueryId(1)).is_some());
        let first = answered(1, &draft);
        draft.toggle(1, Choice::Want);
        assert!(draft.ask(QueryId(2)).is_some());
        let second = answered(2, &draft);

        assert!(!draft.take(&first));
        assert_eq!(draft.copyable(), None);
        assert!(draft.take(&second));
        let shown = draft.copyable().unwrap().to_owned();
        assert!(!draft.take(&second), "nothing new, no redraw");
        assert!(!draft.take(&first));
        assert_eq!(draft.copyable(), Some(shown.as_str()));

        draft.toggle(2, Choice::Want);
        draft.ask(QueryId(3));
        assert!(draft.result().is_some(), "the last string stays until then");
        assert_eq!(draft.copyable(), None, "but is no answer to copy");
        draft.clear();
        assert_eq!(draft.ask(QueryId(4)), None);
        assert!(!draft.take(&second));
        assert!(draft.result().is_none());
    }
}
