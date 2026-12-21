//! The capture policy as a sans-IO state machine
//!
//! The flow never calls a backend or reads a clock. It queues [`Action`]s
//! for a driver, which performs them and answers with [`Input`]s stamped
//! with the current instant. The driver answers each request before it
//! passes any other input, and sends [`Input::Timer`] once
//! [`CaptureFlow::wake_at`] has passed.
mod state;
mod watch;

use std::{collections::VecDeque, mem, time::Instant};

use sift_platform_api::{
    ClipboardAccess, ClipboardOwner, ClipboardSequence, ClipboardText, Feature, HotkeyId,
    HotkeyPress, Injection, KeyPress, PlatformError,
};

use crate::capture::{
    CaptureConfig, PressContext,
    flow::state::{
        Capture, Freshness, Pending, Phase, Request, Retry, State, Watch, later, may_be_game,
    },
    outcome::{CaptureEvent, CaptureOutcome, Captured, Failure, Refusal},
};

/// Something the driver does for the flow
#[derive(Debug)]
pub enum Action {
    /// Read the clipboard text and answer with [`Input::Read`]
    ReadClipboard,
    /// Inject `injection`, spending `press`, and answer with
    /// [`Input::Injected`]
    Inject {
        injection: Injection,
        press: KeyPress,
    },
    /// Release the injector's modifiers; needs no answer
    ReleaseModifiers,
    /// Write the text to the clipboard and answer with [`Input::Written`]
    WriteClipboard(String),
    /// Deliver the event to the rest of `sift-core`
    Emit(CaptureEvent),
}

/// What the driver tells the flow
#[derive(Debug)]
pub enum Input {
    /// The answer to [`Action::ReadClipboard`]
    Read(Result<Option<ClipboardText>, PlatformError>),
    /// The answer to [`Action::Inject`]
    Injected(Result<(), PlatformError>),
    /// The answer to [`Action::WriteClipboard`]
    Written(Result<(), PlatformError>),
    /// The backend reported a clipboard change
    ClipboardChanged {
        sequence: Option<ClipboardSequence>,
        owner: ClipboardOwner,
    },
    /// [`CaptureFlow::wake_at`] has passed
    Timer,
    /// Stop the capture in progress
    Cancel,
}

/// The capture policy for one platform backend session
///
/// Key press sequences are per backend, so a new backend needs a new flow.
#[derive(Debug)]
pub struct CaptureFlow {
    config: CaptureConfig,
    state: State,
    request: Option<Request>,
    last_press: Option<u64>,
    actions: VecDeque<Action>,
}

impl CaptureFlow {
    #[must_use]
    pub const fn new(config: CaptureConfig) -> Self {
        Self {
            config,
            state: State::Idle,
            request: None,
            last_press: None,
            actions: VecDeque::new(),
        }
    }

    /// Starts a capture for `press`, or refuses it without a keystroke
    pub fn press(&mut self, press: HotkeyPress, context: PressContext) {
        let HotkeyPress { hotkey, press } = press;
        if self.last_press.is_some_and(|last| press.sequence() <= last) {
            return self.finish(hotkey, CaptureOutcome::Refused(Refusal::StalePress));
        }
        self.last_press = Some(press.sequence());
        if !self.is_idle() {
            return self.finish(hotkey, CaptureOutcome::Refused(Refusal::Busy));
        }
        if let Some(refusal) = gate(&context) {
            return self.finish(hotkey, CaptureOutcome::Refused(refusal));
        }
        let injection = if self.config.advanced {
            Injection::CopyItemAdvanced
        } else {
            Injection::CopyItem
        };
        let capture = Capture {
            hotkey,
            game: context.game,
            language: context.language,
            injection,
            saved: None,
        };
        self.state = State::Saving {
            pending: Pending {
                press,
                capture,
                sequenced: context.capabilities.clipboard_sequence,
            },
            retry: Retry::FIRST,
        };
        self.request(Request::Read, Action::ReadClipboard);
    }

    /// Advances the flow with an answer, an event or the timer
    pub fn handle(&mut self, input: Input, now: Instant) {
        let answer = match input {
            Input::Read(_) => Some(Request::Read),
            Input::Injected(_) => Some(Request::Inject),
            Input::Written(_) => Some(Request::Write),
            Input::ClipboardChanged { .. } | Input::Timer | Input::Cancel => None,
        };
        if self.request != answer {
            return;
        }
        self.request = None;
        let state = mem::replace(&mut self.state, State::Idle);
        self.state = self.step(state, input, now);
    }

