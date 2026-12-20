//! `subway follow`, end to end: one train along its trip, picked at a station or by
//! its trip ID.
//!
//! Two kinds of fixtures, as decisions about real trips need real data, and precise
//! cases need data made for them:
//!
//! - **Feeds built here** ([`synthetic_feeds`]) for the precise cases: at 14 St-Union
//!   Sq, three downtown 6s, the third listed twice, as the 1 to 7 feed lists a trip a
//!   train runs and its schedule's copy that no train runs, still at its first stop;
//!   an uptown 6; and a downtown L, so the station has several lines.
//! - **Real snapshots**: the one in `fixtures/ghosts/` (see `tests/ghosts.rs`), whose
//!   1 to 7 feed lists the trip `124450_6..N` twice, a train two stops from Pelham Bay
//!   Park and its schedule's copy, frozen at Brooklyn Bridge for an hour; and the main
//!   fixtures, for a whole L trip from Union Sq to Canarsie.

#![cfg(feature = "test-hooks")]

use std::path::Path;

use jiff::Timestamp;
use prost::Message as _;
use subway::arrivals::trip_stops;
use subway::gtfs_rt::{
    FeedEntity, FeedHeader, FeedMessage, NyctTripDescriptor, StopTimeEvent, StopTimeUpdate,
    TripDescriptor, TripUpdate,
};
use subway::render::{ColorMode, Text, TripView};
use subway::stations::complex_for_stop;
use tempfile::TempDir;

/// "Now", in Unix seconds: Friday, December 18, 2026, 21:47:32 New York time, as in
/// `tests/ghosts.rs`, whose snapshot is from then; the feeds built here are too.
const NOW: i64 = 1_797_648_452;

/// "Now" for the main fixtures, in Unix seconds: 11:23:55 on November 14, 2026.
const FIXTURES_NOW: i64 = 1_794_673_435;

/// Seconds from [`NOW`] to ten seconds into minute `minutes`, so the minutes shown are
/// `minutes`.
fn minute(minutes: i64) -> i64 {
    minutes * 60 + 10
}

/// A stop time update at `stop_id`, arriving `offset` seconds after [`NOW`].
fn stop(stop_id: &str, offset: i64) -> StopTimeUpdate {
    StopTimeUpdate {
        stop_id: Some(stop_id.to_owned()),
        arrival: Some(StopTimeEvent {
            time: Some(NOW + offset),
        }),
        departure: None,
    }
}

/// A trip's first stop, which it hasn't left: a departure `offset` seconds after
/// [`NOW`] and no arrival.
fn origin(stop_id: &str, offset: i64) -> StopTimeUpdate {
    StopTimeUpdate {
        stop_id: Some(stop_id.to_owned()),
        arrival: None,
        departure: Some(StopTimeEvent {
            time: Some(NOW + offset),
        }),
    }
}

/// A trip on `route_id`, with `is_assigned` as given, through `stops`.
fn trip(
    trip_id: &str,
    route_id: &str,
    assigned: Option<bool>,
    stops: Vec<StopTimeUpdate>,
) -> FeedEntity {
    FeedEntity {
        id: trip_id.to_owned(),
        trip_update: Some(TripUpdate {
            trip: TripDescriptor {
                trip_id: Some(trip_id.to_owned()),
                route_id: Some(route_id.to_owned()),
                nyct: Some(
                    NyctTripDescriptor {
                        is_assigned: assigned,
                    }
                    .encode_to_vec(),
                ),
            },
            stop_time_update: stops,
        }),
    }
}

/// A feed generated at [`NOW`] with `entity`.
fn feed(entity: Vec<FeedEntity>) -> FeedMessage {
    FeedMessage {
        header: FeedHeader {
            gtfs_realtime_version: "1.0".to_owned(),
            timestamp: Some(NOW.unsigned_abs()),
        },
        entity,
    }
}

