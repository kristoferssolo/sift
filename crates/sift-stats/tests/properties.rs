//! Property tests: matching never panics, whatever the text or context
#![cfg(test)]

use std::sync::LazyLock;

use proptest::{prelude::*, sample::select};
use sift_game::Game;
use sift_item::{ModSource, Rarity};
use sift_stats::{Context, StatIndex, Unmatched};

static INDEXES: LazyLock<[StatIndex; 2]> = LazyLock::new(|| {
    [
        StatIndex::baseline(Game::Poe1).unwrap(),
        StatIndex::baseline(Game::Poe2).unwrap(),
    ]
});

/// Fragments near the scanner's boundaries: signs, ranges, placeholders,
/// markup, suffixes and real stat words
fn fragment() -> impl Strategy<Value = String> {
    prop_oneof![
        select(vec![
            "+",
            "-",
            "(",
            ")",
            "{",
            "}",
            "[",
            "]",
            "|",
            "#",
            ".",
            "%",
            " ",
            "\n",
            "0",
            "1.5",
            "-40-+40",
            "99999999999999999999",
            "(1-",
            " (implicit)",
            " (crafted)",
            " (added rune)",
            "to maximum Life",
            "increased",
            "reduced",
            "Adds ",
            " to ",
            "Physical Damage",
            "Spirit",
            "\u{2014}",
            "\u{fffd}",
            "é",
        ])
        .prop_map(str::to_owned),
        "\\PC{0,8}",
    ]
}

fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(fragment(), 0..24).prop_map(|parts| parts.concat())
}

fn source() -> impl Strategy<Value = ModSource> {
    select(vec![
        ModSource::Explicit,
        ModSource::Implicit,
        ModSource::Enchant,
        ModSource::Crafted,
        ModSource::Fractured,
        ModSource::Desecrated,
        ModSource::Rune,
        ModSource::Scourge,
        ModSource::Corruption,
        ModSource::Unknown,
    ])
}

proptest! {
    #[test]
    fn matching_never_panics(
        text in text(),
        game in prop_oneof![Just(Game::Poe1), Just(Game::Poe2)],
        index in 0_usize..2,
        source in source(),
        class in select(vec!["Bows", "Gloves", "Rings", "Jewels", "Charms", ""]),
        unique in any::<bool>(),
        name in select(vec!["", "of the Stars", "Seraphim's"]),
    ) {
        let rarity = if unique { Rarity::Unique } else { Rarity::Rare };
        let mut context = Context::new(game)
            .with_source(source)
            .with_class(class)
            .with_rarity(&rarity);
        if !name.is_empty() {
            context = context.with_name(name);
        }
        let index = &INDEXES[index];
        let line = index.match_line(&text, &context);
        let raw = index.match_text(&text, &context);
        if index.game() != game {
            prop_assert_eq!(line, Err(Unmatched::WrongGame));
            prop_assert_eq!(raw, Err(Unmatched::WrongGame));
        }
    }
}
