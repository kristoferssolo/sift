//! One price check as the tab shows it: the item, the query its controls
//! edit, and the listings with the open one

use iced::Size;
use sift_core::{
    Command, GameAction,
    price_check::{
        CheckId, Estimate, Failure, More, PriceCheck, Prices, Reopened, Request, SearchId,
    },
};
use sift_filter::Visibility;
use sift_game::{Game, LeagueId};
use sift_trade::{Listing, ListingId, TradeQuery, search_page};
use sift_widgets::{
    Element,
    theme::{SiftTheme, TextClass},
};

use crate::tabs::{
    Action, Tab,
    price::{
        Message,
        bounds::Unusable,
        chips, clock, listing,
        mods::{ModChange, ModEntry, ModList},
        scroll::Scroll,
        text, view,
    },
};

/// One price check's card
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Card {
    pub(super) id: CheckId,
    pub(super) game: Game,
    pub(super) league: LeagueId,
    pub(super) name: String,
    pub(super) base: Option<String>,
    /// The name's colour
    pub(super) rarity: TextClass,
    pub(super) verdict: Option<Visibility>,
    pub(super) estimate: Option<Estimate>,
    /// What the past check showed that this item was opened from
    pub(super) reopened: Option<Reopened>,
    /// The search as the controls show it; Search sends it
    pub(super) query: TradeQuery,
    mods: ModList,
    /// The search `prices` belong to
    pub(super) search: SearchId,
    /// What that search asked for
    searched: TradeQuery,
    pub(super) prices: Prices,
    /// The listing that shows its full item
    pub(super) open: Option<ListingId>,
    scroll: Scroll,
}

impl Card {
    pub(super) fn new(check: &PriceCheck) -> Self {
        let item = &check.card.item;
        let query = check.card.query.clone();
        let mods = ModList::new(&query);
        Self {
            id: check.id,
            game: item.game(),
            league: check.league.clone(),
            name: item.name().to_owned(),
            base: item.base().map(str::to_owned),
            rarity: text::rarity_class(item.rarity()),
            verdict: check.card.verdict,
            estimate: check.estimate.clone(),
            reopened: check.reopened.clone(),
            query,
            mods,
            search: check.search,
            searched: check.searched.clone(),
            prices: check.prices.clone(),
            open: None,
            scroll: Scroll::default(),
        }
    }

    /// Take new prices and a new verdict, keep edits; returns whether anything changed
    pub(super) fn refresh(&mut self, check: &PriceCheck) -> bool {
        if self.search == check.search
            && self.prices == check.prices
            && self.estimate == check.estimate
            && self.verdict == check.card.verdict
        {
            return false;
        }
        if self.search != check.search {
            self.search = check.search;
            self.searched.clone_from(&check.searched);
            self.open = None;
            self.scroll = Scroll::default();
        }
        self.prices = check.prices.clone();
        self.estimate.clone_from(&check.estimate);
        self.verdict = check.card.verdict;
        true
    }

