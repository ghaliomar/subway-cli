//! The `subway` binary end to end: arguments, default-command routing, messages and
//! exit codes.
//!
//! Every run gets its own empty config directory, so tests never see or change the
//! real favorites, and runs without colors at 80 columns unless a test gives another
//! width, so output is predictable. Some commands' whole output is kept as `insta`
//! snapshots in `snapshots/cli__*.snap` ([`assert_run_snapshot`]).
//!
//! Commands that show trains or alerts need the binary built with the `test-hooks`
//! feature, as `cargo test --all-features` does: the runs read the saved feeds and
//! alerts in `tests/fixtures/` instead of the network, with the clock frozen at the
//! newest feed's timestamp (`SUBWAY_FIXTURES`, `SUBWAY_NOW`). Without the feature,
//! those tests are left out, since they would need the network.

use std::path::{Path, PathBuf};

use assert_cmd::Command;
use assert_cmd::assert::Assert;
use predicates::prelude::*;
use predicates::str::{contains, starts_with};
use tempfile::TempDir;

/// The saved feeds and alerts.
fn fixtures() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures"))
}

/// "Now" for the saved feeds, in Unix seconds: the newest feed's timestamp, so their
/// trains are still to come.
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

/// A config directory of its own, and a way to run `subway` with it.
struct Sandbox {
    /// Stands for both `XDG_CONFIG_HOME` and Windows's `APPDATA`.
    dir: TempDir,
    /// Where the feeds and alerts come from.
    fixtures: PathBuf,
}

impl Sandbox {
    /// A sandbox with no config file yet, and the saved feeds and alerts.
    fn new() -> Self {
        Sandbox {
            dir: tempfile::tempdir().unwrap(),
            fixtures: fixtures().to_owned(),
        }
    }

    /// The same, with feeds and alerts from `dir` instead.
    #[cfg(feature = "test-hooks")]
    fn with_fixtures(dir: &Path) -> Self {
        Sandbox {
            fixtures: dir.to_owned(),
            ..Sandbox::new()
        }
    }

    /// Runs `subway` with `args`, using this sandbox's config directory, feeds and
    /// alerts, without colors, at 80 columns.
    fn run(&self, args: &[&str]) -> Assert {
        Command::from_std(self.command(args)).assert()
    }

    /// The command [`run`](Sandbox::run) runs.
    fn command(&self, args: &[&str]) -> std::process::Command {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_subway"));
        command
            .args(args)
            .env("XDG_CONFIG_HOME", self.dir.path())
            .env("APPDATA", self.dir.path())
            .env("SUBWAY_FIXTURES", &self.fixtures)
            .env("SUBWAY_NOW", snapshot_now().to_string())
            .env("NO_COLOR", "1")
            .env("COLUMNS", "80")
            .env_remove("COLORTERM");
        command
    }

    /// Where the config file goes in this sandbox.
    fn config_path(&self) -> PathBuf {
        self.dir.path().join("subway").join("config.toml")
    }

    /// Writes `contents` to this sandbox's config file.
    fn write_config(&self, contents: &str) {
        let path = self.config_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, contents).unwrap();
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

/// The note every run of `subway search` writes to stderr, wrapped to 80 columns.
const ACCESSIBILITY_NOTE: &str = "\
Note: accessibility shows how each station was built. subway can't see elevator
or escalator outages yet, so an elevator may be out of service. Check
https://www.mta.info/elevator-escalator-status before you travel.
";

/// [`ACCESSIBILITY_NOTE`] as `subway search --json` repeats it in its notes.
const ACCESSIBILITY_NOTE_JSON: &str = "accessibility shows how each station was built. subway \
                                       can't see elevator or escalator outages yet, so an \
                                       elevator may be out of service. Check \
                                       https://www.mta.info/elevator-escalator-status before \
                                       you travel.";

/// CLI-3: no arguments prints the help to stdout, exiting 2 as a usage error, without
/// a default favorite: the same help as `-h`, whether there's no config file, as on a
/// first run, or one without a default. So does `subway fav` without a subcommand,
/// with `fav`'s help.
#[test]
fn help_without_arguments() {
    let sandbox = Sandbox::new();
    let help = text(&sandbox.run(&["-h"]).success().get_output().stdout);
    assert!(
        help.contains("Usage: subway [STATION]...\n       subway <COMMAND>\n"),
        "{help}"
    );
    assert!(help.contains("Commands:"), "{help}");
    sandbox.run(&[]).code(2).stdout(help.clone()).stderr("");
    sandbox.write_config(
        "[settings]\nwindow = 20\nwindw = 5\n\n[favorites.home]\nstation = \"L08\"\n",
    );
    sandbox.run(&[]).code(2).stdout(help).stderr("");
    subway(&["fav"])
        .code(2)
        .stdout(contains("Usage: subway fav <COMMAND>"))
        .stdout(contains("add").and(contains("rm")).and(contains("list")))
        .stderr("");
}

/// CLI-3: `--help` prints the help with examples and exits 0; so does each command's.
/// The top-level help explains the default command (CLI-2).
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
        &["fav", "default", "--help"],
        &["completions", "--help"],
        &["follow", "--help"],
        &["help", "follow"],
        &["help", "fav", "add"],
    ] {
        subway(args).success().stdout(contains("Usage:")).stderr("");
    }
    subway(&["show", "--help"]).stdout(contains("Examples:"));
    subway(&["--help"]).stdout(contains("is short for `subway show union sq -l L`"));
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

/// Runs `subway` with `args` in a fresh sandbox, with stdout a pipe whose reading end
/// is already closed, as when the reader has stopped (`subway … | head -1`).
fn with_closed_stdout(args: &[&str]) -> std::process::Output {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    Sandbox::new()
        .command(args)
        .stdout(writer)
        .stderr(std::process::Stdio::piped())
        .output()
        .unwrap()
}

/// OUT-5: output for a reader that has gone away, as in `subway search st | head -1`,
/// isn't a failure: exit 0, without a message. Search's note on accessibility comes
/// first, so it's still there.
#[test]
fn closed_stdout_is_not_an_error() {
    let output = with_closed_stdout(&["search", "st"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(text(&output.stderr), ACCESSIBILITY_NOTE);
}

/// OUT-5, CLI-3, CLI-7: help and the version for a reader that has gone away exit as
/// usual, without a message.
#[test]
fn help_to_closed_stdout() {
    for (args, code) in [(&["--help"][..], 0), (&["--version"], 0), (&[], 2)] {
        let output = with_closed_stdout(args);
        assert_eq!(output.status.code(), Some(code), "{args:?}: {output:?}");
        assert_eq!(text(&output.stderr), "", "{args:?}");
    }
}

/// OUT-5, CLI-7: help or the version that can't be written to a full disk exits 1,
/// with a message.
#[cfg(target_os = "linux")]
#[test]
fn help_to_full_disk() {
    for args in [&["--help"][..], &["--version"]] {
        let full = std::fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .unwrap();
        let output = Sandbox::new().command(args).stdout(full).output().unwrap();
        assert_eq!(output.status.code(), Some(1), "{args:?}: {output:?}");
        assert!(
            text(&output.stderr).starts_with("Couldn't write output: "),
            "{args:?}: {output:?}"
        );
    }
}

/// Checks that `routed` and `explicit` give the same exit code and output.
fn same_runs(sandbox: &Sandbox, routed: &[&str], explicit: &[&str]) {
    let routed = sandbox.run(routed).get_output().clone();
    let explicit = sandbox.run(explicit).get_output().clone();
    assert_eq!(routed.status, explicit.status, "{routed:?}");
    assert_eq!(text(&routed.stdout), text(&explicit.stdout));
    assert_eq!(text(&routed.stderr), text(&explicit.stderr));
}

/// CLI-2: anything that isn't a command or a top-level flag goes to `show`, as the
/// station errors show.
#[test]
fn show_is_the_default_command() {
    let sandbox = Sandbox::new();
    same_runs(&sandbox, &["xyzzy"], &["show", "xyzzy"]);
    same_runs(&sandbox, &["86", "st"], &["show", "86", "st"]);
}

/// CLI-2: anything that isn't a command or a top-level flag goes to `show`, options
/// included, as the boards show.
#[cfg(feature = "test-hooks")]
#[test]
fn show_is_the_default_command_for_boards() {
    let sandbox = Sandbox::new();
    same_runs(&sandbox, &["union", "sq"], &["show", "union", "sq"]);
    same_runs(
        &sandbox,
        &["-l", "L", "bedford", "av"],
        &["show", "-l", "L", "bedford", "av"],
    );
}

/// CLI-4, CLI-8, CLI-11, BRD-3: station words need no quotes, and the board has both
/// directions.
#[cfg(feature = "test-hooks")]
#[test]
fn station_without_quotes() {
    for args in [
        &["union", "sq"][..],
        &["union sq"],
        &["show", "union", "sq"],
    ] {
        let assert = subway(args).success().stderr("");
        let board = text(&assert.get_output().stdout);
        assert!(board.starts_with("14 St-Union Sq "), "{board}");
        assert!(board.contains('↑') && board.contains('↓'), "{board}");
    }
}

/// CLI-5, CLI-6, BRD-1, BRD-2, BRD-3: lines and a direction after the station narrow
/// the board to those lines' platforms in that direction.
#[cfg(feature = "test-hooks")]
#[test]
fn direction_and_line_filters() {
    let assert = subway(&["union sq", "-l", "L", "-d", "down"])
        .success()
        .stderr("");
    let board = text(&assert.get_output().stdout);
    assert!(board.contains("↓ Brooklyn\n"), "{board}");
    assert!(!board.contains('↑'), "{board}");

    let expected = "\
14 St-Union Sq   4   5   6                                      updated 11:23:55
↑ Uptown & The Bronx
   4   Woodlawn            now   7  15  25
   6   Pelham Bay Park     now   9  17  25
   5   Eastchester-Dyre Av  18
";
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
    .success()
    .stdout(expected)
    .stderr("");
}

/// CLI-11, BRD-4: `--trips` gives each train's trip ID on the board, on a row of its
/// own, and they're the IDs the JSON gives as `trip_id`, for the same trains in the
/// same order; the JSON is the same with `--trips` as without.
#[cfg(feature = "test-hooks")]
#[test]
fn trip_ids_on_the_board_and_in_the_json() {
    let sandbox = Sandbox::new();
    let args = ["union sq", "-d", "down", "--no-alerts"];
    let board = text(
        &sandbox
            .run(&[&args[..], &["--trips"]].concat())
            .success()
            .stderr("")
            .get_output()
            .stdout,
    );
    let shown: Vec<&str> = board
        .lines()
        .filter(|line| line.starts_with("   "))
        .map(|row| row.rsplit(' ').next().unwrap())
        .collect();
    let json_ids = |extra: &[&str]| -> Vec<String> {
        let run = sandbox
            .run(&[&args[..], &["--json"], extra].concat())
            .success();
        let json: serde_json::Value =
            serde_json::from_str(&json_line(&run.get_output().stdout)).unwrap();
        json["directions"][0]["arrivals"]
            .as_array()
            .unwrap()
            .iter()
            .map(|arrival| arrival["trip_id"].as_str().unwrap().to_owned())
            .collect()
    };
    let ids = json_ids(&[]);
    assert_eq!(shown, ids, "{board}");
    assert!(ids.contains(&"063250_6..S01X035".to_owned()), "{ids:?}");
    assert_eq!(json_ids(&["--trips"]), ids);
}

/// CLI-11, BRD-5: the window bounds the trains shown, and a section without any says
/// so, and when the next train that way is due.
#[cfg(feature = "test-hooks")]
#[test]
fn window() {
    let assert = subway(&["bedford av", "--window", "1", "--no-alerts"])
        .success()
        .stderr("");
    let board = text(&assert.get_output().stdout);
    assert!(
        board.contains("  No trains in the next 1 min · next in 2 min\n"),
        "{board}"
    );
}

/// CLI-11, BRD-4: `--walk` keeps every train on the board, counting the window from
/// now: `--window 30 --walk 6` shows the trains `--window 30` does, with those due
/// sooner than 6 minutes dimmed. Without colors, as here, dimmed times look like the
/// others, so the trains' text is the same, and only the header says the walking
/// time; `--walk 0` changes nothing at all.
#[cfg(feature = "test-hooks")]
#[test]
fn walk_keeps_every_train() {
    let sandbox = Sandbox::new();
    let board = |args: &[&str]| {
        let run = sandbox.run(args).success().stderr("");
        text(&run.get_output().stdout)
    };
    let without = board(&["union sq", "--window", "30"]);
    assert!(without.contains("now"), "{without}");
    assert!(!without.contains("walk"), "{without}");
    let (header, trains) = without.split_once('\n').unwrap();
    let words = |line: &str| line.split_whitespace().collect::<Vec<_>>().join(" ");
    for walk in ["6", "60"] {
        let with = board(&["union sq", "--window", "30", "--walk", walk]);
        let (with_header, with_trains) = with.split_once('\n').unwrap();
        assert_eq!(with_trains, trains, "--walk {walk}");
        assert_eq!(
            words(with_header),
            words(header).replace("updated", &format!("{walk} min walk · updated")),
            "--walk {walk}"
        );
        assert_eq!(
            subway::render::display_width(with_header),
            subway::render::display_width(header)
        );
    }
    assert_eq!(
        board(&["union sq", "--window", "30", "--walk", "0"]),
        without
    );
}

/// CLI-11, OUT-5: a walking time that isn't a whole number of minutes from 0 to 60 is
/// a usage error, exit 2, that says what it takes, before anything is fetched.
#[test]
fn walk_out_of_range() {
    for walk in ["61", "90", "six", "6.5", ""] {
        subway(&["union sq", "--walk", walk])
            .code(2)
            .stdout("")
            .stderr(contains("use a whole number of minutes from 0 to 60"));
    }
    subway(&["union sq", "--walk", "-1"]).code(2).stdout("");
}

/// What `args` print as JSON, in `sandbox`, without a word on stderr.
#[cfg(feature = "test-hooks")]
fn json_in(sandbox: &Sandbox, args: &[&str]) -> serde_json::Value {
    let run = sandbox.run(&[args, &["--json"]].concat());
    let run = run.success().stderr("");
    serde_json::from_slice(&run.get_output().stdout).unwrap()
}

/// On a board and in the alerts, `-l` chooses among the stations a name could mean, as
/// in `follow`: one the line stops at, even where the name is all of another's and only
/// a part of its own. It reads `6X` and the shuttles as the lines they are, any of
/// several lines will do, and a station the line stops at stays as the name alone has
/// it. A line that stops at none of them changes nothing, and nor does any for a stop ID.
#[cfg(feature = "test-hooks")]
#[test]
fn a_line_chooses_the_station() {
    let sandbox = Sandbox::new();
    for (station, lines, stop_id) in [
        ("bergen st", "F", "F20"),
        ("bergen st", "FX", "F20"),
        ("bergen st", "2", "236"),
        ("Bergen Street", "L,3", "236"),
        ("atlantic av", "Q", "R31"),
        ("atlantic av", "L", "L24"),
        ("atlantic av", "Q,L", "L24"),
        ("33 st", "7X", "716"),
        ("53 st", "6", "F11"),
        ("tremont av", "2", "214"),
        ("park pl", "S", "S03"),
        ("park pl", "FS", "S03"),
        // No name on Staten Island is another station's too, so the SIR can only leave
        // them as they are.
        ("atlantic av", "SIR", "L24"),
        ("atlantic av", "G", "L24"),
        // Court Sq-23 St, on the G, only looks like it, and Beach 25 St, on the A, only
        // ends in it.
        ("court st", "G", "R28"),
        ("25 st", "A", "R35"),
        ("236", "F", "236"),
        ("l24", "Q", "L24"),
        // Columbus Circle's stop ID, not 125 St.
        ("125", "4", "A24"),
    ] {
        for command in [&["show"][..], &["alerts"], &["alerts", "--upcoming"]] {
            let args = [command, &[station, "-l", lines]].concat();
            let json = json_in(&sandbox, &args);
            let stop_ids = json["station"]["stop_ids"].as_array().unwrap();
            assert_eq!(stop_ids[0], stop_id, "{args:?}");
        }
    }
    // The board and the list themselves, too, are those of the station's stop ID.
    for command in [&["show", "--no-alerts"][..], &["alerts"]] {
        let printed = |station| {
            let run = sandbox.run(&[command, &[station, "-l", "F"]].concat());
            let run = run.success().stderr("");
            text(&run.get_output().stdout)
        };
        assert_eq!(printed("bergen st"), printed("F20"), "{command:?}");
    }
}

/// CLI-10: where the lines stop at several of the stations a name could mean, only those
/// are listed, and where they stop at none, all of them, as without `-l`; either way, the
/// list says so, on the board and in the alerts, and it's a usage error.
#[test]
fn lines_that_leave_several_stations() {
    let several = "\
bay pkwy matches several stations on the N and D:
   B21  Bay Pkwy [D] — West End, Brooklyn
   N07  Bay Pkwy [N] — Sea Beach, Brooklyn
Use the stop ID on the left, or add the line's name after the station's (e.g.
bay pkwy west end).
";
    let none = "\
bay pkwy matches several stations, and the 7 doesn't normally stop at any of
them:
   B21  Bay Pkwy [D] — West End, Brooklyn
   N07  Bay Pkwy [N] — Sea Beach, Brooklyn
   F32  Bay Pkwy [F] — 6th Av - Culver, Brooklyn
Use the stop ID on the left, or add the line's name after the station's (e.g.
bay pkwy west end).
";
    // Rockaway Park-Beach 116 St, the only one the station list gives the A, is only
    // pointed at.
    let not_the_beach = "\
116 st matches several stations, and the A doesn't normally stop at any of them:
   A16  116 St [C B] — 8th Av - Fulton St, Manhattan
   622  116 St [6] — Lexington Av, Manhattan
   226  116 St [2 3] — Lenox - White Plains Rd, Manhattan
The A stops at Rockaway Park-Beach 116 St (H15).
Use the stop ID on the left, or add the line's name after the station's (e.g.
116 st fulton st).
";
    // A station that the list has no room for is named, though it's never chosen.
    let left_out = "The E stops at Sutphin Blvd-Archer Av-JFK Airport (G06).\n";
    subway(&["blv", "-l", "E"])
        .code(2)
        .stdout("")
        .stderr(starts_with(
            "blv matches several stations, and the E doesn't normally stop at any of them:\n",
        ))
        .stderr(contains(left_out));
    for command in ["show", "alerts"] {
        for (station, lines, expected) in [
            ("bay pkwy", "N,D", several),
            ("bay pkwy", "7", none),
            ("116 st", "A", not_the_beach),
        ] {
            for json in [&[][..], &["--json"]] {
                let args = [&[command, station, "-l", lines], json].concat();
                subway(&args).code(2).stdout("").stderr(expected);
            }
        }
    }
}

/// CLI-10: the longer name that a list suggests, with the same lines, shows one of the
/// stations it lists: the N's 86 St for the N and Q, not Lexington Av's.
#[cfg(feature = "test-hooks")]
#[test]
fn the_longer_name_suggested_shows_a_station_listed() {
    let sandbox = Sandbox::new();
    for (station, lines, example, stop_id) in [
        ("86 st", "N,Q", "86 st sea beach", "N10"),
        ("53 st", "E", "53 st lexington av", "F11"),
        ("bergen st", "L", "bergen st culver", "F20"),
        ("Jamaica", "7", "Jamaica 179 st", "F01"),
    ] {
        let run = sandbox.run(&[station, "-l", lines]).code(2);
        let said = text(&run.get_output().stderr).replace('\n', " ");
        assert!(said.ends_with(&format!(" (e.g. {example}). ")), "{said}");
        let run = sandbox.run(&[example, "-l", lines, "--json"]).success();
        let json: serde_json::Value = serde_json::from_slice(&run.get_output().stdout).unwrap();
        assert_eq!(json["station"]["stop_ids"][0], stop_id, "{example}");
    }
}

/// CLI-8: a favorite written by hand with a station's name means the station that its own
/// lines choose, whatever `-l` says, which only chooses the trains shown there.
#[cfg(feature = "test-hooks")]
#[test]
fn a_line_doesnt_move_a_favorite() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[favorites.home]\nstation = \"86 st\"\nlines = [\"Q\"]\n\n\
         [favorites.bk]\nstation = \"atlantic av\"\nlines = [\"L\"]\n",
    );
    for (favorite, line, stop_id) in [("home", "1", "Q04"), ("bk", "Q", "L24")] {
        for command in ["show", "alerts"] {
            for lines in [&[][..], &["-l", line]] {
                let args = [&[command, favorite], lines].concat();
                let json = json_in(&sandbox, &args);
                assert_eq!(json["station"]["stop_ids"][0], stop_id, "{args:?}");
            }
        }
    }
    // No Q stops there.
    let run = sandbox.run(&["bk", "-l", "Q", "--no-alerts"]).success();
    let board = text(&run.get_output().stdout);
    assert!(board.starts_with("Atlantic Av   Q  "), "{board}");
    assert!(board.contains("No trains"), "{board}");
}

/// CLI-10: a favorite written by hand whose station's name fits several stations, even
/// with its lines, is named in the list, with the command that saves it again by stop ID,
/// which works; the config file is where to fix one that the command would drop
/// something of.
#[cfg(feature = "test-hooks")]
#[test]
fn a_favorite_that_could_mean_several_stations() {
    let sandbox = Sandbox::new();
    let many = "[favorites.\"my way\"]\nstation = \"bay pkwy\"\nlines = [\"N\", \"D\"]\n\
                direction = \"S\"\nwalk = 6\n";
    sandbox.write_config(many);
    let said = "\
bay pkwy (favorite `my way`) matches several stations on the N and D:
   B21  Bay Pkwy [D] — West End, Brooklyn
   N07  Bay Pkwy [N] — Sea Beach, Brooklyn
Save the favorite again with the stop ID of the one you mean, on the left, as in
subway fav add 'my way' B21 -l N,D -d down --walk 6.
";
    for args in [
        &["my way"][..],
        &["my way", "-l", "F"],
        &["alerts", "my way"],
        &["follow", "my way"],
    ] {
        sandbox.run(args).code(2).stdout("").stderr(said);
    }
    sandbox
        .run(&[
            "fav", "add", "my way", "B21", "-l", "N,D", "-d", "down", "--walk", "6",
        ])
        .success();
    let json = json_in(&sandbox, &["my way", "--no-alerts"]);
    assert_eq!(json["station"]["stop_ids"][0], "B21");
    assert_eq!(json["walk"], 6);

    let two = "[[favorites.\"my way\".stations]]\nstation = \"bay pkwy\"\n\n\
               [[favorites.\"my way\".stations]]\nstation = \"L08\"\n";
    let misread = many.replace("walk = 6", "walk = 90");
    let hidden = many.replace("\"my way\"", "search");
    for (config, name) in [(two, "my way"), (&misread, "my way"), (&hidden, "search")] {
        sandbox.write_config(config);
        let run = sandbox.run(&["show", name]).code(2).stdout("");
        let said = text(&run.get_output().stderr);
        assert!(
            said.contains(&format!("bay pkwy (favorite `{name}`) matches several"))
                && said.ends_with(
                    "\nGive it the stop ID of the one you mean, on the left, as its station in \
                     the\nconfig file (subway fav list shows where).\n"
                ),
            "{said}"
        );
    }
}

/// CLI-12: the command under the board lists the alerts of the station the board shows,
/// with the lines that chose it.
#[cfg(feature = "test-hooks")]
#[test]
fn the_alerts_command_keeps_the_station() {
    let sandbox = Sandbox::new();
    let args = ["atlantic av", "-l", "4"];
    let run = sandbox.run(&args).success();
    let board = text(&run.get_output().stdout);
    let (_, command) = board
        .split_once("subway alerts ")
        .unwrap_or_else(|| panic!("{board}"));
    assert_eq!(command.trim_end(), "atlantic av -l 4");
    let words: Vec<&str> = ["alerts"]
        .into_iter()
        .chain(command.split_whitespace())
        .collect();
    assert_eq!(
        json_in(&sandbox, &words)["station"],
        json_in(&sandbox, &args)["station"]
    );
}

/// CLI-8: a favorite's name comes before a station's, whatever `-l` says: a favorite
/// called `bergen st`, at Bedford Av, is that.
#[cfg(feature = "test-hooks")]
#[test]
fn a_line_doesnt_pass_over_a_favorite() {
    let sandbox = Sandbox::new();
    sandbox.write_config("[favorites.\"bergen st\"]\nstation = \"L08\"\n");
    for command in ["show", "alerts"] {
        let json = json_in(&sandbox, &[command, "bergen st", "-l", "F"]);
        assert_eq!(json["station"]["name"], "Bedford Av", "{command}");
    }
}

/// CLI-10, OUT-5: a name that fits several stations lists them, with the stop IDs to
/// use instead, and exits 2.
#[test]
fn ambiguous_station() {
    let expected = "\
86 st matches several stations:
   R44  86 St [R] — 4th Av, Brooklyn
   N10  86 St [N] — Sea Beach, Brooklyn
   A20  86 St [C B] — 8th Av - Fulton St, Manhattan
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

/// CLI-4, OUT-5: the limit counts characters, including the spaces between words.
/// Every command refuses a longer query before looking anything up or repeating it.
#[test]
fn long_station_queries() {
    for length in [199, 200] {
        let name = "bedford av";
        let query = format!("{name}{}", "é".repeat(length - name.len()));
        subway(&["search", &query])
            .success()
            .stdout(contains("L08"))
            .stderr(ACCESSIBILITY_NOTE);
    }

    let over = "x".repeat(201);
    let word = "x".repeat(100);
    for args in [
        &["search", &over][..],
        &["search", &word, &word, "--accessible"],
        &[&over, "-l", "F"],
        &["show", &over],
        &["alerts", &over],
        &["follow", &over],
        &["fav", "add", "home", &over],
        &["fav", "rm", "home", "--station", &over],
    ] {
        subway(args)
            .code(2)
            .stdout("")
            .stderr(starts_with("error:").and(contains("200 characters")))
            .stderr(contains(&word).not());
    }
}

/// CLI-9, OUT-5: a name that fits no station exits 1.
#[test]
fn unknown_station() {
    let expected = "No station matches xyzzy. Try a stop ID, or `subway search <words>`.\n";
    for args in [&["xyzzy"][..], &["alerts", "xyzzy"]] {
        subway(args).code(1).stdout("").stderr(expected);
    }
}

/// CLI-9, OUT-5: a favorite whose saved station matches nothing says which favorite
/// it is, and exits 1.
#[test]
fn favorite_station_gone() {
    let sandbox = Sandbox::new();
    let path = sandbox.config_path();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "[favorites.gone]\nstation = \"Z99\"\n").unwrap();
    let expected = "No station matches Z99 (favorite `gone`). Try a stop ID, or `subway search\n\
                    <words>`.\n";
    for args in [&["Gone"][..], &["alerts", "gone"]] {
        sandbox.run(args).code(1).stdout("").stderr(expected);
    }
}

/// CLI-8: a stop ID names its station exactly, in any case.
#[cfg(feature = "test-hooks")]
#[test]
fn stop_id() {
    subway(&["626"])
        .success()
        .stdout(predicate::str::starts_with("86 St "));
    subway(&["l08"])
        .success()
        .stdout(predicate::str::starts_with("Bedford Av "));
}

/// A config file that isn't valid TOML, as a hand edit might leave it: its first
/// table's header isn't closed.
const MALFORMED: &str = "[favorites.home\nstation = \"L08\"\n";

/// What's wrong with [`MALFORMED`] in `sandbox`, as `subway fav` reports it.
fn malformed_error(sandbox: &Sandbox) -> String {
    format!(
        "{} isn't valid TOML at line 1, column 16: unclosed table, expected `]`",
        sandbox.config_path().display()
    )
}

/// What a run of `subway` with `args` skips when the config file can't be read: the
/// favorites for `alerts`, and the settings too for a board, which uses them.
fn skipped(args: &[&str]) -> &'static str {
    if args.first() == Some(&"alerts") {
        "favorites"
    } else {
        "favorites and settings"
    }
}

/// The note that [`MALFORMED`] in `sandbox` is skipped by a run with `args`.
fn malformed_note(sandbox: &Sandbox, args: &[&str]) -> String {
    format!(
        "Note: {}. Skipping {}.\n",
        malformed_error(sandbox),
        skipped(args)
    )
}

/// CLI-9, CFG-3, OUT-5: with favorites skipped, a query that matches no station may
/// have been meant as a favorite, so after the note about the config file, the error
/// points back to it before suggesting a stop ID or a search. It still exits 1.
#[test]
fn unknown_station_with_malformed_config() {
    let sandbox = Sandbox::new();
    sandbox.write_config(MALFORMED);
    for args in [&["home"][..], &["alerts", "home"]] {
        let expected = format!(
            "{}No station matches home. If it's a favorite, see the note above; otherwise \
             try a\nstop ID, or `subway search <words>`.\n",
            malformed_note(&sandbox, args)
        );
        sandbox.run(args).code(1).stdout("").stderr(expected);
    }
}

/// CFG-3, OUT-1, OUT-5: a broken config file doesn't stop a board or a station's
/// alerts. They're shown on stdout as without a config file, exiting 0, after a note
/// on stderr that says where the file is broken and that favorites are skipped.
#[cfg(feature = "test-hooks")]
#[test]
fn malformed_config() {
    let clean = Sandbox::new();
    let sandbox = Sandbox::new();
    sandbox.write_config(MALFORMED);
    for args in [
        &["union", "sq"][..],
        &["show", "union", "sq", "-l", "L", "--no-alerts"],
        &["alerts", "union", "sq"],
    ] {
        let expected = text(&clean.run(args).success().stderr("").get_output().stdout);
        assert!(!expected.is_empty(), "{args:?}");
        sandbox
            .run(args)
            .success()
            .stdout(expected)
            .stderr(malformed_note(&sandbox, args));
    }
}

/// CFG-3, OUT-5: `subway fav` still stops at a broken config file, exiting 1, rather
/// than overwrite a file it couldn't read, or list favorites it can't see, as text or
/// as JSON. The file is left as it was.
#[test]
fn fav_with_malformed_config() {
    let sandbox = Sandbox::new();
    sandbox.write_config(MALFORMED);
    let expected = format!("{}\n", malformed_error(&sandbox));
    for args in [
        &["fav", "add", "work", "union", "sq"][..],
        &["fav", "rm", "home"],
        &["fav", "list"],
        &["fav", "list", "--json"],
    ] {
        sandbox
            .run(args)
            .code(1)
            .stdout("")
            .stderr(expected.clone());
    }
    let config = std::fs::read_to_string(sandbox.config_path()).unwrap();
    assert_eq!(config, MALFORMED);
}

/// CFG-3: commands that don't look up a station don't read the config file, so a
/// broken one goes unmentioned: `subway alerts` without a station shows alerts for
/// lines or everywhere, and `subway search` searches. (`subway` alone may be for a
/// default favorite, so it reads the file: see `no_default_with_malformed_config`.)
#[cfg(feature = "test-hooks")]
#[test]
fn malformed_config_unused() {
    let sandbox = Sandbox::new();
    sandbox.write_config(MALFORMED);
    for args in [&["alerts"][..], &["alerts", "-l", "L"]] {
        sandbox.run(args).success().stderr("");
    }
    sandbox
        .run(&["search", "bedford"])
        .success()
        .stderr(ACCESSIBILITY_NOTE);
}

/// CLI-3, CFG-3, OUT-5: a config file that isn't valid TOML may name a default
/// favorite, so `subway` alone doesn't print the help: as with options and no
/// station, the note about the file comes first, and then the error, which points
/// back to it, exiting 2.
#[test]
fn no_default_with_malformed_config() {
    let sandbox = Sandbox::new();
    sandbox.write_config(MALFORMED);
    for args in [&[][..], &["-w"], &["show", "--json"]] {
        let expected = format!(
            "{}No station given, and the config file, which may name a default favorite, \
             was\nskipped (see the note above). Name a station, as in `subway union sq -w`, \
             or fix\nthe file.\n",
            malformed_note(&sandbox, &["show"])
        );
        sandbox.run(args).code(2).stdout("").stderr(expected);
    }
}

/// CLI-3: where no config file can be, because its directory is a file or it's a
/// directory itself, there's no default either, so `subway` alone prints the help, as
/// without a file, saying nothing about it. Options without a station still note the
/// file, as a board does. Unix only: Windows reports a directory read as a file as a
/// lack of permission, which a file may have too.
#[cfg(unix)]
#[test]
fn help_where_no_config_file_can_be() {
    let help = text(&Sandbox::new().run(&["-h"]).success().get_output().stdout);
    let is_a_directory = Sandbox::new();
    std::fs::create_dir_all(is_a_directory.config_path()).unwrap();
    let in_a_file = Sandbox::new();
    std::fs::write(in_a_file.config_path().parent().unwrap(), "").unwrap();
    for sandbox in [is_a_directory, in_a_file] {
        sandbox.run(&[]).code(2).stdout(help.clone()).stderr("");
        sandbox.run(&["-w"]).code(2).stdout("").stderr(contains(
            "Skipping favorites and settings.\nNo station given",
        ));
    }
}

/// CFG-3: a config file that can't be read doesn't stop a board or a station's alerts
/// either, while `fav` stops at it. Here it's a directory, which no platform can read
/// as a file. The reason comes from the system, so only the rest of the note is
/// checked.
#[cfg(feature = "test-hooks")]
#[test]
fn unreadable_config() {
    let sandbox = Sandbox::new();
    std::fs::create_dir_all(sandbox.config_path()).unwrap();
    let error = format!("couldn't read {}: ", sandbox.config_path().display());
    for (args, title) in [
        (&["bedford av"][..], "Bedford Av "),
        (&["alerts", "bedford av"], "Alerts · Bedford Av\n"),
    ] {
        let assert = sandbox
            .run(args)
            .success()
            .stdout(predicate::str::starts_with(title));
        let stderr = text(&assert.get_output().stderr);
        assert!(
            stderr.starts_with(&format!("Note: {error}"))
                && stderr.ends_with(&format!(". Skipping {}.\n", skipped(args)))
                && stderr.lines().count() == 1,
            "{args:?}: {stderr}"
        );
    }
    for args in [&["fav", "add", "home", "bedford av"][..], &["fav", "list"]] {
        sandbox
            .run(args)
            .code(1)
            .stdout("")
            .stderr(predicate::str::starts_with(error.clone()));
    }
}

/// CFG-3: a config file without permission to read it is skipped with the system's
/// reason. Not checked when running as root, who can read it anyway.
#[cfg(all(unix, feature = "test-hooks"))]
#[test]
fn config_without_permission() {
    use std::os::unix::fs::PermissionsExt as _;

    let sandbox = Sandbox::new();
    sandbox.write_config("[favorites.home]\nstation = \"L08\"\n");
    let path = sandbox.config_path();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&path).is_ok() {
        return;
    }
    let error = format!(
        "couldn't read {}: Permission denied (os error 13)",
        path.display()
    );
    for args in [&["union", "sq"][..], &["alerts", "union", "sq"]] {
        sandbox
            .run(args)
            .success()
            .stdout(predicate::str::is_empty().not())
            .stderr(format!("Note: {error}. Skipping {}.\n", skipped(args)));
    }
    sandbox
        .run(&["fav", "rm", "home"])
        .code(1)
        .stdout("")
        .stderr(format!("{error}\n"));
}

