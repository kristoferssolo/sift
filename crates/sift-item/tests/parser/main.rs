//! Parser integration tests: corpus snapshots, round trips and properties
//!
//! Shared helpers live at the crate root so child modules can use them
//! without widening their visibility

#[cfg(test)]
mod corpus;
#[cfg(test)]
mod properties;

use std::{fs, path::Path};

use sift_game::Game;

#[cfg(test)]
struct Fixture {
    game: Game,
    /// `poe1__rare-ring-basic`
    name: String,
    text: String,
}

/// Every fixture, sorted by game and file name
#[cfg(test)]
fn fixtures() -> Vec<Fixture> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut fixtures = Vec::new();
    for (dir, game) in [("poe1", Game::Poe1), ("poe2", Game::Poe2)] {
        let mut paths: Vec<_> = fs::read_dir(root.join(dir))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "txt"))
            .collect();
        paths.sort();
        for path in paths {
            let stem = path.file_stem().unwrap().to_string_lossy();
            fixtures.push(Fixture {
                game,
                name: format!("{dir}__{stem}"),
                text: fs::read_to_string(&path).unwrap(),
            });
        }
    }
    assert!(fixtures.len() > 40, "fixture corpus went missing");
    fixtures
}

/// What `Item::to_string` must print for an input that parses: U+200B
/// removed, lines trimmed at the end, blank lines and empty sections dropped
#[cfg(test)]
fn canonical(text: &str) -> String {
    let text = text.replace('\u{200B}', "");
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
        .collect();
    let sections: Vec<String> = lines
        .split(|line| *line == "--------")
        .filter(|section| !section.is_empty())
        .map(|section| section.join("\n"))
        .collect();
    format!("{}\n", sections.join("\n--------\n"))
}
