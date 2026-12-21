//! Errors of the header parsers, penalty restore and response parsing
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
