//! Errors of the header parsers and of penalty restore
use thiserror::Error;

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
