//! The F express in Brooklyn (route ID `FX`), end to end: its trains on the board at
//! Jay St-MetroTech, its alerts, and `-l FX` for it alone (ARR-3, BRD-4, BRD-9,
//! ALR-LINE, CLI-5).
//!
//! The F express runs a few rush-hour trips that skip the local stops between Jay
//! St-MetroTech and Church Av. The realtime feed gives those trips the route ID `FX`
//! and the static schedule's shapes `F..N56R` and `F..S56R`, used by no other trip.
//! The fixtures are built here: a B D F M feed with F locals and F expresses through
//! Jay St-MetroTech (stop `A41`), an A C E feed with an A train there, so that
//! filtering for the F has something to leave out, and an alert about the F express
//! and one about the A.

#![cfg(feature = "test-hooks")]

use std::path::Path;

use assert_cmd::Command;
use prost::Message as _;
use subway::gtfs_rt::{
    FeedEntity, FeedHeader, FeedMessage, StopTimeEvent, StopTimeUpdate, TripDescriptor, TripUpdate,
};

/// "Now" for the fixtures, in Unix seconds: 2026-12-16 16:30:00 New York time, a
/// Wednesday rush hour.
const NOW: i64 = 1_797_456_600;

/// The B D F M feed: Coney Island-bound F locals and expresses through Jay St, and a
/// Manhattan-bound F local and express.
fn bdfm_feed() -> Vec<u8> {
    let stop = |stop_id: &str, offset: i64| StopTimeUpdate {
        stop_id: Some(stop_id.to_owned()),
        arrival: Some(StopTimeEvent {
            time: Some(NOW + offset),
        }),
        departure: None,
    };
    let trip = |trip_id: &str, route_id: &str, stops: &[(&str, i64)]| FeedEntity {
        id: trip_id.to_owned(),
        trip_update: Some(TripUpdate {
            trip: TripDescriptor {
                trip_id: Some(trip_id.to_owned()),
                route_id: Some(route_id.to_owned()),
                nyct: None,
            },
            stop_time_update: stops.iter().map(|&(id, at)| stop(id, at)).collect(),
        }),
        vehicle: None,
    };
    // Locals stop at Bergen St (F20) and Carroll St (F21); expresses go straight
    // from Jay St (A41) to 7 Av (F24) and Church Av (F27). Both end at Coney Island (D43),
    // and the other way at 179 St (F01).
    let local_s = [
        ("A41S", 0),
        ("F20S", 90),
        ("F21S", 180),
        ("F27S", 900),
        ("D43S", 2100),
    ];
    let express_s = [("A41S", 0), ("F24S", 420), ("F27S", 660), ("D43S", 1860)];
    let local_n = [
        ("F21N", -180),
        ("F20N", -90),
        ("A41N", 0),
        ("F18N", 120),
        ("F01N", 3600),
    ];
    let express_n = [("F24N", -300), ("A41N", 0), ("F18N", 120), ("F01N", 3600)];
    let shift = |stops: &[(&'static str, i64)], by: i64| -> Vec<(&'static str, i64)> {
        stops.iter().map(|&(id, at)| (id, at + by)).collect()
    };
    FeedMessage {
        header: FeedHeader {
            gtfs_realtime_version: "1.0".to_owned(),
            timestamp: Some(NOW.unsigned_abs()),
        },
        entity: vec![
            trip("097900_F..S74R", "F", &shift(&local_s, 120)),
            trip("098600_F..S56R", "FX", &shift(&express_s, 300)),
            trip("098800_F..S74R", "F", &shift(&local_s, 540)),
            trip("101800_F..S56R", "FX", &shift(&express_s, 1500)),
            trip("097000_F..N20R", "F", &shift(&local_n, 240)),
            trip("096500_F..N56R", "FX", &shift(&express_n, 780)),
        ],
    }
    .encode_to_vec()
}

/// The A C E feed: one Far Rockaway-bound A through Jay St, 10 minutes from now.
fn ace_feed() -> Vec<u8> {
    let stop = |stop_id: &str, offset: i64| StopTimeUpdate {
        stop_id: Some(stop_id.to_owned()),
        arrival: Some(StopTimeEvent {
            time: Some(NOW + offset),
        }),
        departure: None,
    };
    FeedMessage {
        header: FeedHeader {
            gtfs_realtime_version: "1.0".to_owned(),
            timestamp: Some(NOW.unsigned_abs()),
        },
        entity: vec![FeedEntity {
            id: "a".to_owned(),
            trip_update: Some(TripUpdate {
                trip: TripDescriptor {
                    trip_id: Some("098000_A..S".to_owned()),
                    route_id: Some("A".to_owned()),
                    nyct: None,
                },
                stop_time_update: vec![stop("A41S", 600), stop("A42S", 720)],
            }),
            vehicle: None,
        }],
    }
    .encode_to_vec()
}

/// An alert on the F express, worded as the MTA words its alerts on the 7 express,
/// and one on the A at the same station.
fn alerts_json() -> String {
    let english =
        |text: &str| serde_json::json!({"translation": [{"text": text, "language": "en"}]});
    serde_json::json!({"entity": [
        {"id": "fx", "alert": {
            "active_period": [{"start": NOW - 3600}],
            "informed_entity": [{"route_id": "FX", "stop_id": "A41"}],
            "header_text": english("Coney Island-bound [FX] trains are running local from Jay St-MetroTech"),
            "description_text": english("Take an [F] or <F> if you prefer."),
            "transit_realtime.mercury_alert": {"alert_type": "Delays"},
        }},
        {"id": "a", "alert": {
            "active_period": [{"start": NOW - 3600}],
            "informed_entity": [{"route_id": "A", "stop_id": "A41"}],
            "header_text": english("Far Rockaway-bound [A] trains are delayed"),
            "transit_realtime.mercury_alert": {"alert_type": "Delays"},
        }},
    ]})
    .to_string()
}

/// The A train's alert, as drawn.
const A_ALERT: &str = "Far Rockaway-bound  A  trains are delayed";

/// A directory with the fixtures, as `SUBWAY_FIXTURES` reads them.
fn fixtures() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("gtfs-bdfm.pb"), bdfm_feed()).unwrap();
    std::fs::write(dir.path().join("gtfs-ace.pb"), ace_feed()).unwrap();
    std::fs::write(dir.path().join("alerts.json"), alerts_json()).unwrap();
    dir
}

