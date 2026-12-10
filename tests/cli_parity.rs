//! The `subway` binary against the Python version's output, recorded in
//! `tests/fixtures/python-cli/` (SCOPE-2).
//!
//! Each fixture holds a command, its exit code, stdout and stderr, from the Python
//! version run with `NO_COLOR=1`, `COLUMNS=80` (or the `columns:` line's width) and a
//! fresh config directory given as the relative path `cfg`, so the config path it
//! prints is short and the same here.
//!
//! The output should be faithful, not byte-identical: Rich padded table cells with
//! trailing spaces and wrapped lines in its own way. So the exit codes must match
//! exactly, and the text word for word, ignoring how it's spaced and wrapped. Usage
//! errors come from clap here and from Click there, so for those only the hint must
//! match.
//!
//! The boards and alert lists (`show-*`, `alerts-*`, at 80 and 120 columns) were
//! recorded with the Python version patched as its own tests were: the saved feeds and
//! alerts in `tests/fixtures/`, and the clock frozen at the newest feed's timestamp.
//! Its destinations came from the bundled tables in `data/`, since its own date from
//! 2021. Those runs here need the `test-hooks` feature, for the same saved data and
//! clock, and their layout must match too: line for line, ignoring only the trailing
//! spaces Rich left on some lines. The fixtures were recorded from the earlier Python
//! implementation, and the maintainer refreshes them; don't edit them by hand.

use std::path::{Path, PathBuf};

use assert_cmd::Command;

/// One recorded run of the Python version.
struct Recorded {
    /// The fixture's name, for messages.
    name: String,
    /// The arguments after `subway`.
    args: Vec<String>,
    /// The exit code.
    code: i32,
    /// The terminal width it was run at.
    columns: usize,
    /// What it wrote to stdout.
    stdout: String,
    /// What it wrote to stderr.
    stderr: String,
}

/// Reads the fixture `name`.
fn recorded(name: &str) -> Recorded {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/python-cli")
        .join(format!("{name}.txt"));
    let text = std::fs::read_to_string(&path)
        .unwrap()
        .replace("\r\n", "\n");
    let (head, rest) = text.split_once("--- stdout ---\n").unwrap();
    let (stdout, stderr) = rest.split_once("--- stderr ---\n").unwrap();
    let mut head = head.lines();
    let command = head.next().unwrap().strip_prefix("$ subway ").unwrap();
    let code = head.next().unwrap().strip_prefix("exit: ").unwrap();
    let columns = head.next().map_or(80, |line| {
        line.strip_prefix("columns: ").unwrap().parse().unwrap()
    });
    Recorded {
        name: name.to_owned(),
        args: command.split_whitespace().map(str::to_owned).collect(),
        code: code.parse().unwrap(),
        columns,
        stdout: stdout.to_owned(),
        stderr: stderr.to_owned(),
    }
}

/// What a run printed and how it ended.
struct Run {
    /// The exit code.
    code: i32,
    /// What it wrote to stdout.
    stdout: String,
    /// What it wrote to stderr.
    stderr: String,
}

/// The saved feeds and alerts.
fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// "Now" for the saved feeds, in Unix seconds: the newest feed's timestamp.
fn snapshot_now() -> u64 {
    ["gtfs.pb", "gtfs-l.pb", "gtfs-nqrw.pb"]
        .iter()
        .map(|name| {
            let bytes = std::fs::read(fixtures().join(name)).unwrap();
            subway::feeds::parse(&bytes)
                .unwrap()
                .header
                .timestamp
                .unwrap()
        })
        .max()
        .unwrap()
}

