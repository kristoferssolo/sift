//! The price card: header, item and verdict, mods with their bounds, and
//! the listings
//!
//! The card renders from the item as soon as a check starts and takes its
//! prices when they arrive. Its controls show the query's state; acting on
//! them (toggling mods, editing bounds, re-querying, keyboard navigation)
//! arrives with U2, so their messages change nothing yet.

mod icons;
mod metrics;
mod model;
mod view;

use sift_core::price_check::{CheckId, PriceCheck, Prices};
use sift_filter::Visibility;
use sift_game::{Game, LeagueId};
use sift_trade::TradeQuery;
use sift_widgets::theme::TextClass;

use crate::card::model::{ModEntry, ModLine, ModRow};

/// What the user did on the card
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardMessage {
    /// Include or leave out the mod at this index of the query's stats
    ToggleMod(usize),
    /// The minimum bound of a mod as typed
    Min(usize, String),
    /// The maximum bound of a mod as typed
    Max(usize, String),
    SelectGame,
    Close,
}

/// What the card asks of its parent
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Close,
}

/// One price check's card
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    id: CheckId,
    game: Game,
    league: LeagueId,
    name: String,
    base: Option<String>,
    /// The name's colour
    rarity: TextClass,
    verdict: Option<Visibility>,
    /// The search the card shows; U2 edits and re-sends it
    query: TradeQuery,
    /// One row per stat filter of `query`, in the same order
    mods: Vec<ModRow>,
    /// The lines of each of `query`'s unmatched stats, in the same order
    unsearchable: Vec<Vec<ModLine>>,
    prices: Prices,
}

impl Card {
    #[must_use]
    pub fn new(check: &PriceCheck) -> Self {
        let item = &check.card.item;
        let query = check.card.query.clone();
        let mods = query.stats.iter().map(ModRow::new).collect();
        let unsearchable = query
            .unmatched
            .iter()
            .map(|stat| ModLine::all(&stat.text))
            .collect();
        Self {
            id: check.id,
            game: item.game(),
            league: check.league.clone(),
            name: item.name().to_owned(),
            base: item.base().map(str::to_owned),
            rarity: model::rarity_class(item.rarity()),
            verdict: check.card.verdict,
            query,
            mods,
            unsearchable,
            prices: check.prices.clone(),
        }
    }

    #[must_use]
    pub const fn id(&self) -> CheckId {
        self.id
    }

    #[must_use]
    pub const fn game(&self) -> Game {
        self.game
    }

    /// Take the newest prices of this card's check, keeping what the user
    /// typed; returns whether anything changed
    pub fn set_prices(&mut self, prices: &Prices) -> bool {
        if self.prices == *prices {
            return false;
        }
        self.prices = prices.clone();
        true
    }

