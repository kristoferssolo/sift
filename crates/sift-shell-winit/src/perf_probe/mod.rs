//! Opt-in performance telemetry probes driven by `sift-perf-harness`
//!
//! Runs on the same `iced::daemon` and application-owned `SharedTokioExecutor`
//! as [`RegularWindow::run`](sift_shell::Shell::run) so measurements exercise
//! the real shared-runtime host rather than a second Tokio runtime

mod draw_counter;

use std::{
    fmt::Write as _,
    io::{self, Write as _},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use iced::{Element, Subscription, Task, Theme, window};
use sift_core::{AppSnapshot, CoreHandle};
use tokio::sync::watch;

use crate::{
    Message, RegularWindow, SHUTDOWN_SUBSCRIPTION_ID, SNAPSHOT_SUBSCRIPTION_ID, WatchSource,
    executor::{SharedTokioExecutor, install_runtime},
    perf_probe::draw_counter::DrawCounter,
    shutdown_stream, snapshot_stream,
};

/// Opt-in telemetry probe modes driven by `sift-perf-harness`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerfProbe {
    /// Runs the standard static window and passively logs draw and view counts
    Idle,
    /// Subscribes to `window::frames()` for `sample_frames` intervals, logs them, and exits
    Frames { sample_frames: usize },
}

impl RegularWindow {
    /// Runs the winit host on the shared Tokio runtime with opt-in performance telemetry
    ///
    /// # Errors
    ///
    /// Returns any runtime error emitted by the iced daemon loop
    pub fn run_with_perf_probe(self, probe: PerfProbe) -> iced::Result {
        let Self {
            core,
            runtime,
            shutdown,
            open_window,
        } = self;

        let _scope = install_runtime(runtime);

        iced::daemon(
            move || {
                let mut core = core.clone();
                let snapshot = *core.snapshot.borrow_and_update();
                let state =
                    ProbeDaemonState::new(core, snapshot, shutdown.clone(), open_window, probe);
                let task = if open_window {
                    let (_id, open) = window::open(window::Settings::default());
                    open.discard()
                } else {
                    Task::none()
                };
                (state, task)
            },
            ProbeDaemonState::update,
            ProbeDaemonState::view,
        )
        .title("Sift")
        .theme(Theme::Dark)
        .subscription(ProbeDaemonState::subscription)
        .executor::<SharedTokioExecutor>()
        .run()
    }
}

fn emit_perf_line(line: &str) {
    let mut stdout = io::stdout().lock();
    let _ = writeln!(stdout, "{line}");
    let _ = stdout.flush();
}

fn emit_draw_marker(seq: u64, elapsed_us: u128) {
    emit_perf_line(&format!("SIFT_PERF draw seq={seq} elapsed_us={elapsed_us}"));
}

enum ProbeKindState {
    Idle {
        view_calls: AtomicU64,
        draw_calls: Arc<AtomicU64>,
    },
    Frames {
        last_frame: Option<Instant>,
        deltas_us: Vec<u64>,
        target_samples: usize,
        finished: bool,
    },
}

#[derive(Clone, Copy, Debug)]
enum ProbeMessage {
    Host(Message),
    Frame(Instant),
}

struct ProbeDaemonState {
    core: CoreHandle,
    snapshot: AppSnapshot,
    shutdown: watch::Receiver<bool>,
    exit_on_close: bool,
    start: Instant,
    kind: ProbeKindState,
}

impl ProbeDaemonState {
    fn new(
        core: CoreHandle,
        snapshot: AppSnapshot,
        shutdown: watch::Receiver<bool>,
        exit_on_close: bool,
        probe: PerfProbe,
    ) -> Self {
        let kind = match probe {
            PerfProbe::Idle => ProbeKindState::Idle {
                view_calls: AtomicU64::new(0),
                draw_calls: Arc::new(AtomicU64::new(0)),
            },
            PerfProbe::Frames { sample_frames } => ProbeKindState::Frames {
                last_frame: None,
                deltas_us: Vec::with_capacity(sample_frames),
                target_samples: sample_frames,
                finished: false,
            },
        };
        Self {
            core,
            snapshot,
            shutdown,
            exit_on_close,
            start: Instant::now(),
            kind,
        }
    }