/// Runs `subway` on the fixtures, without colors, `width` columns wide, with no
/// favorites, and returns what it wrote to stdout and stderr.
fn run(args: &[&str], width: usize) -> (String, String) {
    run_in(tempfile::tempdir().unwrap().path(), args, width)
}

/// [`run`], with the config directory `config`, which keeps favorites between runs.
fn run_in(config: &Path, args: &[&str], width: usize) -> (String, String) {
    let (code, stdout, stderr) = run_status(config, args, width);
    assert_eq!(code, Some(0), "{args:?}: {stderr}");
    (stdout, stderr)
}

/// [`run_in`], with the exit code too.
fn run_status(config: &Path, args: &[&str], width: usize) -> (Option<i32>, String, String) {
    let dir = fixtures();
    let output = Command::new(env!("CARGO_BIN_EXE_subway"))
        .args(args)
        .env("XDG_CONFIG_HOME", config)
        .env("APPDATA", config)
        .env("SUBWAY_FIXTURES", dir.path())
        .env("SUBWAY_NOW", NOW.to_string())
        .env("NO_COLOR", "1")
        .env("COLUMNS", width.to_string())
        .env_remove("COLORTERM")
        .output()
        .unwrap();
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    (
        output.status.code(),
        text(output.stdout),
        text(output.stderr),
    )
}