/// CFG-1, CFG-3: with nowhere to look for a config file, a board is shown without
/// favorites, after a note, and `fav` stops. Only on Windows, where that's `APPDATA`
/// being unset: elsewhere the home directory is also looked up in the system's user
/// database, which would find the real one.
#[cfg(all(windows, feature = "test-hooks"))]
#[test]
fn no_config_directory() {
    let sandbox = Sandbox::new();
    let run = |args: &[&str]| {
        let mut command = sandbox.command(args);
        command.env_remove("APPDATA");
        Command::from_std(command).assert()
    };
    run(&["bedford av"])
        .success()
        .stdout(predicate::str::starts_with("Bedford Av "))
        .stderr(
            "Note: can't find a config directory: set APPDATA. Skipping favorites and \
             settings.\n",
        );
    run(&["fav", "list"])
        .code(1)
        .stdout("")
        .stderr("can't find a config directory: set APPDATA\n");
    // With nowhere to look for a default, `subway` alone prints the help.
    run(&[])
        .code(2)
        .stdout(contains("Usage: subway [STATION]..."))
        .stderr("");
}

/// CLI-15: search lists matching stations with their stop IDs, after the note on
/// accessibility.
#[test]
fn search() {
    subway(&["search", "bedford"])
        .success()
        .stdout(contains("L08"))
        .stderr(ACCESSIBILITY_NOTE);
}

/// CLI-15, STN-7: the table has a stop ID, name, lines, borough and accessibility per
/// station, best match first, columns two spaces apart. The 86 Sts are accessible
/// (R44), not (N10), or accessible northbound only (626), with the MTA's note.
#[test]
fn search_table() {
    let expected = "\
Stop ID  Station  Lines        Borough    Access
R44      86 St     R           Brooklyn   accessible
N10      86 St     N           Brooklyn   no
A20      86 St     C   B       Manhattan  no
121      86 St     1           Manhattan  no
626      86 St     4   5   6   Manhattan  ↑ only (Uptown local only)
Q04      86 St     Q           Manhattan  accessible
";
    subway(&["search", "86", "st"])
        .success()
        .stdout(expected)
        .stderr(ACCESSIBILITY_NOTE);
}

/// `--accessible` lists only the stations accessible on at least one line, even one
/// way only, as 86 St on the Lexington Av line is; with `--json` too. When none
/// matches, it says so, exiting 1.
#[test]
fn search_accessible_only() {
    let expected = "\
Stop ID  Station  Lines        Borough    Access
R44      86 St     R           Brooklyn   accessible
626      86 St     4   5   6   Manhattan  ↑ only (Uptown local only)
Q04      86 St     Q           Manhattan  accessible
";
    let sandbox = Sandbox::new();
    sandbox
        .run(&["search", "86", "st", "--accessible"])
        .success()
        .stdout(expected)
        .stderr(ACCESSIBILITY_NOTE);
    let json = sandbox
        .run(&["search", "--accessible", "--json", "86", "st"])
        .success()
        .get_output()
        .stdout
        .clone();
    let json: serde_json::Value = serde_json::from_str(&text(&json)).unwrap();
    let stop_ids: Vec<&str> = json["stations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|station| station["stop_ids"][0].as_str().unwrap())
        .collect();
    assert_eq!(stop_ids, ["R44", "626", "Q04"]);
    sandbox.run(&["search", "astoria", "ditmars"]).success();
    sandbox
        .run(&["search", "astoria", "ditmars", "--accessible"])
        .code(1)
        .stdout("")
        .stderr(format!(
            "{ACCESSIBILITY_NOTE}No matching accessible stations.\n"
        ));
}

/// The accessibility of a station in each way the data has, one search each, as the
/// table shows it: accessible (Astoria Blvd), partly, with each line's (14 St-Union
/// Sq), accessible one way only (50 St, southbound) and not accessible
/// (Astoria-Ditmars Blvd).
#[test]
fn search_accessibility_snapshots() {
    let sandbox = Sandbox::new();
    for (name, command) in [
        ("search_accessible", "search astoria blvd"),
        ("search_partly_accessible", "search union sq"),
        ("search_one_direction", "search 50 st 8 av"),
        ("search_not_accessible", "search astoria ditmars"),
    ] {
        assert_run_snapshot(&sandbox, name, command, 80);
    }
}

/// An Access cell too wide for its column wraps between groups, before each `(` and
/// before notes after lines, so at the widths where they fit, no line of the table
/// ends inside a group's lines: a screen reader reading line by line hears each word
/// with its own lines. A line that opens a group without closing it ends with the
/// lines' colon, before the notes, which may wrap.
#[test]
fn search_access_cells_wrap_at_groups() {
    let sandbox = Sandbox::new();
    for query in [&["search", "union", "sq"][..], &["search", "court", "sq"]] {
        for width in [80, 60] {
            let stdout = run_at(&sandbox, query, width, ACCESSIBILITY_NOTE);
            for line in stdout.lines() {
                let (open, close) = (line.matches('(').count(), line.matches(')').count());
                assert!(
                    open <= close || (open == close + 1 && line.ends_with(':')),
                    "{query:?} at {width}: {line:?} in\n{stdout}"
                );
            }
        }
    }
}

/// Every run of `subway search` writes the note on accessibility to stderr, whatever
/// the width, whether or not it finds anything, and with `--json` too, whose notes
/// repeat it. Nothing turns it off.
#[test]
fn search_notes_on_every_run() {
    let sandbox = Sandbox::new();
    for (args, code) in [
        (&["search", "bedford"][..], 0),
        (&["search", "zzzz"], 1),
        (&["search", "--json", "bedford"], 0),
        (&["search", "zzzz", "--json"], 1),
        (&["search", "--accessible", "bedford"], 0),
    ] {
        for width in TABLE_WIDTHS {
            let output = sandbox
                .command(args)
                .env("COLUMNS", width.to_string())
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(code), "{args:?}");
            let stderr = text(&output.stderr);
            assert!(
                words(&stderr).starts_with(&words(ACCESSIBILITY_NOTE)),
                "{args:?} at {width}: {stderr}"
            );
            if code == 0 {
                assert_eq!(words(&stderr), words(ACCESSIBILITY_NOTE), "{args:?}");
            }
            assert!(
                stderr.lines().any(
                    |line| line == "https://www.mta.info/elevator-escalator-status"
                        || line.starts_with("https://www.mta.info/elevator-escalator-status ")
                ),
                "the link is never split: {stderr}"
            );
            if args.contains(&"--json") && code == 0 {
                let json: serde_json::Value = serde_json::from_str(&text(&output.stdout)).unwrap();
                assert_eq!(
                    json["warnings"]["notes"],
                    serde_json::json!([ACCESSIBILITY_NOTE_JSON])
                );
            }
        }
    }
}

/// The widths the fitted tables are snapshotted at: the usual terminal, two narrower
/// ones, and one far too narrow for a four-column table.
const TABLE_WIDTHS: [usize; 4] = [80, 60, 40, 20];

/// Runs `subway` with `args` in `sandbox` at `width` columns, and checks it succeeds
/// and prints nothing on stderr but `stderr`'s words, wrapped any way: nothing at all
/// when that's empty. Returns stdout.
fn run_at(sandbox: &Sandbox, args: &[&str], width: usize, stderr: &str) -> String {
    let output = sandbox
        .command(args)
        .env("COLUMNS", width.to_string())
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let written = text(&output.stderr);
    if stderr.is_empty() {
        assert_eq!(written, "");
    } else {
        assert_eq!(words(&written), words(stderr));
    }
    text(&output.stdout)
}

/// Checks that every line of `text` fits in `width` columns.
fn assert_fits(text: &str, width: usize) {
    for line in text.lines() {
        assert!(
            subway::render::display_width(line) <= width,
            "wider than {width}: {line:?}"
        );
    }
}

/// CLI-15, OUT-3: a table too wide for the terminal wraps its cells within their
/// columns: the lines between badges, then the names between words, keeping the stop
/// ID and borough whole as long as that's enough, and leaving the borough out first
/// when the headers and words can't all stay whole. Times Sq-42 St has twelve lines;
/// Fulton St's results have long names too, one too long at 40 columns even without
/// the borough; Court Sq's and Union Sq's have long Access cells. Times Sq's, Court
/// Sq's and Union Sq's are also drawn at 45 columns, still without the borough.
#[test]
fn search_tables_fit_the_width() {
    let sandbox = Sandbox::new();
    for (name, args, widths) in [
        (
            "times_sq",
            &["search", "times", "sq"][..],
            &[80, 60, 45, 40, 20][..],
        ),
        ("fulton", &["search", "fulton"], &TABLE_WIDTHS),
        ("court_sq", &["search", "court", "sq"], &[60, 45, 40]),
        ("union_sq", &["search", "union", "sq"], &[60, 45, 40]),
    ] {
        for &width in widths {
            let stdout = run_at(&sandbox, args, width, ACCESSIBILITY_NOTE);
            assert_fits(&stdout, width);
            insta::with_settings!({
                description => format!("subway {} at {width} columns", args.join(" ")),
                omit_expression => true,
            }, {
                insta::assert_snapshot!(format!("search_{name}_{width}"), stdout);
            });
        }
    }
}

/// OUT-3: on a terminal too narrow for a search's table with every header and word
/// whole, `subway search` leaves out the Borough column, and splits only the words
/// that can't fit even then, such as Clinton-Washington in Fulton St's results at 40
/// columns, never `accessible` or `Manhattan`. The borough is back as soon as the
/// table fits with every header and word whole: for `times sq`, from 46 columns, the
/// widest header or word of each of the five columns (`Stop ID`, `Tremont`, `Lines`,
/// `Manhattan`, `accessible`) and the gaps between them, so `Stop ID` never wraps to
/// make room for it. The JSON keeps the borough at any width.
#[test]
fn search_tables_leave_out_the_borough_before_splitting_words() {
    let sandbox = Sandbox::new();
    for (args, borough_from, may_split) in [
        (&["search", "times", "sq"][..], 46, &[][..]),
        (&["search", "court", "sq"], 53, &[]),
        (&["search", "union", "sq"], 47, &[]),
        (&["search", "fulton"], 57, &["Clinton-Washington"]),
    ] {
        // Every word the table has at any width, its header's included.
        let words: Vec<String> = run_at(&sandbox, args, 1000, ACCESSIBILITY_NOTE)
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        for width in [40, 45, 60, borough_from - 1, borough_from] {
            let stdout = run_at(&sandbox, args, width, ACCESSIBILITY_NOTE);
            assert_fits(&stdout, width);
            for word in stdout.split_whitespace() {
                assert!(
                    words.iter().any(|whole| whole == word)
                        || may_split.iter().any(|long| long.contains(word)),
                    "{args:?} at {width}: {word:?} split in\n{stdout}"
                );
            }
            let header = stdout.lines().next().unwrap();
            assert_eq!(
                header.contains("Borough"),
                width >= borough_from,
                "{args:?} at {width}:\n{stdout}"
            );
            assert!(
                width < borough_from || header.starts_with("Stop ID "),
                "{args:?} at {width}:\n{stdout}"
            );
            assert_eq!(
                stdout.contains("Manhattan "),
                width >= borough_from,
                "{args:?} at {width}:\n{stdout}"
            );
        }
        let mut json_args = args.to_vec();
        json_args.push("--json");
        let json: serde_json::Value =
            serde_json::from_str(&run_at(&sandbox, &json_args, 40, ACCESSIBILITY_NOTE)).unwrap();
        for station in json["stations"].as_array().unwrap() {
            assert!(station["borough"].is_string(), "{args:?}: {station}");
        }
    }
}

/// CLI-15, OUT-5: no results exits 1 with a message on stderr, after the note on
/// accessibility.
#[test]
fn search_without_results() {
    subway(&["search", "zzzz"])
        .code(1)
        .stdout("")
        .stderr(format!("{ACCESSIBILITY_NOTE}No matching stations.\n"));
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
        "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.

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
/// Using the saved direction is tested in `favorite_with_direction`.
#[test]
fn fav_add_with_direction() {
    subway(&["fav", "add", "work", "union", "sq", "-l", "L", "-d", "down"])
        .success()
        .stdout(contains("Saved work → 14 St-Union Sq (L) ↓ Brooklyn  "));
}

/// CLI-16, CFG-4, OUT-5: a command's name can't be a favorite's, in any case, and
/// nothing is saved.
#[test]
fn fav_add_reserved_name() {
    let sandbox = Sandbox::new();
    for name in [
        "search",
        "Show",
        "alerts",
        "fav",
        "help",
        "completions",
        "Follow",
    ] {
        sandbox
            .run(&["fav", "add", name, "union sq"])
            .code(2)
            .stdout("")
            .stderr(format!("{name} is a subway command; pick another name.\n"));
    }
    assert!(!sandbox.config_path().exists());
}

/// CLI-16, OUT-5: a favorite's name can't be empty or only whitespace, and nothing
/// is saved.
#[test]
fn fav_add_empty_name() {
    let sandbox = Sandbox::new();
    for name in ["", " ", "\t \n"] {
        sandbox
            .run(&["fav", "add", name, "635"])
            .code(2)
            .stdout("")
            .stderr("A favorite needs a name, such as home.\n");
    }
    assert!(!sandbox.config_path().exists());
}

/// CLI-16: a new name that also names a station in full, as `search` normalizes it,
/// is saved, after a note on stderr saying that `subway <name>` now shows the
/// favorite and the station is still there by its stop ID; or for a name of several
/// stations, by the stop IDs `subway search` lists. A name that only resembles a
/// station's, as `work` does York St, or is a word or a number of one, gets no note,
/// and nor does saving the favorite again or adding a station to it. The note comes
/// only once the favorite is saved: a save that fails gets none.
#[test]
fn fav_add_station_name() {
    let sandbox = Sandbox::new();
    let flat = |stream: &[u8]| words(&text(stream)).join(" ");
    for (name, saved) in [("union sq", "union sq"), ("Union Square", "union square")] {
        let run = sandbox
            .run(&["fav", "add", name, "635", "-l", "6"])
            .success()
            .stdout(predicate::str::starts_with(format!(
                "Saved {saved} → 14 St-Union Sq (6)  "
            )))
            .get_output()
            .clone();
        assert_eq!(
            flat(&run.stderr),
            format!(
                "Note: {saved} also names a station, 14 St-Union Sq, so subway '{saved}' will \
                 now show this favorite; the station is still there by its stop ID, as in \
                 subway R20."
            )
        );
    }
    let several = sandbox
        .run(&["fav", "add", "86 st", "626"])
        .success()
        .get_output()
        .clone();
    assert_eq!(
        flat(&several.stderr),
        "Note: 86 st also names several stations, so subway '86 st' will now show this \
         favorite; they're still there by their stop IDs, which subway search '86 st' lists."
    );
    for name in [
        "86th street",
        "14 st",
        "court sq",
        "times sq",
        "grand central",
    ] {
        let run = sandbox
            .run(&["fav", "add", name, "635"])
            .success()
            .get_output()
            .clone();
        let saved = name.to_lowercase();
        assert!(
            flat(&run.stderr).starts_with(&format!("Note: {saved} also names ")),
            "{name}: {}",
            flat(&run.stderr)
        );
    }
    for name in [
        "work", "home", "unoin sq", "union", "court", "st", "86", "6", "times",
    ] {
        sandbox
            .run(&["fav", "add", name, "york st"])
            .success()
            .stderr("");
    }
    // Saved again, or given another station: the name took the station's place
    // already.
    sandbox
        .run(&["fav", "add", "union sq", "635", "-l", "L"])
        .success()
        .stderr("");
    sandbox
        .run(&["fav", "add", "union sq", "bedford av", "--append"])
        .success()
        .stderr("");
    let config = std::fs::read_to_string(sandbox.config_path()).unwrap();
    for name in ["union sq", "union square", "86 st", "work", "union"] {
        assert!(
            config.contains(&format!("[favorites.\"{name}\"]"))
                || config.contains(&format!("[[favorites.\"{name}\".stations]]")),
            "{config}"
        );
    }

    // A save that fails says why, and nothing about the station.
    let broken = Sandbox::new();
    broken.write_config("favorites = 3\n");
    let run = broken
        .run(&["fav", "add", "union sq", "635"])
        .code(1)
        .stdout("")
        .get_output()
        .clone();
    let stderr = flat(&run.stderr);
    assert!(stderr.starts_with("Couldn't save union sq:"), "{stderr}");
    assert!(!stderr.contains("also names"), "{stderr}");
}

/// CLI-8, CLI-16, OUT-5: a stop ID can't be a favorite's name, in any case or with
/// spaces around it, since a stop ID always means its station: a usage error (exit 2)
/// saying so, and nothing is written, to a new config file or one that's there. A
/// name that only starts like one is fine.
#[test]
fn fav_add_stop_id_name() {
    let sandbox = Sandbox::new();
    for (name, shown, station) in [
        ("l08", "L08", "Bedford Av"),
        ("L08", "L08", "Bedford Av"),
        ("635", "635", "14 St-Union Sq"),
        (" r20 ", "R20", "14 St-Union Sq"),
    ] {
        sandbox
            .run(&["fav", "add", name, "union sq"])
            .code(2)
            .stdout("")
            .stderr(predicate::function(move |stderr: &str| {
                words(stderr).join(" ")
                    == format!(
                        "{shown} is the stop ID of {station}, and a stop ID always means its \
                         station; pick another name."
                    )
            }));
    }
    assert!(!sandbox.config_path().exists());
    sandbox.run(&["fav", "add", "home", "635"]).success();
    let before = std::fs::read(sandbox.config_path()).unwrap();
    sandbox
        .run(&["fav", "add", "L08", "bedford av", "--append"])
        .code(2)
        .stdout("");
    assert_eq!(std::fs::read(sandbox.config_path()).unwrap(), before);
    sandbox
        .run(&["fav", "add", "l08x", "bedford av"])
        .success()
        .stderr("");
}

/// CLI-16, OUT-5: a name starting with `-`, which `subway` would read as an option,
/// is a usage error (exit 2) saying so, and nothing is written; a `-` further in is
/// fine.
#[test]
fn fav_add_option_name() {
    let sandbox = Sandbox::new();
    for (name, shown) in [("-w", "-w"), (" --json", "--json"), ("-", "-")] {
        sandbox
            .run(&["fav", "add", "--", name, "635"])
            .code(2)
            .stdout("")
            .stderr(format!(
                "{shown} starts with -, so subway would read it as an option; pick another \
                 name.\n"
            ));
    }
    assert!(!sandbox.config_path().exists());
    sandbox
        .run(&["fav", "add", "work-2", "635"])
        .success()
        .stderr("");
}

/// CLI-16, OUT-5: a name with an invisible character, a bidi control, a control
/// character, a space other than the plain one or a look-alike that shows nothing is a
/// usage error (exit 2) naming it, and nothing is written, to a new config file or one
/// that's there; the same name without it is saved. Names with the joiners that emoji
/// and Persian words need are saved.
#[test]
fn fav_add_hidden_characters() {
    let sandbox = Sandbox::new();
    for (name, code) in [
        ("home\u{200b}", "U+200B"),
        ("\u{202e}emoh", "U+202E"),
        ("ho\u{1b}[31mme", "U+001B"),
        ("home\u{2028}2", "U+2028"),
        ("my\u{a0}home", "U+00A0"),
        ("home\u{fe0f}", "U+FE0F"),
        ("café\u{fe0f}", "U+FE0F"),
        ("дом\u{e0067}", "U+E0067"),
        ("home\u{ad}", "U+00AD"),
        ("\u{3164}", "U+3164"),
        ("home\u{e0100}", "U+E0100"),
        ("home\u{206a}", "U+206A"),
        ("home\u{180f}", "U+180F"),
        ("home\u{2800}", "U+2800"),
        ("home\u{fff9}", "U+FFF9"),
    ] {
        sandbox
            .run(&["fav", "add", name, "635"])
            .code(2)
            .stdout("")
            .stderr(predicate::function(move |stderr: &str| {
                words(stderr).join(" ")
                    == format!(
                        "A favorite's name can't have control characters, line breaks, bidi \
                         controls, invisible characters or spaces other than the plain one, \
                         which let names that look the same differ; this one has {code}. Type \
                         the name again without it."
                    )
            }));
    }
    assert!(!sandbox.config_path().exists());
    sandbox.run(&["fav", "add", "home", "635"]).success();
    let before = std::fs::read(sandbox.config_path()).unwrap();
    sandbox
        .run(&["fav", "add", "home\u{200b}", "bedford av", "--append"])
        .code(2)
        .stdout("");
    assert_eq!(std::fs::read(sandbox.config_path()).unwrap(), before);
    for name in [
        "family 👨\u{200d}👩\u{200d}👧",
        "می\u{200c}خوام",
        "i ❤\u{fe0f} ny",
        "1\u{fe0f}\u{20e3}",
        "home 🅿\u{fe0f}",
        "🏴\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
    ] {
        sandbox
            .run(&["fav", "add", name, "635"])
            .success()
            .stderr("")
            .stdout(predicate::str::starts_with(format!("Saved {name} → ")));
    }
    // The metro sign is the one emoji with a lowercase form, so it's saved as that, as
    // any name is lowercased, and found as typed.
    sandbox
        .run(&["fav", "add", "home Ⓜ\u{fe0f}", "635"])
        .success()
        .stdout(predicate::str::starts_with("Saved home ⓜ\u{fe0f} → "));
    sandbox
        .run(&["fav", "rm", "home Ⓜ\u{fe0f}"])
        .success()
        .stderr("");
}

/// CFG-5, CLI-16, CLI-17: a favorite saved with a name that `subway fav add` refuses
/// for a character that shows nothing, by an earlier release or by hand, still shows
/// its board, can be the default, and can be removed.
#[cfg(feature = "test-hooks")]
#[test]
fn favorites_with_hidden_characters_still_work() {
    for hidden in [
        "home\u{e0100}",
        "home\u{206a}",
        "home\u{180f}",
        "home\u{2800}",
    ] {
        let sandbox = Sandbox::new();
        sandbox.write_config(&format!(
            "[favorites.home]\nstation = \"635\"\n\n[favorites.\"{hidden}\"]\nstation = \"L08\"\n"
        ));
        let names = || {
            let run = sandbox.run(&["fav", "list", "--json"]).success().stderr("");
            let json: serde_json::Value =
                serde_json::from_str(&json_line(&run.get_output().stdout)).unwrap();
            let favorites = json["favorites"].as_array().unwrap().clone();
            let names = favorites
                .iter()
                .map(|f| f["name"].as_str().unwrap().to_owned());
            names.collect::<Vec<String>>()
        };
        assert_eq!(names(), ["home", hidden]);
        sandbox
            .run(&[hidden, "--no-alerts"])
            .success()
            .stdout(contains("Bedford Av"))
            .stderr("");
        sandbox.run(&["fav", "default", hidden]).success();
        sandbox
            .run(&["--no-alerts"])
            .success()
            .stdout(contains("Bedford Av"));
        sandbox.run(&["fav", "rm", hidden]).success();
        assert_eq!(names(), ["home"]);
    }
}

/// CLI-16, CLI-17, CFG-4: whitespace around a name is dropped, before checking for a
/// reserved name too.
#[test]
fn fav_names_are_trimmed() {
    let sandbox = Sandbox::new();
    sandbox
        .run(&["fav", "add", " show ", "635"])
        .code(2)
        .stderr("show is a subway command; pick another name.\n");
    sandbox
        .run(&["fav", "add", "  Home\t", "bedford av"])
        .success()
        .stdout(predicate::str::starts_with("Saved home → Bedford Av  "));
    let config = std::fs::read_to_string(sandbox.config_path()).unwrap();
    assert!(config.contains("[favorites.\"home\"]"), "{config}");
    sandbox
        .run(&["fav", "rm", " home "])
        .success()
        .stdout("Removed home.\n");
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

/// CLI-16, CLI-17, CFG-5: `fav add` and `fav rm` rewrite the config file, keeping
/// everything in it but the favorites they change, the `[settings]` table and a table
/// `subway` doesn't know included, but not its comments.
#[test]
fn fav_changes_keep_other_tables() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "# my settings\n[settings]\nwindow = 20 # minutes\ninterval = 15\nalerts = false\n\n\
         [favorites.home]\nstation = \"L08\"\n\n[later.release]\nlist = [1, 'two']\n",
    );
    let expected = |favorites: &str| {
        format!(
            "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\n\
             [later.release]\nlist = [1, \"two\"]\n\n\
             [settings]\nalerts = false\ninterval = 15\nwindow = 20\n\n{favorites}"
        )
    };
    let config = || {
        std::fs::read_to_string(sandbox.config_path())
            .unwrap()
            .replace("\r\n", "\n")
    };
    sandbox
        .run(&["fav", "add", "work", "union sq"])
        .success()
        .stderr("");
    assert_eq!(
        config(),
        expected(
            "[favorites.\"home\"]\nstation = \"L08\"\n\n\
             [favorites.\"work\"]\nstation = \"R20\"\nname = \"14 St-Union Sq\"\n"
        )
    );
    sandbox.run(&["fav", "rm", "home"]).success().stderr("");
    assert_eq!(
        config(),
        expected("[favorites.\"work\"]\nstation = \"R20\"\nname = \"14 St-Union Sq\"\n")
    );
}

/// CLI-16, CLI-17, CFG-5: what `subway` doesn't know in `[favorites]` is kept by `fav
/// add` and `fav rm` too: a favorite's other keys, such as a `color` a later release
/// may read, an entry with several stations, as a later release may write one, an
/// entry whose station isn't a string, one whose name another has in another case,
/// and fields whose values `subway` can't use, such as a misspelled direction, in an
/// entry whose key isn't in lowercase. Removing a favorite takes the entries of its name in every case with it, so
/// none comes back in its place. A favorite's `walk`, which releases before it was
/// read kept among the keys they didn't know, is now its walking time, written with
/// its other fields, before the keys `subway` doesn't know: the same values, in
/// another order.
#[test]
fn fav_changes_keep_what_favorites_hold() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[favorites.home]\nstation = \"L08\"\ncolor = \"red\"\nwalk = 6\n\n\
         [favorites.Home]\nstation = \"A32\"\n\n\
         [[favorites.office.stations]]\nstop = \"635\"\nwalk = 3\n\n\
         [favorites.old]\nstation = 635\n\n\
         [favorites.Gym]\nstation = \"G22\"\ndirection = \"northbound\"\nlines = [\"g\", 7.5]\n",
    );
    let config = || {
        std::fs::read_to_string(sandbox.config_path())
            .unwrap()
            .replace("\r\n", "\n")
    };
    let kept = [
        "\n[favorites.\"Home\"]\nstation = \"A32\"\n\n",
        "\n[favorites.\"home\"]\nstation = \"L08\"\nwalk = 6\ncolor = \"red\"\n\n",
        "\n[favorites.\"office\"]\nstations = [{ stop = \"635\", walk = 3 }]\n\n",
        "\n[favorites.\"old\"]\nstation = 635\n",
        "\n[favorites.\"Gym\"]\nstation = \"G22\"\nlines = [\"g\", 7.5]\ndirection = \"northbound\"\n\n",
    ];
    sandbox
        .run(&["fav", "add", "work", "union sq"])
        .success()
        .stderr("");
    let added = config();
    for entry in kept {
        assert!(added.contains(entry), "{entry}: {added}");
    }
    assert!(added.contains("\n[favorites.\"work\"]\n"), "{added}");
    sandbox.run(&["fav", "rm", "work"]).success().stderr("");
    let removed = config();
    for entry in kept {
        assert!(removed.contains(entry), "{entry}: {removed}");
    }
    assert!(!removed.contains("work"), "{removed}");

    sandbox.run(&["fav", "rm", "home"]).success().stderr("");
    let removed = config();
    assert!(!removed.to_lowercase().contains("home"), "{removed}");
    for entry in &kept[2..] {
        assert!(removed.contains(entry), "{entry}: {removed}");
    }
    sandbox.run(&["fav", "rm", "GYM"]).success().stderr("");
    // What's left is skipped, for having no station, as the notes say.
    sandbox
        .run(&["fav", "list"])
        .success()
        .stdout(format!(
            "No favorites to list; see the notes below.\n{}\n",
            sandbox.config_path().display()
        ))
        .stderr(contains("Favorite \"office\" has no station"))
        .stderr(contains("Favorite \"old\" has station = 635,"));
}

/// A favorite's name and its station's `name` show as typed, zero-width joiners and
/// non-joiners included: they join an emoji such as a family and shape a Persian word,
/// so `fav list` and the board's alerts hint keep them, while the JSON escapes them
/// as it does the other invisible characters. The feeds' text has them removed; this
/// isn't the feeds' text.
#[cfg(feature = "test-hooks")]
#[test]
fn favorite_names_keep_joiners() {
    let family = "family 👨\u{200d}👩\u{200d}👧";
    let persian = "می\u{200c}خوام";
    let sandbox = Sandbox::new();
    sandbox.write_config(&format!(
        "[favorites.\"{family}\"]\nstation = \"635\"\nname = \"{persian}\"\n\n\
         [favorites.\"{persian}\"]\nstation = \"635\"\nname = \"{family}\"\n"
    ));
    let list = sandbox.run(&["fav", "list"]).success().stderr("");
    let list = text(&list.get_output().stdout);
    for (name, station) in [(family, persian), (persian, family)] {
        assert!(
            list.lines().any(|line| line.starts_with(name)
                && line[name.len()..].trim_start().starts_with(station)),
            "{list:?}"
        );
    }

    let json = sandbox.run(&["fav", "list", "--json"]).success();
    let json = text(&json.get_output().stdout);
    assert!(json.contains(r"family 👨\u200d👩\u200d👧"), "{json}");
    assert!(json.contains(r"می\u200cخوام"), "{json}");
    assert!(!json.contains(['\u{200c}', '\u{200d}']), "{json}");

    // Quoted in the hint, as neither is a plain word for the shell.
    for name in [family, persian] {
        let board = sandbox.run(&[name]).success().stderr("");
        let board = text(&board.get_output().stdout);
        assert!(
            board.contains(&format!("· subway alerts '{name}'\n")),
            "{board}"
        );
    }
}

/// A favorite's name in a command meant to be copied is quoted for the shell where it
/// isn't a plain word, so `my home` and `a;b`, which `fav add` accepts, paste as the
/// name they are, in POSIX shells and fish alike: in the board's alerts hint, the
/// notes about a favorite's station, and the errors that suggest a command. A
/// station's words are quoted each, where they need it. The prose around them names
/// the favorite as saved.
#[cfg(feature = "test-hooks")]
#[test]
fn favorite_names_are_quoted_in_suggested_commands() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[favorites.\"my home\"]\nstation = \"635\"\n\n\
         [[favorites.\"a;b\".stations]]\nstation = \"L08\"\nlines = [\"L\", \"ZZ\"]\n\n\
         [[favorites.\"a;b\".stations]]\nstation = \"635\"\nlines = [\"4\"]\n\n\
         [[favorites.\"a;b\".stations]]\nstation = \"635\"\nlines = [\"6\"]\n",
    );
    let flat = |stream: &[u8]| words(&text(stream)).join(" ");

    let board = sandbox.run(&["my home"]).success().stderr("");
    assert!(
        text(&board.get_output().stdout).contains("· subway alerts 'my home'\n"),
        "{}",
        text(&board.get_output().stdout)
    );
    // A backslash and a quote, which would end single quotes in fish, go in double
    // quotes; a station's words are quoted each, where they need it.
    let injection = "\\';echo INJECTED;#";
    let other = Sandbox::new();
    other.write_config("[favorites.\"\\\\';echo INJECTED;#\"]\nstation = \"635\"\n");
    let board = other.run(&[injection]).success().stderr("");
    assert!(
        text(&board.get_output().stdout)
            .contains("· subway alerts \"\\\\\"\"'\"';echo INJECTED;#'\n"),
        "{}",
        text(&board.get_output().stdout)
    );
    let board = other.run(&["w", "4", "st", "&", "wash", "sq"]).success();
    assert!(
        text(&board.get_output().stdout).contains("· subway alerts w 4 st '&' wash sq\n"),
        "{}",
        text(&board.get_output().stdout)
    );

    let board = sandbox.run(&["a;b", "--no-alerts"]).success();
    let stderr = flat(&board.get_output().stderr);
    assert!(
        stderr.contains(
            "At L08, favorite \"a;b\" names ZZ, which isn't a subway line; it's left \
             out. Fix the favorite in the config file (subway fav list shows where), or save \
             the station again with subway fav add 'a;b' L08 -l L --append."
        ),
        "{stderr}"
    );

    let walk = sandbox.run(&["a;b", "--walk", "3"]).code(2).stdout("");
    let stderr = flat(&walk.get_output().stderr);
    assert!(stderr.starts_with("--walk can't be used with a;b, which has 3 stations"));
    assert!(
        stderr.contains("`subway fav add 'a;b' <station> -l <lines>"),
        "{stderr}"
    );

    let rm = sandbox
        .run(&["fav", "rm", "a;b", "--station", "union", "sq"])
        .code(2)
        .stdout("");
    let stderr = flat(&rm.get_output().stderr);
    assert!(
        stderr.starts_with("a;b has 14 St-Union Sq more than once"),
        "{stderr}"
    );
    assert!(
        stderr.contains("as in `subway fav rm 'a;b' --station union sq -l 4`"),
        "{stderr}"
    );
    let only = sandbox
        .run(&["fav", "rm", "my home", "--station", "635"])
        .code(1)
        .stdout("");
    assert_eq!(
        flat(&only.get_output().stderr),
        "14 St-Union Sq is the only station of my home; remove the favorite with \
         `subway fav rm 'my home'` instead."
    );

    let bell = sandbox
        .run(&["my home", "-w", "--bell", "2"])
        .code(2)
        .stdout("");
    let stderr = text(&bell.get_output().stderr);
    assert!(
        stderr.ends_with("\n  subway fav add 'my home' R20 -d up\n"),
        "{stderr}"
    );
    let bell = sandbox
        .run(&["a;b", "-w", "--bell", "2"])
        .code(2)
        .stdout("");
    let stderr = flat(&bell.get_output().stderr);
    assert!(
        stderr.contains("save one for a station with `subway fav add 'a;b' <station> -l"),
        "{stderr}"
    );
}

