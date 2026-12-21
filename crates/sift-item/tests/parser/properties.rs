//! Property tests: no panics on any input, and exact round trips for every
//! input that parses

use std::sync::LazyLock;

use proptest::{prelude::*, sample::select};
use sift_game::Game;
use sift_item::{Item, Language, Requirement, parse};

use crate::{canonical, fixtures};

/// Every distinct fixture line, to build inputs close to real item text
static LINES: LazyLock<Vec<String>> = LazyLock::new(|| {
    let mut lines: Vec<String> = fixtures()
        .iter()
        .flat_map(|fixture| fixture.text.lines().map(str::to_owned).collect::<Vec<_>>())
        .collect();
    lines.sort();
    lines.dedup();
    lines
});

static TEXTS: LazyLock<Vec<(Game, String)>> = LazyLock::new(|| {
    fixtures()
        .into_iter()
        .map(|fixture| (fixture.game, fixture.text))
        .collect()
});

fn game() -> impl Strategy<Value = Game> {
    prop_oneof![Just(Game::Poe1), Just(Game::Poe2)]
}

/// Fragments that sit on classifier boundaries
fn tricky_line() -> impl Strategy<Value = String> {
    let pieces = select(vec![
        "--------",
        "{ ",
        " }",
        "\"",
        " (",
        ")",
        ": ",
        " \u{2014} ",
        " -- ",
        ", ",
        "(Tier: ",
        "(Rank: ",
        "Rarity: ",
        "Item Class: ",
        "Requires: ",
        "Requirements:",
        "Sockets: ",
        "Note: ",
        "Level",
        " (implicit)",
        " (crafted)",
        " (added rune)",
        " \u{2014} Unscalable Value",
        "Unidentified (Tier ",
        "R-G",
        " S",
        "0",
        "07",
        "+1",
        "-",
        "4294967296",
        "\u{200B}",
        "\r",
        " ",
        "\t",
        "Corrupted",
        "Shaper Item",
        "Sanctified",
        "You cannot use this item. Its stats will be ignored",
        "Prefix Modifier",
        "é",
        "Quality",
        "%",
        ".",
    ]);
    prop::collection::vec(pieces, 0..8).prop_map(|pieces| pieces.concat())
}

fn line() -> impl Strategy<Value = String> {
    prop_oneof![
        4 => select(LINES.clone()),
        2 => tricky_line(),
        1 => any::<String>(),
    ]
}

/// Lines joined by `\n`, sometimes `\r\n`
fn document() -> impl Strategy<Value = String> {
    (prop::collection::vec(line(), 0..40), any::<bool>())
        .prop_map(|(lines, crlf)| lines.join(if crlf { "\r\n" } else { "\n" }))
}

/// A fixture with some lines replaced, removed or duplicated
fn mutated_fixture() -> impl Strategy<Value = (Game, String)> {
    let edits = prop::collection::vec((any::<prop::sample::Index>(), 0..3_u8, line()), 1..6);
    (select(TEXTS.clone()), edits).prop_map(|((game, text), edits)| {
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        for (index, kind, line) in edits {
            if lines.is_empty() {
                lines.push(line);
                continue;
            }
            let at = index.index(lines.len());
            match kind {
                0 => lines[at] = line,
                1 => {
                    lines.remove(at);
                }
                _ => lines.insert(at, line),
            }
        }
        (game, lines.join("\n"))
    })
}

/// Parse, then check the serializer and every accessor on success
fn check(game: Game, text: &str) -> Result<(), TestCaseError> {
    let Ok(item) = parse(text, game, Language::English) else {
        return Ok(());
    };
    let rendered = item.to_string();
    prop_assert_eq!(&rendered, &canonical(text));
    prop_assert_eq!(parse(&rendered, game, Language::English), Ok(item.clone()));
    exercise(&item);
    Ok(())
}

/// Call every accessor; none may panic on any parsed item
fn exercise(item: &Item) {
    let _ = (
        item.item_level(),
        item.quality(),
        item.gem_level(),
        item.map_tier(),
        item.stack_size(),
        item.note(),
        item.copy_mode(),
        item.is_corrupted(),
        item.is_mirrored(),
        item.is_unidentified(),
        item.influences().count(),
        item.sockets().map(|s| (s.count(), s.max_links())),
    );
    for kind in [
        Requirement::Level,
        Requirement::Strength,
        Requirement::Dexterity,
        Requirement::Intelligence,
    ] {
        let _ = item.requirement(kind);
    }
    for modifier in item.modifiers() {
        let _ = (modifier.source(), modifier.affix());
        for line in modifier.lines() {
            let _ = (line.stat_text(), line.rolls().count(), line.is_reminder());
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    #[test]
    fn arbitrary_strings_never_panic(game in game(), text in any::<String>()) {
        check(game, &text)?;
    }

    #[test]
    fn item_like_documents_round_trip(game in game(), text in document()) {
        check(game, &text)?;
    }

    #[test]
    fn documents_behind_a_name_plate_round_trip(game in game(), text in document()) {
        check(game, &format!("Item Class: Rings\nRarity: Rare\nName\nBase\n--------\n{text}"))?;
    }

    #[test]
    fn mutated_fixtures_round_trip((game, text) in mutated_fixture()) {
        check(game, &text)?;
    }
}
