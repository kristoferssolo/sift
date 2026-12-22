//! What the tab says about a search string and about the presets

use sift_regex::{Answer, Engine, EntryId, Error, Outcome, SearchText, TooLong, Tool};
use sift_widgets::theme::TextClass;

use crate::tabs::regex::board::Notice;

/// Longest mod name in a line of advice, in characters
const LONGEST_NAME: usize = 36;

/// What stands in the place of the search string before there is one
pub(super) const fn placeholder(tool: Tool) -> &'static str {
    match tool {
        Tool::Custom => "Type a text to build a search.",
        _ => "Select a mod to build a search.",
    }
}

/// The string to show, even one that is too long
pub(super) const fn search(result: &Result<Answer, Error>) -> Option<&SearchText> {
    match result {
        Ok(answer) => match &answer.outcome {
            Outcome::Empty => None,
            Outcome::Fits(search) => Some(search),
            Outcome::TooLong(long) => Some(&long.search),
        },
        Err(_) => None,
    }
}

/// Whether the string, if there is one, can be pasted into the game
pub(super) const fn fits(result: &Result<Answer, Error>) -> bool {
    matches!(
        result,
        Ok(Answer {
            outcome: Outcome::Fits(_),
            ..
        })
    )
}

/// The lines below the string: what is wrong with it, if anything
pub(super) fn problems(
    result: &Result<Answer, Error>,
    engine: &Engine,
) -> Vec<(String, TextClass)> {
    let answer = match result {
        Ok(answer) => answer,
        Err(error) => return vec![(failure(error, engine), TextClass::Negative)],
    };
    let missing = match answer.missing.len() {
        0 => None,
        1 => Some("1 selected mod is no longer in the game.".to_owned()),
        count => Some(format!("{count} selected mods are no longer in the game.")),
    };
    let long = match &answer.outcome {
        Outcome::TooLong(long) => Some(advice(long, engine)),
        Outcome::Empty | Outcome::Fits(_) => None,
    };
    let missing = missing.map(|line| (line, TextClass::Warning));
    let long = long.map(|line| (line, TextClass::Negative));
    missing.into_iter().chain(long).collect()
}

/// How far a search is over the limit and what to deselect
fn advice(long: &TooLong, engine: &Engine) -> String {
    let over = long.search.length().saturating_sub(long.limit);
    let drop = long.reduced.as_ref().map(|reduced| reduced.drop.as_slice());
    match drop {
        Some([first]) => format!("{over} over the limit. Deselect {}.", name(first, engine)),
        Some([first, rest @ ..]) => format!(
            "{over} over the limit. Deselect {} and {} more.",
            name(first, engine),
            rest.len()
        ),
        Some([]) | None => format!("{over} over the limit. Shorten the search."),
    }
}

fn failure(error: &Error, engine: &Engine) -> String {
    match error {
        Error::Conflict(id) => {
            format!("Every item with {} has an avoided mod.", name(id, engine))
        }
        Error::Indistinct(id) => {
            format!("The game can’t tell {} from other mods.", name(id, engine))
        }
        Error::UnsearchablePhrase(_) => "The game can’t search for quotes.".to_owned(),
        Error::UnsupportedProperty(_)
        | Error::ThresholdTooHigh(_)
        | Error::UnsupportedTool { .. }
        | Error::MissingPool(_) => "The game can’t search for this preset.".to_owned(),
    }
}

/// A mod's text in quotes, cut short to fit into a line
fn name(id: &EntryId, engine: &Engine) -> String {
    let line = engine.entry(id).and_then(|entry| entry.lines().first());
    let text = line.map_or(id.as_str(), String::as_str);
    if text.chars().count() <= LONGEST_NAME {
        return format!("“{text}”");
    }
    let short: String = text.chars().take(LONGEST_NAME).collect();
    format!("“{}…”", short.trim_end())
}

pub(super) const fn notice(notice: Notice) -> (&'static str, TextClass) {
    match notice {
        Notice::Copied => ("Copied", TextClass::Dim),
        Notice::Saved => ("Preset saved", TextClass::Dim),
        Notice::Deleted => ("Preset deleted", TextClass::Dim),
        Notice::NameTaken => ("That name is taken", TextClass::Negative),
        Notice::SaveFailed => ("Couldn’t save the preset", TextClass::Negative),
        Notice::DeleteFailed => ("Couldn’t delete the preset", TextClass::Negative),
        Notice::Unreadable => ("That preset needs a newer Sift", TextClass::Negative),
    }
}

#[cfg(test)]
mod tests {
    use sift_data::baseline;
    use sift_game::Game;
    use sift_regex::{Phrase, Request};

    use super::*;

    fn engine(game: Game, tool: Tool) -> Engine {
        Engine::new(game, tool, &baseline(game).unwrap()).unwrap()
    }

    fn lines(engine: &Engine, request: &Request) -> Vec<String> {
        let lines = problems(&engine.search(request), engine).into_iter();
        lines.map(|(line, _)| line).collect()
    }

    #[test]
    fn a_search_that_is_too_long_names_a_mod_to_deselect() {
        let maps = engine(Game::Poe1, Tool::Maps);
        let every_second = maps.entries().iter().step_by(2);
        let request = Request {
            unwanted: every_second.map(|entry| entry.id().clone()).collect(),
            ..Request::default()
        };
        let long = lines(&maps, &request);
        let [line] = long.as_slice() else {
            panic!("{long:?}");
        };
        assert!(line.contains("over the limit. Deselect “"), "{line}");
        assert!(line.chars().count() <= 85, "one line: {line}");

        let engine = engine(Game::Poe1, Tool::Custom);
        let request = Request {
            phrases: vec![Phrase {
                text: "a".repeat(260),
                wanted: true,
            }],
            ..Request::default()
        };
        let expected = ["10 over the limit. Shorten the search."];
        assert_eq!(lines(&engine, &request), expected);
    }

    #[test]
    fn failures_say_what_is_wrong() {
        let custom = engine(Game::Poe1, Tool::Custom);
        let quotes = Request {
            phrases: vec![Phrase {
                text: "\"life\"".to_owned(),
                wanted: true,
            }],
            ..Request::default()
        };
        assert_eq!(
            lines(&custom, &quotes),
            ["The game can’t search for quotes."]
        );

        let maps = engine(Game::Poe1, Tool::Maps);
        let id = maps.entries()[0].id().clone();
        let both = Request {
            wanted: vec![id.clone()],
            unwanted: vec![id, EntryId::new("gone")],
            ..Request::default()
        };
        let [line] = lines(&maps, &both).try_into().unwrap();
        assert!(line.starts_with("Every item with “"), "{line}");
        let gone = Request {
            wanted: vec![EntryId::new("gone")],
            ..Request::default()
        };
        let expected = ["1 selected mod is no longer in the game."];
        assert_eq!(lines(&maps, &gone), expected);
    }
}
