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
        &["completions", "--help"],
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

/// What `show` says once it has resolved its station: it can't do more yet.
// TODO(M6 part 2): check the board instead.
const SHOW_NOT_DONE: &str = "`subway show` isn't implemented yet.\n";

/// CLI-4, CLI-8: station words need no quotes. The resolution part of
/// `test_station_without_quotes`: the station is found, so `show` gets as far as it
/// can.
#[test]
fn station_without_quotes() {
    for args in [
        &["union", "sq"][..],
        &["union sq"],
        &["show", "union", "sq"],
    ] {
        subway(args).code(1).stdout("").stderr(SHOW_NOT_DONE);
    }
}

/// CLI-5, CLI-6, CLI-8: lines and a direction are accepted after the station. The
/// argument part of `test_direction_and_line_filters`.
#[test]
fn direction_and_line_filters() {
    subway(&["union sq", "-l", "L", "-d", "down"])
        .code(1)
        .stderr(SHOW_NOT_DONE);
    subway(&[
        "-l",
        "4,5",
        "-l",
        "6",
        "-d",
        "UP",
        "union",
        "sq",
        "--no-alerts",
    ])
    .code(1)
    .stderr(SHOW_NOT_DONE);
}

/// CLI-10, OUT-5: a name that fits several stations lists them, with the stop IDs to
/// use instead, and exits 2. Ported from `test_ambiguous_station`.
#[test]
fn ambiguous_station() {
    let expected = "\
86 st matches several stations:
   R44  86 St [R] — 4th Av, Brooklyn
   N10  86 St [N] — Sea Beach, Brooklyn
   A20  86 St [B C] — 8th Av - Fulton St, Manhattan
   121  86 St [1] — Broadway - 7Av, Manhattan
   626  86 St [4 5 6] — Lexington Av, Manhattan
   Q04  86 St [Q] — Second Av, Manhattan
Add a line, route or borough to narrow it down (e.g. 86 st lex), or use the stop
ID on the left.
";
    for args in [&["86", "st"][..], &["alerts", "86", "st"]] {
        subway(args).code(2).stdout("").stderr(expected);
    }
}

/// CLI-9, OUT-5: a name that fits no station exits 1. Ported from
/// `test_unknown_station`.
#[test]
fn unknown_station() {
    let expected = "No station matches xyzzy. Try a stop ID, or `subway search <words>`.\n";
    for args in [&["xyzzy"][..], &["alerts", "xyzzy"]] {
        subway(args).code(1).stdout("").stderr(expected);
    }
}

/// CLI-8: a stop ID names its station exactly, in any case.
#[test]
fn stop_id() {
    subway(&["626"]).code(1).stderr(SHOW_NOT_DONE);
    subway(&["l08"]).code(1).stderr(SHOW_NOT_DONE);
}

/// CFG-3, OUT-5: a broken config file says where, and exits 1, before anything else.
#[test]
fn malformed_config() {
    let sandbox = Sandbox::new();
    let path = sandbox.config_path();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "[favorites.home\nstation = \"L08\"\n").unwrap();
    let expected = format!("{} isn't valid TOML at line 1", path.display());
    sandbox
        .run(&["union", "sq"])
        .code(1)
        .stdout("")
        .stderr(contains(expected));
}

/// CLI-15: search lists matching stations with their stop IDs. Ported from
/// `test_search`.
#[test]
fn search() {
    subway(&["search", "bedford"])
        .success()
        .stdout(contains("L08"))
        .stderr("");
}

/// CLI-15, STN-7: the table has a stop ID, name, lines and borough per station, best
/// match first, columns two spaces apart.
#[test]
fn search_table() {
    let expected = "\
Stop ID  Station  Lines        Borough
R44      86 St     R           Brooklyn
N10      86 St     N           Brooklyn
A20      86 St     B   C       Manhattan
121      86 St     1           Manhattan
626      86 St     4   5   6   Manhattan
Q04      86 St     Q           Manhattan
";
    subway(&["search", "86", "st"])
        .success()
        .stdout(expected)
        .stderr("");
}

/// CLI-15, OUT-5: no results exits 1 with a message on stderr.
#[test]
fn search_without_results() {
    subway(&["search", "zzzz"])
        .code(1)
        .stdout("")
        .stderr("No matching stations.\n");
}

/// The words of `text`, ignoring how it's spaced and wrapped.
fn words(text: &str) -> Vec<&str> {
    text.split_whitespace().collect()
}

