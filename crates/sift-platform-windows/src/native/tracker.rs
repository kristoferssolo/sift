//! The tracker thread: `WinEvent` hooks and the fallback timer
//!
//! Out-of-context hooks call back on the thread that installed them while
//! it pumps messages, so this thread owns the hooks, the [`Tracker`] and a
//! [`Win32Desktop`]. Global hooks cover foreground and minimise changes;
//! move and destroy hooks follow only the game's thread and a name-change
//! hook follows the foreground thread, as the tracker asks. The thread is
//! `PerMonitorV2` DPI aware whatever the process is, so geometry comes back
//! in physical pixels even before winit sets the process awareness.
//!
//! The hook setup and message loop are ported from `src/lib/windows.c` of
//! electron-overlay-window, MIT licensed, Copyright (c) 2020 Alexander
//! Drozdov, read at commit `0c5fdd4cbb6b17dadeecbc7405b6b97a95b92ae2` of
//! <https://github.com/SnosMe/electron-overlay-window>. See
//! `THIRD-PARTY-NOTICES.md`.
use std::{
    cell::RefCell,
    ptr,
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
};

use sift_platform_api::{PlatformError, PlatformEvent, SharedSink, SinkError};
use windows_sys::Win32::{
    Foundation::HWND,
    System::Threading::GetCurrentThreadId,
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
        HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
        WindowsAndMessaging::{
            CHILDID_SELF, EVENT_OBJECT_DESTROY, EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_NAMECHANGE, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
            EVENT_SYSTEM_MINIMIZESTART, FindWindowExW, GetMessageW, KillTimer, MSG, OBJID_WINDOW,
            PostThreadMessageW, SetTimer, WINEVENT_OUTOFCONTEXT, WM_QUIT, WM_TIMER,
        },
    },
};

use crate::{
    classify::GAME_CLASS,
    native::{
        Shared,
        desktop::Win32Desktop,
        input::{Command, InputSender},
        util::{Failure, raw, wide},
    },
    tracker::{Hooks, Signal, Tracker},
};

/// The fallback timer that catches missed foreground changes
const FALLBACK_TICK_MS: u32 = 250;

