//! The Tokio driver on a paused runtime clock
use std::time::Duration;

use sift_core::capture::{
    CaptureCommand, CaptureConfig, CaptureEvent, CaptureOutcome, CaptureService, Failure,
};
use tokio::{
    runtime::{Builder, Runtime},
    sync::mpsc,
    task::JoinHandle,
    time::{self, Instant},
};

use crate::{ITEM, MAIN, Shared, USER_TEXT, World, context, press};

fn runtime() -> Runtime {
    Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .unwrap()
}

struct Harness {
    backend: Shared,
    sequenced: bool,
    commands: mpsc::Sender<CaptureCommand>,
    events: mpsc::UnboundedReceiver<CaptureEvent>,
    task: JoinHandle<()>,
}

impl Harness {
    fn start(sequenced: bool) -> Self {
        let backend = Shared::new(World::new(sequenced, Some(USER_TEXT)));
        let service =
            CaptureService::new(CaptureConfig::default(), backend.clone(), backend.clone());
        let (commands, receiver) = mpsc::channel(8);
        let (sender, events) = mpsc::unbounded_channel();
        let task = tokio::spawn(service.run(receiver, sender));
        Self {
            backend,
            sequenced,
            commands,
            events,
            task,
        }
    }

    async fn press(&self) {
        let command = CaptureCommand::Press {
            press: press(MAIN, 1),
            context: context(self.sequenced, true),
        };
        self.commands.send(command).await.unwrap();
    }

    /// The game copies, and the core loop forwards the notification
    async fn game_copies(&self) {
        let (sequence, owner) = {
            let mut world = self.backend.lock();
            world.game_copies(ITEM);
            world.changes.pop_front().unwrap()
        };
        let command = CaptureCommand::ClipboardChanged { sequence, owner };
        self.commands.send(command).await.unwrap();
    }

    async fn outcome(&mut self) -> CaptureOutcome {
        match self.events.recv().await.unwrap() {
            CaptureEvent::Finished { hotkey, outcome } => {
                assert_eq!(hotkey, MAIN);
                outcome
            }
            other => panic!("{other:?}"),
        }
    }

    /// Closes the command channel and waits for the task to finish
    async fn stop(self) -> Shared {
        drop(self.commands);
        self.task.await.unwrap();
        self.backend
    }
}

#[test]
fn a_notified_copy_is_read_at_once_and_the_clipboard_restored() {
    runtime().block_on(async {
        for sequenced in [true, false] {
            let mut harness = Harness::start(sequenced);
            let start = Instant::now();
            harness.press().await;
            time::sleep(Duration::from_millis(120)).await;
            harness.game_copies().await;
            // Nobody reads events yet; restoring must not wait for them
            tokio::task::yield_now().await;
            assert_eq!(harness.backend.world().text.as_deref(), Some(USER_TEXT));
            let outcome = harness.outcome().await;
            assert_eq!(start.elapsed(), Duration::from_millis(120), "no poll delay");
            let CaptureOutcome::Copied(captured) = outcome else {
                panic!("{outcome:?}");
            };
            assert_eq!(captured.text, ITEM);
            let backend = harness.stop().await;
            let world = backend.world();
            assert_eq!(world.text.as_deref(), Some(USER_TEXT));
            assert_eq!(world.injections(), 1);
            assert!(!world.held);
        }
    });
}

#[test]
fn no_copy_times_out_at_the_deadline() {
    runtime().block_on(async {
        for sequenced in [true, false] {
            let mut harness = Harness::start(sequenced);
            let start = Instant::now();
            harness.press().await;
            let outcome = harness.outcome().await;
            assert!(matches!(outcome, CaptureOutcome::Failed(Failure::Timeout)));
            assert_eq!(start.elapsed(), CaptureConfig::default().timeout);
            let backend = harness.stop().await;
            assert_eq!(backend.world().injections(), 1);
        }
    });
}

#[test]
fn closing_the_commands_cancels_and_still_restores_a_late_copy() {
    runtime().block_on(async {
        let harness = Harness::start(true);
        harness.press().await;
        time::sleep(Duration::from_millis(50)).await;
        let Harness {
            backend,
            commands,
            mut events,
            task,
            ..
        } = harness;
        drop(commands);
        let Some(CaptureEvent::Finished { outcome, .. }) = events.recv().await else {
            panic!("no outcome");
        };
        assert!(matches!(outcome, CaptureOutcome::Cancelled));
        // The game copies after the cancel; the settling watch polls it back
        time::sleep(Duration::from_millis(100)).await;
        backend.lock().game_copies(ITEM);
        task.await.unwrap();
        let world = backend.world();
        assert_eq!(world.text.as_deref(), Some(USER_TEXT));
        assert!(!world.held);
    });
}
