//! The iced program behind the regular-window host
//!
//! After every message the host asks the UI for its surfaces, applies only
//! the differences to its windows and recollects interactive regions, which
//! are logged when they change. Nothing polls: the host wakes for core
//! snapshots, shutdown, window events and, only while a transition runs,
//! frames.
use iced::{Element, Subscription, Task, time::Instant, window};
use sift_core::{AppSnapshot, CoreHandle};
use sift_shell::Surfaces;
use sift_ui::{OVERLAY, Ui, regions::RegionMap};
use tokio::sync::watch;

use crate::regular_window::{
    streams::{
        SHUTDOWN_SUBSCRIPTION_ID, SNAPSHOT_SUBSCRIPTION_ID, WatchSource, shutdown_stream,
        snapshot_stream,
    },
    windows::Windows,
};

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Message {
    SnapshotChanged(AppSnapshot),
    Ui(sift_ui::Message),
    /// A frame while a transition runs
    Frame(Instant),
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
    now: Instant,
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
        Self {
            core,
            snapshot,
            shutdown,
            present,
            ui: Ui::new(snapshot),
            now: Instant::now(),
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
                self.refresh(Instant::now())
            }
            Message::Ui(message) => {
                let now = Instant::now();
                self.ui.update(message, now);
                self.refresh(now)
            }
            Message::Frame(now) => self.refresh(now),
            Message::WindowLayout => self.refresh(Instant::now()),
            Message::Regions(regions) => {
                self.surfaces.set_regions(&regions, &mut self.windows);
                self.windows.take_tasks()
            }
            Message::CloseRequested(window) => self.close_requested(window),
            Message::Shutdown => iced::exit(),
        }
    }

    fn close_requested(&mut self, window: window::Id) -> Task<Message> {
        match self.windows.surface(window) {
            Some(OVERLAY) => iced::exit(),
            Some(_) => self.update(Message::Ui(sift_ui::Message::ClosePanel)),
            None => Task::none(),
        }
    }

    fn refresh(&mut self, now: Instant) -> Task<Message> {
        self.now = now;
        self.sync()
            .chain(sift_ui::regions::collect().map(Message::Regions))
    }

    /// Applies the surfaces the UI wants now and returns the window
    /// operations for what changed
    fn sync(&mut self) -> Task<Message> {
        if !self.present {
            return Task::none();
        }
        self.surfaces
            .apply(self.ui.surfaces(self.now), &mut self.windows);
        self.windows.take_tasks()
    }

    pub(super) fn view(&self, window: window::Id) -> Element<'_, Message> {
        self.windows.surface(window).map_or_else(
            || iced::widget::space().into(),
            |surface| {
                self.ui
                    .view(self.snapshot, surface, self.now)
                    .map(Message::Ui)
            },
        )
    }

    pub(super) fn subscription(&self) -> Subscription<Message> {
        let snapshots = Subscription::run_with(
            WatchSource {
                id: SNAPSHOT_SUBSCRIPTION_ID,
                rx: self.core.snapshot.clone(),
            },
            snapshot_stream,
        )
        .map(Message::SnapshotChanged);
        let shutdown = Subscription::run_with(
            WatchSource {
                id: SHUTDOWN_SUBSCRIPTION_ID,
                rx: self.shutdown.clone(),
            },
            shutdown_stream,
        )
        .map(|()| Message::Shutdown);
        let frames = if self.ui.is_animating(self.now) {
            window::frames().map(Message::Frame)
        } else {
            Subscription::none()
        };
        Subscription::batch([
            snapshots,
            shutdown,
            window::close_requests().map(Message::CloseRequested),
            window::open_events().map(|_| Message::WindowLayout),
            window::resize_events().map(|_| Message::WindowLayout),
            frames,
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
}

#[cfg(test)]
mod tests {
    use sift_core::channels;
    use sift_game::Game;
    use sift_platform_api::{SurfaceId, SurfaceRect};
    use sift_ui::PANEL;

    use super::*;

    fn host(present: bool) -> Host {
        let (core, _channels) = channels(Game::Poe1);
        let (_shutdown_tx, shutdown) = watch::channel(false);
        Host::boot(core, shutdown, present).0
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
    fn boot_opens_the_overlay_and_a_hidden_panel() {
        let host = host(true);
        let overlay = host.surfaces().spec(OVERLAY).expect("overlay is live");
        let panel = host.surfaces().spec(PANEL).expect("panel is live");
        assert!(overlay.visible);
        assert!(!panel.visible);
    }

    #[test]
    fn a_daemon_host_presents_nothing() {
        let mut host = host(false);
        drop(host.update(Message::Ui(sift_ui::Message::TogglePanel)));
        assert!(host.surfaces().is_empty());
    }

    #[test]
    fn toggling_the_panel_shows_it() {
        let mut host = host(true);
        drop(host.update(Message::Ui(sift_ui::Message::TogglePanel)));
        let panel = host.surfaces().spec(PANEL).expect("panel is live");
        assert!(panel.visible);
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
