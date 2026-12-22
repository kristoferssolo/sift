//! Sans-IO trade client building blocks
//!
//! This crate is pure and synchronous: it never touches the network or a
//! runtime. It builds trade searches from parsed items ([`TradeQuery`]),
//! turns them into requests for one game's trade API ([`TradeApi`]) or a
//! link to the trade site ([`search_page`]) and parses the responses ([`SearchResult`], [`FetchResult`]). Its rate
//! limiter follows
//! [ADR 0008](https://github.com/kristoferssolo/sift/blob/main/docs/adr/0008-trade-and-external-services.md):
//! state per `X-Rate-Limit-Policy` and rule, shared by every endpoint mapped
//! to that policy; one discovery request in flight until a policy is known;
//! a slot reserved before every send; 429 classification; no automatic retry
//! after a 4xx; and penalty state that survives restarts.
//!
//! ```
//! use std::time::Instant;
//!
//! use sift_game::SystemClock;
//! use sift_trade::{Completion, RateLimiter, SEARCH};
//!
//! let mut limiter = RateLimiter::new(SystemClock);
//! let permit = limiter.acquire(&SEARCH).expect("the first request may go");
//! // ... send the request, then report the response
//! let headers = [
//!     ("X-Rate-Limit-Policy", "trade-search-request-limit"),
//!     ("X-Rate-Limit-Rules", "Ip"),
//!     ("X-Rate-Limit-Ip", "8:10:60"),
//!     ("X-Rate-Limit-Ip-State", "1:10:0"),
//! ];
//! let outcome = limiter.complete(permit, 200, &headers[..]);
//! assert_eq!(outcome.completion, Completion::Success);
//! assert_eq!(limiter.policy_of(&SEARCH), Some("trade-search-request-limit"));
//! ```

mod error;
mod headers;
mod limiter;
mod query;
mod response;
mod site;

pub use crate::{
    error::{BuildError, HeaderError, QueryError, ResponseError, RestoreError},
    headers::{
        Headers, Limit, LimitState, POLICY_HEADER, RETRY_AFTER_HEADER, RULES_HEADER,
        RateLimitHeaders, Rule, retry_after,
    },
    limiter::{
        Completion, Denied, Endpoint, LimiterConfig, Outcome, PenaltySnapshot, Permit,
        PolicySnapshot, RateLimiter, RuleSnapshot, SNAPSHOT_VERSION, Throttle, WaitReason,
        WindowSnapshot,
    },
    query::{
        BuildOptions, ItemFilter, ListingStatus, Range, RarityFilter, StatFilter, Toggle,
        Tolerance, TradeQuery, UnmatchedStat,
    },
    response::{
        ApiErrorCode, FetchResult, ItemDetails, ItemSummary, ListedAt, ListedMod, Listing,
        ListingError, ListingId, Presence, Price, PriceKind, QueryId, SearchResult, Seller,
        Whisper, check,
    },
    site::{ApiMethod, ApiRequest, FETCH, FETCH_LIMIT, SEARCH, TradeApi, TradeHost, search_page},
};
