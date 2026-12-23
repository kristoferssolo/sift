//! Layer 0 platform contracts: traits, events, capabilities, geometry and surfaces
//!
//! See [ADR 0006](https://github.com/kristoferssolo/sift/blob/main/docs/adr/0006-platform-abstraction.md).
//! Adapters are synchronous and push [`PlatformEvent`]s into a non-blocking
//! [`EventSink`]; retries, timeouts, staleness and debouncing are `sift-core`
//! policy. Windows and outputs are opaque ids: no native handle appears in
//! this crate, and it depends on no OS crate, toolkit or runtime.
mod capabilities;
mod chord;
mod clipboard;
mod error;
mod event;
mod focus;
mod geometry;
mod input;
mod recovery;
mod surface;
mod window;

pub use crate::{
    capabilities::{
        Backend, Capabilities, ClickThrough, ClipboardAccess, HotkeyMode, Presentation, Tracking,
    },
    chord::UnknownChord,
    clipboard::{Clipboard, ClipboardOwner, ClipboardSequence, ClipboardText},
    error::{Feature, PlatformError},
    event::{EventSink, PlatformEvent, SharedSink, SinkError},
    focus::{FocusControl, FocusTarget},
    geometry::{LogicalRect, Output, OutputId, PhysicalRect, Placement, Scale},
    input::{
        Chord, HotkeyBinding, HotkeyId, HotkeyPress, HotkeyService, Injection, InputInjector, Key,
        KeyPress, Modifiers,
    },
    recovery::keep_visible,
    surface::{
        InputMode, KeyboardMode, SurfaceId, SurfacePlacement, SurfaceRect, SurfaceRole, SurfaceSpec,
    },
    window::{GameWindowId, GameWindowTracker, WindowEvent},
};
