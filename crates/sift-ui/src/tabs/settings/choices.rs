//! What each selector offers, with the choice in use always among it

use std::{
    iter,
    path::{Path, PathBuf},
};

use sift_core::{
    filter_editor::{FilterView, Focus, Unreadable, Wanted},
    settings::{
        Currency, Filters, GameState, HotkeyAction, LeagueChoice, Leagues, OverlaySize, Sellers,
    },
};
use sift_game::Game;

use crate::tabs::parts::Choice;

/// The current league, whichever that is, then those of the trade site by
/// name; one that ended stays while it is chosen
pub(super) fn leagues(state: &GameState) -> Vec<Choice<LeagueChoice>> {
    let listed = match &state.leagues {
        Leagues::Listed(leagues) => leagues.as_slice(),
        Leagues::Loading | Leagues::Failed => &[],
    };
    let current = "Current league";
    let current = Choice {
        value: state.current(),
        label: state.current_league.as_ref().map_or_else(
            || current.to_owned(),
            |league| format!("{current} ({league})"),
        ),
    };
    let named = listed.iter().map(|league| Choice {
        value: LeagueChoice::Fixed(league.id.clone()),
        label: league.text.clone(),
    });
    let mut choices = iter::once(current).chain(named).collect();
    let chosen = &state.chosen;
    let ended = if chosen.league_ended { " (ended)" } else { "" };
    let label = format!("{}{ended}", chosen.league.0);
    include(&mut choices, state.league.clone(), label);
    choices
}

pub(super) fn sellers() -> Vec<Choice<Sellers>> {
    choices([
        (Sellers::Online, "Online only"),
        (Sellers::All, "All sellers"),
    ])
}

pub(super) fn currencies(game: Game) -> Vec<Choice<Currency>> {
    let base = match game {
        Game::Poe1 => "Chaos",
        Game::Poe2 => "Exalted",
    };
    choices([(Currency::Base, base), (Currency::Divine, "Divine")])
}

pub(super) fn sizes(chosen: OverlaySize) -> Vec<Choice<OverlaySize>> {
    let label = |size: OverlaySize| format!("{}%", size.percent());
    let sizes = OverlaySize::ALL.into_iter().map(|value| Choice {
        value,
        label: label(value),
    });
    let mut choices = sizes.collect();
    // From a settings file edited by hand
    include(&mut choices, chosen, label(chosen));
    choices
}

/// The filter files by name; one from elsewhere stays while it is chosen
pub(super) fn filters(state: &GameState) -> Vec<Choice<PathBuf>> {
    let listed = match &state.filters {
        Filters::Listed(files) => files.as_slice(),
        Filters::Loading | Filters::NoFolder => &[],
    };
    let mut choices = Vec::<Choice<PathBuf>>::new();
    for path in listed.iter().chain(&state.chosen.filter) {
        let name = file_name(path);
        let same = choices
            .iter()
            .filter(|choice| file_name(&choice.value) == name)
            .count();
        // Two games of one account can have a filter of the same name
        let label = match same.checked_add(1) {
            None | Some(1) => name,
            Some(number) => format!("{name} ({number})"),
        };
        include(&mut choices, path.clone(), label);
    }
    choices
}

/// What to know about the league
pub(super) const fn league_problem(state: &GameState) -> Option<&'static str> {
    match (state.chosen.league_ended, &state.leagues) {
        (true, _) => Some("This league has ended"),
        (false, Leagues::Failed) => Some("Couldn’t load the leagues"),
        (false, Leagues::Loading | Leagues::Listed(_)) => None,
    }
}

/// What to know about the hotkey of `action`
pub(super) fn hotkey_problem(state: &GameState, action: HotkeyAction) -> Option<&'static str> {
    let taken = state.taken.contains(&action);
    taken.then_some("Another program uses this hotkey")
}

pub(super) fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// What to know about the filter file, unless it simply opened
pub(super) fn filter_problem(
    state: &GameState,
    filter: Option<&FilterView>,
) -> Option<&'static str> {
    let unreadable = filter.and_then(|filter| match (filter.wanted, &filter.focus) {
        (Wanted::Open, Focus::Unreadable(why)) => Some(*why),
        _ => None,
    });
    let problem = match (&state.chosen.filter, unreadable, &state.filters) {
        (Some(_), Some(Unreadable::Missing), _) => "The file is missing",
        (Some(_), Some(Unreadable::NotText), _) => "The file is not a loot filter",
        (Some(_), Some(Unreadable::Refused), _) => "The file can’t be read",
        // Deleted while it was open
        (Some(_), None, _) if state.filter_missing => "The file is missing",
        (None, _, Filters::NoFolder) => "The game has no filter folder yet",
        (None, _, Filters::Listed(files)) if files.is_empty() => "The filter folder is empty",
        _ => return None,
    };
    Some(problem)
}

fn choices<T, const N: usize>(choices: [(T, &str); N]) -> Vec<Choice<T>> {
    choices
        .map(|(value, label)| Choice {
            value,
            label: label.to_owned(),
        })
        .into()
}

