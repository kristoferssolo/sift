//! The capture flow against a fake backend and a fake clock
#![cfg(test)]

mod flow;
mod properties;
mod service;

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use sift_core::capture::{
    Action, CaptureConfig, CaptureEvent, CaptureFlow, CaptureOutcome, Input, PressContext,
};
use sift_game::Game;
use sift_item::Language;
use sift_platform_api::{
    Capabilities, ClickThrough, Clipboard, ClipboardAccess, ClipboardOwner, ClipboardSequence,
    ClipboardText, HotkeyId, HotkeyMode, HotkeyPress, Injection, InputInjector, KeyPress,
    PlatformError, Presentation, Tracking,
};

/// A basic copy of a rare ring
const ITEM: &str = "\
Item Class: Rings
Rarity: Rare
Storm Loop
Ruby Ring
--------
Item Level: 80
--------
+29% to Fire Resistance (implicit)
--------
+40 to maximum Life
";

/// What the user had on the clipboard
const USER_TEXT: &str = "a note the user copied";

/// What another application copies while a capture runs
const FOREIGN: &str = "copied in another application";

const MAIN: HotkeyId = HotkeyId(1);

fn capabilities(sequenced: bool) -> Capabilities {
    Capabilities {
        presentation: Presentation::Overlay,
        click_through: ClickThrough::Regions,
        tracking: Tracking::Exact,
        hotkeys: HotkeyMode::FocusScoped,
        clipboard: ClipboardAccess::Unfocused,
        clipboard_sequence: sequenced,
        injection: true,
        focus_control: true,
    }
}

fn context(sequenced: bool, game_focused: bool) -> PressContext {
    PressContext {
        game: Game::Poe1,
        language: Language::English,
        game_focused,
        capabilities: capabilities(sequenced),
    }
}

const fn press(hotkey: HotkeyId, sequence: u64) -> HotkeyPress {
    HotkeyPress {
        hotkey,
        press: KeyPress::new(sequence),
    }
}

/// The item text of a copied outcome
fn copied_text(outcome: &CaptureOutcome) -> Option<&str> {
    match outcome {
        CaptureOutcome::Copied(captured) => Some(&captured.text),
        _ => None,
    }
}

/// Something that happens to the fake backend at an offset from the press
#[derive(Clone, Copy, Debug)]
enum Happening {
    /// The game's copy lands, if the keystroke reached it
    Copy,
    /// A clipboard notification without a fresh copy
    Stale,
    /// Another application replaces the clipboard
    Foreign,
    Cancel,
    /// Another press, with the game unfocused so it can never inject
    Press {
        hotkey: HotkeyId,
        sequence: u64,
    },
}

/// Runs a flow against the fake backend on a fake clock
struct Sim {
    flow: CaptureFlow,
    backend: Shared,
    base: Instant,
    now: Instant,
    outcomes: Vec<(HotkeyId, CaptureOutcome)>,
    restore_failures: usize,
    /// When the keystroke went out, from the press
    injected: Option<Duration>,
    /// When the game's copy landed on the clipboard, from the press
    landed: Option<Duration>,
    sequenced: bool,
    /// Pending happenings, earliest first; equal offsets keep their order
    schedule: Vec<(Duration, Happening)>,
}

impl Sim {
    fn new(config: CaptureConfig, world: World) -> Self {
        let base = Instant::now();
        Self {
            flow: CaptureFlow::new(config),
            sequenced: world.sequenced,
            backend: Shared::new(world),
            base,
            now: base,
            outcomes: Vec::new(),
            restore_failures: 0,
            injected: None,
            landed: None,
            schedule: Vec::new(),
        }
    }

    fn at(&mut self, millis: u64, happening: Happening) {
        self.schedule
            .push((Duration::from_millis(millis), happening));
        self.schedule.sort_by_key(|(at, _)| *at);
    }

