//! The commands: glue between the library's core and the terminal.
//!
//! Each command takes its parsed arguments ([`cli`](crate::cli)), does its work with
//! the core modules, and writes to an [`Output`]: results to stdout, errors and notes
//! to stderr. A command that fails returns a [`CliError`], which knows its message and
//! exit code; the binary [reports](report) it.

pub mod alerts;
pub mod completions;
mod error;
pub mod fav;
mod output;
pub mod search;
pub mod show;
pub mod source;
mod table;
pub mod target;

pub use error::{CliError, EXIT_FAILURE, EXIT_USAGE, report, report_usage};
pub use output::{Output, Sink};

use crate::cli::{Cli, Command};

/// Runs the command `cli` asks for.
///
/// # Errors
///
/// Whatever stopped the command, to [`report`].
pub fn run(cli: &Cli, output: &mut Output) -> Result<(), CliError> {
    match &cli.command {
        Command::Show(args) => show::run(args, output),
        Command::Alerts(args) => alerts::run(args, output),
        Command::Search(args) => search::run(args, output),
        Command::Fav(command) => fav::run(command, output),
        Command::Completions(args) => completions::run(args, output),
    }
}