/// Add `value` unless it is there
fn include<T: PartialEq>(choices: &mut Vec<Choice<T>>, value: T, label: String) {
    if !choices.iter().any(|choice| choice.value == value) {
        choices.push(Choice { value, label });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sift_core::settings::GamePreferences;
    use sift_game::LeagueId;
    use sift_pricing::{League, LeagueKind};

    use super::*;

    fn labels<T>(choices: Vec<Choice<T>>) -> Vec<String> {
        choices.into_iter().map(|choice| choice.label).collect()
    }

    fn state(chosen: GamePreferences) -> GameState {
        let league = League {
            id: LeagueId("Standard".to_owned()),
            text: "Standard".to_owned(),
            kind: LeagueKind::of("Standard"),
        };
        GameState {
            chosen,
            leagues: Leagues::Listed(Arc::new(vec![league])),
            ..GameState::default()
        }
    }

    #[test]
    fn a_league_that_ended_stays_in_the_list_while_chosen() {
        let league = LeagueId("Keepers".to_owned());
        let mut ended = state(GamePreferences {
            league: league.clone(),
            league_ended: true,
            ..GamePreferences::default()
        });
        ended.league = LeagueChoice::Fixed(league);
        let expected = ["Current league", "Standard", "Keepers (ended)"];
        assert_eq!(labels(leagues(&ended)), expected);
        let other = state(GamePreferences::default());
        assert_eq!(labels(leagues(&other)), expected[..2]);
    }

    #[test]
    fn the_current_league_comes_first_with_its_name_once_known() {
        let mut state = state(GamePreferences::default());
        state.current_league = Some("Keepers".to_owned());
        for league in [
            LeagueChoice::default(),
            LeagueChoice::Current { hardcore: true },
            LeagueChoice::Fixed(LeagueId("Standard".to_owned())),
        ] {
            state.league = league;
            let choices = leagues(&state);
            assert_eq!(choices[0].value, state.current());
            assert!(choices.iter().any(|choice| choice.value == state.league));
            let expected = ["Current league (Keepers)", "Standard"];
            assert_eq!(labels(choices), expected);
        }
    }

    #[test]
    fn filters_of_the_same_name_can_be_told_apart() {
        let files = ["one/A.filter", "one/B.filter", "two/A.filter"];
        let mut state = state(GamePreferences {
            filter: Some("elsewhere/C.filter".into()),
            ..GamePreferences::default()
        });
        assert_eq!(labels(filters(&state)), ["C.filter"], "not listed yet");
        state.filters = Filters::Listed(Arc::new(files.map(PathBuf::from).into()));
        let expected = ["A.filter", "B.filter", "A.filter (2)", "C.filter"];
        assert_eq!(labels(filters(&state)), expected);
        state.chosen.filter = Some(files[1].into());
        assert_eq!(labels(filters(&state)), expected[..3]);
    }

    #[test]
    fn the_league_row_says_what_is_wrong() {
        let mut state = state(GamePreferences::default());
        assert_eq!(league_problem(&state), None);
        state.leagues = Leagues::Failed;
        assert_eq!(league_problem(&state), Some("Couldn’t load the leagues"));
        state.chosen.league_ended = true;
        assert_eq!(league_problem(&state), Some("This league has ended"));
    }

    #[test]
    fn only_a_hotkey_that_is_taken_says_so() {
        let mut state = state(GamePreferences::default());
        state.taken = vec![HotkeyAction::Regex];
        let problem = hotkey_problem(&state, HotkeyAction::Regex);
        assert_eq!(problem, Some("Another program uses this hotkey"));
        assert_eq!(hotkey_problem(&state, HotkeyAction::History), None);
    }

    #[test]
    fn the_filter_row_says_what_is_wrong() {
        let view = |focus| FilterView {
            file: "A.filter".to_owned(),
            modified: false,
            wanted: Wanted::Open,
            can_undo: false,
            can_redo: false,
            backups: Vec::new(),
            notice: None,
            focus,
        };
        let missing = view(Focus::Unreadable(Unreadable::Missing));
        let chosen = state(GamePreferences {
            filter: Some("A.filter".into()),
            ..GamePreferences::default()
        });
        let problem = filter_problem(&chosen, Some(&missing));
        assert_eq!(problem, Some("The file is missing"));
        assert_eq!(filter_problem(&chosen, Some(&view(Focus::NoItem))), None);
        // The edited filter is missing, not the chosen one
        let other = FilterView {
            wanted: Wanted::Other,
            ..missing
        };
        assert_eq!(filter_problem(&chosen, Some(&other)), None);
        let deleted = GameState {
            filter_missing: true,
            ..chosen
        };
        let problem = filter_problem(&deleted, Some(&view(Focus::NoItem)));
        assert_eq!(problem, Some("The file is missing"));

        let mut none = state(GamePreferences::default());
        assert_eq!(filter_problem(&none, None), None, "still looking");
        none.filters = Filters::NoFolder;
        let problem = filter_problem(&none, None);
        assert_eq!(problem, Some("The game has no filter folder yet"));
    }
}
