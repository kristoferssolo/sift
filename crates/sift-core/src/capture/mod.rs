//! The capture flow: one hotkey press, one copy keystroke, the item text
//!
//! A press borrows the user's clipboard: Sift reads it, sends the game's copy
//! shortcut once, waits for a fresh copy, reads the item text and puts the
//! user's text back. GGG allows one server-side action per key press, so a
//! press never sends a second copy, not after a timeout and not after a basic
//! copy; a basic copy produces a [`CopyHint`] instead.
//!
//! [`CaptureFlow`] is the policy as a sans-IO state machine driven by
//! explicit instants, so tests run it against a fake clock.
//! [`CaptureService`] drives it on the Tokio runtime against the platform
//! [`Clipboard`] and [`InputInjector`].
//!
//! A copy is fresh when the clipboard sequence passed the one saved before
//! the keystroke (backends with sequence numbers, polled and woken by change
//! events), or when a change event names the game or an unknown owner
//! (backends without), and the text read is not owned by Sift or another
//! application.
//! When no fresh copy arrives in time the flow reports a timeout, then keeps
//! watching a little longer so a late copy does not replace the user's
//! clipboard for good. The user's text only goes back over a clipboard that
//! a read showed to hold the game's text, never over another application's.
//!
//! [`Clipboard`]: sift_platform_api::Clipboard
//! [`InputInjector`]: sift_platform_api::InputInjector
mod flow;
mod outcome;
mod service;

use std::time::Duration;

use sift_game::Game;
use sift_item::Language;
use sift_platform_api::Capabilities;

pub use crate::capture::{
    flow::{Action, CaptureFlow, Input},
    outcome::{CaptureEvent, CaptureOutcome, Captured, CopyHint, Failure, Refusal},
    service::{CaptureCommand, CaptureService},
};

/// Timing and behaviour of the capture flow
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaptureConfig {
    /// How long after the keystroke a fresh copy is accepted
    pub timeout: Duration,
    /// How long after the timeout a late copy is still replaced by the
    /// user's text; presses in this window are refused as busy
    pub settle: Duration,
    /// How often backends with sequence numbers are read while waiting
    pub poll: Duration,
    /// Attempts per clipboard read or write while the clipboard is busy;
    /// the first attempt is always made
    pub attempts: u8,
    /// Pause between those attempts
    pub retry_delay: Duration,
    /// Send the advanced copy shortcut (Ctrl+Alt+C) instead of Ctrl+C
    pub advanced: bool,
    /// Put the user's clipboard text back after a capture
    pub restore: bool,
}

impl Default for CaptureConfig {
    /// A 500 ms copy budget, inside the 300 to 800 ms range the platform
    /// research suggests per backend, and Chromium-style clipboard retries
    fn default() -> Self {
        Self {
            timeout: Duration::from_millis(500),
            settle: Duration::from_millis(500),
            poll: Duration::from_millis(25),
            attempts: 5,
            retry_delay: Duration::from_millis(5),
            advanced: true,
            restore: true,
        }
    }
}

/// What `sift-core` knows when a press arrives
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PressContext {
    /// The game of the attached window
    pub game: Game,
    /// The client language of the copied text
    pub language: Language,
    /// Whether the game window has keyboard focus, after focus arbitration
    pub game_focused: bool,
    /// What the active backend supports
    pub capabilities: Capabilities,
}
