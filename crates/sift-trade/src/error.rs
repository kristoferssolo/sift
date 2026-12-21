//! Errors of the header parsers, penalty restore, query building and
//! response parsing
use sift_game::Game;
use thiserror::Error;

use crate::response::ApiErrorCode;

/// A malformed `X-Rate-Limit-*` header
#[derive(Clone, Debug, Eq, PartialEq, Error)]
pub enum HeaderError {
    #[error("rate-limit policy name is empty")]
    EmptyPolicy,
    #[error("missing header {0}")]
    Missing(String),
    #[error("header {0} lists nothing")]
    Empty(String),
    #[error("malformed rate-limit triple {0:?}, expected three integers separated by ':'")]
    MalformedTriple(String),
}

/// A penalty snapshot that cannot be restored
#[derive(Clone, Copy, Debug, Eq, PartialEq, Error)]
pub enum RestoreError {
    #[error("unsupported penalty snapshot version {found}, this build reads version {supported}")]
    UnsupportedVersion { found: u32, supported: u32 },
}

/// A query that cannot become a trade request
///
/// Each of these would make the trade API answer 400, which GGG counts as an
/// invalid request, so they are caught before anything is sent.
#[derive(Clone, Debug, PartialEq, Error)]
pub enum QueryError {
    #[error("the query was built for {query}, but the trade site serves {site}")]
    WrongGame { query: Game, site: Game },
    #[error("{what} has a value that is not a finite number")]
    NonFinite { what: String },
    #[error("{what} has min {min} above max {max}")]
    InvertedRange { what: String, min: f64, max: f64 },
    #[error("the {filter} filter does not exist on the {game} trade site")]
    Unsupported { filter: &'static str, game: Game },
    #[error("a fetch needs between 1 and {limit} listing ids, got {count}")]
    FetchCount { count: usize, limit: usize },
    #[error("the {host} host does not serve {game} trade")]
    HostGame { host: &'static str, game: Game },
}

/// Why a query could not be built from an item
#[derive(Clone, Copy, Debug, Eq, PartialEq, Error)]
pub enum BuildError {
    #[error("the item was parsed as {item}, but the query is for {query}")]
    WrongGame { query: Game, item: Game },
}

/// A trade API response that does not carry what the request asked for
#[derive(Debug, Error)]
pub enum ResponseError {
    /// The body is GGG's error object; branch on `code`, never on `message`
    #[error("trade API error {code:?} (HTTP {status}): {message}")]
    Api {
        status: u16,
        code: ApiErrorCode,
        message: String,
    },
    #[error("unexpected HTTP status {0}")]
    Status(u16),
    #[error("malformed response body")]
    Json(#[from] serde_json::Error),
    #[error("{kind} id {id:?} is not alphanumeric")]
    InvalidId { kind: &'static str, id: String },
}
