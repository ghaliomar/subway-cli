//! `subway completions`: a shell completion script (CLI-7).

use std::io::Write as _;

use clap::CommandFactory as _;

use super::{CliError, Output};
use crate::cli::{Cli, CompletionsArgs};

/// Prints the completion script for `args`' shell, generated from the command-line
/// definitions, so it always matches them.
///
/// # Errors
///
/// [`CliError::Output`] if the script can't be written.
pub fn run(args: &CompletionsArgs, output: &mut Output) -> Result<(), CliError> {
    // `clap_complete` panics if writing fails, so the script is built in memory
    // first; a reader that goes away early is then an ordinary error.
    let mut script = Vec::new();
    clap_complete::generate(args.shell, &mut Cli::command(), "subway", &mut script);
    output.stdout.write_all(&script)?;
    output.stdout.flush()?;
    Ok(())
}
