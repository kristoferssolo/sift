//! The input thread: hotkeys, clipboard changes and timed key injection
//!
//! One thread owns a message-only window. `RegisterHotKey` binds to it, and
//! the bindings are registered only while the game or a Sift window is in
//! the foreground, so Sift never takes a chord from another application.
//! `AddClipboardFormatListener` reports changes to it. Commands arrive on a
//! channel and wake the thread with a posted message; injections run here
//! so their waits never block the caller.
use std::{
    cell::RefCell,
    ptr,
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
    time::Duration,
};

use sift_platform_api::{
    Chord, HotkeyBinding, HotkeyId, HotkeyPress, Injection, KeyPress, PlatformError, PlatformEvent,
    SharedSink,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::{DataExchange::AddClipboardFormatListener, LibraryLoader::GetModuleHandleW},
    UI::{
        Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey},
        WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageTime,
            GetMessageW, HWND_MESSAGE, MSG, PostMessageW, PostQuitMessage, RegisterClassExW,
            WM_APP, WM_CLIPBOARDUPDATE, WM_HOTKEY, WM_INPUT, WNDCLASSEXW,
        },
    },
};

use crate::{
    execute::Executor,
    keys::{hotkey_modifiers, virtual_key},
    native::{
        Shared, clipboard,
        keyboard::{SystemKeyboard, held},
        trigger::HeldTrigger,
        util::{Failure, Win32Error, hwnd, raw, size_of_u32, wide},
    },
    plan::plan,
    tracker::RawWindow,
};

/// Wakes the thread to drain its command channel
const WM_COMMAND_READY: u32 = WM_APP + 1;
/// Stops the thread
const WM_STOP: u32 = WM_APP + 2;

/// Pause between the last injected stroke and restoring its hotkeys
const REARM_DELAY: Duration = Duration::from_millis(10);

/// How long `bind` waits for the input thread
const BIND_TIMEOUT: Duration = Duration::from_secs(2);

/// Work for the input thread
pub(super) enum Command {
    Bind(
        Vec<HotkeyBinding>,
        mpsc::SyncSender<Result<(), PlatformError>>,
    ),
    /// Whether the game or a Sift window has the foreground
    Scope(bool),
    Inject {
        injection: Injection,
        sequence: u64,
    },
    ReleaseModifiers,
}

/// Sends commands to the input thread from any thread
#[derive(Clone)]
pub(super) struct InputSender {
    commands: mpsc::Sender<Command>,
    window: RawWindow,
}

impl InputSender {
    pub(super) fn send(&self, command: Command) -> Result<(), PlatformError> {
        self.commands
            .send(command)
            .map_err(|_| Failure::platform("the input thread has stopped"))?;
        // SAFETY: posting to a window of this process from any thread
        if unsafe { PostMessageW(hwnd(self.window), WM_COMMAND_READY, 0, 0) } == 0 {
            return Err(Win32Error::platform("PostMessageW"));
        }
        Ok(())
    }

    /// The message-only window that owns Sift's clipboard writes
    pub(super) const fn window(&self) -> RawWindow {
        self.window
    }

    pub(super) fn bind(&self, bindings: &[HotkeyBinding]) -> Result<(), PlatformError> {
        let (reply, result) = mpsc::sync_channel(1);
        self.send(Command::Bind(bindings.to_vec(), reply))?;
        result
            .recv_timeout(BIND_TIMEOUT)
            .map_err(|_| Failure::platform("the input thread did not answer"))?
    }
}

/// The running input thread; stops and joins on drop
pub(super) struct InputThread {
    sender: InputSender,
    thread: Option<JoinHandle<()>>,
}

impl InputThread {
    pub(super) fn spawn(sink: SharedSink, shared: Arc<Shared>) -> Result<Self, PlatformError> {
        let (commands, receiver) = mpsc::channel();
        let (ready, started) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("sift-input".into())
            .spawn(move || run(sink, shared, receiver, &ready))
            .map_err(|error| PlatformError::Backend(Box::new(error)))?;
        let window = started
            .recv()
            .map_err(|_| Failure::platform("the input thread exited during startup"))??;
        Ok(Self {
            sender: InputSender { commands, window },
            thread: Some(thread),
        })
    }

    pub(super) fn sender(&self) -> InputSender {
        self.sender.clone()
    }
}

