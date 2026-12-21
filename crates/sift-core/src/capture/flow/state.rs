//! The flow's internal states and the rules they share
use std::time::{Duration, Instant};

use sift_game::Game;
use sift_item::Language;
use sift_platform_api::{
    ClipboardOwner, ClipboardSequence, ClipboardText, HotkeyId, Injection, KeyPress,
};

use crate::capture::CaptureConfig;

/// The request the driver has not answered yet
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Request {
    Read,
    Inject,
    Write,
}

/// How a fresh copy is told from the clipboard the user had
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Freshness {
    /// Reads must carry a sequence past this one; `None` when the saved
    /// clipboard held no text, so any sequenced text is new
    Sequence(Option<ClipboardSequence>),
    /// A change event must name the game or an unknown owner
    Owner,
}

impl Freshness {
    /// Whether text read after the keystroke is the game's copy
    pub(super) fn accepts_read(self, text: &ClipboardText) -> bool {
        let owned = may_be_game(text.owner);
        match self {
            Self::Sequence(saved) => {
                owned
                    && text
                        .sequence
                        .is_some_and(|sequence| saved.is_none_or(|saved| sequence > saved))
            }
            Self::Owner => owned,
        }
    }

    /// Whether a change event may be the game's copy
    pub(super) fn accepts_change(
        self,
        sequence: Option<ClipboardSequence>,
        owner: ClipboardOwner,
    ) -> bool {
        match (self, sequence) {
            (Self::Sequence(Some(saved)), Some(sequence)) => sequence > saved,
            (Self::Sequence(_), _) => true,
            (Self::Owner, _) => may_be_game(owner),
        }
    }
}

/// Changes by Sift or another application are never the game's copy
pub(super) const fn may_be_game(owner: ClipboardOwner) -> bool {
    matches!(owner, ClipboardOwner::Game | ClipboardOwner::Unknown)
}

/// A capture between its press and its keystroke
#[derive(Debug)]
pub(super) struct Pending {
    pub(super) press: KeyPress,
    pub(super) capture: Capture,
    pub(super) sequenced: bool,
}

/// A capture's identity and what it borrowed
#[derive(Debug)]
pub(super) struct Capture {
    pub(super) hotkey: HotkeyId,
    pub(super) game: Game,
    pub(super) language: Language,
    pub(super) injection: Injection,
    /// The user's clipboard text before the keystroke
    pub(super) saved: Option<String>,
}

/// Which deadline a watch runs to
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Phase {
    /// Waiting for the game's copy
    Copy,
    /// The outcome is reported; a late copy is only replaced by the user's
    /// text
    Settle,
}

/// Waiting for a fresh copy, or settling after the outcome
#[derive(Debug)]
pub(super) struct Watch {
    pub(super) capture: Capture,
    pub(super) freshness: Freshness,
    pub(super) phase: Phase,
    /// The copy deadline, or the end of settling
    pub(super) until: Instant,
    /// The next sequence read; `None` for owner freshness
    pub(super) next_poll: Option<Instant>,
    /// When the outstanding read was requested, which decides whether its
    /// answer was in time
    pub(super) read_at: Option<Instant>,
}

/// Bounded attempts while the clipboard is busy
#[derive(Clone, Copy, Debug)]
pub(super) struct Retry {
    pub(super) attempt: u8,
    pub(super) at: Option<Instant>,
}

impl Retry {
    pub(super) const FIRST: Self = Self {
        attempt: 1,
        at: None,
    };

    pub(super) fn due(self, now: Instant) -> bool {
        self.at.is_some_and(|at| at <= now)
    }

    /// The next attempt, if the config allows one
    pub(super) fn next(self, config: &CaptureConfig, now: Instant) -> Option<Self> {
        (self.attempt < config.attempts).then(|| Self {
            attempt: self.attempt.saturating_add(1),
            at: Some(later(now, config.retry_delay)),
        })
    }
}

#[derive(Debug)]
pub(super) enum State {
    Idle,
    /// Reading the user's clipboard before the keystroke
    Saving {
        pending: Pending,
        retry: Retry,
    },
    /// The keystroke is out
    Injecting {
        capture: Capture,
        freshness: Freshness,
    },
    Watching(Watch),
    /// A change event announced the game's copy; reading it
    ///
    /// `reported` when the press already has its outcome, so the read only
    /// decides whether the clipboard is still the game's to replace
    Reading {
        capture: Capture,
        retry: Retry,
        reported: bool,
    },
    /// Putting the user's text back
    Restoring {
        text: String,
        retry: Retry,
    },
}

/// `now + delay`; an instant that overflows the platform clock is treated as
/// `now`, which only shortens a wait that could never end anyway
pub(super) fn later(now: Instant, delay: Duration) -> Instant {
    now.checked_add(delay).unwrap_or(now)
}