/// BRD-4, BRD-9: F expresses get their own rows, with a diamond, apart from the
/// locals to the same place.
#[test]
fn express_rows_on_the_board() {
    let (stdout, stderr) = run(&["jay st"], 80);
    assert_eq!(stderr, "");
    let rows: Vec<&str> = stdout
        .lines()
        .filter(|line| line.starts_with("   F"))
        .map(str::trim_end)
        .collect();
    assert_eq!(
        rows,
        [
            "   F    Jamaica-179 St             4",
            "   F◆   Jamaica-179 St            13",
            "   F    Coney Island-Stillwell …   2   9",
            "   F◆   Coney Island-Stillwell …   5  25",
        ]
    );
}

/// ALR-2, ALR-LINE: an alert on route `FX` is an F alert, and `[FX]` in its text is
/// drawn as the F express's badge.
#[test]
fn express_alerts() {
    let (stdout, stderr) = run(&["alerts", "jay st"], 80);
    assert_eq!(stderr, "");
    assert!(
        stdout.contains("Coney Island-bound  F◆  trains"),
        "{stdout}"
    );
    assert!(stdout.contains(A_ALERT), "{stdout}");
}

/// The board's train rows, without trailing spaces.
fn rows(board: &str) -> Vec<&str> {
    board
        .lines()
        .filter(|line| line.starts_with("   ") && !line.starts_with("    "))
        .map(str::trim_end)
        .collect()
}

/// CLI-5, BRD-1: `-l FX`, the F express's feed ID, in any case, shows only the F
/// expresses, under the F express's badge, with the F's alerts and platform signs.
#[test]
fn express_line_on_the_board() {
    for line in ["FX", "fx"] {
        let (stdout, stderr) = run(&["jay st", "-l", line], 80);
        assert_eq!(stderr, "");
        let lines: Vec<&str> = stdout.lines().map(str::trim_end).collect();
        assert!(lines[0].starts_with("Jay St-MetroTech   F◆ "), "{stdout}");
        assert_eq!(
            rows(&stdout),
            [
                "   F◆   Jamaica-179 St            13",
                "   F◆   Coney Island-Stillwell …   5  25",
            ]
        );
        assert!(
            lines.contains(&"↓ Euclid - Lefferts - Rockaways - Coney Island ⚠"),
            "{stdout}"
        );
        assert!(
            stdout.contains("Coney Island-bound  F◆  trains"),
            "{stdout}"
        );
    }
}

/// CLI-5: `-l F` is every F, and `-l F,FX` is too.
#[test]
fn route_line_includes_its_express() {
    let (all, _) = run(&["jay st", "--no-alerts"], 80);
    let all = rows(&all);
    assert!(all.iter().any(|row| row.starts_with("   A ")), "{all:?}");
    let every_f: Vec<&str> = all
        .iter()
        .copied()
        .filter(|row| row.starts_with("   F"))
        .collect();
    assert_eq!(every_f.len(), 4, "{all:?}");
    let (f, _) = run(&["jay st", "-l", "F", "--no-alerts"], 80);
    assert_eq!(rows(&f), every_f);
    let (both, _) = run(&["jay st", "-l", "F,FX", "--no-alerts"], 80);
    assert_eq!(rows(&both), every_f);
    assert!(both.starts_with("Jay St-MetroTech   F   F◆ "), "{both}");
}

/// CLI-5, ALR-5: alerts don't say which of a route's trains they're about, so
/// `alerts -l FX` lists the F's, as `-l F` does.
#[test]
fn express_line_alerts_are_the_routes() {
    for args in [&["alerts"][..], &["alerts", "jay st"]] {
        let with = |line: &str| {
            let mut args = args.to_vec();
            args.extend(["-l", line]);
            run(&args, 80)
        };
        let f = with("F");
        assert!(f.0.contains("F◆  trains"), "{}", f.0);
        assert!(!f.0.contains(A_ALERT), "{}", f.0);
        let title = if args.len() == 1 {
            "Alerts · F\n"
        } else {
            "Alerts · Jay St-MetroTech (F)\n"
        };
        assert!(f.0.starts_with(title), "{}", f.0);
        for line in ["FX", "fx", "F,FX"] {
            assert_eq!(with(line), f, "{args:?} -l {line}");
        }
    }
}

