//! The `subway` command: parses arguments and runs the requested command.

use clap::Parser;

/// NYC Subway arrivals and service alerts in your terminal.
#[derive(Parser)]
#[command(name = "subway", version, about)]
struct Cli {}

fn main() {
    Cli::parse();
}
