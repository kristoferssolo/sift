//! Layer 5 Windows platform adapter
//!
//! See [ADR 0006](https://github.com/kristoferssolo/sift/blob/main/docs/adr/0006-platform-abstraction.md)
//! and the Windows research in `docs/research/05-windows-overlay.md`.
//!
//! The policy-free logic is plain Rust that builds and tests on every OS:
//! game identification ([`classify`]), the `WinEvent` tracker as a sans-IO
//! state machine ([`tracker`]), DPI math ([`geometry`]), key tables
//! ([`keys`]), the injection planner and executor ([`plan`], [`execute`]),
//! held hotkey tracking ([`held`]), clipboard owner classification
//! ([`clipboard`]) and overlay style enforcement ([`style`]).
//!
//! On Windows, `WindowsBackend` implements every `sift-platform-api` trait:
//!
//! - A tracker thread runs `SetWinEventHook` callbacks and a 250 ms
//!   fallback timer through the [`tracker::Tracker`].
//! - An input thread owns a message-only window for `RegisterHotKey`
//!   (registered only while the game or a Sift window has focus),
//!   `WM_CLIPBOARDUPDATE`, and the timed `SendInput` scan-code sequences.
//! - Clipboard reads and writes open the clipboard once per call; reads
//!   carry `GetClipboardSequenceNumber` and the owner, and Sift's writes are
//!   kept out of clipboard history.
//!
//! `OverlayWindow` styles a window the shell created: persistent
//! topmost, tool and no-activate extended styles through a subclass,
//! `SW_SHOWNA` show, DWM cloak hide, physical `SetWindowPos` placement and
//! `SetWindowRgn` click-through regions. It does not touch rendering.
//!
//! # Transparency
//!
//! The overlay renders opaque on DX12 until `DirectComposition` lands as its
//! own roadmap task. iced 0.14 builds its wgpu instance from
//! `InstanceDescriptor { backends, flags, ..Default::default() }` and never
//! calls `with_env()`, so wgpu 27's `Dx12SwapchainKind::DxgiFromVisual`, the
//! only DX12 swapchain that reports premultiplied alpha, cannot be selected
//! from outside, and iced prefers `PostMultiplied` over `PreMultiplied`. A
//! Sift-owned compositor could reuse the public `iced_wgpu::Engine`,
//! `Renderer` and `window::compositor::present`, but iced's programs are
//! bound to `iced::Renderer`, so it would need a renderer newtype and a
//! custom `iced_winit` program. The planned fix is a Windows-only patch of
//! `iced_wgpu`.
pub mod classify;
pub mod clipboard;
pub mod execute;
pub mod geometry;
pub mod held;
pub mod keys;
pub mod plan;
pub mod style;
pub mod tracker;

#[cfg(target_os = "windows")]
mod native;

#[cfg(target_os = "windows")]
pub use crate::native::{OverlayWindow, WindowsBackend, enable_per_monitor_dpi};
pub use crate::tracker::RawWindow;
