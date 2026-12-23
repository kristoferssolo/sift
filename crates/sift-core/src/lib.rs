//! Layer 3 command and snapshot boundary between services and views, and
//! the services behind it
pub mod audit;
pub mod capture;
pub mod filter_editor;
pub mod history;
pub mod price_check;
pub mod pricing;
pub mod regex;
pub mod settings;

use std::{fmt, sync::Arc};

use sift_game::Game;
use sift_trade::Whisper;
use tokio::sync::{mpsc, watch};

use crate::{
    audit::AuditState,
    filter_editor::{FilterRequest, FilterState},
    history::HistoryState,
    price_check::{PriceCheckState, Request},
    pricing::{SystemWallClock, WallClock},
    regex::RegexState,
    settings::{Preferences, SettingsState},
};

/// A value for each game
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PerGame<T> {
    poe1: T,
    poe2: T,
}

impl<T> PerGame<T> {
    #[must_use]
    pub const fn get(&self, game: Game) -> &T {
        match game {
            Game::Poe1 => &self.poe1,
            Game::Poe2 => &self.poe2,
        }
    }

    pub const fn get_mut(&mut self, game: Game) -> &mut T {
        match game {
            Game::Poe1 => &mut self.poe1,
            Game::Poe2 => &mut self.poe2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppSnapshot {
    pub game: Game,
}

/// What the user asks for in a view, one command per action
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    SelectGame(Game),
    /// Search again or load more listings
    Prices(Request),
    /// Edit or save a loot filter
    Filter(FilterRequest),
    /// Act on the game client
    Game(GameAction),
    /// Build a search string or change the presets
    Regex(regex::Request),
    /// Read or open past price checks
    History(history::Request),
    /// Move items between a filter's tiers
    Audit(audit::Request),
    /// Read or change the settings
    Settings(settings::Request),
}

/// One action in the game client, sent once per click
///
/// The core forwards it to whoever drives the client; a second action always
/// needs a second click (GGG allows one server-side action per input).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameAction {
    /// Send this line in the chat
    Whisper(Whisper),
}

/// The wall clock views and services share, so an age a view shows and the
/// time a service recorded agree
#[derive(Clone)]
pub struct UnixClock(Arc<dyn Fn() -> u64 + Send + Sync>);

impl UnixClock {
    #[must_use]
    pub fn new(clock: impl WallClock) -> Self {
        Self(Arc::new(move || clock.unix_now()))
    }

    /// The current Unix second
    #[must_use]
    pub fn now(&self) -> u64 {
        (self.0)()
    }
}

impl Default for UnixClock {
    fn default() -> Self {
        Self::new(SystemWallClock)
    }
}

impl fmt::Debug for UnixClock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("UnixClock").field(&self.now()).finish()
    }
}

#[derive(Clone)]
pub struct CoreHandle {
    pub commands: mpsc::Sender<Command>,
    /// Takes what a [`Command::Filter`] asks, even while `commands` is full:
    /// a lost Save, or one that overtook an edit, would leave the file
    /// without the user's work
    pub filter_requests: filter_editor::Requests,
    pub snapshot: watch::Receiver<AppSnapshot>,
    /// The newest price check, published by a
    /// [`PriceChecker`](price_check::PriceChecker)
    pub price_check: watch::Receiver<PriceCheckState>,
    /// The loot filters being edited, published by a
    /// [`FilterEditor`](filter_editor::FilterEditor)
    pub filter: watch::Receiver<FilterState>,
    /// Mod lists, search strings and presets, published by a
    /// [`RegexService`](regex::RegexService)
    pub regex: watch::Receiver<RegexState>,
    /// Past price checks, published by a
    /// [`HistoryService`](history::HistoryService)
    pub history: watch::Receiver<HistoryState>,
    /// The economy audits, published by an
    /// [`AuditService`](audit::AuditService)
    pub audit: watch::Receiver<AuditState>,
    /// The game whose audit is on screen; nothing is audited while this is
    /// `None`
    pub audit_shown: watch::Sender<Option<Game>>,
    /// Takes what a [`Command::Settings`] asks, even while `commands` is
    /// full: the last change of a setting must reach the file
    pub settings_requests: settings::Requests,
    /// Everything the settings tab shows, published by a
    /// [`SettingsService`](settings::SettingsService)
    pub settings: watch::Receiver<SettingsState>,
    /// The choices in use, which change only when a choice does
    pub preferences: watch::Receiver<Preferences>,
    /// The clock views read ages and countdowns from
    pub clock: UnixClock,
}

