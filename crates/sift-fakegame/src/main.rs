//! A stand-in game window for Sift's Windows integration tests
//!
//! Registers the game's window class with a game title, so Sift's tracker
//! attaches to it when the binary runs under a game executable name.
//! Ctrl+C and Ctrl+Alt+C put a basic or advanced item text on the
//! clipboard, owned by the window, after an optional latency. It prints
//! `ready <hwnd>` once the window exists, then one line per copy, and exits
//! when the window closes.
pub mod options;
#[cfg(target_os = "windows")]
pub mod window;

use std::process::ExitCode;

use crate::options::Options;

fn main() -> ExitCode {
    let options = match Options::parse(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(2);
        }
    };
    run(&options)
}

#[cfg(target_os = "windows")]
fn run(options: &Options) -> ExitCode {
    match window::run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sift-fakegame: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn run(options: &Options) -> ExitCode {
    eprintln!(
        "sift-fakegame runs on Windows only (would open {:?})",
        options.title
    );
    ExitCode::FAILURE
}
