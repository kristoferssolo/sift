//! What the limiter tells its caller before and after a request
use std::{borrow::Cow, fmt, time::Instant};

use crate::error::HeaderError;

/// A caller-chosen name for one API endpoint, such as `search` or `fetch`
///
/// Endpoints start without a policy. The first response that names an
/// `X-Rate-Limit-Policy` maps the endpoint to it, and every endpoint mapped to
/// the same policy shares that policy's buckets.
#[derive(Clone, Debug, Eq, PartialEq, Hash, PartialOrd, Ord)]
pub struct Endpoint(Cow<'static, str>);

impl Endpoint {
    #[must_use]
    pub const fn new(name: &'static str) -> Self {
        Self(Cow::Borrowed(name))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<String> for Endpoint {
    fn from(name: String) -> Self {
        Self(Cow::Owned(name))
    }
}

impl fmt::Display for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A reserved slot for exactly one request
///
/// Hand it back through [`crate::RateLimiter::complete`] with the response, or
/// [`crate::RateLimiter::abandon`] when no response arrived.
#[must_use = "a permit must be completed or abandoned"]
#[derive(Debug, Eq, PartialEq)]
pub struct Permit {
    pub(crate) endpoint: Endpoint,
    pub(crate) discovery: bool,
    /// Policies whose buckets hold a slot for this request
    pub(crate) reserved: Vec<String>,
    /// Requests completed or abandoned before this one was permitted
    pub(crate) sent_after: u64,
}

impl Permit {
    #[must_use]
    pub const fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }
}

/// Why a request may not be sent yet
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Denied {
    /// Try again at `until`
    Wait { until: Instant, reason: WaitReason },
    /// The endpoint's policy is unknown and a discovery request is in flight;
    /// try again after it completes or is abandoned
    Discovering,
    /// Requests in flight hold the slots this one needs; try again after
    /// one of them completes or is abandoned
    InFlight,
    /// A Cloudflare challenge blocks all traffic until the user passes it in a
    /// browser and the caller calls [`crate::RateLimiter::resolve_challenge`]
    Challenged,
}

/// What a [`Denied::Wait`] waits for
#[derive(Clone, Copy, Debug, Eq, PartialEq, PartialOrd, Ord)]
pub enum WaitReason {
    /// A bucket of the policy is full
    Bucket,
    /// A response without a policy ended the last discovery
    DiscoveryBackoff,
    /// The policy is restricted after a 429 or an active penalty
    Penalty,
    /// An edge 429 without GGG headers locked the whole host
    EdgeBlock,
}

/// How the limiter read a completed response
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Outcome {
    pub completion: Completion,
    /// Set when the rate-limit headers were present but malformed; the
    /// limiter then keeps its previous view of the policy
    pub malformed_headers: Option<HeaderError>,
}

/// The class of a completed response
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Completion {
    /// 1xx, 2xx or 3xx
    Success,
    /// 429; never retry automatically
    Throttled(Throttle),
    /// Any other 4xx; GGG counts these as invalid requests, so never retry
    /// automatically
    Rejected { status: u16 },
    /// 5xx; a retry must acquire a new permit
    ServerError { status: u16 },
}

impl Completion {
    /// Whether a caller may retry without the user asking again
    ///
    /// Never true after a 4xx: GGG restricts clients that send too many
    /// invalid requests, and 429s count among them.
    #[must_use]
    pub const fn allows_automatic_retry(&self) -> bool {
        matches!(self, Self::ServerError { .. })
    }
}

/// The kind of a 429
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Throttle {
    /// GGG's own limit: the response names a policy. That policy is locked
    /// until `until`
    RateLimited { until: Instant },
    /// A Cloudflare challenge: waiting never helps. All traffic stops until
    /// the challenge is resolved
    Challenge,
    /// An edge block without GGG headers but with `Retry-After`: the whole
    /// host is locked until `until`
    EdgeBlock { until: Instant },
}
