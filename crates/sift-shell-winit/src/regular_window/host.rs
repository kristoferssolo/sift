//! The iced program behind the regular-window host
//!
//! After every message that changes the view, the host asks the UI for its
//! surfaces, applies only the differences to its windows and recollects
//! interactive regions, which are logged when they change. Nothing polls:
//! the host wakes for core snapshots, price checks, shutdown and window
//! events, and a message that changes nothing redraws nothing.
use iced::{Element, Subscription, Task, window};
use sift_core::{AppSnapshot, CoreHandle, price_check::PriceCheckState};
use sift_shell::Surfaces;
use sift_ui::{OVERLAY, SiftTheme, Ui, regions::RegionMap};
use tokio::sync::watch;

use crate::regular_window::{
    streams::{
        PRICE_CHECK_SUBSCRIPTION_ID, SHUTDOWN_SUBSCRIPTION_ID, SNAPSHOT_SUBSCRIPTION_ID,
        WatchSource, changes, shutdown_stream,
    },
    windows::Windows,
};

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Message {
    SnapshotChanged(AppSnapshot),
    PriceCheck(PriceCheckState),
    Ui(sift_ui::Message),
    /// A window opened or was resized, so its layout changed
    WindowLayout,
    /// Interactive regions collected after a layout change
    Regions(RegionMap),
    CloseRequested(window::Id),
    Shutdown,
}

pub(super) struct Host {
    core: CoreHandle,
    snapshot: AppSnapshot,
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
        let mut ui = Ui::new();
        ui.price_check(&core.price_check.borrow_and_update());
        Self {
            core,
            snapshot,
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
                self.snapshot = snapshot;
                self.refresh()
            }
            Message::PriceCheck(state) => {
                if self.ui.price_check(&state) {
                    self.refresh()
                } else {
                    Task::none()
                }
            }
            Message::Ui(message) => {
                if self.ui.update(&message) {
                    self.refresh()
                } else {
                    Task::none()
                }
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
            |surface| self.ui.view(self.snapshot, surface).map(Message::Ui),
        )
    }

    /// Every window follows the shown card's game
    pub(super) fn theme(&self, _window: window::Id) -> SiftTheme {
        self.ui.theme(self.snapshot)
    }

    pub(super) fn subscription(&self) -> Subscription<Message> {
        let snapshots = Subscription::run_with(
            WatchSource {
                id: SNAPSHOT_SUBSCRIPTION_ID,
                rx: self.core.snapshot.clone(),
            },
            changes,
        )
        .map(Message::SnapshotChanged);
        let price_checks = Subscription::run_with(
            WatchSource {
                id: PRICE_CHECK_SUBSCRIPTION_ID,
                rx: self.core.price_check.clone(),
            },
            changes,
        )
        .map(Message::PriceCheck);
        let shutdown = Subscription::run_with(
            WatchSource {
                id: SHUTDOWN_SUBSCRIPTION_ID,
                rx: self.shutdown.clone(),
            },
            shutdown_stream,
        )
        .map(|()| Message::Shutdown);
        Subscription::batch([
            snapshots,
            price_checks,
            shutdown,
            window::close_requests().map(Message::CloseRequested),
            window::open_events().map(|_| Message::WindowLayout),
            window::resize_events().map(|_| Message::WindowLayout),
        ])
    }

    #[cfg(test)]
    pub(super) const fn snapshot(&self) -> AppSnapshot {
        self.snapshot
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
        channels,
        price_check::{CheckId, GameData, PriceCheck, Prices},
    };
    use sift_game::{Game, LeagueId};
    use sift_platform_api::{KeyboardMode, SurfaceId, SurfaceRect};

    use super::*;

    const RING: &str = include_str!("../../../sift-item/tests/fixtures/poe1/rare-ring-basic.txt");

    fn host(present: bool) -> Host {
        let (core, _channels) = channels(Game::Poe1);
        let (_shutdown_tx, shutdown) = watch::channel(false);
        Host::boot(core, shutdown, present).0
    }

    fn check() -> PriceCheckState {
        let data = GameData::baseline(Game::Poe1).expect("embedded baseline");
        PriceCheckState::Active(Arc::new(PriceCheck {
            id: CheckId(1),
            league: LeagueId("Standard".to_owned()),
            card: data.prepare(RING).expect("a ring"),
            prices: Prices::Loading,
        }))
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
        assert!(host.ui().card().is_none());
    }

    #[test]
    fn a_daemon_host_presents_nothing() {
        let mut host = host(false);
        drop(host.update(Message::PriceCheck(check())));
        assert!(host.surfaces().is_empty());
    }

    #[test]
    fn a_price_check_shows_the_card_on_the_overlay() {
        let mut host = host(true);
        drop(host.update(Message::PriceCheck(check())));
        assert!(host.ui().card().is_some());
        let overlay = host.surfaces().spec(OVERLAY).expect("overlay is live");
        assert_eq!(overlay.keyboard, KeyboardMode::OnDemand);

        drop(host.update(Message::Ui(sift_ui::Message::Card(
            sift_ui::CardMessage::Close,
        ))));
        assert!(host.ui().card().is_none());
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
        channels.price_check.send_replace(check());
        let (_shutdown_tx, shutdown) = watch::channel(false);
        let (host, _) = Host::boot(core, shutdown, true);
        assert!(host.ui().card().is_some());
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
        assert_eq!(host.snapshot(), AppSnapshot { game: Game::Poe2 });
    }
}