/// CFG-2, CLI-12, CLI-17: a command that `subway` suggests for a favorite whose name
/// starts with `-`, as one written by hand can, has `--` before the name, with the
/// options ahead of it, so it runs as it is: under the board, in `subway follow`'s
/// errors and in `subway fav rm`'s. So has one for a station typed that way.
#[cfg(feature = "test-hooks")]
#[test]
fn suggested_commands_for_names_like_options() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[favorites.-x]\nstation = \"635\"\n\n\
         [[favorites.-y.stations]]\nstation = \"635\"\nlines = [\"4\"]\n\n\
         [[favorites.-y.stations]]\nstation = \"635\"\nlines = [\"L\"]\n",
    );
    let flat = |stream: &[u8]| words(&text(stream)).join(" ");
    // Runs the command `output` suggests, up to `end`, which must be `expected`.
    let suggested = |output: &str, end: &str, expected: &str| {
        let start = output.find(expected).unwrap_or_else(|| panic!("{output}"));
        assert!(
            output[start + expected.len()..].starts_with(end),
            "{output}"
        );
        let args: Vec<&str> = expected.split(' ').skip(1).collect();
        sandbox.run(&args).success().stderr("")
    };

    for (args, command) in [
        (&["--", "-x"][..], "subway alerts -- -x"),
        (
            &["-l", "4,6", "-d", "up", "--", "-x"],
            "subway alerts -l 4,6 -d up -- -x",
        ),
        (
            &["-l", "6", "--", "union", "-sq"],
            "subway alerts -l 6 -- union -sq",
        ),
    ] {
        let board = sandbox.run(args).success().stderr("");
        let board = text(&board.get_output().stdout);
        suggested(&board, "\n", command).stdout(contains("Alerts · 14 St-Union Sq"));
    }

    let follow = sandbox.run(&["follow", "--", "-x"]).code(2).stdout("");
    let stderr = flat(&follow.get_output().stderr);
    suggested(&stderr, "`", "subway follow -l N -d up -- -x");

    let rm = sandbox
        .run(&["fav", "rm", "--station", "635", "--", "-y"])
        .code(2)
        .stdout("");
    let stderr = flat(&rm.get_output().stderr);
    let example = "subway fav rm --station 635 -l 4 -- -y";
    assert!(stderr.contains(example), "{stderr}");
    // A station with a word like an option is named by its stop ID.
    let rm = sandbox
        .run(&["fav", "rm", "--station=union -sq", "--", "-y"])
        .code(2)
        .stdout("");
    let stderr = flat(&rm.get_output().stderr);
    suggested(&stderr, "`", "subway fav rm --station R20 -l 4 -- -y")
        .stdout("Removed 14 St-Union Sq (4) from -y, which has 1 station left.\n");
    let rm = sandbox
        .run(&["fav", "rm", "--station", "635", "--", "-y"])
        .code(1)
        .stdout("");
    let stderr = flat(&rm.get_output().stderr);
    suggested(&stderr, "`", "subway fav rm -- -y").stdout("Removed -y.\n");
}

/// CFG-2, CFG-5: favorites that list their stations are kept as they are when `fav
/// add` and `fav rm` change another one: each station's table, what's in it that
/// `subway` doesn't read, a station in the favorite's own table that the list
/// overrides, entries of the list without a station, and entries whose list has no
/// station at all. `fav list` notes what's ignored or left out of them, with the
/// path above; saving again with `fav add` would make a favorite of several stations
/// one, so for those the notes only say to fix the file.
#[test]
fn fav_changes_keep_lists_of_stations() {
    let sandbox = Sandbox::new();
    let config = "[favorites.commute]\nstation = \"635\"\n\n\
                [[favorites.commute.stations]]\nstation = \"L08\"\nwalk = 6\nplatform = \"front\"\n\n\
                [[favorites.commute.stations]]\nstop = \"x\"\n\n\
                [[favorites.commute.stations]]\nstation = \"G28\"\nlines = [\"G\"]\n\n\
                [favorites.empty]\nstations = []\n";
    sandbox.write_config(config);
    let values = || {
        std::fs::read_to_string(sandbox.config_path())
            .unwrap()
            .parse::<toml::Table>()
            .unwrap()
    };
    let before = values();
    sandbox
        .run(&["fav", "add", "work", "union sq"])
        .success()
        .stderr("");
    let written = std::fs::read_to_string(sandbox.config_path())
        .unwrap()
        .replace("\r\n", "\n");
    assert!(
        written.contains(
            "\n[favorites.\"commute\"]\nstation = \"635\"\n\n\
             [[favorites.\"commute\".stations]]\nstation = \"L08\"\nwalk = 6\nplatform = \"front\"\n\n\
             [[favorites.\"commute\".stations]]\nstop = \"x\"\n\n\
             [[favorites.\"commute\".stations]]\nstation = \"G28\"\nlines = [\"G\"]\n\n"
        ),
        "{written}"
    );
    sandbox.run(&["fav", "rm", "work"]).success().stderr("");
    assert_eq!(values(), before);

    let fix = " Fix the favorite in the config file above, or save it again with subway fav \
               add.";
    let run = sandbox.run(&["fav", "list"]).success().get_output().clone();
    assert_eq!(
        text(&run.stderr).replace('\n', " "),
        format!(
            "Note: Favorite \"commute\" lists its stations, so station in its own table is \
             ignored. Fix the favorite in the config file above. \
             Note: Favorite \"commute\" has an entry in stations without a station; it's left \
             out. Fix the favorite in the config file above. \
             Note: Favorite \"empty\" has no station in stations, so it's skipped.{fix} "
        )
    );
}

/// CFG-5, OUT-5: a config file that `fav add` couldn't write back so it reads the
/// same, here because its tables are nested so deeply that written back, they'd be
/// too deep to read, is left as it was, and `fav add` says so, exiting 1.
#[test]
fn fav_add_leaves_what_it_cant_write_back() {
    let sandbox = Sandbox::new();
    let text = (1..=41)
        .map(|level| format!("[[{}]]", vec!["k"; level].join(".")))
        .collect::<Vec<_>>()
        .join("\n");
    sandbox.write_config(&text);
    sandbox
        .run(&["fav", "add", "home", "bedford av"])
        .code(1)
        .stdout("")
        .stderr(format!(
            "Couldn't save home: {} wouldn't read the same written back, since its tables are \
             nested too deeply, so the file is left as it was. Add [favorites.home] to it by \
             hand instead.\n",
            sandbox.config_path().display()
        ));
    assert_eq!(
        std::fs::read_to_string(sandbox.config_path()).unwrap(),
        text
    );
}

/// CFG-5, OUT-5: `fav rm` too leaves a config file it couldn't write back so it reads
/// the same as it was, and says so, naming the favorite as the file spells it, and
/// exiting 1.
#[test]
fn fav_rm_leaves_what_it_cant_write_back() {
    let sandbox = Sandbox::new();
    let nested = (1..=41)
        .map(|level| format!("[[{}]]", vec!["k"; level].join(".")))
        .collect::<Vec<_>>()
        .join("\n");
    let text = format!("[favorites.Home]\nstation = \"L08\"\n\n{nested}");
    sandbox.write_config(&text);
    sandbox
        .run(&["fav", "rm", "home"])
        .code(1)
        .stdout("")
        .stderr(format!(
            "Couldn't remove Home: {} wouldn't read the same written back, since its tables \
             are nested too deeply, so the file is left as it was. Remove [favorites.Home] \
             from it by hand instead.\n",
            sandbox.config_path().display()
        ));
    assert_eq!(
        std::fs::read_to_string(sandbox.config_path()).unwrap(),
        text
    );
}

/// CLI-16, CFG-5: `fav add` over a favorite replaces its whole entry, whatever case
/// either name is in: the new favorite's fields under the name in lowercase, and
/// nothing of the old entry, neither the fields kept as written, nor its walking time,
/// nor its other keys; the other favorites stay as they were.
#[test]
fn fav_add_replaces_the_whole_entry() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[favorites.Home]\nstation = \"L08\"\ndirection = \"northbound\"\nlines = [\"l\"]\n\
         name = 42\nwalk = 6\n\n[favorites.Home.extra]\ndeep = true\n\n\
         [favorites.work]\nstation = \"635\"\nwalk = 3\n",
    );
    sandbox
        .run(&["fav", "add", "HOME", "union sq", "-l", "N", "-d", "down"])
        .success()
        .stderr("");
    assert_eq!(
        std::fs::read_to_string(sandbox.config_path())
            .unwrap()
            .replace("\r\n", "\n"),
        "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\n\
         [favorites.\"home\"]\nstation = \"R20\"\nname = \"14 St-Union Sq\"\nlines = [\"N\"]\n\
         direction = \"S\"\n\n\
         [favorites.\"work\"]\nstation = \"635\"\nwalk = 3\n"
    );
}

/// CFG-5, OUT-5: where `favorites` isn't a table of favorites, `fav add` leaves the
/// file as it was, and says so, exiting 1; `fav rm` finds no favorite to remove,
/// after the note that the favorites can't be read.
#[test]
fn fav_add_where_favorites_isnt_a_table() {
    let sandbox = Sandbox::new();
    let text = "[[favorites]]\nname = \"home\"\nstation = \"L08\"\n";
    sandbox.write_config(text);
    sandbox
        .run(&["fav", "add", "home", "bedford av"])
        .code(1)
        .stdout("")
        .stderr(format!(
            "Couldn't save home: favorites in {} isn't a table of favorites, so the file is \
             left as it was. Make favorites a table, with [favorites.home] in it, by hand \
             instead.\n",
            sandbox.config_path().display()
        ));
    sandbox.run(&["fav", "rm", "home"]).code(1).stderr(format!(
        "Note: {}\nNo favorite named home.\n",
        favorites_not_a_table_note(&sandbox)
    ));
    assert_eq!(
        std::fs::read_to_string(sandbox.config_path()).unwrap(),
        text
    );
}

/// Ways to write `favorites` that aren't a table, so none of the favorites can be
/// read: a number, an array, and an array of tables, an easy slip beside
/// `[[favorites.<name>.stations]]`. Each comes first in a file, so `[settings]` can
/// follow it.
const FAVORITES_NOT_A_TABLE: [&str; 3] = [
    "favorites = 3\n",
    "favorites = [\"home\"]\n",
    "[[favorites]]\nname = \"home\"\nstation = \"L08\"\n",
];

/// Config files with no favorites yet, that get no note about them: no file, an empty
/// one, an empty `[favorites]`, and settings alone. `None` for no file.
const NO_FAVORITES_YET: [Option<&str>; 4] = [
    None,
    Some(""),
    Some("[favorites]\n"),
    Some("[settings]\nalerts = false\n"),
];

/// The note that the favorites in `sandbox`'s config file can't be read, since
/// `favorites` isn't a table, without its "Note:".
fn favorites_not_a_table_note(sandbox: &Sandbox) -> String {
    format!(
        "the favorites in {} can't be read, since favorites isn't a table; each favorite \
         should be a table of its own, named in its header, such as [favorites.home].",
        sandbox.config_path().display()
    )
}

/// CFG-2, CLI-9, OUT-5: where `favorites` isn't a table, a favorite's name gets a
/// note on stderr, on one line, so the path can be copied whole, saying the favorites
/// can't be read and how one should look; then the error that no station matches,
/// pointing back to the note, exiting 1, for its board and its alerts, with `--json`
/// too. A station's board and alerts get the note too, in the JSON's notes as well,
/// and `[settings]` still applies (here `alerts = false`). `fav add` still refuses,
/// leaving the file as it was. A config file with no favorites yet gets no note.
#[cfg(feature = "test-hooks")]
#[test]
fn favorites_not_a_table() {
    let clean = Sandbox::new()
        .run(&["bedford av", "--no-alerts"])
        .success()
        .get_output()
        .stdout
        .clone();
    for favorites in FAVORITES_NOT_A_TABLE {
        let sandbox = Sandbox::new();
        let text = format!("{favorites}\n[settings]\nalerts = false\n");
        sandbox.write_config(&text);
        let note = favorites_not_a_table_note(&sandbox);
        let stderr = format!("Note: {note}\n");
        for args in [
            &["home"][..],
            &["home", "--json"],
            &["alerts", "home"],
            &["alerts", "home", "--json"],
        ] {
            sandbox.run(args).code(1).stdout("").stderr(format!(
                "{stderr}No station matches home. If it's a favorite, see the note \
                     above; otherwise try a\nstop ID, or `subway search <words>`.\n"
            ));
        }
        sandbox
            .run(&["bedford av"])
            .success()
            .stdout(clean.clone())
            .stderr(stderr.clone());
        let run = sandbox
            .run(&["bedford av", "--json"])
            .success()
            .stderr(stderr.clone())
            .get_output()
            .clone();
        assert_eq!(json_notes(&run), serde_json::json!([note]), "{favorites}");
        let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
        assert_eq!(json["alerts"], serde_json::Value::Null, "{favorites}");
        sandbox
            .run(&["alerts", "bedford av"])
            .success()
            .stderr(stderr.clone());
        let run = sandbox
            .run(&["alerts", "bedford av", "--json"])
            .success()
            .stderr(stderr.clone())
            .get_output()
            .clone();
        assert_eq!(json_notes(&run), serde_json::json!([note]), "{favorites}");

        sandbox
            .run(&["fav", "add", "home", "bedford av"])
            .code(1)
            .stderr(contains(
                "isn't a table of favorites, so the file is left as it was",
            ));
        assert_eq!(
            std::fs::read_to_string(sandbox.config_path()).unwrap(),
            text
        );
    }

    for text in NO_FAVORITES_YET {
        let sandbox = Sandbox::new();
        if let Some(text) = text {
            sandbox.write_config(text);
        }
        sandbox
            .run(&["bedford av", "--no-alerts"])
            .success()
            .stderr("");
        sandbox.run(&["alerts", "bedford av"]).success().stderr("");
        for args in [&["home"][..], &["alerts", "home"]] {
            sandbox
                .run(args)
                .code(1)
                .stderr("No station matches home. Try a stop ID, or `subway search <words>`.\n");
        }
    }
}

/// CLI-3, CFG-2, OUT-5: where `favorites` isn't a table, the default favorite can't
/// be shown: `subway` alone gives the note that the favorites can't be read, then says
/// the default can't be shown and points back to the note, exiting 1, with `--json`
/// too, rather than say there are no favorites and to save one, which `fav add`
/// can't.
#[test]
fn default_favorite_where_favorites_isnt_a_table() {
    for favorites in FAVORITES_NOT_A_TABLE {
        let sandbox = Sandbox::new();
        sandbox.write_config(&format!("{favorites}\n[settings]\ndefault = \"home\"\n"));
        let expected = format!(
            "Note: {}\nThe default favorite \"home\" can't be shown, since the favorites in \
             the config\nfile can't be read (see the note above). Name a station, as in \
             `subway union sq\n-w`, or fix the file.\n",
            favorites_not_a_table_note(&sandbox)
        );
        for args in [&[][..], &["-w"], &["--json"]] {
            sandbox
                .run(args)
                .code(1)
                .stdout("")
                .stderr(expected.clone());
        }
    }
}

/// CLI-17, CFG-2, OUT-5: where `favorites` isn't a table, `fav rm`, with `--station`
/// too, and `fav default` find no favorite of the name, exiting 1, as before, but
/// first give the note that the favorites can't be read, and how one should look,
/// since the file may well hold the favorite. The file is left as it was. A config
/// file with no favorites yet gets no note.
#[test]
fn fav_rm_and_default_where_favorites_isnt_a_table() {
    let commands: [&[&str]; 3] = [
        &["fav", "rm", "home"],
        &["fav", "rm", "home", "--station", "L08"],
        &["fav", "default", "home"],
    ];
    for favorites in FAVORITES_NOT_A_TABLE {
        let sandbox = Sandbox::new();
        let text = format!("{favorites}\n[settings]\nwindow = 20\n");
        sandbox.write_config(&text);
        let expected = format!(
            "Note: {}\nNo favorite named home.\n",
            favorites_not_a_table_note(&sandbox)
        );
        for args in commands {
            sandbox
                .run(args)
                .code(1)
                .stdout("")
                .stderr(expected.clone());
        }
        assert_eq!(
            std::fs::read_to_string(sandbox.config_path()).unwrap(),
            text
        );
    }
    for text in NO_FAVORITES_YET {
        let sandbox = Sandbox::new();
        if let Some(text) = text {
            sandbox.write_config(text);
        }
        for args in commands {
            sandbox
                .run(args)
                .code(1)
                .stdout("")
                .stderr("No favorite named home.\n");
        }
    }
}

/// CLI-18, CFG-2: where `favorites` isn't a table, `fav list` gives the note that the
/// favorites can't be read, and how one should look, first, then says there are none
/// to list, rather than none yet, since there may well be some and `fav add` can't
/// save one there. It says nothing about a default that names none of them, which
/// may well be among them. With `--json`, the note is in the JSON's notes, and there
/// are no favorites. A config file with no favorites yet gets no note.
#[test]
fn fav_list_where_favorites_isnt_a_table() {
    for favorites in FAVORITES_NOT_A_TABLE {
        let sandbox = Sandbox::new();
        sandbox.write_config(&format!("{favorites}\n[settings]\ndefault = \"home\"\n"));
        let note = favorites_not_a_table_note(&sandbox);
        sandbox
            .run(&["fav", "list"])
            .success()
            .stdout("No favorites to list; see the note above.\n")
            .stderr(format!("Note: {note}\n"));
        let run = sandbox
            .run(&["fav", "list", "--json"])
            .success()
            .stderr(format!("Note: {note}\n"))
            .get_output()
            .clone();
        let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
        assert_eq!(json["warnings"]["notes"], serde_json::json!([note]));
        assert_eq!(json["favorites"], serde_json::json!([]));
    }
    for text in NO_FAVORITES_YET {
        let sandbox = Sandbox::new();
        if let Some(text) = text {
            sandbox.write_config(text);
        }
        sandbox
            .run(&["fav", "list"])
            .success()
            .stdout("No favorites yet. Add one with subway fav add home bedford av.\n")
            .stderr("");
        let run = sandbox
            .run(&["fav", "list", "--json"])
            .success()
            .stderr("")
            .get_output()
            .clone();
        let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
        assert_eq!(json["warnings"]["notes"], serde_json::json!([]));
    }
}

/// CLI-16, CLI-17, CFG-5: `fav add` and `fav rm` run at the same time don't lose
/// each other's changes.
#[test]
fn concurrent_fav_changes() {
    let sandbox = Sandbox::new();
    sandbox.run(&["fav", "add", "gone", "union sq"]).success();
    let start = |args: &[&str]| {
        sandbox
            .command(args)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap()
    };
    let names: Vec<String> = (0..8).map(|i| format!("fav{i}")).collect();
    let mut children: Vec<std::process::Child> = names
        .iter()
        .map(|name| start(&["fav", "add", name, "bedford av"]))
        .collect();
    children.push(start(&["fav", "rm", "gone"]));
    for mut child in children {
        assert!(child.wait().unwrap().success());
    }
    let config = std::fs::read_to_string(sandbox.config_path()).unwrap();
    for name in &names {
        assert!(
            config.contains(&format!("[favorites.\"{name}\"]")),
            "{config}"
        );
    }
    assert!(!config.contains("gone"), "{config}");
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

/// CLI-18: a favorite's walking time is shown with its station, which it belongs to.
#[test]
fn fav_list_with_walk() {
    let sandbox = Sandbox::new();
    for args in [
        &["fav", "add", "work", "union", "sq", "-l", "4,5,6"][..],
        &[
            "fav", "add", "home", "bedford", "av", "-d", "up", "--walk", "6",
        ],
    ] {
        sandbox.run(args).success();
    }
    let expected = format!(
        "\
Name  Station                  Lines        Direction
home  Bedford Av (6 min walk)  all          ↑ Manhattan
work  14 St-Union Sq            4   5   6   both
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

/// Favorites with long names, stations with many lines and long names, a direction
/// with several labels, and a walking time, for `fav list` at narrow widths.
const LONG_FAVORITES: &str = r#"
[favorites."times square everything"]
station = "R16"
name = "Times Sq-42 St"
lines = ["N", "Q", "R", "W", "A", "C", "E", "1", "2", "3", "7", "S"]
direction = "N"

[favorites."grandmas place in the bronx"]
station = "214"
name = "West Farms Sq-E Tremont Av"
lines = ["2", "5"]
direction = "S"

[favorites.work]
station = "M22"
name = "Fulton St"
lines = ["J", "Z", "A", "C", "2", "3", "4", "5"]

[favorites.home]
station = "L08"
name = "Bedford Av"
direction = "N"
walk = 12
"#;

/// `fav list`'s output with the config file's path, its last line, replaced by
/// `<config path>`: the path is in a temporary directory, so it changes from run to
/// run. Checks that the path is on that one line, whatever the width, so it can be
/// copied whole.
fn without_path(stdout: &str, path: &Path) -> String {
    let table = stdout
        .strip_suffix(&format!("{}\n", path.display()))
        .unwrap_or_else(|| panic!("no {} on its own at the end of {stdout}", path.display()));
    assert!(table.is_empty() || table.ends_with('\n'), "{stdout}");
    format!("{table}<config path>\n")
}

/// CLI-18, OUT-3: a favorites table too wide for the terminal wraps its cells within
/// their columns: the names, stations and lines first, and the direction too when
/// it's wider than all of them. The config file's path after it isn't wrapped.
#[test]
fn fav_list_fits_the_width() {
    let sandbox = Sandbox::new();
    sandbox.write_config(LONG_FAVORITES);
    for width in TABLE_WIDTHS {
        let stdout = run_at(&sandbox, &["fav", "list"], width, "");
        let table = without_path(&stdout, &sandbox.config_path());
        assert_fits(&table, width);
        insta::with_settings!({
            description => format!("subway fav list at {width} columns"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("fav_list_{width}"), table);
        });
    }
}

/// Favorites for `fav list --json`: saved by `subway`, with a name, lines (the F
/// express among them), a direction and a walking time, and written by hand, with a
/// station given by name, a stop ID in lowercase without a name, lines that don't
/// exist and a walking time out of range; `home` is the default.
const LISTED_FAVORITES: &str = r#"
[settings]
default = "home"

[favorites.home]
station = "L08"
name = "Bedford Av"
direction = "N"
walk = 6

[favorites.work]
station = "R20"
name = "14 St-Union Sq"
lines = ["4", "5", "6"]

[favorites.jay]
station = "R29"
name = "Jay St-MetroTech"
lines = ["FX"]
direction = "S"

[favorites.Gym]
station = "bedford av"
lines = ["L", "ZZ"]
direction = "uptown"

[favorites.odd]
station = "l03"
lines = ["QQ"]
walk = 90
"#;

/// CLI-18, CFG-2: `fav list --json` prints the favorites as one JSON object, sorted by
/// name, with each one's station, lines and direction, whether it's the default, and
/// the config file's path, with or without favorites. A station given by name has no
/// stop ID, and one without a valid walking time has `null`. A favorite's lines that
/// don't exist are listed apart from those it shows, and the notes about them and
/// about a walking time out of range are in the JSON as well as on stderr.
#[test]
fn fav_list_json_snapshots() {
    let sandbox = Sandbox::new();
    assert_json_snapshot(&sandbox, "fav_list_empty_json", "fav list --json");
    sandbox.write_config(LISTED_FAVORITES);
    assert_json_snapshot(&sandbox, "fav_list_json", "fav list --json");
}

/// CLI-18: `fav list` lists each station of a favorite on a row of its own, in
/// order, with its own walking time, lines and direction, and the favorite's name on
/// the first; `fav list --json` has them in each favorite's `stations`, its own
/// fields being its first station's.
#[test]
fn fav_list_with_several_stations() {
    let sandbox = Sandbox::new();
    sandbox.write_config(&format!(
        "[settings]\ndefault = \"commute\"\n\n{COMMUTE}\n[favorites.home]\nstation = \"L08\"\n"
    ));
    assert_run_snapshot(&sandbox, "fav_list_commute", "fav list", 80);
    assert_json_snapshot(&sandbox, "fav_list_commute_json", "fav list --json");
}

/// CFG-3, OUT-5: with `--json`, `fav list`'s errors are what they are without it: a
/// config file that isn't TOML, or that can't be read, here because it's a directory,
/// is the same message on stderr and exit code, and nothing on stdout.
#[test]
fn fav_list_json_errors() {
    let malformed = Sandbox::new();
    malformed.write_config(MALFORMED);
    let unreadable = Sandbox::new();
    std::fs::create_dir_all(unreadable.config_path()).unwrap();
    for sandbox in [malformed, unreadable] {
        let text = sandbox
            .run(&["fav", "list"])
            .code(1)
            .stderr(predicate::str::is_empty().not())
            .get_output()
            .clone();
        sandbox
            .run(&["fav", "list", "--json"])
            .code(1)
            .stdout("")
            .stderr(String::from_utf8(text.stderr).unwrap());
    }
}

/// CFG-4: a favorite named after a command, as one written by hand can be, is hidden
/// by it, so whenever favorites are read, a note names it, the command and where to
/// rename it, on stderr and in the JSON's notes: for a board, a station's alerts and
/// the list of favorites, which still lists it. The command still runs.
#[cfg(feature = "test-hooks")]
#[test]
fn favorite_hidden_by_a_command() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[favorites.search]\nstation = \"L08\"\n\n[favorites.home]\nstation = \"635\"\n",
    );
    let note = format!(
        "the favorite \"search\" is hidden by the command \"subway search\"; rename it in {}.",
        sandbox.config_path().display()
    );
    let stderr = format!("Note: {note}\n");
    for args in [&["home"][..], &["alerts", "home"], &["fav", "list"]] {
        sandbox.run(args).success().stderr(stderr.clone());
        let json_args = [args, &["--json"]].concat();
        let run = sandbox
            .run(&json_args)
            .success()
            .stderr(stderr.clone())
            .get_output()
            .clone();
        let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
        assert_eq!(
            json["warnings"]["notes"],
            serde_json::json!([note]),
            "{args:?}"
        );
    }
    sandbox.run(&["fav", "list"]).stdout(contains("\nsearch  "));
    sandbox
        .run(&["search", "bedford"])
        .success()
        .stdout(contains("Bedford Av"))
        .stderr(ACCESSIBILITY_NOTE);
}

/// CFG-4: `subway follow` hides a favorite called `follow`, written by hand or saved
/// before the command was added: reading favorites notes it as for any command,
/// `subway follow` included, which runs the command.
#[cfg(feature = "test-hooks")]
#[test]
fn favorite_hidden_by_follow() {
    let sandbox = Sandbox::new();
    sandbox.write_config("[favorites.Follow]\nstation = \"L08\"\n");
    let note = format!(
        "Note: the favorite \"Follow\" is hidden by the command \"subway follow\"; rename it \
         in {}.\n",
        sandbox.config_path().display()
    );
    for args in [
        &["union sq"][..],
        &["alerts", "union", "sq"],
        &["fav", "list"],
        &["follow", "bedford av", "-d", "down"],
    ] {
        sandbox.run(args).success().stderr(note.clone());
    }
    sandbox
        .run(&["follow"])
        .code(2)
        .stdout(contains("Usage: subway follow"));
    sandbox
        .run(&["follow", "bedford av", "-d", "down"])
        .success()
        .stdout(contains("\n1 min to Bedford Av · left 1 Av\n"));
    sandbox
        .run(&["fav", "default", "follow"])
        .code(1)
        .stderr(contains("is hidden by the command `subway follow`"));
}

/// CLI-8, CFG-4: a typed stop ID always means its station, before favorites, on the
/// board, in `subway alerts` and in `subway follow`, with JSON too: each shows what it
/// shows without a favorite of that name, in any case. A favorite named `L08`, written
/// by hand, is hidden by it: wherever favorites are read, a note names it, the stop ID
/// and its station, and says to rename it, on stderr and in the JSON's notes; `subway
/// fav list` still lists it.
#[cfg(feature = "test-hooks")]
#[test]
fn stop_ids_before_favorites() {
    let plain = Sandbox::new();
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[favorites.L08]\nstation = \"635\"\nlines = [\"6\"]\n\n[favorites.home]\nstation = \"635\"\n",
    );
    let note = format!(
        "the favorite \"L08\" is hidden by the stop ID L08, which always means its station, \
         Bedford Av, so the favorite can't be shown by that name; rename it in {}.",
        sandbox.config_path().display()
    );
    let stderr = format!("Note: {note}\n");
    for args in [
        &["L08"][..],
        &["l08", "-d", "up"],
        &["alerts", "L08"],
        &["alerts", "l08", "--upcoming"],
        &["follow", "L08", "-d", "up"],
        &["follow", "l08", "-d", "down", "--next", "2"],
    ] {
        let without = plain.run(args).success().stderr("").get_output().clone();
        let with = sandbox
            .run(args)
            .success()
            .stderr(stderr.clone())
            .get_output()
            .clone();
        assert_eq!(text(&with.stdout), text(&without.stdout), "{args:?}");
        assert!(
            text(&with.stdout).contains("Bedford Av"),
            "{args:?}: {}",
            text(&with.stdout)
        );

        let json_args = [args, &["--json"]].concat();
        let run = sandbox
            .run(&json_args)
            .success()
            .stderr(stderr.clone())
            .get_output()
            .clone();
        let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
        assert_eq!(json["station"]["name"], "Bedford Av", "{args:?}");
        assert_eq!(
            json["warnings"]["notes"],
            serde_json::json!([note]),
            "{args:?}"
        );
    }
    // Other favorites and stations aren't affected, and the list still has it.
    sandbox
        .run(&["home", "--no-alerts"])
        .success()
        .stderr(stderr.clone())
        .stdout(predicate::str::starts_with("14 St-Union Sq"));
    sandbox
        .run(&["fav", "list"])
        .success()
        .stderr(stderr.clone())
        .stdout(contains("\nl08  "));
    let list = sandbox
        .run(&["fav", "list", "--json"])
        .success()
        .get_output()
        .clone();
    let json: serde_json::Value = serde_json::from_str(&json_line(&list.stdout)).unwrap();
    assert!(
        json["warnings"]["notes"][0]
            .as_str()
            .unwrap()
            .starts_with("the favorite \"L08\" is hidden by the stop ID L08"),
        "{json}"
    );
}

/// CLI-8: `subway follow`'s suggested command names the station by its stop ID, and
/// still picks a train there with a favorite named like that stop ID: here, `commute`
/// starts at Bedford Av, and `l08` saves Union Sq's 6.
#[cfg(feature = "test-hooks")]
#[test]
fn follow_suggestions_with_a_stop_id_favorite() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[favorites.l08]\nstation = \"635\"\nlines = [\"6\"]\ndirection = \"S\"\n\n\
         [[favorites.commute.stations]]\nstation = \"L08\"\nlines = [\"L\"]\n\n\
         [[favorites.commute.stations]]\nstation = \"G33\"\n",
    );
    let error = sandbox
        .run(&["follow", "commute"])
        .code(2)
        .stdout("")
        .get_output()
        .clone();
    let stderr = words(&text(&error.stderr)).join(" ");
    assert!(
        stderr.contains("commute has 2 stations; follow a train at one of them, as in `subway follow L08 -d up`."),
        "{stderr}"
    );
    let at_bedford = sandbox
        .run(&["follow", "L08", "-d", "up"])
        .success()
        .get_output()
        .clone();
    let view = text(&at_bedford.stdout);
    assert!(view.starts_with(" L "), "{view}");
    assert!(
        view.contains("\n  ◉   Bedford Av       <1 min   your stop\n"),
        "{view}"
    );

    // Without -d, the station is named as typed, and the suggestion picks a train
    // there too, not at the favorite's station.
    let error = sandbox.run(&["follow", "l08"]).code(2).get_output().clone();
    let stderr = words(&text(&error.stderr)).join(" ");
    assert!(
        stderr.contains("Bedford Av has trains both ways; pick the train to follow with -d, as in `subway follow l08 -d up`."),
        "{stderr}"
    );
    let suggested = sandbox
        .run(&["follow", "l08", "-d", "up"])
        .success()
        .get_output()
        .clone();
    assert_eq!(text(&suggested.stdout), view);
}

/// CLI-8, CLI-16 to CLI-18: saving, using, listing and removing a favorite; its
/// lines apply unless `-l` gives others.
#[cfg(feature = "test-hooks")]
#[test]
fn favorites_flow() {
    let sandbox = Sandbox::new();
    sandbox.run(&["fav", "list"]).success();
    sandbox
        .run(&["fav", "add", "home", "union", "sq", "-l", "L"])
        .success();
    // The 4 goes to Woodlawn: not one of the favorite's lines.
    sandbox.run(&["home"]).success().stdout(
        predicate::str::starts_with("14 St-Union Sq")
            .and(contains("Canarsie-Rockaway Pkwy"))
            .and(contains("Woodlawn").not()),
    );
    sandbox
        .run(&["home", "-l", "4"])
        .success()
        .stdout(contains("Woodlawn").and(contains("Canarsie").not()));
    sandbox
        .run(&["fav", "list"])
        .success()
        .stdout(contains("home"));
    sandbox.run(&["fav", "rm", "home"]).success();
    sandbox.run(&["fav", "rm", "home"]).code(1);
}

/// CLI-8, CLI-16, CLI-18, BRD-3: a favorite's direction is saved, labeled, used and
/// listed, and `-d` overrides it, `-d both` included.
#[cfg(feature = "test-hooks")]
#[test]
fn favorite_with_direction() {
    let sandbox = Sandbox::new();
    sandbox
        .run(&["fav", "add", "work", "union", "sq", "-l", "L", "-d", "down"])
        .success()
        .stdout(contains("↓ Brooklyn"));
    sandbox
        .run(&["work"])
        .success()
        .stdout(contains("↓ Brooklyn").and(contains("↑").not()));
    sandbox
        .run(&["work", "-d", "up"])
        .success()
        .stdout(contains("↑ 8 Av").and(contains("↓").not()));
    sandbox
        .run(&["work", "-d", "both"])
        .success()
        .stdout(contains("↑ 8 Av").and(contains("↓ Brooklyn")));
    sandbox
        .run(&["fav", "list"])
        .success()
        .stdout(contains("↓ Brooklyn"));
}

