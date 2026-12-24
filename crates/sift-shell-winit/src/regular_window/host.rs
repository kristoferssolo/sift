//! The iced program behind the regular-window host
//!
//! After every message that can change where the window is, the host asks
//! the UI for its surfaces, applies only the differences to its windows and
//! recollects interactive regions, which are logged when they change.
//! Nothing polls: the host wakes for core snapshots, price checks, loot
//! filter changes, search strings, past checks, economy audits, settings,
//! shutdown, window events and, while a listing age or countdown shows, the
//! moment it next reads differently.
use iced::{Element, Subscription, Task, window};
use sift_core::{
    AppSnapshot, CoreHandle, audit::AuditState, filter_editor::FilterState, history::HistoryState,
    price_check::PriceCheckState, regex::RegexState, settings::SettingsState,
};
use sift_shell::Surfaces;
use sift_ui::{OVERLAY, SiftTheme, Ui, regions::RegionMap};
use tokio::sync::watch;

use crate::regular_window::{
    effects,
    streams::{
        AUDIT_SUBSCRIPTION_ID, Deadline, FILTER_SUBSCRIPTION_ID, HISTORY_SUBSCRIPTION_ID,
        PRICE_CHECK_SUBSCRIPTION_ID, REGEX_SUBSCRIPTION_ID, SETTINGS_SUBSCRIPTION_ID,
        SHUTDOWN_SUBSCRIPTION_ID, SNAPSHOT_SUBSCRIPTION_ID, WatchSource, deadline_stream,
        shutdown_stream, watched,
    },
    windows::Windows,
};

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Message {
    SnapshotChanged(AppSnapshot),
    PriceCheck(PriceCheckState),
    Filter(FilterState),
    Regex(RegexState),
    History(HistoryState),
    Audit(AuditState),
    Settings(SettingsState),
    Ui(sift_ui::Message),
    /// A shown age or countdown is due to change
    Tick,
    /// A window opened or was resized, so its layout changed
    WindowLayout,
    /// Interactive regions collected after a layout change
    Regions(RegionMap),
    CloseRequested(window::Id),
    Shutdown,
}

pub(super) struct Host {
    core: CoreHandle,
    shutdown: watch::Receiver<bool>,
    /// Whether the host presents surfaces; a daemon host stays windowless
    present: bool,
    ui: Ui,
    surfaces: Surfaces,
    windows: Windows<Message>,
}

impl Host {
    pub(super) fn new(
        mut core: CoreHandle,
        shutdown: watch::Receiver<bool>,
        present: bool,
    ) -> Self {
        let snapshot = *core.snapshot.borrow_and_update();
        let now = core.clock.now();
        let mut ui = Ui::new(snapshot.game, now);
        ui.settings(&core.settings.borrow_and_update());
        ui.price_check(&core.price_check.borrow_and_update(), now);
        ui.filter(&core.filter.borrow_and_update(), now);
        ui.regex(&core.regex.borrow_and_update());
        ui.history(&core.history.borrow_and_update(), now);
        ui.audit(&core.audit.borrow_and_update(), now);
        Self {
            core,
            shutdown,
            present,
            ui,
            surfaces: Surfaces::default(),
            windows: Windows::default(),
        }
    }

    /// The host and the task that opens its first surfaces
    pub(super) fn boot(
        core: CoreHandle,
        shutdown: watch::Receiver<bool>,
        present: bool,
    ) -> (Self, Task<Message>) {
        let mut host = Self::new(core, shutdown, present);
        let task = host.sync();
        (host, task)
    }

