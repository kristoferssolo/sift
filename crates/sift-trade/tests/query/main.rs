//! Query building from the `sift-item` fixture corpus, snapshotted as a
//! readable summary plus the exact request body
#![cfg(test)]

mod properties;

use std::{fmt::Write, fs, path::Path};

use sift_game::{Game, LeagueId};
use sift_item::{Item, Language, parse};
use sift_stats::StatIndex;
use sift_trade::{BuildOptions, ItemFilter, Range, TradeApi, TradeQuery};

fn fixture(game: Game, name: &str) -> Item {
    let dir = match game {
        Game::Poe1 => "poe1",
        Game::Poe2 => "poe2",
    };
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../sift-item/tests/fixtures")
        .join(dir)
        .join(format!("{name}.txt"));
    parse(&fs::read_to_string(path).unwrap(), game, Language::English).unwrap()
}

fn range(range: Range) -> String {
    let bound = |b: Option<f64>| b.map_or_else(|| "_".to_owned(), |b| b.to_string());
    format!("{}..{}", bound(range.min), bound(range.max))
}

fn filter(filter: ItemFilter) -> String {
    match filter {
        ItemFilter::Category(id) => format!("category {id}"),
        ItemFilter::Rarity(rarity) => format!("rarity {}", rarity.id()),
        ItemFilter::ItemLevel(r) => format!("item level {}", range(r)),
        ItemFilter::Quality(r) => format!("quality {}", range(r)),
        ItemFilter::GemLevel(r) => format!("gem level {}", range(r)),
        ItemFilter::MapTier(r) => format!("map tier {}", range(r)),
        ItemFilter::Links(r) => format!("links {}", range(r)),
        ItemFilter::Sockets(r) => format!("sockets {}", range(r)),
        other => format!("{other:?}"),
    }
}

fn mark(enabled: bool) -> &'static str {
    if enabled { "[x]" } else { "[ ]" }
}

/// Every part of the query with its enabled flag, then the body
fn describe(query: &TradeQuery) -> String {
    let mut out = String::new();
    for (label, part) in [("name", &query.name), ("type", &query.base_type)] {
        if let Some(part) = part {
            writeln!(out, "{} {label} {}", mark(part.enabled), part.value).unwrap();
        }
    }
    for toggle in &query.filters {
        writeln!(out, "{} {}", mark(toggle.enabled), filter(toggle.value)).unwrap();
    }
    for stat in &query.stats {
        writeln!(
            out,
            "{} {} {} {:?} <- {}",
            mark(stat.enabled),
            stat.trade_id,
            range(stat.range),
            stat.source,
            stat.text.replace('\n', " / ")
        )
        .unwrap();
    }
    for stat in &query.unmatched {
        writeln!(out, "unmatched: {}", stat.text.replace('\n', " / ")).unwrap();
    }
    let body: serde_json::Value = serde_json::from_str(&query.to_body().unwrap()).unwrap();
    out.push_str(&serde_json::to_string_pretty(&body).unwrap());
    out
}

fn build(game: Game, name: &str) -> TradeQuery {
    let index = StatIndex::baseline(game).unwrap();
    let item = fixture(game, name);
    let stats = index.match_item(&item);
    TradeQuery::build(game, &item, &stats, &BuildOptions::default()).unwrap()
}

macro_rules! snapshots {
    ($($test:ident: $game:ident $name:literal;)*) => {$(
        #[test]
        fn $test() {
            let query = build(Game::$game, $name);
            insta::assert_snapshot!(describe(&query));
        }
    )*};
}

snapshots! {
    poe1_rare_body_armour: Poe1 "rare-body-armour-advanced";
    poe1_influenced_fractured_boots: Poe1 "influenced-fractured-boots-advanced";
    poe1_unique_two_hand_sword: Poe1 "unique-two-hand-sword-basic";
    poe1_magic_flask: Poe1 "magic-life-flask-advanced";
    poe1_corrupted_rare_map: Poe1 "rare-map-corrupted";
    poe1_support_gem: Poe1 "support-gem";
    poe1_currency: Poe1 "currency-chaos-orb";
    poe1_unidentified_rare: Poe1 "unidentified-rare-helmet";
    poe1_normal_superior_base: Poe1 "normal-superior-base";
    poe2_rare_bow: Poe2 "ee2-rare-item";
    poe2_rune_socketed_corrupted_bow: Poe2 "ee2-bow-three-augments";
    poe2_unique_focus: Poe2 "ee2-unique-item";
    poe2_magic_item: Poe2 "ee2-magic-item";
    poe2_rare_waystone: Poe2 "ee2-rare-map";
    poe2_uncut_gem: Poe2 "ee2-uncut-skill-gem";
    poe2_fractured_item: Poe2 "ee2-fractured-item";
}

#[test]
fn an_item_of_the_other_game_is_refused() {
    let item = fixture(Game::Poe2, "ee2-rare-item");
    assert!(TradeQuery::build(Game::Poe1, &item, &[], &BuildOptions::default()).is_err());
}

#[test]
fn toggling_a_stat_changes_only_its_disabled_flag() {
    let mut query = build(Game::Poe2, "ee2-rare-item");
    let before = query.to_body().unwrap();
    query.stats[0].enabled = false;
    let after = query.to_body().unwrap();
    assert_eq!(
        before.replacen(r#""disabled":false"#, r#""disabled":true"#, 1),
        after
    );
}

#[test]
fn built_queries_become_search_requests() {
    let query = build(Game::Poe1, "rare-body-armour-advanced");
    let request = TradeApi::new(Game::Poe1)
        .search(&LeagueId("Covens".to_owned()), &query)
        .unwrap();
    assert_eq!(
        request.url,
        "https://www.pathofexile.com/api/trade/search/Covens"
    );
    assert_eq!(request.body, Some(query.to_body().unwrap()));
}