/// CLI-8, CLI-11, CLI-16: a favorite's walking time is saved with `--walk`, and used
/// as `--walk` would be, which overrides it: `--walk 0` turns it off for one run. The
/// boards' JSON is the same as for the station with that `--walk`.
#[cfg(feature = "test-hooks")]
#[test]
fn favorite_with_walk() {
    let sandbox = Sandbox::new();
    sandbox
        .run(&["fav", "add", "home", "bedford av", "--walk", "4"])
        .success()
        .stdout(contains("Saved home → Bedford Av, 4 min walk  "))
        .stderr("");
    let json = |args: &[&str]| {
        let args = [args, &["--window", "10", "--no-alerts", "--json"]].concat();
        let run = sandbox.run(&args).success().stderr("");
        json_line(&run.get_output().stdout)
    };
    let with_walk = |walk: &str| json(&["bedford av", "--walk", walk]);
    assert_eq!(json(&["home"]), with_walk("4"));
    assert!(json(&["home"]).contains(r#""catchable":false"#));
    assert_eq!(json(&["home", "--walk", "2"]), with_walk("2"));
    assert_eq!(json(&["home", "--walk", "10"]), with_walk("10"));
    assert_eq!(json(&["home", "--walk", "0"]), json(&["bedford av"]));
    assert!(!json(&["home", "--walk", "0"]).contains(r#""catchable":false"#));
    // Its alerts don't depend on it.
    sandbox.run(&["alerts", "home"]).success().stderr("");
}

/// BRD-1, BRD-4, CLI-11: a walking time says so in the board's header, `6 min walk`
/// before the time, without colors too, as here, where the times it dims look like
/// the others: from `--walk`, a favorite's saved `walk`, and the default favorite's,
/// at 40, 80 and 120 columns, the same board each way. Its JSON's `walk`, and its
/// board's in `boards`, is the walking time. Without one, with `--walk 0`, or with a
/// favorite's saved `walk = 0`, the header says nothing and `walk` is `null`.
#[cfg(feature = "test-hooks")]
#[test]
fn walking_time_in_the_header() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[settings]\ndefault = \"home\"\n\n[favorites.home]\nstation = \"L08\"\nwalk = 6\n\n\
         [favorites.zero]\nstation = \"L08\"\nwalk = 0\n",
    );
    for columns in [40, 80, 120] {
        let mut boards = Vec::new();
        for (name, command) in [
            ("show_bedford_av_walk_6", "bedford av --walk 6"),
            ("show_home_walk_6", "home"),
            ("show_default_walk_6", ""),
        ] {
            assert_run_snapshot(&sandbox, &format!("{name}_{columns}"), command, columns);
            let args: Vec<&str> = command.split_whitespace().collect();
            let run = sandbox
                .command(&args)
                .env("COLUMNS", columns.to_string())
                .output()
                .unwrap();
            boards.push(text(&run.stdout));
        }
        assert!(
            boards[0].lines().next().unwrap().contains("6 min walk"),
            "{}",
            boards[0]
        );
        assert_eq!(boards[1], boards[0], "{columns}");
        assert_eq!(boards[2], boards[0], "{columns}");
    }
    let json = |args: &[&str]| -> serde_json::Value {
        let args = [args, &["--json"]].concat();
        let run = sandbox.run(&args).success().stderr("");
        serde_json::from_str(&json_line(&run.get_output().stdout)).unwrap()
    };
    for (args, walk) in [
        (&["bedford av", "--walk", "6"][..], serde_json::json!(6)),
        (&["home"], serde_json::json!(6)),
        (&[], serde_json::json!(6)),
        (&["home", "--walk", "3"], serde_json::json!(3)),
        (&["home", "--walk", "0"], serde_json::Value::Null),
        (&["zero"], serde_json::Value::Null),
        (&["bedford av", "--walk", "0"], serde_json::Value::Null),
        (&["bedford av"], serde_json::Value::Null),
    ] {
        let value = json(args);
        assert_eq!(value["walk"], walk, "{args:?}");
        assert_eq!(value["boards"][0]["walk"], walk, "{args:?}");
    }
    for args in [&["bedford av"][..], &["home", "--walk", "0"]] {
        let run = sandbox.run(args).success().stderr("");
        let board = text(&run.get_output().stdout);
        assert!(!board.contains("min walk"), "{args:?}: {board}");
    }
    // A favorite that saves `walk = 0` has no walking time either: its board is the
    // station's.
    let zero = sandbox.run(&["zero"]).success().stderr("");
    let station = sandbox.run(&["bedford av"]).success().stderr("");
    assert_eq!(
        text(&zero.get_output().stdout),
        text(&station.get_output().stdout)
    );
}

/// A favorite `walks` of the same two stations as [`COMMUTE`], each with its own
/// walking time: 4 minutes to 86 St, 9 to 14 St-Union Sq.
#[cfg(feature = "test-hooks")]
const WALKS: &str = "[[favorites.walks.stations]]\nstation = \"626\"\nname = \"86 St\"\n\
                     direction = \"S\"\nwalk = 4\n\n\
                     [[favorites.walks.stations]]\nstation = \"635\"\n\
                     name = \"14 St-Union Sq\"\nlines = [\"4\", \"5\", \"6\"]\nwalk = 9\n";

/// BRD-1, BRD-4, CLI-11: with a favorite of several stations, each board's header
/// says its own walking time, and a station without one says nothing; in the JSON,
/// each board in `boards` has its own `walk`, `null` without one, and the board's
/// own `walk` is the first station's.
#[cfg(feature = "test-hooks")]
#[test]
fn walking_times_of_several_stations() {
    let sandbox = Sandbox::new();
    sandbox.write_config(&format!("{WALKS}\n{COMMUTE}"));
    assert_run_snapshot(&sandbox, "show_walks_80", "walks", 80);
    let headers = |name: &str| -> Vec<String> {
        let run = sandbox.run(&[name]).success().stderr("");
        text(&run.get_output().stdout)
            .lines()
            .filter(|line| line.contains("updated"))
            .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect()
    };
    assert_eq!(
        headers("walks"),
        [
            "86 St 4 min walk · updated 11:23:55",
            "14 St-Union Sq 4 5 6 9 min walk · updated 11:23:55",
        ]
    );
    assert_eq!(
        headers("commute"),
        [
            "86 St 4 min walk · updated 11:23:55",
            "14 St-Union Sq 4 5 6 updated 11:23:55",
        ]
    );
    for (name, walks) in [("walks", [Some(4), Some(9)]), ("commute", [Some(4), None])] {
        let run = sandbox.run(&[name, "--json"]).success().stderr("");
        let value: serde_json::Value =
            serde_json::from_str(&json_line(&run.get_output().stdout)).unwrap();
        let listed: Vec<Option<u64>> = value["boards"]
            .as_array()
            .unwrap()
            .iter()
            .map(|board| board["walk"].as_u64())
            .collect();
        assert_eq!(listed, walks, "{name}");
        assert_eq!(value["walk"], value["boards"][0]["walk"], "{name}");
    }
}

/// CLI-16, CFG-5: `fav add --walk` writes `walk` after the favorite's other fields,
/// and only when it's set: saving the favorite again without `--walk`, or with
/// `--walk 0`, drops it, as the whole entry is replaced. A walking time out of range
/// is a usage error, exit 2, and nothing is saved.
#[test]
fn fav_add_with_walk() {
    let sandbox = Sandbox::new();
    let config = || {
        std::fs::read_to_string(sandbox.config_path())
            .unwrap()
            .replace("\r\n", "\n")
    };
    let saved = "\n[favorites.\"home\"]\nstation = \"L08\"\nname = \"Bedford Av\"\n\
                 direction = \"N\"\nwalk = 6\n";
    sandbox
        .run(&[
            "fav",
            "add",
            "home",
            "bedford av",
            "-d",
            "up",
            "--walk",
            "6",
        ])
        .success()
        .stdout(contains(
            "Saved home → Bedford Av ↑ Manhattan, 6 min walk  ",
        ));
    assert!(config().ends_with(saved), "{}", config());
    for walk in ["61", "-1", "six"] {
        sandbox
            .run(&["fav", "add", "home", "union sq", "--walk", walk])
            .code(2)
            .stdout("");
        assert!(config().ends_with(saved), "{walk}: {}", config());
    }
    for args in [&["--walk", "0"][..], &[]] {
        let args = [&["fav", "add", "home", "bedford av"][..], args].concat();
        sandbox
            .run(&args)
            .success()
            .stdout(contains("Saved home → Bedford Av  "));
        assert!(
            config()
                .ends_with("\n[favorites.\"home\"]\nstation = \"L08\"\nname = \"Bedford Av\"\n"),
            "{args:?}: {}",
            config()
        );
    }
}

/// CLI-16, CFG-5: `fav add --append` adds a station to a favorite, which then lists
/// its stations, each with its own lines, direction and walking time, and says which
/// of how many it is. The same station with other lines is added as a station of its
/// own. The same station with the same lines (or neither with any), saved by stop ID
/// or by name, is updated instead: replaced whole, in its place, direction included,
/// which is how one station's walking time is changed, and it says so. Without a
/// favorite of that name, it's saved as without `--append`; without `--append`, the
/// favorite is replaced whole, and written in its own table again.
#[test]
fn fav_add_append() {
    let sandbox = Sandbox::new();
    let path = sandbox.config_path();
    let config = || {
        std::fs::read_to_string(&path)
            .unwrap()
            .replace("\r\n", "\n")
    };
    let header = "# subway's config file: favorites and [settings]. Edit freely, but\n\
                  # `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\n";
    sandbox
        .run(&["fav", "add", "commute", "bedford av", "-l", "L", "--append"])
        .success()
        .stdout(format!(
            "Saved commute → Bedford Av (L)  {}\n",
            path.display()
        ))
        .stderr("");
    assert_eq!(
        config(),
        format!(
            "{header}[favorites.\"commute\"]\nstation = \"L08\"\nname = \"Bedford Av\"\n\
             lines = [\"L\"]\n"
        )
    );
    sandbox
        .run(&[
            "fav", "add", "Commute", "nassau", "av", "-d", "down", "--append",
        ])
        .success()
        .stdout(format!(
            "Added Nassau Av ↓ Church Av to commute (station 2 of 2)  {}\n",
            path.display()
        ))
        .stderr("");
    let bedford = "[[favorites.\"commute\".stations]]\nstation = \"L08\"\nname = \"Bedford Av\"\n\
                   lines = [\"L\"]\n";
    assert_eq!(
        config(),
        format!(
            "{header}{bedford}\n[[favorites.\"commute\".stations]]\nstation = \"G28\"\n\
             name = \"Nassau Av\"\ndirection = \"S\"\n"
        )
    );
    // The same station without lines, as saved: its entry is replaced, so the
    // direction not given again is dropped.
    sandbox
        .run(&["fav", "add", "commute", "G28", "--walk", "4", "--append"])
        .success()
        .stdout(format!(
            "Replaced Nassau Av in commute (station 2 of 2), with a walk of 4 min  {}\n",
            path.display()
        ));
    assert_eq!(
        config(),
        format!(
            "{header}{bedford}\n[[favorites.\"commute\".stations]]\nstation = \"G28\"\n\
             name = \"Nassau Av\"\nwalk = 4\n"
        )
    );

    // A station saved by name, by hand, is the same station too.
    sandbox.write_config(
        "[[favorites.commute.stations]]\nstation = \"bedford av\"\n\n\
         [[favorites.commute.stations]]\nstation = \"G28\"\n",
    );
    sandbox
        .run(&["fav", "add", "commute", "L08", "-d", "up", "--append"])
        .success()
        .stdout(contains(
            "Replaced Bedford Av ↑ Manhattan in commute (station 1 of 2)  ",
        ));
    assert!(
        config().contains(
            "[[favorites.\"commute\".stations]]\nstation = \"L08\"\nname = \"Bedford Av\"\n\
             direction = \"N\"\n\n[[favorites.\"commute\".stations]]\nstation = \"G28\"\n"
        ),
        "{}",
        config()
    );

    sandbox
        .run(&["fav", "add", "commute", "union sq"])
        .success()
        .stdout(contains("Saved commute → 14 St-Union Sq  "));
    assert_eq!(
        config(),
        format!("{header}[favorites.\"commute\"]\nstation = \"R20\"\nname = \"14 St-Union Sq\"\n")
    );
}

/// CLI-16: at a station whose lines stop on different platforms, `fav add --append`
/// with other lines adds a board of its own beside the station's other one; with the
/// same lines, in any order, it replaces that one alone.
#[test]
fn fav_add_append_other_lines() {
    let sandbox = Sandbox::new();
    let config = || {
        std::fs::read_to_string(sandbox.config_path())
            .unwrap()
            .replace("\r\n", "\n")
    };
    sandbox
        .run(&["fav", "add", "usq", "union sq", "-l", "4,5,6", "-d", "down"])
        .success();
    sandbox
        .run(&[
            "fav", "add", "usq", "union sq", "-l", "L", "-d", "up", "--append",
        ])
        .success()
        .stdout(contains(
            "Added 14 St-Union Sq (L) ↑ 8 Av to usq (station 2 of 2)  ",
        ));
    let l = "[[favorites.\"usq\".stations]]\nstation = \"R20\"\nname = \"14 St-Union Sq\"\n\
             lines = [\"L\"]\ndirection = \"N\"\n";
    assert!(
        config().ends_with(&format!(
            "[[favorites.\"usq\".stations]]\nstation = \"R20\"\nname = \"14 St-Union Sq\"\n\
             lines = [\"4\", \"5\", \"6\"]\ndirection = \"S\"\n\n{l}"
        )),
        "{}",
        config()
    );
    sandbox
        .run(&[
            "fav", "add", "usq", "union sq", "-l", "6,4,5", "--walk", "8", "--append",
        ])
        .success()
        .stdout(contains(
            "Replaced 14 St-Union Sq (6 4 5) in usq (station 1 of 2), with a walk of 8 min  ",
        ));
    assert!(
        config().ends_with(&format!(
            "[[favorites.\"usq\".stations]]\nstation = \"R20\"\nname = \"14 St-Union Sq\"\n\
             lines = [\"6\", \"4\", \"5\"]\nwalk = 8\n\n{l}"
        )),
        "{}",
        config()
    );
}

/// CFG-2, CLI-16: an entry saved by hand with lines that don't exist is updated by
/// `fav add --append` with the lines it shows, which are the others, or every line if
/// none is left, rather than added beside it as another board.
#[test]
fn fav_add_append_with_unknown_lines() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[[favorites.usq.stations]]\nstation = \"R20\"\nlines = [\"4\", \"5\", \"ZZ\"]\n\n\
         [[favorites.usq.stations]]\nstation = \"R20\"\nlines = [\"Zz\"]\n\n\
         [[favorites.usq.stations]]\nstation = \"L08\"\n",
    );
    sandbox
        .run(&[
            "fav", "add", "usq", "union sq", "-l", "5,4", "--walk", "2", "--append",
        ])
        .success()
        .stdout(contains(
            "Replaced 14 St-Union Sq (5 4) in usq (station 1 of 3)",
        ));
    sandbox
        .run(&["fav", "add", "usq", "union sq", "--walk", "3", "--append"])
        .success()
        .stdout(contains("Replaced 14 St-Union Sq in usq (station 2 of 3)"));
    let written = std::fs::read_to_string(sandbox.config_path())
        .unwrap()
        .replace("\r\n", "\n");
    assert!(
        !written.contains("ZZ") && !written.contains("Zz"),
        "{written}"
    );
    assert_eq!(
        written.matches("[[favorites.\"usq\".stations]]").count(),
        3,
        "{written}"
    );
}

/// CLI-10, CLI-16: with `--append`, a name that fits several stations means the
/// favorite's, if it has exactly one of them; otherwise, and without `--append`, it's
/// ambiguous as ever.
#[test]
fn fav_add_append_among_the_favorites_stations() {
    let sandbox = Sandbox::new();
    sandbox
        .run(&["fav", "add", "commute", "86 st lex", "-d", "down"])
        .success();
    // Without --append, the favorite's stations don't count: it's replaced whole by
    // whatever the name means, which here is ambiguous, as ever.
    sandbox
        .run(&["fav", "add", "commute", "86", "st"])
        .code(2)
        .stdout("")
        .stderr(contains("86 st matches several stations:"));
    sandbox
        .run(&[
            "fav", "add", "commute", "86", "st", "--walk", "4", "--append",
        ])
        .success()
        .stdout(contains(
            "Replaced 86 St in commute, with a walk of 4 min  ",
        ));
    assert!(
        std::fs::read_to_string(sandbox.config_path())
            .unwrap()
            .replace("\r\n", "\n")
            .ends_with("[favorites.\"commute\"]\nstation = \"626\"\nname = \"86 St\"\nwalk = 4\n")
    );
    sandbox
        .run(&["fav", "add", "other", "86 st", "--append"])
        .code(2)
        .stdout("")
        .stderr(contains("86 st matches several stations:"));
}

/// CFG-5, OUT-5: when the config file couldn't be written back so it reads the same,
/// `fav add --append` says it couldn't save the station in the favorite, and leaves
/// the file as it was.
#[test]
fn fav_add_append_leaves_what_it_cant_write_back() {
    let sandbox = Sandbox::new();
    let nested = (1..=41)
        .map(|level| format!("[[{}]]", vec!["k"; level].join(".")))
        .collect::<Vec<_>>()
        .join("\n");
    let text = format!("[favorites.commute]\nstation = \"L08\"\n\n{nested}");
    sandbox.write_config(&text);
    sandbox
        .run(&["fav", "add", "commute", "nassau av", "--append"])
        .code(1)
        .stdout("")
        .stderr(format!(
            "Couldn't save the station in commute: {} wouldn't read the same written back, \
             since its tables are nested too deeply, so the file is left as it was. Add it to \
             [favorites.commute] by hand instead.\n",
            sandbox.config_path().display()
        ));
    assert_eq!(
        std::fs::read_to_string(sandbox.config_path()).unwrap(),
        text
    );
}

/// CLI-17, CFG-5: `fav rm <name> --station <station>` removes that station from the
/// favorite, which keeps its others and stays the default, and says how many it has
/// left; one left with a station goes back to its own table. A station it doesn't
/// have, or its only station, is an error that changes nothing.
#[test]
fn fav_rm_station() {
    let sandbox = Sandbox::new();
    let path = sandbox.config_path();
    let config = || {
        std::fs::read_to_string(&path)
            .unwrap()
            .replace("\r\n", "\n")
    };
    sandbox
        .run(&["fav", "add", "commute", "bedford av", "-l", "L"])
        .success();
    for station in ["nassau av", "union sq"] {
        sandbox
            .run(&["fav", "add", "commute", station, "--append"])
            .success();
    }
    sandbox.run(&["fav", "default", "commute"]).success();
    sandbox
        .run(&["fav", "rm", "Commute", "--station", "nassau", "av"])
        .success()
        .stdout("Removed Nassau Av from commute, which has 2 stations left.\n")
        .stderr("");
    assert!(
        config().ends_with(
            "[[favorites.\"commute\".stations]]\nstation = \"L08\"\nname = \"Bedford Av\"\n\
             lines = [\"L\"]\n\n[[favorites.\"commute\".stations]]\nstation = \"R20\"\n\
             name = \"14 St-Union Sq\"\n"
        ),
        "{}",
        config()
    );
    let unchanged = config();
    sandbox
        .run(&["fav", "rm", "commute", "--station", "nassau av"])
        .code(1)
        .stdout("")
        .stderr(
            "commute doesn't have Nassau Av; its stations are Bedford Av (L) and 14 St-Union\n\
             Sq.\n",
        );
    // The favorite comes first, whatever the station.
    for station in ["nassau av", "zzzz"] {
        sandbox
            .run(&["fav", "rm", "gone", "--station", station])
            .code(1)
            .stderr("No favorite named gone.\n");
    }
    assert_eq!(config(), unchanged);

    sandbox
        .run(&["fav", "rm", "commute", "--station", "R20"])
        .success()
        .stdout("Removed 14 St-Union Sq from commute, which has 1 station left.\n");
    assert!(
        config().ends_with(
            "[settings]\ndefault = \"commute\"\n\n[favorites.\"commute\"]\nstation = \"L08\"\n\
             name = \"Bedford Av\"\nlines = [\"L\"]\n"
        ),
        "{}",
        config()
    );
    let unchanged = config();
    sandbox
        .run(&["fav", "rm", "commute", "--station", "bedford av"])
        .code(1)
        .stdout("")
        .stderr(
            "Bedford Av is the only station of commute; remove the favorite with `subway fav\n\
             rm commute` instead.\n",
        );
    assert_eq!(config(), unchanged);
    // --station needs a station.
    sandbox
        .run(&["fav", "rm", "commute", "--station"])
        .code(2)
        .stdout("");
}

/// CLI-17: a favorite with the same station more than once, with other lines, isn't
/// left to guess which `fav rm --station` means: it's a usage error, exit 2, that
/// lists them, and writes nothing. `-l` picks the entry with exactly those lines, in
/// any order, `-l ''` one without lines; lines that no entry has are an error that
/// lists the entries. `-l` without `--station` is a usage error.
#[test]
fn fav_rm_station_with_lines() {
    let sandbox = Sandbox::new();
    let config = || {
        std::fs::read_to_string(sandbox.config_path())
            .unwrap()
            .replace("\r\n", "\n")
    };
    sandbox
        .run(&["fav", "add", "usq", "union sq", "-l", "4,5,6", "-d", "down"])
        .success();
    for args in [&["-l", "L", "-d", "up"][..], &[]] {
        let args = [&["fav", "add", "usq", "union sq"][..], args, &["--append"]].concat();
        sandbox.run(&args).success();
    }
    sandbox
        .run(&["fav", "add", "usq", "bedford av", "--append"])
        .success();
    let unchanged = config();
    let run = sandbox
        .run(&["fav", "rm", "usq", "--station", "union", "sq"])
        .code(2)
        .stdout("")
        .get_output()
        .clone();
    assert_eq!(
        text(&run.stderr).replace('\n', " "),
        "usq has 14 St-Union Sq more than once, with other lines: 14 St-Union Sq (4 5 6), \
         14 St-Union Sq (L) and 14 St-Union Sq. Pick one with -l, as in `subway fav rm usq \
         --station union sq -l 4,5,6`; -l '' picks the one without lines. "
    );
    assert_eq!(config(), unchanged);
    let run = sandbox
        .run(&["fav", "rm", "usq", "--station", "union sq", "-l", "7"])
        .code(1)
        .stdout("")
        .get_output()
        .clone();
    assert_eq!(
        text(&run.stderr).replace('\n', " "),
        "usq doesn't have 14 St-Union Sq (7); its stations are 14 St-Union Sq (4 5 6), 14 St-Union \
         Sq (L), 14 St-Union Sq and Bedford Av. "
    );
    assert_eq!(config(), unchanged);

    sandbox
        .run(&["fav", "rm", "usq", "--station", "union sq", "-l", "6,4,5"])
        .success()
        .stdout("Removed 14 St-Union Sq (4 5 6) from usq, which has 3 stations left.\n");
    sandbox
        .run(&["fav", "rm", "usq", "--station", "union sq", "-l", ""])
        .success()
        .stdout("Removed 14 St-Union Sq from usq, which has 2 stations left.\n");
    // One entry of the station left: no need to pick it.
    sandbox
        .run(&["fav", "rm", "usq", "--station", "union sq"])
        .success()
        .stdout("Removed 14 St-Union Sq from usq, which has 1 station left.\n");
    assert!(
        config().ends_with("[favorites.\"usq\"]\nstation = \"L08\"\nname = \"Bedford Av\"\n"),
        "{}",
        config()
    );
    sandbox
        .run(&["fav", "rm", "usq", "--station", "bedford av", "-l", ""])
        .code(1)
        .stderr(contains("Bedford Av is the only station of usq"));
    sandbox
        .run(&["fav", "rm", "usq", "--station", "bedford av", "-l", "L"])
        .code(1)
        .stderr("usq doesn't have Bedford Av (L); its station is Bedford Av.\n");
    sandbox.write_config("[favorites.home]\nstation = \"L08\"\nlines = [\"L\"]\n");
    sandbox
        .run(&["fav", "rm", "home", "--station", "bedford av", "-l", ""])
        .code(1)
        .stderr("home doesn't have Bedford Av without lines; its station is L08 (L).\n");
    sandbox
        .run(&["fav", "rm", "usq", "-l", "L"])
        .code(2)
        .stdout("")
        .stderr(contains("--station"));
}

/// CFG-2, CLI-17: entries saved by hand with lines that don't exist are told apart,
/// listed (by their stations as saved, without names here) and picked by the lines
/// they show, which `-l` can name: the others, or none if none is left. Two entries
/// that differ only in such lines show the same board: they're listed once, and the
/// command the refusal suggests removes both.
#[test]
fn fav_rm_station_with_unknown_lines() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[[favorites.usq.stations]]\nstation = \"R20\"\nlines = [\"4\", \"5\", \"ZZ\"]\n\n\
         [[favorites.usq.stations]]\nstation = \"R20\"\nlines = [\"Zz\"]\n\n\
         [[favorites.usq.stations]]\nstation = \"R20\"\nlines = [\"4\", \"5\"]\n\n\
         [[favorites.usq.stations]]\nstation = \"L08\"\n",
    );
    let run = sandbox
        .run(&["fav", "rm", "usq", "--station", "union", "sq"])
        .code(2)
        .get_output()
        .clone();
    assert_eq!(
        text(&run.stderr).replace('\n', " "),
        "usq has 14 St-Union Sq more than once, with other lines: R20 (4 5) and R20. Pick \
         one with -l, as in `subway fav rm usq --station union sq -l \
         4,5`; -l '' picks the one without lines. "
    );
    sandbox
        .run(&["fav", "rm", "usq", "--station", "union", "sq", "-l", "4,5"])
        .success()
        .stdout("Removed 14 St-Union Sq (4 5) from usq, which has 2 stations left.\n");
    assert!(
        !std::fs::read_to_string(sandbox.config_path())
            .unwrap()
            .contains("\"4\""),
        "both entries for the 4 and 5 are gone"
    );
    sandbox
        .run(&["fav", "rm", "usq", "--station", "union", "sq", "-l", ""])
        .success()
        .stdout("Removed 14 St-Union Sq from usq, which has 1 station left.\n");
}

/// CLI-10, CLI-17: with `fav rm --station`, a name that fits several stations means
/// the favorite's, if it has exactly one of them; if it has several, those are listed.
#[test]
fn fav_rm_station_among_the_favorites_stations() {
    let sandbox = Sandbox::new();
    sandbox
        .run(&["fav", "add", "commute", "86 st lex", "-d", "down"])
        .success();
    sandbox
        .run(&["fav", "add", "commute", "bedford av", "--append"])
        .success();
    sandbox
        .run(&["fav", "rm", "commute", "--station", "86", "st"])
        .success()
        .stdout("Removed 86 St from commute, which has 1 station left.\n");
    sandbox
        .run(&["fav", "add", "commute", "86 st lex", "--append"])
        .success();
    sandbox
        .run(&["fav", "add", "commute", "Q04", "--append"])
        .success();
    // Now it has two 86 Sts.
    sandbox
        .run(&["fav", "rm", "commute", "--station", "86 st"])
        .code(2)
        .stdout("")
        .stderr(starts_with(
            "86 st could mean several stations of commute: 626 86 St and Q04 86 St.",
        ));
}

/// CLI-10, CLI-16: `fav add` goes by its `-l` as the board does, so the favorite is the
/// station the board shows for the same words, without a note that the line doesn't stop
/// there; a stop ID is its own station, with one. Lines that leave several stations, or
/// stop at none of them, are the board's error, and save nothing.
#[cfg(feature = "test-hooks")]
#[test]
fn a_line_chooses_the_station_to_save() {
    for (station, line, stop_id, noted) in [
        ("atlantic av", "Q", "R31", false),
        ("bergen st", "F", "F20", false),
        ("Atlantic Av", "L", "L24", false),
        ("atlantic av", "G", "L24", true),
        ("236", "F", "236", true),
        ("L24", "Q", "L24", true),
    ] {
        for append in [&[][..], &["--append"]] {
            let sandbox = Sandbox::new();
            let args = [&["fav", "add", "z", station, "-l", line][..], append].concat();
            let run = sandbox.run(&args).success();
            let stderr = text(&run.get_output().stderr);
            assert_eq!(stderr.contains("normally stop"), noted, "{args:?} {stderr}");
            let listed = json_in(&sandbox, &["fav", "list"]);
            let saved = &listed["favorites"][0]["stations"][0]["station"]["stop_id"];
            assert_eq!(saved, stop_id, "{args:?}");
            // As the board shows, for the favorite and for the same words.
            let board = |args: &[&str]| json_in(&sandbox, args)["station"]["stop_ids"].clone();
            assert_eq!(board(&["z"])[0], stop_id, "{args:?}");
            assert_eq!(board(&[station, "-l", line])[0], stop_id, "{args:?}");
        }
    }

    let sandbox = Sandbox::new();
    for (line, error) in [
        ("N,D", "bay pkwy matches several stations on the N and D:\n"),
        (
            "7",
            "bay pkwy matches several stations, and the 7 doesn't normally stop at any of\nthem:\n",
        ),
    ] {
        sandbox
            .run(&["fav", "add", "z", "bay pkwy", "-l", line])
            .code(2)
            .stdout("")
            .stderr(starts_with(error));
    }
    assert!(!sandbox.config_path().exists());
}

/// CLI-10, CLI-16: `fav add --append` replaces the entry whose board shows the same
/// station with the same lines, even one written by hand with a name that only its lines
/// tell apart. Its own `-l` chooses the station before the favorite's others do, and
/// without lines that say which, the favorite's is meant.
#[test]
fn fav_add_append_matches_the_station_the_board_shows() {
    for (args, reply) in [
        (
            "atlantic av -l Q",
            "Replaced Atlantic Av-Barclays Ctr (Q) in commute",
        ),
        (
            "R31 -l Q",
            "Replaced Atlantic Av-Barclays Ctr (Q) in commute",
        ),
        ("L24 -l Q", "Added Atlantic Av (Q) to commute"),
        ("bergen st -l F", "Added Bergen St (F) to commute"),
        ("bergen st", "Replaced Bergen St in commute"),
    ] {
        let sandbox = Sandbox::new();
        sandbox.write_config(
            "[[favorites.commute.stations]]\nstation = \"Atlantic Av\"\nlines = [\"Q\"]\n\n\
             [[favorites.commute.stations]]\nstation = \"236\"\n",
        );
        let words: Vec<&str> = args.split(' ').collect();
        sandbox
            .run(&[&["fav", "add", "commute"][..], &words, &["--append"]].concat())
            .success()
            .stdout(starts_with(reply));
    }
}

/// CLI-10, CLI-17: `fav rm --station` finds the station that the board shows for an
/// entry, however it's written: by its stop ID, or by the words that saved it, with the
/// lines that chose it or without. The words can still mean another station by
/// themselves, which comes first if the favorite has it, and a stop ID only its own.
#[test]
fn fav_rm_station_as_the_board_shows_it() {
    let written = "station = \"Atlantic Av\"\nlines = [\"Q\"]\n";
    let by_id = "station = \"R31\"\nlines = [\"Q\"]\n";
    // As 0.2.0 saved `atlantic av -l Q`.
    let the_l = "station = \"L24\"\nlines = [\"Q\"]\n";
    for (entry, args, removed) in [
        (written, "R31", "Atlantic Av-Barclays Ctr"),
        (written, "atlantic av", "Atlantic Av-Barclays Ctr"),
        (written, "atlantic av -l Q", "Atlantic Av-Barclays Ctr (Q)"),
        (by_id, "R31", "Atlantic Av-Barclays Ctr"),
        (by_id, "atlantic av", "Atlantic Av-Barclays Ctr"),
        (by_id, "atlantic av -l Q", "Atlantic Av-Barclays Ctr (Q)"),
        (the_l, "atlantic av", "Atlantic Av"),
        (the_l, "atlantic av -l Q", "Atlantic Av (Q)"),
        ("station = \"Atlantic Av\"\n", "L24", "Atlantic Av"),
    ] {
        let sandbox = Sandbox::new();
        sandbox.write_config(&format!(
            "[[favorites.b.stations]]\n{entry}\n[[favorites.b.stations]]\nstation = \"L08\"\n"
        ));
        let words: Vec<&str> = args.split(' ').collect();
        sandbox
            .run(&[&["fav", "rm", "b", "--station"][..], &words].concat())
            .success()
            .stdout(format!(
                "Removed {removed} from b, which has 1 station left.\n"
            ))
            .stderr("");
    }

    // Both stations: with the Q, the words mean the Q's.
    let sandbox = Sandbox::new();
    let both = "[[favorites.b.stations]]\nstation = \"R31\"\nlines = [\"Q\"]\n\n\
                [[favorites.b.stations]]\nstation = \"L24\"\nlines = [\"Q\"]\n";
    sandbox.write_config(both);
    sandbox
        .run(&["fav", "rm", "b", "--station", "atlantic av", "-l", "Q"])
        .success()
        .stdout("Removed Atlantic Av-Barclays Ctr (Q) from b, which has 1 station left.\n");
    // With -l, only entries with those lines count: not Barclays Ctr's, with the 4.
    sandbox.write_config(&both.replacen("\"Q\"", "\"4\"", 1));
    sandbox
        .run(&["fav", "rm", "b", "--station", "atlantic av", "-l", "Q"])
        .success()
        .stdout("Removed Atlantic Av (Q) from b, which has 1 station left.\n");
    // A stop ID, or a name that means neither with the entries' lines, isn't theirs.
    let by_id = "[[favorites.b.stations]]\nstation = \"R31\"\nlines = [\"Q\"]\n\n\
                 [[favorites.b.stations]]\nstation = \"L08\"\n";
    for (station, name) in [("L24", "Atlantic Av"), ("nassau av", "Nassau Av")] {
        sandbox.write_config(by_id);
        sandbox
            .run(&["fav", "rm", "b", "--station", station])
            .code(1)
            .stdout("")
            .stderr(starts_with(format!("b doesn't have {name};")));
    }
}

/// CLI-10, CLI-17: words that could mean several of a favorite's stations, by themselves
/// or with an entry's own lines, are refused (exit 2), rather than take the first, with
/// each station's stop ID and lines and a command that removes one of them.
#[test]
fn fav_rm_station_that_could_be_several() {
    let entry = |station: &str, lines: &str| {
        format!("[[favorites.b.stations]]\nstation = \"{station}\"\nlines = [{lines}]\n\n")
    };
    for (first, second, words, stations, how, args, removed) in [
        // Written by hand, beside the L's.
        (
            entry("atlantic av", "\"Q\""),
            entry("L24", "\"L\""),
            &["atlantic av"][..],
            "R31 Atlantic Av-Barclays Ctr (Q) and L24 Atlantic Av (L)",
            "with -l or by its stop ID",
            "atlantic av -l Q",
            "Atlantic Av-Barclays Ctr (Q)",
        ),
        // The words mean neither by themselves, but the L's 3 Av.
        (
            entry("221", "\"5\""),
            entry("619", "\"6\""),
            &["3 av"],
            "221 3 Av-149 St (5) and 619 3 Av-138 St (6)",
            "with -l or by its stop ID",
            "3 av -l 5",
            "3 Av-149 St (5)",
        ),
        // Both with the Q, with which the words mean only the second.
        (
            entry("L24", "\"Q\""),
            entry("R31", "\"Q\""),
            &["atlantic av"],
            "L24 Atlantic Av (Q) and R31 Atlantic Av-Barclays Ctr (Q)",
            "by its stop ID",
            "L24 -l Q",
            "Atlantic Av (Q)",
        ),
        // Without lines, the words mean the L's.
        (
            entry("L24", ""),
            entry("R31", "\"Q\""),
            &["atlantic av"],
            "L24 Atlantic Av and R31 Atlantic Av-Barclays Ctr (Q)",
            "with -l or by its stop ID",
            "atlantic av -l ''",
            "Atlantic Av",
        ),
        // No lines to tell them apart.
        (
            entry("Q04", ""),
            entry("626", ""),
            &["86 st"],
            "Q04 86 St and 626 86 St",
            "by its stop ID",
            "Q04",
            "86 St",
        ),
        (
            entry("Q04", ""),
            entry("626", ""),
            &["86 st", "-l", ""],
            "Q04 86 St and 626 86 St",
            "by its stop ID",
            "Q04 -l ''",
            "86 St",
        ),
    ] {
        let sandbox = Sandbox::new();
        let config = first + &second;
        sandbox.write_config(&config);
        let run = sandbox
            .run(&[&["fav", "rm", "b", "--station"][..], words].concat())
            .code(2)
            .stdout("");
        assert_eq!(
            text(&run.get_output().stderr).replace('\n', " "),
            format!(
                "{} could mean several stations of b: {stations}. Pick one {how}, as in `subway \
                 fav rm b --station {args}`. ",
                words[0]
            )
        );
        assert_eq!(
            std::fs::read_to_string(sandbox.config_path()).unwrap(),
            config
        );
        let args: Vec<&str> = args
            .split(' ')
            .map(|word| if word == "''" { "" } else { word })
            .collect();
        sandbox
            .run(&[&["fav", "rm", "b", "--station"][..], &args].concat())
            .success()
            .stdout(format!(
                "Removed {removed} from b, which has 1 station left.\n"
            ));
    }
}

