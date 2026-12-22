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

use iced::{Element, Subscription, Task, window};
use sift_ui::SiftTheme;

use crate::{
    executor::{SharedTokioExecutor, install_runtime},
    regular_window::{
        RegularWindow,
        host::{Host, Message},
        perf_probe::draw_counter::DrawCounter,
    },
};

/// Opt-in telemetry probe modes driven by `sift-perf-harness`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerfProbe {
    /// Runs the standard static surfaces and passively logs draw and view counts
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
            present,
        } = self;

        let _scope = install_runtime(runtime);

        sift_ui::FONTS
            .into_iter()
            .fold(
                iced::daemon(
                    move || {
                        let (host, task) = Host::boot(core.clone(), shutdown.clone(), present);
                        (
                            ProbeDaemonState::new(host, probe),
                            task.map(ProbeMessage::Host),
                        )
                    },
                    ProbeDaemonState::update,
                    ProbeDaemonState::view,
                ),
                iced::Daemon::font,
            )
            .title("Sift")
            .theme(ProbeDaemonState::theme)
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

#[derive(Clone, Debug)]
enum ProbeMessage {
    Host(Message),
    Frame(Instant),
}

struct ProbeDaemonState {
    host: Host,
    start: Instant,
    kind: ProbeKindState,
}

impl ProbeDaemonState {
    fn new(host: Host, probe: PerfProbe) -> Self {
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
            host,
            start: Instant::now(),
            kind,
        }
    }

    fn update(&mut self, message: ProbeMessage) -> Task<ProbeMessage> {
        match message {
            ProbeMessage::Host(message) => self.host.update(message).map(ProbeMessage::Host),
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

    const fn theme(&self, window: window::Id) -> SiftTheme {
        self.host.theme(window)
    }

    fn view(&self, window: window::Id) -> Element<'_, ProbeMessage, SiftTheme> {
        let content = self.host.view(window).map(ProbeMessage::Host);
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
        let host = self.host.subscription().map(ProbeMessage::Host);
        let frames = match self.kind {
            ProbeKindState::Frames {
                finished: false, ..
            } => window::frames().map(ProbeMessage::Frame),
            ProbeKindState::Idle { .. } | ProbeKindState::Frames { finished: true, .. } => {
                Subscription::none()
            }
        };

        Subscription::batch([host, frames])
    }
}