    /// Presses the main hotkey at the start, then runs every happening and
    /// timer to the end
    fn run(&mut self, game_focused: bool) {
        self.flow
            .press(press(MAIN, 1), context(self.sequenced, game_focused));
        for _ in 0..10_000 {
            self.drive();
            let wake = self.flow.wake_at();
            let next = self
                .schedule
                .first()
                .map(|(at, _)| self.base.checked_add(*at).unwrap());
            // A happening at the same instant as the timer comes first
            let timer = wake.filter(|wake| next.is_none_or(|at| *wake < at));
            match (timer, next) {
                (Some(wake), _) => {
                    self.now = self.now.max(wake);
                    self.flow.handle(Input::Timer, self.now);
                }
                (None, Some(at)) => {
                    self.now = self.now.max(at);
                    let (_, happening) = self.schedule.remove(0);
                    self.happen(happening);
                }
                (None, None) => return,
            }
        }
        panic!("the flow never went quiet");
    }

    /// The outcomes reported for `hotkey`
    fn outcomes_of(&self, hotkey: HotkeyId) -> Vec<&CaptureOutcome> {
        self.outcomes
            .iter()
            .filter(|(id, _)| *id == hotkey)
            .map(|(_, outcome)| outcome)
            .collect()
    }

    /// The one outcome of the main press
    fn outcome(&self) -> &CaptureOutcome {
        let outcomes = self.outcomes_of(MAIN);
        assert_eq!(outcomes.len(), 1, "{outcomes:?}");
        outcomes[0]
    }

    fn happen(&mut self, happening: Happening) {
        match happening {
            Happening::Copy => {
                let sent = self.backend.lock().copy_if_sent(ITEM);
                if sent {
                    self.landed = Some(self.now.duration_since(self.base));
                }
            }
            Happening::Stale => self.backend.lock().stale_change(),
            Happening::Foreign => self.backend.lock().foreign_copies(FOREIGN),
            Happening::Cancel => self.flow.handle(Input::Cancel, self.now),
            Happening::Press { hotkey, sequence } => self
                .flow
                .press(press(hotkey, sequence), context(self.sequenced, false)),
        }
    }

    /// Performs actions and delivers change notifications until both run out
    fn drive(&mut self) {
        loop {
            if let Some(action) = self.flow.next_action() {
                self.perform(action);
                continue;
            }
            let Some((sequence, owner)) = self.backend.lock().changes.pop_front() else {
                return;
            };
            self.flow
                .handle(Input::ClipboardChanged { sequence, owner }, self.now);
        }
    }

    fn perform(&mut self, action: Action) {
        let mut backend = self.backend.clone();
        let input = match action {
            Action::ReadClipboard => Input::Read(backend.read_text()),
            Action::Inject { injection, press } => {
                self.injected = Some(self.now.duration_since(self.base));
                Input::Injected(backend.inject(injection, press))
            }
            Action::WriteClipboard(text) => Input::Written(backend.write_text(&text)),
            Action::ReleaseModifiers => return backend.release_modifiers().unwrap(),
            Action::Emit(CaptureEvent::Finished { hotkey, outcome }) => {
                return self.outcomes.push((hotkey, outcome));
            }
            Action::Emit(CaptureEvent::RestoreFailed(_)) => {
                self.restore_failures = self.restore_failures.saturating_add(1);
                return;
            }
            Action::Emit(CaptureEvent::ReleaseFailed(error)) => panic!("{error}"),
        };
        self.flow.handle(input, self.now);
    }
}

// The fake backend: one clipboard, one injector and the game behind them

/// What the injector does with an injection
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Inject {
    /// Sends the keys
    Ok,
    /// Refuses before sending anything
    NotFocused,
    /// Sends the keys, then reports a backend failure
    FailsAfterSending,
}

/// One backend call, in order
#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Read,
    Inject(Injection),
    Release,
    Write(String),
}

/// The fake backend's state
#[derive(Clone, Debug)]
struct World {
    /// Reads carry sequence numbers
    sequenced: bool,
    text: Option<String>,
    /// Who set the text
    owner: ClipboardOwner,
    sequence: u64,
    /// Reads that answer busy before one succeeds
    busy_reads: u8,
    /// Writes that answer busy before one succeeds
    busy_writes: u8,
    /// Reads that answer busy right after the game's copy lands
    busy_after_copy: u8,
    inject: Inject,
    /// Modifiers the injector pressed and still holds; this injector never
    /// releases them on its own, so only `release_modifiers` clears them
    held: bool,
    calls: Vec<Call>,
    /// Change notifications not yet delivered to the flow
    changes: VecDeque<(Option<ClipboardSequence>, ClipboardOwner)>,
}