    /// Every mod of the item in its order, searchable or not
    fn mod_entries(&self) -> impl Iterator<Item = ModEntry<'_>> {
        (0..=self.mods.len()).flat_map(move |index| {
            let ignored = self
                .query
                .unmatched
                .iter()
                .zip(&self.unsearchable)
                .filter(move |(stat, _)| stat.position == index)
                .map(|(_, lines)| ModEntry::Unsearchable(lines));
            let filter =
                self.query
                    .stats
                    .get(index)
                    .zip(self.mods.get(index))
                    .map(|(stat, row)| ModEntry::Filter {
                        index,
                        included: stat.enabled,
                        row,
                    });
            ignored.chain(filter)
        })
    }

    /// Apply a message; the controls U2 brings to life change nothing yet
    pub const fn update(&mut self, message: &CardMessage) -> Option<Action> {
        match message {
            CardMessage::Close => Some(Action::Close),
            CardMessage::ToggleMod(_)
            | CardMessage::Min(..)
            | CardMessage::Max(..)
            | CardMessage::SelectGame => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{fmt::Write as _, fs, time::Duration};

    use sift_core::price_check::{Failure, GameData, Results};
    use sift_item::{Modifier, Section};
    use sift_trade::FetchResult;

    use super::*;
    use crate::card::model::{self, LISTING_ROWS};

    const POE1_RING: &str =
        include_str!("../../../sift-item/tests/fixtures/poe1/rare-ring-basic.txt");
    const POE2_RING: &str =
        include_str!("../../../sift-item/tests/fixtures/poe2/ee2-rare-with-implicit.txt");
    const POE1_BOOTS: &str = include_str!(
        "../../../sift-item/tests/fixtures/poe1/influenced-fractured-boots-advanced.txt"
    );
    const POE1_FLASK: &str =
        include_str!("../../../sift-item/tests/fixtures/poe1/magic-life-flask-advanced.txt");
    /// 2026-12-21 16:20 UTC
    const NOW: u64 = 1_797_870_000;

    fn check(game: Game, prices: Prices) -> PriceCheck {
        match game {
            Game::Poe1 => check_item(game, POE1_RING, prices),
            Game::Poe2 => check_item(game, POE2_RING, prices),
        }
    }

    fn check_item(game: Game, text: &str, prices: Prices) -> PriceCheck {
        let filter = sift_filter::Document::parse("Show\n  Class \"Rings\"\n", game);
        let data = GameData::baseline(game).unwrap().with_filter(filter);
        PriceCheck {
            id: CheckId(7),
            league: LeagueId("Standard".to_owned()),
            card: data.prepare(text).unwrap(),
            prices,
        }
    }

    /// Fetched listings at `amounts` in `currency`, listed `minutes` ago
    fn listed(currency: &str, rows: &[(f64, u32, u64)]) -> Prices {
        let entries: Vec<String> = rows
            .iter()
            .enumerate()
            .map(|(index, (amount, level, minutes))| {
                let seconds = NOW.saturating_sub(minutes.saturating_mul(60));
                let time = format!(
                    "2026-12-21T{:02}:{:02}:{:02}Z",
                    seconds % 86_400 / 3600,
                    seconds % 3600 / 60,
                    seconds % 60
                );
                format!(
                    r#"{{"id":"l{index}","listing":{{"indexed":"{time}","price":{{"type":"~b/o","amount":{amount},"currency":"{currency}"}},"account":{{"name":"s#1","online":null}}}},"item":{{"typeLine":"Ring","ilvl":{level},"identified":true}}}}"#
                )
            })
            .collect();
        let body = format!(r#"{{"result":[{}]}}"#, entries.join(","));
        let fetched = FetchResult::parse(200, body.as_bytes()).unwrap();
        assert!(fetched.invalid.is_empty(), "{:?}", fetched.invalid);
        Prices::Listed(Results {
            total: 18,
            inexact: false,
            listings: fetched.listings,
            checked_at: NOW,
        })
    }

    /// The card as text, row by row, for snapshot-style comparison
    fn outline(card: &Card) -> String {
        let mut out = String::new();
        let check = |on| if on { "[x]" } else { "[ ]" };
        let _ = writeln!(out, "{} | ×", model::game_label(card.game));
        let verdict = card.verdict.map_or("", |v| v.name());
        let base = card.base.as_deref().unwrap_or_default();
        let _ = writeln!(out, "{} / {base} | {verdict}", card.name);
        let text = |lines: &[ModLine]| {
            let lines: Vec<String> = lines
                .iter()
                .map(|line| {
                    line.value.as_ref().map_or_else(
                        || line.text.clone(),
                        |value| format!("{value} {}", line.text),
                    )
                })
                .collect();
            lines.join(" / ")
        };
        for entry in card.mod_entries() {
            let _ = match entry {
                ModEntry::Filter { included, row, .. } => writeln!(
                    out,
                    "{} {} | {} | {}",
                    check(included),
                    text(&row.lines),
                    row.min,
                    row.max
                ),
                ModEntry::Unsearchable(lines) => {
                    writeln!(out, "{} | Not searchable", text(lines))
                }
            };
        }
        let _ = writeln!(
            out,
            "{} | {}",
            model::count(&card.prices).unwrap_or_default(),
            card.league.0
        );
        if let Some((text, _)) = model::notice(&card.prices) {
            let _ = writeln!(out, "{text}");
        } else if let Prices::Listed(results) = &card.prices {
            for row in model::listing_rows(results) {
                let _ = writeln!(out, "{} | {} | {}", row.price, row.level, row.age);
            }
        }
        out
    }

    #[test]
    fn the_poe2_card_shows_its_listings() {
        let prices = listed(
            "exalted",
            &[(2.0, 78, 6), (2.0, 81, 24), (3.0, 79, 60), (4.0, 80, 180)],
        );
        let card = Card::new(&check(Game::Poe2, prices));
        assert_eq!(
            outline(&card),
            "\
PoE 2 | ×
Rune Loop / Prismatic Ring | Show
[x] +8% to all Elemental Resistances | 7 | 
[x] +143 to Evasion Rating | 128 | 
[x] +12 to Strength | 10 | 
[x] 8% increased Mana Regeneration Rate | 7 | 
[x] 5% increased Light Radius | 4 | 
[x] +15% to Cold Resistance | 13 | 
18 listings | Standard
2 Exalted | iLvl 78 | 6 min ago
2 Exalted | iLvl 81 | 24 min ago
3 Exalted | iLvl 79 | 1 hr ago
4 Exalted | iLvl 80 | 3 hr ago
"
        );
    }

    #[test]
    fn the_poe1_card_renders_before_its_prices() {
        let card = Card::new(&check(Game::Poe1, Prices::Loading));
        assert_eq!(
            outline(&card),
            "\
PoE 1 | ×
Rapture Loop / Two-Stone Ring | Show
[x] +14% to Fire and Cold Resistances | 12 | 
[x] +42 to maximum Life | 37 | 
[x] +38% to Lightning Resistance | 34 | 
[x] Adds 4 to 9 Physical Damage to Attacks | 5 | 
[ ] +12% to Fire Resistance | 10 | 
Searching… | Standard
"
        );
    }

    #[test]
    fn a_stat_of_several_lines_shows_them_all_and_a_failure_replaces_the_listings() {
        let failed = Prices::Failed(Failure::RateLimited {
            retry_in: Duration::from_secs(60),
        });
        let card = Card::new(&check_item(Game::Poe1, POE1_FLASK, failed));
        assert_eq!(
            outline(&card),
            "\
PoE 1 | ×
Bubbling Divine Life Flask of Staunching /  | Show
[x] 50% reduced Amount Recovered | -55 | 
[x] 135% increased Recovery rate | 121 | 
[x] 50% of Recovery applied Instantly | 45 | 
[x] Grants Immunity to Bleeding for 13 seconds if used while Bleeding / \
Grants Immunity to Corrupted Blood for 13 seconds if used while affected by Corrupted Blood | 11 | 
 | Standard
Rate limited, retry in 60 s
"
        );
    }

    #[test]
    fn a_mod_the_search_ignores_keeps_its_place_on_the_item() {
        let card = Card::new(&check_item(Game::Poe1, POE1_BOOTS, Prices::Loading));
        assert_eq!(
            outline(&card),
            "\
PoE 1 | ×
Dusk Stride / Two-Toned Boots | Show
[x] +14% to Fire and Lightning Resistances | 12 | 
[x] 12% chance to avoid being Stunned | 10 | 
[x] 35% increased Movement Speed | 31 | 
Nearby Enemies have -9% to Fire Resistance | Not searchable
[x] +38% to Lightning Resistance | 34 | 
[x] Has Crusader Influence |  | 
Searching… | Standard
"
        );
    }

    #[test]
    fn every_mod_of_every_fixture_item_is_on_its_card() {
        let mut mods = 0_usize;
        for (game, dir) in [(Game::Poe1, "poe1"), (Game::Poe2, "poe2")] {
            let data = GameData::baseline(game).unwrap();
            let root = env!("CARGO_MANIFEST_DIR");
            let dir = format!("{root}/../sift-item/tests/fixtures/{dir}");
            for file in fs::read_dir(dir).unwrap() {
                let path = file.unwrap().path();
                let card = data.prepare(&fs::read_to_string(&path).unwrap()).unwrap();
                let card = PriceCheck {
                    id: CheckId(0),
                    league: LeagueId("Standard".to_owned()),
                    card,
                    prices: Prices::Loading,
                };
                let shown = Card::new(&card);
                let shown: Vec<&str> = shown
                    .mod_entries()
                    .flat_map(|entry| match entry {
                        ModEntry::Filter { row, .. } => row.lines.as_slice(),
                        ModEntry::Unsearchable(lines) => lines,
                    })
                    .map(|line| line.text.as_str())
                    .collect();
                for section in card.card.item.sections() {
                    let Section::Modifiers(modifiers) = section else {
                        continue;
                    };
                    let lines = modifiers.iter().flat_map(Modifier::lines);
                    for line in lines.filter(|line| !line.is_reminder()) {
                        // Lines of one stat show once, with the sum of their rolls
                        let [line] = ModLine::all(line.text()).try_into().unwrap();
                        assert!(
                            shown.contains(&line.text.as_str()),
                            "{}: {}",
                            path.display(),
                            line.text
                        );
                        mods += 1;
                    }
                }
            }
        }
        assert!(mods > 100, "only {mods} mods checked");
    }

    #[test]
    fn only_four_priced_listings_show() {
        let rows: Vec<_> = (0..6).map(|n| (f64::from(n) + 1.0, 80, 5)).collect();
        let Prices::Listed(results) = listed("chaos", &rows) else {
            panic!("listed returns listings");
        };
        assert_eq!(model::listing_rows(&results).len(), LISTING_ROWS);
    }

    #[test]
    fn new_prices_keep_what_the_user_typed() {
        let mut card = Card::new(&check(Game::Poe1, Prices::Loading));
        card.mods[1].min = "40".to_owned();
        let prices = listed("chaos", &[(5.0, 83, 4)]);
        assert!(card.set_prices(&prices));
        assert!(!card.set_prices(&prices), "the same prices change nothing");
        assert_eq!(card.mods[1].min, "40");
        assert_eq!(card.prices, prices);
    }

    #[test]
    fn controls_wait_for_u2_and_close_asks_the_parent() {
        let mut card = Card::new(&check(Game::Poe2, Prices::Loading));
        let before = card.clone();
        for message in [
            CardMessage::ToggleMod(0),
            CardMessage::Min(1, "1".to_owned()),
            CardMessage::Max(1, "2".to_owned()),
            CardMessage::SelectGame,
        ] {
            assert_eq!(card.update(&message), None, "{message:?}");
        }
        assert_eq!(card, before);
        assert_eq!(card.update(&CardMessage::Close), Some(Action::Close));
    }
}
