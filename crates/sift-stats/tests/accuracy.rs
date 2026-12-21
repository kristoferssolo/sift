//! Agreement with the hand-checked labelled set in `fixtures/labelled.tsv`
#![cfg(test)]

use std::{fs, path::Path};

use sift_game::Game;
use sift_item::{ModSource, Rarity};
use sift_stats::{Context, StatIndex};

/// Share of lines that must match their label
const REQUIRED: f64 = 0.98;

struct Line {
    game: Game,
    source: ModSource,
    class: String,
    rarity: Option<Rarity>,
    name: Option<String>,
    text: String,
    expected: String,
}

fn optional(field: &str) -> Option<&str> {
    (field != "-").then_some(field)
}

fn source(name: &str) -> ModSource {
    match name {
        "explicit" => ModSource::Explicit,
        "implicit" => ModSource::Implicit,
        "enchant" => ModSource::Enchant,
        "crafted" => ModSource::Crafted,
        "fractured" => ModSource::Fractured,
        "desecrated" => ModSource::Desecrated,
        "rune" => ModSource::Rune,
        "scourge" => ModSource::Scourge,
        "corruption" => ModSource::Corruption,
        other => panic!("unknown source {other}"),
    }
}

fn rarity(name: &str) -> Option<Rarity> {
    match name {
        "magic" => Some(Rarity::Magic),
        "rare" => Some(Rarity::Rare),
        "unique" => Some(Rarity::Unique),
        "-" => None,
        other => panic!("unknown rarity {other}"),
    }
}

fn labelled() -> Vec<Line> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/labelled.tsv");
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            let [game, source_name, class, rarity_name, name, text, expected] = fields[..] else {
                panic!("expected 7 fields: {line}");
            };
            Line {
                game: game.parse().unwrap(),
                source: source(source_name),
                class: class.to_owned(),
                rarity: rarity(rarity_name),
                name: optional(name).map(str::to_owned),
                text: text.replace("\\n", "\n"),
                expected: expected.to_owned(),
            }
        })
        .collect()
}

#[test]
fn labelled_lines_agree() {
    let lines = labelled();
    assert!(lines.len() >= 200, "labelled set shrank to {}", lines.len());
    for game in [Game::Poe1, Game::Poe2] {
        assert!(
            lines.iter().filter(|line| line.game == game).count() >= 50,
            "too few {game} lines"
        );
    }
    let indexes = [
        StatIndex::baseline(Game::Poe1).unwrap(),
        StatIndex::baseline(Game::Poe2).unwrap(),
    ];
    let mut misses = Vec::new();
    for line in &lines {
        let index = indexes.iter().find(|i| i.game() == line.game).unwrap();
        let mut context = Context::new(line.game)
            .with_source(line.source)
            .with_class(&line.class);
        if let Some(rarity) = &line.rarity {
            context = context.with_rarity(rarity);
        }
        if let Some(name) = &line.name {
            context = context.with_name(name);
        }
        let outcome = index.match_text(&line.text, &context);
        if outcome.as_ref().map(|m| m.trade_id) != Ok(line.expected.as_str()) {
            misses.push(format!(
                "{:?} {:?}: expected {}, got {outcome:?}",
                line.game, line.text, line.expected
            ));
        }
    }
    let total = u32::try_from(lines.len()).unwrap();
    let agreed = total - u32::try_from(misses.len()).unwrap();
    let rate = f64::from(agreed) / f64::from(total);
    println!("agreement {agreed}/{total} = {:.1}%", rate * 100.0);
    for miss in &misses {
        println!("miss: {miss}");
    }
    assert!(rate >= REQUIRED, "agreement {rate:.3} below {REQUIRED}");
}
