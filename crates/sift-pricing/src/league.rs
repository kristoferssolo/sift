//! Leagues per game, the user's league choice and league rollover
//!
//! The league list comes from the trade site's `data/leagues` resource,
//! which every price checker uses. GGG's documented `/league` endpoint needs
//! a confidential OAuth client with the `service:leagues` scope, which a
//! desktop app cannot have.
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sift_game::{Game, LeagueId};

use crate::{
    error::ParseError,
    feed::{CachePolicy, Feed, Host, Source},
    game_key,
};

/// Words in a league id that name a variant rather than the league itself
const MODIFIERS: [&str; 6] = ["Hardcore", "HC", "SSF", "Solo", "Self-Found", "Ruthless"];

/// One tradeable league
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct League {
    pub id: LeagueId,
    /// Display name
    pub text: String,
    pub kind: LeagueKind,
}

/// What a league id says about the league
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub struct LeagueKind {
    pub rules: Rules,
    pub lifespan: Lifespan,
}

/// The character rules a league id names
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub struct Rules {
    pub hardcore: bool,
    pub ruthless: bool,
    pub solo: bool,
}

/// Whether a league ends
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum Lifespan {
    /// A challenge or event league, which ends
    #[default]
    Challenge,
    /// Standard and its variants, which never end
    Permanent,
    /// A private league, whose id ends in `(PL<number>)`
    Private,
}

impl LeagueKind {
    /// Classify a league by its id
    #[must_use]
    pub fn of(id: &str) -> Self {
        let words: Vec<&str> = id.split_whitespace().collect();
        let has = |name: &str| words.contains(&name);
        let private = words
            .last()
            .and_then(|last| last.strip_prefix("(PL"))
            .and_then(|rest| rest.strip_suffix(')'))
            .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()));
        let rest: Vec<&str> = words
            .iter()
            .copied()
            .filter(|word| !MODIFIERS.contains(word))
            .collect();
        let lifespan = match (private, rest.as_slice()) {
            (true, _) => Lifespan::Private,
            (false, [] | ["Standard"]) => Lifespan::Permanent,
            (false, _) => Lifespan::Challenge,
        };
        Self {
            rules: Rules {
                hardcore: has("Hardcore") || has("HC"),
                ruthless: has("Ruthless"),
                solo: has("SSF") || (has("Solo") && has("Self-Found")),
            },
            lifespan,
        }
    }

    #[must_use]
    pub fn is_permanent(self) -> bool {
        self.lifespan == Lifespan::Permanent
    }

    #[must_use]
    pub fn is_challenge(self) -> bool {
        self.lifespan == Lifespan::Challenge
    }
}

/// The trade site's league list of one game
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct LeaguesFeed {
    pub game: Game,
}

impl LeaguesFeed {
    #[must_use]
    pub const fn new(game: Game) -> Self {
        Self { game }
    }
}

/// Revalidated hourly, because a new league appears on launch day and the
/// upstream `max-age` is two minutes; a week stale covers outages
const POLICY: CachePolicy = CachePolicy {
    fresh: Duration::from_hours(1),
    stale: Duration::from_hours(24 * 7),
    retry: Duration::from_mins(1),
};

impl Feed for LeaguesFeed {
    type Output = Vec<League>;

    fn source(&self) -> Source {
        Source::Leagues
    }

    fn host(&self) -> Host {
        Host::PathOfExile
    }

    fn endpoint(&self) -> &'static str {
        "trade-data-leagues"
    }

    fn url(&self) -> String {
        match self.game {
            Game::Poe1 => "https://www.pathofexile.com/api/trade/data/leagues",
            Game::Poe2 => "https://www.pathofexile.com/api/trade2/data/leagues",
        }
        .to_owned()
    }

    fn cache_key(&self) -> String {
        format!("leagues:{}", game_key(self.game))
    }

    fn policy(&self) -> CachePolicy {
        POLICY
    }

    fn parse(&self, body: &[u8]) -> Result<Vec<League>, ParseError> {
        parse_leagues(self.game, body)
    }
}

#[derive(Deserialize)]
struct LeagueList {
    result: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    #[serde(default)]
    realm: Option<String>,
    #[serde(default)]
    text: Option<String>,
}