/// CLI-16, CFG-5: `fav add` saves the station's first stop ID, name, lines and
/// direction, and says what it saved and where.
#[test]
fn fav_add() {
    let sandbox = Sandbox::new();
    let path = sandbox.config_path();
    sandbox
        .run(&["fav", "add", "home", "bedford", "av", "-d", "up"])
        .success()
        .stdout(format!(
            "Saved home → Bedford Av ↑ Manhattan  {}\n",
            path.display()
        ))
        .stderr("");
    sandbox
        .run(&["fav", "add", "Work", "union sq", "-l", "4,5,6"])
        .success()
        .stdout(format!(
            "Saved work → 14 St-Union Sq (4 5 6)  {}\n",
            path.display()
        ))
        .stderr("");
    let config = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        config.replace("\r\n", "\n"),
        "# subway favorites — edit freely, or use `subway fav add/rm`.

[favorites.\"home\"]
station = \"L08\"
name = \"Bedford Av\"
direction = \"N\"

[favorites.\"work\"]
station = \"R20\"
name = \"14 St-Union Sq\"
lines = [\"4\", \"5\", \"6\"]
"
    );
}

/// CLI-16: lines that don't normally stop at the station are saved anyway, after a
/// note; a direction with no signs for those lines is named instead.
#[test]
fn fav_add_lines_elsewhere() {
    let sandbox = Sandbox::new();
    let assert = sandbox
        .run(&["fav", "add", "odd", "union", "sq", "-l", "7", "-d", "down"])
        .success();
    let output = assert.get_output();
    assert_eq!(
        words(&text(&output.stderr)),
        words("Note: 7 doesn't normally stop at 14 St-Union Sq (N Q R W L 4 5 6). Saving anyway.")
    );
    assert_eq!(
        text(&output.stdout),
        format!(
            "Saved odd → 14 St-Union Sq (7) ↓ Southbound  {}\n",
            sandbox.config_path().display()
        )
    );
}

/// CLI-16: the direction is labeled with the signs of the saved lines' platforms.
/// The `fav add` part of `test_favorite_with_direction`.
#[test]
fn fav_add_with_direction() {
    subway(&["fav", "add", "work", "union", "sq", "-l", "L", "-d", "down"])
        .success()
        .stdout(contains("Saved work → 14 St-Union Sq (L) ↓ Brooklyn  "));
}

/// CLI-16, CFG-4, OUT-5: a command's name can't be a favorite's, in any case, and
/// nothing is saved. Ported from `test_reserved_favorite_name`.
#[test]
fn fav_add_reserved_name() {
    let sandbox = Sandbox::new();
    for name in ["search", "Show", "alerts", "fav", "help", "completions"] {
        sandbox
            .run(&["fav", "add", name, "union sq"])
            .code(1)
            .stdout("")
            .stderr(format!("{name} is a subway command; pick another name.\n"));
    }
    assert!(!sandbox.config_path().exists());
}

/// CLI-16, CLI-9, CLI-10: the station must name exactly one station, and nothing is
/// saved otherwise.
#[test]
fn fav_add_station_errors() {
    let sandbox = Sandbox::new();
    sandbox
        .run(&["fav", "add", "x", "86", "st"])
        .code(2)
        .stderr(contains("86 st matches several stations:"));
    sandbox
        .run(&["fav", "add", "x", "xyzzy"])
        .code(1)
        .stderr(contains("No station matches xyzzy."));
    assert!(!sandbox.config_path().exists());
}

/// CLI-17, OUT-5: `fav rm` removes a favorite named in any case; a name that isn't
/// one exits 1, quoting the name as typed.
#[test]
fn fav_rm() {
    let sandbox = Sandbox::new();
    sandbox.run(&["fav", "add", "home", "bedford av"]).success();
    sandbox.run(&["fav", "add", "work", "union sq"]).success();
    sandbox
        .run(&["fav", "rm", "WORK"])
        .success()
        .stdout("Removed work.\n")
        .stderr("");
    let config = std::fs::read_to_string(sandbox.config_path()).unwrap();
    assert!(config.contains("[favorites.\"home\"]"), "{config}");
    assert!(!config.contains("work"), "{config}");
    sandbox
        .run(&["fav", "rm", "Work"])
        .code(1)
        .stdout("")
        .stderr("No favorite named Work.\n");
}

/// CLI-18: with no favorites, `fav list` says how to add one.
#[test]
fn fav_list_empty() {
    subway(&["fav", "list"])
        .success()
        .stdout("No favorites yet. Add one with subway fav add home bedford av.\n")
        .stderr("");
}

/// CLI-18: `fav list` shows each favorite's station, lines and direction, sorted by
/// name, then the config file's path.
#[test]
fn fav_list() {
    let sandbox = Sandbox::new();
    for args in [
        &["fav", "add", "work", "union", "sq", "-l", "4,5,6"][..],
        &["fav", "add", "home", "bedford", "av", "-d", "up"],
        &["fav", "add", "odd", "union", "sq", "-l", "7", "-d", "down"],
    ] {
        sandbox.run(args).success();
    }
    let expected = format!(
        "\
Name  Station         Lines        Direction
home  Bedford Av      all          ↑ Manhattan
odd   14 St-Union Sq   7           ↓ Southbound
work  14 St-Union Sq   4   5   6   both
{}
",
        sandbox.config_path().display()
    );
    sandbox
        .run(&["fav", "list"])
        .success()
        .stdout(expected)
        .stderr("");
}

/// CLI-18, CFG-2: a favorite written by hand shows its station as written.
#[test]
fn fav_list_hand_written() {
    let sandbox = Sandbox::new();
    let path = sandbox.config_path();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        "[favorites.Gym]\nstation = \"bedford av\"\ndirection = \"uptown\"\n",
    )
    .unwrap();
    let expected = format!(
        "\
Name  Station     Lines  Direction
gym   bedford av  all    ↑ Northbound
{}
",
        path.display()
    );
    sandbox.run(&["fav", "list"]).success().stdout(expected);
}

/// CLI-8, CLI-16 to CLI-18: saving, using, listing and removing a favorite. Ported
/// from `test_favorites_flow`, except for the boards, which `show` can't draw yet.
#[test]
fn favorites_flow() {
    let sandbox = Sandbox::new();
    sandbox.run(&["fav", "list"]).success();
    sandbox
        .run(&["fav", "add", "home", "union", "sq", "-l", "L"])
        .success();
    // TODO(M6 part 2): check that the board leaves out the 4 train (Woodlawn), and
    // shows it with `-l 4`.
    sandbox.run(&["home"]).code(1).stderr(SHOW_NOT_DONE);
    sandbox
        .run(&["home", "-l", "4"])
        .code(1)
        .stderr(SHOW_NOT_DONE);
    sandbox
        .run(&["fav", "list"])
        .success()
        .stdout(contains("home"));
    sandbox.run(&["fav", "rm", "home"]).success();
    sandbox.run(&["fav", "rm", "home"]).code(1);
}

/// CLI-8, CLI-16, CLI-18: a favorite's direction is saved, labeled and listed. Ported
/// from `test_favorite_with_direction`, except for the boards.
#[test]
fn favorite_with_direction() {
    let sandbox = Sandbox::new();
    sandbox
        .run(&["fav", "add", "work", "union", "sq", "-l", "L", "-d", "down"])
        .success()
        .stdout(contains("↓ Brooklyn"));
    // TODO(M6 part 2): check that each board shows the right directions.
    for args in [
        &["work"][..],
        &["work", "-d", "up"],
        &["work", "-d", "both"],
    ] {
        sandbox.run(args).code(1).stderr(SHOW_NOT_DONE);
    }
    sandbox
        .run(&["fav", "list"])
        .success()
        .stdout(contains("↓ Brooklyn"));
}

/// CLI-7: `completions` prints a script for each shell it knows.
#[test]
fn completions() {
    subway(&["completions", "zsh"])
        .success()
        .stdout(contains("#compdef subway").and(contains("search")))
        .stderr("");
    for shell in ["bash", "fish", "powershell", "elvish"] {
        let assert = subway(&["completions", shell]).success().stderr("");
        let script = text(&assert.get_output().stdout);
        assert!(script.contains("subway"), "{shell}: {script}");
        assert!(script.contains("search"), "{shell}: no commands");
    }
}

/// CLI-7, OUT-5: an unknown shell is a usage error that lists the known ones.
#[test]
fn completions_for_unknown_shell() {
    subway(&["completions", "tcsh"])
        .code(2)
        .stdout("")
        .stderr(contains(
            "possible values: bash, elvish, fish, powershell, zsh",
        ));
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
