//! Errors of the response parsers
use thiserror::Error;

/// A response body that does not have the shape its source documents
#[derive(Debug, Error)]
pub enum ParseError {
    #[error("invalid JSON")]
    Json(#[from] serde_json::Error),
    #[error("the overview names primary currency {0:?} but does not describe it")]
    UnknownPrimary(String),
}
