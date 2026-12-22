//! Trade site hosts, endpoint URLs, the requests a price check sends and
//! links to the site itself
//!
//! `PoE1` trade lives at `www.pathofexile.com/api/trade`. `PoE2` trade lives
//! at `www.pathofexile.com/api/trade2`, which answered anonymous requests on
//! 2026-12-21 (R7) and is what Exiled Exchange 2 calls. GGG's own `PoE2` site
//! has started calling `pathofexile2.com/api/trade`, where anonymous
//! requests got 401 (R1), so that host is available but not the default
//! until it serves anonymous search.

use std::fmt::Write;

use sift_game::{Game, LeagueId};

use crate::{
    error::QueryError,
    limiter::Endpoint,
    query::TradeQuery,
    response::{ListingId, QueryId},
};

/// Limiter endpoint of `POST .../search/{league}`
pub const SEARCH: Endpoint = Endpoint::new("search");
/// Limiter endpoint of `GET .../fetch/{ids}?query={id}`
pub const FETCH: Endpoint = Endpoint::new("fetch");
/// Most listing ids one fetch request may name
pub const FETCH_LIMIT: usize = 10;

/// Host that serves the trade API
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub enum TradeHost {
    /// `www.pathofexile.com`, `/api/trade` for `PoE1` and `/api/trade2` for
    /// `PoE2`
    #[default]
    PathOfExile,
    /// `pathofexile2.com/api/trade`, `PoE2` only
    PathOfExile2,
}

impl TradeHost {
    const fn name(self) -> &'static str {
        match self {
            Self::PathOfExile => "www.pathofexile.com",
            Self::PathOfExile2 => "pathofexile2.com",
        }
    }
}

/// HTTP method of an [`ApiRequest`]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum ApiMethod {
    Get,
    /// The body is JSON
    Post,
}

/// One trade API request, ready for a transport
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ApiRequest {
    /// Endpoint to acquire a limiter permit for
    pub endpoint: Endpoint,
    pub method: ApiMethod,
    pub url: String,
    /// JSON body of a [`ApiMethod::Post`]
    pub body: Option<String>,
}

/// The trade API of one game on one host
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct TradeApi {
    game: Game,
    host: TradeHost,
}

impl TradeApi {
    /// The default host for `game`
    #[must_use]
    pub const fn new(game: Game) -> Self {
        Self {
            game,
            host: TradeHost::PathOfExile,
        }
    }

    /// The API of `game` on `host`
    ///
    /// # Errors
    ///
    /// Returns [`QueryError::HostGame`] when `host` does not serve `game`.
    pub const fn on(game: Game, host: TradeHost) -> Result<Self, QueryError> {
        match (game, host) {
            (Game::Poe1, TradeHost::PathOfExile2) => Err(QueryError::HostGame {
                host: host.name(),
                game,
            }),
            _ => Ok(Self { game, host }),
        }
    }

    #[must_use]
    pub const fn game(&self) -> Game {
        self.game
    }

    #[must_use]
    pub const fn host(&self) -> TradeHost {
        self.host
    }

    /// Base URL of every endpoint, without a trailing slash
    #[must_use]
    pub const fn base_url(&self) -> &'static str {
        match (self.host, self.game) {
            (TradeHost::PathOfExile, Game::Poe1) => "https://www.pathofexile.com/api/trade",
            (TradeHost::PathOfExile, Game::Poe2) => "https://www.pathofexile.com/api/trade2",
            (TradeHost::PathOfExile2, _) => "https://pathofexile2.com/api/trade",
        }
    }

    /// `POST {base}/search/{league}` with the query as its body
    ///
    /// # Errors
    ///
    /// Returns a [`QueryError`] when the query belongs to the other game or
    /// would be rejected by the API.
    pub fn search(&self, league: &LeagueId, query: &TradeQuery) -> Result<ApiRequest, QueryError> {
        if query.game != self.game {
            return Err(QueryError::WrongGame {
                query: query.game,
                site: self.game,
            });
        }
        let body = query.to_body()?;
        let mut url = format!("{}/search/", self.base_url());
        push_encoded(&mut url, &league.0);
        Ok(ApiRequest {
            endpoint: SEARCH,
            method: ApiMethod::Post,
            url,
            body: Some(body),
        })
    }

    /// `GET {base}/fetch/{ids}?query={id}` for up to [`FETCH_LIMIT`] ids
    ///
    /// # Errors
    ///
    /// Returns [`QueryError::FetchCount`] for no ids or too many.
    pub fn fetch(&self, query: &QueryId, ids: &[ListingId]) -> Result<ApiRequest, QueryError> {
        if ids.is_empty() || ids.len() > FETCH_LIMIT {
            return Err(QueryError::FetchCount {
                count: ids.len(),
                limit: FETCH_LIMIT,
            });
        }
        let ids = ids
            .iter()
            .map(ListingId::as_str)
            .collect::<Vec<_>>()
            .join(",");
        // Ids are validated alphanumeric when parsed, so they need no escaping
        Ok(ApiRequest {
            endpoint: FETCH,
            method: ApiMethod::Get,
            url: format!("{}/fetch/{ids}?query={}", self.base_url(), query.as_str()),
            body: None,
        })
    }
}

