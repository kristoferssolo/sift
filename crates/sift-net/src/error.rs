//! Transport errors
use thiserror::Error;

/// Why a request got no response
#[derive(Debug, Error)]
pub enum TransportError {
    #[error("header {0} may not be sent")]
    ForbiddenHeader(String),
    #[error("invalid request")]
    InvalidRequest(#[source] reqwest::Error),
    #[error("request timed out")]
    Timeout(#[source] reqwest::Error),
    #[error("could not connect")]
    Connect(#[source] reqwest::Error),
    #[error("request failed")]
    Http(#[source] reqwest::Error),
    #[error(transparent)]
    Fixture(#[from] FixtureError),
}

/// A fixture transport that cannot answer a request
#[derive(Debug, Error)]
pub enum FixtureError {
    #[error("no recorded response left for {method} {url}")]
    Exhausted { method: String, url: String },
    #[error("expected {expected}, got {actual}")]
    Mismatch { expected: String, actual: String },
    #[error("invalid cassette")]
    Cassette(#[from] serde_json::Error),
}
