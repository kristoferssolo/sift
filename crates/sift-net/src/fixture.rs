//! A transport that replays recorded responses
//!
//! Tests describe the exchanges they expect, in order, either in code or as a
//! JSON cassette. Each request must match the next recorded method and URL.

use std::{
    collections::VecDeque,
    future::{self, Future},
    sync::{Mutex, PoisonError},
};

use serde::{Deserialize, Serialize};

use crate::{
    HttpTransport,
    error::{FixtureError, TransportError},
    message::{HttpRequest, HttpResponse, Method},
};

/// A recorded sequence of request and response pairs
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Cassette {
    pub interactions: Vec<Interaction>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Interaction {
    pub request: RecordedRequest,
    pub response: RecordedResponse,
}

/// What a request must look like to receive the recorded response
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RecordedRequest {
    pub method: Method,
    pub url: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RecordedResponse {
    pub status: u16,
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    #[serde(default)]
    pub body: String,
}

impl From<RecordedResponse> for HttpResponse {
    fn from(recorded: RecordedResponse) -> Self {
        Self {
            status: recorded.status,
            headers: recorded.headers,
            body: recorded.body.into_bytes(),
        }
    }
}

/// [`HttpTransport`] that answers from a [`Cassette`] and records what it
/// was sent
#[derive(Debug, Default)]
pub struct FixtureTransport {
    remaining: Mutex<VecDeque<Interaction>>,
    received: Mutex<Vec<HttpRequest>>,
}

impl FixtureTransport {
    #[must_use]
    pub fn new(cassette: Cassette) -> Self {
        Self {
            remaining: Mutex::new(cassette.interactions.into()),
            received: Mutex::default(),
        }
    }

    /// Load a JSON cassette
    ///
    /// # Errors
    ///
    /// Returns [`FixtureError::Cassette`] when the JSON does not describe a
    /// cassette.
    pub fn from_json(json: &str) -> Result<Self, FixtureError> {
        Ok(Self::new(serde_json::from_str(json)?))
    }

    /// Every request sent so far, in order
    #[must_use]
    pub fn received(&self) -> Vec<HttpRequest> {
        self.received
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Number of recorded interactions not yet replayed
    #[must_use]
    pub fn remaining(&self) -> usize {
        self.remaining
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    fn answer(&self, request: HttpRequest) -> Result<HttpResponse, TransportError> {
        request.validate()?;
        let actual = format!("{} {}", request.method, request.url);
        let next = self
            .remaining
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front();
        let (method, url) = (request.method, request.url.clone());
        self.received
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request);
        let Some(interaction) = next else {
            return Err(FixtureError::Exhausted {
                method: method.to_string(),
                url,
            }
            .into());
        };
        let expected = &interaction.request;
        if expected.method != method || expected.url != url {
            return Err(FixtureError::Mismatch {
                expected: format!("{} {}", expected.method, expected.url),
                actual,
            }
            .into());
        }
        Ok(interaction.response.into())
    }
}

impl HttpTransport for FixtureTransport {
    fn send(
        &self,
        request: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse, TransportError>> + Send {
        future::ready(self.answer(request))
    }
}