impl Drop for InputThread {
    fn drop(&mut self) {
        // SAFETY: posting to this process's window; it destroys itself
        unsafe { PostMessageW(hwnd(self.sender.window), WM_STOP, 0, 0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

thread_local! {
    static STATE: RefCell<Option<InputState>> = const { RefCell::new(None) };
}

fn run(
    sink: SharedSink,
    shared: Arc<Shared>,
    commands: mpsc::Receiver<Command>,
    ready: &mpsc::SyncSender<Result<RawWindow, PlatformError>>,
) {
    let window = match create_window() {
        Ok(window) => window,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    // SAFETY: the window was created on this thread
    unsafe { AddClipboardFormatListener(window) };
    STATE.with_borrow_mut(|state| {
        *state = Some(InputState::new(window, sink, shared, commands));
    });
    let Some(raw_window) = raw(window) else {
        return;
    };
    if ready.send(Ok(raw_window)).is_err() {
        return;
    }
    let mut message = MSG::default();
    // SAFETY: `message` outlives each call; the loop ends on WM_QUIT or error
    while unsafe { GetMessageW(&raw mut message, ptr::null_mut(), 0, 0) } > 0 {
        // SAFETY: a message just retrieved for this thread
        unsafe { DispatchMessageW(&raw const message) };
    }
    STATE.with_borrow_mut(|state| {
        if let Some(mut state) = state.take() {
            state.unregister_all();
        }
    });
}

fn create_window() -> Result<HWND, PlatformError> {
    let class = wide("SiftInputWindow");
    // SAFETY: null asks for the module of this executable
    let instance = unsafe { GetModuleHandleW(ptr::null()) };
    let description = WNDCLASSEXW {
        cbSize: size_of_u32::<WNDCLASSEXW>(),
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        ..WNDCLASSEXW::default()
    };
    // SAFETY: the description and class name outlive the call; registering
    // twice fails harmlessly and the existing class is used
    unsafe { RegisterClassExW(&raw const description) };
    // SAFETY: a message-only window of the class above
    let window = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            ptr::null_mut(),
            instance,
            ptr::null(),
        )
    };
    if window.is_null() {
        return Err(Win32Error::platform("CreateWindowExW"));
    }
    Ok(window)
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let handled = match message {
        WM_COMMAND_READY => with_state(InputState::drain),
        WM_HOTKEY => with_state(|state| state.hotkey(wparam)),
        WM_CLIPBOARDUPDATE => with_state(InputState::clipboard_changed),
        WM_INPUT => {
            with_state(|state| {
                state
                    .trigger
                    .raw_input(ptr::with_exposed_provenance_mut(lparam.cast_unsigned()));
            });
            // Default handling frees the input data
            false
        }
        WM_STOP => {
            // SAFETY: the window belongs to this thread
            unsafe { DestroyWindow(window) };
            // SAFETY: ends this thread's message loop
            unsafe { PostQuitMessage(0) };
            true
        }
        _ => false,
    };
    if handled {
        0
    } else {
        // SAFETY: default handling for a message of this window
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }
}

/// Runs `f` on the thread's state; a nested call finds it borrowed and
/// does nothing
fn with_state(f: impl FnOnce(&mut InputState)) -> bool {
    STATE.with(|cell| {
        if let Ok(mut state) = cell.try_borrow_mut()
            && let Some(state) = state.as_mut()
        {
            f(state);
        }
    });
    true
}

struct InputState {
    window: HWND,
    sink: SharedSink,
    shared: Arc<Shared>,
    commands: mpsc::Receiver<Command>,
    bindings: Vec<HotkeyBinding>,
    registered: Vec<bool>,
    scope: bool,
    presses: u64,
    /// The sequence and chord of the last delivered press
    last: Option<(u64, Chord)>,
    executor: Executor,
    trigger: HeldTrigger,
}

impl InputState {
    fn new(
        window: HWND,
        sink: SharedSink,
        shared: Arc<Shared>,
        commands: mpsc::Receiver<Command>,
    ) -> Self {
        Self {
            window,
            sink,
            shared,
            commands,
            bindings: Vec::new(),
            registered: Vec::new(),
            scope: false,
            presses: 0,
            last: None,
            executor: Executor::default(),
            trigger: HeldTrigger::new(window),
        }
    }

    fn drain(&mut self) {
        while let Ok(command) = self.commands.try_recv() {
            match command {
                Command::Bind(bindings, reply) => {
                    let result = self.bind(bindings);
                    let _ = reply.send(result);
                }
                Command::Scope(scope) => self.set_scope(scope),
                Command::Inject {
                    injection,
                    sequence,
                } => self.inject(&injection, sequence),
                Command::ReleaseModifiers => self.executor.release(&mut SystemKeyboard {
                    shared: &self.shared,
                }),
            }
        }
    }

    /// Replaces the bindings, probing each chord so conflicts surface now
    fn bind(&mut self, bindings: Vec<HotkeyBinding>) -> Result<(), PlatformError> {
        self.unregister_all();
        self.registered = vec![false; bindings.len()];
        self.bindings = bindings;
        let conflict = self.register_all();
        if !self.scope {
            self.unregister_all();
        }
        conflict.map_or(Ok(()), |id| Err(PlatformError::HotkeyConflict(id)))
    }

    fn set_scope(&mut self, scope: bool) {
        if scope == self.scope {
            return;
        }
        self.scope = scope;
        if scope {
            let _ = self.register_all();
        } else {
            self.unregister_all();
        }
    }

    /// Registers every binding not yet registered; returns the first that
    /// another application owns or that has no key code
    fn register_all(&mut self) -> Option<HotkeyId> {
        let mut conflict = None;
        for index in 0..self.bindings.len() {
            if !self.register(index) {
                conflict = conflict.or_else(|| self.bindings.get(index).map(|binding| binding.id));
            }
        }
        conflict
    }

    fn register(&mut self, index: usize) -> bool {
        let (Some(binding), Some(registered)) =
            (self.bindings.get(index), self.registered.get_mut(index))
        else {
            return false;
        };
        if *registered {
            return true;
        }
        let (Some(key), Ok(id)) = (virtual_key(binding.chord.key), i32::try_from(index)) else {
            return false;
        };
        let modifiers = hotkey_modifiers(binding.chord.modifiers);
        // SAFETY: the window belongs to this thread
        *registered = unsafe { RegisterHotKey(self.window, id, modifiers, u32::from(key)) } != 0;
        *registered
    }

    fn unregister(&mut self, index: usize) {
        if let (Some(registered), Ok(id)) = (self.registered.get_mut(index), i32::try_from(index))
            && *registered
        {
            // SAFETY: registered on this window by this thread
            unsafe { UnregisterHotKey(self.window, id) };
            *registered = false;
        }
    }

    fn unregister_all(&mut self) {
        for index in 0..self.registered.len() {
            self.unregister(index);
        }
    }

    fn hotkey(&mut self, wparam: WPARAM) {
        let Some(binding) = self.bindings.get(wparam).copied() else {
            return;
        };
        // SAFETY: no arguments; the time of the message being handled
        let time = unsafe { GetMessageTime() }.cast_unsigned();
        if virtual_key(binding.chord.key).is_some_and(|key| self.trigger.is_repeat(key, time)) {
            return;
        }
        self.presses = self.presses.saturating_add(1);
        self.last = Some((self.presses, binding.chord));
        let _ = self.sink.push(PlatformEvent::Hotkey(HotkeyPress {
            hotkey: binding.id,
            press: KeyPress::new(self.presses),
        }));
    }

    fn clipboard_changed(&mut self) {
        let _ = self.sink.push(PlatformEvent::ClipboardChanged {
            sequence: Some(clipboard::sequence()),
            owner: clipboard::owner(&self.shared),
        });
    }

    fn inject(&mut self, injection: &Injection, sequence: u64) {
        let trigger = self
            .last
            .filter(|(last, _)| *last == sequence)
            .map(|(_, chord)| chord);
        // Bindings on the injected chord would swallow the keystroke and
        // report it as a press
        let suspended: Vec<usize> = (0..self.bindings.len())
            .filter(|index| {
                self.bindings
                    .get(*index)
                    .is_some_and(|binding| injects(injection, binding.chord))
                    && self.registered.get(*index).copied().unwrap_or(false)
            })
            .collect();
        for index in &suspended {
            self.unregister(*index);
        }
        if let Some(key) = trigger.and_then(|chord| virtual_key(chord.key)) {
            self.trigger.watch(key);
        }
        let mut keyboard = SystemKeyboard {
            shared: &self.shared,
        };
        // An abandoned copy shows as the clipboard never changing
        let _ = self
            .executor
            .run(&plan(injection, trigger, &held()), &mut keyboard);
        if self.scope && !suspended.is_empty() {
            // `SendInput` returns before Windows matches hotkeys
            thread::sleep(REARM_DELAY);
            for index in suspended {
                self.register(index);
            }
        }
    }
}

/// Whether `injection` types `chord`: the copy shortcut with or without Alt,
/// or the Enter that opens and sends chat
fn injects(injection: &Injection, chord: Chord) -> bool {
    use sift_platform_api::{Key, Modifiers};
    let copy = Key::Character('c');
    match injection {
        Injection::CopyItem => chord.key == copy && chord.modifiers == Modifiers::CTRL,
        Injection::CopyItemAdvanced => {
            chord.key == copy && chord.modifiers == (Modifiers::CTRL | Modifiers::ALT)
        }
        Injection::ChatText(_) => chord.key == Key::Enter && chord.modifiers == Modifiers::NONE,
    }
}
