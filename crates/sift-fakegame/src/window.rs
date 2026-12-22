//! The Win32 window of the fake game
use std::{
    cell::{Cell, RefCell},
    io::{self, Write as _},
    ptr, thread,
    time::Duration,
};

use windows_sys::Win32::{
    Foundation::{GlobalFree, HWND, LPARAM, LRESULT, WPARAM},
    System::{
        DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
        LibraryLoader::GetModuleHandleW,
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        Ole::CF_UNICODETEXT,
    },
    UI::{
        Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_RETURN},
        WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, KillTimer, MSG,
            PostQuitMessage, RegisterClassExW, SW_SHOW, SetTimer, ShowWindow, TranslateMessage,
            WM_CHAR, WM_DESTROY, WM_KEYDOWN, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSEXW,
            WS_OVERLAPPEDWINDOW,
        },
    },
};

use crate::options::{ADVANCED_ITEM, BASIC_ITEM, Options};

const COPY_TIMER: usize = 1;
const VK_C: usize = 0x43;

thread_local! {
    static LATENCY_MS: Cell<u32> = const { Cell::new(0) };
    /// Whether the pending copy is advanced
    static PENDING: Cell<Option<bool>> = const { Cell::new(None) };
    /// The line typed so far while chat is open
    static CHAT: RefCell<Option<Vec<u16>>> = const { RefCell::new(None) };
}

/// Opens the window and pumps messages until it closes
///
/// # Errors
///
/// Returns a message when the window class or window cannot be created.
pub fn run(options: &Options) -> Result<(), String> {
    LATENCY_MS.set(options.latency_ms);
    let class = wide(&options.class);
    let title = wide(&options.title);
    // SAFETY: null asks for this executable's module
    let instance = unsafe { GetModuleHandleW(ptr::null()) };
    let description = WNDCLASSEXW {
        cbSize: u32::try_from(size_of::<WNDCLASSEXW>()).unwrap_or(0),
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        ..WNDCLASSEXW::default()
    };
    // SAFETY: the description and class name outlive the call
    if unsafe { RegisterClassExW(&raw const description) } == 0 {
        return Err("RegisterClassExW failed".into());
    }
    let [x, y, width, height] = options.rect;
    // SAFETY: a top-level window of the class registered above
    let window = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            x,
            y,
            width,
            height,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        )
    };
    if window.is_null() {
        return Err("CreateWindowExW failed".into());
    }
    // SAFETY: the window created above
    unsafe { ShowWindow(window, SW_SHOW) };
    say(&format!("ready {:#x}", window.expose_provenance()));
    let mut message = MSG::default();
    // SAFETY: `message` outlives each call; the loop ends on WM_QUIT
    while unsafe { GetMessageW(&raw mut message, ptr::null_mut(), 0, 0) } > 0 {
        // SAFETY: a message just retrieved for this thread
        unsafe {
            TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
    }
    Ok(())
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_KEYDOWN | WM_SYSKEYDOWN if wparam == VK_C && held(VK_CONTROL) => {
            PENDING.set(Some(held(VK_MENU)));
            let latency = LATENCY_MS.get();
            if latency == 0 {
                copy(window);
            } else {
                // SAFETY: a timer on this thread's window
                unsafe { SetTimer(window, COPY_TIMER, latency, None) };
            }
            0
        }
        WM_KEYDOWN if wparam == usize::from(VK_RETURN) => {
            toggle_chat();
            0
        }
        WM_CHAR => {
            type_into_chat(wparam);
            0
        }
        WM_TIMER if wparam == COPY_TIMER => {
            // SAFETY: the timer set above
            unsafe { KillTimer(window, COPY_TIMER) };
            copy(window);
            0
        }
        WM_DESTROY => {
            // SAFETY: ends this thread's message loop
            unsafe { PostQuitMessage(0) };
            0
        }
        // SAFETY: default handling for this window's message
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

/// Opens chat, or sends the typed line and closes it
fn toggle_chat() {
    match CHAT.take() {
        Some(line) => say(&format!("chat {}", String::from_utf16_lossy(&line))),
        None => CHAT.set(Some(Vec::new())),
    }
}

/// Adds a printable character while chat is open
fn type_into_chat(character: WPARAM) {
    CHAT.with_borrow_mut(|line| {
        if let (Some(line), Ok(unit @ 0x20..)) = (line, u16::try_from(character)) {
            line.push(unit);
        }
    });
}

fn held(key: u16) -> bool {
    // SAFETY: reads this thread's key state
    unsafe { GetKeyState(i32::from(key)) < 0 }
}

/// Writes the pending item text, owned by the game window
fn copy(window: HWND) {
    let Some(advanced) = PENDING.take() else {
        return;
    };
    let text = if advanced { ADVANCED_ITEM } else { BASIC_ITEM };
    let written = (0..10).any(|_| {
        let done = write_clipboard(window, text);
        if !done {
            thread::sleep(Duration::from_millis(5));
        }
        done
    });
    let kind = if advanced { "advanced" } else { "basic" };
    let outcome = if written { "copy" } else { "copy-failed" };
    say(&format!("{outcome} {kind}"));
}

fn write_clipboard(window: HWND, text: &str) -> bool {
    let units = wide(text);
    let bytes = size_of_val(units.as_slice());
    // SAFETY: opening with this thread's window makes it the owner
    if unsafe { OpenClipboard(window) } == 0 {
        return false;
    }
    // SAFETY: the clipboard is open on this thread; the memory is freed
    // unless the clipboard takes it
    let written = unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes);
        let target = GlobalLock(memory);
        let ok = !memory.is_null() && !target.is_null() && EmptyClipboard() != 0;
        if !target.is_null() {
            ptr::copy_nonoverlapping(units.as_ptr(), target.cast::<u16>(), units.len());
            GlobalUnlock(memory);
        }
        let taken = ok && !SetClipboardData(u32::from(CF_UNICODETEXT), memory).is_null();
        if !taken && !memory.is_null() {
            GlobalFree(memory);
        }
        taken
    };
    // SAFETY: opened above on this thread
    unsafe { CloseClipboard() };
    written
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// One line on stdout for the test driving the fake game
fn say(line: &str) {
    let mut stdout = io::stdout().lock();
    let _ = writeln!(stdout, "{line}");
    let _ = stdout.flush();
}