    /// Every mod of the item in its order, searchable or not
    pub(super) fn mod_entries(&self) -> impl Iterator<Item = ModEntry<'_>> {
        self.mods.entries(&self.query)
    }

    /// The message that changes the mod at `index` of the query's stats
    pub(super) const fn change(&self, index: usize, change: ModChange) -> Message {
        Message::Mod {
            check: self.id,
            index,
            change,
        }
    }

    /// Why the search the controls show cannot run
    pub(super) fn unusable(&self) -> Option<Unusable> {
        self.mods.unusable(&self.query)
    }

    /// Whether the prices belong to another search than the controls show
    pub(super) fn is_stale(&self) -> bool {
        self.unusable().is_some() || !self.query.same_search(&self.searched)
    }

    /// What the past check showed, until a current estimate replaces it
    pub(super) fn earlier(&self) -> Option<&Reopened> {
        self.reopened.as_ref().filter(|_| self.estimate.is_none())
    }

    /// The priced listings, cheapest first
    pub(super) fn listings(&self) -> impl Iterator<Item = &Listing> {
        let results = match &self.prices {
            Prices::Listed(results) => results.listings.as_slice(),
            Prices::Unsearched | Prices::Loading | Prices::Failed(_) => &[],
        };
        results.iter().filter(|listing| listing.price.is_some())
    }

    /// Whether listings are left to fetch; out-of-date ones are not worth a
    /// request
    pub(super) fn more(&self) -> More {
        match &self.prices {
            _ if self.is_stale() => More::None,
            Prices::Listed(results) => results.more,
            Prices::Unsearched | Prices::Loading | Prices::Failed(_) => More::None,
        }
    }

    pub(super) fn update(&mut self, message: Message) -> Option<Action> {
        match message {
            Message::ToggleChip(check, chip) => {
                if check == self.id {
                    chips::toggle(&mut self.query, chip);
                }
                None
            }
            Message::Mod {
                check,
                index,
                change,
            } => {
                if check == self.id {
                    self.mods.change(&mut self.query, index, change);
                }
                None
            }
            Message::Search | Message::OpenTrade if self.unusable().is_some() => None,
            Message::Search => {
                self.mods.commit(&self.query);
                Some(Action::Command(Command::Prices(Request::Search {
                    check: self.id,
                    query: self.query.clone(),
                })))
            }
            Message::OpenTrade => search_page(&self.league, &self.query)
                .ok()
                .map(Action::OpenLink),
            Message::History => Some(Action::Show(Tab::History)),
            Message::EditRule => Some(Action::Show(Tab::Filter)),
            Message::ToggleListing(id) => {
                let opened = self.open.as_ref() != Some(&id);
                self.open = opened.then_some(id);
                opened.then_some(Action::Reveal)
            }
            Message::Whisper(id) => {
                let listing = self.listings().find(|listing| listing.id == id)?;
                let whisper = listing::whisper(listing)?.clone();
                Some(Action::Command(Command::Game(GameAction::Whisper(whisper))))
            }
            Message::More => Some(self.fetch_more()),
            Message::Scrolled { offset, near_end } => {
                let near_end = near_end && self.more() == More::Available;
                let listed = self.listings().count();
                let asks = self.scroll.to(offset, near_end, listed);
                asks.then(|| self.fetch_more())
            }
        }
    }

    const fn fetch_more(&self) -> Action {
        Action::Command(Command::Prices(Request::More(self.search)))
    }

    /// When a shown age or countdown next reads differently
    pub(super) fn next_tick(&self, now: u64) -> Option<u64> {
        let listed = self.listings().map(|listing| listing.listed.unix_seconds());
        let earlier = self.earlier().map(|earlier| earlier.at);
        let ages = clock::ages_change(listed.chain(earlier), now);
        let failure = match (&self.prices, self.more()) {
            (Prices::Failed(failure), _) => Some(*failure),
            (_, More::Failed(failure)) => Some(failure),
            _ => None,
        };
        let countdown = failure
            .and_then(Failure::retry_at)
            .and_then(|until| clock::wait_changes(until, now));
        ages.into_iter().chain(countdown).min()
    }

    pub(super) fn view(&self, theme: &SiftTheme, now: u64, size: Size) -> Element<'_, Message> {
        view::card(self, theme, now, size)
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use sift_core::price_check::{GameData, Results};
    use sift_trade::FetchResult;

    use super::*;
    use crate::tabs::price::{ChipFilter, Side, line::ModLine};

    const POE1_RING: &str =
        include_str!("../../../../sift-item/tests/fixtures/poe1/rare-ring-basic.txt");
    const POE2_RING: &str =
        include_str!("../../../../sift-item/tests/fixtures/poe2/ee2-rare-with-implicit.txt");
    const POE1_BOOTS: &str = include_str!(
        "../../../../sift-item/tests/fixtures/poe1/influenced-fractured-boots-advanced.txt"
    );
    const POE1_FLASK: &str =
        include_str!("../../../../sift-item/tests/fixtures/poe1/magic-life-flask-advanced.txt");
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
        let card = data.prepare(text).unwrap();
        PriceCheck {
            id: CheckId(7),
            league: LeagueId("Standard".to_owned()),
            searched: card.query.clone(),
            card,
            estimate: None,
            reopened: None,
            search: SearchId(1),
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
            more: More::Available,
        })
    }

    /// The card as text, row by row, for snapshot-style comparison
    fn outline(card: &Card) -> String {
        let mut out = String::new();
        let check = |on| if on { "[x]" } else { "[ ]" };
        let verdict = card.verdict.map_or("", |v| v.name());
        let base = card.base.as_deref().unwrap_or_default();
        let _ = writeln!(out, "{} / {base} | {verdict}", card.name);
        let words = |lines: &[ModLine]| {
            let lines = lines.iter().map(|line| {
                let value = line.value.as_deref().unwrap_or_default();
                format!("{value} {}", line.text).trim_start().to_owned()
            });
            lines.collect::<Vec<_>>().join(" / ")
        };
        for chip in chips::chips(&card.query) {
            let _ = writeln!(out, "({}) {}", if chip.on { "x" } else { " " }, chip.label);
        }
        for entry in card.mod_entries() {
            let _ = match entry {
                ModEntry::Filter { included, row, .. } => writeln!(
                    out,
                    "{} {} | {} | {}",
                    check(included),
                    words(&row.lines),
                    row.bounds.min,
                    row.bounds.max
                ),
                ModEntry::Unsearchable(lines) => {
                    writeln!(out, "{} | Not searchable", words(lines))
                }
            };
        }
        let _ = writeln!(
            out,
            "{} | {}",
            text::status(card).map_or_default(|(text, _)| text),
            card.league.0
        );
        if let Some((text, _)) = text::notice(card, NOW) {
            let _ = writeln!(out, "{text}");
        }
        for listing in card.listings() {
            let price = listing.price.as_ref().map(text::price).unwrap();
            let age = clock::age(listing.listed.unix_seconds(), NOW);
            let _ = writeln!(out, "{price} | {} | {age}", listing.seller.account);
        }
        if let Some((text, _)) = text::more(card.more(), NOW) {
            let _ = writeln!(out, "{text}");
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
Rune Loop / Prismatic Ring | Show
( ) Item level 79
(x) Prismatic Ring
[x] +8% to all Elemental Resistances | 7 | 
[x] +143 to Evasion Rating | 128 | 
[x] +12 to Strength | 10 | 
[x] 8% increased Mana Regeneration Rate | 7 | 
[x] 5% increased Light Radius | 4 | 
[x] +15% to Cold Resistance | 13 | 
18 listings | Standard
2 Exalted | s#1 | 6 min ago
2 Exalted | s#1 | 24 min ago
3 Exalted | s#1 | 1 hr ago
4 Exalted | s#1 | 3 hr ago
Load more
"
        );
    }

    #[test]
    fn the_poe1_card_renders_before_its_prices() {
        let card = Card::new(&check(Game::Poe1, Prices::Loading));
        assert_eq!(
            outline(&card),
            "\
Rapture Loop / Two-Stone Ring | Show
( ) Item level 84
(x) Two-Stone Ring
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
        let failed = Prices::Failed(Failure::RateLimited { until: NOW + 60 });
        let card = Card::new(&check_item(Game::Poe1, POE1_FLASK, failed));
        assert_eq!(
            outline(&card),
            "\
Bubbling Divine Life Flask of Staunching /  | Show
( ) Quality 20%
(x) Item level 84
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
Dusk Stride / Two-Toned Boots | Show
( ) 4 links
( ) Item level 86
(x) Two-Toned Boots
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
    fn new_prices_keep_what_the_user_changed() {
        let mut check = check(Game::Poe1, Prices::Loading);
        let mut card = Card::new(&check);
        let change = ModChange::Type(Side::Min, "40".to_owned());
        card.update(card.change(1, change));
        card.update(Message::ToggleChip(check.id, ChipFilter::Item(0)));
        let query = card.query.clone();
        assert_ne!(query, check.card.query);
        check.prices = listed("chaos", &[(5.0, 83, 4)]);
        assert!(card.refresh(&check));
        assert!(!card.refresh(&check), "nothing new");
        assert!(outline(&card).contains("+42 to maximum Life | 40 |"));
        assert_eq!(card.query, query);
        assert_eq!(card.prices, check.prices);
    }

    #[test]
    fn scrolling_down_to_the_end_asks_for_more_once() {
        let mut check = check(Game::Poe1, listed("chaos", &[(5.0, 83, 4)]));
        let mut card = Card::new(&check);
        let scroll =
            |card: &mut Card, offset, near_end| card.update(Message::Scrolled { offset, near_end });
        let more = Some(Action::Command(Command::Prices(Request::More(
            check.search,
        ))));
        assert_eq!(scroll(&mut card, 0.0, true), None, "shown, not scrolled");
        assert_eq!(scroll(&mut card, 40.0, false), None);
        assert_eq!(scroll(&mut card, 80.0, true), more);
        assert_eq!(scroll(&mut card, 90.0, true), None, "already asked");

        let Prices::Listed(results) = &mut check.prices else {
            panic!("the check has listings");
        };
        results.more = More::Failed(Failure::Busy);
        card.refresh(&check);
        assert_eq!(scroll(&mut card, 99.0, true), None, "failures wait");
        assert_eq!(card.update(Message::More), more, "for a click");
    }

    #[test]
    fn listings_of_another_search_say_so() {
        let prices = listed("exalted", &[(2.0, 78, 6)]);
        let mut card = Card::new(&check(Game::Poe2, prices));
        let step = |card: &mut Card, steps| {
            let change = ModChange::Step(Side::Min, steps);
            card.update(card.change(0, change))
        };
        let old = "18 listings · Out of date | Standard";
        for (steps, stale) in [(1, true), (-1, false), (1, true)] {
            assert_eq!(step(&mut card, steps), None);
            assert_eq!(outline(&card).contains(old), stale);
            assert_eq!(outline(&card).contains("Load more"), !stale);
        }
    }
}
