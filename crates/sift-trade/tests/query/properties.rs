//! Building and rendering a query never panics and never produces a body
//! the API would reject

use std::sync::LazyLock;

use proptest::prelude::*;
use sift_game::Game;
use sift_item::{Language, ModSource, Roll, parse};
use sift_stats::{ItemStat, StatIndex, StatMatch, Unmatched};
use sift_trade::{BuildOptions, Tolerance, TradeQuery};

const SOURCES: [ModSource; 6] = [
    ModSource::Explicit,
    ModSource::Implicit,
    ModSource::Crafted,
    ModSource::Fractured,
    ModSource::Rune,
    ModSource::Unknown,
];

fn any_f64() -> impl Strategy<Value = f64> {
    prop_oneof![
        any::<f64>(),
        -1000.0..1000.0f64,
        Just(f64::NAN),
        Just(f64::INFINITY),
        Just(f64::MAX),
        Just(-0.0),
    ]
}

fn roll() -> impl Strategy<Value = Roll> {
    (
        any_f64(),
        proptest::option::of(any_f64()),
        proptest::option::of(any_f64()),
    )
        .prop_map(|(value, min, max)| Roll { value, min, max })
}

fn stat() -> impl Strategy<Value = ItemStat<'static>> {
    (
        0..SOURCES.len(),
        ".{0,20}",
        proptest::collection::vec(roll(), 0..4),
        any::<bool>(),
    )
        .prop_map(|(source, text, rolls, matched)| ItemStat {
            source: SOURCES[source],
            text,
            outcome: if matched {
                Ok(StatMatch {
                    trade_id: "explicit.stat_3299347043",
                    trade_text: "+# to maximum Life",
                    rolls,
                })
            } else {
                Err(Unmatched::Unknown)
            },
        })
}

/// Indexes take a while to build, so every case shares one per game
static INDEXES: LazyLock<[StatIndex; 2]> = LazyLock::new(|| {
    [
        StatIndex::baseline(Game::Poe1).unwrap(),
        StatIndex::baseline(Game::Poe2).unwrap(),
    ]
});

const ITEM: &str = "Item Class: Rings\nRarity: Rare\nGale Loop\nRuby Ring\n--------\nItem Level: 80\n--------\n+42(40-49) to maximum Life\n";

proptest! {
    #[test]
    fn built_queries_always_render(
        stats in proptest::collection::vec(stat(), 0..8),
        below in any_f64(),
        above in proptest::option::of(any_f64()),
    ) {
        let item = parse(ITEM, Game::Poe1, Language::English).unwrap();
        let options = BuildOptions {
            tolerance: Tolerance { below, above },
            ..BuildOptions::default()
        };
        let query = TradeQuery::build(Game::Poe1, &item, &stats, &options).unwrap();
        prop_assert!(query.to_body().is_ok(), "{:?}", query.validate());
    }

    #[test]
    fn arbitrary_clipboard_text_never_panics(
        lines in proptest::collection::vec(
            prop_oneof![
                Just("--------".to_owned()),
                Just("Rarity: Unique".to_owned()),
                Just("Rarity: Magic".to_owned()),
                Just("Sockets: R-G-B-B-B-B".to_owned()),
                Just("Corrupted".to_owned()),
                Just("Item Level: 84".to_owned()),
                Just("+42(40-49) to maximum Life".to_owned()),
                ".{0,30}",
            ],
            1..12,
        ),
        poe2 in any::<bool>(),
    ) {
        let game = if poe2 { Game::Poe2 } else { Game::Poe1 };
        let text = format!("Item Class: Rings\n{}\n", lines.join("\n"));
        if let Ok(item) = parse(&text, game, Language::English) {
            let index = &INDEXES[usize::from(poe2)];
            let stats = index.match_item(&item);
            let query = TradeQuery::build(game, &item, &stats, &BuildOptions::default()).unwrap();
            prop_assert!(query.to_body().is_ok(), "{:?}", query.validate());
        }
    }
}
