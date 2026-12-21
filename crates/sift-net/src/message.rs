//! Requests and responses independent of any HTTP library
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::TransportError;

/// Headers a request may not carry: the browser-only headers ADR 0008 keeps
/// off trade requests, and `User-Agent`, which the transport sets itself
const FORBIDDEN_HEADERS: [&str; 4] = ["origin", "referer", "accept-language", "user-agent"];
const FORBIDDEN_PREFIX: &str = "sec-fetch-";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Method {
    Get,
    Post,
}

impl fmt::Display for Method {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Get => "GET",
            Self::Post => "POST",
        })
    }
}

/// One outgoing request
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HttpRequest {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

impl HttpRequest {
    #[must_use]
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: Method::Get,
            url: url.into(),
            headers: Vec::new(),
            body: None,
        }
    }

    #[must_use]
    pub fn post(url: impl Into<String>, body: impl Into<Vec<u8>>) -> Self {
        Self {
            method: Method::Post,
            url: url.into(),
            headers: Vec::new(),
            body: Some(body.into()),
        }
    }

    #[must_use]
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// Reject headers the transport must never send
    ///
    /// # Errors
    ///
    /// Returns [`TransportError::ForbiddenHeader`] naming the first offender.
    pub fn validate(&self) -> Result<(), TransportError> {
        self.headers
            .iter()
            .map(|(name, _)| name)
            .find(|name| {
                let lower = name.to_ascii_lowercase();
                FORBIDDEN_HEADERS.contains(&lower.as_str()) || lower.starts_with(FORBIDDEN_PREFIX)
            })
            .map_or(Ok(()), |name| {
                Err(TransportError::ForbiddenHeader(name.clone()))
            })
    }
}

/// One response, whatever its status
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    /// The first value of header `name`, compared case-insensitively
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_headers_are_rejected() {
        for name in [
            "Origin",
            "referer",
            "Accept-Language",
            "Sec-Fetch-Mode",
            "User-Agent",
        ] {
            let request = HttpRequest::get("https://example.test").header(name, "x");
            assert!(
                matches!(request.validate(), Err(TransportError::ForbiddenHeader(found)) if found == name),
                "{name}"
            );
        }
        let allowed = HttpRequest::post("https://example.test", "{}")
            .header("Content-Type", "application/json")
            .header("Accept", "application/json");
        assert!(allowed.validate().is_ok());
    }

    #[test]
    fn response_headers_are_case_insensitive() {
        let response = HttpResponse {
            status: 200,
            headers: vec![("X-Rate-Limit-Policy".to_owned(), "p".to_owned())],
            body: Vec::new(),
        };
        assert_eq!(response.header("x-rate-limit-policy"), Some("p"));
        assert_eq!(response.header("retry-after"), None);
    }
}
