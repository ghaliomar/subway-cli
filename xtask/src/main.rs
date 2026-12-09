//! Maintenance commands for subway-cli, run as `cargo xtask <command>`.
//!
//! These are tools for the people who maintain the project, such as regenerating the
//! bundled data. They're a separate crate (the "xtask" pattern) so their dependencies
//! never reach the published `subway` binary, and so they need nothing installed beyond
//! Cargo.

mod refresh_data;

use std::path::PathBuf;

use clap::{Parser, Subcommand};

/// Maintenance commands for subway-cli.
#[derive(Parser)]
#[command(name = "cargo xtask")]
struct Cli {
    /// The command to run.
    #[command(subcommand)]
    command: Command,
}

/// The available commands.
#[derive(Subcommand)]
enum Command {
    /// Regenerate the headsign and stop tables in data/ from the MTA's static GTFS.
    ///
    /// Prints what changed. Review the diff and commit it like any other change.
    RefreshData {
        /// Read this GTFS zip instead of downloading the current one.
        #[arg(long, value_name = "ZIP")]
        from: Option<PathBuf>,
    },
}

fn main() -> anyhow::Result<()> {
    match Cli::parse().command {
        Command::RefreshData { from } => refresh_data::run(from.as_deref()),
    }
}