/// BRD-5: with no F express in the window, each direction says when the next F
/// express is due, not the next F: with a one-minute window, an F local is due
/// sooner each way.
#[test]
fn next_express_after_the_window() {
    let board = |args: &[&str]| {
        let mut args = [&["jay st", "--window", "1", "--no-alerts"][..], args].concat();
        args.retain(|arg| !arg.is_empty());
        let (stdout, stderr) = run(&args, 80);
        assert_eq!(stderr, "");
        stdout
            .lines()
            .skip(1)
            .map(str::trim_end)
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        board(&[]),
        [
            "↑ Manhattan",
            "  No trains in the next 1 min · next in 4 min",
            "",
            "↓ Bay Ridge - 95 St · Euclid - Lefferts - Rockaways - Coney Island",
            "  No trains in the next 1 min · next in 2 min",
        ]
    );
    assert_eq!(
        board(&["-l", "FX"]),
        [
            "↑ Manhattan",
            "  No trains in the next 1 min · next in 13 min",
            "",
            "↓ Euclid - Lefferts - Rockaways - Coney Island",
            "  No trains in the next 1 min · next in 5 min",
        ]
    );
    assert_eq!(
        board(&["-l", "FX", "-d", "s"]),
        [
            "↓ Euclid - Lefferts - Rockaways - Coney Island",
            "  No trains in the next 1 min · next in 5 min",
        ]
    );
}

/// `text` with each run of whitespace as one space, so wrapped text can be matched.
fn unwrapped(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// CLI-5, CLI-16, CLI-18, CFG-2: a favorite saved with `-l fx` keeps the F express
/// alone: it's saved as `FX`, confirmed and listed with the F express's badge, its
/// direction labeled by the F's platforms, and shows only F expresses. The F stops at
/// Jay St, so there's no note that it doesn't.
#[test]
fn express_favorite() {
    let config = tempfile::tempdir().unwrap();
    let (stdout, stderr) = run_in(
        config.path(),
        &["fav", "add", "rush", "jay st", "-l", "fx", "-d", "s"],
        80,
    );
    assert_eq!(stderr, "");
    assert!(
        stdout.starts_with(
            "Saved rush → Jay St-MetroTech (F◆) ↓ Euclid - Lefferts - Rockaways - Coney Island  "
        ),
        "{stdout}"
    );
    let file = std::fs::read_to_string(config.path().join("subway").join("config.toml")).unwrap();
    assert!(file.contains("lines = [\"FX\"]\n"), "{file}");

    let (stdout, stderr) = run_in(config.path(), &["fav", "list"], 80);
    assert_eq!(stderr, "");
    assert!(
        stdout.contains(
            "rush  Jay St-MetroTech   F◆    ↓ Euclid - Lefferts - Rockaways - Coney Island"
        ),
        "{stdout}"
    );

    let (stdout, stderr) = run_in(config.path(), &["rush"], 80);
    assert_eq!(stderr, "");
    assert_eq!(rows(&stdout), ["   F◆   Coney Island-Stillwell …   5  25"]);
}

/// CLI-16: an express of a route that doesn't stop at the station gets the note, with
/// the express's badge name.
#[test]
fn express_favorite_elsewhere() {
    let config = tempfile::tempdir().unwrap();
    let (code, stdout, stderr) = run_status(
        config.path(),
        &["fav", "add", "odd", "bedford av", "-l", "FX"],
        80,
    );
    assert_eq!(code, Some(0));
    assert!(
        unwrapped(&stderr).contains("F◆ doesn't normally stop at Bedford Av (L). Saving anyway."),
        "{stderr}"
    );
    assert!(
        stdout.starts_with("Saved odd → Bedford Av (F◆)"),
        "{stdout}"
    );
    let file = std::fs::read_to_string(config.path().join("subway").join("config.toml")).unwrap();
    assert!(file.contains("lines = [\"FX\"]\n"), "{file}");
}

/// CLI-5: a line that doesn't exist is a usage error, before anything is fetched or
/// saved.
#[test]
fn unknown_line_is_an_error() {
    let config = tempfile::tempdir().unwrap();
    for args in [
        &["jay st", "-l", "F,AX"][..],
        &["jay st", "-l", "ax", "--watch"],
        &["alerts", "-l", "AX"],
        &["fav", "add", "odd", "jay st", "-l", "ax"],
    ] {
        let (code, stdout, stderr) = run_status(config.path(), args, 80);
        assert_eq!(code, Some(2), "{args:?}");
        assert_eq!(stdout, "", "{args:?}");
        assert!(
            stderr.contains("AX isn't a line; use 1 2 3"),
            "{args:?}: {stderr}"
        );
    }
    assert!(!config.path().join("subway").exists(), "nothing saved");
}

/// Writes `toml` as the config file in the config directory `config`.
fn write_config(config: &Path, toml: &str) {
    let dir = config.join("subway");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("config.toml"), toml).unwrap();
}