impl World {
    fn new(sequenced: bool, text: Option<&str>) -> Self {
        Self {
            sequenced,
            text: text.map(String::from),
            owner: ClipboardOwner::Other,
            sequence: 7,
            busy_reads: 0,
            busy_writes: 0,
            busy_after_copy: 0,
            inject: Inject::Ok,
            held: false,
            calls: Vec::new(),
            changes: VecDeque::new(),
        }
    }

    fn injections(&self) -> usize {
        self.calls
            .iter()
            .filter(|call| matches!(call, Call::Inject(_)))
            .count()
    }

    /// Whether an injection reached the game
    fn keys_sent(&self) -> bool {
        self.inject != Inject::NotFocused
            && self
                .calls
                .iter()
                .any(|call| matches!(call, Call::Inject(_)))
    }

    /// The game's copy lands, if a keystroke reached the game
    fn copy_if_sent(&mut self, text: &str) -> bool {
        let sent = self.keys_sent();
        if sent {
            self.game_copies(text);
        }
        sent
    }

    /// The game's copy lands on the clipboard
    fn game_copies(&mut self, text: &str) {
        self.busy_reads = self.busy_after_copy;
        self.set(text, ClipboardOwner::Game);
    }

    /// A notification that carries no new copy: another application
    /// re-announces the clipboard without changing it
    fn stale_change(&mut self) {
        let sequence = self.current();
        self.changes.push_back((sequence, ClipboardOwner::Other));
    }

    /// Another application copies, with a newer sequence
    fn foreign_copies(&mut self, text: &str) {
        self.set(text, ClipboardOwner::Other);
    }

    fn set(&mut self, text: &str, owner: ClipboardOwner) {
        self.text = Some(text.into());
        self.owner = owner;
        self.sequence = self.sequence.checked_add(1).unwrap();
        let sequence = self.current();
        self.changes.push_back((sequence, owner));
    }

    fn current(&self) -> Option<ClipboardSequence> {
        self.sequenced.then_some(ClipboardSequence(self.sequence))
    }

    fn read(&mut self) -> Result<Option<ClipboardText>, PlatformError> {
        self.calls.push(Call::Read);
        if self.busy_reads > 0 {
            self.busy_reads = self.busy_reads.saturating_sub(1);
            return Err(PlatformError::Busy);
        }
        let (sequence, owner) = (self.current(), self.owner);
        Ok(self.text.clone().map(|text| ClipboardText {
            text,
            sequence,
            owner,
        }))
    }

    fn write(&mut self, text: &str) -> Result<(), PlatformError> {
        self.calls.push(Call::Write(text.into()));
        if self.busy_writes > 0 {
            self.busy_writes = self.busy_writes.saturating_sub(1);
            return Err(PlatformError::Busy);
        }
        self.set(text, ClipboardOwner::Sift);
        Ok(())
    }

    fn release(&mut self) {
        self.calls.push(Call::Release);
        self.held = false;
    }

    fn inject(&mut self, injection: Injection) -> Result<(), PlatformError> {
        self.calls.push(Call::Inject(injection));
        match self.inject {
            Inject::NotFocused => Err(PlatformError::GameNotFocused),
            Inject::Ok => {
                self.held = true;
                Ok(())
            }
            Inject::FailsAfterSending => {
                self.held = true;
                Err(PlatformError::Backend("pipe closed".into()))
            }
        }
    }
}

/// The world behind the platform traits, shared with the test
#[derive(Clone, Debug)]
struct Shared(Arc<Mutex<World>>);

impl Shared {
    fn new(world: World) -> Self {
        Self(Arc::new(Mutex::new(world)))
    }

    fn lock(&self) -> MutexGuard<'_, World> {
        self.0.lock().unwrap()
    }

    /// A copy of the state, for assertions
    fn world(&self) -> World {
        self.lock().clone()
    }
}

impl Clipboard for Shared {
    fn read_text(&mut self) -> Result<Option<ClipboardText>, PlatformError> {
        self.lock().read()
    }

    fn write_text(&mut self, text: &str) -> Result<(), PlatformError> {
        self.lock().write(text)
    }
}

impl InputInjector for Shared {
    fn inject(&mut self, injection: Injection, _press: KeyPress) -> Result<(), PlatformError> {
        self.lock().inject(injection)
    }

    fn release_modifiers(&mut self) -> Result<(), PlatformError> {
        self.lock().release();
        Ok(())
    }
}
