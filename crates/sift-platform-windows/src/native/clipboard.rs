//! Clipboard text with sequence numbers and owners
//!
//! Each call opens the clipboard once; retrying a busy clipboard is
//! `sift-core` policy. Sift's own writes are owned by the input thread's
//! window, so change events and reads report them as [`ClipboardOwner::Sift`],
//! and they carry the formats that keep them out of clipboard history and
//! cloud sync.
use std::{ptr, slice};

use sift_platform_api::{ClipboardOwner, ClipboardSequence, ClipboardText, PlatformError};
use windows_sys::Win32::{
    Foundation::{GlobalFree, HANDLE, HWND},
    System::{
        DataExchange::{
            CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardOwner,
            GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
            RegisterClipboardFormatW, SetClipboardData,
        },
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
        Ole::CF_UNICODETEXT,
        Threading::GetCurrentProcessId,
    },
    UI::WindowsAndMessaging::GetWindowThreadProcessId,
};

use crate::{
    clipboard::owner_of,
    native::{
        Shared,
        util::{Win32Error, wide},
    },
};

/// The current clipboard sequence number
pub(super) fn sequence() -> ClipboardSequence {
    // SAFETY: no arguments
    ClipboardSequence(u64::from(unsafe { GetClipboardSequenceNumber() }))
}

/// Who owns the clipboard now
pub(super) fn owner(shared: &Shared) -> ClipboardOwner {
    // SAFETY: no arguments; null when no window owns the clipboard
    let window = unsafe { GetClipboardOwner() };
    let process = (!window.is_null()).then(|| {
        let mut process = 0;
        // SAFETY: `process` outlives the call
        unsafe { GetWindowThreadProcessId(window, &raw mut process) };
        process
    });
    // SAFETY: no arguments
    let own = unsafe { GetCurrentProcessId() };
    owner_of(process, own, shared.game_process())
}

/// Holds the clipboard open and closes it on drop
struct Open;

impl Open {
    fn new(owner: HWND) -> Result<Self, PlatformError> {
        // SAFETY: a null or live window handle; failure means another
        // process holds the clipboard
        if unsafe { OpenClipboard(owner) } == 0 {
            return Err(PlatformError::Busy);
        }
        Ok(Self)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: this thread opened the clipboard in `Open::new`
        unsafe { CloseClipboard() };
    }
}

/// Reads the clipboard text, if any
pub(super) fn read_text(shared: &Shared) -> Result<Option<ClipboardText>, PlatformError> {
    let _open = Open::new(ptr::null_mut())?;
    let sequence = Some(sequence());
    let owner = owner(shared);
    let format = u32::from(CF_UNICODETEXT);
    // SAFETY: the clipboard is open on this thread
    if unsafe { IsClipboardFormatAvailable(format) } == 0 {
        return Ok(None);
    }
    // SAFETY: the clipboard is open; the handle stays owned by the clipboard
    let handle = unsafe { GetClipboardData(format) };
    if handle.is_null() {
        return Ok(None);
    }
    let text = locked_text(handle).ok_or_else(|| Win32Error::platform("GlobalLock"))?;
    Ok(Some(ClipboardText {
        text,
        sequence,
        owner,
    }))
}

/// The UTF-16 text in a clipboard memory handle, up to its first NUL
fn locked_text(handle: HANDLE) -> Option<String> {
    // SAFETY: a clipboard memory handle returned by GetClipboardData
    let data = unsafe { GlobalLock(handle) }.cast::<u16>();
    if data.is_null() {
        return None;
    }
    // SAFETY: the same handle; the size is the allocation in bytes
    let units = unsafe { GlobalSize(handle) }
        .checked_div(size_of::<u16>())
        .unwrap_or(0);
    // SAFETY: the lock gives `units` readable UTF-16 units until unlocked
    let units = unsafe { slice::from_raw_parts(data, units) };
    let end = units
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(units.len());
    let text = String::from_utf16_lossy(units.get(..end).unwrap_or_default());
    // SAFETY: locked above; nothing borrows the data after this
    unsafe { GlobalUnlock(handle) };
    Some(text)
}

/// Replaces the clipboard with `text`, owned by `owner`
pub(super) fn write_text(owner: HWND, text: &str) -> Result<(), PlatformError> {
    let units = wide(text);
    let _open = Open::new(owner)?;
    // SAFETY: the clipboard is open on this thread
    if unsafe { EmptyClipboard() } == 0 {
        return Err(Win32Error::platform("EmptyClipboard"));
    }
    set(u32::from(CF_UNICODETEXT), &units)?;
    // Best effort: older systems without clipboard history ignore them
    let off = 0_u32.to_ne_bytes();
    for (name, data) in [
        (
            "ExcludeClipboardContentFromMonitorProcessing",
            off.as_slice(),
        ),
        ("CanIncludeInClipboardHistory", off.as_slice()),
        ("CanUploadToCloudClipboard", off.as_slice()),
    ] {
        let name = wide(name);
        // SAFETY: a NUL-terminated name
        let format = unsafe { RegisterClipboardFormatW(name.as_ptr()) };
        if format != 0 {
            let _ = set(format, data);
        }
    }
    Ok(())
}

/// Copies `data` into a movable allocation and hands it to the clipboard
fn set<T: Copy>(format: u32, data: &[T]) -> Result<(), PlatformError> {
    let bytes = size_of_val(data);
    // SAFETY: a plain allocation, checked below
    let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.max(1)) };
    if memory.is_null() {
        return Err(Win32Error::platform("GlobalAlloc"));
    }
    // SAFETY: the allocation above; null is checked
    let target = unsafe { GlobalLock(memory) };
    if target.is_null() {
        // SAFETY: allocated above and not handed to the clipboard
        unsafe { GlobalFree(memory) };
        return Err(Win32Error::platform("GlobalLock"));
    }
    // SAFETY: the allocation holds at least `bytes` bytes and does not
    // overlap `data`
    unsafe {
        ptr::copy_nonoverlapping(data.as_ptr().cast::<u8>(), target.cast::<u8>(), bytes);
        GlobalUnlock(memory);
    }
    // SAFETY: the clipboard is open and emptied by this thread; on success
    // the clipboard owns the memory
    if unsafe { SetClipboardData(format, memory) }.is_null() {
        let error = Win32Error::platform("SetClipboardData");
        // SAFETY: the clipboard refused it, so the memory is still ours
        unsafe { GlobalFree(memory) };
        return Err(error);
    }
    Ok(())
}
