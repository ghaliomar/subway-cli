//! The `subway` command: parses arguments, runs the requested command, and turns its
//! result into an exit code. Everything else is in the library.

use std::process::ExitCode;

use subway::commands::{self, Output};
use subway::term::Stream;

fn main() -> ExitCode {
    let mut output = Output::terminal();
    let args = std::env::args_os();
    let cli = match subway::cli::parse(
        args,
        Stream::Stdout.width(),
        commands::target::names_default,
    ) {
        Ok(cli) => cli,
        Err(error) => return commands::report_usage(&error, &mut output),
    };
    match commands::run(&cli, &mut output) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => commands::report(&error, &mut output.stderr),
    }
}