/// A downtown 6 down the Lexington Av line, at Grand Central in `first` minutes and
/// two minutes apart from there, but four from 23 St to Union Sq, and at Brooklyn
/// Bridge two minutes after Canal St.
fn downtown_6(first: i64) -> Vec<StopTimeUpdate> {
    [
        ("631S", 0),
        ("632S", 2),
        ("633S", 4),
        ("634S", 6),
        ("635S", 10),
        ("636S", 12),
        ("637S", 14),
        ("638S", 16),
        ("639S", 18),
        ("640S", 20),
    ]
    .into_iter()
    .map(|(stop_id, after)| stop(stop_id, minute(first + after)))
    .collect()
}

/// The feeds built here: the 1 to 7 feed and the L's, by file name.
fn synthetic_feeds() -> Vec<(&'static str, FeedMessage)> {
    let mut schedule_copy = vec![origin("601S", -1800)];
    // Its stale times down the line: at Union Sq a minute before the train's.
    schedule_copy.extend(downtown_6(7));
    let gtfs = feed(vec![
        trip("130000_6..S01R", "6", Some(true), downtown_6(0)),
        trip("130600_6..S01R", "6", Some(true), downtown_6(2)),
        trip("129500_6..S01R", "6", None, schedule_copy),
        trip("129500_6..S01R", "6", Some(true), downtown_6(8)),
        trip(
            "130100_6..N01R",
            "6",
            Some(true),
            vec![
                stop("640N", minute(1)),
                stop("635N", minute(6)),
                stop("631N", minute(10)),
            ],
        ),
    ]);
    let l = feed(vec![trip(
        "130200_L..S",
        "L",
        Some(true),
        vec![
            stop("L03S", minute(3)),
            stop("L08S", minute(12)),
            stop("L29S", minute(40)),
        ],
    )]);
    vec![("gtfs.pb", gtfs), ("gtfs-l.pb", l)]
}

/// A directory with the feeds built here, as `SUBWAY_FIXTURES` reads it.
fn synthetic_fixtures() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (name, feed) in synthetic_feeds() {
        std::fs::write(dir.path().join(name), feed.encode_to_vec()).unwrap();
    }
    dir
}

/// The repository's fixtures, or one of its subdirectories.
fn fixtures(subdirectory: &str) -> std::path::PathBuf {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures")).join(subdirectory)
}

/// What a run of `subway` printed and how it ended.
struct Run {
    /// Its exit code.
    code: i32,
    /// What it wrote to stdout.
    stdout: String,
    /// What it wrote to stderr.
    stderr: String,
}

