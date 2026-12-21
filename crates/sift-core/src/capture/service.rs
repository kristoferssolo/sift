//! Drives the capture flow on the Tokio runtime
use std::time::Instant;

use sift_platform_api::{Clipboard, ClipboardOwner, ClipboardSequence, HotkeyPress, InputInjector};
use tokio::{sync::mpsc, time};

use crate::capture::{
    CaptureConfig, PressContext,
    flow::{Action, CaptureFlow, Input},
    outcome::CaptureEvent,
};

/// What the core event loop forwards to the capture task
#[derive(Debug)]
pub enum CaptureCommand {
    /// A capture hotkey was pressed
    Press {
        press: HotkeyPress,
        context: PressContext,
    },
    /// The backend reported a clipboard change
    ClipboardChanged {
        sequence: Option<ClipboardSequence>,
        owner: ClipboardOwner,
    },
    /// Stop the capture in progress, such as when the user dismisses it
    Cancel,
}

/// Runs one [`CaptureFlow`] against a backend's clipboard and injector
///
/// Backend calls happen inline on the task, so they must return quickly; an
/// adapter whose injection needs timed key sequences runs them on its own
/// input thread. Nothing is awaited between an injection and the release of
/// its modifiers, so even dropping the task cannot leave one held.
///
/// Events go out on an unbounded channel: a consumer that falls behind must
/// not hold up restoring the user's clipboard. A press yields at most three
/// events, so the queue grows only with the user's own key presses.
pub struct CaptureService<C, I> {
    flow: CaptureFlow,
    clipboard: C,
    injector: I,
}

impl<C: Clipboard, I: InputInjector> CaptureService<C, I> {
    #[must_use]
    pub const fn new(config: CaptureConfig, clipboard: C, injector: I) -> Self {
        Self {
            flow: CaptureFlow::new(config),
            clipboard,
            injector,
        }
    }

    /// Handles commands until every sender is dropped, then cancels the
    /// capture in progress and returns once the flow is idle
    pub async fn run(
        mut self,
        mut commands: mpsc::Receiver<CaptureCommand>,
        events: mpsc::UnboundedSender<CaptureEvent>,
    ) {
        let mut open = true;
        loop {
            self.perform(&events);
            let wake = self.flow.wake_at().map(time::Instant::from_std);
            let next = match (open, wake) {
                (true, Some(at)) => time::timeout_at(at, commands.recv()).await.ok(),
                (true, None) => Some(commands.recv().await),
                (false, Some(at)) => {
                    time::sleep_until(at).await;
                    None
                }
                (false, None) => return,
            };
            match next {
                Some(Some(command)) => self.command(command),
                Some(None) => {
                    open = false;
                    self.flow.handle(Input::Cancel, now());
                }
                None => self.flow.handle(Input::Timer, now()),
            }
        }
    }

    fn command(&mut self, command: CaptureCommand) {
        match command {
            CaptureCommand::Press { press, context } => self.flow.press(press, context),
            CaptureCommand::ClipboardChanged { sequence, owner } => self
                .flow
                .handle(Input::ClipboardChanged { sequence, owner }, now()),
            CaptureCommand::Cancel => self.flow.handle(Input::Cancel, now()),
        }
    }

    /// Performs queued actions until the flow waits for time or a command
    fn perform(&mut self, events: &mpsc::UnboundedSender<CaptureEvent>) {
        while let Some(action) = self.flow.next_action() {
            let input = match action {
                Action::ReadClipboard => Input::Read(self.clipboard.read_text()),
                Action::Inject { injection, press } => {
                    Input::Injected(self.injector.inject(injection, press))
                }
                Action::WriteClipboard(text) => Input::Written(self.clipboard.write_text(&text)),
                Action::ReleaseModifiers => {
                    if let Err(error) = self.injector.release_modifiers() {
                        deliver(events, CaptureEvent::ReleaseFailed(error));
                    }
                    continue;
                }
                Action::Emit(event) => {
                    deliver(events, event);
                    continue;
                }
            };
            self.flow.handle(input, now());
        }
    }
}

/// Sends `event`; a closed receiver means `sift-core` is shutting down
fn deliver(events: &mpsc::UnboundedSender<CaptureEvent>, event: CaptureEvent) {
    let _ = events.send(event);
}

/// The runtime's clock, which tests pause and advance
fn now() -> Instant {
    time::Instant::now().into_std()
}
