//! The tracker's [`Desktop`] queries, answered by Win32
//!
//! Runs on the tracker thread, which is `PerMonitorV2` DPI aware, so every
//! rectangle is in physical pixels.
use std::ptr;

use sift_platform_api::PhysicalRect;
use windows_sys::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT},
        Graphics::Gdi::{
            ClientToScreen, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR,
            MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        },
        System::Threading::{
            GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
        },
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            WindowsAndMessaging::{
                GetClassNameW, GetClientRect, GetForegroundWindow, GetWindowTextLengthW,
                GetWindowTextW, GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindow,
            },
        },
    },
    core::BOOL,
};

use crate::{
    geometry::{BASE_DPI, Monitor, OutputIds},
    native::util::{from_wide, hwnd, raw, size_of_u32},
    tracker::{Desktop, Geometry, Identity, RawWindow},
};

/// Win32 answers to the tracker's questions
#[derive(Debug, Default)]
pub(super) struct Win32Desktop {
    outputs: OutputIds,
}

impl Desktop for Win32Desktop {
    fn foreground(&mut self) -> Option<RawWindow> {
        // SAFETY: no arguments; returns null when no window has focus
        raw(unsafe { GetForegroundWindow() })
    }

    fn identify(&mut self, window: RawWindow) -> Option<Identity> {
        let handle = hwnd(window);
        // SAFETY: IsWindow accepts any value and reports whether it is a window
        if unsafe { IsWindow(handle) } == 0 {
            return None;
        }
        let mut process = 0;
        // SAFETY: `process` outlives the call
        let thread = unsafe { GetWindowThreadProcessId(handle, &raw mut process) };
        if thread == 0 {
            return None;
        }
        // SAFETY: no arguments
        let own = process == unsafe { GetCurrentProcessId() };
        Some(Identity {
            class: class_name(handle),
            title: title(handle),
            executable: executable(process),
            thread,
            process,
            own,
            // SAFETY: a window handle checked above; a stale one returns false
            hung: unsafe { IsHungAppWindow(handle) } != 0,
        })
    }

    fn geometry(&mut self, window: RawWindow) -> Option<Geometry> {
        let handle = hwnd(window);
        if self.is_minimized(window) {
            return None;
        }
        let mut rect = RECT::default();
        // SAFETY: `rect` outlives the call
        if unsafe { GetClientRect(handle, &raw mut rect) } == 0 {
            return None;
        }
        let mut origin = POINT::default();
        // SAFETY: `origin` outlives the call
        if unsafe { ClientToScreen(handle, &raw mut origin) } == 0 {
            return None;
        }
        let width = u32::try_from(rect.right).ok().filter(|width| *width > 0)?;
        let height = u32::try_from(rect.bottom)
            .ok()
            .filter(|height| *height > 0)?;
        // SAFETY: NEAREST always returns a monitor for any window handle
        let monitor = unsafe { MonitorFromWindow(handle, MONITOR_DEFAULTTONEAREST) };
        Some(Geometry {
            client: PhysicalRect {
                x: origin.x,
                y: origin.y,
                width,
                height,
            },
            monitor: self.monitor(monitor)?,
        })
    }

    fn is_minimized(&mut self, window: RawWindow) -> bool {
        // SAFETY: IsIconic accepts any window handle
        unsafe { IsIconic(hwnd(window)) != 0 }
    }

    fn monitors(&mut self) -> Vec<Monitor> {
        let mut handles: Vec<HMONITOR> = Vec::new();
        let data = LPARAM::try_from((&raw mut handles).expose_provenance()).unwrap_or(0);
        // SAFETY: the callback only runs during the call, while `handles`
        // is alive, and casts `data` back to it
        unsafe { EnumDisplayMonitors(ptr::null_mut(), ptr::null(), Some(collect_monitor), data) };
        let mut monitors: Vec<Monitor> = handles
            .into_iter()
            .filter_map(|handle| self.monitor(handle))
            .collect();
        monitors.sort_by_key(|monitor| monitor.id);
        monitors
    }
}

impl Win32Desktop {
    fn monitor(&mut self, handle: HMONITOR) -> Option<Monitor> {
        let mut info = MONITORINFO {
            cbSize: size_of_u32::<MONITORINFO>(),
            ..MONITORINFO::default()
        };
        // SAFETY: `info` outlives the call and its size field is set
        if unsafe { GetMonitorInfoW(handle, &raw mut info) } == 0 {
            return None;
        }
        let (mut dpi, mut unused) = (BASE_DPI, BASE_DPI);
        // SAFETY: both outputs outlive the call; on failure 96 DPI stands
        let result =
            unsafe { GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &raw mut dpi, &raw mut unused) };
        if result < 0 {
            dpi = BASE_DPI;
        }
        let rect = info.rcMonitor;
        Some(Monitor {
            id: self.outputs.id(handle.expose_provenance()),
            physical: PhysicalRect {
                x: rect.left,
                y: rect.top,
                width: u32::try_from(rect.right.checked_sub(rect.left)?).ok()?,
                height: u32::try_from(rect.bottom.checked_sub(rect.top)?).ok()?,
            },
            dpi,
        })
    }
}

unsafe extern "system" fn collect_monitor(
    monitor: HMONITOR,
    _dc: HDC,
    _clip: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let handles = ptr::with_exposed_provenance_mut::<Vec<HMONITOR>>(data.cast_unsigned());
    // SAFETY: `data` is the address of the vector `monitors` passed in,
    // which outlives EnumDisplayMonitors
    if let Some(handles) = unsafe { handles.as_mut() } {
        handles.push(monitor);
    }
    1
}

fn class_name(window: HWND) -> String {
    let mut buffer = [0_u16; 256];
    let capacity = i32::try_from(buffer.len()).unwrap_or(0);
    // SAFETY: the buffer holds `capacity` units
    let len = unsafe { GetClassNameW(window, buffer.as_mut_ptr(), capacity) };
    from_wide(&buffer, len)
}

fn title(window: HWND) -> String {
    // SAFETY: any window handle
    let len = unsafe { GetWindowTextLengthW(window) };
    let capacity = usize::try_from(len)
        .unwrap_or(0)
        .saturating_add(1)
        .min(1024);
    let mut buffer = vec![0_u16; capacity];
    let capacity = i32::try_from(buffer.len()).unwrap_or(0);
    // SAFETY: the buffer holds `capacity` units
    let copied = unsafe { GetWindowTextW(window, buffer.as_mut_ptr(), capacity) };
    from_wide(&buffer, copied)
}

/// The image path of `process`, or `None` when it denies the query
fn executable(process: u32) -> Option<String> {
    // SAFETY: a plain query; a null handle is checked below
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process) };
    if handle.is_null() {
        return None;
    }
    let mut buffer = [0_u16; 1024];
    let mut len = u32::try_from(buffer.len()).unwrap_or(0);
    // SAFETY: the buffer holds `len` units and `len` outlives the call
    let ok = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            buffer.as_mut_ptr(),
            &raw mut len,
        )
    };
    // SAFETY: the handle was opened above and is closed once
    unsafe { CloseHandle(handle) };
    (ok != 0).then(|| from_wide(&buffer, i32::try_from(len).unwrap_or(0)))
}
