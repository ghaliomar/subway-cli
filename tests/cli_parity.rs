//! The `subway` binary against the Python version's output, recorded in
//! `tests/fixtures/python-cli/` (SCOPE-2).
//!
//! Each fixture holds a command, its exit code, stdout and stderr, from the Python
//! version run with `NO_COLOR=1`, `COLUMNS=80` and a fresh config directory given as
//! the relative path `cfg`, so the config path it prints is short and the same here.
//!
//! The output should be faithful, not byte-identical: Rich padded table cells with
//! trailing spaces and wrapped lines in its own way. So the exit codes must match
//! exactly, and the text word for word, ignoring how it's spaced and wrapped. Usage
//! errors come from clap here and from Click there, so for those only the hint must
//! match.

use std::path::Path;

use assert_cmd::Command;

/// One recorded run of the Python version.
struct Recorded {
    /// The fixture's name, for messages.
    name: &'static str,
    /// The arguments after `subway`.
    args: Vec<String>,
    /// The exit code.
    code: i32,
    /// What it wrote to stdout.
    stdout: String,
    /// What it wrote to stderr.
    stderr: String,
}

/// Reads the fixture `name`.
fn recorded(name: &'static str) -> Recorded {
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
    Recorded {
        name,
        args: command.split_whitespace().map(str::to_owned).collect(),
        code: code.parse().unwrap(),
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

/// Runs `subway` with `args` in `dir`, as the fixtures were recorded.
fn run(dir: &Path, args: &[String]) -> Run {
    let output = Command::new(env!("CARGO_BIN_EXE_subway"))
        .args(args)
        .current_dir(dir)
        .env("XDG_CONFIG_HOME", "cfg")
        .env("APPDATA", "cfg")
        .env("NO_COLOR", "1")
        .env("COLUMNS", "80")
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
        let rust = run(dir.path(), &python.args);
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

/// CLI-15: search results and their absence. STN-7 orders them.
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
    let rust = run(dir.path(), &python.args);
    assert_eq!(rust.code, python.code);
    assert_eq!(rust.stdout, python.stdout);
    let hint = "use N/up, S/down or both";
    assert!(python.stderr.contains(hint), "{}", python.stderr);
    assert!(rust.stderr.contains(hint), "{}", rust.stderr);
    assert!(rust.stderr.contains("--direction"), "{}", rust.stderr);
}
