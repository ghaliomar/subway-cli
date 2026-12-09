//! The `subway` binary end to end: arguments, default-command routing, messages and
//! exit codes.
//!
//! Every run gets its own empty config directory, so tests never see or change the
//! real favorites, and runs without colors at 80 columns, so output is predictable.

use std::path::PathBuf;

use assert_cmd::Command;
use assert_cmd::assert::Assert;
use predicates::prelude::*;
use predicates::str::contains;
use tempfile::TempDir;

/// A config directory of its own, and a way to run `subway` with it.
struct Sandbox {
    /// Stands for both `XDG_CONFIG_HOME` and Windows's `APPDATA`.
    dir: TempDir,
}

impl Sandbox {
    /// A sandbox with no config file yet.
    fn new() -> Self {
        Sandbox {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    /// Runs `subway` with `args`, using this sandbox's config directory, without
    /// colors, at 80 columns.
    fn run(&self, args: &[&str]) -> Assert {
        Command::new(env!("CARGO_BIN_EXE_subway"))
            .args(args)
            .env("XDG_CONFIG_HOME", self.dir.path())
            .env("APPDATA", self.dir.path())
            .env("NO_COLOR", "1")
            .env("COLUMNS", "80")
            .env_remove("COLORTERM")
            .assert()
    }

    /// Where the config file goes in this sandbox.
    #[allow(dead_code, reason = "used by the favorites tests")]
    fn config_path(&self) -> PathBuf {
        self.dir.path().join("subway").join("config.toml")
    }
}

/// Runs `subway` with `args` in a fresh sandbox.
fn subway(args: &[&str]) -> Assert {
    Sandbox::new().run(args)
}

/// The text a run wrote to `stream`.
fn text(stream: &[u8]) -> String {
    String::from_utf8(stream.to_vec()).unwrap()
}

/// CLI-3: no arguments prints the help to stdout, exiting 2 as the Python version did.
#[test]
fn help_without_arguments() {
    subway(&[])
        .code(2)
        .stdout(contains("Usage: subway <STATION>..."))
        .stdout(contains("Commands:"))
        .stderr("");
}

/// CLI-3: `--help` prints the help with examples and exits 0; so does each command's.
#[test]
fn help() {
    for args in [
        &["--help"][..],
        &["-h"],
        &["help"],
        &["show", "--help"],
        &["alerts", "--help"],
        &["search", "--help"],
        &["fav", "--help"],
        &["fav", "add", "--help"],
        &["fav", "rm", "--help"],
        &["fav", "list", "--help"],
        &["help", "fav", "add"],
    ] {
        subway(args).success().stdout(contains("Usage:")).stderr("");
    }
    subway(&["show", "--help"]).stdout(contains("Examples:"));
}

/// CLI-7: `-V` and `--version` print the version.
#[test]
fn version() {
    let expected = format!("subway {}\n", env!("CARGO_PKG_VERSION"));
    for flag in ["-V", "--version"] {
        subway(&[flag])
            .success()
            .stdout(expected.clone())
            .stderr("");
    }
}

/// CLI-2: anything that isn't a command or a top-level flag goes to `show`, options
/// included.
#[test]
fn show_is_the_default_command() {
    let sandbox = Sandbox::new();
    for (routed, explicit) in [
        (&["union", "sq"][..], &["show", "union", "sq"][..]),
        (
            &["-l", "L", "bedford", "av"],
            &["show", "-l", "L", "bedford", "av"],
        ),
        (&["xyzzy"], &["show", "xyzzy"]),
        (&["86", "st"], &["show", "86", "st"]),
    ] {
        let routed = sandbox.run(routed).get_output().clone();
        let explicit = sandbox.run(explicit).get_output().clone();
        assert_eq!(routed.status, explicit.status, "{routed:?}");
        assert_eq!(text(&routed.stdout), text(&explicit.stdout));
        assert_eq!(text(&routed.stderr), text(&explicit.stderr));
    }
}

/// CLI-6, OUT-5: an unknown direction is a usage error with a hint, for every command
/// that takes one. Ported from `test_bad_direction`.
#[test]
fn bad_direction() {
    for args in [
        &["union sq", "-d", "sideways"][..],
        &["alerts", "union sq", "-d", "sideways"],
        &["fav", "add", "x", "union sq", "-d", "sideways"],
    ] {
        subway(args)
            .code(2)
            .stdout("")
            .stderr(contains("use N/up, S/down or both"));
    }
}

/// OUT-5: usage errors exit 2.
#[test]
fn usage_errors() {
    for args in [
        &["show"][..],
        &["search"],
        &["fav"],
        &["fav", "add", "home"],
        &["fav", "rm"],
        &["union", "sq", "--window", "0"],
        &["union", "sq", "--interval", "5"],
        &["union", "sq", "--bogus"],
        &["-l"],
    ] {
        subway(args).code(2);
    }
    subway(&["union", "sq", "--window", "91"])
        .code(2)
        .stderr(contains("from 1 to 90").and(contains("--window")));
}
