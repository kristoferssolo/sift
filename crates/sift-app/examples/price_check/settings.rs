//! Settings, leagues and loot filters for the demo, in a temporary folder

use std::{
    fs,
    future::{Future, ready},
    path::{Path, PathBuf},
    sync::Arc,
};

use color_eyre::eyre::Result;
use sift_core::{
    CoreChannels,
    settings::{LeagueLists, SettingsService, requests},
};
use sift_game::{Game, LeagueId};
use sift_pricing::{League, LeagueChoice, LeagueKind};
use sift_store::Settings;

use crate::economy;

/// Rules with tiers of rare armour that hide rare rings
const POE1_FILTER: &str = fixture!("sift-core", "filter_editor/poe1.filter");
const POE2_FILTER: &str = fixture!("sift-core", "filter_editor/poe2.filter");

/// The league of the past checks
const LEAGUE: &str = "Standard";
/// The trade site no longer has this one
const ENDED: &str = "Dawn";

/// The folder with the loot filters of `game`
fn filters(folder: &Path, game: Game) -> PathBuf {
    folder.join(match game {
        Game::Poe1 => "poe1",
        Game::Poe2 => "poe2",
    })
}

/// Write two loot filters and two profiles for each game to `folder`
///
/// # Errors
///
/// Fails when a file cannot be written.
pub fn seed(folder: &Path) -> Result<()> {
    let mut settings = Settings::default();
    for (game, rules) in [(Game::Poe1, POE1_FILTER), (Game::Poe2, POE2_FILTER)] {
        let filters = filters(folder, game);
        fs::create_dir_all(&filters)?;
        // Tiers for the economy audit, then the rules for the priced items
        let mapping = format!("{}\n{rules}", economy::tiers(game));
        let strict = format!("Hide\n\tRarity Rare\n\n{mapping}");
        for (name, text) in [("Mapping.filter", mapping), ("Strict.filter", strict)] {
            let path = filters.join(name);
            fs::write(&path, text)?;
            eprintln!("filter: {}", path.display());
        }
        let settings = settings.game_mut(game);
        for (name, league) in [("Last league", ENDED), ("Mapping", LEAGUE)] {
            settings.create(name)?;
            if let Some(profile) = settings.active_mut() {
                profile.league = LeagueChoice::Fixed(LeagueId(league.to_owned()));
                profile.filter = Some(filters.join("Mapping.filter"));
            }
        }
    }
    settings.save(&folder.join("config"))?;
    Ok(())
}

/// The same invented leagues for both games
struct Leagues;

impl LeagueLists for Leagues {
    fn leagues(&self, _: Game) -> impl Future<Output = Option<Arc<Vec<League>>>> + Send {
        let leagues = ["Keepers", "Hardcore Keepers", LEAGUE, "Hardcore"].map(|name| League {
            id: LeagueId(name.to_owned()),
            text: name.to_owned(),
            kind: LeagueKind::of(name),
        });
        ready(Some(Arc::new(leagues.into())))
    }
}

/// The service for the settings that [`seed`] wrote to `folder`
pub fn service(
    folder: &Path,
    channels: &mut CoreChannels,
) -> impl Future<Output = ()> + Send + use<> {
    let (requests, inbox) = requests();
    channels.services.settings = Some(requests);
    let games = folder.to_owned();
    SettingsService::new(
        folder.join("config"),
        Arc::new(Leagues),
        channels.settings.clone(),
        channels.preferences.clone(),
    )
    .with_folders(move |game| vec![filters(&games, game)])
    .serve(inbox)
}
