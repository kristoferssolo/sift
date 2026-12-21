//! HTTP transport for Sift
//!
//! Every HTTP request goes through an [`HttpTransport`]. [`ReqwestTransport`]
//! is the real one and [`FixtureTransport`] replays recorded responses in
//! tests. Requests follow
//! [ADR 0008](https://github.com/kristoferssolo/sift/blob/main/docs/adr/0008-trade-and-external-services.md):
//! the transport keeps no cookies, identifies itself with [`USER_AGENT`] and
//! refuses the browser headers the trade API must not see.
//!
//! The transport runs on the caller's Tokio runtime and never starts its own.
//! [`TradeClient`] runs price checks over a transport: one search, then one
//! fetch, each under a permit of the `sift-trade` rate limiter.

mod client;
mod error;
mod fixture;
mod message;
mod trade;

use std::future::Future;

pub use crate::{
    client::{REQUEST_TIMEOUT, ReqwestTransport},
    error::{FixtureError, TransportError},
    fixture::{Cassette, FixtureTransport, Interaction, RecordedRequest, RecordedResponse},
    message::{HttpRequest, HttpResponse, Method},
    trade::{ClientConfig, PriceCheck, TokioClock, TradeClient, TradeError},
};

/// The User-Agent of every request: the application and its version, with no
/// personal contact details
pub const USER_AGENT: &str = concat!("Sift/", env!("CARGO_PKG_VERSION"));

/// Sends one HTTP request and returns its response
pub trait HttpTransport: Send + Sync {
    /// Send `request`
    ///
    /// Any status code is a response, including 4xx and 5xx; an error means
    /// no response arrived. The transport never retries.
    fn send(
        &self,
        request: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse, TransportError>> + Send;
}
