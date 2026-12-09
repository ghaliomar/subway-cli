//! The commands: glue between the library's core and the terminal.
//!
//! Each command takes its parsed arguments ([`cli`](crate::cli)), does its work with
//! the core modules, and writes to an [`Output`]: results to stdout, errors and notes
//! to stderr. A command that fails returns a [`CliError`], which knows its message and
//! exit code; the binary [reports](report) it.

mod error;
mod output;

pub use error::{CliError, EXIT_FAILURE, EXIT_USAGE, report, report_usage};
pub use output::{Output, Sink};

use crate::cli::{Cli, Command};

/// Runs the command `cli` asks for.
///
/// # Errors
///
/// Whatever stopped the command, to [`report`].
pub fn run(cli: &Cli, _output: &mut Output) -> Result<(), CliError> {
    // TODO(M6 part 2): `show` and `alerts`. The other commands come next.
    let command = match &cli.command {
        Command::Show(_) => "show",
        Command::Alerts(_) => "alerts",
        Command::Search(_) => "search",
        Command::Fav(_) => "fav",
    };
    Err(CliError::NotImplemented { command })
}
