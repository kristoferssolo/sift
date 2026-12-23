//! poe.ninja economy overviews
//!
//! `PoE1` prices come from one dense overview per league that covers every
//! category, in chaos. `PoE2` prices come from one exchange overview per
//! league and category, in the overview's primary currency (divines).
//! Responses are public and cached for 10 minutes upstream
//! (`cache-control: max-age=600, stale-while-revalidate=300,
//! stale-if-error=86400`); Sift refreshes each feed at most that often and
//! credits poe.ninja wherever it shows these prices.
mod poe1;
mod poe2;

use std::time::Duration;

use sift_game::{Game, LeagueId};

use crate::{
    book::PriceBook,
    encode_component,
    error::ParseError,
    feed::{CachePolicy, Feed, Host, Source},
    is_valid,
};

const BASE_URL: &str = "https://poe.ninja";

/// Ten minutes fresh as upstream's `max-age`, a day stale as its
/// `stale-if-error`
const POLICY: CachePolicy = CachePolicy {
    fresh: Duration::from_mins(10),
    stale: Duration::from_hours(24),
    retry: Duration::from_mins(1),
};

/// A `PoE2` exchange overview category, as poe.ninja's `type` parameter names
/// it
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum ExchangeCategory {
    Currency,
    Essences,
    Runes,
}

impl ExchangeCategory {
    /// Every category Sift fetches; each was confirmed to answer 200 when
    /// the fixtures were recorded
    pub const ALL: [Self; 3] = [Self::Currency, Self::Essences, Self::Runes];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Currency => "Currency",
            Self::Essences => "Essences",
            Self::Runes => "Runes",
        }
    }
}

/// One poe.ninja overview request
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub enum NinjaFeed {
    /// The dense `PoE1` overview of every category
    Poe1 { league: LeagueId },
    /// One `PoE2` exchange overview category
    Poe2 {
        league: LeagueId,
        category: ExchangeCategory,
    },
}

impl NinjaFeed {
    /// How long prices of either game count as fresh
    pub const FRESH: Duration = POLICY.fresh;

    /// Every request that together makes up the price book of `league`
    #[must_use]
    pub fn for_league(game: Game, league: &LeagueId) -> Vec<Self> {
        match game {
            Game::Poe1 => vec![Self::Poe1 {
                league: league.clone(),
            }],
            Game::Poe2 => ExchangeCategory::ALL
                .into_iter()
                .map(|category| Self::Poe2 {
                    league: league.clone(),
                    category,
                })
                .collect(),
        }
    }

    #[must_use]
    pub const fn game(&self) -> Game {
        match self {
            Self::Poe1 { .. } => Game::Poe1,
            Self::Poe2 { .. } => Game::Poe2,
        }
    }

    #[must_use]
    pub const fn league(&self) -> &LeagueId {
        match self {
            Self::Poe1 { league } | Self::Poe2 { league, .. } => league,
        }
    }
}

impl Feed for NinjaFeed {
    type Output = PriceBook;

    fn source(&self) -> Source {
        Source::PoeNinja
    }

    fn host(&self) -> Host {
        Host::PoeNinja
    }

    fn endpoint(&self) -> &'static str {
        match self {
            Self::Poe1 { .. } => "ninja-poe1-overviews",
            Self::Poe2 { .. } => "ninja-poe2-exchange",
        }
    }

    fn url(&self) -> String {
        match self {
            Self::Poe1 { league } => format!(
                "{BASE_URL}/poe1/api/economy/current/dense/overviews?league={}&language=en",
                encode_component(&league.0)
            ),
            Self::Poe2 { league, category } => format!(
                "{BASE_URL}/poe2/api/economy/exchange/current/overview?league={}&type={}",
                encode_component(&league.0),
                category.as_str()
            ),
        }
    }

    fn cache_key(&self) -> String {
        match self {
            Self::Poe1 { league } => format!("ninja:poe1:{}", league.0),
            Self::Poe2 { league, category } => {
                format!("ninja:poe2:{}:{}", league.0, category.as_str())
            }
        }
    }

    fn policy(&self) -> CachePolicy {
        POLICY
    }

    fn parse(&self, body: &[u8]) -> Result<PriceBook, ParseError> {
        match self {
            Self::Poe1 { league } => poe1::parse(league.clone(), body),
            Self::Poe2 { league, category } => poe2::parse(league.clone(), *category, body),
        }
    }
}

/// Days with data a week needs before its median says anything
const MIN_DAYS: usize = 5;

/// Median value of the days in `changes`, the percent changes since the
/// first day that lead up to today's `value`
///
/// `None` with too few days, or when today has no data to tie `value` to.
fn typical(value: f64, changes: &[Option<f64>]) -> Option<f64> {
    let level = |change: f64| 1.0 + change / 100.0;
    let today = level((*changes.last()?)?);
    let mut levels: Vec<f64> = changes.iter().flatten().copied().map(level).collect();
    if levels.len() < MIN_DAYS {
        return None;
    }
    levels.sort_by(f64::total_cmp);
    let middle = levels.len() / 2;
    let upper = *levels.get(middle)?;
    let median = if levels.len().is_multiple_of(2) {
        f64::midpoint(*levels.get(middle.checked_sub(1)?)?, upper)
    } else {
        upper
    };
    Some(value * median / today).filter(|typical| is_valid(*typical))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spike_leaves_the_typical_value_where_it_was() {
        let days = |changes: &[f64]| changes.iter().copied().map(Some).collect::<Vec<_>>();
        // 10 a day for six days, then 40
        let spike = days(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 300.0]);
        assert_eq!(typical(40.0, &spike), Some(10.0));
        let even = days(&[0.0, 0.0, 0.0, 100.0, 100.0, 100.0]);
        assert_eq!(typical(20.0, &even), Some(15.0));
    }

    #[test]
    fn sparse_weeks_have_no_typical_value() {
        assert_eq!(typical(5.0, &[]), None);
        assert_eq!(typical(5.0, &[Some(0.0); 4]), None);
        assert_eq!(typical(5.0, &[Some(0.0); 5]), Some(5.0));
        let mut today_missing = vec![Some(0.0); 6];
        today_missing.push(None);
        assert_eq!(typical(5.0, &today_missing), None);
        assert_eq!(typical(5.0, &[Some(-100.0); 7]), None);
    }

    #[test]
    fn urls_encode_the_league_and_keys_separate_games() {
        let league = LeagueId("Conquerors of Wraeclast".to_owned());
        let feeds = NinjaFeed::for_league(Game::Poe2, &league);
        assert_eq!(feeds.len(), 3);
        let first = feeds.first().unwrap();
        assert_eq!(
            first.url(),
            "https://poe.ninja/poe2/api/economy/exchange/current/overview?league=Conquerors%20of%20Wraeclast&type=Currency"
        );
        assert_eq!(
            first.cache_key(),
            "ninja:poe2:Conquerors of Wraeclast:Currency"
        );
        assert_eq!(first.game(), Game::Poe2);

        let poe1 = NinjaFeed::for_league(Game::Poe1, &LeagueId("Covens".to_owned()));
        let [only] = poe1.as_slice() else {
            panic!("PoE1 needs exactly one request, got {poe1:?}");
        };
        assert_eq!(
            only.url(),
            "https://poe.ninja/poe1/api/economy/current/dense/overviews?league=Covens&language=en"
        );
        assert_eq!(only.cache_key(), "ninja:poe1:Covens");
        assert_eq!(only.league().0, "Covens");
    }
}