/// CLI-17, CLI-16: a favorite written by hand whose name has characters that messages
/// drop gets no command to remove a station with, as it would name another favorite.
#[test]
fn fav_rm_station_that_could_be_several_of_a_name_that_doesnt_show() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[[favorites.\"b\\u202e\".stations]]\nstation = \"R31\"\nlines = [\"Q\"]\n\n\
         [[favorites.\"b\\u202e\".stations]]\nstation = \"L24\"\nlines = [\"L\"]\n",
    );
    sandbox
        .run(&["fav", "rm", "b\u{202e}", "--station", "atlantic av"])
        .code(2)
        .stdout("")
        .stderr(
            "atlantic av could mean several stations of b: R31 Atlantic Av-Barclays Ctr (Q)\n\
             and L24 Atlantic Av (L). Pick one with -l or by its stop ID.\n",
        );
    // Another name that `fav add` refuses, but which shows as it is.
    sandbox.write_config(
        "[[favorites.-y.stations]]\nstation = \"R31\"\nlines = [\"Q\"]\n\n\
         [[favorites.-y.stations]]\nstation = \"L24\"\nlines = [\"L\"]\n",
    );
    let rm = sandbox
        .run(&["fav", "rm", "--station", "atlantic av", "--", "-y"])
        .code(2)
        .stdout("");
    assert!(
        text(&rm.get_output().stderr)
            .replace('\n', " ")
            .contains("as in `subway fav rm --station atlantic av -l Q -- -y`."),
    );
}

/// CLI-17, CLI-16: nor does one that has the same station more than once.
#[test]
fn fav_rm_station_listed_more_than_once_of_a_name_that_doesnt_show() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[[favorites.\"b\\u202e\".stations]]\nstation = \"R20\"\nlines = [\"4\"]\n\n\
         [[favorites.\"b\\u202e\".stations]]\nstation = \"R20\"\n",
    );
    sandbox
        .run(&["fav", "rm", "b\u{202e}", "--station", "union sq"])
        .code(2)
        .stdout("")
        .stderr(
            "b has 14 St-Union Sq more than once, with other lines: R20 (4) and R20. Pick one\n\
             with -l; -l '' picks the one without lines.\n",
        );
}

/// CLI-17: the command that a station listed more than once suggests removes one of its
/// entries, by the words typed if they mean the station with each entry's lines, or
/// else by its stop ID.
#[test]
fn fav_rm_station_suggests_what_picks_an_entry() {
    for (station, line, typed, named, removed) in [
        // Without lines, the words would mean the L's.
        (
            "R31",
            "Q",
            "atlantic av",
            "R31",
            "Atlantic Av-Barclays Ctr (Q)",
        ),
        ("R31", "Q", "R31", "R31", "Atlantic Av-Barclays Ctr (Q)"),
        ("R20", "L", "union sq", "union sq", "14 St-Union Sq (L)"),
    ] {
        let sandbox = Sandbox::new();
        sandbox.write_config(&format!(
            "[[favorites.b.stations]]\nstation = \"{station}\"\nlines = [\"{line}\"]\n\n\
             [[favorites.b.stations]]\nstation = \"{station}\"\n"
        ));
        let run = sandbox.run(&["fav", "rm", "b", "--station", typed]).code(2);
        let stderr = text(&run.get_output().stderr).replace('\n', " ");
        let command = format!("fav rm b --station {named} -l {line}");
        assert!(stderr.contains(&format!("`subway {command}`")), "{stderr}");
        let args: Vec<&str> = command.split(' ').collect();
        sandbox
            .run(&args)
            .success()
            .stdout(starts_with(format!("Removed {removed} from b,")));
    }
}

/// CLI-16: 0.2.0 saved `atlantic av -l Q` at the L's Atlantic Av. The same words with
/// `--append` add Atlantic Av-Barclays Ctr beside it, with a note that the favorite still
/// has it, and a command that removes it; there's no note once it's gone, nor for the
/// L's with its own line.
#[test]
fn fav_add_append_beside_what_0_2_0_saved() {
    let sandbox = Sandbox::new();
    sandbox.write_config("[favorites.\"my way\"]\nstation = \"L24\"\nlines = [\"Q\", \"R\"]\n");
    let add = [
        "fav",
        "add",
        "my way",
        "atlantic av",
        "-l",
        "R,Q",
        "--append",
    ];
    sandbox
        .run(&add)
        .success()
        .stdout(starts_with(
            "Added Atlantic Av-Barclays Ctr (R Q) to my way",
        ))
        .stderr(
            "Note: my way still has Atlantic Av with the R and Q, which don't normally stop\n\
             there. Remove it with subway fav rm 'my way' --station L24 -l R,Q.\n",
        );
    // Replaced now, not added.
    sandbox.run(&add).success().stderr("");
    sandbox
        .run(&["fav", "rm", "my way", "--station", "L24", "-l", "R,Q"])
        .success()
        .stdout("Removed Atlantic Av (Q R) from my way, which has 1 station left.\n");

    for (station, line, args) in [
        ("L24", "L", &["atlantic av", "-l", "Q"][..]),
        ("L24", "Q", &["R31", "-l", "Q"]),
        ("L24", "Q", &["nassau av", "-l", "G"]),
    ] {
        sandbox.write_config(&format!(
            "[favorites.z]\nstation = \"{station}\"\nlines = [\"{line}\"]\n"
        ));
        sandbox
            .run(&[&["fav", "add", "z"][..], args, &["--append"]].concat())
            .success()
            .stdout(starts_with("Added "))
            .stderr("");
    }
}

/// CFG-5, OUT-5: when the config file couldn't be written back so it reads the same,
/// `fav rm --station` says it couldn't remove the station from the favorite, naming
/// it as the file spells it, and leaves the file as it was.
#[test]
fn fav_rm_station_leaves_what_it_cant_write_back() {
    let sandbox = Sandbox::new();
    let nested = (1..=41)
        .map(|level| format!("[[{}]]", vec!["k"; level].join(".")))
        .collect::<Vec<_>>()
        .join("\n");
    let text = format!(
        "[[favorites.Commute.stations]]\nstation = \"L08\"\n\n\
         [[favorites.Commute.stations]]\nstation = \"G28\"\n\n{nested}"
    );
    sandbox.write_config(&text);
    sandbox
        .run(&["fav", "rm", "commute", "--station", "nassau av"])
        .code(1)
        .stdout("")
        .stderr(format!(
            "Couldn't remove Nassau Av from Commute: {} wouldn't read the same written back, \
             since its tables are nested too deeply, so the file is left as it was. Remove it \
             from [favorites.Commute] by hand instead.\n",
            sandbox.config_path().display()
        ));
    assert_eq!(
        std::fs::read_to_string(sandbox.config_path()).unwrap(),
        text
    );
}

/// CFG-2, CFG-5: a favorite's `walk` that isn't a whole number of minutes from 0 to
/// 60, as one edited by hand can be, is ignored, after a note on stderr and in the
/// JSON's notes, wherever its walking time would be used: on its board without
/// `--walk`, and in `subway fav list`. Not with `--walk`, or for its alerts. `fav add`
/// and `fav rm` keep it as written.
#[cfg(feature = "test-hooks")]
#[test]
fn favorite_with_invalid_walk() {
    let sandbox = Sandbox::new();
    let home = "[favorites.home]\nstation = \"L08\"\nwalk = \"6\"\n";
    sandbox.write_config(home);
    let says = "Favorite \"home\" has walk = \"6\", which isn't a whole number of minutes \
                from 0 to 60, so it's ignored. Fix the favorite in the config file";
    let note =
        format!("{says} (subway fav list shows where), or save it again with subway fav add.");
    let run = sandbox
        .run(&["home", "--no-alerts", "--json"])
        .success()
        .get_output()
        .clone();
    assert_eq!(
        text(&run.stderr).replace('\n', " "),
        format!("Note: {note} ")
    );
    let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
    assert_eq!(json["warnings"]["notes"], serde_json::json!([note]));
    assert!(!json_line(&run.stdout).contains(r#""catchable":false"#));
    sandbox
        .run(&["home", "--no-alerts"])
        .success()
        .stderr(contains("has walk = \"6\""));
    sandbox
        .run(&["home", "--walk", "3", "--no-alerts"])
        .success()
        .stderr("");
    sandbox.run(&["alerts", "home"]).success().stderr("");

    let listed = format!("{says} above, or save it again with subway fav add.");
    let run = sandbox.run(&["fav", "list"]).success().get_output().clone();
    assert_eq!(
        text(&run.stderr).replace('\n', " "),
        format!("Note: {listed} ")
    );
    // It has no walking time to show.
    assert!(text(&run.stdout).contains("\nhome  L08      all    both\n"));
    let in_json = format!(
        "{says} (its path is in the JSON's config_file), or save it again with subway fav add."
    );
    let run = sandbox
        .run(&["fav", "list", "--json"])
        .success()
        .get_output()
        .clone();
    let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
    assert_eq!(json["warnings"]["notes"], serde_json::json!([in_json]));
    assert_eq!(
        json["favorites"][0]["station"]["walk"],
        serde_json::Value::Null
    );

    sandbox.run(&["fav", "add", "work", "union sq"]).success();
    sandbox.run(&["fav", "rm", "work"]).success();
    let written = std::fs::read_to_string(sandbox.config_path())
        .unwrap()
        .replace("\r\n", "\n");
    assert!(
        written.ends_with("\n[favorites.\"home\"]\nstation = \"L08\"\nwalk = \"6\"\n"),
        "{written}"
    );
}

/// Favorites whose `direction` `subway` can't read: misspelled, empty and of the
/// wrong type, a favorite of several stations with one misspelled, and `up`, whose
/// direction reads, `home` being the default.
#[cfg(feature = "test-hooks")]
const UNREADABLE_DIRECTIONS: &str = "[settings]\ndefault = \"home\"\n\n\
     [favorites.home]\nstation = \"L08\"\ndirection = \"nroth\"\n\n\
     [favorites.empty]\nstation = \"L08\"\ndirection = \"\"\n\n\
     [favorites.number]\nstation = \"L08\"\ndirection = 1\n\n\
     [favorites.up]\nstation = \"L08\"\ndirection = \"uptown\"\n\n\
     [[favorites.commute.stations]]\nstation = \"L08\"\nname = \"Bedford Av\"\n\
     direction = \"northbound\"\n\n\
     [[favorites.commute.stations]]\nstation = \"G28\"\ndirection = \"S\"\n";

/// The note about the favorite `name`'s `direction`, `value` as TOML, that can't be
/// read, at its station `at` for a favorite of several stations, ending with how to
/// fix it where the config file's path is `path`: `"elsewhere"`, `"above"` or
/// `"json"`.
#[cfg(feature = "test-hooks")]
fn direction_note(name: &str, value: &str, at: Option<&str>, path: &str) -> String {
    let (subject, there, fix) = match at {
        Some(station) => (
            format!("At {station}, favorite \"{name}\""),
            " there",
            format!(
                "save the station again with subway fav add {name} L08 --append (with -d up or \
                 -d down for one direction)."
            ),
        ),
        None => (
            format!("Favorite \"{name}\""),
            "",
            "save it again with subway fav add.".to_owned(),
        ),
    };
    let path = match path {
        "elsewhere" => " (subway fav list shows where)",
        "above" => " above",
        _ => " (its path is in the JSON's config_file)",
    };
    format!(
        "{subject} has direction = {value}, which isn't N/up/uptown or S/down/downtown, so \
         the favorite shows both directions{there} until it's fixed. Fix the favorite in \
         the config file{path}, or {fix}"
    )
}

/// What a run wrote to stderr, its lines joined with spaces, as wrapped notes are
/// read whole.
fn joined_stderr(run: &std::process::Output) -> String {
    text(&run.stderr).replace('\n', " ")
}

/// The JSON's `warnings.notes` of a run that printed JSON.
#[cfg(feature = "test-hooks")]
fn json_notes(run: &std::process::Output) -> serde_json::Value {
    let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
    json["warnings"]["notes"].clone()
}

/// CFG-2: a favorite's `direction` that `subway` can't read, misspelled, empty or of
/// the wrong type, means both directions, after a note on stderr and in the JSON's
/// notes, wherever the favorite is used: its board, by name or as the default, and
/// its alerts. Not with `-d`, which overrides it, nor for a direction that reads.
#[cfg(feature = "test-hooks")]
#[test]
fn favorite_with_unreadable_direction() {
    let sandbox = Sandbox::new();
    sandbox.write_config(UNREADABLE_DIRECTIONS);
    for (name, value) in [("home", "\"nroth\""), ("empty", "\"\""), ("number", "1")] {
        let note = direction_note(name, value, None, "elsewhere");
        let run = sandbox
            .run(&[name, "--no-alerts", "--json"])
            .success()
            .get_output()
            .clone();
        assert_eq!(joined_stderr(&run), format!("Note: {note} "), "{name}");
        assert_eq!(json_notes(&run), serde_json::json!([note]), "{name}");
        let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
        let directions: Vec<&serde_json::Value> = json["directions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|direction| &direction["direction"])
            .collect();
        assert_eq!(directions, ["N", "S"], "{name}");
        let run = sandbox.run(&[name]).success().get_output().clone();
        assert_eq!(joined_stderr(&run), format!("Note: {note} "), "{name}");
        assert!(text(&run.stdout).contains("Canarsie"), "{name}");

        let run = sandbox
            .run(&["alerts", name])
            .success()
            .get_output()
            .clone();
        assert_eq!(joined_stderr(&run), format!("Note: {note} "), "{name}");
        let run = sandbox
            .run(&["alerts", name, "--json"])
            .success()
            .get_output()
            .clone();
        assert_eq!(joined_stderr(&run), format!("Note: {note} "), "{name}");
        assert_eq!(json_notes(&run), serde_json::json!([note]), "{name}");

        // -d overrides the favorite's direction, so it's no concern.
        for given in ["up", "both"] {
            sandbox
                .run(&[name, "-d", given, "--no-alerts"])
                .success()
                .stderr("");
            sandbox
                .run(&["alerts", name, "-d", given])
                .success()
                .stderr("");
        }
    }
    // The default favorite gets it too.
    let note = direction_note("home", "\"nroth\"", None, "elsewhere");
    let run = sandbox.run(&["--no-alerts"]).success().get_output().clone();
    assert_eq!(joined_stderr(&run), format!("Note: {note} "));
    // A direction that reads gets none.
    sandbox.run(&["up", "--no-alerts"]).success().stderr("");
    sandbox.run(&["alerts", "up"]).success().stderr("");
}

/// CFG-2: for a favorite of several stations, the note about a `direction` that
/// can't be read says which station, and to save that station again, on its boards
/// and its alerts, and in their JSON.
#[cfg(feature = "test-hooks")]
#[test]
fn several_stations_with_unreadable_direction() {
    let sandbox = Sandbox::new();
    sandbox.write_config(UNREADABLE_DIRECTIONS);
    let note = direction_note("commute", "\"northbound\"", Some("Bedford Av"), "elsewhere");
    for args in [&["commute", "--no-alerts"][..], &["alerts", "commute"]] {
        let run = sandbox.run(args).success().get_output().clone();
        assert_eq!(joined_stderr(&run), format!("Note: {note} "), "{args:?}");
    }
    for args in [
        &["commute", "--no-alerts", "--json"][..],
        &["alerts", "commute", "--json"],
    ] {
        let run = sandbox.run(args).success().get_output().clone();
        assert_eq!(json_notes(&run), serde_json::json!([note]), "{args:?}");
    }
}

/// The commands in `notes` that save a favorite's station again, as they'd be copied,
/// each as its arguments. None has anything a shell would read otherwise.
#[cfg(feature = "test-hooks")]
fn saving_again(notes: &serde_json::Value) -> Vec<Vec<String>> {
    let notes = notes.as_array().unwrap().iter();
    notes
        .filter_map(|note| {
            let (_, command) = note
                .as_str()
                .unwrap()
                .split_once("save the station again with subway ")?;
            let (command, _) = command.split_once(" --append").unwrap();
            assert!(!command.contains(['<', '>', '\'', '"']), "{command}");
            let mut args: Vec<String> = command.split(' ').map(str::to_owned).collect();
            args.push("--append".to_owned());
            Some(args)
        })
        .collect()
}

/// CFG-2, CLI-16: the command a note gives for one of a favorite's several stations
/// fixes it as it is: it replaces that station's entry, lines and all, rather than add
/// another, and keeps the rest of what its board shows, so the note is gone. So for a
/// `direction` that can't be read, a `walk` that isn't valid and lines that don't
/// exist.
#[cfg(feature = "test-hooks")]
#[test]
fn commands_in_notes_save_stations_again() {
    let other = "\n[[favorites.commute.stations]]\nstation = \"L08\"\nlines = [\"L\", \"G\"]\n\n\
                 [[favorites.commute.stations]]\nstation = \"G28\"\ndirection = \"S\"\n";
    for (entry, command, saved) in [
        (
            "station = \"L08\"\nlines = [\"L\"]\ndirection = \"nroth\"\nwalk = 6\n",
            "fav add commute L08 -l L --walk 6 --append",
            serde_json::json!([["L"], null, 6]),
        ),
        (
            "station = \"bedford av\"\nlines = [\"L\"]\ndirection = \"up\"\nwalk = 90\n",
            "fav add commute L08 -l L -d up --append",
            serde_json::json!([["L"], "N", null]),
        ),
        (
            "station = \"L08\"\nlines = [\"ZZ\", \"L\"]\ndirection = \"S\"\nwalk = 6\n",
            "fav add commute L08 -l L -d down --walk 6 --append",
            serde_json::json!([["L"], "S", 6]),
        ),
        (
            "station = \"L08\"\nlines = [\"ZZ\"]\n",
            "fav add commute L08 --append",
            serde_json::json!([[], null, null]),
        ),
    ] {
        let sandbox = Sandbox::new();
        sandbox.write_config(&format!("[[favorites.commute.stations]]\n{entry}{other}"));
        let listed = || {
            let run = sandbox.run(&["fav", "list", "--json"]).success();
            serde_json::from_str::<serde_json::Value>(&json_line(&run.get_output().stdout)).unwrap()
        };
        let before = listed();
        let commands = saving_again(&before["warnings"]["notes"]);
        assert_eq!(commands.len(), 1, "{before}");
        assert_eq!(commands[0].join(" "), command);
        // The board's note says the same.
        let board = sandbox.run(&["commute", "--no-alerts", "--json"]).success();
        assert_eq!(saving_again(&json_notes(board.get_output())), commands);
        let board = sandbox.run(&["commute", "--no-alerts"]).success();
        assert!(
            text(&board.get_output().stderr).contains(&format!("subway {command}")),
            "{}",
            text(&board.get_output().stderr)
        );

        let args: Vec<&str> = commands[0].iter().map(String::as_str).collect();
        sandbox
            .run(&args)
            .success()
            .stdout(contains("Replaced Bedford Av"))
            .stdout(contains(" (station 1 of 3)"));
        let after = listed();
        assert_eq!(after["warnings"]["notes"], serde_json::json!([]));
        let stations =
            |json: &serde_json::Value| json["favorites"][0]["stations"].as_array().unwrap().clone();
        let (before, after) = (stations(&before), stations(&after));
        assert_eq!(after[1..], before[1..]);
        let first = &after[0];
        assert_eq!(
            serde_json::json!([first["lines"], first["direction"], first["station"]["walk"]]),
            saved
        );
        sandbox
            .run(&["commute", "--no-alerts"])
            .success()
            .stderr("");
    }
}

/// CFG-2, CLI-10, CLI-16: for a station written by hand with a name that only its lines
/// tell apart, the command a note gives names the station its board shows, and saves
/// that one in its place.
#[cfg(feature = "test-hooks")]
#[test]
fn commands_in_notes_name_the_station_the_board_shows() {
    for (station, line, stop_id) in [("Atlantic Av", "Q", "R31"), ("bergen st", "F", "F20")] {
        let sandbox = Sandbox::new();
        sandbox.write_config(&format!(
            "[[favorites.commute.stations]]\nstation = \"{station}\"\nlines = [\"{line}\"]\n\
             direction = \"nroth\"\n\n[[favorites.commute.stations]]\nstation = \"L08\"\n"
        ));
        let shown = || {
            let run = sandbox.run(&["commute", "--no-alerts", "--json"]).success();
            serde_json::from_str::<serde_json::Value>(&json_line(&run.get_output().stdout)).unwrap()
        };
        let before = shown();
        assert_eq!(before["boards"][0]["station"]["stop_ids"][0], stop_id);
        let commands = saving_again(&before["warnings"]["notes"]);
        assert_eq!(commands.len(), 1, "{before}");
        assert_eq!(
            commands[0].join(" "),
            format!("fav add commute {stop_id} -l {line} --append")
        );
        let args: Vec<&str> = commands[0].iter().map(String::as_str).collect();
        sandbox
            .run(&args)
            .success()
            .stdout(starts_with("Replaced "))
            .stdout(contains(" (station 1 of 2)"))
            .stderr("");
        let after = shown();
        assert_eq!(after["warnings"]["notes"], serde_json::json!([]));
        assert_eq!(after["boards"], before["boards"]);
    }
}

/// CFG-2, CLI-16: a favorite whose list has one station, beside an entry without one,
/// which is left out, isn't saved again whole, as that would drop the entry, kept as
/// written in case it's a slip: its notes say to save the station again, which keeps it,
/// or to fix the file.
#[cfg(feature = "test-hooks")]
#[test]
fn commands_in_notes_keep_entries_left_out() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[[favorites.commute.stations]]\nstation = \"L08\"\nlines = [\"L\"]\n\
         direction = \"nroth\"\n\n[[favorites.commute.stations]]\nstaton = \"G28\"\n",
    );
    let listed = sandbox.run(&["fav", "list", "--json"]).success();
    let notes = json_notes(listed.get_output());
    assert!(
        notes[0].as_str().unwrap().ends_with(
            " it's left out. Fix the favorite in the config file (its path is in the JSON's \
             config_file)."
        ),
        "{notes}"
    );
    let commands = saving_again(&notes);
    let args: Vec<&str> = commands[0].iter().map(String::as_str).collect();
    assert_eq!(args.join(" "), "fav add commute L08 -l L --append");
    sandbox
        .run(&args)
        .success()
        .stdout(contains("Replaced Bedford Av"));
    let config = std::fs::read_to_string(sandbox.config_path()).unwrap();
    assert!(config.contains("staton = \"G28\""), "{config}");
    let listed = sandbox.run(&["fav", "list", "--json"]).success();
    let left = json_notes(listed.get_output());
    assert_eq!(left, serde_json::json!([notes[0]]));
}

/// CFG-2, CFG-4, CLI-16: a note about a favorite whose name `subway fav add` refuses, as
/// one written by hand can have, says to rename it and why, rather than to save it
/// again: in `subway fav list` and its JSON, and where the name is used.
#[cfg(feature = "test-hooks")]
#[test]
fn notes_say_to_rename_what_fav_add_refuses() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[favorites.635]\nstations = []\n\n[favorites.Search]\nstations = []\n\n\
         [favorites.gym]\nstations = []\n\n\
         [favorites.-x]\nstation = \"L08\"\ndirection = 1\n\n\
         [favorites.\" pad\"]\nstation = \"L08\"\nwalk = 90\n\n\
         [favorites.\"home\\u200b\"]\nstation = \"L08\"\nlines = [\"ZZ\"]\n\n\
         [[favorites.-y.stations]]\nstation = \"L08\"\nwalk = 90\n\n\
         [[favorites.-y.stations]]\nstation = \"635\"\n",
    );
    let endings = [
        (
            "Favorite \"-x\" has direction",
            Some("a name can't start with -"),
        ),
        (
            "At L08, favorite \"-y\" has walk",
            Some("a name can't start with -"),
        ),
        (
            "Favorite \" pad\" has walk",
            Some("a name can't have spaces around it"),
        ),
        (
            "Favorite \"home\" names ZZ",
            Some("a name can't have characters that don't show as themselves (U+200B)"),
        ),
        (
            "Favorite \"635\" has no station",
            Some("635 is a stop ID, which always means its station"),
        ),
        (
            "Favorite \"Search\" has no station",
            Some("Search is a subway command"),
        ),
        ("Favorite \"gym\" has no station", None),
    ];
    let ends = |notes: &[String], start: &str, path: &str, why: Option<&str>| {
        let note = notes
            .iter()
            .find(|note| note.starts_with(start))
            .unwrap_or_else(|| panic!("{start}: {notes:?}"));
        let end = match why {
            Some(why) => {
                format!(" Fix the favorite and rename it in the config file{path}, since {why}.")
            }
            None => format!(
                " Fix the favorite in the config file{path}, or save it again with subway fav \
                 add."
            ),
        };
        assert!(note.ends_with(&end), "{note}");
    };
    let json = sandbox.run(&["fav", "list", "--json"]).success();
    let notes: Vec<String> = serde_json::from_value(json_notes(json.get_output())).unwrap();
    let list = sandbox.run(&["fav", "list"]).success();
    let stderr = joined_stderr(list.get_output());
    let listed: Vec<String> = stderr
        .trim_end()
        .split("Note: ")
        .map(|note| note.trim_end().to_owned())
        .collect();
    for (start, why) in endings {
        ends(
            &notes,
            start,
            " (its path is in the JSON's config_file)",
            why,
        );
        ends(&listed, start, " above", why);
    }
    // `subway fav add` does refuse them, or saves another.
    for name in ["635", "Search", "-x", "home\u{200b}"] {
        sandbox
            .run(&["fav", "add", "--", name, "L08"])
            .code(2)
            .stdout("");
    }

    let elsewhere = " (subway fav list shows where)";
    for (args, which) in [
        (&["--no-alerts", "--json", "--", "-x"][..], 0),
        (&["--no-alerts", "--json", "home\u{200b}"], 3),
        (&["--no-alerts", "--json", "--", "-y"], 1),
    ] {
        let run = sandbox.run(args).success();
        let notes: Vec<String> = serde_json::from_value(json_notes(run.get_output())).unwrap();
        ends(&notes, endings[which].0, elsewhere, endings[which].1);
    }
    let search = sandbox.run(&["alerts", "search"]).code(2);
    assert!(
        joined_stderr(search.get_output()).starts_with(
            "Note: Favorite \"Search\" has no station in stations, so it's skipped. Fix the \
             favorite and rename it in the config file (subway fav list shows where), since \
             Search is a subway command. "
        ),
        "{}",
        text(&search.get_output().stderr)
    );
}

/// CFG-2, CFG-5: a station too long to look up is skipped with a note, and kept
/// when another favorite is saved.
#[test]
fn long_station_in_a_favorite() {
    let sandbox = Sandbox::new();
    let long = "x".repeat(50_000);
    sandbox.write_config(&format!(
        "[favorites.home]\nstation = \"{long}\"\n\n\
         [favorites.all_long]\nstations = [{{ station = \"{long}\" }}, {{ station = \"{long}\" }}]\n\n\
         [favorites.commute]\nstations = [{{ station = \"{long}\" }}, {{ station = \"L08\" }}]\n\n\
         [favorites.two_long]\nstations = [{{ station = \"{long}\" }}, {{ station = \"{long}\" }}, {{ station = \"L08\" }}]\n"
    ));
    let list = sandbox.run(&["fav", "list", "--json"]).success();
    let output = list.get_output();
    let skipped = "Favorite \"home\" has a station longer than 200 characters, so it's skipped.";
    let all_long_skipped =
        "Favorite \"all_long\" has a station longer than 200 characters, so it's skipped.";
    let left_out =
        "Favorite \"commute\" has an entry in stations longer than 200 characters; it's left out.";
    let two_left_out = "Favorite \"two_long\" has 2 entries in stations longer than 200 characters; they're left out.";
    let notes = joined_stderr(output);
    assert!(notes.contains(skipped), "{notes}");
    assert!(notes.contains(all_long_skipped), "{notes}");
    assert!(
        !notes.contains("all_long\" has no station in stations"),
        "{notes}"
    );
    assert!(notes.contains(left_out), "{notes}");
    assert!(notes.contains(two_left_out), "{notes}");
    assert!(!notes.contains("xxxx"));
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let favorites = json["favorites"].as_array().unwrap();
    assert_eq!(favorites.len(), 2);
    let commute = favorites.iter().find(|f| f["name"] == "commute").unwrap();
    assert_eq!(commute["stations"].as_array().unwrap().len(), 1);
    assert_eq!(commute["station"]["stop_id"], "L08");

    // Using `commute` directly shows the left-out note pointing to the config file
    // (verifying `long_stations` is included in `is_empty` and `several`).
    #[cfg(feature = "test-hooks")]
    {
        let commute_run = sandbox.run(&["commute", "--no-alerts"]).success();
        let commute_stderr = joined_stderr(commute_run.get_output());
        assert!(
            commute_stderr.contains(left_out)
                && commute_stderr.contains("Fix the favorite in the config file"),
            "{commute_stderr}"
        );
        assert!(
            !commute_stderr.contains("save it again with subway fav add"),
            "{commute_stderr}"
        );
    }

    // As for other skipped favorites, the name itself is then tried as a station.
    let run = sandbox.run(&["home"]).code(1).stdout("");
    let message = joined_stderr(run.get_output());
    assert!(message.contains(skipped) && message.contains("No station matches home."));
    assert!(!message.contains("xxxx"));

    // `subway fav add` refuses a favorite name longer than 200 characters (exit 2)
    // without saving it or repeating the name.
    let long_name = "y".repeat(201);
    let bad_name = sandbox
        .run(&["fav", "add", &long_name, "L08"])
        .code(2)
        .stdout("");
    let bad_name_err = joined_stderr(bad_name.get_output());
    assert!(
        bad_name_err.contains("at most 200 characters"),
        "{bad_name_err}"
    );
    assert!(!bad_name_err.contains("yyyy"), "{bad_name_err}");

    // Subcommands print their own usage when station words exceed 200 characters.
    let bad_search = sandbox.run(&["search", &long_name]).code(2).stdout("");
    let bad_search_err = text(&bad_search.get_output().stderr);
    assert!(
        bad_search_err.contains("Usage: subway search"),
        "{bad_search_err}"
    );
    assert!(!bad_search_err.contains("yyyy"), "{bad_search_err}");

    let bad_add = sandbox
        .run(&["fav", "add", "ok", &long_name])
        .code(2)
        .stdout("");
    let bad_add_err = text(&bad_add.get_output().stderr);
    assert!(
        bad_add_err.contains("Usage: subway fav add"),
        "{bad_add_err}"
    );
    assert!(!bad_add_err.contains("yyyy"), "{bad_add_err}");

    sandbox.run(&["fav", "add", "work", "635"]).success();
    let written = std::fs::read_to_string(sandbox.config_path()).unwrap();
    assert_eq!(written.matches(&long).count(), 6);
    assert!(!written.contains(&long_name));
}

/// CFG-2, CFG-5: a favorite whose `station` isn't text is skipped, after a note that
/// says what it has instead, where its name is used and in `subway fav list`, in the
/// JSON too. It's kept as written when the file is rewritten, and saving it again
/// fixes it.
#[cfg(feature = "test-hooks")]
#[test]
fn favorite_whose_station_isnt_text() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[favorites.\"Union Sq\"]\nstation = 5\n\n[favorites.gym]\nstation = [\"L08\"]\n\n\
         [favorites.ok]\nstation = \"L08\"\n",
    );
    let note = |name: &str, has: &str, path: &str| {
        format!(
            "Favorite \"{name}\" has station = {has}, so it's skipped. Fix the favorite in \
             the config file{path}, or save it again with subway fav add."
        )
    };
    let five = "5, which isn't a station's name or stop ID in quotes";
    let list = "[\"L08\"], which is a list, not one station in quotes";
    let elsewhere = note("Union Sq", five, " (subway fav list shows where)");
    // The name is then looked up as a station.
    for args in [
        &["union sq", "--no-alerts", "--json"][..],
        &["alerts", "union sq", "--json"],
    ] {
        let run = sandbox.run(args).success().get_output().clone();
        assert_eq!(joined_stderr(&run), format!("Note: {elsewhere} "));
        assert_eq!(json_notes(&run), serde_json::json!([elsewhere]));
    }
    let expected = |path| [note("Union Sq", five, path), note("gym", list, path)];
    let list = sandbox.run(&["fav", "list"]).success();
    let [union_sq, gym] = expected(" above");
    assert_eq!(
        joined_stderr(list.get_output()),
        format!("Note: {union_sq} Note: {gym} ")
    );
    let list = sandbox.run(&["fav", "list", "--json"]).success();
    assert_eq!(
        json_notes(list.get_output()),
        serde_json::json!(expected(" (its path is in the JSON's config_file)"))
    );

    sandbox.run(&["fav", "add", "union sq", "L08"]).success();
    let written = std::fs::read_to_string(sandbox.config_path()).unwrap();
    assert!(written.contains("station = [\"L08\"]"), "{written}");
    sandbox
        .run(&["union sq", "--no-alerts"])
        .success()
        .stderr("");
}

/// CFG-2, CLI-16: where a skipped favorite's name is that of one that works, in another
/// case, `subway fav add` would replace the one that works, so the note about the other
/// says to rename it instead; the one that works is used without a note.
#[cfg(feature = "test-hooks")]
#[test]
fn skipped_favorite_named_like_another() {
    let sandbox = Sandbox::new();
    for (entry, has) in [
        ("stations = []", "no station in stations"),
        (
            "station = 5",
            "station = 5, which isn't a station's name or stop ID in quotes",
        ),
    ] {
        sandbox.write_config(&format!(
            "[favorites.Home]\n{entry}\n\n[favorites.home]\nstation = \"L08\"\n"
        ));
        let list = sandbox.run(&["fav", "list"]).success();
        assert_eq!(
            joined_stderr(list.get_output()),
            format!(
                "Note: Favorite \"Home\" has {has}, so it's skipped. Fix the favorite and \
                 rename it in the config file above, since there's another favorite named \
                 home. "
            )
        );
        sandbox
            .run(&["home", "--no-alerts"])
            .success()
            .stdout(contains("Bedford Av"))
            .stderr("");
    }
}

