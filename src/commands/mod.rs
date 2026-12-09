//! The commands: glue between the library's core and the terminal.
//!
//! Commands write to an [`Output`]: results to stdout, errors and notes to stderr.

mod output;

pub use output::{Output, Sink};
