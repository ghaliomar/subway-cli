//! Maintenance commands for subway-cli, run as `cargo xtask <command>`.
//!
//! These are tools for the people who maintain the project, such as regenerating the
//! bundled data. They're a separate crate (the "xtask" pattern) so their dependencies
//! never reach the published `subway` binary, and so they need nothing installed beyond
//! Cargo.

mod completions;
mod http;
mod live_check;
mod man;
mod refresh_data;
mod stations;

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
    /// Regenerate the bundled data in data/ from the MTA's current files.
    ///
    /// The headsign and stop tables come from the MTA's static GTFS. The station list,
    /// stations.csv, comes from data.ny.gov's MTA Subway Stations dataset, with the
    /// direction labels from the hand-maintained direction-labels.tsv, which this never
    /// writes. It also writes data.ny.gov's own labels to station-labels-upstream.tsv,
    /// for the live check.
    ///
    /// Prints what changed, and any stop the label table doesn't cover or that is gone.
    /// Review the diff and commit it like any other change.
    RefreshData {
        /// Read this GTFS zip instead of downloading the current one.
        #[arg(long, value_name = "ZIP")]
        from: Option<PathBuf>,

        /// Read this copy of data.ny.gov's stations CSV instead of downloading it.
        #[arg(long, value_name = "CSV")]
        stations_from: Option<PathBuf>,
    },

    /// Check the MTA's live feeds and current data against what subway expects.
    ///
    /// Fetches the eight trip feeds and the alerts feed, and checks that they parse,
    /// that busy stations have trains due, and that the alert fields subway reads are
    /// there. Then compares the bundled data/ tables with the MTA's current files,
    /// writing nothing. Exits non-zero if anything failed or is out of date. A weekly
    /// workflow runs it.
    LiveCheck {
        /// Also write the report, in Markdown, to this file.
        #[arg(long, value_name = "FILE")]
        report: Option<PathBuf>,
    },

    /// Write shell completion scripts for subway into a directory.
    ///
    /// One file per shell: subway.bash, _subway (zsh), subway.fish, _subway.ps1
    /// (PowerShell) and subway.elv (Elvish), the same scripts `subway completions`
    /// prints. They're for release archives and packages; don't commit them.
    Completions {
        /// The directory to write to, created if needed, such as target/completions.
        #[arg(value_name = "DIR")]
        out_dir: PathBuf,
    },

    /// Write subway's man page, subway.1, into a directory.
    ///
    /// One page for the whole tool, built from the same definitions as --help. It's for
    /// release archives and packages; don't commit it. Preview it with
    /// `man target/man/subway.1`.
    Man {
        /// The directory to write to, created if needed, such as target/man.
        #[arg(value_name = "DIR")]
        out_dir: PathBuf,
    },
}

fn main() -> anyhow::Result<()> {
    run(Cli::parse().command)
}

/// Runs `command`.
fn run(command: Command) -> anyhow::Result<()> {
    match command {
        Command::RefreshData {
            from,
            stations_from,
        } => refresh_data::run(from.as_deref(), stations_from.as_deref()),
        Command::LiveCheck { report } => live_check::run(report.as_deref()),
        Command::Completions { out_dir } => completions::run(&out_dir).map(drop),
        Command::Man { out_dir } => man::run(&out_dir).map(drop),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// Runs `cargo xtask` with `args`, as typed after it.
    fn xtask(args: &[&str]) -> anyhow::Result<()> {
        let args = std::iter::once("cargo xtask").chain(args.iter().copied());
        run(Cli::try_parse_from(args)?.command)
    }

    /// The names of the files in `dir`, sorted.
    fn file_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// `clap`'s own checks of the definitions.
    #[test]
    fn definitions_are_consistent() {
        use clap::CommandFactory as _;
        Cli::command().debug_assert();
    }

    /// `completions` writes a non-empty script for each shell, under the names
    /// release archives and packages expect, creating the directory.
    #[test]
    fn completions() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("completions");
        xtask(&["completions", dir.to_str().unwrap()]).unwrap();
        assert_eq!(
            file_names(&dir),
            [
                "_subway",
                "_subway.ps1",
                "subway.bash",
                "subway.elv",
                "subway.fish"
            ]
        );
        for name in file_names(&dir) {
            let script = std::fs::read_to_string(dir.join(&name)).unwrap();
            assert!(script.contains("subway"), "{name}");
            assert!(script.contains("completions"), "{name} lacks a subcommand");
        }
    }

    /// Every command's full name, such as "subway fav add", after `prefix`, leaving out
    /// `clap`'s `help`.
    fn command_names(command: &clap::Command, prefix: &str) -> Vec<String> {
        let mut names = Vec::new();
        for subcommand in command.get_subcommands() {
            if subcommand.get_name() != "help" {
                let name = format!("{prefix} {}", subcommand.get_name());
                names.extend(command_names(subcommand, &name));
                names.push(name);
            }
        }
        names
    }

    /// `man` writes `subway.1`, creating the directory, with a subsection for every
    /// command, `fav`'s included.
    #[test]
    fn man() {
        use clap::CommandFactory as _;

        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("man");
        xtask(&["man", dir.to_str().unwrap()]).unwrap();
        assert_eq!(file_names(&dir), ["subway.1"]);
        let page = std::fs::read_to_string(dir.join("subway.1")).unwrap();
        assert!(page.contains(".TH SUBWAY 1"), "{page}");

        let names = command_names(&subway::cli::Cli::command(), "subway");
        assert!(
            names.iter().any(|name| name == "subway fav add"),
            "{names:?}"
        );
        for name in names {
            assert!(page.contains(&format!(".SS \"{name}\"\n")), "{name}");
        }
        // A command with two forms has each on a line of its own, not indented.
        let follow = &page[page.find(".SS \"subway follow\"").unwrap()..];
        let usage: Vec<&str> = follow.lines().skip(1).take(3).collect();
        assert!(
            usage[0].starts_with("\\fBsubway follow\\fR <STATION>"),
            "{usage:?}"
        );
        assert_eq!(usage[1], ".br");
        assert!(
            usage[2].starts_with("\\fBsubway follow\\fR [<STATION>...] \\-\\-trip"),
            "{usage:?}"
        );
    }
}
