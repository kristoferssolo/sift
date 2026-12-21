//! Why pricing data is unavailable
use sift_game::Game;
use sift_net::TransportError;
use sift_pricing::ParseError;
use sift_trade::{Completion, Denied};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PricingError {
    #[error("request failed")]
    Transport(#[from] TransportError),
    #[error("the source answered HTTP {status}")]
    Status { status: u16, completion: Completion },
    #[error("rate limited: {0:?}")]
    RateLimited(Denied),
    #[error("a recent attempt failed; the next one may start at Unix time {until}")]
    CoolingDown { until: u64 },
    #[error("invalid response")]
    Parse(#[from] ParseError),
    #[error("no leagues listed for {0}")]
    NoLeagues(Game),
    #[error("no item names loaded for {0}")]
    NoItemNames(Game),
    #[error("the Currency Exchange hour starting at Unix time {0} is not published yet")]
    NotPublished(u64),
    #[error("the Currency Exchange has no rates for league {0}")]
    NoRates(String),
}