/// CFG-4, CLI-16: the errors about a favorite that would suggest saving it, or one of
/// its stations, with `subway fav add` point to the config file instead when it has a
/// name `subway fav add` refuses.
#[cfg(feature = "test-hooks")]
#[test]
fn errors_suggest_no_name_fav_add_refuses() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[favorites.-x]\nstation = \"L08\"\n\n\
         [[favorites.-y.stations]]\nstation = \"L08\"\n\n\
         [[favorites.-y.stations]]\nstation = \"635\"\n",
    );
    let in_file = "in the config file (`subway fav list` shows where).";
    for (args, end) in [
        (
            &["--walk", "3", "--", "-y"][..],
            format!("Leave it out, or change a station's {in_file}"),
        ),
        (
            &["-w", "--bell", "2", "--", "-y"],
            format!("or save one for a station {in_file}"),
        ),
        (
            &["-w", "--bell", "2", "--", "-x"],
            "Pick one with -d up or -d down.".to_owned(),
        ),
    ] {
        let run = sandbox.run(args).code(2).stdout("");
        let stderr = joined_stderr(run.get_output());
        assert!(stderr.trim_end().ends_with(&end), "{args:?}: {stderr}");
    }
}

/// CFG-2, CFG-5: `subway fav list` notes each favorite's `direction` that can't be
/// read, saying which station for a favorite of several, on stderr and in the JSON's
/// notes, and lists the favorite in both directions. `fav add` and `fav rm` keep the
/// values as written.
#[cfg(feature = "test-hooks")]
#[test]
fn fav_list_with_unreadable_directions() {
    let sandbox = Sandbox::new();
    sandbox.write_config(UNREADABLE_DIRECTIONS);
    let listed = [
        ("commute", "\"northbound\"", Some("Bedford Av")),
        ("empty", "\"\"", None),
        ("home", "\"nroth\"", None),
        ("number", "1", None),
    ];
    let run = sandbox.run(&["fav", "list"]).success().get_output().clone();
    let expected: Vec<String> = listed
        .iter()
        .map(|&(name, value, at)| format!("Note: {} ", direction_note(name, value, at, "above")))
        .collect();
    assert_eq!(joined_stderr(&run), expected.concat());
    assert!(
        text(&run.stdout).contains("\nnumber          L08         all    both\n"),
        "{}",
        text(&run.stdout)
    );
    let run = sandbox
        .run(&["fav", "list", "--json"])
        .success()
        .get_output()
        .clone();
    let expected: Vec<String> = listed
        .iter()
        .map(|&(name, value, at)| direction_note(name, value, at, "json"))
        .collect();
    assert_eq!(json_notes(&run), serde_json::json!(expected));
    let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
    for favorite in json["favorites"].as_array().unwrap() {
        let expected = match favorite["name"].as_str().unwrap() {
            "up" => serde_json::json!("N"),
            _ => serde_json::Value::Null,
        };
        assert_eq!(favorite["direction"], expected, "{favorite}");
    }

    sandbox.run(&["fav", "add", "work", "union sq"]).success();
    sandbox.run(&["fav", "rm", "work"]).success();
    let written = std::fs::read_to_string(sandbox.config_path())
        .unwrap()
        .replace("\r\n", "\n");
    for entry in [
        "[favorites.\"home\"]\nstation = \"L08\"\ndirection = \"nroth\"\n",
        "[favorites.\"empty\"]\nstation = \"L08\"\ndirection = \"\"\n",
        "[favorites.\"number\"]\nstation = \"L08\"\ndirection = 1\n",
        "[[favorites.\"commute\".stations]]\nstation = \"L08\"\nname = \"Bedford Av\"\n\
         direction = \"northbound\"\n",
    ] {
        assert!(written.contains(entry), "{entry}: {written}");
    }
    let run = sandbox
        .run(&["fav", "list", "--json"])
        .success()
        .get_output()
        .clone();
    assert_eq!(json_notes(&run), serde_json::json!(expected));
}

/// A directory of feeds and alerts for one test: copies of the saved trip feeds, and
/// whatever alerts the test writes.
#[cfg(feature = "test-hooks")]
struct Fixtures {
    /// The directory.
    dir: TempDir,
}

#[cfg(feature = "test-hooks")]
impl Fixtures {
    /// The saved trip feeds, and no `alerts.json`, so the alerts fail as if the MTA
    /// couldn't be reached.
    fn feeds() -> Self {
        let dir = tempfile::tempdir().unwrap();
        for name in ["gtfs.pb", "gtfs-l.pb", "gtfs-nqrw.pb"] {
            std::fs::copy(fixtures().join(name), dir.path().join(name)).unwrap();
        }
        Fixtures { dir }
    }

    /// The saved trip feeds, and `alerts` as the alerts feed.
    fn with_alerts(alerts: &[String]) -> Self {
        let fixtures = Self::feeds();
        fixtures.write(
            "alerts.json",
            &format!("{{\"entity\": [{}]}}", alerts.join(", ")),
        );
        fixtures
    }

    /// Writes `contents` to the file `name`, replacing it.
    fn write(&self, name: &str, contents: &str) {
        std::fs::write(self.dir.path().join(name), contents).unwrap();
    }

    /// A sandbox that reads its feeds and alerts from here.
    fn sandbox(&self) -> Sandbox {
        Sandbox::with_fixtures(self.dir.path())
    }
}

/// An alert in the feed's JSON: of `kind`, with `header` and `description`, under way
/// since an hour before the saved feeds, for `route` in `direction_id` (0 is north, 1
/// south), if given.
#[cfg(feature = "test-hooks")]
fn alert(
    kind: &str,
    header: &str,
    description: &str,
    route: &str,
    direction_id: Option<u8>,
) -> String {
    let start = snapshot_now() - 3600;
    let direction = direction_id.map_or_else(String::new, |id| format!(", \"direction_id\": {id}"));
    format!(
        r#"{{"id": "{route}{kind}", "alert": {{
            "active_period": [{{"start": {start}}}],
            "informed_entity": [{{"route_id": "{route}"{direction}}}],
            "header_text": {{"translation": [{{"text": "{header}", "language": "en"}}]}},
            "description_text": {{"translation": [{{"text": "{description}", "language": "en"}}]}},
            "transit_realtime.mercury_alert": {{"alert_type": "{kind}"}}
        }}}}"#
    )
}

/// One alert, so assertions don't depend on what the MTA was saying the day the
/// feeds were saved.
#[cfg(feature = "test-hooks")]
fn l_delay() -> Fixtures {
    Fixtures::with_alerts(&[alert(
        "Delays",
        "[L] trains are delayed while we fix a signal",
        "Allow extra time.",
        "L",
        None,
    )])
}

/// BRD-8, ALR-LINE, ALR-5: the board lists the alerts on its lines, without their
/// descriptions, which only `subway alerts` shows.
#[cfg(feature = "test-hooks")]
#[test]
fn board_shows_alerts() {
    let assert = l_delay().sandbox().run(&["union sq"]).success().stderr("");
    let board = text(&assert.get_output().stdout);
    assert!(
        board.contains("\n\n⚠ Delays     L  trains are delayed while we fix a signal\n"),
        "{board}"
    );
    assert!(!board.contains("Allow extra time"), "{board}");
}

/// CLI-11, BRD-8: `--no-alerts` leaves the alerts out, and `--alerts` puts them
/// back.
#[cfg(feature = "test-hooks")]
#[test]
fn no_alerts_flag() {
    let fixtures = l_delay();
    let sandbox = fixtures.sandbox();
    sandbox
        .run(&["union sq", "--no-alerts"])
        .success()
        .stdout(contains("fix a signal").not());
    sandbox
        .run(&["union sq", "--no-alerts", "--alerts"])
        .success()
        .stdout(contains("fix a signal"));
}

/// CLI-3: options without a station, and `show` alone, are a usage error without a
/// default favorite, exiting 2 with how to set one; so they are with favorites, but
/// none the default. Nothing is fetched.
#[test]
fn no_station_without_default() {
    let message = "No station given, and there's no default favorite to show. Name a station, \
                   as in\n`subway union sq -w`, or make a favorite the default with `subway fav \
                   default\n<name>`.\n";
    let sandbox = Sandbox::new();
    let with_favorites = Sandbox::new();
    with_favorites.write_config("[favorites.home]\nstation = \"L08\"\n");
    for sandbox in [&sandbox, &with_favorites] {
        for args in [
            &["-w"][..],
            &["-d", "up"],
            &["-l", "L"],
            &["--json"],
            &["show"],
            &["show", "--window", "10"],
        ] {
            sandbox.run(args).code(2).stdout("").stderr(message);
        }
    }
}

/// CLI-3: with a default favorite, `subway` alone shows it, and so do options without
/// a station, which apply to it as to `subway home`: the same board, JSON included,
/// with the alerts hint naming the favorite. A station given is shown instead, and
/// `subway alerts` without a station is still the whole system, as without a default. The favorite is 86 St on the
/// Lexington Av line, whose board has more alerts than it shows, so it has a hint.
#[cfg(feature = "test-hooks")]
#[test]
fn default_favorite() {
    let clean = Sandbox::new();
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[settings]\ndefault = \"home\"\n\n[favorites.home]\nstation = \"626\"\nname = \"86 St\"\n",
    );
    for (alone, named) in [
        (&[][..], &["home"][..]),
        (&["show"], &["home"]),
        (&["-d", "up"], &["home", "-d", "up"]),
        (
            &["-l", "6", "--window", "10"],
            &["home", "-l", "6", "--window", "10"],
        ),
        (&["--no-alerts"], &["home", "--no-alerts"]),
        (&["--json"], &["home", "--json"]),
        (&["--json", "-d", "down"], &["home", "-d", "down", "--json"]),
    ] {
        let expected = text(&sandbox.run(named).success().stderr("").get_output().stdout);
        assert!(!expected.is_empty(), "{named:?}");
        sandbox.run(alone).success().stdout(expected).stderr("");
    }
    sandbox
        .run(&[])
        .stdout(predicate::str::starts_with("86 St").and(contains("· subway alerts home\n")));
    sandbox
        .run(&["-l", "4"])
        .stdout(contains("· subway alerts home -l 4\n"));
    let json = json_line(&sandbox.run(&["--json"]).get_output().stdout);
    let json: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(json["station"]["stop_ids"][0], "626", "{json}");
    // A station given is shown as without a default, and so are `subway alerts`
    // without a station, which is the whole system, and with one.
    for args in [
        &["bedford av"][..],
        &["bedford av", "--json"],
        &["show", "union sq", "-l", "L"],
        &["alerts"],
        &["alerts", "--upcoming"],
        &["alerts", "--json"],
        &["alerts", "bedford av"],
    ] {
        let expected = text(&clean.run(args).success().get_output().stdout);
        assert!(!expected.is_empty(), "{args:?}");
        sandbox.run(args).success().stdout(expected).stderr("");
    }
}

/// CLI-3, CLI-17, OUT-5: `fav default` makes a favorite named in any case the
/// default, saved in lowercase in `[settings]`, and `--clear` clears it; making the
/// default the default again, or clearing where there's none, says so and leaves the
/// file alone. A name that isn't a favorite
/// exits 1, quoting it as typed, as `fav rm` does, and saves nothing; a name with
/// `--clear`, or neither, is a usage error.
#[test]
fn fav_default() {
    let sandbox = Sandbox::new();
    let config = || {
        std::fs::read_to_string(sandbox.config_path())
            .unwrap()
            .replace("\r\n", "\n")
    };
    sandbox
        .run(&["fav", "default", "Home"])
        .code(1)
        .stdout("")
        .stderr("No favorite named Home.\n");
    assert!(!sandbox.config_path().exists());
    sandbox.run(&["fav", "add", "home", "bedford av"]).success();
    sandbox.run(&["fav", "add", "work", "union sq"]).success();
    let without = config();
    sandbox
        .run(&["fav", "default", " Home "])
        .success()
        .stdout("Made home the default: subway alone shows it.\n")
        .stderr("");
    assert!(
        config().contains("\n[settings]\ndefault = \"home\"\n\n"),
        "{}",
        config()
    );
    sandbox.run(&["fav", "default", "WORK"]).success();
    assert!(
        config().contains("\n[settings]\ndefault = \"work\"\n\n"),
        "{}",
        config()
    );
    // Making the default the default again leaves the file alone, comments and all.
    let with_comment = format!("# my favorites\n{}", config());
    std::fs::write(sandbox.config_path(), &with_comment).unwrap();
    sandbox
        .run(&["fav", "default", "Work"])
        .success()
        .stdout("work is already the default: subway alone shows it.\n")
        .stderr("");
    assert_eq!(config(), with_comment);
    let with = config();
    sandbox
        .run(&["fav", "default", "gym"])
        .code(1)
        .stdout("")
        .stderr("No favorite named gym.\n");
    assert_eq!(config(), with);
    sandbox
        .run(&["fav", "default", "--clear"])
        .success()
        .stdout("Cleared the default favorite: subway alone prints the help.\n")
        .stderr("");
    assert_eq!(config(), without);
    sandbox
        .run(&["fav", "default", "--clear"])
        .success()
        .stdout("There's no default favorite to clear.\n")
        .stderr("");
    for args in [
        &["fav", "default"][..],
        &["fav", "default", "home", "--clear"],
    ] {
        sandbox.run(args).code(2).stdout("");
    }
    assert_eq!(config(), without);
}

/// CLI-17, CLI-3: removing the default favorite clears the default too, with a note,
/// so `subway` alone prints the help again; removing another favorite keeps it.
#[test]
fn fav_rm_clears_the_default() {
    let sandbox = Sandbox::new();
    sandbox.run(&["fav", "add", "home", "bedford av"]).success();
    sandbox.run(&["fav", "add", "work", "union sq"]).success();
    sandbox.run(&["fav", "default", "home"]).success();
    sandbox
        .run(&["fav", "rm", "work"])
        .success()
        .stdout("Removed work.\n")
        .stderr("");
    sandbox
        .run(&["fav", "list"])
        .success()
        .stdout(contains("\nhome (default)  Bedford Av  all"));
    sandbox
        .run(&["fav", "rm", "HOME"])
        .success()
        .stdout("Removed home.\n")
        .stderr(
            "Note: the favorite \"home\" was the default, so there's no default now; make\n\
             another one the default with subway fav default <name>.\n",
        );
    let config = std::fs::read_to_string(sandbox.config_path()).unwrap();
    assert!(!config.contains("default ="), "{config}");
    assert!(!config.contains("\n[settings]\n"), "{config}");
    sandbox
        .run(&[])
        .code(2)
        .stdout(contains("Usage: subway [STATION]..."));
}

/// CLI-18: `fav list` marks the default favorite, as text and in the JSON, where
/// every favorite says whether it's the default.
#[test]
fn fav_list_marks_the_default() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[settings]\ndefault = \"Work\"\n\n[favorites.home]\nstation = \"L08\"\n\
         name = \"Bedford Av\"\n\n\
         [favorites.work]\nstation = \"R20\"\nname = \"14 St-Union Sq\"\n",
    );
    let expected = format!(
        "\
Name            Station         Lines  Direction
home            Bedford Av      all    both
work (default)  14 St-Union Sq  all    both
{}
",
        sandbox.config_path().display()
    );
    sandbox
        .run(&["fav", "list"])
        .success()
        .stdout(expected)
        .stderr("");
    let run = sandbox
        .run(&["fav", "list", "--json"])
        .success()
        .stderr("")
        .get_output()
        .clone();
    let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
    let defaults: Vec<(&str, bool)> = json["favorites"]
        .as_array()
        .unwrap()
        .iter()
        .map(|favorite| {
            (
                favorite["name"].as_str().unwrap(),
                favorite["default"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(defaults, [("home", false), ("work", true)]);
}

/// CLI-3, OUT-5: a default that names no favorite, as one written by hand or left
/// after its favorite was removed by hand, can't be shown: `subway` alone says so and
/// how to fix it, exiting 1, and `fav list` notes it, in the JSON too, marking no
/// favorite; with no favorites at all, both say to save one first.
#[test]
fn default_favorite_gone() {
    let sandbox = Sandbox::new();
    sandbox.write_config("[settings]\ndefault = \"gone\"\n\n[favorites.home]\nstation = \"L08\"\n");
    let error = "The default favorite \"gone\" isn't one of your favorites. Make another one the\n\
                 default with `subway fav default <name>`, or clear it with `subway fav default\n\
                 --clear`.\n";
    for args in [&[][..], &["-w"], &["--json"]] {
        sandbox.run(args).code(1).stdout("").stderr(error);
    }
    let note = "the default favorite \"gone\" isn't one of your favorites. Make another one the \
                default with subway fav default <name>, or clear it with subway fav default \
                --clear.";
    let run = sandbox.run(&["fav", "list"]).success().get_output().clone();
    assert!(!text(&run.stdout).contains("(default)"));
    assert_eq!(
        text(&run.stderr).replace('\n', " "),
        format!("Note: {note} ")
    );
    let run = sandbox
        .run(&["fav", "list", "--json"])
        .success()
        .get_output()
        .clone();
    let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
    assert_eq!(json["warnings"]["notes"], serde_json::json!([note]));
    assert_eq!(json["favorites"][0]["default"], false);
    // Clearing it brings the help back.
    sandbox.run(&["fav", "default", "--clear"]).success();
    sandbox.run(&[]).code(2).stdout(contains("Usage:"));

    // With no favorites at all, the error and the note say to save one first, or
    // clear the default.
    sandbox.write_config("[settings]\ndefault = \"gone\"\n");
    sandbox.run(&[]).code(1).stdout("").stderr(
        "The default favorite \"gone\" isn't one of your favorites, and there are none yet.\n\
         Save one with `subway fav add <name> <station>`, then make it the default with\n\
         `subway fav default <name>`, or clear the default with `subway fav default\n\
         --clear`.\n",
    );
    // With some that are skipped, it doesn't say there are none.
    sandbox.write_config("[settings]\ndefault = \"gone\"\n\n[favorites.home]\nstations = []\n");
    sandbox.run(&[]).code(1).stdout("").stderr(
        "The default favorite \"gone\" isn't one of your favorites, and those in the config\n\
         file are skipped (`subway fav list` says why). Fix one, then make it the default\n\
         with `subway fav default <name>`, or clear the default with `subway fav default\n\
         --clear`.\n",
    );
    sandbox.write_config("[settings]\ndefault = \"gone\"\n");
    let note = "the default favorite \"gone\" isn't one of your favorites; clear it with \
                subway fav default --clear, or make one the default with subway fav default \
                <name> once you've added it.";
    let run = sandbox
        .run(&["fav", "list"])
        .success()
        .stdout("No favorites yet. Add one with subway fav add home bedford av.\n")
        .get_output()
        .clone();
    assert_eq!(
        text(&run.stderr).replace('\n', " "),
        format!("Note: {note} ")
    );
    let run = sandbox
        .run(&["fav", "list", "--json"])
        .success()
        .get_output()
        .clone();
    let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
    assert_eq!(json["warnings"]["notes"], serde_json::json!([note]));
    assert_eq!(json["favorites"], serde_json::json!([]));
}

/// CLI-3, CFG-2, OUT-5: where the default names no favorite and every favorite in the
/// file is skipped, `fav list` gives the note about each skipped one, then says to fix
/// one, then make it the default, or to clear the default, as `subway` alone does, in
/// the JSON too. A working favorite beside a skipped one gets the note it would get
/// alone.
#[test]
fn default_favorite_gone_with_only_skipped_favorites() {
    let sandbox = Sandbox::new();
    sandbox.write_config("[settings]\ndefault = \"gone\"\n\n[favorites.home]\nstations = []\n");
    let skipped = "Favorite \"home\" has no station in stations, so it's skipped. Fix the \
                   favorite in the config file above, or save it again with subway fav add.";
    let note = "the default favorite \"gone\" isn't one of your favorites, and those in the \
                config file are skipped. Fix one, then make it the default with subway fav \
                default <name>, or clear the default with subway fav default --clear.";
    let run = sandbox
        .run(&["fav", "list"])
        .success()
        .stdout(format!(
            "No favorites to list; see the notes below.\n{}\n",
            sandbox.config_path().display()
        ))
        .get_output()
        .clone();
    assert_eq!(
        text(&run.stderr).replace('\n', " "),
        format!("Note: {skipped} Note: {note} ")
    );
    let run = sandbox
        .run(&["fav", "list", "--json"])
        .success()
        .get_output()
        .clone();
    let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
    assert_eq!(json["warnings"]["notes"][1], note);
    assert_eq!(json["favorites"], serde_json::json!([]));

    sandbox.write_config(
        "[settings]\ndefault = \"gone\"\n\n[favorites.home]\nstations = []\n\n\
         [favorites.work]\nstation = \"L08\"\n",
    );
    let note = "the default favorite \"gone\" isn't one of your favorites. Make another one the \
                default with subway fav default <name>, or clear it with subway fav default \
                --clear.";
    let run = sandbox.run(&["fav", "list"]).success().get_output().clone();
    assert_eq!(
        text(&run.stderr).replace('\n', " "),
        format!("Note: {skipped} Note: {note} ")
    );
    let run = sandbox
        .run(&["fav", "list", "--json"])
        .success()
        .get_output()
        .clone();
    let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
    assert_eq!(json["warnings"]["notes"][1], note);
    assert_eq!(json["favorites"][0]["default"], false);
}

/// CLI-18, CFG-2: where every favorite is skipped, `fav list` says there are none to
/// list and points to the notes below, as many as there are: one for a favorite
/// skipped, and one more for a default that names none of the favorites.
#[test]
fn fav_list_counts_the_notes_when_all_are_skipped() {
    let sandbox = Sandbox::new();
    let path = sandbox.config_path().display().to_string();
    for (config, listed, notes) in [
        ("[favorites.home]\nstations = []\n", "note", 1),
        (
            "[settings]\ndefault = \"gone\"\n\n[favorites.home]\nstations = []\n",
            "notes",
            2,
        ),
    ] {
        sandbox.write_config(config);
        let run = sandbox.run(&["fav", "list"]).success().stdout(format!(
            "No favorites to list; see the {listed} below.\n{path}\n"
        ));
        assert_eq!(
            String::from_utf8_lossy(&run.get_output().stderr)
                .matches("Note: ")
                .count(),
            notes,
            "{config}"
        );
    }
}

/// CLI-3, CLI-17, CFG-2, OUT-5: a default favorite that's skipped, as its `stations` has
/// no station or its `station` isn't text, can't be shown: `subway` alone gives the
/// note that says why, as its name does, then says so, exiting 1. `fav default` and
/// `fav rm` with its name give the note too, and leave the file as it was, `fav rm`
/// saying to delete it there, and `fav list` and its JSON note both why it's skipped and that it's the default, with or
/// without other favorites. Fixing it as the note says brings its board back.
#[cfg(feature = "test-hooks")]
#[test]
fn default_favorite_skipped() {
    for (entry, has) in [
        ("stations = []", "no station in stations"),
        (
            "station = 5",
            "station = 5, which isn't a station's name or stop ID in quotes",
        ),
    ] {
        let note = |path: &str| {
            format!(
                "Favorite \"Home\" has {has}, so it's skipped. Fix the favorite in the config \
                 file{path}, or save it again with subway fav add."
            )
        };
        let elsewhere = note(" (subway fav list shows where)");
        let default = "the default favorite \"home\" is skipped, so subway alone can't show \
                       it. Fix it, or clear the default with subway fav default --clear.";
        for (others, listed) in [
            // Two notes: why it's skipped, and that it's the default.
            (
                "",
                "No favorites to list; see the notes below.\n".to_owned(),
            ),
            (
                "\n[favorites.work]\nstation = \"635\"\n",
                "Name  Station  Lines  Direction\nwork  635      all    both\n".to_owned(),
            ),
        ] {
            let sandbox = Sandbox::new();
            let config =
                format!("[settings]\ndefault = \"home\"\n\n[favorites.Home]\n{entry}\n{others}");
            sandbox.write_config(&config);
            for args in [&[][..], &["-w"], &["--json"]] {
                let run = sandbox.run(args).code(1).stdout("");
                assert_eq!(
                    joined_stderr(run.get_output()),
                    format!(
                        "Note: {elsewhere} The default favorite \"home\" can't be shown until \
                         it's fixed (see the note above). Name a station, as in `subway union \
                         sq -w`, or fix the favorite. "
                    )
                );
            }
            let unusable = "can't be used until it's fixed (see the note above).";
            let kept = "can't be removed while it's skipped (see the note above); delete it \
                        from the config file.";
            for (args, error) in [
                (&["fav", "default", "home"][..], unusable),
                (&["fav", "rm", "home"], kept),
                (&["fav", "rm", "home", "--station", "L08"], unusable),
            ] {
                let run = sandbox.run(args).code(1).stdout("");
                assert_eq!(
                    joined_stderr(run.get_output()),
                    format!("Note: {elsewhere} The favorite \"home\" {error} ")
                );
            }
            assert_eq!(
                std::fs::read_to_string(sandbox.config_path()).unwrap(),
                config
            );
            let path = sandbox.config_path().display().to_string();
            let run = sandbox
                .run(&["fav", "list"])
                .success()
                .stdout(format!("{listed}{path}\n"));
            assert_eq!(
                joined_stderr(run.get_output()),
                format!("Note: {} Note: {default} ", note(" above"))
            );
            let run = sandbox.run(&["fav", "list", "--json"]).success();
            assert_eq!(
                json_notes(run.get_output()),
                serde_json::json!([note(" (its path is in the JSON's config_file)"), default])
            );

            sandbox.run(&["fav", "add", "home", "L08"]).success();
            sandbox
                .run(&["--no-alerts"])
                .success()
                .stdout(contains("Bedford Av"))
                .stderr("");
        }
    }
}

/// CLI-3, CFG-2: an entry with no `station` or `stations` at all, as with a slip in the
/// key, is skipped without a word, as it may be a later release's, unless it's the
/// default favorite: then `subway` alone, `fav default` with its name and `fav list` say
/// that it has no station, or for one that isn't a table, what it is instead, rather
/// than that there's no such favorite. A favorite that works and has the default's name
/// is the default, whatever else has it.
#[cfg(feature = "test-hooks")]
#[test]
fn default_favorite_without_a_station() {
    for (entry, problem) in [
        ("[favorites.Home]\nStation = \"L08\"\n", "has no station"),
        ("[favorites.Home]\nlines = [\"L\"]\n", "has no station"),
        (
            "[favorites]\nHome = \"L08\"\n",
            "is \"L08\", which isn't a table with a station",
        ),
    ] {
        let sandbox = Sandbox::new();
        sandbox.write_config(entry);
        sandbox
            .run(&["fav", "list"])
            .success()
            .stdout(contains("No favorites yet."))
            .stderr("");
        sandbox
            .run(&["fav", "default", "home"])
            .code(1)
            .stderr("No favorite named home.\n");

        sandbox.write_config(&format!("{entry}\n[settings]\ndefault = \"home\"\n"));
        let note = |path: &str| {
            format!(
                "Note: Favorite \"Home\" {problem}, so it's skipped. Fix the favorite in the \
                 config file{path}, or save it again with subway fav add. "
            )
        };
        let elsewhere = note(" (subway fav list shows where)");
        for (args, error) in [
            (
                &[][..],
                "The default favorite \"home\" can't be shown until",
            ),
            (
                &["fav", "default", "home"],
                "The favorite \"home\" can't be used until",
            ),
        ] {
            let run = sandbox.run(args).code(1).stdout("");
            let stderr = joined_stderr(run.get_output());
            assert!(
                stderr.starts_with(&format!("{elsewhere}{error}")),
                "{args:?}: {stderr}"
            );
        }
        let list = sandbox.run(&["fav", "list"]).success();
        let stderr = joined_stderr(list.get_output());
        assert!(
            stderr.starts_with(&format!(
                "{}Note: the default favorite \"home\" is skipped,",
                note(" above")
            )),
            "{stderr}"
        );
    }

    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[settings]\ndefault = \"home\"\n\n[favorites.Home]\nlines = [\"L\"]\n\n\
         [favorites.home]\nstation = \"L08\"\n\n[favorites.gym]\nlines = [\"G\"]\n",
    );
    for args in [&["--no-alerts"][..], &["fav", "list"]] {
        sandbox.run(args).success().stderr("");
    }
}

/// CFG-2, CFG-4: a line break in the name of a favorite written by hand can't pass for a
/// note of its own: every note that shows the name shows it as a space, in the JSON too.
#[test]
fn line_breaks_in_names_dont_split_notes() {
    let sandbox = Sandbox::new();
    let fake = "\\nNote: fake\\u2028";
    sandbox.write_config(&format!(
        "[settings]\ndefault = \"gone{fake}\"\n\n[favorites.\"empty{fake}\"]\nstations = []\n\n\
         [favorites.\"lines{fake}\"]\nstation = \"L08\"\nlines = [\"ZZ\"]\n\n\
         [favorites.\"\\nsearch\"]\nstation = \"L08\"\nwalk = 90\n\n\
         [favorites.\"L08\\n\"]\nstation = \"L08\"\n"
    ));
    let list = sandbox.run(&["fav", "list"]).success();
    let stderr = text(&list.get_output().stderr);
    assert_eq!(
        stderr
            .lines()
            .filter(|line| line.starts_with("Note:"))
            .count(),
        5,
        "{stderr}"
    );
    let list = sandbox.run(&["fav", "list", "--json"]).success();
    let json: serde_json::Value =
        serde_json::from_str(&json_line(&list.get_output().stdout)).unwrap();
    let notes: Vec<String> = serde_json::from_value(json["warnings"]["notes"].clone()).unwrap();
    assert_eq!(notes.len(), 5, "{notes:?}");
    assert!(
        notes.iter().all(|note| !note.contains(['\n', '\u{2028}'])),
        "{notes:?}"
    );
}

/// CFG-2, CLI-11: a note that shows a value of the config file shows 60 characters of it
/// at most, `…` included, so a huge one doesn't bury what the note says: a `station`,
/// `direction` and `walk` that can't be read, a line that doesn't exist, a default
/// favorite that isn't a table, and a setting, with its key. One in quotes keeps the
/// closing one, and a value of 60 is whole.
#[test]
fn long_values_in_notes_are_cut() {
    let sandbox = Sandbox::new();
    let long = "x".repeat(10_000);
    let in_quotes = format!("\"{}…\"", "x".repeat(57));
    sandbox.write_config(&format!(
        "[favorites.a]\nstation = [\"{long}\"]\n\n\
         [favorites.b]\nstation = {{ x = \"{long}\" }}\n\n\
         [favorites.c]\nstation = \"L08\"\nlines = [\"{long}\"]\ndirection = \"{long}\"\n\
         walk = \"{long}\"\n\n\
         [favorites.d]\nstation = \"L08\"\ndirection = \"{}\"\n",
        "y".repeat(58)
    ));
    let list = sandbox.run(&["fav", "list", "--json"]).success();
    let json: serde_json::Value =
        serde_json::from_str(&json_line(&list.get_output().stdout)).unwrap();
    let notes: Vec<String> = serde_json::from_value(json["warnings"]["notes"].clone()).unwrap();
    let starts = [
        format!("Favorite \"c\" names {}…, which isn't", "X".repeat(59)),
        format!("Favorite \"c\" has direction = {in_quotes}, which isn't"),
        format!("Favorite \"c\" has walk = {in_quotes}, which isn't"),
        format!(
            "Favorite \"d\" has direction = \"{}\", which isn't",
            "y".repeat(58)
        ),
        format!(
            "Favorite \"a\" has station = [\"{}…, which is a list",
            "x".repeat(57)
        ),
        format!(
            "Favorite \"b\" has station = {{ x = \"{}…, which isn't",
            "x".repeat(52)
        ),
    ];
    assert_eq!(notes.len(), starts.len(), "{notes:?}");
    for (note, start) in notes.iter().zip(&starts) {
        assert!(note.starts_with(start), "{start}: {note}");
    }

    for (settings, start) in [
        (
            format!("[settings]\nwindow = \"{long}\"\n"),
            format!("Note: the setting window = {in_quotes} isn't"),
        ),
        (
            format!("[settings]\ncolor = \"{long}\"\n"),
            format!("Note: the setting color = {in_quotes} isn't"),
        ),
        (
            format!("[settings]\n{long} = 1\n"),
            format!("Note: the setting {}… = 1 isn't", "x".repeat(59)),
        ),
        (
            format!("[settings]\n\"{long} \" = 1\n"),
            format!("Note: the setting {in_quotes} = 1 isn't"),
        ),
        (
            format!("[settings]\ndefault = \"xyzzy\"\n\n[favorites]\nxyzzy = \"{long}\"\n"),
            format!("Note: Favorite \"xyzzy\" is {in_quotes}, which isn't"),
        ),
        (
            format!("settings = \"{long}\"\n"),
            format!("Note: settings = {in_quotes} isn't"),
        ),
    ] {
        sandbox.write_config(&settings);
        let run = sandbox.run(&["xyzzy"]).code(1);
        let stderr = words(&text(&run.get_output().stderr)).join(" ");
        assert!(stderr.starts_with(&start), "{start}: {stderr}");
    }
}

/// CFG-2: where several skipped favorites have a name, in other cases, every command
/// that's given it says of the same one why it's skipped.
#[cfg(feature = "test-hooks")]
#[test]
fn skipped_favorites_with_the_same_name() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[settings]\ndefault = \"home\"\n\n[favorites.HOME]\nstation = 5\n\n\
         [favorites.Home]\nstations = []\n",
    );
    for args in [
        &[][..],
        &["home"],
        &["fav", "default", "home"],
        &["fav", "rm", "home"],
        &["fav", "rm", "home", "--station", "L08"],
    ] {
        let run = sandbox.run(args).code(1).stdout("");
        let stderr = joined_stderr(run.get_output());
        assert!(
            stderr.starts_with("Note: Favorite \"Home\" has no station in stations,"),
            "{args:?}: {stderr}"
        );
        assert_eq!(stderr.matches("Note:").count(), 1, "{args:?}: {stderr}");
    }
}

/// CLI-3, CFG-4, OUT-5: a default favorite hidden by a command, as one written by
/// hand can be, can't be shown: after the note about the hidden favorite, `subway`
/// alone says so and how to fix it, exiting 1. `fav default` won't make such a
/// favorite the default.
#[test]
fn default_favorite_hidden_by_a_command() {
    let sandbox = Sandbox::new();
    let text = "[settings]\ndefault = \"Search\"\n\n[favorites.search]\nstation = \"L08\"\n";
    sandbox.write_config(text);
    let note = format!(
        "Note: the favorite \"search\" is hidden by the command \"subway search\"; rename it \
         in {}.\n",
        sandbox.config_path().display()
    );
    let error = "The default favorite \"search\" is hidden by the command `subway search`. Rename\n\
                 it as the note above says, then make it the default again with `subway fav\n\
                 default <name>`.\n";
    for args in [&[][..], &["-l", "L"]] {
        sandbox
            .run(args)
            .code(1)
            .stdout("")
            .stderr(format!("{note}{error}"));
    }
    sandbox.write_config("[favorites.search]\nstation = \"L08\"\n");
    sandbox
        .run(&["fav", "default", "SEARCH"])
        .code(1)
        .stdout("")
        .stderr(
            "The favorite \"search\" is hidden by the command `subway search`, so it can't be\n\
             the default. Rename it in the config file (`subway fav list` shows where) first.\n",
        );
    let config = std::fs::read_to_string(sandbox.config_path()).unwrap();
    assert_eq!(config, "[favorites.search]\nstation = \"L08\"\n");
}