    pub(super) fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.handle(message);
        self.show_audit();
        task
    }

    /// Tell the core which audit is on screen, as it works only for that one
    fn show_audit(&self) {
        let shown = self.ui.audit_shown();
        self.core.audit_shown.send_if_modified(|known| {
            let changed = *known != shown;
            *known = shown;
            changed
        });
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SnapshotChanged(snapshot) => {
                // Another game's window can have another size and place
                if self.ui.select_game(snapshot.game) {
                    self.refresh()
                } else {
                    Task::none()
                }
            }
            Message::PriceCheck(state) => {
                if self.ui.price_check(&state, self.core.clock.now()) {
                    self.refresh()
                } else {
                    Task::none()
                }
            }
            Message::Filter(state) => {
                self.ui.filter(&state, self.core.clock.now());
                Task::none()
            }
            // The window keeps its size, so its regions stay as they are
            Message::Regex(state) => {
                self.ui.regex(&state);
                Task::none()
            }
            Message::History(state) => {
                self.ui.history(&state, self.core.clock.now());
                Task::none()
            }
            Message::Audit(state) => {
                self.ui.audit(&state, self.core.clock.now());
                Task::none()
            }
            Message::Settings(state) => {
                if self.ui.settings(&state) {
                    self.refresh()
                } else {
                    Task::none()
                }
            }
            Message::Ui(message) => {
                let response = self.ui.update(message, self.core.clock.now());
                let effect = response
                    .effect
                    .map_or_else(Task::none, |effect| effects::run(&self.core, effect));
                if response.reshaped {
                    self.refresh().chain(effect)
                } else {
                    effect
                }
            }
            Message::Tick => {
                self.ui.tick(self.core.clock.now());
                Task::none()
            }
            Message::WindowLayout => self.refresh(),
            Message::Regions(regions) => {
                self.surfaces.set_regions(&regions, &mut self.windows);
                self.windows.take_tasks()
            }
            Message::CloseRequested(window) => self.close_requested(window),
            Message::Shutdown => iced::exit(),
        }
    }

    fn close_requested(&self, window: window::Id) -> Task<Message> {
        match self.windows.surface(window) {
            Some(OVERLAY) => iced::exit(),
            Some(_) | None => Task::none(),
        }
    }

    fn refresh(&mut self) -> Task<Message> {
        self.sync()
            .chain(self.ui.collect_regions().map(Message::Regions))
    }

    /// Applies the surfaces the UI wants now and returns the window
    /// operations for what changed
    fn sync(&mut self) -> Task<Message> {
        if !self.present {
            return Task::none();
        }
        self.surfaces.apply(self.ui.surfaces(), &mut self.windows);
        self.windows.take_tasks()
    }

    pub(super) fn view(&self, window: window::Id) -> Element<'_, Message, SiftTheme> {
        self.windows.surface(window).map_or_else(
            || iced::widget::space().into(),
            |surface| self.ui.view(surface).map(Message::Ui),
        )
    }

    /// Every window follows the selected game
    pub(super) const fn theme(&self, _window: window::Id) -> SiftTheme {
        self.ui.theme()
    }

    /// Every window shows at the size the user chose for the selected game
    pub(super) fn scale_factor(&self, _window: window::Id) -> f32 {
        self.ui.scale()
    }

    pub(super) fn subscription(&self) -> Subscription<Message> {
        let core = &self.core;
        let snapshots = watched(SNAPSHOT_SUBSCRIPTION_ID, &core.snapshot);
        let price_checks = watched(PRICE_CHECK_SUBSCRIPTION_ID, &core.price_check);
        let filters = watched(FILTER_SUBSCRIPTION_ID, &core.filter);
        let regex = watched(REGEX_SUBSCRIPTION_ID, &core.regex);
        let history = watched(HISTORY_SUBSCRIPTION_ID, &core.history);
        let audits = watched(AUDIT_SUBSCRIPTION_ID, &core.audit);
        let settings = watched(SETTINGS_SUBSCRIPTION_ID, &core.settings);
        let shutdown = Subscription::run_with(
            WatchSource {
                id: SHUTDOWN_SUBSCRIPTION_ID,
                rx: self.shutdown.clone(),
            },
            shutdown_stream,
        )
        .map(|()| Message::Shutdown);
        let tick = self.next_tick().map_or_else(Subscription::none, |at| {
            let clock = self.core.clock.clone();
            Subscription::run_with(Deadline { at, clock }, deadline_stream).map(|()| Message::Tick)
        });
        Subscription::batch([
            snapshots.map(Message::SnapshotChanged),
            price_checks.map(Message::PriceCheck),
            filters.map(Message::Filter),
            regex.map(Message::Regex),
            history.map(Message::History),
            audits.map(Message::Audit),
            settings.map(Message::Settings),
            shutdown,
            tick,
            window::close_requests().map(Message::CloseRequested),
            window::open_events().map(|_| Message::WindowLayout),
            window::resize_events().map(|_| Message::WindowLayout),
        ])
    }

    /// When the view next changes by itself; never without a window
    fn next_tick(&self) -> Option<u64> {
        self.present.then(|| self.ui.next_tick()).flatten()
    }

    #[cfg(test)]
    pub(super) const fn surfaces(&self) -> &Surfaces {
        &self.surfaces
    }

    #[cfg(test)]
    pub(super) const fn ui(&self) -> &Ui {
        &self.ui
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sift_core::{
        Command, UnixClock, channels,
        history::{Checks, EntryId, PastCheck},
        price_check::{CheckId, Failure, GameData, PriceCheck, Prices, SearchId, SearchTerms},
        pricing::WallClock,
        settings::{GamePreferences, GameState},
    };
    use sift_game::{Game, LeagueId};
    use sift_platform_api::{KeyboardMode, SurfaceId, SurfaceRect};
    use sift_ui::tabs::Tab;

    use super::*;

    const RING: &str = include_str!("../../../sift-item/tests/fixtures/poe1/rare-ring-basic.txt");

    fn host(present: bool) -> Host {
        let (core, _channels) = channels(Game::Poe1);
        let (_shutdown_tx, shutdown) = watch::channel(false);
        Host::boot(core, shutdown, present).0
    }

    fn check(prices: Prices) -> PriceCheckState {
        let data = GameData::baseline(Game::Poe1).expect("embedded baseline");
        let card = data.prepare(RING).expect("a ring");
        PriceCheckState::Active(Arc::new(PriceCheck {
            id: CheckId(1),
            league: LeagueId("Standard".to_owned()),
            terms: SearchTerms::from(&GamePreferences::default()),
            searched: card.query.clone(),
            card,
            estimate: None,
            reopened: None,
            search: SearchId(1),
            prices,
        }))
    }

    struct FixedClock;

    impl WallClock for FixedClock {
        fn unix_now(&self) -> u64 {
            100
        }
    }

    const fn rect(width: u32) -> SurfaceRect {
        SurfaceRect {
            x: 24,
            y: 24,
            width,
            height: 40,
        }
    }

    #[test]
    fn boot_opens_a_blank_overlay_that_takes_no_keys() {
        let host = host(true);
        let overlay = host.surfaces().spec(OVERLAY).expect("overlay is live");
        assert!(overlay.visible);
        assert_eq!(overlay.keyboard, KeyboardMode::None);
        assert!(!host.ui().is_open());
    }

    #[test]
    fn a_daemon_host_presents_nothing() {
        let mut host = host(false);
        drop(host.update(Message::PriceCheck(check(Prices::Loading))));
        assert!(host.surfaces().is_empty());
    }

    #[test]
    fn a_price_check_shows_the_card_on_the_overlay() {
        let mut host = host(true);
        drop(host.update(Message::PriceCheck(check(Prices::Loading))));
        assert!(host.ui().is_open());
        let overlay = host.surfaces().spec(OVERLAY).expect("overlay is live");
        assert_eq!(overlay.keyboard, KeyboardMode::OnDemand);

        drop(host.update(Message::Ui(sift_ui::Message::Close)));
        assert!(!host.ui().is_open());
        let overlay = host.surfaces().spec(OVERLAY).expect("overlay stays");
        assert!(
            overlay.visible,
            "dismissal blanks the overlay, never closes it"
        );
        assert_eq!(overlay.keyboard, KeyboardMode::None);
    }

    #[test]
    fn a_check_published_before_boot_shows_at_once() {
        let (core, channels) = channels(Game::Poe1);
        channels.price_check.send_replace(check(Prices::Loading));
        let (_shutdown_tx, shutdown) = watch::channel(false);
        let (host, _) = Host::boot(core, shutdown, true);
        assert!(host.ui().is_open());
    }

    #[test]
    fn past_checks_published_before_boot_show_in_their_tab() {
        let (mut core, channels) = channels(Game::Poe1);
        core.clock = UnixClock::new(FixedClock);
        channels.price_check.send_replace(check(Prices::Loading));
        let past = PastCheck {
            id: EntryId(1),
            name: "Rapture Loop".to_owned(),
            base: None,
            price: None,
            at: 0,
            utc_offset: 0,
            unreadable: false,
        };
        channels
            .history
            .send_modify(|state| state.set_checks(Game::Poe1, Checks::Ready([past].into())));
        let (_shutdown_tx, shutdown) = watch::channel(false);
        let (mut host, _) = Host::boot(core, shutdown, true);
        let open = sift_ui::Message::Open(Tab::History);
        drop(host.update(Message::Ui(open)));
        assert_eq!(host.next_tick(), Some(160), "its age counts");
        drop(host.update(Message::History(HistoryState::default())));
        assert_eq!(host.next_tick(), None);
    }

    #[test]
    fn collected_regions_are_recorded_per_surface() {
        let mut host = host(true);
        let regions = RegionMap::from([(OVERLAY, vec![rect(180)]), (SurfaceId(9), vec![rect(1)])]);
        drop(host.update(Message::Regions(regions)));
        assert_eq!(
            host.surfaces().region(OVERLAY),
            Some([rect(180)].as_slice())
        );
        assert_eq!(host.surfaces().region(SurfaceId(9)), None);
    }

    #[test]
    fn snapshot_changes_reach_the_view_state() {
        let mut host = host(true);
        drop(host.update(Message::SnapshotChanged(AppSnapshot { game: Game::Poe2 })));
        assert_eq!(host.ui().theme().game(), Game::Poe2);
    }

    #[test]
    fn a_command_reaches_the_core_once() {
        let (core, mut channels) = channels(Game::Poe1);
        let (_shutdown_tx, shutdown) = watch::channel(false);
        let mut host = Host::boot(core, shutdown, true).0;
        let select = sift_ui::Message::SelectGame(Game::Poe2);
        drop(host.update(Message::Ui(select)));
        let command = channels.commands.try_recv();
        assert_eq!(command, Ok(Command::SelectGame(Game::Poe2)));
        assert!(channels.commands.try_recv().is_err());
    }

    #[test]
    fn the_core_audits_only_what_is_on_screen() {
        let (core, channels) = channels(Game::Poe1);
        channels.price_check.send_replace(check(Prices::Loading));
        let (_shutdown_tx, shutdown) = watch::channel(false);
        let mut host = Host::boot(core, shutdown, true).0;
        let mut shown = channels.audit_shown;
        for (message, expected) in [
            (sift_ui::Message::Open(Tab::Economy), Some(Game::Poe1)),
            (sift_ui::Message::SelectGame(Game::Poe2), Some(Game::Poe2)),
            (sift_ui::Message::Open(Tab::Filter), None),
            (sift_ui::Message::Open(Tab::Economy), Some(Game::Poe2)),
            (sift_ui::Message::Close, None),
        ] {
            drop(host.update(Message::Ui(message)));
            assert_eq!(*shown.borrow_and_update(), expected);
            drop(host.update(Message::Tick));
            assert!(!shown.has_changed().expect("the host has the sender"));
        }
    }

    #[test]
    fn a_new_size_scales_the_window_of_its_game_only() {
        let mut host = host(true);
        assert!((host.scale_factor(window::Id::unique()) - 1.0).abs() < f32::EPSILON);
        let mut settings = SettingsState::default();
        let chosen = GamePreferences {
            size: 125.into(),
            ..GamePreferences::default()
        };
        let state = GameState {
            chosen,
            ..GameState::default()
        };
        settings.set_game(Game::Poe2, state.clone());
        drop(host.update(Message::Settings(settings.clone())));
        let id = window::Id::unique();
        assert!((host.scale_factor(id) - 1.0).abs() < f32::EPSILON);
        drop(host.update(Message::SnapshotChanged(AppSnapshot { game: Game::Poe2 })));
        assert!((host.scale_factor(id) - 1.25).abs() < f32::EPSILON);

        drop(host.update(Message::PriceCheck(check(Prices::Loading))));
        let calm = host.update(Message::Settings(settings.clone()));
        assert_eq!(calm.units(), 0, "the same size");
        settings.set_game(Game::Poe1, state);
        let other = Message::SnapshotChanged(AppSnapshot { game: Game::Poe2 });
        for reshaping in [Message::Settings(settings), other] {
            assert!(host.update(reshaping).units() > 0, "collects the regions");
        }
    }

    #[test]
    fn only_a_visible_countdown_sets_a_timer() {
        let limited = || check(Prices::Failed(Failure::RateLimited { until: 160 }));
        let host = |present| {
            let (mut core, _channels) = channels(Game::Poe1);
            core.clock = UnixClock::new(FixedClock);
            let (_shutdown_tx, shutdown) = watch::channel(false);
            Host::boot(core, shutdown, present).0
        };
        let mut shown = host(true);
        assert_eq!(shown.next_tick(), None, "nothing shows yet");
        drop(shown.update(Message::PriceCheck(limited())));
        assert_eq!(shown.next_tick(), Some(101));
        drop(shown.update(Message::Ui(sift_ui::Message::Close)));
        assert_eq!(shown.next_tick(), None, "closed");

        let mut daemon = host(false);
        drop(daemon.update(Message::PriceCheck(limited())));
        assert_eq!(daemon.next_tick(), None, "no window");
    }
}
