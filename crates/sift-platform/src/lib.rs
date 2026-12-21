//! Layer 5 platform facade
//!
//! Runtime backend selection ([`select_backend`]), focus arbitration
//! ([`FocusArbiter`], [`GameSession`]) and coordinate conversion
//! ([`coords`]). OS adapters join behind `cfg(target_os)` as their tasks
//! land. See
//! [ADR 0006](https://github.com/kristoferssolo/sift/blob/main/docs/adr/0006-platform-abstraction.md).
pub mod coords;
mod focus_arbiter;
mod selection;
mod session;

pub use crate::{
    focus_arbiter::{FocusArbiter, FocusChange},
    selection::{
        BackendChoice, Compositor, Environment, GameDisplay, GameLink, MIN_LAYER_SHELL, Os,
        Protocols, Reason, SessionType, Surface, select_backend,
    },
    session::GameSession,
};
