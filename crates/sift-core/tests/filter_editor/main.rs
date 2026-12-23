//! The filter editor on hand-written filters in temporary folders
#![cfg(test)]

mod files;
mod queue;
mod session;

use std::{fs, sync::Arc};

use sift_core::{
    filter_editor::{Focus, RuleView},
    price_check::GameData,
};
use sift_game::Game;
use sift_item::{Item, Language};

fn read(path: &str) -> String {
    let path = format!("{}/{path}", env!("CARGO_MANIFEST_DIR"));
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// The fixture filter of `game`
fn filter(game: Game) -> String {
    match game {
        Game::Poe1 => read("tests/fixtures/filter_editor/poe1.filter"),
        Game::Poe2 => read("tests/fixtures/filter_editor/poe2.filter"),
    }
}

/// The body armour its second tier lists
fn armour_text(game: Game) -> String {
    match game {
        Game::Poe1 => read("../sift-item/tests/fixtures/poe1/rare-body-armour-advanced.txt"),
        Game::Poe2 => read("../sift-item/tests/fixtures/poe2/ee2-armour-high-value-rare-item.txt"),
    }
}

fn ring_text() -> String {
    read("../sift-item/tests/fixtures/poe1/rare-ring-basic.txt")
}

fn item(game: Game, text: &str) -> Item {
    sift_item::parse(text, game, Language::English).unwrap()
}

fn data(game: Game) -> GameData {
    GameData::baseline(game).unwrap()
}

#[track_caller]
fn rule(focus: &Focus) -> Arc<RuleView> {
    match focus {
        Focus::Rule(rule) => Arc::clone(rule),
        other => panic!("no rule shows: {other:?}"),
    }
}
