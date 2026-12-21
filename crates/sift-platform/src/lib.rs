//! Layer 5 platform facade
//!
//! Runtime backend selection ([`select_backend`]), focus arbitration
//! ([`FocusArbiter`], [`GameSession`]), coordinate conversion ([`coords`])
//! and the backends that work on every OS: [`RegularWindow`] for macOS and
//! as the fallback, and [`replay`] for recorded event fixtures. OS adapters
//! join behind `cfg(target_os)` as their tasks land. See
//! [ADR 0006](https://github.com/kristoferssolo/sift/blob/main/docs/adr/0006-platform-abstraction.md).
mod backend;
pub mod coords;
mod focus_arbiter;
mod selection;
mod session;

pub use crate::{
    backend::{RegularWindow, replay},
    focus_arbiter::{FocusArbiter, FocusChange},
    selection::{
        BackendChoice, Compositor, Environment, GameDisplay, GameLink, MIN_LAYER_SHELL, Os,
        Protocols, Reason, SessionType, Surface, select_backend,
    },
    session::GameSession,
};