    fn update(&mut self, message: ProbeMessage) -> Task<ProbeMessage> {
        match message {
            ProbeMessage::Host(Message::SnapshotChanged(snapshot)) => {
                self.snapshot = snapshot;
                Task::none()
            }
            ProbeMessage::Host(Message::WindowClosed) if self.exit_on_close => iced::exit(),
            ProbeMessage::Host(Message::WindowClosed | Message::Ui) => Task::none(),
            ProbeMessage::Host(Message::Shutdown) => iced::exit(),
            ProbeMessage::Frame(now) => self.record_frame(now),
        }
    }

    fn record_frame(&mut self, now: Instant) -> Task<ProbeMessage> {
        let ProbeKindState::Frames {
            last_frame,
            deltas_us,
            target_samples,
            finished,
        } = &mut self.kind
        else {
            return Task::none();
        };
        if *finished {
            return Task::none();
        }
        if let Some(previous) = *last_frame {
            let delta = now.saturating_duration_since(previous).as_micros();
            let delta_us = u64::try_from(delta).unwrap_or(u64::MAX);
            deltas_us.push(delta_us);
        } else {
            let elapsed_us = self.start.elapsed().as_micros();
            emit_perf_line(&format!("SIFT_PERF first_frame_us={elapsed_us}"));
        }
        *last_frame = Some(now);
        if deltas_us.len() >= *target_samples {
            *finished = true;
            let mut line = String::from("SIFT_PERF frames_us=");
            for (index, delta) in deltas_us.iter().enumerate() {
                if index > 0 {
                    line.push(',');
                }
                let _ = write!(line, "{delta}");
            }
            emit_perf_line(&line);
            return iced::exit();
        }
        Task::none()
    }

    fn view(&self, _window: window::Id) -> Element<'_, ProbeMessage> {
        let content = sift_ui::view(&self.snapshot).map(|()| ProbeMessage::Host(Message::Ui));
        match &self.kind {
            ProbeKindState::Idle {
                view_calls,
                draw_calls,
            } => {
                let seq = view_calls.fetch_add(1, Ordering::Relaxed).saturating_add(1);
                let elapsed_us = self.start.elapsed().as_micros();
                emit_perf_line(&format!("SIFT_PERF view seq={seq} elapsed_us={elapsed_us}"));
                Element::new(DrawCounter::new(
                    content,
                    self.start,
                    Arc::clone(draw_calls),
                    emit_draw_marker,
                ))
            }
            ProbeKindState::Frames { .. } => content,
        }
    }

    fn subscription(&self) -> Subscription<ProbeMessage> {
        let snapshots = Subscription::run_with(
            WatchSource {
                id: SNAPSHOT_SUBSCRIPTION_ID,
                rx: self.core.snapshot.clone(),
            },
            snapshot_stream,
        )
        .map(ProbeMessage::Host);
        let shutdown = Subscription::run_with(
            WatchSource {
                id: SHUTDOWN_SUBSCRIPTION_ID,
                rx: self.shutdown.clone(),
            },
            shutdown_stream,
        )
        .map(ProbeMessage::Host);
        let close = if self.exit_on_close {
            window::close_events().map(|_| ProbeMessage::Host(Message::WindowClosed))
        } else {
            Subscription::none()
        };
        let frames = match self.kind {
            ProbeKindState::Frames {
                finished: false, ..
            } => window::frames().map(ProbeMessage::Frame),
            ProbeKindState::Idle { .. } | ProbeKindState::Frames { finished: true, .. } => {
                Subscription::none()
            }
        };

        Subscription::batch([snapshots, shutdown, close, frames])
    }
}