/// CLI-3, CFG-4, OUT-5: a default favorite named like a stop ID can't be shown, since
/// `subway` alone shows it as if its name had been typed, and a typed stop ID is its
/// station: after the note about the hidden favorite, `subway` alone says so, exiting
/// 1, rather than show Bedford Av. `fav default` won't make such a favorite the
/// default.
#[test]
fn default_favorite_hidden_by_a_stop_id() {
    let sandbox = Sandbox::new();
    sandbox.write_config("[settings]\ndefault = \"l08\"\n\n[favorites.L08]\nstation = \"635\"\n");
    let note = format!(
        "Note: the favorite \"L08\" is hidden by the stop ID L08, which always means its \
         station, Bedford Av, so the favorite can't be shown by that name; rename it in {}.\n",
        sandbox.config_path().display()
    );
    let error = "The default favorite \"l08\" is hidden by the stop ID L08, which always means its\n\
                 station, Bedford Av. Rename it as the note above says, then make it the default\n\
                 again with `subway fav default <name>`.\n";
    for args in [&[][..], &["-l", "L"]] {
        sandbox
            .run(args)
            .code(1)
            .stdout("")
            .stderr(format!("{note}{error}"));
    }
    let text = "[favorites.L08]\nstation = \"635\"\n";
    sandbox.write_config(text);
    sandbox
        .run(&["fav", "default", "l08"])
        .code(1)
        .stdout("")
        .stderr(
            "The favorite \"l08\" is hidden by the stop ID L08, which always means its station,\n\
             Bedford Av, so it can't be the default. Rename it in the config file (`subway\n\
             fav list` shows where) first.\n",
        );
    assert_eq!(
        std::fs::read_to_string(sandbox.config_path()).unwrap(),
        text
    );
}

/// CLI-3, CLI-11: a `default` that isn't a string is left out like any setting, with
/// a note naming it, and then there's no default: options alone, or `subway` alone,
/// which goes to `show` since the file names a default, exit 2 after the note.
/// `fav default --clear` clears it all the same, so `subway` alone prints the help.
#[test]
fn default_read_leniently() {
    let sandbox = Sandbox::new();
    sandbox.write_config("[settings]\ndefault = 3\n\n[favorites.home]\nstation = \"L08\"\n");
    let expected = format!(
        "Note: the setting default = 3 isn't a favorite's name in quotes, so there's no \
         default favorite; fix it in {}.\n\
         No station given, and there's no default favorite to show. Name a station, as \
         in\n`subway union sq -w`, or make a favorite the default with `subway fav \
         default\n<name>`.\n",
        sandbox.config_path().display()
    );
    for args in [&[][..], &["-d", "up"]] {
        sandbox
            .run(args)
            .code(2)
            .stdout("")
            .stderr(expected.clone());
    }
    // `fav list` doesn't use the settings, so it says nothing about them.
    sandbox.run(&["fav", "list"]).success().stderr("");
    // Clearing it brings the help back.
    sandbox
        .run(&["fav", "default", "--clear"])
        .success()
        .stdout("Cleared the default favorite: subway alone prints the help.\n")
        .stderr("");
    let config = std::fs::read_to_string(sandbox.config_path()).unwrap();
    assert!(!config.contains("default ="), "{config}");
    sandbox
        .run(&[])
        .code(2)
        .stdout(contains("Usage: subway [STATION]..."))
        .stderr("");
}

/// CLI-3, CFG-5: `fav default` and `fav default --clear` rewrite the config file as
/// `fav add` does, keeping the rest of `[settings]`, settings that are left out
/// included, and tables `subway` doesn't know, but not comments.
#[test]
fn fav_default_keeps_other_tables() {
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "# my settings\n[settings]\nwindow = 20 # minutes\nwindw = 5\nalerts = false\n\n\
         [favorites.home]\nstation = \"L08\"\n\n[later.release]\nlist = [1, 'two']\n",
    );
    let expected = |default: &str| {
        format!(
            "# subway's config file: favorites and [settings]. Edit freely, but\n\
             # `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\n\
             [later.release]\nlist = [1, \"two\"]\n\n\
             [settings]\nalerts = false\n{default}window = 20\nwindw = 5\n\n\
             [favorites.\"home\"]\nstation = \"L08\"\n"
        )
    };
    let config = || {
        std::fs::read_to_string(sandbox.config_path())
            .unwrap()
            .replace("\r\n", "\n")
    };
    sandbox
        .run(&["fav", "default", "home"])
        .success()
        .stderr("");
    assert_eq!(config(), expected("default = \"home\"\n"));
    sandbox
        .run(&["fav", "default", "--clear"])
        .success()
        .stderr("");
    assert_eq!(config(), expected(""));
}

/// CFG-5, OUT-5: where `settings` isn't a table, `fav default` has nowhere to save
/// the default, so it leaves the file as it was and says so, exiting 1.
#[test]
fn fav_default_where_settings_isnt_a_table() {
    let sandbox = Sandbox::new();
    let text = "settings = 3\n\n[favorites.home]\nstation = \"L08\"\n";
    sandbox.write_config(text);
    sandbox
        .run(&["fav", "default", "home"])
        .code(1)
        .stdout("")
        .stderr(format!(
            "Couldn't make home the default: settings in {} isn't a table of settings, so the \
             file is left as it was. Make settings a table, with default = \"home\" in it, by \
             hand instead.\n",
            sandbox.config_path().display()
        ));
    assert_eq!(
        std::fs::read_to_string(sandbox.config_path()).unwrap(),
        text
    );
}

/// CLI-11, CLI-8: the config file's `[settings]` set the defaults of `--window` and of
/// the alerts under the board, and an option on the command line wins over its
/// setting, for a station and for a favorite, whose lines and direction apply as
/// usual. Each run shows what the same command, with the options that the settings
/// and the favorite stand for, shows without a config file. `--interval`'s setting
/// is checked in `show`'s unit tests, since watching takes at least 10 seconds a
/// board.
#[cfg(feature = "test-hooks")]
#[test]
fn settings_precedence() {
    let fixtures = l_delay();
    let clean = fixtures.sandbox();
    let sandbox = fixtures.sandbox();
    sandbox.write_config(
        "[settings]\nwindow = 5\nalerts = false\n\n\
         [favorites.home]\nstation = \"L08\"\nlines = [\"L\"]\ndirection = \"N\"\n",
    );
    let stdout = |sandbox: &Sandbox, args: &[&str]| {
        text(&sandbox.run(args).success().stderr("").get_output().stdout)
    };
    // The settings make a difference.
    assert_ne!(
        stdout(&sandbox, &["bedford av"]),
        stdout(&clean, &["bedford av"])
    );
    for (args, same_as) in [
        (
            &["bedford av"][..],
            &["bedford av", "--window", "5", "--no-alerts"][..],
        ),
        (
            &["bedford av", "--window", "10"],
            &["bedford av", "--window", "10", "--no-alerts"],
        ),
        (
            &["bedford av", "--alerts"],
            &["bedford av", "--window", "5"],
        ),
        (
            &["bedford av", "--no-alerts", "--alerts", "--window", "10"],
            &["bedford av", "--window", "10"],
        ),
        (
            &["home"],
            &[
                "bedford av",
                "-l",
                "L",
                "-d",
                "up",
                "--window",
                "5",
                "--no-alerts",
            ],
        ),
        (
            &["home", "-d", "both", "--window", "10", "--alerts"],
            &["bedford av", "-l", "L", "--window", "10"],
        ),
        (
            &["home", "--json"],
            &[
                "bedford av",
                "-l",
                "L",
                "-d",
                "up",
                "--window",
                "5",
                "--no-alerts",
                "--json",
            ],
        ),
    ] {
        assert_eq!(stdout(&sandbox, args), stdout(&clean, same_as), "{args:?}");
    }
}

/// CLI-11, CFG-2: a setting that isn't one, has the wrong type or is out of range is
/// left out, after a note on stderr naming it, on a line of its own so the path can
/// be copied whole, and the built-in default applies; the other settings still do.
/// The JSON has the notes too. `subway alerts` and `subway fav list`, which don't use
/// the settings, say nothing about them.
#[cfg(feature = "test-hooks")]
#[test]
fn settings_read_leniently() {
    let clean = Sandbox::new();
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[settings]\nwindow = 200\ninterval = \"15\"\nalerts = false\ncolour = \"none\"\n",
    );
    let path = sandbox.config_path().display().to_string();
    let notes = [
        format!(
            "the setting colour = \"none\" isn't one of subway's settings (window, interval, \
             alerts and default), so it's ignored; fix it in {path}."
        ),
        format!(
            "the setting interval = \"15\" isn't a whole number of seconds, 10 or more, so \
             the default, 30, applies; fix it in {path}."
        ),
        format!(
            "the setting window = 200 isn't a whole number of minutes from 1 to 90, so the \
             default, 30, applies; fix it in {path}."
        ),
    ];
    let stderr = format!("Note: {}\n", notes.join("\nNote: "));
    let expected = clean
        .run(&["bedford av", "--no-alerts"])
        .success()
        .get_output()
        .stdout
        .clone();
    sandbox
        .run(&["bedford av"])
        .success()
        .stdout(expected.clone())
        .stderr(stderr.clone());

    let run = sandbox
        .run(&["bedford av", "--json"])
        .success()
        .stderr(stderr)
        .get_output()
        .clone();
    let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
    assert_eq!(json["warnings"]["notes"], serde_json::json!(notes));
    assert_eq!(json["alerts"], serde_json::Value::Null);

    for args in [&["alerts", "bedford av"][..], &["fav", "list"]] {
        sandbox.run(args).success().stderr("");
    }

    sandbox.write_config("settings = 20\n");
    sandbox
        .run(&["bedford av", "--no-alerts"])
        .success()
        .stdout(expected)
        .stderr(format!(
            "Note: settings = 20 isn't a table of settings, so the defaults apply; fix it in \
             {path}.\n"
        ));
}

/// ALR-6, BRD-8: with `-l`, only alerts on those lines show.
#[cfg(feature = "test-hooks")]
#[test]
fn alert_filtered_by_lines() {
    l_delay()
        .sandbox()
        .run(&["union sq", "-l", "4"])
        .success()
        .stdout(contains("fix a signal").not());
}

/// ALR-8, BRD-7: when the alerts can't be loaded, the board still shows the trains,
/// and says why the alerts are missing. The alerts fail through a missing
/// `alerts.json`, so the reason shown is `no connection` (OUT-6).
#[cfg(feature = "test-hooks")]
#[test]
fn alerts_down_still_shows_board() {
    let assert = Fixtures::feeds()
        .sandbox()
        .run(&["union sq"])
        .success()
        .stderr("");
    let board = text(&assert.get_output().stdout);
    assert!(board.starts_with("14 St-Union Sq "), "{board}");
    assert!(board.contains("   L   Canarsie-Rockaway Pkwy "), "{board}");
    assert!(
        board.ends_with("\n⚠ Couldn't load service alerts (no connection)\n"),
        "{board}"
    );
}

/// ARR-2, BRD-7, OUT-6: a feed that fails is named under the trains, with why; the
/// others still show.
#[cfg(feature = "test-hooks")]
#[test]
fn feed_failure() {
    let fixtures = l_delay();
    fixtures.write("gtfs-l.pb", "<html>busy</html>");
    let assert = fixtures
        .sandbox()
        .run(&["union sq", "--no-alerts"])
        .success()
        .stderr("");
    let board = text(&assert.get_output().stdout);
    assert!(board.contains("Woodlawn"), "{board}");
    assert!(!board.contains("Canarsie"), "{board}");
    assert!(
        board.ends_with("\n⚠ Couldn't load L (bad data)\n"),
        "{board}"
    );
}

/// ARR-2, BRD-11, OUT-5, OUT-6: when no feed loads, there's no board: a message on
/// stderr saying why, and exit 1. Watch mode stops the same way when no feed has
/// loaded yet.
#[cfg(feature = "test-hooks")]
#[test]
fn every_feed_fails() {
    let fixtures = l_delay();
    for name in ["gtfs.pb", "gtfs-l.pb", "gtfs-nqrw.pb"] {
        fixtures.write(name, "not a feed");
    }
    let sandbox = fixtures.sandbox();
    for args in [&["union sq"][..], &["union sq", "--watch"]] {
        sandbox
            .run(args)
            .code(1)
            .stdout("")
            .stderr("Couldn't load the MTA's realtime feeds (bad data).\n");
    }
}

/// ARR-2, OUT-5, OUT-6: feeds that fail for different reasons give each reason once.
/// A feed file that can't be read, here a directory, fails as `request failed`.
#[cfg(feature = "test-hooks")]
#[test]
fn every_feed_fails_for_different_reasons() {
    let fixtures = l_delay();
    std::fs::remove_file(fixtures.dir.path().join("gtfs.pb")).unwrap();
    std::fs::create_dir(fixtures.dir.path().join("gtfs.pb")).unwrap();
    for name in ["gtfs-l.pb", "gtfs-nqrw.pb"] {
        fixtures.write(name, "not a feed");
    }
    fixtures
        .sandbox()
        .run(&["union sq"])
        .code(1)
        .stdout("")
        .stderr("Couldn't load the MTA's realtime feeds (request failed, bad data).\n");
}

/// CLI-13, BRD-10, ALR-LINE: each form of `subway alerts` has its title, and shows
/// the alert in full, description included.
#[cfg(feature = "test-hooks")]
#[test]
fn alerts_command() {
    let fixtures = l_delay();
    let sandbox = fixtures.sandbox();
    for (args, title, heading) in [
        (
            &["alerts", "union", "sq"][..],
            "Alerts · 14 St-Union Sq",
            "Line-wide\n",
        ),
        (&["alerts", "-l", "L"], "Alerts · L", "Line-wide\n"),
        (&["alerts"], "Current disruptions", ""),
    ] {
        let expected = format!(
            "{title}\n\n{heading}⚠ Delays     L  trains are delayed while we fix a signal\n            Allow extra time.\n"
        );
        sandbox.run(args).success().stdout(expected).stderr("");
    }
}

/// CLI-13: a station's title names the lines and direction asked for.
#[cfg(feature = "test-hooks")]
#[test]
fn alerts_titles() {
    let fixtures = l_delay();
    let sandbox = fixtures.sandbox();
    for (args, title) in [
        (
            &["alerts", "union", "sq", "-l", "l", "-d", "down"][..],
            "Alerts · 14 St-Union Sq (L) ↓\n",
        ),
        (
            &["alerts", "union sq", "-d", "up"],
            "Alerts · 14 St-Union Sq ↑\n",
        ),
        (&["alerts", "-l", "4,5", "-l", "6"], "Alerts · 4 5 6\n"),
    ] {
        sandbox
            .run(args)
            .success()
            .stdout(predicate::str::starts_with(title));
    }
    sandbox
        .run(&["alerts", "-l", "4"])
        .success()
        .stdout("Alerts · 4\nNo current alerts.\n");
}

/// CLI-8, CLI-13, ALR-5: `subway alerts <favorite>` uses the favorite's direction
/// unless `-d` overrides it, as the board does.
#[cfg(feature = "test-hooks")]
#[test]
fn alerts_command_uses_favorite_direction() {
    let fixtures = Fixtures::with_alerts(&[alert(
        "Delays",
        "Uptown [L] trains are delayed",
        "",
        "L",
        Some(0),
    )]);
    let sandbox = fixtures.sandbox();
    sandbox
        .run(&["fav", "add", "work", "union", "sq", "-l", "L", "-d", "down"])
        .success();
    sandbox
        .run(&["alerts", "work"])
        .success()
        .stdout(contains("Uptown").not());
    sandbox
        .run(&["alerts", "work", "-d", "up"])
        .success()
        .stdout(contains("Uptown"));
    sandbox
        .run(&["work", "-d", "both"])
        .success()
        .stdout(contains("Uptown"));
}

/// CLI-13, BRD-10, CLI-11: the commands run on the saved alerts, which are real.
#[cfg(feature = "test-hooks")]
#[test]
fn alerts_command_on_real_snapshot() {
    for args in [
        &["alerts", "86", "st", "lex"][..],
        &["alerts"],
        &["86 st lex"],
    ] {
        subway(args).success().stderr("");
    }
}

/// CLI-14, OUT-5, OUT-6: when the alerts can't be loaded, `subway alerts` says why,
/// on stderr, and exits 1.
#[cfg(feature = "test-hooks")]
#[test]
fn alerts_unavailable() {
    let fixtures = Fixtures::feeds();
    let sandbox = fixtures.sandbox();
    sandbox
        .run(&["alerts"])
        .code(1)
        .stdout("")
        .stderr("Couldn't load service alerts (no connection). Try again in a moment.\n");
    fixtures.write("alerts.json", "<html>busy</html>");
    sandbox
        .run(&["alerts", "union sq"])
        .code(1)
        .stdout("")
        .stderr("Couldn't load service alerts (bad data). Try again in a moment.\n");
}

/// `subway` running in watch mode, with its output read as it comes.
#[cfg(feature = "test-hooks")]
struct Watching {
    /// The process.
    child: std::process::Child,
    /// The chunks of stdout, as they're read.
    chunks: std::sync::mpsc::Receiver<Vec<u8>>,
    /// Everything read from stdout so far.
    output: Vec<u8>,
}

#[cfg(feature = "test-hooks")]
impl Watching {
    /// Starts `subway` with `args` in `sandbox`, with stdout and stderr piped.
    fn start(sandbox: &Sandbox, args: &[&str]) -> Self {
        use std::io::Read as _;
        use std::process::Stdio;

        let mut child = sandbox
            .command(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdout = child.stdout.take().unwrap();
        let (sender, chunks) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            while let Ok(read @ 1..) = stdout.read(&mut buffer) {
                if sender.send(buffer[..read].to_vec()).is_err() {
                    break;
                }
            }
        });
        Watching {
            child,
            chunks,
            output: Vec::new(),
        }
    }

    /// Waits until stdout so far is at least `len` bytes long and ends with `end`, for
    /// at most a minute.
    fn wait_for(&mut self, len: usize, end: &str) {
        use std::time::{Duration, Instant};

        let deadline = Instant::now() + Duration::from_secs(60);
        while self.output.len() < len || !self.output.ends_with(end.as_bytes()) {
            let left = deadline.saturating_duration_since(Instant::now());
            let chunk = self
                .chunks
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("waiting for {end:?}, got {:?}", text(&self.output)));
            self.output.extend(chunk);
        }
    }

    /// Sends Ctrl-C (SIGINT), and returns the exit code, all of stdout, and stderr.
    #[cfg(unix)]
    fn interrupt(self) -> (Option<i32>, String, String) {
        let killed = std::process::Command::new("kill")
            .args(["-INT", &self.child.id().to_string()])
            .status()
            .unwrap();
        assert!(killed.success());
        self.end()
    }

    /// Kills the process, which works the same everywhere, and returns all of stdout
    /// and stderr.
    fn kill(mut self) -> (String, String) {
        self.child.kill().unwrap();
        let (_, stdout, stderr) = self.end();
        (stdout, stderr)
    }

    /// Waits for the process to end, and returns its exit code, all of stdout, and
    /// stderr.
    fn end(mut self) -> (Option<i32>, String, String) {
        use std::io::Read as _;

        let status = self.child.wait().unwrap();
        self.output.extend(self.chunks.iter().flatten());
        let mut stderr = String::new();
        self.child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        (status.code(), text(&self.output), stderr)
    }
}

/// BRD-11, OUT-5: watch mode draws the board until Ctrl-C, then exits 0 without a
/// message. Output that isn't a terminal gets each board in full, with no control
/// codes; within the 10-second interval, there's just the first.
#[cfg(all(unix, feature = "test-hooks"))]
#[test]
fn watch_until_ctrl_c() {
    let sandbox = Sandbox::new();
    let once = sandbox.run(&["bedford av"]).success();
    let board = text(&once.get_output().stdout);
    let mut watching = Watching::start(&sandbox, &["bedford av", "--watch", "--interval", "10"]);
    watching.wait_for(board.len(), "\n");
    let (code, output, stderr) = watching.interrupt();
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stderr, "");
    assert_eq!(output, board);
}

/// BRD-11, ARR-2: when no feed can be reached on a refresh, watch mode keeps going:
/// the next board is drawn from the last feeds that loaded, with a warning that the
/// feeds are being retried. The feeds fail here by being replaced with files that
/// aren't feeds after the first board. It runs everywhere, Windows included: the
/// process is killed once both boards are read, rather than interrupted.
#[cfg(feature = "test-hooks")]
#[test]
fn watch_survives_an_outage() {
    let fixtures = Fixtures::feeds();
    let sandbox = fixtures.sandbox();
    let args = ["bedford av", "--no-alerts", "--watch", "--interval", "10"];
    let once = sandbox.run(&args[..2]).success();
    let board = text(&once.get_output().stdout);
    let mut watching = Watching::start(&sandbox, &args);
    watching.wait_for(board.len(), "\n");
    for name in ["gtfs.pb", "gtfs-l.pb", "gtfs-nqrw.pb"] {
        fixtures.write(name, "not a feed");
    }
    let warning = "⚠ Couldn't reach the MTA's realtime feeds; retrying every 10 s\n";
    watching.wait_for(0, warning);
    let (output, stderr) = watching.kill();
    assert_eq!(stderr, "");
    assert_eq!(output, format!("{board}\n{board}{warning}"));
}

/// CLI-11, BRD-11: without `--interval`, watch mode refreshes as often as the config
/// file's `interval` setting says: here every 10 seconds rather than the default 30,
/// as the warning about the feeds says once they fail after the first board. The
/// process is killed once both boards are read.
#[cfg(feature = "test-hooks")]
#[test]
fn watch_interval_from_settings() {
    let fixtures = Fixtures::feeds();
    let sandbox = fixtures.sandbox();
    sandbox.write_config("[settings]\ninterval = 10\n");
    let args = ["bedford av", "--no-alerts", "--watch"];
    let once = sandbox.run(&args[..2]).success();
    let board = text(&once.get_output().stdout);
    let mut watching = Watching::start(&sandbox, &args);
    watching.wait_for(board.len(), "\n");
    for name in ["gtfs.pb", "gtfs-l.pb", "gtfs-nqrw.pb"] {
        fixtures.write(name, "not a feed");
    }
    watching.wait_for(board.len() + 1, " s\n");
    let (output, stderr) = watching.kill();
    assert_eq!(stderr, "");
    let warning = "⚠ Couldn't reach the MTA's realtime feeds; retrying every 10 s\n";
    assert_eq!(output, format!("{board}\n{board}{warning}"));
}

/// BRD-11: `--watch --json` to a pipe prints one JSON object per refresh, each on a
/// line of its own and the same as `--json` alone, and nothing else, until Ctrl-C,
/// which exits 0. Within the 10-second interval, there are two. On Windows the process
/// is killed instead.
#[cfg(feature = "test-hooks")]
#[test]
fn watch_json_lines() {
    let sandbox = Sandbox::new();
    let once = sandbox.run(&["bedford av", "--json"]).success();
    let line = text(&once.get_output().stdout);
    json_line(line.as_bytes());
    let args = ["bedford av", "--json", "--watch", "--interval", "10"];
    let mut watching = Watching::start(&sandbox, &args);
    watching.wait_for(2 * line.len(), "\n");
    #[cfg(unix)]
    let (output, stderr) = {
        let (code, output, stderr) = watching.interrupt();
        assert_eq!(code, Some(0), "{stderr}");
        (output, stderr)
    };
    #[cfg(not(unix))]
    let (output, stderr) = watching.kill();
    assert_eq!(stderr, "");
    assert_eq!(output, format!("{line}{line}"));
}

/// BRD-11, CFG-3: in watch mode, the note about a broken config file comes once, not
/// with every board, and the boards are as without a config file. The process is
/// killed once two boards are read, which works the same everywhere.
#[cfg(feature = "test-hooks")]
#[test]
fn watch_with_malformed_config() {
    let sandbox = Sandbox::new();
    let once = Sandbox::new().run(&["bedford av"]).success();
    let board = text(&once.get_output().stdout);
    sandbox.write_config(MALFORMED);
    let mut watching = Watching::start(&sandbox, &["bedford av", "--watch", "--interval", "10"]);
    watching.wait_for(2 * board.len() + 1, "\n");
    let (output, stderr) = watching.kill();
    assert_eq!(output, format!("{board}\n{board}"));
    assert_eq!(stderr, malformed_note(&sandbox, &["bedford av"]));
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
/// that takes one.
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
    subway(&["union", "sq", "--interval", "5"])
        .code(2)
        .stderr(contains("10 or more").and(contains("--interval")));
}

/// OUT-5: `--days` must be a whole number from 1 to 30, and goes with `--upcoming`;
/// anything else is a usage error, before any alerts are loaded.
#[test]
fn upcoming_usage_errors() {
    for days in ["0", "31", "1.5", "week"] {
        subway(&["alerts", "--upcoming", "--days", days])
            .code(2)
            .stdout("")
            .stderr(contains("from 1 to 30").and(contains("--days")));
    }
    subway(&["alerts", "-l", "L", "--days", "3"])
        .code(2)
        .stdout("")
        .stderr(contains("--upcoming"));
    subway(&["union", "sq", "--upcoming"]).code(2).stdout("");
}

