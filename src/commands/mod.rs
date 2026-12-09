//! The commands: glue between the library's core and the terminal.
//!
//! Commands write to an [`Output`]: results to stdout, errors and notes to stderr. A
//! command that fails returns a [`CliError`], which knows its message and exit code;
//! the binary [reports](report) it.

mod error;
mod output;

pub use error::{CliError, EXIT_FAILURE, EXIT_USAGE, report};
pub use output::{Output, Sink};