/// The running tracker thread; stops and joins on drop
pub(super) struct TrackerThread {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl TrackerThread {
    pub(super) fn spawn(
        sink: SharedSink,
        shared: Arc<Shared>,
        input: InputSender,
    ) -> Result<Self, PlatformError> {
        let (ready, started) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("sift-tracker".into())
            .spawn(move || run(sink, shared, input, &ready))
            .map_err(|error| PlatformError::Backend(Box::new(error)))?;
        let thread_id = started
            .recv()
            .map_err(|_| Failure::platform("the tracker thread exited during startup"))?;
        Ok(Self {
            thread_id,
            thread: Some(thread),
        })
    }
}

impl Drop for TrackerThread {
    fn drop(&mut self) {
        // SAFETY: posts WM_QUIT to the tracker thread's queue
        unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

thread_local! {
    static STATE: RefCell<Option<TrackerState>> = const { RefCell::new(None) };
}

fn run(sink: SharedSink, shared: Arc<Shared>, input: InputSender, ready: &mpsc::SyncSender<u32>) {
    // SAFETY: changes only this thread's DPI awareness
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let global = [
        install(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, 0),
        install(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, 0),
    ];
    // SAFETY: a thread timer with no window and no callback posts WM_TIMER
    let timer = unsafe { SetTimer(ptr::null_mut(), 0, FALLBACK_TICK_MS, None) };
    STATE.with_borrow_mut(|state| *state = Some(TrackerState::new(sink, shared, input)));
    // SAFETY: no arguments
    if ready.send(unsafe { GetCurrentThreadId() }).is_err() {
        return;
    }
    for window in game_windows() {
        handle(Signal::Candidate(window));
    }
    handle(Signal::Tick);
    let mut message = MSG::default();
    // SAFETY: `message` outlives each call; hooks call back while waiting
    while unsafe { GetMessageW(&raw mut message, ptr::null_mut(), 0, 0) } > 0 {
        if message.message == WM_TIMER {
            handle(Signal::Tick);
        }
    }
    // SAFETY: the timer and hooks were created on this thread
    unsafe { KillTimer(ptr::null_mut(), timer) };
    for hook in global {
        unhook(hook);
    }
    STATE.with_borrow_mut(|state| {
        if let Some(mut state) = state.take() {
            state.sync_hooks(Hooks::default());
            state.shared.set_game(None);
            let _ = state.input.send(Command::Scope(false));
        }
    });
}

/// Top-level windows of the game's class, for a game already running
fn game_windows() -> Vec<crate::tracker::RawWindow> {
    let class = wide(GAME_CLASS);
    let mut windows = Vec::new();
    let mut after: HWND = ptr::null_mut();
    loop {
        // SAFETY: a NUL-terminated class name; enumerates top-level windows
        after = unsafe { FindWindowExW(ptr::null_mut(), after, class.as_ptr(), ptr::null()) };
        match raw(after) {
            Some(window) if windows.len() < 16 => windows.push(window),
            _ => return windows,
        }
    }
}

fn install(min: u32, max: u32, thread: u32) -> HWINEVENTHOOK {
    // SAFETY: an out-of-context hook with a static callback; it calls back
    // on this thread while it pumps messages
    unsafe {
        SetWinEventHook(
            min,
            max,
            ptr::null_mut(),
            Some(hook_proc),
            0,
            thread,
            WINEVENT_OUTOFCONTEXT,
        )
    }
}

fn unhook(hook: HWINEVENTHOOK) {
    if !hook.is_null() {
        // SAFETY: a hook installed by this thread and not yet removed
        unsafe { UnhookWinEvent(hook) };
    }
}

unsafe extern "system" fn hook_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    object: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    let Some(window) = raw(window) else {
        return;
    };
    let itself = object == OBJID_WINDOW && child == i32::try_from(CHILDID_SELF).unwrap_or(0);
    let signal = match event {
        EVENT_SYSTEM_FOREGROUND => Signal::Foreground(window),
        EVENT_SYSTEM_MINIMIZESTART => Signal::MinimizeStart(window),
        EVENT_SYSTEM_MINIMIZEEND => Signal::MinimizeEnd(window),
        EVENT_OBJECT_LOCATIONCHANGE if itself => Signal::Location(window),
        EVENT_OBJECT_DESTROY if itself => Signal::Destroyed(window),
        EVENT_OBJECT_NAMECHANGE if itself => Signal::NameChanged(window),
        _ => return,
    };
    handle(signal);
}

fn handle(signal: Signal) {
    STATE.with(|cell| {
        if let Ok(mut state) = cell.try_borrow_mut()
            && let Some(state) = state.as_mut()
        {
            state.handle(signal);
        }
    });
}

/// Hooks installed for one thread
struct ThreadHooks {
    thread: u32,
    hooks: Vec<HWINEVENTHOOK>,
}

impl ThreadHooks {
    fn new(thread: u32, events: &[u32]) -> Self {
        Self {
            thread,
            hooks: events
                .iter()
                .map(|event| install(*event, *event, thread))
                .collect(),
        }
    }
}

impl Drop for ThreadHooks {
    fn drop(&mut self) {
        for hook in self.hooks.drain(..) {
            unhook(hook);
        }
    }
}

struct TrackerState {
    tracker: Tracker,
    desktop: Win32Desktop,
    sink: SharedSink,
    shared: Arc<Shared>,
    input: InputSender,
    game_hooks: Option<ThreadHooks>,
    name_hook: Option<ThreadHooks>,
    scope: bool,
    events: Vec<PlatformEvent>,
}

impl TrackerState {
    fn new(sink: SharedSink, shared: Arc<Shared>, input: InputSender) -> Self {
        Self {
            tracker: Tracker::default(),
            desktop: Win32Desktop::default(),
            sink,
            shared,
            input,
            game_hooks: None,
            name_hook: None,
            scope: false,
            events: Vec::new(),
        }
    }

    fn handle(&mut self, signal: Signal) {
        self.tracker
            .handle(signal, &mut self.desktop, &mut self.events);
        self.shared.set_game(self.tracker.game());
        // Queued before the events, so whoever sees the game gain focus can
        // rely on its hotkeys
        let scope = self.tracker.scope();
        if scope != self.scope && self.input.send(Command::Scope(scope)).is_ok() {
            self.scope = scope;
        }
        for event in self.events.drain(..) {
            if self.sink.push(event) == Err(SinkError::Closed) {
                break;
            }
        }
        self.sync_hooks(self.tracker.hooks());
    }

    fn sync_hooks(&mut self, wanted: Hooks) {
        if self.game_hooks.as_ref().map(|hooks| hooks.thread) != wanted.game_thread {
            self.game_hooks = wanted.game_thread.map(|thread| {
                ThreadHooks::new(thread, &[EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_DESTROY])
            });
        }
        if self.name_hook.as_ref().map(|hooks| hooks.thread) != wanted.foreground_thread {
            self.name_hook = wanted
                .foreground_thread
                .map(|thread| ThreadHooks::new(thread, &[EVENT_OBJECT_NAMECHANGE]));
        }
    }
}