/// Runs `subway` with `args` on the feeds in `fixtures` at `now`, without colors,
/// `width` columns wide, with no config file.
fn run(fixtures: &Path, now: i64, args: &[&str], width: usize) -> Run {
    let config = tempfile::tempdir().unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_subway"))
        .args(args)
        .env("XDG_CONFIG_HOME", config.path())
        .env("APPDATA", config.path())
        .env("SUBWAY_FIXTURES", fixtures)
        .env("SUBWAY_NOW", now.to_string())
        .env("NO_COLOR", "1")
        .env("COLUMNS", width.to_string())
        .env_remove("COLORTERM")
        .output()
        .unwrap();
    Run {
        code: output.status.code().unwrap(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

/// [`run`], checking that it succeeded with nothing on stderr; its stdout.
fn follow(fixtures: &Path, now: i64, args: &[&str], width: usize) -> String {
    let run = run(fixtures, now, args, width);
    assert_eq!((run.code, run.stderr.as_str()), (0, ""), "{args:?}");
    run.stdout
}

/// The view the library draws of the trip `trip_id` in the feeds built here, marked
/// at the station with stop `station`, if given.
fn synthetic_view_lines(trip_id: &str, station: Option<&str>, width: usize) -> Vec<Text> {
    let feeds = synthetic_feeds();
    let (_, trip) = trip_stops(feeds.iter().map(|(_, feed)| feed), trip_id).unwrap();
    let view = TripView {
        trip: &trip,
        now: Timestamp::from_second(NOW).unwrap(),
        station: station.and_then(complex_for_stop),
        stale_minutes: None,
        failures: &[],
    };
    view.draw(width)
}

/// Lines as text, one per line, without styles.
fn plain(lines: &[Text]) -> String {
    lines.iter().map(|line| line.plain() + "\n").collect()
}

/// Lines in color, in 24-bit mode, with the escape character shown as `␛`.
fn truecolor(lines: &[Text]) -> String {
    lines
        .iter()
        .map(|line| line.render(ColorMode::TrueColor).replace('\u{1b}', "␛") + "\n")
        .collect()
}

/// `json`, parsed, after checking it's one line with `schema` 1.
fn parse(json: &str) -> serde_json::Value {
    let line = json.strip_suffix('\n').unwrap();
    assert!(!line.contains('\n'), "{json}");
    let value: serde_json::Value = serde_json::from_str(line).unwrap();
    assert_eq!(value["schema"], 1, "{json}");
    value
}

/// Picked at Union Sq on the 6 going down, the next train: its badge and destination,
/// its trip ID and each stop with the minutes until it, Union Sq marked; as the library
/// draws it, at 80 and 40 columns, with color off and in color. The escape character
/// is shown as `␛`.
#[test]
fn follow_at_a_station() {
    let dir = synthetic_fixtures();
    for width in [80, 40] {
        let text = follow(
            dir.path(),
            NOW,
            &["follow", "union sq", "-l", "6", "-d", "down"],
            width,
        );
        let lines = synthetic_view_lines("130000_6..S01R", Some("635"), width);
        assert_eq!(text, plain(&lines), "{width}");
        assert_eq!(text.matches('›').count(), 1, "{text}");
        assert!(text.contains(" ›  10  14 St-Union Sq\n"), "{text}");
        insta::with_settings!({
            description => format!("subway follow union sq -l 6 -d down at {width} columns"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("synthetic_union_sq_6_down_{width}"), text);
        });
    }
    insta::with_settings!({
        description => "subway follow union sq -l 6 -d down at 80 columns, TrueColor",
        omit_expression => true,
    }, {
        insta::assert_snapshot!(
            "synthetic_union_sq_6_down_80_truecolor",
            truecolor(&synthetic_view_lines("130000_6..S01R", Some("635"), 80))
        );
    });
}

/// `--next 2` picks the train after the next; a trip listed twice counts once, and
/// shows the copy a train runs, not the schedule's still at its first stop; past the
/// last train, there's none to follow (exit 1).
#[test]
fn next_trains() {
    let dir = synthetic_fixtures();
    let args = ["follow", "union sq", "-l", "6", "-d", "down", "--next"];
    let second = follow(dir.path(), NOW, &[&args[..], &["2"]].concat(), 80);
    assert!(second.contains("trip 130600_6..S01R\n"), "{second}");
    assert!(second.contains(" ›  12  14 St-Union Sq\n"), "{second}");

    let third = follow(dir.path(), NOW, &[&args[..], &["3"]].concat(), 80);
    assert_eq!(
        third,
        plain(&synthetic_view_lines("129500_6..S01R", Some("635"), 80))
    );
    assert!(third.contains(" ›  18  14 St-Union Sq\n"), "{third}");
    assert!(!third.contains("Pelham Bay Park"), "{third}");

    let fourth = run(dir.path(), NOW, &[&args[..], &["4"]].concat(), 80);
    assert_eq!(fourth.code, 1);
    assert_eq!(fourth.stdout, "");
    assert_eq!(
        fourth.stderr,
        "Only 3 6 trains going ↓ Downtown & Brooklyn due at 14 St-Union Sq in the next 3\n\
         hours, so there's no train 4 to follow.\n"
    );
    let none = run(
        dir.path(),
        NOW,
        &["follow", "bedford av", "-l", "G", "-d", "up"],
        80,
    );
    assert_eq!(none.code, 1);
    assert_eq!(
        none.stderr,
        "No G train going ↑ Northbound is due at Bedford Av in the next 3 hours.\n"
    );
}

/// By its trip ID, the same train as picked at the station, without a station to
/// mark; and its JSON, which has what the text shows.
#[test]
fn follow_by_trip_id() {
    let dir = synthetic_fixtures();
    let text = follow(dir.path(), NOW, &["follow", "--trip", "130600_6..S01R"], 80);
    assert_eq!(
        text,
        plain(&synthetic_view_lines("130600_6..S01R", None, 80))
    );
    assert!(!text.contains('›'), "{text}");
    let at_station = follow(
        dir.path(),
        NOW,
        &["follow", "union sq", "-l", "6", "-d", "down", "--next", "2"],
        80,
    );
    assert_eq!(text, at_station.replace('›', " "));

    let json = parse(&follow(
        dir.path(),
        NOW,
        &["follow", "--trip", "130600_6..S01R", "--json"],
        80,
    ));
    assert_eq!(json["station"], serde_json::Value::Null);
    assert_eq!(json["trip"]["trip_id"], "130600_6..S01R");
    let stops = json["trip"]["stops"].as_array().unwrap();
    assert_eq!(stops.len(), 10);
    assert!(stops.iter().all(|stop| stop["at_station"] == false));
    insta::with_settings!({
        description => "subway follow --trip 130600_6..S01R --json, indented",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("synthetic_trip_json", serde_json::to_string_pretty(&json).unwrap());
    });
}

/// The JSON of a train picked at a station names the station and marks its stop.
#[test]
fn json_at_a_station() {
    let dir = synthetic_fixtures();
    let json = parse(&follow(
        dir.path(),
        NOW,
        &["follow", "union sq", "-l", "6", "-d", "down", "--json"],
        80,
    ));
    assert_eq!(json["station"]["name"], "14 St-Union Sq");
    let marked: Vec<&serde_json::Value> = json["trip"]["stops"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|stop| stop["at_station"] == true)
        .map(|stop| &stop["stop_id"])
        .collect();
    assert_eq!(marked, ["635S"]);
    assert_eq!(json["trip"]["stops"][4]["minutes"], 10);
    assert_eq!(json["warnings"]["failed_feeds"], serde_json::json!([]));
}

/// Without one line and one direction to pick the train on, it's a usage error
/// (exit 2) that lists the station's lines and directions, before anything is fetched;
/// so is a trip ID a feed couldn't give, or `--trip` with a station.
#[test]
fn usage_errors() {
    let dir = synthetic_fixtures();
    let several = run(dir.path(), NOW, &["follow", "union sq"], 80);
    assert_eq!((several.code, several.stdout.as_str()), (2, ""));
    assert_eq!(
        several.stderr,
        "14 St-Union Sq has several lines, both ways; pick the train to follow with -l\n\
         and -d, as in `subway follow union sq -l N -d up`.\n  \
         Lines: N Q R W L 4 5 6\n  \
         Directions: up (↑ Uptown & Queens · 8 Av · Uptown & The Bronx), down (↓\n\
         Downtown & Brooklyn · Brooklyn)\n"
    );
    let lines = run(dir.path(), NOW, &["follow", "union sq", "-d", "down"], 80);
    assert_eq!(lines.code, 2);
    assert!(
        lines.stderr.starts_with(
            "14 St-Union Sq has several lines; pick the train to follow with -l, as in\n\
             `subway follow union sq -l N -d down`."
        ),
        "{}",
        lines.stderr
    );
    // Nothing is fetched first: a missing feed directory changes nothing.
    let empty = tempfile::tempdir().unwrap();
    assert_eq!(
        run(empty.path(), NOW, &["follow", "union sq"], 80).stderr,
        several.stderr
    );

    for args in [
        &["follow", "--trip", "130600 6..S01R"][..],
        &["follow", "--trip", ""],
        &["follow", "--trip", &"1".repeat(65)],
        &["follow", "--trip", "130600_6..S01R\u{1b}[2J"],
        &["follow", "union sq", "--trip", "130600_6..S01R"],
        &["follow", "-l", "6", "--trip", "130600_6..S01R"],
        &["follow", "union sq", "-l", "6", "-d", "down", "--next", "0"],
        &[
            "follow", "union sq", "-l", "6", "-d", "down", "--next", "11",
        ],
    ] {
        let run = run(dir.path(), NOW, args, 80);
        assert_eq!(
            (run.code, run.stdout.as_str()),
            (2, ""),
            "{args:?}: {}",
            run.stderr
        );
        assert!(
            run.stderr.starts_with("error: "),
            "{args:?}: {}",
            run.stderr
        );
        assert!(!run.stderr.contains('\u{1b}'), "{args:?}: {}", run.stderr);
    }
    let invalid = run(dir.path(), NOW, &["follow", "--trip", "a b"], 80);
    assert!(
        invalid.stderr.contains(
            "use a trip ID as `subway <station> --trips` shows it: 1 to 64 printable ASCII \
             characters, without spaces"
        ),
        "{}",
        invalid.stderr
    );
    let help = run(dir.path(), NOW, &["follow"], 80);
    assert_eq!(help.code, 2);
    assert!(
        help.stdout.contains(
            "Usage: subway follow <STATION>... [-l <LINE>] [-d <DIRECTION>] [OPTIONS]\n       \
             subway follow --trip <TRIP_ID> [OPTIONS]\n"
        ),
        "{}",
        help.stdout
    );
    // Both forms are in the usage a conflict prints too.
    let conflict = run(
        dir.path(),
        NOW,
        &["follow", "union sq", "--trip", "130600_6..S01R"],
        80,
    );
    assert!(
        conflict.stderr.contains("subway follow --trip <TRIP_ID>"),
        "{}",
        conflict.stderr
    );
}

/// `subway follow` takes a station or a stop ID, not a favorite: words that match no
/// station are an error (exit 1) that says so, since they may be a favorite's name.
#[test]
fn not_a_favorite() {
    let dir = synthetic_fixtures();
    let run = run(
        dir.path(),
        NOW,
        &["follow", "home", "-l", "6", "-d", "down"],
        80,
    );
    assert_eq!((run.code, run.stdout.as_str()), (1, ""));
    assert_eq!(
        run.stderr,
        "No station matches home. Try a stop ID, or `subway search <words>`.\n\
         `subway follow` takes a station or stop ID, not a favorite.\n"
    );
}

/// A trip ID no feed has is an error (exit 1) that says it isn't in the feeds, and,
/// when some feeds didn't load, which, since it may be in one of them.
#[test]
fn unknown_trip() {
    let dir = synthetic_fixtures();
    let unknown = run(dir.path(), NOW, &["follow", "--trip", "999999_6..S"], 80);
    assert_eq!((unknown.code, unknown.stdout.as_str()), (1, ""));
    assert_eq!(
        unknown.stderr,
        "Trip 999999_6..S isn't in the MTA's realtime feeds. It may have ended, or not be\n\
         running yet. `subway <station> --trips` shows the trips due at a station.\n"
    );
    std::fs::write(dir.path().join("gtfs-l.pb"), "not a feed").unwrap();
    let partly = run(dir.path(), NOW, &["follow", "--trip", "999999_6..S"], 80);
    assert_eq!(partly.code, 1);
    assert!(
        partly
            .stderr
            .starts_with("Trip 999999_6..S isn't in the MTA's realtime feeds that loaded; couldn't load L\n(bad data)."),
        "{}",
        partly.stderr
    );
    // A trip in a feed that loaded is still followed, with a warning.
    let text = follow(dir.path(), NOW, &["follow", "--trip", "130600_6..S01R"], 80);
    assert!(text.contains("\n⚠ Couldn't load L (bad data)\n"), "{text}");
}

/// The real snapshot lists `124450_6..N` twice: the train, two stops from Pelham Bay
/// Park, and its schedule's copy, still at Brooklyn Bridge an hour after it was due to
/// leave. `--trip` follows the train.
#[test]
fn recorded_trip_listed_twice() {
    let text = follow(
        &fixtures("ghosts"),
        NOW,
        &["follow", "--trip", "124450_6..N"],
        80,
    );
    assert_eq!(
        text,
        " 6   Pelham Bay Park                                            updated 21:47:32\n\
         trip 124450_6..N\n     \
         1  Buhre Av\n     \
         3  Pelham Bay Park\n"
    );
}

/// The main fixtures: the next downtown L at Union Sq, all the way to Canarsie, at 80
/// columns.
#[test]
fn recorded_l_trip() {
    let text = follow(
        &fixtures(""),
        FIXTURES_NOW,
        &["follow", "union sq", "-l", "L", "-d", "down"],
        80,
    );
    assert!(text.starts_with(" L   Canarsie-Rockaway Pkwy "), "{text}");
    insta::with_settings!({
        description => "subway follow union sq -l L -d down at 80 columns",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("recorded_union_sq_l_down_80", text);
    });
}

/// ARR-3: feed text in a followed trip is untrusted: a route ID or stop ID with an
/// escape sequence never reaches the output, in text or JSON. The route is `?`, and
/// each such stop is a `?` with no stop ID.
#[test]
fn hostile_feed_text() {
    let hostile = feed(vec![trip(
        "130000_6..S01R",
        "6\u{1b}]0;pwned\u{7}",
        Some(true),
        vec![
            stop("635S", minute(1)),
            stop("636S\u{1b}[2J", minute(3)),
            stop("\u{9b}31m", minute(5)),
        ],
    )]);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("gtfs.pb"), hostile.encode_to_vec()).unwrap();
    let text = follow(dir.path(), NOW, &["follow", "--trip", "130000_6..S01R"], 80);
    assert!(
        !text.chars().any(|c| c.is_control() && c != '\n'),
        "{text:?}"
    );
    assert!(text.starts_with(" ?   "), "{text}");
    assert!(
        text.ends_with("     1  14 St-Union Sq\n     3  ?\n     5  ?\n"),
        "{text}"
    );
    let json = follow(
        dir.path(),
        NOW,
        &["follow", "--trip", "130000_6..S01R", "--json"],
        80,
    );
    assert!(
        !json.chars().any(|c| c.is_control() && c != '\n'),
        "{json:?}"
    );
    let json = parse(&json);
    assert_eq!(json["trip"]["line"], serde_json::Value::Null);
    let stop_ids: Vec<&serde_json::Value> = json["trip"]["stops"]
        .as_array()
        .unwrap()
        .iter()
        .map(|stop| &stop["stop_id"])
        .collect();
    assert_eq!(
        stop_ids,
        [
            &serde_json::json!("635S"),
            &serde_json::Value::Null,
            &serde_json::Value::Null
        ]
    );
}

/// The recorded ghost `130000_6..N03R`, still at Brooklyn Bridge 7½ minutes after it
/// was due to leave, with its times at Astor Pl and Union Sq passed: its `now` row is
/// Brooklyn Bridge, where it is, not the last stop it was due at; picked at Union Sq,
/// that stop keeps its marked row, with when it was due there rather than `now`.
#[test]
fn recorded_ghost_is_at_its_first_stop() {
    let ghosts = fixtures("ghosts");
    let text = follow(&ghosts, NOW, &["follow", "--trip", "130000_6..N03R"], 80);
    let rows: Vec<&str> = text.lines().filter(|line| line.starts_with("  ")).collect();
    assert_eq!(
        rows[..2],
        [
            "   now  Brooklyn Bridge-City Hall",
            "     1  23 St-Baruch College"
        ]
    );
    insta::with_settings!({
        description => "subway follow --trip 130000_6..N03R at 80 columns, the recorded ghost",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("recorded_ghost_80", text);
    });
    let picked = follow(
        &ghosts,
        NOW,
        &["follow", "union sq", "-l", "6", "-d", "up"],
        80,
    );
    assert!(
        picked.contains("   now  Brooklyn Bridge-City Hall\n ›   -  14 St-Union Sq, due "),
        "{picked}"
    );
}