/// Where [`run`] forwards commands that are not its own
///
/// A command without a receiver is logged and dropped.
#[derive(Clone, Debug, Default)]
pub struct Services {
    /// Read by [`PriceChecker::serve`](price_check::PriceChecker::serve)
    pub prices: Option<mpsc::Sender<Request>>,
    /// Read by [`FilterEditor::serve`](filter_editor::FilterEditor::serve)
    pub filter: Option<filter_editor::Requests>,
    /// Read by the platform layer, which I2 connects
    pub game: Option<mpsc::Sender<GameAction>>,
    /// Read by [`RegexService::serve`](regex::RegexService::serve)
    pub regex: Option<regex::Requests>,
    /// Read by [`HistoryService::serve`](history::HistoryService::serve)
    pub history: Option<mpsc::Sender<history::Request>>,
    /// Read by [`AuditService::serve`](audit::AuditService::serve)
    pub audit: Option<mpsc::Sender<audit::Request>>,
    /// Read by [`SettingsService::serve`](settings::SettingsService::serve)
    pub settings: Option<settings::Requests>,
}

pub struct CoreChannels {
    pub commands: mpsc::Receiver<Command>,
    filter_requests: filter_editor::Inbox,
    pub snapshot: watch::Sender<AppSnapshot>,
    /// Clone this into a [`PriceChecker`](price_check::PriceChecker) before
    /// [`run`] takes the channels
    pub price_check: watch::Sender<PriceCheckState>,
    /// Clone this into a [`FilterEditor`](filter_editor::FilterEditor)
    pub filter: watch::Sender<FilterState>,
    /// Clone this into a [`RegexService`](regex::RegexService) before
    /// [`run`] takes the channels
    pub regex: watch::Sender<RegexState>,
    /// Clone this into a [`HistoryService`](history::HistoryService) before
    /// [`run`] takes the channels
    pub history: watch::Sender<HistoryState>,
    /// Clone this into an [`AuditService`](audit::AuditService)
    pub audit: watch::Sender<AuditState>,
    /// Clone this for [`AuditService::serve`](audit::AuditService::serve)
    pub audit_shown: watch::Receiver<Option<Game>>,
    settings_requests: settings::Inbox,
    /// Clone this and `preferences` into a
    /// [`SettingsService`](settings::SettingsService) before [`run`] takes
    /// the channels
    pub settings: watch::Sender<SettingsState>,
    /// Services follow the user's choices on its receivers
    pub preferences: watch::Sender<Preferences>,
    pub services: Services,
}

#[must_use]
pub fn channels(game: Game) -> (CoreHandle, CoreChannels) {
    let (commands, receiver) = mpsc::channel(16);
    let (filter_requests, filter_inbox) = filter_editor::requests();
    let (snapshot, updates) = watch::channel(AppSnapshot { game });
    let (price_check, price_checks) = watch::channel(PriceCheckState::Idle);
    let (filter, filters) = watch::channel(FilterState::default());
    let (regex, regexes) = watch::channel(RegexState::default());
    let (history, histories) = watch::channel(HistoryState::default());
    let (audit, audits) = watch::channel(AuditState::default());
    let (audit_shown, audit_views) = watch::channel(None);
    let (settings_requests, settings_inbox) = settings::requests();
    let (settings, all_settings) = watch::channel(SettingsState::default());
    let (preferences, all_preferences) = watch::channel(Preferences::default());
    (
        CoreHandle {
            commands,
            filter_requests,
            snapshot: updates,
            price_check: price_checks,
            filter: filters,
            regex: regexes,
            history: histories,
            audit: audits,
            audit_shown,
            settings_requests,
            settings: all_settings,
            preferences: all_preferences,
            clock: UnixClock::default(),
        },
        CoreChannels {
            commands: receiver,
            filter_requests: filter_inbox,
            snapshot,
            price_check,
            filter,
            regex,
            history,
            audit,
            audit_shown: audit_views,
            settings_requests: settings_inbox,
            settings,
            preferences,
            services: Services::default(),
        },
    )
}

