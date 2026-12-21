//! Waiting for the game's copy, and settling after the outcome
use std::time::Instant;

use crate::capture::{
    flow::{
        Action, CaptureFlow, Input,
        state::{Capture, Freshness, Phase, Request, State, Watch, later},
    },
    outcome::{CaptureOutcome, Failure},
};

impl CaptureFlow {
    pub(super) fn watch(&mut self, mut watch: Watch, input: Input, now: Instant) -> State {
        match input {
            Input::Read(result) => {
                // A read answers for the instant it was requested
                let at = watch.read_at.take().unwrap_or(now);
                match result {
                    Ok(Some(text)) if watch.freshness.accepts_read(&text) => {
                        self.fresh(watch, Some(text.text), at)
                    }
                    _ if at >= watch.until => self.expire(watch, now),
                    _ => {
                        watch.next_poll = self.first_poll(watch.freshness, now);
                        State::Watching(watch)
                    }
                }
            }
            Input::ClipboardChanged { sequence, owner }
                if watch.freshness.accepts_change(sequence, owner) =>
            {
                match watch.freshness {
                    Freshness::Sequence(_) => self.poll_now(watch, now),
                    Freshness::Owner => self.fresh(watch, None, now),
                }
            }
            Input::Timer => match watch.freshness {
                // One last read at the deadline, so a copy that landed between
                // polls still counts
                Freshness::Sequence(_)
                    if now >= watch.until || watch.next_poll.is_some_and(|at| at <= now) =>
                {
                    self.poll_now(watch, now)
                }
                Freshness::Owner if now >= watch.until => self.expire(watch, now),
                Freshness::Sequence(_) | Freshness::Owner => State::Watching(watch),
            },
            Input::Cancel => match watch.phase {
                Phase::Copy => {
                    self.finish(watch.capture.hotkey, CaptureOutcome::Cancelled);
                    self.settle(watch.capture, watch.freshness, watch.until, now)
                }
                // Settling only protects the user's clipboard, so it outlives
                // a cancel
                Phase::Settle => State::Watching(watch),
            },
            Input::ClipboardChanged { .. } | Input::Injected(_) | Input::Written(_) => {
                State::Watching(watch)
            }
        }
    }

    fn poll_now(&mut self, mut watch: Watch, now: Instant) -> State {
        watch.next_poll = None;
        watch.read_at = Some(now);
        self.request(Request::Read, Action::ReadClipboard);
        State::Watching(watch)
    }

    /// A fresh copy arrived at `at`; `text` is set when it was already read
    fn fresh(&mut self, watch: Watch, text: Option<String>, at: Instant) -> State {
        match (watch.phase, text) {
            // Seen after the deadline, such as when the task resumed late: the
            // press timed out, and the late copy is replaced
            (Phase::Copy, text) if at > watch.until => {
                let outcome = CaptureOutcome::Failed(Failure::Timeout);
                self.finish(watch.capture.hotkey, outcome);
                self.late(watch.capture, text.is_some())
            }
            (Phase::Copy, Some(text)) => self.accept(watch.capture, text),
            (Phase::Copy, None) => self.read_game_copy(watch.capture, false),
            (Phase::Settle, text) => self.late(watch.capture, text.is_some()),
        }
    }

    /// Replaces a copy that came too late to report, once a read shows the
    /// clipboard is still the game's: another application may have copied
    /// since the notification. `read` is set when that read already happened
    fn late(&mut self, capture: Capture, read: bool) -> State {
        if read {
            return self.restore(capture.saved);
        }
        self.read_game_copy(capture, true)
    }

    fn expire(&mut self, watch: Watch, now: Instant) -> State {
        match watch.phase {
            Phase::Copy => {
                self.finish(
                    watch.capture.hotkey,
                    CaptureOutcome::Failed(Failure::Timeout),
                );
                self.settle(watch.capture, watch.freshness, watch.until, now)
            }
            Phase::Settle => State::Idle,
        }
    }

    /// Watches until `deadline` plus the settle time for a late copy, when
    /// there is text to put back over it
    pub(super) fn settle(
        &self,
        capture: Capture,
        freshness: Freshness,
        deadline: Instant,
        now: Instant,
    ) -> State {
        if !self.config.restore || capture.saved.is_none() {
            return State::Idle;
        }
        State::Watching(Watch {
            until: later(deadline, self.config.settle),
            next_poll: self.first_poll(freshness, now),
            read_at: None,
            capture,
            freshness,
            phase: Phase::Settle,
        })
    }

    pub(super) fn first_poll(&self, freshness: Freshness, now: Instant) -> Option<Instant> {
        match freshness {
            Freshness::Sequence(_) => Some(later(now, self.config.poll)),
            Freshness::Owner => None,
        }
    }
}