/// The error for `-d` in `subway alerts` without a station, a favorite or `-l`, with
/// `example` as the command it suggests, wrapped to 80 columns.
fn direction_without_target(example: &str) -> String {
    let message = format!(
        "-d needs a station, a favorite or lines to narrow down to one direction, as in \
         `{example}`."
    );
    // Wrapped as the sink wraps it: words fill each line up to 80 columns.
    let mut wrapped = String::new();
    let mut line = String::new();
    for word in message.split(' ') {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > 80 {
            wrapped.push_str(&line);
            wrapped.push('\n');
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    wrapped.push_str(&line);
    wrapped.push('\n');
    wrapped
}

/// OUT-5: `-d` with one direction in `subway alerts` needs a station, a favorite or
/// `-l` to narrow down; without one, it's a usage error (exit 2), with `--upcoming`
/// and `--json` too, that says so on stderr, with nothing on stdout. The default
/// favorite doesn't count, since `subway alerts` doesn't use it: without a station,
/// the list is always the whole system's. Neither does `-l` with no line in it.
#[test]
fn alerts_direction_without_target() {
    let sandbox = Sandbox::new();
    sandbox
        .run(&["fav", "add", "work", "union", "sq", "-l", "L", "-d", "down"])
        .success();
    let with_default = Sandbox::new();
    with_default
        .run(&["fav", "add", "home", "bedford", "av", "-l", "L"])
        .success();
    with_default.run(&["fav", "default", "home"]).success();
    let cases: [(&[&str], &str); 9] = [
        (&["alerts", "-d", "up"], "subway alerts -l L -d up"),
        (&["alerts", "-d", "N"], "subway alerts -l L -d up"),
        (&["alerts", "-d", "Downtown"], "subway alerts -l L -d down"),
        (
            &["alerts", "-d", "down", "-l", ""],
            "subway alerts -l L -d down",
        ),
        (
            &["alerts", "--upcoming", "-d", "down"],
            "subway alerts --upcoming -l L -d down",
        ),
        (
            &["alerts", "-d", "up", "--upcoming"],
            "subway alerts --upcoming -l L -d up",
        ),
        (
            &["alerts", "--upcoming", "--days", "3", "-d", "s"],
            "subway alerts --upcoming -l L -d down",
        ),
        (
            &["alerts", "--direction", "north"],
            "subway alerts -l L -d up",
        ),
        (&["alerts", "-d=up"], "subway alerts -l L -d up"),
    ];
    for sandbox in [&sandbox, &with_default] {
        for (args, example) in cases {
            let expected = direction_without_target(example);
            sandbox
                .run(args)
                .code(2)
                .stdout("")
                .stderr(expected.clone());
            let with_json = [args, &["--json"]].concat();
            sandbox.run(&with_json).code(2).stdout("").stderr(expected);
        }
    }
}

/// OUT-5, CLI-13: `-d both` in `subway alerts` narrows nothing, so it's accepted
/// without a station, a favorite or `-l`, and lists what `subway alerts` lists without
/// it, with `--upcoming` and `--json` too, and with a default favorite, which
/// `subway alerts` doesn't use. `-d` with a station, a favorite or `-l` narrows to
/// one direction as before, with `--upcoming` and `--json` too. The usage error comes
/// before the alerts are loaded, so it's the same when they can't be.
#[cfg(feature = "test-hooks")]
#[test]
fn alerts_direction_with_and_without_target() {
    let fixtures = Fixtures::with_alerts(&[
        alert("Delays", "Uptown [L] trains are delayed", "", "L", Some(0)),
        alert(
            "Part Suspended",
            "Downtown [L] trains are suspended",
            "",
            "L",
            Some(1),
        ),
    ]);
    let sandbox = fixtures.sandbox();
    sandbox
        .run(&["fav", "add", "work", "union", "sq", "-l", "L", "-d", "down"])
        .success();
    sandbox.run(&["fav", "default", "work"]).success();

    // `-d both`, alone: the same as without `-d`.
    for args in [
        &["alerts"][..],
        &["alerts", "--json"],
        &["alerts", "--upcoming"],
        &["alerts", "--upcoming", "--json"],
        &["alerts", "--upcoming", "--days", "2"],
    ] {
        let without = sandbox.run(args).success().stderr("").get_output().clone();
        assert!(!without.stdout.is_empty(), "{args:?}");
        for both in ["both", "BOTH"] {
            let with_both = [args, &["-d", both]].concat();
            sandbox
                .run(&with_both)
                .success()
                .stderr("")
                .stdout(text(&without.stdout));
        }
    }
    let all = sandbox
        .run(&["alerts", "-d", "both"])
        .success()
        .get_output()
        .clone();
    assert!(text(&all.stdout).contains("Uptown"));
    assert!(text(&all.stdout).contains("Downtown"));

    // With a station, a favorite or lines, `-d` narrows to one direction.
    for (args, shown, hidden) in [
        (&["alerts", "-l", "L", "-d", "up"][..], "Uptown", "Downtown"),
        (&["alerts", "-l", "L", "-d", "down"], "Downtown", "Uptown"),
        (&["alerts", "union sq", "-d", "up"], "Uptown", "Downtown"),
        (
            &["alerts", "union sq", "-l", "L", "-d", "down"],
            "Downtown",
            "Uptown",
        ),
        (&["alerts", "work"], "Downtown", "Uptown"),
        (&["alerts", "work", "-d", "up"], "Uptown", "Downtown"),
    ] {
        sandbox
            .run(args)
            .success()
            .stderr("")
            .stdout(contains(shown).and(contains(hidden).not()));
    }
    for args in [
        &["alerts", "-l", "L", "-d", "up", "--json"][..],
        &["alerts", "union sq", "-d", "up", "--json"],
        &["alerts", "work", "-d", "up", "--json"],
        &["alerts", "--upcoming", "-l", "L", "-d", "up", "--json"],
        &["alerts", "union sq", "--upcoming", "-d", "up", "--json"],
        &["alerts", "work", "--upcoming", "-d", "up", "--json"],
    ] {
        let run = sandbox.run(args).success().stderr("").get_output().clone();
        let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
        assert_eq!(json["direction"], "N", "{args:?}");
    }
    for args in [
        &["alerts", "--upcoming", "-l", "L", "-d", "up"][..],
        &["alerts", "union sq", "--upcoming", "-d", "down"],
        &["alerts", "work", "--upcoming", "-d", "up"],
    ] {
        sandbox.run(args).success().stderr("");
    }

    // Alone, it's a usage error, even with a default favorite, and before the alerts
    // are loaded, so it's the same when they can't be.
    let expected = direction_without_target("subway alerts -l L -d up");
    sandbox
        .run(&["alerts", "-d", "up"])
        .code(2)
        .stdout("")
        .stderr(expected.clone());
    std::fs::remove_file(fixtures.dir.path().join("alerts.json")).unwrap();
    sandbox
        .run(&["alerts", "-d", "up", "--json"])
        .code(2)
        .stdout("")
        .stderr(expected);
    sandbox
        .run(&["alerts", "-d", "both"])
        .code(1)
        .stdout("")
        .stderr(contains("Couldn't load service alerts"));
}

/// Runs `subway` with the words of `command` as its arguments in `sandbox`, at
/// `columns` wide, and checks the exit code, stdout and stderr against the snapshot
/// `name`. The config file's path, which is in a temporary directory, is written
/// `<config path>`.
fn assert_run_snapshot(sandbox: &Sandbox, name: &str, command: &str, columns: usize) {
    let args: Vec<&str> = command.split_whitespace().collect();
    let output = sandbox
        .command(&args)
        .env("COLUMNS", columns.to_string())
        .output()
        .unwrap();
    let path = sandbox.config_path().display().to_string();
    let stream = |bytes: &[u8]| text(bytes).replace(&path, "<config path>");
    let run = format!(
        "exit: {}\n--- stdout ---\n{}--- stderr ---\n{}",
        output.status.code().unwrap(),
        stream(&output.stdout),
        stream(&output.stderr)
    );
    insta::with_settings!({
        description => format!("{} at {columns} columns", format!("subway {command}").trim_end()),
        omit_expression => true,
    }, {
        insta::assert_snapshot!(name, run);
    });
}

/// CLI-15, STN-7: search results, best match first, and their absence.
#[test]
fn search_snapshots() {
    let sandbox = Sandbox::new();
    assert_run_snapshot(&sandbox, "search_86_st", "search 86 st", 80);
    assert_run_snapshot(&sandbox, "search_bedford", "search bedford", 80);
    assert_run_snapshot(&sandbox, "search_zzzz", "search zzzz", 80);
}

/// `json`, compact as `--json` prints it, laid out with two-space indents, one field or
/// item per line, except that an array of plain values stays on one line, its fields
/// in the order printed, so a snapshot of it can be read. Strings are copied as they
/// are.
fn indent_json(json: &str) -> String {
    /// Where the string starting at `chars[start]`, a quote, ends: the index after its
    /// closing quote.
    fn string_end(chars: &[char], start: usize) -> usize {
        let mut index = start + 1;
        while chars[index] != '"' {
            index += if chars[index] == '\\' { 2 } else { 1 };
        }
        index + 1
    }
    /// The index of the `]` that closes the array opening at `chars[start]`, if it
    /// holds no arrays or objects.
    fn flat_array_end(chars: &[char], start: usize) -> Option<usize> {
        let mut index = start + 1;
        loop {
            match chars[index] {
                '"' => index = string_end(chars, index),
                ']' => return Some(index),
                '[' | '{' => return None,
                _ => index += 1,
            }
        }
    }
    let chars: Vec<char> = json.chars().collect();
    let newline = |out: &mut String, depth: usize| {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    };
    let mut out = String::new();
    let mut depth = 0;
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        match c {
            '"' => {
                let end = string_end(&chars, index);
                out.extend(&chars[index..end]);
                index = end;
                continue;
            }
            '[' if flat_array_end(&chars, index).is_some() => {
                let end = flat_array_end(&chars, index).unwrap_or(index);
                let mut item = index;
                while item <= end {
                    if chars[item] == '"' {
                        let after = string_end(&chars, item);
                        out.extend(&chars[item..after]);
                        item = after;
                        continue;
                    }
                    out.push(chars[item]);
                    if chars[item] == ',' {
                        out.push(' ');
                    }
                    item += 1;
                }
                index = end;
            }
            '{' | '[' => {
                out.push(c);
                if matches!(chars.get(index + 1), Some('}' | ']')) {
                    out.push(chars[index + 1]);
                    index += 1;
                } else {
                    depth += 1;
                    newline(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth -= 1;
                newline(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(c);
                newline(&mut out, depth);
            }
            ':' => out.push_str(": "),
            c => out.push(c),
        }
        index += 1;
    }
    out
}

/// The JSON a successful run printed on `stdout`, checking that it's one valid object
/// on one line. Returns the line, without its newline.
fn json_line(stdout: &[u8]) -> String {
    let stdout = text(stdout);
    let line = stdout
        .strip_suffix('\n')
        .unwrap_or_else(|| panic!("no newline at the end: {stdout:?}"));
    assert!(!line.contains('\n'), "more than one line: {stdout}");
    let value: serde_json::Value = serde_json::from_str(line).unwrap();
    assert!(value.is_object(), "{line}");
    line.to_owned()
}

/// Runs `subway` with `command`, split at spaces, in `sandbox`, and checks its exit
/// code, its JSON on stdout, [indented](indent_json), and stderr against the snapshot
/// `name`, with the config file's path as `<config path>` in both. The JSON must be
/// one valid object on one line, the same whatever the terminal's width.
fn assert_json_snapshot(sandbox: &Sandbox, name: &str, command: &str) {
    assert_json_snapshot_with(sandbox, name, command, &[]);
}

/// [`assert_json_snapshot`], with the environment variables `env` set too.
fn assert_json_snapshot_with(sandbox: &Sandbox, name: &str, command: &str, env: &[(&str, &str)]) {
    let args: Vec<&str> = command.split_whitespace().collect();
    let run = |columns: &str| {
        sandbox
            .command(&args)
            .envs(env.iter().copied())
            .env("COLUMNS", columns)
            .output()
            .unwrap()
    };
    let output = run("80");
    let json = json_line(&output.stdout);
    for columns in ["40", "200"] {
        let other = run(columns);
        assert_eq!(
            text(&other.stdout),
            text(&output.stdout),
            "{columns} columns"
        );
    }
    let path = sandbox.config_path().display().to_string();
    // In JSON, the path is a string, escaped as JSON escapes it, backslashes on Windows
    // included.
    let json_path = serde_json::to_string(&path).unwrap();
    let json_path = &json_path[1..json_path.len() - 1];
    let run = format!(
        "exit: {}\n--- stdout ---\n{}\n--- stderr ---\n{}",
        output.status.code().unwrap(),
        indent_json(&json).replace(json_path, "<config path>"),
        text(&output.stderr).replace(&path, "<config path>")
    );
    insta::with_settings!({
        description => format!("subway {command}, indented"),
        omit_expression => true,
    }, {
        insta::assert_snapshot!(name, run);
    });
}

/// The test helper's indentation: one field or item per line, nested values indented,
/// arrays of plain values and empty objects on one line, and strings untouched,
/// quotes, brackets and all.
#[test]
fn indented_json() {
    let json = r#"{"a":[1,{"b":"x,\"}:["}],"c":{},"d":[],"e":["f,]",null,2],"g":[[]]}"#;
    let expected = r#"{
  "a": [
    1,
    {
      "b": "x,\"}:["
    }
  ],
  "c": {},
  "d": [],
  "e": ["f,]", null, 2],
  "g": [
    []
  ]
}"#;
    assert_eq!(indent_json(json), expected);
}

/// CLI-15: `search --json` prints the stations as one JSON object, with their
/// accessibility and the note on it, and a search that finds nothing is the same
/// error as without it.
#[test]
fn search_json_snapshots() {
    let sandbox = Sandbox::new();
    assert_json_snapshot(&sandbox, "search_86_st_json", "search 86 st --json");
    assert_json_snapshot(&sandbox, "search_bedford_json", "search --json bedford");
    let text = sandbox.run(&["search", "zzzz"]).get_output().clone();
    sandbox
        .run(&["search", "zzzz", "--json"])
        .code(1)
        .stdout("")
        .stderr(String::from_utf8(text.stderr).unwrap());
}

/// CLI-9, CLI-10: unknown and ambiguous stations.
#[test]
fn station_error_snapshots() {
    assert_run_snapshot(&Sandbox::new(), "ambiguous_86_st", "86 st", 80);
    assert_run_snapshot(&Sandbox::new(), "unknown_station", "xyzzy", 80);
}

/// CLI-16, CLI-17, CLI-18, CFG-4: adding, listing and removing favorites, and a
/// reserved name, one after another in the same config directory.
#[test]
fn favorite_snapshots() {
    let sandbox = Sandbox::new();
    for (name, command) in [
        ("fav_1_list_empty", "fav list"),
        ("fav_2_add_home", "fav add home bedford av -d up"),
        ("fav_3_add_work", "fav add work union sq -l 4,5,6"),
        ("fav_4_list", "fav list"),
        ("fav_5_rm_work", "fav rm work"),
        ("fav_6_reserved", "fav add show union sq"),
        ("fav_7_list", "fav list"),
    ] {
        assert_run_snapshot(&sandbox, name, command, 80);
    }
}

/// CLI-6: a bad direction is a usage error, with a hint.
#[test]
fn bad_direction_snapshot() {
    assert_run_snapshot(&Sandbox::new(), "bad_direction", "union sq -d sideways", 80);
}

/// CLI-11, BRD-1 to BRD-8, ALR-4: `--json` prints the board as one JSON object,
/// whatever the width: both directions with every train and the alerts in their
/// groups; one direction, which the board flags with ⚠ for a service change; a
/// terminal, whose onward side is left out, with the next train after a short window;
/// a line whose platform counts only with a train in the window, so the board has no
/// section but names the next train, in either direction; alerts that haven't started
/// yet; and without alerts, which are then `null`. `--json` can come first, before the
/// station. With `--walk`, the trains due sooner, the next train after the window
/// included, aren't `catchable`.
#[cfg(feature = "test-hooks")]
#[test]
fn board_json_snapshots() {
    for (name, command) in [
        ("show_union_sq_json", "union sq --json"),
        ("show_86_st_lex_d_down_json", "86 st lex -d down --json"),
        ("show_canarsie_window_5_json", "canarsie --window 5 --json"),
        ("show_r19_l_n_window_1_json", "R19 -l N --window 1 --json"),
        (
            "show_r19_l_n_window_1_d_s_json",
            "R19 -l N --window 1 -d S --json",
        ),
        ("show_m05_json", "M05 --json"),
        (
            "show_bedford_av_no_alerts_json",
            "--json bedford av --no-alerts",
        ),
        (
            "show_bedford_av_walk_4_json",
            "bedford av --walk 4 --window 10 --no-alerts --json",
        ),
        (
            "show_canarsie_window_5_walk_10_json",
            "canarsie --window 5 --walk 10 --no-alerts --json",
        ),
    ] {
        assert_json_snapshot(&Sandbox::new(), name, command);
    }
}

/// CLI-11, ARR-4: on the recorded snapshot in `fixtures/ghosts/` (described in
/// `tests/ghosts.rs`), at its time, each train at Union Sq says whether it's a
/// `likely_ghost`: `true` for the two ghosts, a 6 due now and one in 27 minutes, and
/// `false` for the others, among them two trips still at their first stop that
/// aren't late enough: a real Woodlawn 4 held at its terminal, due in 21 minutes, and
/// a Pelham Bay Park 6, due in 5, 1½ minutes late.
#[cfg(feature = "test-hooks")]
#[test]
fn ghost_json_snapshot() {
    let sandbox = Sandbox::with_fixtures(&fixtures().join("ghosts"));
    assert_json_snapshot_with(
        &sandbox,
        "show_union_sq_ghosts_json",
        "union sq -l 4,5,6 --no-alerts --json",
        &[("SUBWAY_NOW", "1797648452")],
    );
}

/// BRD-2, BRD-3: `directions` is empty when the board has no direction to show: for
/// lines that don't stop at the station, or towards a terminal's onward side.
#[cfg(feature = "test-hooks")]
#[test]
fn board_json_without_directions() {
    let sandbox = Sandbox::new();
    for args in [
        &["union sq", "-l", "7", "--json"][..],
        &["union sq", "-l", "7", "-d", "up", "--json"],
        &["canarsie", "-d", "down", "--json"],
    ] {
        let run = sandbox.run(args).success().stderr("");
        let json: serde_json::Value =
            serde_json::from_str(&json_line(&run.get_output().stdout)).unwrap();
        assert_eq!(json["directions"], serde_json::json!([]), "{args:?}");
    }
}

/// BRD-7, ARR-2, ARR-7, ALR-8, CFG-2: what the board warns about, and the notes on
/// stderr, are in the JSON too, while the notes still go to stderr: data five minutes
/// old, the L feed and the alerts failing, and a favorite naming a line that doesn't
/// exist.
#[cfg(feature = "test-hooks")]
#[test]
fn board_json_warnings() {
    let fixtures = Fixtures::feeds();
    fixtures.write("gtfs-l.pb", "<html>busy</html>");
    let sandbox = fixtures.sandbox();
    sandbox.write_config("[favorites.home]\nstation = \"L08\"\nlines = [\"L\", \"ZZ\"]\n");
    let later = (snapshot_now() + 300).to_string();
    assert_json_snapshot_with(
        &sandbox,
        "show_warnings_json",
        "home --json",
        &[("SUBWAY_NOW", &later)],
    );
}

/// OUT-5, CLI-9, CLI-10, ARR-2: with `--json`, errors are what they are without it:
/// the same message on stderr and exit code, and nothing on stdout, in watch mode too.
#[cfg(feature = "test-hooks")]
#[test]
fn board_json_errors() {
    let sandbox = Sandbox::new();
    for (args, code) in [
        (&["86 st"][..], 2),
        (&["xyzzy"], 1),
        (&["union sq", "-l", "4", "-d", "x"], 2),
    ] {
        let text = sandbox.run(args).code(code).get_output().clone();
        let mut with_json = args.to_vec();
        with_json.push("--json");
        sandbox
            .run(&with_json)
            .code(code)
            .stdout("")
            .stderr(String::from_utf8(text.stderr).unwrap());
    }
    let fixtures = l_delay();
    for name in ["gtfs.pb", "gtfs-l.pb", "gtfs-nqrw.pb"] {
        fixtures.write(name, "not a feed");
    }
    let sandbox = fixtures.sandbox();
    for args in [
        &["union sq", "--json"][..],
        &["union sq", "--json", "--watch"],
    ] {
        sandbox
            .run(args)
            .code(1)
            .stdout("")
            .stderr("Couldn't load the MTA's realtime feeds (bad data).\n");
    }
}

/// CLI-13, BRD-10, ALR-4, ALR-5, ALR-7: `alerts --json` prints the alerts that the
/// text list shows, in the same order, each in full with its group: for a station, in
/// its three groups; for lines, line-wide ones, then those elsewhere on them; the
/// disruptions under way system-wide, which aren't grouped; and none, for a line
/// without alerts. Lines are named as alerts name them, the F for the F express, and
/// `-d` gives the direction, for lines alone too. A favorite's lines and direction
/// apply, and the note that it names
/// a line that doesn't exist is in the JSON as well as on stderr.
#[cfg(feature = "test-hooks")]
#[test]
fn alert_list_json_snapshots() {
    for (name, command) in [
        ("alerts_disruptions_json", "alerts --json"),
        ("alerts_l_e_json", "alerts -l E --json"),
        ("alerts_86_st_lex_json", "alerts 86 st lex --json"),
        ("alerts_l_l_json", "alerts --json -l L"),
        ("alerts_l_fx_d_down_json", "alerts -l FX -d down --json"),
        ("alerts_jay_st_l_fx_json", "alerts jay st -l FX --json"),
    ] {
        assert_json_snapshot(&Sandbox::new(), name, command);
    }
    let sandbox = Sandbox::new();
    sandbox.write_config(
        "[favorites.home]\nstation = \"626\"\nname = \"86 St\"\nlines = [\"6\", \"ZZ\"]\n\
         direction = \"S\"\n",
    );
    assert_json_snapshot(&sandbox, "alerts_favorite_json", "alerts home --json");
}

/// CFG-3: with a broken config file, `alerts <station> --json` lists the same alerts
/// as without one, and the note that favorites are skipped is in the JSON as well as
/// on stderr.
#[cfg(feature = "test-hooks")]
#[test]
fn alert_list_json_malformed_config() {
    let args = ["alerts", "union sq", "--json"];
    let clean = Sandbox::new()
        .run(&args)
        .success()
        .stderr("")
        .get_output()
        .clone();
    let mut expected: serde_json::Value = serde_json::from_str(&json_line(&clean.stdout)).unwrap();
    let sandbox = Sandbox::new();
    sandbox.write_config(MALFORMED);
    let note = malformed_note(&sandbox, &args);
    expected["warnings"]["notes"] =
        serde_json::json!([note.strip_prefix("Note: ").unwrap().trim_end()]);
    let run = sandbox
        .run(&args)
        .success()
        .stderr(note)
        .get_output()
        .clone();
    let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
    assert_eq!(json, expected);
}

/// OUT-5, CLI-9, CLI-10, CLI-14: with `--json`, `subway alerts`' errors are what they
/// are without it: the same message on stderr and exit code, and nothing on stdout.
#[cfg(feature = "test-hooks")]
#[test]
fn alert_list_json_errors() {
    let errors: [&[&str]; 4] = [
        &["alerts", "86 st"],
        &["alerts", "xyzzy"],
        &["alerts", "-l", "4", "-d", "x"],
        &["alerts", "-l", "ZZ"],
    ];
    let fixtures = Fixtures::feeds();
    let unavailable: [&[&str]; 3] = [
        &["alerts"],
        &["alerts", "union sq"],
        &["alerts", "--upcoming"],
    ];
    for (sandbox, cases) in [
        (Sandbox::new(), &errors[..]),
        (fixtures.sandbox(), &unavailable[..]),
    ] {
        for &args in cases {
            let text = sandbox.run(args).failure().get_output().clone();
            let mut with_json = args.to_vec();
            with_json.push("--json");
            sandbox
                .run(&with_json)
                .code(text.status.code().unwrap())
                .stdout("")
                .stderr(String::from_utf8(text.stderr).unwrap());
        }
    }
}

/// CLI-11, CLI-12, BRD-1 to BRD-9, ALR-LINE: boards at 80 and 120 columns, stacked and
/// side by side, with a line filter, one direction, a terminal station, and the
/// alerts under them with "+ N more" and the hint; and a name that's still ambiguous
/// with a line.
#[cfg(feature = "test-hooks")]
#[test]
fn board_snapshots() {
    for (name, command) in [
        ("show_union_sq", "union sq"),
        ("show_union_sq_l_L", "union sq -l L"),
        ("show_union_sq_d_up", "union sq -d up"),
        ("show_86_st_lex", "86 st lex"),
        ("show_86_st_l_6", "86 st -l 6"),
        ("show_bedford_av", "bedford av"),
        ("show_canarsie", "canarsie"),
    ] {
        for columns in [80, 120] {
            let name = format!("{name}_{columns}");
            assert_run_snapshot(&Sandbox::new(), &name, command, columns);
        }
    }
}

/// A favorite `commute` of two stations: 86 St on the Lexington Av line, downtown,
/// 4 minutes' walk away, and 14 St-Union Sq for the 4, 5 and 6.
const COMMUTE: &str = "[[favorites.commute.stations]]\nstation = \"626\"\nname = \"86 St\"\n\
                       direction = \"S\"\nwalk = 4\n\n\
                       [[favorites.commute.stations]]\nstation = \"635\"\n\
                       name = \"14 St-Union Sq\"\nlines = [\"4\", \"5\", \"6\"]\n";

/// A favorite `court` of two stations on different lines: 86 St on the Lexington Av
/// line, downtown, for any line, and Court Sq for the 7 only.
#[cfg(feature = "test-hooks")]
const COURT: &str = "[[favorites.court.stations]]\nstation = \"626\"\ndirection = \"S\"\n\n\
                     [[favorites.court.stations]]\nstation = \"court sq\"\nlines = [\"7\"]\n";

/// CLI-11, ALR-5, ALR-6: under the boards of a favorite whose stations have different
/// lines, the alerts are those of each station for its own lines: the 7's delays,
/// and the 4, 5 and 6's planned work, but nothing for the other lines at Court Sq.
#[cfg(feature = "test-hooks")]
#[test]
fn several_stations_with_their_own_lines() {
    let sandbox = Sandbox::new();
    sandbox.write_config(COURT);
    assert_run_snapshot(&sandbox, "show_court_100", "court", 100);
    let wide = sandbox
        .command(&["court"])
        .env("COLUMNS", "300")
        .output()
        .unwrap();
    let wide = text(&wide.stdout);
    assert!(
        wide.contains("⚠ Delays     7  trains are running with delays"),
        "{wide}"
    );
    assert!(wide.contains("skip 86 St ·"), "{wide}");
    assert!(!wide.contains(" E  "), "{wide}");
}

/// CLI-11, BRD-1 to BRD-8: a favorite of several stations shows a board for each,
/// stacked, each with its own heading, lines, direction and walking time, and the
/// alerts of all of them, each once, under the last, at most four with how many more
/// there are and the command that lists them; at 80 columns, and side by side at
/// 120. `-l` and `-d` apply to every station.
#[cfg(feature = "test-hooks")]
#[test]
fn several_stations_snapshots() {
    let sandbox = Sandbox::new();
    sandbox.write_config(COMMUTE);
    for columns in [80, 120] {
        assert_run_snapshot(
            &sandbox,
            &format!("show_commute_{columns}"),
            "commute",
            columns,
        );
    }
    assert_run_snapshot(
        &sandbox,
        "show_commute_l_6_d_up_80",
        "commute -l 6 -d up",
        80,
    );
}

/// CLI-11, BRD-1 to BRD-8: with `--json`, a favorite of several stations has each
/// station's board in `boards`, in order, each with its own directions and trains,
/// the first also as `station` and `directions`, and the alerts of all of them, each
/// once.
#[cfg(feature = "test-hooks")]
#[test]
fn several_stations_json_snapshot() {
    let sandbox = Sandbox::new();
    sandbox.write_config(COMMUTE);
    assert_json_snapshot(&sandbox, "show_commute_json", "commute --window 10 --json");
    let run = sandbox
        .run(&["commute", "--json"])
        .success()
        .get_output()
        .clone();
    let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
    let boards = json["boards"].as_array().unwrap();
    assert_eq!(boards.len(), 2);
    assert_eq!(boards[0]["station"], json["station"]);
    assert_eq!(boards[0]["directions"], json["directions"]);
    assert_eq!(boards[1]["station"]["name"], "14 St-Union Sq");
    let mut headers: Vec<&str> = json["alerts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|alert| alert["header"].as_str().unwrap())
        .collect();
    let listed = headers.len();
    headers.sort_unstable();
    headers.dedup();
    assert_eq!(headers.len(), listed);
}

/// CLI-11, ALR-5: under the boards of a favorite of several stations, an alert about
/// both is listed once.
#[cfg(feature = "test-hooks")]
#[test]
fn several_stations_list_alerts_once() {
    let sandbox = Sandbox::new();
    sandbox.write_config(COMMUTE);
    let run = sandbox.run(&["commute"]).success().get_output().clone();
    let stdout = text(&run.stdout);
    assert_eq!(stdout.matches("updated 11:23:55").count(), 2, "{stdout}");
    // The 4, 5 and 6 skip 86 St downtown, which is at one station and elsewhere on
    // the other's lines.
    let wide = sandbox
        .command(&["commute"])
        .env("COLUMNS", "300")
        .output()
        .unwrap();
    let wide = text(&wide.stdout);
    assert_eq!(wide.matches("skip 86 St ·").count(), 1, "{wide}");
    assert_eq!(
        wide.matches("more alerts on these lines").count(),
        1,
        "{wide}"
    );
}

/// CLI-13, ALR-5: the alerts of a favorite of several stations are those of all of
/// them, each once, in the same groups, the first "At these stations"; the title
/// names each station with its lines and direction. With `--json`, `stations` has
/// each station, `station` the first, `lines` the lines of all of them, and
/// `direction` is `null` as they differ. With `--upcoming`, the alerts coming up for
/// all of them, each once. `-l` and `-d` apply to every station.
#[cfg(feature = "test-hooks")]
#[test]
fn alerts_for_several_stations() {
    let sandbox = Sandbox::new();
    sandbox.write_config(COMMUTE);
    assert_run_snapshot(&sandbox, "alerts_commute_80", "alerts commute", 80);
    assert_json_snapshot(&sandbox, "alerts_commute_json", "alerts commute --json");
    assert_run_snapshot(
        &sandbox,
        "alerts_upcoming_commute",
        "alerts commute --upcoming",
        80,
    );
    for args in [
        &["alerts", "commute", "--json"][..],
        &["alerts", "commute", "--upcoming", "--json"],
    ] {
        let run = sandbox.run(args).success().get_output().clone();
        let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
        let alerts = json["alerts"].as_array().unwrap();
        let mut headers: Vec<&str> = alerts
            .iter()
            .map(|alert| alert["header"].as_str().unwrap())
            .collect();
        let listed = headers.len();
        assert!(listed > 0, "{args:?}");
        headers.sort_unstable();
        headers.dedup();
        assert_eq!(headers.len(), listed, "{args:?}");
    }
    let run = sandbox
        .run(&["alerts", "commute", "-d", "up", "--json"])
        .success()
        .get_output()
        .clone();
    let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
    assert_eq!(json["direction"], "N");
    assert_eq!(json["stations"].as_array().unwrap().len(), 2);
}

/// CLI-13, ALR-5: the alerts of a favorite whose stations have different lines are
/// those of each station for its own lines: `lines` has all of them, and `--upcoming`
/// lists the 5's work for 86 St and the 7's for Court Sq.
#[cfg(feature = "test-hooks")]
#[test]
fn alerts_for_stations_with_their_own_lines() {
    let sandbox = Sandbox::new();
    sandbox.write_config(COURT);
    let run = sandbox
        .run(&["alerts", "court", "--json"])
        .success()
        .get_output()
        .clone();
    let json: serde_json::Value = serde_json::from_str(&json_line(&run.stdout)).unwrap();
    assert_eq!(json["lines"], serde_json::json!(["4", "5", "6", "7"]));
    assert_eq!(json["direction"], serde_json::Value::Null);
    let routes: Vec<&str> = json["alerts"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|alert| alert["routes"].as_array().unwrap())
        .map(|route| route.as_str().unwrap())
        .collect();
    assert!(routes.contains(&"7") && routes.contains(&"6"), "{routes:?}");
    let run = sandbox
        .run(&["alerts", "court", "--upcoming"])
        .success()
        .get_output()
        .clone();
    let listed: Vec<String> = text(&run.stdout)
        .lines()
        .filter(|line| line.starts_with('•') || line.starts_with('⚠'))
        .map(|line| {
            line.split_whitespace()
                .take(4)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    assert_eq!(
        listed,
        [
            "• Planned No 5",
            "• Planned In Queens,",
            "• Boarding In Queens,"
        ],
        "{}",
        text(&run.stdout)
    );
}

/// CLI-11: `--walk` with a favorite of several stations, each of which has its own
/// walking time, is a usage error, exit 2, that says how to change one, and that that
/// replaces the station's entry; with a favorite of one station, it still overrides
/// its walking time.
#[cfg(feature = "test-hooks")]
#[test]
fn walk_with_several_stations() {
    let sandbox = Sandbox::new();
    sandbox.write_config(&format!(
        "{COMMUTE}\n[favorites.home]\nstation = \"L08\"\nwalk = 6\n"
    ));
    for walk in ["0", "3"] {
        let run = sandbox
            .run(&["commute", "--walk", walk])
            .code(2)
            .stdout("")
            .get_output()
            .clone();
        assert_eq!(
            text(&run.stderr).replace('\n', " "),
            "--walk can't be used with commute, which has 2 stations, each with its own \
             walking time. Leave it out, or change a station's with `subway fav add commute \
             <station> -l <lines> -d <direction> --walk <minutes> --append`, which replaces \
             that station's entry, so give its lines and direction again. "
        );
    }
    sandbox.run(&["home", "--walk", "3"]).success().stderr("");
}

/// CLI-3, BRD-11: a favorite of several stations can be the default, which `subway`
/// alone shows as `subway <name>` does, and watched, each refresh drawing all its
/// boards; output that isn't a terminal gets them in full, within the 10-second
/// interval just the first time.
#[cfg(all(unix, feature = "test-hooks"))]
#[test]
fn several_stations_by_default_and_watched() {
    let sandbox = Sandbox::new();
    sandbox.write_config(&format!("[settings]\ndefault = \"commute\"\n\n{COMMUTE}"));
    let named = sandbox.run(&["commute"]).success().get_output().clone();
    sandbox
        .run(&[])
        .success()
        .stdout(text(&named.stdout))
        .stderr("");
    let boards = text(&named.stdout);
    let mut watching = Watching::start(&sandbox, &["--watch", "--interval", "10"]);
    watching.wait_for(boards.len(), "\n");
    let (code, output, stderr) = watching.interrupt();
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(output, boards);
}

/// The alerts coming up on the saved alerts, by day: across the system, for a line,
/// in one direction, and for a station, also with one direction (only the 7's boarding
/// change is southbound) and one line (without the E and F's work), looking a week
/// ahead; with a shorter horizon;
/// and none, said for the horizon asked for. Alerts with many periods, such as the
/// 7's, are listed once.
#[cfg(feature = "test-hooks")]
#[test]
fn upcoming_alert_snapshots() {
    for (name, command) in [
        ("alerts_upcoming", "alerts --upcoming"),
        ("alerts_upcoming_l_7", "alerts --upcoming -l 7"),
        (
            "alerts_upcoming_l_7_d_down",
            "alerts --upcoming -l 7 -d down",
        ),
        ("alerts_upcoming_court_sq", "alerts court sq --upcoming"),
        (
            "alerts_upcoming_court_sq_d_down",
            "alerts court sq -d down --upcoming",
        ),
        (
            "alerts_upcoming_court_sq_l_7",
            "alerts court sq -l 7 --upcoming",
        ),
        ("alerts_upcoming_days_2", "alerts --upcoming --days 2"),
        (
            "alerts_upcoming_l_7_days_1",
            "alerts --upcoming -l 7 --days 1",
        ),
    ] {
        assert_run_snapshot(&Sandbox::new(), name, command, 80);
    }
}

/// `subway alerts --upcoming --json`: the same alerts as the text, in the same order,
/// each at its next start and without a group, with how many days ahead the list
/// looks, for the whole system, a station and a line in one direction.
#[cfg(feature = "test-hooks")]
#[test]
fn upcoming_alert_json_snapshots() {
    for (name, command) in [
        ("alerts_upcoming_json", "alerts --upcoming --json"),
        (
            "alerts_upcoming_court_sq_json",
            "alerts court sq --upcoming --days 3 --json",
        ),
        (
            "alerts_upcoming_l_2_d_up_json",
            "alerts --json --upcoming -l 2 -d up",
        ),
    ] {
        assert_json_snapshot(&Sandbox::new(), name, command);
    }
}

/// A planned alert on the L in the feed's JSON, with `header` and a period from each
/// start to each end given in seconds from the saved feeds' "now".
#[cfg(feature = "test-hooks")]
fn planned_l(header: &str, periods: &[(i64, Option<i64>)]) -> String {
    planned(header, r#"{"route_id": "L"}"#, periods)
}

/// A planned alert in the feed's JSON, with `header`, for the informed entity
/// `entity`, and a period from each start to each end given in seconds from the saved
/// feeds' "now".
#[cfg(feature = "test-hooks")]
fn planned(header: &str, entity: &str, periods: &[(i64, Option<i64>)]) -> String {
    let now = i64::try_from(snapshot_now()).unwrap();
    let periods: Vec<String> = periods
        .iter()
        .map(|&(start, end)| match end {
            Some(end) => format!(r#"{{"start": {}, "end": {}}}"#, now + start, now + end),
            None => format!(r#"{{"start": {}}}"#, now + start),
        })
        .collect();
    format!(
        r#"{{"id": "{header}", "alert": {{
            "active_period": [{}],
            "informed_entity": [{entity}],
            "header_text": {{"translation": [{{"text": "{header}", "language": "en"}}]}},
            "transit_realtime.mercury_alert": {{"alert_type": "Planned - Reroute"}}
        }}}}"#,
        periods.join(", ")
    )
}

/// Alerts coming up at Court Sq (F09, G22 and 719, on the E F G and 7): one naming
/// only a stop of the station, one on the G in each direction, and one on the 7.
#[cfg(feature = "test-hooks")]
fn court_sq_upcoming() -> Fixtures {
    const DAY: i64 = 24 * 3600;
    Fixtures::with_alerts(&[
        planned("At Court Sq", r#"{"stop_id": "G22"}"#, &[(DAY, None)]),
        planned(
            "G north",
            r#"{"route_id": "G", "direction_id": 0}"#,
            &[(2 * DAY, None)],
        ),
        planned(
            "G south",
            r#"{"route_id": "G", "direction_id": 1}"#,
            &[(2 * DAY, None)],
        ),
        planned("7 line", r#"{"route_id": "7"}"#, &[(3 * DAY, None)]),
    ])
}

/// The headers of the planned alerts in a list's text, in order.
#[cfg(feature = "test-hooks")]
fn planned_headers(stdout: &[u8]) -> Vec<String> {
    text(stdout)
        .lines()
        .filter_map(|line| line.strip_prefix("• Planned   "))
        .map(str::to_owned)
        .collect()
}

/// CLI-8: for a station, the alerts coming up include those naming only one of its
/// stops, and -l and -d narrow them; a favorite's saved lines and direction apply
/// unless -l or -d is given, as for the alerts in effect.
#[cfg(feature = "test-hooks")]
#[test]
fn upcoming_for_a_station_or_favorite() {
    let fixtures = court_sq_upcoming();
    let sandbox = fixtures.sandbox();
    let headers = |args: &[&str]| {
        planned_headers(&sandbox.run(args).success().stderr("").get_output().stdout)
    };
    assert_eq!(
        headers(&["alerts", "court sq", "--upcoming"]),
        ["At Court Sq", "G north", "G south", "7 line"]
    );
    assert_eq!(
        headers(&["alerts", "court sq", "--upcoming", "-l", "G", "-d", "down"]),
        ["At Court Sq", "G south"]
    );
    sandbox
        .run(&["fav", "add", "work", "court sq", "-l", "G", "-d", "down"])
        .success();
    assert_eq!(
        headers(&["alerts", "work", "--upcoming"]),
        ["At Court Sq", "G south"]
    );
    assert_eq!(
        headers(&["alerts", "work", "--upcoming", "-d", "up"]),
        ["At Court Sq", "G north"]
    );
    assert_eq!(
        headers(&["alerts", "work", "--upcoming", "-l", "7"]),
        ["At Court Sq", "7 line"]
    );
}

/// A favorite's alerts coming up, as text and JSON: its saved line and direction
/// apply, and the note that it names a line that doesn't exist is on stderr and in
/// the JSON.
#[cfg(feature = "test-hooks")]
#[test]
fn upcoming_favorite_snapshots() {
    let fixtures = court_sq_upcoming();
    let sandbox = fixtures.sandbox();
    sandbox.write_config(
        "[favorites.home]\nstation = \"G22\"\nname = \"Court Sq\"\nlines = [\"G\", \"ZZ\"]\n\
         direction = \"S\"\n",
    );
    assert_run_snapshot(
        &sandbox,
        "alerts_upcoming_favorite",
        "alerts home --upcoming",
        80,
    );
    assert_json_snapshot(
        &sandbox,
        "alerts_upcoming_favorite_json",
        "alerts home --upcoming --json",
    );
}

/// The alerts coming up are those starting after now and at most the number of days
/// ahead asked for, both ends exact to the second, at the same clock time; an alert
/// under way isn't, even when another of its periods starts later; and one that
/// recurs is listed once, at its next start.
#[cfg(feature = "test-hooks")]
#[test]
fn upcoming_horizon() {
    const DAY: i64 = 24 * 3600;
    let fixtures = Fixtures::with_alerts(&[
        planned_l("At the end", &[(7 * DAY, Some(7 * DAY + 3600))]),
        planned_l("Just inside", &[(7 * DAY - 1, None)]),
        planned_l("Just outside", &[(7 * DAY + 1, None)]),
        planned_l("In a second", &[(1, Some(3600))]),
        planned_l("Under way", &[(-3600, Some(3600)), (2 * DAY, None)]),
        planned_l("Over", &[(-2 * DAY, Some(-DAY)), (DAY, None)]),
        planned_l(
            "Weekly",
            &[(15 * DAY, None), (DAY + 60, None), (8 * DAY, None)],
        ),
    ]);
    let sandbox = fixtures.sandbox();
    let week = text(
        &sandbox
            .run(&["alerts", "--upcoming"])
            .success()
            .stderr("")
            .get_output()
            .stdout,
    );
    let headers: Vec<&str> = week
        .lines()
        .filter_map(|line| line.strip_prefix("• Planned   "))
        .collect();
    assert_eq!(
        headers,
        ["In a second", "Over", "Weekly", "Just inside", "At the end"]
    );
    assert!(week.contains("\nSat Nov 21\n• Planned   Just inside\n            from 11:23 AM\n"));
    let day = text(
        &sandbox
            .run(&["alerts", "--upcoming", "--days", "1", "-l", "L"])
            .success()
            .get_output()
            .stdout,
    );
    let headers: Vec<&str> = day
        .lines()
        .filter_map(|line| line.strip_prefix("• Planned   "))
        .collect();
    assert_eq!(headers, ["In a second", "Over"]);
    sandbox
        .run(&["alerts", "--upcoming", "-l", "4"])
        .success()
        .stdout("Alerts starting in the next 7 days · 4\nNo alerts starting in the next 7 days.\n");
}

/// CLI-13, BRD-10, ALR-5, ALR-7: the three forms of `subway alerts`, at 80 and 120
/// columns.
#[cfg(feature = "test-hooks")]
#[test]
fn alert_list_snapshots() {
    for (name, command) in [
        ("alerts_disruptions", "alerts"),
        ("alerts_l_7", "alerts -l 7"),
        ("alerts_86_st_lex", "alerts 86 st lex"),
    ] {
        for columns in [80, 120] {
            let name = format!("{name}_{columns}");
            assert_run_snapshot(&Sandbox::new(), &name, command, columns);
        }
    }
}
