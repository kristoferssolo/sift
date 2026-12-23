//! The settings on the leagues of the real pricing service
use std::{
    future::{Future, ready},
    sync::{Arc, Mutex},
};

use sift_core::{
    channels,
    settings::{GameState, Leagues, SettingsService, SettingsState, requests},
};
use sift_game::{Game, LeagueId};
use sift_net::{HttpRequest, HttpResponse, HttpTransport, TransportError};
use tokio::{runtime::Handle, sync::watch, time::timeout};

use crate::{Harness, LEAGUES_POE1, PATIENCE, runtime};

const DAY: u64 = 24 * 60 * 60;

/// The first state of `PoE1` that `fits`
async fn until(
    state: &mut watch::Receiver<SettingsState>,
    fits: impl Fn(&GameState) -> bool + Send + Sync,
) -> Arc<GameState> {
    let found = state.wait_for(|state| fits(state.game(Game::Poe1)));
    let state = timeout(PATIENCE, found).await;
    let state = state.expect("the state arrives").expect("the service runs");
    Arc::clone(state.game(Game::Poe1))
}

/// Let days pass until the refresher asked again and the settings follow
async fn renewed(harness: &Harness, state: &watch::Receiver<SettingsState>, newest: &str) {
    crate::until(|| {
        harness.clock.advance(DAY);
        state.borrow().game(Game::Poe1).chosen.league == league(newest)
    })
    .await;
}

fn league(id: &str) -> LeagueId {
    LeagueId(id.to_owned())
}

/// The settings on the leagues that `site` answers with
async fn settings(harness: &Harness, site: &Site) -> watch::Receiver<SettingsState> {
    let service = Arc::new(harness.service(site).await);
    // As in the app, the refresher runs for as long as the service
    let refresher = service.start(&Handle::current());
    refresher.watch(Game::Poe1, league("Standard"));
    let (core, channels) = channels(Game::Poe1);
    let (sender, inbox) = requests();
    let config = harness.dir.path().join("config");
    let settings = SettingsService::new(config, service, channels.settings, channels.preferences);
    tokio::spawn(async move {
        settings.serve(inbox).await;
        drop((refresher, sender));
    });
    core.settings
}

/// The trade site with these leagues for `PoE1`, or without an answer
#[derive(Clone, Default)]
struct Site(Arc<Mutex<Option<&'static str>>>);

impl Site {
    fn set(&self, newest: &'static str) {
        *self.0.lock().unwrap() = Some(newest);
    }
}

impl HttpTransport for Site {
    fn send(
        &self,
        request: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse, TransportError>> + Send {
        let newest = self
            .0
            .lock()
            .unwrap()
            .filter(|_| request.url == LEAGUES_POE1);
        let entry = |id: &str| format!(r#"{{"id":"{id}","realm":"pc","text":"{id}"}}"#);
        let body = newest.map(|newest| {
            let (newest, standard) = (entry(newest), entry("Standard"));
            format!(r#"{{"result":[{newest},{standard}]}}"#)
        });
        ready(Ok(HttpResponse {
            status: if body.is_some() { 200 } else { 500 },
            headers: Vec::new(),
            body: body.unwrap_or_default().into_bytes(),
        }))
    }
}

#[test]
fn a_new_league_replaces_an_old_list_from_the_cache() {
    runtime().block_on(async {
        let harness = Harness::new();
        let site = Site::default();
        site.set("Covens");
        let before = harness.service(&site).await;
        before.leagues(Game::Poe1).await.unwrap();
        drop(before);

        harness.clock.advance(3 * DAY);
        site.set("Dawn");
        let mut state = settings(&harness, &site).await;
        until(&mut state, |game| game.chosen.league == league("Dawn")).await;

        // Also while Sift runs, without any request to the settings
        site.set("Keepers");
        renewed(&harness, &state, "Keepers").await;
    });
}

#[test]
fn a_failed_league_list_arrives_later() {
    runtime().block_on(async {
        let harness = Harness::new();
        let site = Site::default();
        let mut state = settings(&harness, &site).await;
        let failed = until(&mut state, |game| game.leagues == Leagues::Failed).await;
        assert_eq!(failed.chosen.league, league("Standard"));

        site.set("Covens");
        renewed(&harness, &state, "Covens").await;
    });
}
