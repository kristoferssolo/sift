//! Thresholds, phrases and stale ids

use std::{collections::BTreeSet, slice};

use sift_data::baseline;
use sift_game::Game;
use sift_regex::{
    Engine, Entry, EntryId, Error, Mode, Outcome, Phrase, Property, Request, Threshold, Tool,
};

use crate::cases::game::{Item, Search};

fn engine(game: Game, tool: Tool) -> Engine {
    Engine::new(game, tool, &baseline(game).unwrap()).unwrap()
}

fn search(engine: &Engine, request: &Request) -> Search {
    let answer = engine.search(request).unwrap();
    let Outcome::Fits(search) = answer.outcome else {
        panic!("{answer:?}");
    };
    Search::parse(search.as_str())
}

/// Property lines as items print them, with `#` for the number
type Lines = &'static [(Property, &'static str)];

const POE1_MAP: Lines = &[
    (Property::AtlasDrops, "Atlas Drops: +#% (augmented)"),
    (Property::ItemQuantity, "Item Quantity: +#% (augmented)"),
    (Property::ItemRarity, "Item Rarity: +#% (augmented)"),
    (Property::PackSize, "Monster Pack Size: +#% (augmented)"),
    (Property::MoreMaps, "More Maps: +#% (augmented)"),
    (Property::MoreThreads, "More Threads: +#% (augmented)"),
    (Property::MoreCurrency, "More Currency: +#% (augmented)"),
    (
        Property::MoreDivinationCards,
        "More Divination Cards: +#% (augmented)",
    ),
    (Property::Tier, "Map (Tier #)"),
    (Property::Quality, "Quality: +#% (augmented)"),
    (Property::ItemLevel, "Item Level: #"),
];

const POE2_WAYSTONE: Lines = &[
    (Property::ItemRarity, "Item Rarity: +#% (augmented)"),
    (Property::PackSize, "Pack Size: +#% (augmented)"),
    (Property::MonsterRarity, "Monster Rarity: +#% (augmented)"),
    (
        Property::MonsterEffectiveness,
        "Monster Effectiveness: +#% (augmented)",
    ),
    (Property::MagicMonsters, "Magic Monsters: +#% (augmented)"),
    (Property::RareMonsters, "Rare Monsters: +#% (augmented)"),
    (
        Property::WaystoneDropChance,
        "Waystone Drop Chance: +#% (augmented)",
    ),
    (Property::RevivesAvailable, "Revives Available: #"),
    (Property::Tier, "Waystone (Tier #)"),
    (Property::ItemLevel, "Item Level: #"),
];

const FLASK: Lines = &[
    (Property::Quality, "Quality: +#% (augmented)"),
    (Property::ItemLevel, "Item Level: #"),
];

const SHOWN: [(Game, Tool, Lines); 6] = [
    (Game::Poe1, Tool::Maps, POE1_MAP),
    (Game::Poe2, Tool::Waystones, POE2_WAYSTONE),
    (Game::Poe1, Tool::Flasks, FLASK),
    (Game::Poe2, Tool::Flasks, FLASK),
    (Game::Poe1, Tool::Custom, FLASK),
    (Game::Poe2, Tool::Custom, FLASK),
];

#[test]
fn thresholds_tell_every_number_up_to_999_apart() {
    let engine = engine(Game::Poe1, Tool::Custom);
    let items: Vec<Item> = (0..=999)
        .map(|value| Item::new(&format!("Quality: +{value}%")))
        .collect();
    for min in 1..=999 {
        let search = search(&engine, &at_least(Property::Quality, min));
        let least = items.iter().position(|item| search.matches(item));
        assert_eq!(least, Some(usize::from(min)));
        // Above the smallest match, every number matches
        assert!(
            items[usize::from(min)..].iter().all(|i| search.matches(i)),
            "{min}"
        );
    }
}

fn at_least(property: Property, min: u16) -> Request {
    Request {
        thresholds: vec![Threshold { property, min }],
        ..Request::default()
    }
}

