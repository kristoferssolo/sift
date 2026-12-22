//! Typed trade API responses
//!
//! Every parser takes the HTTP status and body. A body that carries GGG's
//! error object becomes [`ResponseError::Api`] whatever the status, so
//! callers branch on [`ApiErrorCode`], never on the message.

mod fetch;
mod item;
mod search;
mod time;

use serde::Deserialize;

use crate::error::ResponseError;
pub use crate::response::{
    fetch::{FetchResult, Listing, ListingError, Presence, Price, PriceKind, Seller, Whisper},
    item::{ItemDetails, ItemSummary, ListedMod},
    search::SearchResult,
    time::ListedAt,
};

/// The `code` of GGG's error object
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum ApiErrorCode {
    /// 1
    ResourceNotFound,
    /// 2, such as an unknown stat id; never retry the same query
    InvalidQuery,
    /// 3
    RateLimitExceeded,
    /// 6
    Forbidden,
    /// 7
    TemporarilyUnavailable,
    /// 8
    Unauthorized,
    /// Any other code
    Other(u32),
}

impl From<u32> for ApiErrorCode {
    fn from(code: u32) -> Self {
        match code {
            1 => Self::ResourceNotFound,
            2 => Self::InvalidQuery,
            3 => Self::RateLimitExceeded,
            6 => Self::Forbidden,
            7 => Self::TemporarilyUnavailable,
            8 => Self::Unauthorized,
            other => Self::Other(other),
        }
    }
}

#[derive(Deserialize)]
struct ErrorBody {
    error: ErrorObject,
}

#[derive(Deserialize)]
struct ErrorObject {
    code: u32,
    #[serde(default)]
    message: String,
}

/// The error a response stands for, if any: GGG's error object, or the
/// status when it is not a success
///
/// # Errors
///
/// Returns [`ResponseError::Api`] for a body with an error object and
/// [`ResponseError::Status`] for any other non-2xx response.
pub fn check(status: u16, body: &[u8]) -> Result<(), ResponseError> {
    if let Ok(ErrorBody { error }) = serde_json::from_slice::<ErrorBody>(body) {
        return Err(ResponseError::Api {
            status,
            code: error.code.into(),
            message: error.message,
        });
    }
    match status {
        200..300 => Ok(()),
        _ => Err(ResponseError::Status(status)),
    }
}

/// Bound on id length; real ids are 64 hex digits or shorter
const MAX_ID: usize = 128;

fn valid_id(id: &str) -> bool {
    (1..=MAX_ID).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

macro_rules! id_type {
    ($(#[$meta:meta])* $name:ident, $kind:literal) => {
        $(#[$meta])*
        ///
        /// Only ASCII letters and digits, so it is safe in a URL as is.
        #[derive(Clone, Debug, Eq, PartialEq, Hash, PartialOrd, Ord)]
        pub struct $name(String);

        impl $name {
            /// # Errors
            ///
            /// Returns [`ResponseError::InvalidId`] unless `id` is 1 to 128
            /// ASCII letters and digits.
            pub fn new(id: &str) -> Result<Self, ResponseError> {
                if valid_id(id) {
                    Ok(Self(id.to_owned()))
                } else {
                    Err(ResponseError::InvalidId {
                        kind: $kind,
                        id: id.to_owned(),
                    })
                }
            }

            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
    };
}

id_type!(
    /// Id of a search, which its fetches name in `?query=`
    QueryId,
    "query"
);
id_type!(
    /// Id of one listing in a search result
    ListingId,
    "listing"
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_objects_win_over_the_status() {
        let body = br#"{"error":{"code":2,"message":"Unknown stat provided: explicit.stat_1"}}"#;
        match check(400, body) {
            Err(ResponseError::Api {
                status: 400,
                code: ApiErrorCode::InvalidQuery,
                message,
            }) => assert!(message.starts_with("Unknown stat")),
            other => panic!("expected an API error, got {other:?}"),
        }
        assert!(matches!(
            check(200, br#"{"error":{"code":42}}"#),
            Err(ResponseError::Api {
                code: ApiErrorCode::Other(42),
                ..
            })
        ));
        assert!(matches!(
            check(503, b"<html>"),
            Err(ResponseError::Status(503))
        ));
        assert!(check(200, b"{}").is_ok());
    }

    #[test]
    fn ids_are_alphanumeric_only() {
        assert!(QueryId::new("Ab12").is_ok());
        for bad in ["", "a,b", "a/b", "a b", "ä", &"a".repeat(129)] {
            assert!(ListingId::new(bad).is_err(), "{bad:?}");
        }
    }
}