/// How many times the note about the favorite `name`'s unknown lines is in `stderr`.
fn unknown_line_notes(stderr: &str, name: &str) -> usize {
    unwrapped(stderr)
        .matches(&format!("Note: Favorite \"{name}\" names "))
        .count()
}

/// CFG-2, CLI-18: a hand-edited favorite naming lines that don't exist still works:
/// they're ignored with a warning wherever the favorite's lines are used, and listed
/// as written. Lines named twice, in any form, count once. A favorite left with no
/// real line shows all of them.
#[test]
fn favorite_with_unknown_lines() {
    let config = tempfile::tempdir().unwrap();
    write_config(
        config.path(),
        "[favorites.mixed]\nstation = \"A41\"\nlines = [\"fx\", \"zz\", \"F\", \"f\", \"FX\"]\n\
         [favorites.typo]\nstation = \"A41\"\nlines = [\"zz\", \"qq\"]\n",
    );

    let (stdout, stderr) = run_in(config.path(), &["fav", "list"], 80);
    assert!(
        stdout.contains("mixed  A41       F◆   ZZ   F   both"),
        "{stdout}"
    );
    assert!(
        stdout.contains("typo   A41       ZZ   QQ       both"),
        "{stdout}"
    );
    assert_eq!(
        unwrapped(&stderr),
        "Note: Favorite \"mixed\" names ZZ, which isn't a subway line; it's left out. \
         Fix the favorite in the config file above, or save it again with subway fav add. \
         Note: Favorite \"typo\" names ZZ and QQ, which aren't subway lines, so the \
         favorite shows every line. Fix the favorite in the config file above, or save it \
         again with subway fav add."
    );

    // Typed in another case, the favorite and its note are the same.
    let (_, shouted) = run_in(config.path(), &["MIXED", "--no-alerts"], 80);
    assert_eq!(unknown_line_notes(&shouted, "mixed"), 1, "{shouted}");

    let (stdout, stderr) = run_in(config.path(), &["mixed", "--no-alerts"], 80);
    assert_eq!(unknown_line_notes(&stderr, "mixed"), 1, "{stderr}");
    assert!(
        unwrapped(&stderr).contains("(subway fav list shows where)"),
        "{stderr}"
    );
    assert!(stdout.starts_with("Jay St-MetroTech   F   F◆ "), "{stdout}");
    let (every_f, _) = run(&["jay st", "-l", "F", "--no-alerts"], 80);
    assert_eq!(rows(&stdout), rows(&every_f));

    let (all, _) = run(&["jay st", "--no-alerts"], 80);
    let (stdout, stderr) = run_in(config.path(), &["typo", "--no-alerts"], 80);
    assert_eq!(unknown_line_notes(&stderr, "typo"), 1, "{stderr}");
    assert!(
        unwrapped(&stderr).contains("so the favorite shows every line."),
        "{stderr}"
    );
    assert_eq!(rows(&stdout), rows(&all));

    // With -l, the favorite's lines aren't used, so there's nothing to warn about; an
    // empty -l gives no lines, so they are, and there is.
    let (_, stderr) = run_in(config.path(), &["typo", "-l", "G", "--no-alerts"], 80);
    assert_eq!(stderr, "");
    let (_, stderr) = run_in(config.path(), &["typo", "-l", "", "--no-alerts"], 80);
    assert_eq!(unknown_line_notes(&stderr, "typo"), 1, "{stderr}");
}