/// The trade site page that shows `query` in `league`
///
/// The site takes the JSON its own API takes in `?q=`, so a link needs no
/// search request of its own.
///
/// # Errors
///
/// Returns a [`QueryError`] when the site would reject the query.
pub fn search_page(league: &LeagueId, query: &TradeQuery) -> Result<String, QueryError> {
    let base = match query.game {
        Game::Poe1 => "https://www.pathofexile.com/trade/search/",
        Game::Poe2 => "https://www.pathofexile.com/trade2/search/poe2/",
    };
    let body = query.to_body()?;
    let mut url = base.to_owned();
    push_encoded(&mut url, &league.0);
    url.push_str("?q=");
    push_encoded(&mut url, &body);
    Ok(url)
}

/// Append `text` percent-encoded as one URL path segment or query value
///
/// League names hold spaces and could hold `/`, `?` or `#`; only RFC 3986
/// unreserved characters stay literal.
fn push_encoded(url: &mut String, text: &str) {
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            url.push(char::from(byte));
        } else {
            // Writing to a String cannot fail
            let _ = write!(url, "%{byte:02X}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::Toggle;

    fn league(name: &str) -> LeagueId {
        LeagueId(name.to_owned())
    }

    #[test]
    fn league_names_are_one_encoded_path_segment() {
        let mut url = String::new();
        push_encoded(&mut url, "Conquerors of Wraeclast");
        assert_eq!(url, "Conquerors%20of%20Wraeclast");
        url.clear();
        push_encoded(&mut url, "a/b?c#d%é");
        assert_eq!(url, "a%2Fb%3Fc%23d%25%C3%A9");
    }

    /// The path and the decoded query of a link
    fn parts(url: &str) -> (String, String) {
        let (path, query) = url.split_once("?q=").unwrap();
        let mut bytes = Vec::new();
        let mut rest = query.bytes();
        while let Some(byte) = rest.next() {
            if byte == b'%' {
                let hex: String = rest.by_ref().take(2).map(char::from).collect();
                bytes.push(u8::from_str_radix(&hex, 16).unwrap());
            } else {
                bytes.push(byte);
            }
        }
        (path.to_owned(), String::from_utf8(bytes).unwrap())
    }

    #[test]
    fn a_link_carries_the_query_to_its_games_site() {
        for (game, path) in [
            (
                Game::Poe1,
                "https://www.pathofexile.com/trade/search/HC%20Standard",
            ),
            (
                Game::Poe2,
                "https://www.pathofexile.com/trade2/search/poe2/HC%20Standard",
            ),
        ] {
            let mut query = TradeQuery::new(game);
            query.base_type = Some(Toggle::on("Maelström Staff & more".to_owned()));
            let url = search_page(&LeagueId("HC Standard".to_owned()), &query).unwrap();
            assert!(url.is_ascii());
            assert_eq!(parts(&url), (path.to_owned(), query.to_body().unwrap()));
        }
    }

    #[test]
    fn each_game_and_host_has_its_base() {
        assert_eq!(
            TradeApi::new(Game::Poe1).base_url(),
            "https://www.pathofexile.com/api/trade"
        );
        assert_eq!(
            TradeApi::new(Game::Poe2).base_url(),
            "https://www.pathofexile.com/api/trade2"
        );
        assert_eq!(
            TradeApi::on(Game::Poe2, TradeHost::PathOfExile2).map(|api| api.base_url()),
            Ok("https://pathofexile2.com/api/trade")
        );
        assert!(matches!(
            TradeApi::on(Game::Poe1, TradeHost::PathOfExile2),
            Err(QueryError::HostGame { .. })
        ));
    }

    #[test]
    fn search_targets_the_league_and_refuses_the_other_game() {
        let api = TradeApi::new(Game::Poe2);
        let query = TradeQuery::new(Game::Poe2);
        let request = api.search(&league("HC Conquerors of Wraeclast"), &query);
        assert_eq!(
            request.map(|r| (r.endpoint, r.method, r.url)),
            Ok((
                SEARCH,
                ApiMethod::Post,
                "https://www.pathofexile.com/api/trade2/search/HC%20Conquerors%20of%20Wraeclast"
                    .to_owned()
            ))
        );
        let other = TradeApi::new(Game::Poe1).search(&league("Standard"), &query);
        assert!(matches!(other, Err(QueryError::WrongGame { .. })));
    }

    #[test]
    fn fetch_names_at_most_ten_ids() {
        let api = TradeApi::new(Game::Poe1);
        let query = QueryId::new("Ab12").unwrap();
        let ids: Vec<ListingId> = (0..11)
            .map(|i| ListingId::new(&format!("{i:x}")).unwrap())
            .collect();
        let request = api.fetch(&query, &ids[..2]).unwrap();
        assert_eq!(
            request.url,
            "https://www.pathofexile.com/api/trade/fetch/0,1?query=Ab12"
        );
        assert_eq!(request.endpoint, FETCH);
        for count in [0, 11] {
            assert!(matches!(
                api.fetch(&query, &ids[..count]),
                Err(QueryError::FetchCount { .. })
            ));
        }
    }
}
