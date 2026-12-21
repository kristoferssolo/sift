//! The `replay` backend: plays recorded event fixtures back for tests
mod fixture;

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use sift_platform_api::{
    Backend, Capabilities, ClickThrough, ClipboardAccess, EventSink, GameWindowTracker,
    HotkeyBinding, HotkeyMode, HotkeyService, PlatformError, PlatformEvent, Presentation,
    SharedSink, SinkError, Tracking,
};

pub use crate::backend::replay::fixture::{Fixture, FixtureError, Problem, Step, render};
use crate::{focus_arbiter::FocusArbiter, session::GameSession};

/// Pushes a fixture's events into a sink as virtual time advances
///
/// The fixture plays the role of every adapter at once, including the
/// presentation side's [`PlatformEvent::OverlayFocus`].
pub struct ReplayBackend {
    steps: VecDeque<Step>,
    sink: SharedSink,
    running: bool,
}

impl ReplayBackend {
    #[must_use]
    pub fn new(fixture: Fixture, sink: SharedSink) -> Self {
        Self {
            steps: fixture.steps.into(),
            sink,
            running: false,
        }
    }

    /// The offset of the next event, or `None` once the fixture is done
    #[must_use]
    pub fn next_at(&self) -> Option<Duration> {
        self.steps.front().map(|step| step.at)
    }

    /// Pushes every event due by `elapsed` and returns how many it pushed;
    /// nothing plays until the tracker is started
    ///
    /// # Errors
    ///
    /// Returns the sink's error; the refused event is lost, as it would be
    /// from a live adapter.
    pub fn advance_to(&mut self, elapsed: Duration) -> Result<usize, SinkError> {
        let mut pushed = 0_usize;
        while self.running {
            let Some(step) = self.steps.pop_front_if(|step| step.at <= elapsed) else {
                break;
            };
            self.sink.push(step.event)?;
            pushed = pushed.saturating_add(1);
        }
        Ok(pushed)
    }
}

impl Backend for ReplayBackend {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            presentation: Presentation::RegularWindow,
            click_through: ClickThrough::None,
            tracking: Tracking::Exact,
            hotkeys: HotkeyMode::External,
            clipboard: ClipboardAccess::None,
            clipboard_sequence: false,
            injection: false,
            focus_control: false,
        }
    }
}

impl GameWindowTracker for ReplayBackend {
    fn start(&mut self) -> Result<(), PlatformError> {
        self.running = true;
        Ok(())
    }

    fn stop(&mut self) {
        self.running = false;
    }
}

impl HotkeyService for ReplayBackend {
    /// Replayed presses carry the hotkey ids recorded in the fixture
    fn bind(&mut self, _bindings: &[HotkeyBinding]) -> Result<(), PlatformError> {
        Ok(())
    }
}

/// A core-facing event at its offset from the start of the replay
#[derive(Debug, PartialEq, Eq)]
pub struct Timed {
    pub at: Duration,
    pub event: PlatformEvent,
}

/// Replays `fixture` through a [`GameSession`] in virtual time and returns
/// the core-facing stream
///
/// Events due at the same instant as a blur deadline are delivered before
/// the deadline fires.
///
/// # Errors
///
/// Returns [`SinkError::Closed`] only if the internal sink was poisoned.
pub fn play(fixture: Fixture, arbiter: FocusArbiter) -> Result<Vec<Timed>, SinkError> {
    let sink = Arc::new(Collect::default());
    let mut backend = ReplayBackend::new(fixture, sink.clone());
    backend.running = true;
    let mut session = GameSession::new(arbiter);
    let start = Instant::now();
    let mut timeline = Vec::new();
    let mut out = Vec::new();
    loop {
        let deadline = session
            .deadline()
            .map(|deadline| deadline.saturating_duration_since(start));
        let at = match (backend.next_at(), deadline) {
            (None, None) => break,
            (Some(next), Some(deadline)) if deadline < next => {
                session.poll(at_offset(start, deadline), &mut out);
                deadline
            }
            (Some(next), _) => {
                backend.advance_to(next)?;
                for event in sink.drain()? {
                    session.handle(event, at_offset(start, next), &mut out);
                }
                next
            }
            (None, Some(deadline)) => {
                session.poll(at_offset(start, deadline), &mut out);
                deadline
            }
        };
        timeline.extend(
            std::mem::take(&mut out)
                .into_iter()
                .map(|event| Timed { at, event }),
        );
    }
    Ok(timeline)
}

fn at_offset(start: Instant, offset: Duration) -> Instant {
    // Fixture offsets are milliseconds within a recording; an instant past
    // the platform's range cannot occur
    start.checked_add(offset).unwrap_or(start)
}

/// Collects pushed events for [`play`]
#[derive(Default)]
struct Collect(Mutex<Vec<PlatformEvent>>);

impl Collect {
    fn drain(&self) -> Result<Vec<PlatformEvent>, SinkError> {
        let mut events = self.0.lock().map_err(|_| SinkError::Closed)?;
        Ok(std::mem::take(&mut *events))
    }
}

impl EventSink for Collect {
    fn push(&self, event: PlatformEvent) -> Result<(), SinkError> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(event);
        Ok(())
    }
}
