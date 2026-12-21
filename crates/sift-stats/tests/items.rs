//! Matching whole items from the `sift-item` fixture corpus
#![cfg(test)]

use std::{fs, path::Path};

use sift_game::Game;
use sift_item::{Language, Roll, parse};
use sift_stats::{Context, ItemStat, StatIndex};

fn fixture(game: Game, name: &str) -> String {
    let dir = match game {
        Game::Poe1 => "poe1",
        Game::Poe2 => "poe2",
    };
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../sift-item/tests/fixtures")
        .join(dir)
        .join(name);
    fs::read_to_string(path).unwrap()
}

fn find<'a, 'i>(stats: &'a [ItemStat<'i>], text: &str) -> &'a ItemStat<'i> {
    stats.iter().find(|stat| stat.text == text).unwrap()
}

#[test]
fn basic_copy_lines_join_into_multi_line_stats() {
    let index = StatIndex::baseline(Game::Poe1).unwrap();
    let item = parse(
        &fixture(Game::Poe1, "magic-life-flask-advanced.txt"),
        Game::Poe1,
        Language::English,
    )
    .unwrap();
    let stats = index.match_item(&item);
    let immunity = find(
        &stats,
        "Grants Immunity to Bleeding for 13(12-14) seconds if used while Bleeding\n\
         Grants Immunity to Corrupted Blood for 13(12-14) seconds if used while affected by Corrupted Blood",
    );
    let matched = immunity.outcome.as_ref().unwrap();
    assert_eq!(matched.trade_id, "explicit.stat_182714578");
    assert_eq!(matched.rolls[0].min, Some(12.0));
}

#[test]
fn advanced_copy_names_and_sources_choose_trade_groups() {
    let index = StatIndex::baseline(Game::Poe2).unwrap();
    let item = parse(
        &fixture(Game::Poe2, "ee2-item-all-the-modifier-types.txt"),
        Game::Poe2,
        Language::English,
    )
    .unwrap();
    let stats = index.match_item(&item);
    let id = |text| {
        find(&stats, text)
            .outcome
            .as_ref()
            .map(|m| m.trade_id)
            .unwrap()
    };
    assert_eq!(
        id("Adds 10(1-16) to 273(239-300) Lightning Damage"),
        "fractured.stat_3336890334"
    );
    assert_eq!(
        id("Gain 21(21-27) Mana per enemy killed"),
        "desecrated.stat_1368271171"
    );
    assert_eq!(id("18% increased Physical Damage"), "rune.stat_1509134228");
    assert_eq!(
        id("45% increased Elemental Damage with Attacks"),
        "enchant.stat_387439868"
    );
}

#[test]
fn most_corpus_lines_match() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../sift-item/tests/fixtures");
    let (mut total, mut matched) = (0_u32, 0_u32);
    for (dir, game) in [("poe1", Game::Poe1), ("poe2", Game::Poe2)] {
        let index = StatIndex::baseline(game).unwrap();
        for entry in fs::read_dir(root.join(dir)).unwrap() {
            let text = fs::read_to_string(entry.unwrap().path()).unwrap();
            let Ok(item) = parse(&text, game, Language::English) else {
                continue;
            };
            for stat in index.match_item(&item) {
                total += 1;
                matched += u32::from(stat.outcome.is_ok());
            }
        }
    }
    let rate = f64::from(matched) / f64::from(total);
    println!("corpus: {matched}/{total} stat lines matched");
    // The rest are option stats, data the bundle lacks and invented lines
    assert!(rate > 0.85, "corpus match rate fell to {rate:.3}");
}

#[test]
fn rolls_carry_the_sign_of_the_trade_text() {
    let poe1 = StatIndex::baseline(Game::Poe1).unwrap();
    let gloves = Context::new(Game::Poe1).with_class("Gloves");
    let attack_speed = poe1
        .match_line("10(8-12)% reduced Attack Speed", &gloves)
        .unwrap();
    assert_eq!(attack_speed.trade_text, "#% increased Attack Speed");
    assert_eq!(
        attack_speed.rolls,
        [Roll {
            value: -10.0,
            min: Some(-12.0),
            max: Some(-8.0)
        }]
    );

    let poe2 = StatIndex::baseline(Game::Poe2).unwrap();
    let flask = Context::new(Game::Poe2).with_class("Life Flasks");
    let charges = poe2
        .match_line("22(20-25)% reduced Flask Charges used", &flask)
        .unwrap();
    assert_eq!(charges.trade_id, "explicit.stat_644456512");
    assert_eq!(charges.trade_text, "#% reduced Flask Charges used");
    assert_eq!(
        charges.rolls,
        [Roll {
            value: 22.0,
            min: Some(20.0),
            max: Some(25.0)
        }]
    );
}
