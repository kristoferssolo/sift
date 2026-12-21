//! Layer 6 composition root for the native overlay for Path of Exile and Path of Exile 2

use clap::Parser;
use color_eyre::eyre::Result;

use sift_game::Game;
use sift_shell::{Shell, ShellKind};
use sift_shell_winit::RegularWindow;

/// Native overlay for Path of Exile and Path of Exile 2
#[derive(Debug, Parser)]
#[command(name = "sift", version, about)]
struct Cli;

fn main() -> Result<()> {
    color_eyre::install()?;
    Cli::parse();
    let (handle, _channels) = sift_core::channels(Game::Poe1);
    let initial = *handle.snapshot.borrow();
    match sift_shell::select() {
        ShellKind::RegularWindow => RegularWindow(initial).run()?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }
}
