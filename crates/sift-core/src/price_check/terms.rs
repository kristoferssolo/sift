//! Where a price check searches, as the settings say

use sift_game::LeagueId;
use sift_store::Sellers;
use sift_trade::ListingStatus;

use crate::settings::GamePreferences;

/// Where and among whom a new search looks for listings
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchTerms {
    pub league: LeagueId,
    /// The trade site no longer has the league, so a search sends nothing
    pub league_ended: bool,
    pub status: ListingStatus,
}

impl From<&GamePreferences> for SearchTerms {
    fn from(chosen: &GamePreferences) -> Self {
        Self {
            league: chosen.league.clone(),
            league_ended: chosen.league_ended,
            status: match chosen.sellers {
                Sellers::Online => ListingStatus::Available,
                Sellers::All => ListingStatus::Any,
            },
        }
    }
}
