//! Small helpers shared by the Win32 modules: errors, handles and strings
use std::{error::Error, ffi::c_void, fmt, ptr};

use sift_platform_api::PlatformError;
use windows_sys::Win32::{Foundation::GetLastError, Foundation::HWND};

use crate::tracker::RawWindow;

/// A Win32 call that failed, with its `GetLastError` code
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Win32Error {
    pub(super) call: &'static str,
    pub(super) code: u32,
}

impl Win32Error {
    /// Captures the calling thread's last error for `call`
    pub(super) fn last(call: &'static str) -> Self {
        // SAFETY: GetLastError only reads the calling thread's error slot
        let code = unsafe { GetLastError() };
        Self { call, code }
    }

    /// The same failure as a [`PlatformError::Backend`]
    pub(super) fn platform(call: &'static str) -> PlatformError {
        PlatformError::Backend(Box::new(Self::last(call)))
    }
}

impl fmt::Display for Win32Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} failed with Win32 error {}", self.call, self.code)
    }
}

impl Error for Win32Error {}

/// A backend failure that has no Win32 error code
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Failure(pub(super) &'static str);

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl Error for Failure {}

impl Failure {
    pub(super) fn platform(message: &'static str) -> PlatformError {
        PlatformError::Backend(Box::new(Self(message)))
    }
}

/// A window handle as the integer [`RawWindow`] carries
pub(super) fn raw(window: HWND) -> Option<RawWindow> {
    let address = window.expose_provenance();
    (address != 0).then_some(RawWindow(address))
}

/// The window handle behind a [`RawWindow`]
pub(super) const fn hwnd(window: RawWindow) -> HWND {
    ptr::with_exposed_provenance_mut::<c_void>(window.0)
}

/// A NUL-terminated UTF-16 copy of `text`
pub(super) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// The UTF-16 text in `buffer` up to `len` units
pub(super) fn from_wide(buffer: &[u16], len: i32) -> String {
    let len = usize::try_from(len).unwrap_or(0).min(buffer.len());
    String::from_utf16_lossy(buffer.get(..len).unwrap_or_default())
}

/// The size of `T` as the `u32` and `i32` Win32 structures expect
pub(super) fn size_of_u32<T>() -> u32 {
    u32::try_from(size_of::<T>()).unwrap_or(u32::MAX)
}

pub(super) fn size_of_i32<T>() -> i32 {
    i32::try_from(size_of::<T>()).unwrap_or(i32::MAX)
}