/// Parse a `data/leagues` response, keeping the leagues of the game's PC
/// realm in the response's order
///
/// # Errors
///
/// Returns [`ParseError::Json`] when the body is not a league list.
pub fn parse_leagues(game: Game, body: &[u8]) -> Result<Vec<League>, ParseError> {
    let realm = match game {
        Game::Poe1 => "pc",
        Game::Poe2 => "poe2",
    };
    let list: LeagueList = serde_json::from_slice(body)?;
    Ok(list
        .result
        .into_iter()
        .filter(|entry| entry.realm.as_deref() == Some(realm) && !entry.id.trim().is_empty())
        .map(|entry| League {
            kind: LeagueKind::of(&entry.id),
            text: entry.text.unwrap_or_else(|| entry.id.clone()),
            id: LeagueId(entry.id),
        })
        .collect())
}

/// Which league the user prices in
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(from = "ChoiceRepr", into = "ChoiceRepr")]
pub enum LeagueChoice {
    /// The current challenge league, following each new league as it
    /// launches
    Current { hardcore: bool },
    /// One league by id; when it ends, its permanent counterpart, where GGG
    /// moves its characters
    Fixed(LeagueId),
}

impl Default for LeagueChoice {
    fn default() -> Self {
        Self::Current { hardcore: false }
    }
}

/// The settings form of [`LeagueChoice`]; `LeagueId` has no serde support
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ChoiceRepr {
    Current { hardcore: bool },
    Fixed(String),
}

impl From<ChoiceRepr> for LeagueChoice {
    fn from(repr: ChoiceRepr) -> Self {
        match repr {
            ChoiceRepr::Current { hardcore } => Self::Current { hardcore },
            ChoiceRepr::Fixed(id) => Self::Fixed(LeagueId(id)),
        }
    }
}

impl From<LeagueChoice> for ChoiceRepr {
    fn from(choice: LeagueChoice) -> Self {
        match choice {
            LeagueChoice::Current { hardcore } => Self::Current { hardcore },
            LeagueChoice::Fixed(id) => Self::Fixed(id.0),
        }
    }
}

/// The user's choice and the league it last resolved to, which detects
/// rollover across restarts
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct LeagueSelection {
    pub choice: LeagueChoice,
    #[serde(default)]
    pub last: Option<String>,
}

/// The league a selection resolved to
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Resolved {
    pub league: League,
    /// Set when the league differs from the one the selection last resolved
    /// to without the user choosing again: a league ended or a new one began
    pub rollover: Option<Rollover>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rollover {
    pub from: LeagueId,
    pub to: LeagueId,
}

impl LeagueSelection {
    #[must_use]
    pub const fn new(choice: LeagueChoice) -> Self {
        Self { choice, last: None }
    }

    /// Resolve the choice against the current league list and remember the
    /// result
    ///
    /// Returns `None` only for an empty list.
    pub fn resolve(&mut self, leagues: &[League]) -> Option<Resolved> {
        let league = resolve(&self.choice, leagues)?.clone();
        let rollover = self
            .last
            .replace(league.id.0.clone())
            .filter(|last| *last != league.id.0)
            .map(|last| Rollover {
                from: LeagueId(last),
                to: league.id.clone(),
            });
        Some(Resolved { league, rollover })
    }
}

/// The league `choice` means in `leagues`
#[must_use]
pub fn resolve<'a>(choice: &LeagueChoice, leagues: &'a [League]) -> Option<&'a League> {
    match choice {
        LeagueChoice::Current { hardcore } => current(leagues, *hardcore),
        LeagueChoice::Fixed(id) => leagues
            .iter()
            .find(|league| league.id == *id)
            .or_else(|| counterpart(leagues, LeagueKind::of(&id.0).rules)),
    }
}

/// The first trade challenge league with the given hardcore rule, else its
/// permanent counterpart
fn current(leagues: &[League], hardcore: bool) -> Option<&League> {
    let wanted = Rules {
        hardcore,
        ..Rules::default()
    };
    leagues
        .iter()
        .find(|league| league.kind.is_challenge() && league.kind.rules == wanted)
        .or_else(|| counterpart(leagues, wanted))
}

/// The permanent league with the same rules, relaxing rules from the least to
/// the most important, else the first league
fn counterpart(leagues: &[League], rules: Rules) -> Option<&League> {
    let permanent = |accept: &dyn Fn(Rules) -> bool| {
        leagues
            .iter()
            .find(|league| league.kind.is_permanent() && accept(league.kind.rules))
    };
    permanent(&|other| other == rules)
        .or_else(|| {
            permanent(&|other| other.hardcore == rules.hardcore && other.ruthless == rules.ruthless)
        })
        .or_else(|| permanent(&|other| other.hardcore == rules.hardcore))
        .or_else(|| permanent(&|other| !other.hardcore))
        .or_else(|| leagues.first())
}