    /// The next action for the driver
    pub fn next_action(&mut self) -> Option<Action> {
        self.actions.pop_front()
    }

    /// When the driver should send [`Input::Timer`]
    #[must_use]
    pub fn wake_at(&self) -> Option<Instant> {
        if self.request.is_some() {
            return None;
        }
        match &self.state {
            State::Idle | State::Injecting { .. } => None,
            State::Saving { retry, .. }
            | State::Reading { retry, .. }
            | State::Restoring { retry, .. } => retry.at,
            State::Watching(watch) => Some(
                watch
                    .next_poll
                    .map_or(watch.until, |poll| poll.min(watch.until)),
            ),
        }
    }

    /// Whether a new press would start a capture
    #[must_use]
    pub const fn is_idle(&self) -> bool {
        matches!(self.state, State::Idle)
    }

    fn step(&mut self, state: State, input: Input, now: Instant) -> State {
        match (state, input) {
            (State::Saving { pending, retry }, Input::Read(result)) => {
                self.saved(pending, retry, result, now)
            }
            (State::Saving { pending, .. }, Input::Cancel) => {
                self.finish(pending.capture.hotkey, CaptureOutcome::Cancelled);
                State::Idle
            }
            (State::Injecting { capture, freshness }, Input::Injected(result)) => {
                self.injected(capture, freshness, result, now)
            }
            (State::Watching(watch), input) => self.watch(watch, input, now),
            (
                State::Reading {
                    capture,
                    retry,
                    reported,
                },
                Input::Read(result),
            ) => self.read_copy(capture, retry, reported, result, now),
            (
                State::Reading {
                    capture,
                    reported: false,
                    ..
                },
                Input::Cancel,
            ) => {
                self.finish(capture.hotkey, CaptureOutcome::Cancelled);
                self.restore(capture.saved)
            }
            (State::Restoring { text, retry }, Input::Written(result)) => {
                self.restored(text, retry, result, now)
            }
            (State::Saving { pending, retry }, Input::Timer) if retry.due(now) => {
                self.request(Request::Read, Action::ReadClipboard);
                State::Saving {
                    pending,
                    retry: Retry { at: None, ..retry },
                }
            }
            (
                State::Reading {
                    capture,
                    retry,
                    reported,
                },
                Input::Timer,
            ) if retry.due(now) => {
                self.request(Request::Read, Action::ReadClipboard);
                State::Reading {
                    capture,
                    retry: Retry { at: None, ..retry },
                    reported,
                }
            }
            (State::Restoring { text, retry }, Input::Timer) if retry.due(now) => {
                self.request(Request::Write, Action::WriteClipboard(text.clone()));
                State::Restoring {
                    text,
                    retry: Retry { at: None, ..retry },
                }
            }
            (state, _) => state,
        }
    }

    fn saved(
        &mut self,
        pending: Pending,
        retry: Retry,
        result: Result<Option<ClipboardText>, PlatformError>,
        now: Instant,
    ) -> State {
        let Pending {
            press,
            mut capture,
            sequenced,
        } = pending;
        match result {
            Ok(saved) => {
                let freshness = if sequenced {
                    Freshness::Sequence(saved.as_ref().and_then(|saved| saved.sequence))
                } else {
                    Freshness::Owner
                };
                capture.saved = saved.map(|saved| saved.text);
                let injection = capture.injection.clone();
                self.request(Request::Inject, Action::Inject { injection, press });
                State::Injecting { capture, freshness }
            }
            Err(PlatformError::Busy) if let Some(retry) = retry.next(&self.config, now) => {
                State::Saving {
                    pending: Pending {
                        press,
                        capture,
                        sequenced,
                    },
                    retry,
                }
            }
            Err(error) => {
                let refusal = Refusal::Clipboard(error);
                self.finish(capture.hotkey, CaptureOutcome::Refused(refusal));
                State::Idle
            }
        }
    }