/// CFG-2, ALR-5: `alerts` with a favorite warns about its unknown lines as `show`
/// does, once, and lists the alerts of its other lines.
#[test]
fn favorite_alerts_with_unknown_lines() {
    let config = tempfile::tempdir().unwrap();
    write_config(
        config.path(),
        "[favorites.mixed]\nstation = \"A41\"\nlines = [\"fx\", \"zz\"]\n",
    );
    let (code, stdout, stderr) = run_status(config.path(), &["alerts", "mixed"], 80);
    assert_eq!(code, Some(0));
    assert_eq!(unknown_line_notes(&stderr, "mixed"), 1, "{stderr}");
    assert!(
        stdout.starts_with("Alerts · Jay St-MetroTech (F)\n"),
        "{stdout}"
    );
    assert!(stdout.contains("F◆  trains"), "{stdout}");
    assert!(!stdout.contains(A_ALERT), "{stdout}");
}

/// CFG-2, CLI-9: a favorite whose station doesn't exist fails on that, without a
/// warning about its lines, which aren't used.
#[test]
fn favorite_with_unknown_station_and_lines() {
    let config = tempfile::tempdir().unwrap();
    write_config(
        config.path(),
        "[favorites.gone]\nstation = \"nowhere at all\"\nlines = [\"zz\"]\n",
    );
    let (code, stdout, stderr) = run_status(config.path(), &["gone"], 80);
    assert_eq!(code, Some(1));
    assert_eq!(stdout, "");
    assert_eq!(
        unwrapped(&stderr),
        "No station matches nowhere at all (favorite `gone`). Try a stop ID, or `subway \
         search <words>`."
    );
}

/// CLI-18, STN-9: `fav list` labels a favorite's direction by the platforms of its
/// real lines only, and draws a line that isn't one as written, even one that looks
/// like an express: `4X` isn't `4◆`.
#[test]
fn favorite_list_with_bogus_express() {
    let config = tempfile::tempdir().unwrap();
    write_config(
        config.path(),
        "[favorites.home]\nstation = \"635\"\nlines = [\"L\", \"4x\"]\ndirection = \"S\"\n",
    );
    let (stdout, _) = run_in(config.path(), &["fav", "list"], 80);
    let row = stdout
        .lines()
        .find(|line| line.starts_with("home"))
        .unwrap();
    assert!(row.ends_with("L   4X   ↓ Brooklyn"), "{stdout}");
}

/// CFG-5, CFG-2: `fav add` rewrites the file with the other favorites as they were
/// written, unknown lines included, so a typo isn't silently lost, and lines in
/// lowercase stay so.
#[test]
fn fav_add_keeps_unknown_lines() {
    let config = tempfile::tempdir().unwrap();
    write_config(
        config.path(),
        "[favorites.typo]\nstation = \"A41\"\nlines = [\"zz\", \"fx\"]\n",
    );
    let (_, stderr) = run_in(
        config.path(),
        &["fav", "add", "work", "jay st", "-l", "A"],
        80,
    );
    assert_eq!(stderr, "");
    let file = std::fs::read_to_string(config.path().join("subway").join("config.toml")).unwrap();
    assert!(file.contains("lines = [\"zz\", \"fx\"]\n"), "{file}");
    assert!(file.contains("lines = [\"A\"]\n"), "{file}");
}
