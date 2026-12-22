//! Windows integration tests: the backend against `sift-fakegame`
//!
//! Each test takes a cross-process lock, because nextest runs tests in
//! parallel processes that share one desktop, foreground and clipboard.
//! Every wait is bounded by [`TIMEOUT`]. The root holds the shared harness:
//! a recording sink, the fake game process, focus and the lock.
#![cfg(test)]
#![cfg(target_os = "windows")]

mod input;
mod overlay;
mod tracking;

use std::{
    fs::{self, File},
    io::{BufRead as _, BufReader},
    process::{Child, Command, Stdio},
    sync::{Arc, Condvar, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use sift_platform_api::{EventSink, PlatformEvent, SinkError};
use sift_platform_windows::RawWindow;
use tempfile::TempDir;
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_MENU,
        },
        WindowsAndMessaging::{GetForegroundWindow, PostMessageW, SetForegroundWindow, WM_CLOSE},
    },
};

/// How long any single expectation may take
const TIMEOUT: Duration = Duration::from_secs(5);

/// Records every event and wakes waiters
#[derive(Default)]
struct Recorder {
    events: Mutex<Vec<PlatformEvent>>,
    changed: Condvar,
}

impl EventSink for Recorder {
    fn push(&self, event: PlatformEvent) -> Result<(), SinkError> {
        self.events.lock().unwrap().push(event);
        self.changed.notify_all();
        Ok(())
    }
}

impl Recorder {
    fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Forgets what was recorded so far
    fn clear(&self) {
        self.events.lock().unwrap().clear();
    }

    /// Waits until an event matches `find`, or panics with the recorded
    /// events after [`TIMEOUT`]
    fn expect<T>(&self, what: &str, mut find: impl FnMut(&PlatformEvent) -> Option<T>) -> T {
        self.wait(TIMEOUT, &mut find).unwrap_or_else(|| {
            // Formatted first: panicking with the lock held would poison it
            // and abort the backend's threads, hiding this message
            let seen = format!("{:#?}", self.events.lock().unwrap());
            panic!("no {what} within {TIMEOUT:?}; saw {seen}")
        })
    }

    /// Waits up to `timeout` for an event matching `find`
    fn wait<T>(
        &self,
        timeout: Duration,
        find: &mut impl FnMut(&PlatformEvent) -> Option<T>,
    ) -> Option<T> {
        let deadline = Instant::now().checked_add(timeout).unwrap();
        let mut events = self.events.lock().unwrap();
        loop {
            if let Some(found) = events.iter().find_map(&mut *find) {
                return Some(found);
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            events = self.changed.wait_timeout(events, left).unwrap().0;
        }
    }
}

/// Polls system state that has no event until `done`, or panics after
/// [`TIMEOUT`]
fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now().checked_add(TIMEOUT).unwrap();
    while !done() {
        assert!(Instant::now() < deadline, "not within {TIMEOUT:?}: {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// Serialises tests across nextest's processes: they share the desktop,
/// the foreground window and the clipboard
struct Serial(File);

fn serial() -> Serial {
    let path = std::env::temp_dir().join("sift-fakegame-tests.lock");
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .unwrap();
    file.lock().unwrap();
    Serial(file)
}

impl Drop for Serial {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// A running `sift-fakegame` under a game executable name
struct FakeGame {
    child: Child,
    window: RawWindow,
    lines: mpsc::Receiver<String>,
    _dir: TempDir,
}

impl FakeGame {
    /// Starts the fake game with `args` and waits for its window, which
    /// usually takes the foreground
    fn spawn(args: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("PathOfExile_x64.exe");
        fs::copy(env!("CARGO_BIN_EXE_sift-fakegame"), &exe).unwrap();
        let mut child = Command::new(&exe)
            .args(args)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sender, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    return;
                }
            }
        });
        let ready = lines.recv_timeout(TIMEOUT).expect("the fake game starts");
        let address = ready
            .strip_prefix("ready 0x")
            .and_then(|hex| usize::from_str_radix(hex, 16).ok())
            .unwrap_or_else(|| panic!("unexpected first line {ready:?}"));
        Self {
            child,
            window: RawWindow(address),
            lines,
            _dir: dir,
        }
    }

    /// Waits for the next stdout line
    fn line(&self) -> String {
        self.lines
            .recv_timeout(TIMEOUT)
            .expect("the fake game reports in time")
    }

    /// Closes the window and waits for the process to exit
    fn close(mut self) {
        // SAFETY: posting to another process's window is allowed
        unsafe { PostMessageW(hwnd(self.window), WM_CLOSE, 0, 0) };
        let deadline = Instant::now().checked_add(TIMEOUT).unwrap();
        while Instant::now() < deadline {
            if self.child.try_wait().unwrap().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("the fake game did not exit after WM_CLOSE");
    }
}

impl Drop for FakeGame {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn hwnd(window: RawWindow) -> HWND {
    std::ptr::with_exposed_provenance_mut(window.0)
}

fn foreground() -> usize {
    // SAFETY: no arguments
    unsafe { GetForegroundWindow() }.expose_provenance()
}

/// Brings `window` to the foreground, tapping Alt first so this process
/// may take the foreground lock
fn focus(window: RawWindow) {
    for _ in 0..40 {
        if foreground() == window.0 {
            return;
        }
        tap(VK_MENU);
        // SAFETY: a window handle; may fail, and the loop retries
        unsafe { SetForegroundWindow(hwnd(window)) };
        thread::sleep(Duration::from_millis(50));
    }
    panic!("could not bring {window:?} to the foreground");
}

/// Presses and releases one virtual key
fn tap(key: u16) {
    send(&[(key, true), (key, false)]);
}

/// Sends virtual-key presses and releases in order
fn send(keys: &[(u16, bool)]) {
    let inputs: Vec<INPUT> = keys
        .iter()
        .map(|(key, down)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: *key,
                    wScan: 0,
                    dwFlags: if *down { 0 } else { KEYEVENTF_KEYUP },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        })
        .collect();
    let count = u32::try_from(inputs.len()).unwrap();
    let size = i32::try_from(size_of::<INPUT>()).unwrap();
    // SAFETY: a slice of initialised inputs of the declared size
    unsafe { SendInput(count, inputs.as_ptr(), size) };
}
