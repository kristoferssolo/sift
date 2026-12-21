//! `POST .../search/{league}` responses

use serde::Deserialize;

use crate::{
    error::ResponseError,
    response::{ListingId, QueryId, check},
};

/// A search's id, its listing ids in price order and how many matched
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchResult {
    pub id: QueryId,
    /// Listings that matched; may exceed `ids`, which the API caps
    pub total: u64,
    /// The total is an estimate
    pub inexact: bool,
    pub ids: Vec<ListingId>,
}

#[derive(Deserialize)]
struct RawSearch {
    id: String,
    #[serde(default)]
    result: Vec<String>,
    #[serde(default)]
    total: u64,
    #[serde(default)]
    inexact: bool,
}

impl SearchResult {
    /// Parse a search response
    ///
    /// # Errors
    ///
    /// Returns a [`ResponseError`] for an error response, a body of another
    /// shape, or an id that is not alphanumeric.
    pub fn parse(status: u16, body: &[u8]) -> Result<Self, ResponseError> {
        check(status, body)?;
        let raw: RawSearch = serde_json::from_slice(body)?;
        Ok(Self {
            id: QueryId::new(&raw.id)?,
            total: raw.total,
            inexact: raw.inexact,
            ids: raw
                .result
                .iter()
                .map(|id| ListingId::new(id))
                .collect::<Result<_, _>>()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_ids_and_totals_are_read() {
        let body = br#"{"id":"Q1","complexity":7,"result":["a1","b2"],"total":125,"inexact":true}"#;
        let result = SearchResult::parse(200, body).unwrap();
        assert_eq!(result.id.as_str(), "Q1");
        assert_eq!(result.total, 125);
        assert!(result.inexact);
        assert_eq!(
            result.ids.iter().map(ListingId::as_str).collect::<Vec<_>>(),
            ["a1", "b2"]
        );
    }

    #[test]
    fn malformed_searches_are_errors() {
        assert!(matches!(
            SearchResult::parse(200, br#"{"result":[]}"#),
            Err(ResponseError::Json(_))
        ));
        assert!(matches!(
            SearchResult::parse(200, br#"{"id":"Q1","result":["../x"]}"#),
            Err(ResponseError::InvalidId {
                kind: "listing",
                ..
            })
        ));
    }
}
