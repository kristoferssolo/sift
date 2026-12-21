//! Native overlay for Path of Exile and Path of Exile 2

use clap::Parser;
use color_eyre::eyre::Result;

/// Native overlay for Path of Exile and Path of Exile 2
#[derive(Debug, Parser)]
#[command(version, about)]
struct Cli;

fn main() -> Result<()> {
    color_eyre::install()?;
    Cli::parse();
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