#[test]
fn thresholds_only_read_their_own_property() {
    for (game, tool, lines) in SHOWN {
        let engine = engine(game, tool);
        let known: BTreeSet<Property> = engine.properties().collect();
        assert_eq!(known, lines.iter().map(|(property, _)| *property).collect());
        let modifiers: Vec<&String> = engine.entries().iter().flat_map(Entry::lines).collect();
        for (property, _) in lines {
            for (min, value) in [(8, 7), (8, 8), (8, 10), (45, 44), (45, 45), (45, 100)] {
                // Every other number on the item is high enough to match
                let mut text = String::new();
                for (other, line) in lines {
                    let shown = if other == property { value } else { 999 };
                    text.push_str(&line.replace('#', &shown.to_string()));
                    text.push('\n');
                }
                for line in &modifiers {
                    text.push_str(&line.replace('#', "999"));
                    text.push('\n');
                }
                let search = search(&engine, &at_least(*property, min));
                assert_eq!(
                    search.matches(&Item::new(&text)),
                    value >= min,
                    "{tool} {property:?} {min} {value}"
                );
            }
        }
    }
}

#[test]
fn phrases_are_literal_and_follow_the_mode() {
    let engine = engine(Game::Poe2, Tool::Custom);
    let phrase = |text: &str, wanted| Phrase {
        text: text.into(),
        wanted,
    };
    let request = |mode| Request {
        mode,
        phrases: vec![
            phrase("+5 (max)", true),
            phrase("Cold", true),
            phrase("Corrupted", false),
        ],
        ..Request::default()
    };
    for (item, any, all) in [
        ("+5 (max)\nCold Damage", true, true),
        ("Cold Damage", true, false),
        ("+5 max", false, false),
        ("+5 (max)\nCold Damage\nCorrupted", false, false),
    ] {
        let item = Item::new(item);
        assert_eq!(search(&engine, &request(Mode::Any)).matches(&item), any);
        assert_eq!(search(&engine, &request(Mode::All)).matches(&item), all);
    }
    for text in ["", "  ", "say \"hi\"", "two\nlines"] {
        let request = Request {
            phrases: vec![phrase(text, true)],
            ..Request::default()
        };
        assert_eq!(
            engine.search(&request),
            Err(Error::UnsearchablePhrase(text.into()))
        );
    }
}

#[test]
fn stale_ids_are_reported_and_never_widen_the_search() {
    let engine = engine(Game::Poe1, Tool::Maps);
    let gone = EntryId::new("removed_in_a_patch");
    let kept = engine.entries()[0].id().clone();
    let request = |wanted: &[&EntryId]| Request {
        wanted: wanted.iter().map(|id| (*id).clone()).collect(),
        thresholds: vec![Threshold {
            property: Property::PackSize,
            min: 20,
        }],
        ..Request::default()
    };
    let stale = engine.search(&request(&[&gone])).unwrap();
    assert_eq!(stale.missing, slice::from_ref(&gone));
    assert_eq!(stale.outcome, Outcome::Empty);

    let partly = engine.search(&request(&[&kept, &gone])).unwrap();
    let whole = engine.search(&request(&[&kept])).unwrap();
    assert_eq!(partly.missing, [gone]);
    assert_eq!(partly.outcome, whole.outcome);
}

#[test]
fn impossible_requests_are_errors() {
    let tables = baseline(Game::Poe1).unwrap();
    assert_eq!(
        Engine::new(Game::Poe1, Tool::Waystones, &tables).unwrap_err(),
        Error::UnsupportedTool {
            game: Game::Poe1,
            tool: Tool::Waystones
        }
    );
    let engine = engine(Game::Poe1, Tool::Flasks);
    let id = engine.entries()[0].id().clone();
    let both = Request {
        wanted: vec![id.clone()],
        unwanted: vec![id.clone()],
        ..Request::default()
    };
    assert_eq!(engine.search(&both), Err(Error::Conflict(id)));
    assert_eq!(
        engine.search(&at_least(Property::PackSize, 10)),
        Err(Error::UnsupportedProperty(Property::PackSize))
    );
    assert_eq!(
        engine.search(&at_least(Property::Quality, 1000)),
        Err(Error::ThresholdTooHigh(1000))
    );
}