/// Processes commands and publishes deduplicated snapshots until all
/// [`CoreHandle`] senders are dropped
pub async fn run(mut channels: CoreChannels) {
    while let Some(command) = next(&mut channels).await {
        match command {
            Command::SelectGame(game) => {
                channels.snapshot.send_if_modified(|snapshot| {
                    if snapshot.game == game {
                        false
                    } else {
                        snapshot.game = game;
                        true
                    }
                });
            }
            Command::Prices(request) => forward(channels.services.prices.as_ref(), request),
            Command::Filter(request) => {
                let service = channels.services.filter.as_ref();
                if service.is_none_or(|service| service.push(request).is_err()) {
                    tracing::warn!("no service edits filters; dropped a request");
                }
            }
            Command::Game(action) => forward(channels.services.game.as_ref(), action),
            Command::History(request) => {
                let service = channels.services.history.as_ref();
                history::forward(service, &channels.history, request);
            }
            Command::Audit(request) => forward(channels.services.audit.as_ref(), request),
            Command::Settings(request) => {
                let service = channels.services.settings.as_ref();
                if service.is_none_or(|service| service.send(request).is_err()) {
                    tracing::warn!("no service keeps the settings; dropped a request");
                }
            }
            Command::Regex(request) => {
                let refused = match &channels.services.regex {
                    Some(service) => service.push(request),
                    None => Some(request),
                };
                if let Some(request) = refused {
                    tracing::warn!("the regex service is busy or missing");
                    channels.regex.send_modify(|state| state.refuse(&request));
                }
            }
        }
    }
}

/// The next command, filter or settings request; `None` once every handle is gone
async fn next(channels: &mut CoreChannels) -> Option<Command> {
    tokio::select! {
        Some(command) = channels.commands.recv() => Some(command),
        Some(request) = channels.filter_requests.recv() => Some(Command::Filter(request)),
        Some(request) = channels.settings_requests.recv() => Some(Command::Settings(request)),
        else => None,
    }
}

/// Hand `command` to its service without waiting
///
/// A full queue drops it: a click that took effect much later would surprise
/// the user.
fn forward<T>(service: Option<&mpsc::Sender<T>>, command: T) {
    match service.map(|service| service.try_send(command)) {
        Some(Ok(())) => {}
        // The command stays out of the log, as it can name a player
        Some(Err(_)) => tracing::warn!("a service is busy or gone; dropped its command"),
        None => tracing::warn!("no service takes this command yet; dropped it"),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::price_check::SearchId;

    #[test]
    fn run_deduplicates_snapshots_and_exits_when_handles_drop() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("build test runtime");

        runtime.block_on(async {
            let (mut handle, core_channels) = channels(Game::Poe1);
            let task = tokio::spawn(run(core_channels));

            assert_eq!(
                *handle.snapshot.borrow_and_update(),
                AppSnapshot { game: Game::Poe1 }
            );

            handle
                .commands
                .send(Command::SelectGame(Game::Poe2))
                .await
                .expect("send game switch");
            tokio::time::timeout(Duration::from_secs(1), handle.snapshot.changed())
                .await
                .expect("snapshot update within timeout")
                .expect("snapshot sender alive");
            assert_eq!(
                *handle.snapshot.borrow_and_update(),
                AppSnapshot { game: Game::Poe2 }
            );

            // Sending the active game again must not emit a redundant watch update
            handle
                .commands
                .send(Command::SelectGame(Game::Poe2))
                .await
                .expect("send duplicate game");
            tokio::task::yield_now().await;
            assert!(!handle.snapshot.has_changed().expect("watch sender alive"));

            drop(handle);
            tokio::time::timeout(Duration::from_secs(1), task)
                .await
                .expect("core task exits within timeout")
                .expect("core task finishes cleanly");
        });
    }

    #[test]
    fn one_command_reaches_its_service_once() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("build test runtime");
        runtime.block_on(async {
            let (handle, mut core_channels) = channels(Game::Poe1);
            let (game, mut actions) = mpsc::channel(4);
            core_channels.services.game = Some(game);
            let whisper = Whisper::new("@Someone Hi").expect("a direct message");
            let action = GameAction::Whisper(whisper);
            for command in [
                Command::Game(action.clone()),
                // No service takes this one, so it is dropped
                Command::Prices(Request::More(SearchId(1))),
            ] {
                handle.commands.send(command).await.expect("core is alive");
            }
            drop(handle);
            run(core_channels).await;
            assert_eq!(actions.recv().await, Some(action));
            assert_eq!(actions.recv().await, None);
        });
    }
}