    fn injected(
        &mut self,
        capture: Capture,
        freshness: Freshness,
        result: Result<(), PlatformError>,
        now: Instant,
    ) -> State {
        // Before anything else, whatever the injector reported
        self.actions.push_back(Action::ReleaseModifiers);
        let outcome = match result {
            Ok(()) => {
                return State::Watching(Watch {
                    until: later(now, self.config.timeout),
                    next_poll: self.first_poll(freshness, now),
                    read_at: None,
                    capture,
                    freshness,
                    phase: Phase::Copy,
                });
            }
            Err(PlatformError::GameNotFocused) => CaptureOutcome::Refused(Refusal::GameNotFocused),
            Err(PlatformError::Unsupported(feature)) => {
                CaptureOutcome::Refused(Refusal::Unsupported(feature))
            }
            Err(error) => {
                // A partial sequence may still copy, so watch for it
                self.finish(
                    capture.hotkey,
                    CaptureOutcome::Failed(Failure::Inject(error)),
                );
                let deadline = later(now, self.config.timeout);
                return self.settle(capture, freshness, deadline, now);
            }
        };
        self.finish(capture.hotkey, outcome);
        State::Idle
    }

    /// Reads the clipboard after a game notification
    fn read_game_copy(&mut self, capture: Capture, reported: bool) -> State {
        self.request(Request::Read, Action::ReadClipboard);
        State::Reading {
            capture,
            retry: Retry::FIRST,
            reported,
        }
    }

    fn read_copy(
        &mut self,
        capture: Capture,
        retry: Retry,
        reported: bool,
        result: Result<Option<ClipboardText>, PlatformError>,
        now: Instant,
    ) -> State {
        let failure = match result {
            Ok(Some(text)) if may_be_game(text.owner) && !reported => {
                return self.accept(capture, text.text);
            }
            Ok(Some(text)) if may_be_game(text.owner) => return self.restore(capture.saved),
            // The clipboard is no longer the game's, so it is not Sift's to restore
            Ok(Some(_)) => Failure::Overwritten,
            Ok(None) => Failure::NotText,
            Err(PlatformError::Busy) if let Some(retry) = retry.next(&self.config, now) => {
                return State::Reading {
                    capture,
                    retry,
                    reported,
                };
            }
            Err(error) => Failure::Read(error),
        };
        let restore = !matches!(failure, Failure::Overwritten);
        if !reported {
            self.finish(capture.hotkey, CaptureOutcome::Failed(failure));
        }
        if restore {
            return self.restore(capture.saved);
        }
        State::Idle
    }

    fn accept(&mut self, capture: Capture, text: String) -> State {
        let captured = Captured::new(text, &capture.injection, capture.game, capture.language);
        self.finish(capture.hotkey, CaptureOutcome::Copied(Box::new(captured)));
        self.restore(capture.saved)
    }

    fn restore(&mut self, saved: Option<String>) -> State {
        match saved {
            Some(text) if self.config.restore => {
                self.request(Request::Write, Action::WriteClipboard(text.clone()));
                State::Restoring {
                    text,
                    retry: Retry::FIRST,
                }
            }
            Some(_) | None => State::Idle,
        }
    }

    fn restored(
        &mut self,
        text: String,
        retry: Retry,
        result: Result<(), PlatformError>,
        now: Instant,
    ) -> State {
        match result {
            Ok(()) => State::Idle,
            Err(PlatformError::Busy) if let Some(retry) = retry.next(&self.config, now) => {
                State::Restoring { text, retry }
            }
            Err(error) => {
                self.emit(CaptureEvent::RestoreFailed(error));
                State::Idle
            }
        }
    }

    fn request(&mut self, request: Request, action: Action) {
        self.request = Some(request);
        self.actions.push_back(action);
    }

    fn finish(&mut self, hotkey: HotkeyId, outcome: CaptureOutcome) {
        self.emit(CaptureEvent::Finished { hotkey, outcome });
    }

    fn emit(&mut self, event: CaptureEvent) {
        self.actions.push_back(Action::Emit(event));
    }
}

/// Why a press may not send a keystroke, checked before the clipboard
const fn gate(context: &PressContext) -> Option<Refusal> {
    if !context.game_focused {
        return Some(Refusal::GameNotFocused);
    }
    if !context.capabilities.injection {
        return Some(Refusal::Unsupported(Feature::Injection));
    }
    match context.capabilities.clipboard {
        ClipboardAccess::Unfocused => None,
        ClipboardAccess::None | ClipboardAccess::Focused => {
            Some(Refusal::Unsupported(Feature::Clipboard))
        }
    }
}
