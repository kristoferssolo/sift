//! Which league a choice means today

use std::{future::Future, sync::Arc};

use sift_game::{Game, LeagueId};
use sift_net::HttpTransport;
use sift_pricing::{League, LeagueChoice, LeagueKind, LeagueSelection, Lifespan, resolve};
use tokio::sync::watch;

use crate::{
    pricing::{PricingService, WallClock},
    settings::Leagues,
};

/// Where the settings get their leagues
pub trait LeagueLists: Send + Sync + 'static {
    /// The leagues of `game` that the trade site has now, or `None` when
    /// they are not to be had
    fn leagues(&self, game: Game) -> impl Future<Output = Option<Arc<Vec<League>>>> + Send;

    /// Changes whenever [`Self::leagues`] may give a newer list
    fn renewals(&self) -> watch::Receiver<u64> {
        // Without its sender this one never changes
        watch::Sender::default().subscribe()
    }

    /// The user prices `game` in this league now
    fn select(&self, _game: Game, _choice: &LeagueChoice) {}
}

impl<T: HttpTransport + 'static, W: WallClock> LeagueLists for PricingService<T, W> {
    async fn leagues(&self, game: Game) -> Option<Arc<Vec<League>>> {
        // The method of the service itself, not this one
        Self::leagues(self, game)
            .await
            .inspect_err(|error| tracing::warn!(%error, "could not load the leagues"))
            .ok()
            .map(|leagues| leagues.value)
    }

    fn renewals(&self) -> watch::Receiver<u64> {
        self.league_lists()
    }

    fn select(&self, game: Game, choice: &LeagueChoice) {
        self.select_league(game, LeagueSelection::new(choice.clone()));
    }
}

fn listed(known: &Leagues) -> &[League] {
    match known {
        Leagues::Listed(leagues) => leagues,
        Leagues::Loading | Leagues::Failed => &[],
    }
}

/// The choice of the current league that takes the place of `choice`
pub(super) fn following(choice: &LeagueChoice) -> LeagueChoice {
    match choice {
        LeagueChoice::Current { .. } => choice.clone(),
        LeagueChoice::Fixed(_) => LeagueChoice::default(),
    }
}

/// Name of the league that [`following`] `choice` leads to, once known
pub(super) fn followed(choice: &LeagueChoice, known: &Leagues) -> Option<String> {
    let league = resolve(&following(choice), listed(known))?;
    Some(league.text.clone())
}

/// The league `choice` means, and whether it has ended
///
/// A league that ended stays the user's choice. The current challenge league
/// is Standard, the one league that always exists, until the list arrives.
pub(super) fn current(choice: &LeagueChoice, known: &Leagues) -> (LeagueId, bool) {
    let listed = listed(known);
    match choice {
        LeagueChoice::Current { .. } => {
            let league = resolve(choice, listed).map(|league| league.id.clone());
            let league = league.unwrap_or_else(|| LeagueId("Standard".to_owned()));
            (league, false)
        }
        LeagueChoice::Fixed(id) => {
            // The trade site does not list private leagues
            let private = LeagueKind::of(&id.0).lifespan == Lifespan::Private;
            let found = listed.iter().any(|league| league.id == *id);
            let ended = !listed.is_empty() && !found && !private;
            (id.clone(), ended)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(ids: &[&str]) -> Leagues {
        let league = |id: &&str| League {
            id: LeagueId((*id).to_owned()),
            text: (*id).to_owned(),
            kind: LeagueKind::of(id),
        };
        Leagues::Listed(Arc::new(ids.iter().map(league).collect()))
    }

    #[track_caller]
    fn check(choice: &LeagueChoice, known: &Leagues, id: &str, ended: bool) {
        assert_eq!(current(choice, known), (LeagueId(id.to_owned()), ended));
    }

    #[test]
    fn a_league_that_ended_stays_the_choice() {
        let fixed = |id: &str| LeagueChoice::Fixed(LeagueId(id.to_owned()));
        let list = listed(&["Standard", "Dawn"]);
        check(&fixed("Dawn"), &list, "Dawn", false);
        check(&fixed("Keepers"), &list, "Keepers", true);
        check(&fixed("Guild (PL123)"), &list, "Guild (PL123)", false);
        for unknown in [Leagues::Loading, Leagues::Failed, listed(&[])] {
            check(&fixed("Keepers"), &unknown, "Keepers", false);
        }
    }

    #[test]
    fn the_current_league_keeps_the_rules_of_the_choice() {
        let list = listed(&["Dawn", "Hardcore Dawn", "Standard"]);
        let hardcore = LeagueChoice::Current { hardcore: true };
        let fixed = LeagueChoice::Fixed(LeagueId("Standard".to_owned()));
        for (choice, name) in [
            (LeagueChoice::default(), "Dawn"),
            (fixed, "Dawn"),
            (hardcore, "Hardcore Dawn"),
        ] {
            assert_eq!(followed(&choice, &list).as_deref(), Some(name));
            assert_eq!(followed(&choice, &Leagues::Loading), None);
        }
    }

    #[test]
    fn without_a_choice_the_current_league_is_in_use() {
        let choice = LeagueChoice::default();
        check(&choice, &listed(&["Dawn", "Standard"]), "Dawn", false);
        check(&choice, &Leagues::Loading, "Standard", false);
    }
}
