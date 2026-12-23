//! The iced program behind the regular-window host
//!
//! After every message that can change where the window is, the host asks
//! the UI for its surfaces, applies only the differences to its windows and
//! recollects interactive regions, which are logged when they change.
//! Nothing polls: the host wakes for core snapshots, price checks, loot
//! filter changes, search strings, past checks, shutdown, window events and, while a
//! listing age or countdown shows, the moment it next reads differently.
use iced::{Element, Subscription, Task, clipboard, widget::operation, window};
use sift_core::{
    AppSnapshot, Command, CoreHandle, filter_editor::FilterState, history::HistoryState,
    price_check::PriceCheckState, regex::RegexState,
};
use sift_shell::{Surfaces, open_link};
use sift_ui::{Effect, OVERLAY, SiftTheme, Ui, regions::RegionMap, tabs::reveal};
use tokio::sync::{mpsc::error::TrySendError, watch};

use crate::regular_window::{
    streams::{
        Deadline, FILTER_SUBSCRIPTION_ID, HISTORY_SUBSCRIPTION_ID, PRICE_CHECK_SUBSCRIPTION_ID,
        REGEX_SUBSCRIPTION_ID, SHUTDOWN_SUBSCRIPTION_ID, SNAPSHOT_SUBSCRIPTION_ID, WatchSource,
        deadline_stream, shutdown_stream, watched,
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
        ui.price_check(&core.price_check.borrow_and_update(), now);
        ui.filter(&core.filter.borrow_and_update(), now);
        ui.regex(&core.regex.borrow_and_update());
        ui.history(&core.history.borrow_and_update(), now);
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
        match message {
            Message::SnapshotChanged(snapshot) => {
                self.ui.select_game(snapshot.game);
                Task::none()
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
            Message::Ui(message) => {
                let response = self.ui.update(message, self.core.clock.now());
                let effect = response
                    .effect
                    .map_or_else(Task::none, |effect| self.run_effect(effect));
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

    /// Does what one user action asks for, once
    fn run_effect(&self, effect: Effect) -> Task<Message> {
        match effect {
            Effect::Command(command) => return self.send(command),
            Effect::OpenLink(url) => {
                if let Err(error) = open_link(&url) {
                    tracing::warn!(%error, "could not open the browser");
                }
            }
            Effect::Reveal => return reveal(),
            Effect::Copy(text) => return clipboard::write(text),
            Effect::Focus(id) => return operation::focus(id),
        }
        Task::none()
    }

    /// Hand `command` to the core
    ///
    /// A busy core drops it, because a click that took effect much later
    /// would surprise the user. The regex tab waits for the string of its
    /// newest selection, so its commands wait for room instead. Filter
    /// requests have a queue of their own, which always has room.
    fn send(&self, command: Command) -> Task<Message> {
        if let Command::Filter(request) = command {
            if self.core.filter_requests.push(request).is_err() {
                tracing::warn!("the core is gone; dropped a filter request");
            }
            return Task::none();
        }
        match self.core.commands.try_send(command) {
            Ok(()) => {}
            Err(TrySendError::Full(command @ Command::Regex(_))) => {
                let commands = self.core.commands.clone();
                return Task::future(async move { commands.send(command).await }).discard();
            }
            Err(_) => tracing::warn!("the core is busy or gone; dropped a command"),
        }
        Task::none()
    }

    fn close_requested(&self, window: window::Id) -> Task<Message> {
        match self.windows.surface(window) {
            Some(OVERLAY) => iced::exit(),
            Some(_) | None => Task::none(),
        }
    }

    fn refresh(&mut self) -> Task<Message> {
        self.sync()
            .chain(sift_ui::regions::collect().map(Message::Regions))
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

    pub(super) fn subscription(&self) -> Subscription<Message> {
        let core = &self.core;
        let snapshots = watched(SNAPSHOT_SUBSCRIPTION_ID, &core.snapshot);
        let price_checks = watched(PRICE_CHECK_SUBSCRIPTION_ID, &core.price_check);
        let filters = watched(FILTER_SUBSCRIPTION_ID, &core.filter);
        let regex = watched(REGEX_SUBSCRIPTION_ID, &core.regex);
        let history = watched(HISTORY_SUBSCRIPTION_ID, &core.history);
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
    use std::{iter, sync::Arc};

    use sift_core::{
        UnixClock, channels,
        filter_editor::{self, FilterAction, FilterRequest},
        history::{Checks, EntryId, PastCheck},
        price_check::{CheckId, Failure, GameData, PriceCheck, Prices, SearchId},
        pricing::WallClock,
        regex,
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
    fn a_busy_core_gets_the_newest_selection_later_but_no_late_clicks() {
        let (core, _channels) = channels(Game::Poe1);
        let (_shutdown_tx, shutdown) = watch::channel(false);
        let host = Host::boot(core, shutdown, true).0;
        let click = || Command::SelectGame(Game::Poe2);
        while host.core.commands.try_send(click()).is_ok() {}
        assert_eq!(host.send(click()).units(), 0, "dropped");
        let change = regex::Request::Delete {
            id: regex::ChangeId(1),
            game: Game::Poe1,
            name: "Juicy".to_owned(),
        };
        assert_eq!(host.send(Command::Regex(change)).units(), 1, "waits");
    }

    #[test]
    fn a_busy_core_gets_every_filter_request_in_order() {
        let (core, mut channels) = channels(Game::Poe1);
        let (requests, mut inbox) = filter_editor::requests();
        channels.services.filter = Some(requests);
        let (_shutdown_tx, shutdown) = watch::channel(false);
        let host = Host::boot(core, shutdown, true).0;
        let click = || Command::SelectGame(Game::Poe2);
        while host.core.commands.try_send(click()).is_ok() {}
        // More than the core's queue holds
        let sent: Vec<_> = iter::repeat_n([FilterAction::Undo, FilterAction::Save], 20)
            .flatten()
            .collect();
        for action in sent.clone() {
            let game = Game::Poe1;
            let request = Command::Filter(FilterRequest { game, action });
            assert_eq!(host.send(request).units(), 0, "nothing waits");
        }
        drop(host);
        let received = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("build test runtime")
            .block_on(async {
                sift_core::run(channels).await;
                let mut received = Vec::new();
                while let Some(request) = inbox.recv().await {
                    received.push(request.action);
                }
                received
            });
        assert_eq!(received, sent);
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