/// Runs `subway` with `args` in `dir`, at `columns` wide, as the fixtures were
/// recorded: with the saved feeds and alerts, and the clock frozen, if the binary has
/// the test hooks.
fn run(dir: &Path, args: &[String], columns: usize) -> Run {
    let output = Command::new(env!("CARGO_BIN_EXE_subway"))
        .args(args)
        .current_dir(dir)
        .env("XDG_CONFIG_HOME", "cfg")
        .env("APPDATA", "cfg")
        .env("SUBWAY_FIXTURES", fixtures())
        .env("SUBWAY_NOW", snapshot_now().to_string())
        .env("NO_COLOR", "1")
        .env("COLUMNS", columns.to_string())
        .env_remove("COLORTERM")
        .output()
        .unwrap();
    Run {
        code: output.status.code().unwrap(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

/// The words of `text`, however spaced and wrapped, with Windows path separators
/// written as `/`.
fn words(text: &str) -> Vec<String> {
    text.replace('\\', "/")
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// Runs each fixture's command in turn in one config directory, and checks that the
/// exit code and the words of stdout and stderr match.
fn check(names: &[&'static str]) {
    let dir = tempfile::tempdir().unwrap();
    for &name in names {
        let python = recorded(name);
        let rust = run(dir.path(), &python.args, python.columns);
        assert_eq!(rust.code, python.code, "{}: exit code", python.name);
        assert_eq!(
            words(&rust.stdout),
            words(&python.stdout),
            "{}: stdout",
            python.name
        );
        assert_eq!(
            words(&rust.stderr),
            words(&python.stderr),
            "{}: stderr",
            python.name
        );
    }
}

/// CLI-15, STN-7: search results, best match first, and their absence.
#[test]
fn search() {
    check(&["search-86-st", "search-bedford", "search-zzzz"]);
}

/// CLI-9, CLI-10: unknown and ambiguous stations.
#[test]
fn station_errors() {
    check(&["ambiguous-86-st"]);
    check(&["unknown-station"]);
}

/// CLI-16, CLI-17, CLI-18, CFG-4: adding, listing and removing favorites, and a
/// reserved name.
#[test]
fn favorites() {
    check(&[
        "fav-1-list-empty",
        "fav-2-add-home",
        "fav-3-add-work",
        "fav-4-list",
        "fav-5-rm-work",
        "fav-6-reserved",
        "fav-7-list",
    ]);
}

/// CLI-6: a bad direction is a usage error with the same hint. clap and Click word
/// the rest differently.
#[test]
fn bad_direction() {
    let python = recorded("bad-direction");
    let dir = tempfile::tempdir().unwrap();
    let rust = run(dir.path(), &python.args, python.columns);
    assert_eq!(rust.code, python.code);
    assert_eq!(rust.stdout, python.stdout);
    let hint = "use N/up, S/down or both";
    assert!(python.stderr.contains(hint), "{}", python.stderr);
    assert!(rust.stderr.contains(hint), "{}", rust.stderr);
    assert!(rust.stderr.contains("--direction"), "{}", rust.stderr);
}

/// The lines of `text`, without trailing spaces.
#[cfg(feature = "test-hooks")]
fn lines(text: &str) -> Vec<&str> {
    text.lines().map(str::trim_end).collect()
}

/// Runs each fixture's command at its width, and checks that the exit code and the
/// lines of stdout and stderr match, ignoring trailing spaces.
#[cfg(feature = "test-hooks")]
fn check_layout(names: &[String]) {
    for name in names {
        let python = recorded(name);
        let dir = tempfile::tempdir().unwrap();
        let rust = run(dir.path(), &python.args, python.columns);
        assert_eq!(rust.code, python.code, "{}: exit code", python.name);
        assert_eq!(
            lines(&rust.stdout),
            lines(&python.stdout),
            "{}: stdout",
            python.name
        );
        assert_eq!(
            lines(&rust.stderr),
            lines(&python.stderr),
            "{}: stderr",
            python.name
        );
    }
}

/// The fixtures named `stem` at 80 and at 120 columns.
#[cfg(feature = "test-hooks")]
fn widths(stem: &str) -> [String; 2] {
    [format!("{stem}-80"), format!("{stem}-120")]
}

/// CLI-11, CLI-12, BRD-1 to BRD-9, ALR-LINE: boards at 80 and 120 columns, stacked and
/// side by side, with a line filter, one direction, a terminal station, and the
/// alerts under them with "+ N more" and the hint; and a name that's still ambiguous
/// with a line.
#[cfg(feature = "test-hooks")]
#[test]
fn boards() {
    for stem in [
        "show-union-sq",
        "show-union-sq-l-L",
        "show-union-sq-d-up",
        "show-86-st-lex",
        "show-86-st-l-6",
        "show-bedford-av",
        "show-canarsie",
    ] {
        check_layout(&widths(stem));
    }
}

/// CLI-13, BRD-10, ALR-5, ALR-7: the three forms of `subway alerts`, at 80 and 120
/// columns.
#[cfg(feature = "test-hooks")]
#[test]
fn alert_lists() {
    for stem in ["alerts-disruptions", "alerts-l-7", "alerts-86-st-lex"] {
        check_layout(&widths(stem));
    }
}
