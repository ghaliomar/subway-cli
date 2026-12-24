//! `subway follow`, end to end: one train along its trip, picked at a station or by
//! its trip ID.
//!
//! Two kinds of fixtures, as decisions about real trips need real data, and precise
//! cases need data made for them:
//!
//! - **Feeds built here** ([`synthetic_feeds`]) for the precise cases: at 14 St-Union
//!   Sq, three downtown 6s, the third listed twice, as the 1 to 7 feed lists a trip a
//!   train runs and its schedule's copy that no train runs, still at its first stop;
//!   three uptown 6s, one with a train assigned, and two without, still at Brooklyn
//!   Bridge, 6 minutes late, a likely ghost, and 3 minutes late; and a downtown L, so
//!   the station has several lines. The feed says where the first two downtown trains
//!   are, one at Grand Central and one on its way to 59 St, and not where the third is.
//! - **Real snapshots**: the one in `fixtures/ghosts/` (see `tests/ghosts.rs`), whose
//!   1 to 7 feed lists the trip `124450_6..N` twice, a train two stops from Pelham Bay
//!   Park and its schedule's copy, frozen at Brooklyn Bridge for an hour; the main
//!   fixtures, for a whole L trip from Union Sq to Canarsie; and three in
//!   `fixtures/follow/`, for watch mode, unmodified copies of 1 to 7 feeds from the
//!   24-hour recording of December 18 to 19, 2026, fetched on Saturday, December 19:
//!   `1/gtfs.pb` is `gtfs-1797672518.pb`, fetched at 04:28:38 New York time, its
//!   header saying 04:28:34; `2/gtfs.pb` is `gtfs-1797672548.pb`, 04:29:08 (header
//!   04:29:04), the next snapshot; and `3/gtfs.pb` is `gtfs-1797672639.pb`, 04:30:39
//!   (header 04:30:34), three snapshots later. Between the first two, the MTA renamed
//!   the downtown 6 `023950_6..S01R`, then at 125 St, to `023950_6..S`, as it does to
//!   most trips whose ID changes mid-trip; and the uptown 2 `017350_2..N` left the
//!   feed, to come back under the same ID in the third, two minutes later ([`NOW`]s
//!   of their own, [`RECORDED`]). Two more there are consecutive snapshots from 03:25
//!   that morning: `4/gtfs.pb` is `gtfs-1797668734.pb`, fetched at 03:25:34 (header
//!   03:25:31), and `5/gtfs.pb` is `gtfs-1797668765.pb`, 03:26:05 (header 03:26:01).
//!   Between them, the downtown 1 `008600_1..S03R`, due at 96 St in 19 seconds, left
//!   the feed, and the trip `020700_1..S03R`, new, starting at 96 St 70 seconds after
//!   that, took over from it, with another ID altogether, as the MTA does when it
//!   gives a train a new trip mid-line ([`REASSIGNED`]).

#![cfg(feature = "test-hooks")]

use std::io::{BufRead as _, Read};
use std::path::Path;
use std::process::Child;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use jiff::Timestamp;
use prost::Message as _;
use subway::alerts::{self, relevant_to_train};
use subway::arrivals::{PassedStop, TripStop, trip_stops};
use subway::commands::follow::next_train;
use subway::direction::Direction;
use subway::feeds::{FEEDS, FeedSet};
use subway::gtfs_rt::{
    FeedEntity, FeedHeader, FeedMessage, NyctTripDescriptor, StopTimeEvent, StopTimeUpdate,
    TripDescriptor, TripUpdate, VehiclePosition, VehicleStopStatus,
};
use subway::render::{ColorMode, Text, TripView};
use subway::stations::complex_for_stop;
use subway::trips::{Followed, Match, Status};
use tempfile::TempDir;

/// "Now", in Unix seconds: Friday, December 18, 2026, 21:47:32 New York time, as in
/// `tests/ghosts.rs`, whose snapshot is from then; the feeds built here are too.
const NOW: i64 = 1_797_648_452;

/// "Now" for the main fixtures, in Unix seconds: 11:23:55 on November 14, 2026.
const FIXTURES_NOW: i64 = 1_794_673_435;

/// The header times of the snapshots in `fixtures/follow/`, in Unix seconds, in
/// order: 04:28:34, 04:29:04 and 04:30:34 on December 19, 2026.
const RECORDED: [i64; 3] = [1_797_672_514, 1_797_672_544, 1_797_672_634];

/// The header times of `fixtures/follow/4` and `5`, in Unix seconds: 03:25:31 and
/// 03:26:01 on December 19, 2026.
const REASSIGNED: [i64; 2] = [1_797_668_731, 1_797_668_761];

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
        vehicle: None,
    }
}

/// Where the train of `trip_id` is: `status` at `stop_id`, the stop in place `sequence`
/// on its run, counting from 1.
fn vehicle(trip_id: &str, status: VehicleStopStatus, stop_id: &str, sequence: u32) -> FeedEntity {
    let position = VehiclePosition {
        trip: Some(TripDescriptor {
            trip_id: Some(trip_id.to_owned()),
            route_id: None,
            nyct: None,
        }),
        current_stop_sequence: Some(sequence),
        current_status: Some(status.into()),
        stop_id: Some(stop_id.to_owned()),
    };
    FeedEntity {
        id: format!("{trip_id} vehicle"),
        trip_update: None,
        vehicle: Some(position.encode_to_vec()),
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
/// Bridge two minutes after Canal St; and before Grand Central, at the stops from 86 St
/// that it still has to make.
fn downtown_6(first: i64) -> Vec<StopTimeUpdate> {
    [
        ("626S", -7),
        ("627S", -5),
        ("628S", -3),
        ("629S", -2),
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
    .filter(|(_, after)| first + after >= 0)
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
        vehicle("130000_6..S01R", VehicleStopStatus::StoppedAt, "631S", 23),
        trip("130600_6..S01R", "6", Some(true), downtown_6(2)),
        vehicle("130600_6..S01R", VehicleStopStatus::InTransitTo, "629S", 22),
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
                stop("601N", minute(55)),
            ],
        ),
        // No train assigned, 6 minutes late leaving Brooklyn Bridge: a likely ghost.
        trip(
            "129900_6..N03R",
            "6",
            None,
            vec![
                origin("640N", -360),
                stop("635N", minute(4)),
                stop("631N", minute(9)),
                stop("608N", minute(34)),
            ],
        ),
        // No train assigned, 3 minutes late: not a likely ghost yet.
        trip(
            "130300_6..N03R",
            "6",
            None,
            vec![
                origin("640N", -180),
                stop("635N", minute(8)),
                stop("631N", minute(13)),
                stop("608N", minute(38)),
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

/// The alerts feed beside the feeds built here, with none in effect.
const NO_ALERTS: &str = r#"{"entity": []}"#;

/// A directory with the feeds built here, as `SUBWAY_FIXTURES` reads it, and
/// [`NO_ALERTS`].
fn synthetic_fixtures() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("alerts.json"), NO_ALERTS).unwrap();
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
    run_sequence(&[fixtures], &[now], args, width)
}

/// [`run`], with the feeds of each refresh in the next of `fixtures`, at the next of
/// `times`, as watch mode reads them with test hooks.
fn run_sequence(fixtures: &[&Path], times: &[i64], args: &[&str], width: usize) -> Run {
    run_configured(fixtures, times, args, width, None)
}

/// How long a run may take before the test fails, rather than hang: watch mode that
/// doesn't end when it should would run until killed.
const RUN_LIMIT: Duration = Duration::from_secs(90);

/// [`run_sequence`], with a config file holding `config`, if it's given. Fails the test
/// if the run takes longer than [`RUN_LIMIT`], after killing it.
fn run_configured(
    fixtures: &[&Path],
    times: &[i64],
    args: &[&str],
    width: usize,
    config: Option<&str>,
) -> Run {
    let dir = tempfile::tempdir().unwrap();
    if let Some(text) = config {
        std::fs::create_dir_all(dir.path().join("subway")).unwrap();
        std::fs::write(dir.path().join("subway").join("config.toml"), text).unwrap();
    }
    let times: Vec<String> = times.iter().map(ToString::to_string).collect();
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_subway"))
        .args(args)
        .env("XDG_CONFIG_HOME", dir.path())
        .env("APPDATA", dir.path())
        .env("SUBWAY_FIXTURES", std::env::join_paths(fixtures).unwrap())
        .env("SUBWAY_NOW", times.join(","))
        .env("NO_COLOR", "1")
        .env("COLUMNS", width.to_string())
        .env_remove("COLORTERM")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let read = |mut stream: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut text = String::new();
            stream.read_to_string(&mut text).unwrap();
            text
        })
    };
    let stdout = read(Box::new(child.stdout.take().unwrap()));
    let stderr = read(Box::new(child.stderr.take().unwrap()));
    let code = exit_code(&mut child, args);
    Run {
        code,
        stdout: stdout.join().unwrap(),
        stderr: stderr.join().unwrap(),
    }
}

/// The exit code `child`, running `subway` with `args`, ends with. Fails the test if it
/// takes longer than [`RUN_LIMIT`] from now, after killing it.
fn exit_code(child: &mut Child, args: &[&str]) -> i32 {
    let deadline = Instant::now() + RUN_LIMIT;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status.code().unwrap();
        }
        if Instant::now() > deadline {
            child.kill().unwrap();
            panic!("{args:?} didn't end within {RUN_LIMIT:?}");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// [`run`], checking that it succeeded with nothing on stderr; its stdout.
fn follow(fixtures: &Path, now: i64, args: &[&str], width: usize) -> String {
    let run = run(fixtures, now, args, width);
    assert_eq!((run.code, run.stderr.as_str()), (0, ""), "{args:?}");
    run.stdout
}

/// The view the library draws of the trip `trip_id` in the feeds built here, picked at the
/// station with stop `station`, if given, on its line and in its direction, with the next
/// train there, put together as `subway follow` does.
fn synthetic_view_lines(trip_id: &str, station: Option<&str>, width: usize) -> Vec<Text> {
    let feeds = synthetic_feeds();
    let now = Timestamp::from_second(NOW).unwrap();
    let (index, trip) = trip_stops(feeds.iter().map(|(_, feed)| feed), trip_id, now).unwrap();
    let followed = Followed::found(trip, &feeds[index].1, now);
    let trip = &followed.trip;
    let alerts = alerts::parse(NO_ALERTS.as_bytes()).unwrap();
    let ahead: Vec<&str> = trip.stops.iter().map(TripStop::platform).collect();
    let passed: Vec<&str> = followed.passed.iter().map(PassedStop::platform).collect();
    let relevant = relevant_to_train(&alerts, now, &trip.route, trip.direction, &ahead, &passed);
    let way = match trip.direction.unwrap() {
        Direction::North => "up",
        Direction::South => "down",
    };
    let set = FeedSet::from_responses(feeds.iter().map(|(name, feed)| {
        let name = name.strip_suffix(".pb").unwrap_or(name);
        let source = FEEDS.iter().find(|source| source.name == name).unwrap();
        (source, Ok(feed.encode_to_vec()))
    }));
    let station = station.and_then(complex_for_stop);
    let ids = std::collections::HashSet::from([trip_id.to_owned()]);
    let next = station.and_then(|station| {
        let line = (trip.route.as_str(), trip.direction.unwrap());
        next_train(&followed, station, line, &ids, None, &set, now)
    });
    let view = TripView {
        followed: &followed,
        now,
        station,
        stale_minutes: None,
        retrying_every: None,
        failures: &[],
        alerts: Some(&relevant),
        hint: &format!("subway alerts -l {} -d {way}", trip.route),
        all_stops: false,
        next: next.as_ref(),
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

/// The views watch mode shows with `args`, `width` columns wide, of the refreshes from the
/// feeds in each of `fixtures` at each of `times`, as [`run_sequence`] runs it, for a train
/// whose trip doesn't end there: once it has shown one more, as from the last feeds again,
/// it's stopped. Fails the test if a view takes longer than [`RUN_LIMIT`].
fn watch_frames(fixtures: &[&Path], times: &[i64], args: &[&str], width: usize) -> Vec<String> {
    let config = tempfile::tempdir().unwrap();
    let times: Vec<String> = times.iter().map(ToString::to_string).collect();
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_subway"))
        .args(args)
        .env("XDG_CONFIG_HOME", config.path())
        .env("APPDATA", config.path())
        .env("SUBWAY_FIXTURES", std::env::join_paths(fixtures).unwrap())
        .env("SUBWAY_NOW", times.join(","))
        .env("NO_COLOR", "1")
        .env("COLUMNS", width.to_string())
        .env_remove("COLORTERM")
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = std::io::BufReader::new(child.stdout.take().unwrap());
    let (send, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in stdout.lines() {
            let _ = send.send(line.unwrap() + "\n");
        }
    });
    let mut output = String::new();
    loop {
        let Ok(line) = lines.recv_timeout(RUN_LIMIT) else {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{args:?}: no more views within {RUN_LIMIT:?}:\n{output}");
        };
        output.push_str(&line);
        if frames(&output).len() > times.len() {
            child.kill().unwrap();
            let _ = child.wait();
            let mut views = frames(&output);
            views.truncate(times.len());
            return views;
        }
    }
}

/// The views in `output`, from watch mode off a terminal, each after a blank line: a view
/// has blank lines of its own, so they're split where each starts, at its header, the only
/// line that ends with a time to the second.
fn frames(output: &str) -> Vec<String> {
    let is_time = |word: &str| word.len() == 8 && word.matches(':').count() == 2;
    let mut frames: Vec<String> = Vec::new();
    for line in output.lines() {
        if line.rsplit(' ').next().is_some_and(is_time) {
            // The blank line before it is between the two.
            if let Some(last) = frames.last_mut() {
                assert_eq!(last.pop(), Some('\n'), "{output}");
            }
            frames.push(String::new());
        }
        let frame = frames.last_mut().expect("a header first");
        frame.push_str(line);
        frame.push('\n');
    }
    frames
}

/// `json`, parsed, after checking it's one line with `schema` 1.
fn parse(json: &str) -> serde_json::Value {
    let line = json.strip_suffix('\n').unwrap();
    assert!(!line.contains('\n'), "{json}");
    let value: serde_json::Value = serde_json::from_str(line).unwrap();
    assert_eq!(value["schema"], 1, "{json}");
    value
}

/// Picked at Union Sq on the 6 going down, the next train: it's at Grand Central, four
/// stops away, with the minutes until each stop, and Union Sq is the rider's; as the
/// library draws it, at 80 and 40 columns, with color off and in color. The escape
/// character is shown as `␛`.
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
        // One stop is the rider's, one has the train, and each says so on the track.
        for once in ["◉   14 St-Union Sq ", "  your stop", "train is here"] {
            assert_eq!(text.matches(once).count(), 1, "{once}: {text}");
        }
        let train = text.lines().find(|line| line.contains("train is here"));
        assert!(train.unwrap().starts_with("  6   Grand Central"), "{text}");
        // The headline has the train's place too, on a line of its own where it's narrow.
        let headline = if width == 80 {
            "\n10 min to 14 St-Union Sq · at Grand Central-42 St\n"
        } else {
            "\n10 min to 14 St-Union Sq\nat Grand Central-42 St\n"
        };
        assert!(text.contains(headline), "{text}");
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

/// Checks `text`, what `subway follow union sq -l 6 -d down` with `more` prints at 80
/// columns, against the snapshot `name`.
fn snapshot_80(name: &str, more: &str, text: &str) {
    insta::with_settings!({
        description => format!("subway follow union sq -l 6 -d down {more} at 80 columns"),
        omit_expression => true,
    }, {
        insta::assert_snapshot!(name.to_owned(), text);
    });
}

/// `--next 2` picks the train after the next; a trip listed twice counts once, and
/// shows the copy a train runs, not the schedule's still at its first stop, as the next
/// train under it does; past the last train, there's none to follow (exit 1).
#[test]
fn next_trains() {
    let dir = synthetic_fixtures();
    let args = ["follow", "union sq", "-l", "6", "-d", "down", "--next"];
    // On its way to 59 St, so more than four stops away: some between aren't shown.
    let second = follow(dir.path(), NOW, &[&args[..], &["2"]].concat(), 80);
    assert_eq!(
        second,
        plain(&synthetic_view_lines("130600_6..S01R", Some("635"), 80))
    );
    assert!(second.contains("\n12 min to 14 St-Union Sq "), "{second}");
    assert!(
        second.contains("\n  6   on its way\n  ●   59 St "),
        "{second}"
    );
    // The next is the one after it, which the feed lists twice: the copy a train runs counts,
    // not the schedule's, which should have left its first stop half an hour ago.
    assert!(
        second.ends_with("\n\nNext 6 at your stop in 18 min\n"),
        "{second}"
    );
    snapshot_80("synthetic_on_its_way_80", "--next 2", &second);

    // The feed doesn't say where this one is, and the view doesn't guess.
    let third = follow(dir.path(), NOW, &[&args[..], &["3"]].concat(), 80);
    assert_eq!(
        third,
        plain(&synthetic_view_lines("129500_6..S01R", Some("635"), 80))
    );
    assert!(third.contains("\n18 min to 14 St-Union Sq "), "{third}");
    assert!(third.contains("\n  6   position unknown\n"), "{third}");
    assert!(!third.contains("Pelham Bay Park"), "{third}");
    snapshot_80("synthetic_position_unknown_80", "--next 3", &third);

    let fourth = run(dir.path(), NOW, &[&args[..], &["4"]].concat(), 80);
    assert_eq!(fourth.code, 1);
    assert_eq!(fourth.stdout, "");
    assert_eq!(
        fourth.stderr,
        "The MTA's data lists only 3 trains on the 6 going ↓ Downtown & Brooklyn due at\n\
         14 St-Union Sq in the next 3 hours, so there's no train 4 to follow. The MTA may\n\
         list one later.\n"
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
        "The G doesn't normally stop at Bedford Av; the L does. The MTA's data lists no G\n\
         train going ↑ Northbound due at Bedford Av in the next 3 hours.\n"
    );
}

/// Without a train to pick, the message says what the MTA's data lists, not that no train
/// is due: it can list one later that's due in the same hours, and the feed that has it
/// may be one that didn't load, which the message names.
#[test]
fn no_train_is_what_the_data_lists() {
    let dir = synthetic_fixtures();
    let args = ["follow", "145 st", "-l", "B", "-d", "up"];
    let none = run(dir.path(), NOW, &args, 80);
    assert_eq!((none.code, none.stdout.as_str()), (1, ""));
    assert_eq!(
        none.stderr,
        "The MTA's data lists no B train going ↑ Uptown & The Bronx due at 145 St in the\n\
         next 3 hours. The MTA may list one later.\n"
    );
    std::fs::write(dir.path().join("gtfs-bdfm.pb"), "not a feed").unwrap();
    let partly = run(dir.path(), NOW, &args, 80);
    assert_eq!((partly.code, partly.stdout.as_str()), (1, ""));
    assert_eq!(
        partly.stderr,
        "The MTA's data lists no B train going ↑ Uptown & The Bronx due at 145 St in the\n\
         next 3 hours. Some of it couldn't be loaded, so a train may be missing: B D F M\n\
         (bad data).\n"
    );
}

/// Where a line's trains end, there's none to catch, and the error (exit 1) says so,
/// rather than that none is due, with a command that follows one on its way there: at 8 Av,
/// where the L ends, and at Brooklyn Bridge, where the 6 does though the 4 goes on, by the
/// name the 6's platform has.
#[test]
fn trains_that_end_at_the_station() {
    // The time of the saved feeds, as in the board's tests.
    let now = 1_794_673_435;
    for (args, message, last) in [
        (
            &["follow", "8 av", "-l", "L", "-d", "up"][..],
            "L trains going ↑ end at 8 Av, so there's none to catch there. To follow one on\n\
             its way there, pick it at an earlier stop, as in `subway follow L02 -l L -d up`\n\
             for 6 Av.\n",
            "L01N",
        ),
        (
            &["follow", "brooklyn", "bridge", "-l", "6", "-d", "down"],
            "The 6 trains going ↓ in the MTA's data all end at Brooklyn Bridge-City Hall, so\n\
             it lists none to catch there. To follow one on its way there, pick it at an\n\
             earlier stop, as in `subway follow 639 -l 6 -d down` for Canal St.\n",
            "640S",
        ),
    ] {
        let error = run(&fixtures(""), now, args, 80);
        assert_eq!((error.code, error.stdout.as_str()), (1, ""));
        assert_eq!(error.stderr, message);
        let command = suggested(&error.stderr);
        let mut args: Vec<&str> = command.iter().map(String::as_str).collect();
        args.push("--json");
        let json = parse(&follow(&fixtures(""), now, &args, 80));
        let stops = json["trip"]["stops"].as_array().unwrap();
        assert_eq!(stops.last().unwrap()["stop_id"], last);
    }
}

/// The trip IDs that `subway follow 635 -l 6 -d down` picks from `feed` with `--next` 1,
/// 2 and so on, and its stderr once there's none.
fn next_trips(feed: &FeedMessage) -> (Vec<String>, String) {
    let dir = synthetic_fixtures();
    std::fs::write(dir.path().join("gtfs.pb"), feed.encode_to_vec()).unwrap();
    let mut picked = Vec::new();
    for next in 1..=10 {
        let next = next.to_string();
        let args = ["follow", "635", "-l", "6", "-d", "down", "--next", &next];
        let run = run(dir.path(), NOW, &[&args[..], &["--json"]].concat(), 80);
        if run.code != 0 {
            return (picked, run.stderr.replace('\n', " "));
        }
        let json = parse(&run.stdout);
        picked.push(json["trip"]["trip_id"].as_str().unwrap().to_owned());
    }
    panic!("never ends: {picked:?}");
}

/// The next train is the next one that hasn't left the station, by where the feed says it
/// is: not one that has gone on to the next stop, though it was due 5 seconds ago and its
/// trip still lists the station, nor one far past it that's still due there; but one
/// that's standing there, due as long ago, is. `--next 2` counts from it.
#[test]
fn a_train_that_has_left_isnt_the_next() {
    let stops = |first: i64| {
        vec![
            stop("635S", first),
            stop("636S", first + 60),
            stop("640S", first + 600),
        ]
    };
    let left = || {
        vec![
            trip("130000_6..S01R", "6", Some(true), stops(-5)),
            vehicle("130000_6..S01R", VehicleStopStatus::StoppedAt, "636S", 29),
            trip("130100_6..S01R", "6", Some(true), stops(90)),
            vehicle("130100_6..S01R", VehicleStopStatus::StoppedAt, "640S", 33),
        ]
    };
    let later = [
        trip("130400_6..S01R", "6", Some(true), stops(240)),
        vehicle("130400_6..S01R", VehicleStopStatus::InTransitTo, "635S", 28),
        // The feed doesn't say where this one is.
        trip("130800_6..S01R", "6", Some(true), stops(480)),
    ];
    let standing = [
        trip("129900_6..S01R", "6", Some(true), stops(-5)),
        vehicle("129900_6..S01R", VehicleStopStatus::StoppedAt, "635S", 28),
    ];

    let (picked, none) = next_trips(&feed([&left()[..], &later].concat()));
    assert_eq!(picked, ["130400_6..S01R", "130800_6..S01R"]);
    assert!(
        none.starts_with("The MTA's data lists only 2 trains on the 6 going"),
        "{none}"
    );

    let (picked, _) = next_trips(&feed([&left()[..], &later, &standing].concat()));
    assert_eq!(
        picked,
        ["129900_6..S01R", "130400_6..S01R", "130800_6..S01R"]
    );

    let (picked, none) = next_trips(&feed(left()));
    assert_eq!(picked, [""; 0]);
    assert!(
        none.starts_with("The MTA's data lists no 6 train going"),
        "{none}"
    );
}

/// The recorded snapshot in `fixtures/ghosts/` has an uptown C, `126350_C..N04X006`, due
/// at Times Sq 9 seconds ago that's already at 50 St: the board still lists it, but the
/// next C to follow is the one after it.
#[test]
fn recorded_train_that_has_left() {
    let ghosts = fixtures("ghosts");
    let at = ["times sq", "-l", "C", "-d", "up", "--no-alerts"];
    let board = follow(&ghosts, NOW, &[&at[..], &["--trips"]].concat(), 80);
    assert!(board.contains("126350_C..N04X006"), "{board}");
    let picked = |next| {
        let args = [&["follow"], &at[..], &["--json", "--next", next]].concat();
        parse(&follow(&ghosts, NOW, &args, 80))["trip"]["trip_id"].clone()
    };
    assert_eq!(picked("1"), "127450_C..N");
    assert_eq!(picked("2"), "128650_C..N");
}

/// By its trip ID, the same train as picked at the station, without a stop that's the
/// rider's: its headline is about its next stop and its last; and its JSON, which has
/// what the text shows.
#[test]
fn follow_by_trip_id() {
    let dir = synthetic_fixtures();
    let text = follow(dir.path(), NOW, &["follow", "--trip", "130600_6..S01R"], 80);
    assert_eq!(
        text,
        plain(&synthetic_view_lines("130600_6..S01R", None, 80))
    );
    assert!(!text.contains('◉') && !text.contains("your stop"), "{text}");
    assert_eq!(
        text.lines().nth(1),
        Some("Next stop 59 St in <1 min · last stop Brooklyn Bridge-City Hall in 22 min")
    );
    let json = parse(&follow(
        dir.path(),
        NOW,
        &["follow", "--trip", "130600_6..S01R", "--json"],
        80,
    ));
    assert_eq!(json["station"], serde_json::Value::Null);
    assert_eq!(json["trip"]["trip_id"], "130600_6..S01R");
    let stops = json["trip"]["stops"].as_array().unwrap();
    assert_eq!(stops.len(), 11);
    assert_eq!(json["trip"]["position"], "on_the_way");
    assert!(stops.iter().all(|stop| stop["picked"] == false));
    insta::with_settings!({
        description => "subway follow --trip 130600_6..S01R --json, indented",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("synthetic_trip_json", serde_json::to_string_pretty(&json).unwrap());
    });

    // Picked at the station, it's the same train, but for the stop that's picked.
    let mut at_station = parse(&follow(
        dir.path(),
        NOW,
        &[
            "follow", "union sq", "-l", "6", "-d", "down", "--next", "2", "--json",
        ],
        80,
    ));
    assert_eq!(at_station["trip"]["stops"][5]["picked"], true);
    at_station["trip"]["stops"][5]["picked"] = false.into();
    assert_eq!(at_station["trip"], json["trip"]);
}

/// The JSON of a train picked at a station names the station and says which stop is
/// at it, and has the next train due there, with the MTA's time for it and whether a train
/// is assigned to it; by its trip ID,
/// there's no station, and `next_at_station` is `null`.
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
    let picked: Vec<&serde_json::Value> = json["trip"]["stops"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|stop| stop["picked"] == true)
        .map(|stop| &stop["stop_id"])
        .collect();
    assert_eq!(picked, ["635S"]);
    assert_eq!(json["trip"]["stops"][4]["minutes"], 10);
    assert_eq!(json["warnings"]["failed_feeds"], serde_json::json!([]));
    assert_eq!(
        json["next_at_station"],
        serde_json::json!({
            "trip_id": "130600_6..S01R",
            "time": "2026-12-18T21:59:42-05:00",
            "minutes": 12,
            "likely_ghost": false,
            "assigned": true,
        })
    );
    // In the ghosts snapshot, the next uptown 6 at Union Sq after the one 5 minutes away is
    // the recorded ghost: its time is the MTA's, already past, though the text counts it from
    // now, as it's late leaving its first stop.
    let up = [
        "follow",
        "union sq",
        "-l",
        "6",
        "-d",
        "up",
        "--json",
        "--no-alerts",
    ];
    let json = parse(&follow(&fixtures("ghosts"), NOW, &up, 80));
    assert_eq!(
        json["next_at_station"],
        serde_json::json!({
            "trip_id": "130000_6..N03R",
            "time": "2026-12-18T21:47:30-05:00",
            "minutes": 0,
            "likely_ghost": true,
            "assigned": false,
        })
    );
    // At night, the next 1 at 34 St-Penn Station has no train yet: the text's `?`.
    let night = ["follow", "128", "-l", "1", "-d", "up", "--json"];
    let json = parse(&follow(&fixtures("follow/3"), RECORDED[2], &night, 80));
    assert_eq!(json["next_at_station"]["assigned"], false);
    assert_eq!(json["next_at_station"]["likely_ghost"], false);
    let by_trip = ["follow", "--trip", "130000_6..S01R", "--json"];
    let json = parse(&follow(dir.path(), NOW, &by_trip, 80));
    assert_eq!(json["next_at_station"], serde_json::Value::Null);
}

/// A trip longer than fits around the train, here a whole trip of the L, leaves out the
/// stops far from it, with a line that says how many; `--all-stops` shows every one, each
/// ahead of the train in order, with the track between them. The JSON has them all either
/// way, so it's the same.
#[test]
fn all_stops() {
    let run = |more: &[&str]| {
        let args = [&["follow", "union sq", "-l", "L", "-d", "down"], more].concat();
        follow(&fixtures(""), FIXTURES_NOW, &args, 80)
    };
    let json = run(&["--json"]);
    assert_eq!(run(&["--json", "--all-stops"]), json);
    let json = parse(&json);
    let stops = json["trip"]["stops"].as_array().unwrap();
    assert_eq!(stops.len(), 22);
    let ahead = |text: &str| -> Vec<String> {
        text.lines()
            .filter(|line| line.starts_with("  ●") || line.starts_with("  ◉"))
            .map(|line| line.chars().skip(6).collect())
            .collect()
    };

    let all = run(&["--all-stops"]);
    assert!(!all.contains("not shown"), "{all}");
    let shown = ahead(&all);
    assert_eq!(shown.len(), stops.len(), "{all}");
    for (stop, row) in stops.iter().zip(&shown) {
        let name = stop["name"].as_str().unwrap();
        assert!(row.starts_with(&format!("{name}  ")), "{name}: {all}");
    }

    let folded = run(&[]);
    let shown = ahead(&folded);
    assert_eq!(shown.len(), 5, "{folded}");
    assert!(folded.contains("\n  ┊   17 stops not shown\n"), "{folded}");
    // But for what's folded, and the track between every two stops, it's the same view.
    let stops = |text: &str| text.replace("  │\n", "");
    let (before, after) = folded.split_once("  ┊   17 stops not shown\n").unwrap();
    let every = stops(&all);
    assert!(every.starts_with(&stops(before)), "{all}");
    assert!(every.ends_with(&stops(after)), "{all}");
    let lines: Vec<&str> = all.lines().collect();
    for pair in lines.windows(2) {
        let stop = |line: &str| line.starts_with("  ●") || line.starts_with("  ◉");
        assert!(!(stop(pair[0]) && stop(pair[1])), "{pair:?}: {all}");
    }
}

/// The alerts in `json`, each as its group and the first five words of its header.
fn alert_groups(json: &serde_json::Value) -> Vec<(&str, String)> {
    let short = |header: &str| header.split(' ').take(5).collect::<Vec<_>>().join(" ");
    json["alerts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|alert| {
            (
                alert["group"].as_str().unwrap(),
                short(alert["header"].as_str().unwrap()),
            )
        })
        .collect()
}

/// The JSON has the alerts for the train's line and direction, as the board's does:
/// here, in the main fixtures, downtown 6s, while the 6 skips the local stops of
/// upper Manhattan, which the trains leave out of their stops. A train still above
/// them has the alerts that say so among its own, `here`, though it stops at only some
/// of the stops they name, or none; one already past them has them `elsewhere`, with
/// the other alerts for the line. None are for uptown trains or another line.
#[test]
fn alerts_for_the_train() {
    let json = |station: &str| {
        let args = ["follow", station, "-l", "6", "-d", "down", "--json"];
        parse(&follow(&fixtures(""), FIXTURES_NOW, &args, 80))
    };
    let (local, express, slow) = (
        "In Manhattan, downtown [4] local",
        "In Manhattan, downtown [4][5][6] skip",
        "[6] runs every 8 minutes",
    );
    let before = json("125 st lex");
    assert_eq!(
        alert_groups(&before),
        [
            ("here", local.to_owned()),
            ("here", express.to_owned()),
            ("line", slow.to_owned()),
        ]
    );
    let after = json("union sq");
    assert_eq!(
        alert_groups(&after),
        [
            ("line", slow.to_owned()),
            ("elsewhere", local.to_owned()),
            ("elsewhere", express.to_owned()),
        ]
    );
    // Each as the board's JSON has it.
    let board = parse(&follow(
        &fixtures(""),
        FIXTURES_NOW,
        &["125 st lex", "-l", "6", "-d", "down", "--json"],
        80,
    ));
    let on_board = board["alerts"].as_array().unwrap();
    for alert in before["alerts"].as_array().unwrap() {
        let mut alert = alert.clone();
        let header = alert["header"].clone();
        let same = on_board.iter().find(|a| a["header"] == header).unwrap();
        alert["group"] = same["group"].clone();
        assert_eq!(&alert, same);
    }
}

/// `--no-alerts`, or `alerts = false` in the config file, leaves the alerts out, and
/// doesn't fetch them; `--alerts` brings them back. As on a board, the last given wins.
#[test]
fn choosing_alerts() {
    let dir = synthetic_fixtures();
    std::fs::remove_file(dir.path().join("alerts.json")).unwrap();
    let setting = Some("[settings]\nalerts = false\n");
    // Whether alerts are fetched, which fails without the file.
    for (config, flags, fetched) in [
        (None, &[][..], true),
        (None, &["--no-alerts"], false),
        (None, &["--no-alerts", "--alerts"], true),
        (None, &["--alerts", "--no-alerts"], false),
        (setting, &[], false),
        (setting, &["--alerts"], true),
    ] {
        let run = |more: &[&str]| {
            let args = [&["follow", "--trip", "130600_6..S01R"], flags, more].concat();
            let run = run_configured(&[dir.path()], &[NOW], &args, 80, config);
            assert_eq!((run.code, run.stderr.as_str()), (0, ""), "{args:?}");
            run.stdout
        };
        let json = parse(&run(&["--json"]));
        assert_eq!(json["alerts"], serde_json::Value::Null);
        let warning = "⚠ Couldn't load service alerts (no connection)\n";
        assert_eq!(run(&[]).contains(warning), fetched, "{config:?} {flags:?}");
        let failed = serde_json::json!([
            {"feed": "alerts", "lines": [], "reason": "no connection"}
        ]);
        let none = serde_json::json!([]);
        assert_eq!(
            json["warnings"]["failed_feeds"],
            if fetched { failed } else { none },
            "{config:?} {flags:?}"
        );
    }
}

/// A downtown F that runs express in Brooklyn, as one did on the evening this view was
/// designed for, with the MTA's own alert for it from the main fixtures: the stops it
/// skips aren't on its track, with nothing there to say so, and the alert that names them
/// is under it. What doesn't concern it is counted, with the command that lists it, which
/// works.
#[test]
fn an_express_f_has_the_alert_for_its_stops() {
    let after = FIXTURES_NOW - NOW;
    let stops = [
        ("F18S", 1),
        ("A41S", 3),
        ("F20S", 6),
        ("F21S", 7),
        ("F22S", 9),
        ("F24S", 13),
        ("F27S", 16),
        ("F35S", 24),
        ("F36S", 25),
        ("F38S", 27),
        ("F39S", 30),
        ("D42S", 33),
        ("D43S", 35),
    ];
    let trip_id = "067000_F..S";
    let mut f = feed(vec![
        trip(
            trip_id,
            "F",
            Some(true),
            stops
                .into_iter()
                .map(|(stop_id, minutes)| stop(stop_id, after + minute(minutes)))
                .collect(),
        ),
        // The B D F M say a train between two stops is still at the one it left.
        vehicle(trip_id, VehicleStopStatus::StoppedAt, "F16S", 31),
    ]);
    f.header.timestamp = Some(FIXTURES_NOW.unsigned_abs());
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("gtfs-bdfm.pb"), f.encode_to_vec()).unwrap();
    std::fs::copy(fixtures("alerts.json"), dir.path().join("alerts.json")).unwrap();
    let args = ["follow", "jay st", "-l", "F", "-d", "down"];
    let text = follow(dir.path(), FIXTURES_NOW, &args, 80);
    let (track, alerts) = text.split_once("\n\n⚠ ").unwrap();
    assert!(track.contains("\n  F   on its way\n"), "{text}");
    for skipped in ["4 Av-9 St", "15 St-Prospect Park"] {
        assert!(!track.contains(skipped), "{text}");
    }
    let alerts = alerts.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        alerts.contains("Coney Island-bound F runs express from Smith-9 Sts to Kings Hwy"),
        "{text}"
    );
    insta::with_settings!({
        description => "subway follow jay st -l F -d down at 80 columns, an F running express",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("express_f_80", text);
    });
    let hint = text.lines().last().unwrap();
    let command = hint.split_once(" · subway ").unwrap().1;
    assert_eq!(command, "alerts -l F -d down");
    let args: Vec<&str> = command.split(' ').collect();
    let listed = follow(dir.path(), FIXTURES_NOW, &args, 80);
    assert!(listed.contains("Station at 5 Av only"), "{listed}");
}

/// ALR-8: in watch mode, the alerts are kept from one refresh to the next, as a
/// board's are: here, the file they're read from is gone by the second, which still
/// has them.
#[test]
fn watch_keeps_the_alerts() {
    let dir = near_the_end();
    let alert = r#"{"entity": [{"id": "1", "alert": {
        "informed_entity": [{"route_id": "6"}],
        "header_text": {"translation": [{"text": "[6] trains are delayed", "language": "en"}]},
        "transit_realtime.mercury_alert": {"alert_type": "Delays"}
    }}]}"#;
    std::fs::write(dir.path().join("alerts.json"), alert).unwrap();
    let after = after_the_end();
    let config = tempfile::tempdir().unwrap();
    let args = [
        "follow",
        "--trip",
        "023950_6..S",
        "-w",
        "--interval",
        "10",
        "--json",
    ];
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_subway"))
        .args(args)
        .env("XDG_CONFIG_HOME", config.path())
        .env("APPDATA", config.path())
        .env(
            "SUBWAY_FIXTURES",
            std::env::join_paths([dir.path(), after.path()]).unwrap(),
        )
        .env("SUBWAY_NOW", format!("{NEAR_END},{END}"))
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // Read on a thread of their own, so that a line that never comes fails the test.
    let stdout = std::io::BufReader::new(child.stdout.take().unwrap());
    let (send, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in stdout.lines() {
            let _ = send.send(line.unwrap() + "\n");
        }
    });
    for status in ["running", "ended"] {
        let Ok(line) = lines.recv_timeout(RUN_LIMIT) else {
            let _ = child.kill();
            panic!("no line saying it's {status} within {RUN_LIMIT:?}");
        };
        let json = parse(&line);
        assert_eq!(json["status"], status);
        assert_eq!(
            alert_groups(&json),
            [("line", "[6] trains are delayed".to_owned())]
        );
        assert_eq!(json["warnings"]["failed_feeds"], serde_json::json!([]));
        // Gone after the first line.
        let _ = std::fs::remove_file(dir.path().join("alerts.json"));
    }
    assert_eq!(exit_code(&mut child, &args), 0);
    assert!(lines.recv().is_err(), "a line after the last");
}

/// With a station, `--trip` follows that trip with the station as the rider's, as if the
/// train were picked there: here the second downtown 6 at Union Sq, drawn and printed as
/// JSON exactly as `--next 2` there does, the next train there included. A station the trip
/// doesn't stop at is an error (exit 1), as a trip that isn't there is; a favorite of several
/// stations is the usage error it is without `--trip`, with a command that follows the trip
/// at the first if its ID can go in one as it is.
#[test]
fn trip_at_a_station() {
    let dir = synthetic_fixtures();
    let picked = ["follow", "union sq", "-l", "6", "-d", "down", "--next", "2"];
    let by_trip = ["follow", "union sq", "--trip", "130600_6..S01R"];
    for width in [80, 40] {
        let expected = follow(dir.path(), NOW, &picked, width);
        assert!(expected.contains("  your stop\n"), "{expected}");
        assert_eq!(follow(dir.path(), NOW, &by_trip, width), expected);
    }
    let json = |args: &[&str]| parse(&follow(dir.path(), NOW, &[args, &["--json"]].concat(), 80));
    assert_eq!(json(&by_trip), json(&picked));
    assert_eq!(json(&by_trip)["station"]["name"], "14 St-Union Sq");
    let elsewhere = ["follow", "bedford av", "--trip", "130600_6..S01R"];
    let elsewhere = run(dir.path(), NOW, &elsewhere, 80);
    assert_eq!((elsewhere.code, elsewhere.stdout.as_str()), (1, ""));
    assert_eq!(
        elsewhere.stderr,
        "Trip 130600_6..S01R doesn't stop at Bedford Av in the MTA's realtime feeds, so\n\
         it can't be followed with that station as yours. `subway follow --trip` with the\n\
         trip ID alone follows it.\n"
    );
    let several = "[[favorites.across.stations]]\nstation = \"635\"\n\n\
                   [[favorites.across.stations]]\nstation = \"L08\"\n";
    let run = with_config(several, &["follow", "across", "--trip", "065600_L..N"]);
    assert_eq!((run.code, run.stdout.as_str()), (2, ""));
    assert_eq!(
        run.stderr,
        "across has 2 stations; follow a train at one of them, as in `subway follow R20\n\
         --trip 065600_L..N`.\n  Stations: 14 St-Union Sq and Bedford Av\n"
    );
    let run = with_config(several, &["follow", "across", "--trip", "065600_L..N;x"]);
    assert_eq!((run.code, run.stdout.as_str()), (2, ""));
    assert_eq!(
        run.stderr,
        "across has 2 stations; follow a train at one of them.\n  \
         Stations: 14 St-Union Sq and Bedford Av\n"
    );
}

/// Without one line and one direction to pick the train on, it's a usage error
/// (exit 2) that lists the station's lines and directions, before anything is fetched;
/// so is a trip ID a feed couldn't give, or `--trip` with `-l`, `-d` or `--next`.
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
        &["follow", "-l", "6", "--trip", "130600_6..S01R"],
        &[
            "follow",
            "union sq",
            "-d",
            "down",
            "--trip",
            "130600_6..S01R",
        ],
        &[
            "follow",
            "union sq",
            "--next",
            "2",
            "--trip",
            "130600_6..S01R",
        ],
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
             subway follow [<STATION>...] --trip <TRIP_ID> [OPTIONS]\n"
        ),
        "{}",
        help.stdout
    );
    // Both forms are in the usage a conflict prints too.
    let conflict = run(
        dir.path(),
        NOW,
        &["follow", "union sq", "-l", "6", "--trip", "130600_6..S01R"],
        80,
    );
    assert!(
        conflict
            .stderr
            .contains("subway follow [<STATION>...] --trip <TRIP_ID>"),
        "{}",
        conflict.stderr
    );
}

/// Words that match no station or favorite are an error (exit 1) that suggests a stop
/// ID or a search, as for a board.
#[test]
fn no_station_or_favorite() {
    let dir = synthetic_fixtures();
    let run = run(
        dir.path(),
        NOW,
        &["follow", "zzzz", "-l", "6", "-d", "down"],
        80,
    );
    assert_eq!((run.code, run.stdout.as_str()), (1, ""));
    assert_eq!(
        run.stderr,
        "No station matches zzzz. Try a stop ID, or `subway search <words>`.\n"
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
}

/// A trip in a feed that loaded is followed even if another feed didn't load, without
/// a word about it in the text, since it says nothing about this train; the JSON names
/// it.
#[test]
fn another_feed_fails() {
    let dir = synthetic_fixtures();
    let args = ["follow", "--trip", "130600_6..S01R"];
    let loaded = follow(dir.path(), NOW, &args, 80);
    std::fs::write(dir.path().join("gtfs-l.pb"), "not a feed").unwrap();
    assert_eq!(follow(dir.path(), NOW, &args, 80), loaded);
    let json = parse(&follow(
        dir.path(),
        NOW,
        &[&args[..], &["--json"]].concat(),
        80,
    ));
    assert_eq!(
        json["warnings"]["failed_feeds"],
        serde_json::json!([{"feed": "gtfs-l", "lines": ["L"], "reason": "bad data"}])
    );
}

/// The real snapshot lists `124450_6..N` twice: the train, two stops from Pelham Bay
/// Park, and its schedule's copy, still at Brooklyn Bridge an hour after it was due to
/// leave. `--trip` follows the train.
#[test]
fn recorded_trip_listed_twice() {
    let text = follow(
        &fixtures("ghosts"),
        NOW,
        &["follow", "--trip", "124450_6..N", "--no-alerts"],
        80,
    );
    assert_eq!(
        text,
        " 6   Pelham Bay Park                                            updated 21:47:32\n\
         Next stop Buhre Av in 1 min · last stop Pelham Bay Park in 3 min\n\
         \n  \
           ○   Westchester Sq-E Tremont Av\n  \
           │\n  \
           ○   Middletown Rd\n  \
           6   on its way\n  \
           ●   Buhre Av                       1 min\n  \
           │\n  \
           ●   Pelham Bay Park                3       last stop\n"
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
    assert!(text.contains("\n<1 min to 14 St-Union Sq "), "{text}");
    insta::with_settings!({
        description => "subway follow union sq -l L -d down at 80 columns",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("recorded_union_sq_l_down_80", text);
    });
}

/// The main fixtures: the next downtown 6 at Union Sq, a stop away, with the one after it due
/// in 10 minutes in a quiet line under the track, at 80 and 40 columns.
#[test]
fn recorded_next_train_while_coming() {
    for width in [80, 40] {
        let text = follow(
            &fixtures(""),
            FIXTURES_NOW,
            &["follow", "union sq", "-l", "6", "-d", "down", "--no-alerts"],
            width,
        );
        assert!(
            text.ends_with("\n\nNext 6 at your stop in 10 min\n"),
            "{text}"
        );
        insta::with_settings!({
            description => format!("subway follow union sq -l 6 -d down at {width} columns, the next train under the track"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("recorded_next_coming_{width}"), text);
        });
    }
}

/// The recorded ghost of `fixtures/ghosts/`, picked at Union Sq with `--next 2`: it may not
/// come, so the next train is the answer, in the headline: the first due there from now,
/// which can be there before it.
#[test]
fn recorded_next_train_when_one_may_not_come() {
    let args = [
        "follow",
        "union sq",
        "-l",
        "6",
        "-d",
        "up",
        "--next",
        "2",
        "--no-alerts",
    ];
    for width in [80, 40] {
        let text = follow(&fixtures("ghosts"), NOW, &args, width);
        assert!(!text.contains("Next 6 at your stop"), "{text}");
        insta::with_settings!({
            description => format!("subway {} at {width} columns, a train that may not come", args.join(" ")),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("recorded_next_may_not_come_{width}"), text);
        });
    }
}

/// Watch mode follows the uptown 1 picked at 34 St-Penn Station over the recorded snapshots in
/// `fixtures/follow/`: once it has left, the headline says when the next one is due there,
/// and the command that follows that one is under the track, at 80 and 40 columns; the train
/// followed is still the same.
#[test]
fn watch_gives_the_command_once_the_train_has_left() {
    let dirs = ["1", "2", "3"].map(|dir| fixtures("follow").join(dir));
    let dirs = dirs.each_ref().map(std::path::PathBuf::as_path);
    let args = [
        "follow",
        "34 st penn",
        "-l",
        "1",
        "-d",
        "up",
        "--watch",
        "--interval",
        "10",
        "--no-alerts",
    ];
    let views = std::thread::scope(|scope| {
        [80, 40]
            .map(|width| {
                (
                    width,
                    scope.spawn(move || watch_frames(&dirs, &RECORDED, &args, width)),
                )
            })
            .map(|(width, views)| (width, views.join().unwrap()))
    });
    for (width, views) in views {
        let gone = &views[2];
        let command = "subway follow 128 --trip 027200_1..N03R";
        assert!(gone.ends_with(&format!("{command}\n")), "{gone}");
        // As typed, it follows that train, with the same station marked as the rider's.
        let args: Vec<&str> = command.split(' ').skip(1).chain(["--no-alerts"]).collect();
        let next = run(&fixtures("follow/3"), RECORDED[2], &args, width);
        assert_eq!((next.code, next.stderr.as_str()), (0, ""));
        let json = [&args[..], &["--json"]].concat();
        let json = parse(&run(&fixtures("follow/3"), RECORDED[2], &json, 80).stdout);
        assert_eq!(json["trip"]["trip_id"], "027200_1..N03R");
        assert_eq!(json["station"]["name"], "34 St-Penn Station");
        insta::with_settings!({
            description => format!("subway follow 128 --trip 027200_1..N03R, the command given once the train has left, at {width} columns"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("recorded_follow_the_next_{width}"), next.stdout);
        });
        assert!(gone.contains("\n  1   on its way\n"), "{gone}");
        for view in &views[..2] {
            assert!(!view.contains("subway follow"), "{view}");
        }
        insta::with_settings!({
            description => format!("subway follow 34 st penn -l 1 -d up --watch, once the train has left, at {width} columns"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("recorded_watch_left_{width}"), gone);
        });
    }
}

/// The header times of the feeds of [`left_and_ended`], in Unix seconds, in order: from
/// [`NOW`], 2½, 6⅔ and 10 minutes on.
const LEFT_AND_ENDED: [i64; 4] = [NOW, NOW + 150, NOW + 400, NOW + 600];

/// The 1 to 7 feeds of four refreshes, at [`LEFT_AND_ENDED`]: a downtown 6, `130000_6..S01R`,
/// due at Union Sq in 2 minutes, then gone on to Astor Pl, then near Brooklyn Bridge, its
/// last stop, then gone from the feed; and the next one, `130400_6..S01R`, due at Union Sq
/// in 6 minutes, then in 4, still 4 as it's held, then 1.
fn left_and_ended() -> [TempDir; 4] {
    let next = |at: i64| {
        let after = |seconds| at - NOW + seconds;
        let stops = vec![
            stop("634S", after(330)),
            stop("635S", after(390)),
            stop("640S", 1500),
        ];
        trip("130400_6..S01R", "6", Some(true), stops)
    };
    let followed = |stops: Vec<StopTimeUpdate>| trip("130000_6..S01R", "6", Some(true), stops);
    let [first, left, near, after] = LEFT_AND_ENDED;
    [
        feed_at(
            first,
            vec![
                followed(vec![
                    stop("635S", 120),
                    stop("636S", 180),
                    stop("640S", 540),
                ]),
                next(first),
            ],
        ),
        feed_at(
            left,
            vec![
                followed(vec![stop("636S", 180), stop("640S", 540)]),
                next(first),
            ],
        ),
        feed_at(
            near,
            vec![followed(vec![stop("640S", 540)]), next(near - 120)],
        ),
        feed_at(after, vec![next(near - 120)]),
    ]
}

/// `--watch` never switches to another train: after the train picked at Union Sq has left it,
/// and to the end of its trip, it follows the same trip, while the next one at Union Sq is in
/// `next_at_station`, and in the text, once the train has left, the command that follows it.
#[test]
fn watch_never_switches_trains() {
    let dirs = left_and_ended();
    let dirs = dirs.each_ref().map(TempDir::path);
    let picked = [
        "follow",
        "union sq",
        "-l",
        "6",
        "-d",
        "down",
        "--watch",
        "--interval",
        "10",
        "--no-alerts",
    ];
    let (json, text) = std::thread::scope(|scope| {
        let json = [&picked[..], &["--json"]].concat();
        let json = scope.spawn(move || run_sequence(&dirs, &LEFT_AND_ENDED, &json, 80));
        let text = scope.spawn(move || run_sequence(&dirs, &LEFT_AND_ENDED, &picked, 80));
        (json.join().unwrap(), text.join().unwrap())
    });
    assert_eq!((json.code, json.stderr.as_str()), (0, ""));
    let lines: Vec<serde_json::Value> = json
        .stdout
        .lines()
        .map(|line| parse(&format!("{line}\n")))
        .collect();
    let seen: Vec<(&str, &str, &str)> = lines
        .iter()
        .map(|json| {
            (
                json["trip"]["trip_id"].as_str().unwrap(),
                json["status"].as_str().unwrap(),
                json["next_at_station"]["trip_id"].as_str().unwrap(),
            )
        })
        .collect();
    let (followed, next) = ("130000_6..S01R", "130400_6..S01R");
    assert_eq!(
        seen,
        [
            (followed, "running", next),
            (followed, "running", next),
            (followed, "running", next),
            (followed, "ended", next),
        ]
    );
    let left: Vec<&serde_json::Value> = lines.iter().map(|json| &json["trip"]["passed"]).collect();
    assert_eq!(left[1][0]["stop_id"], "635S");
    assert_eq!((text.code, text.stderr.as_str()), (0, ""));
    let views = frames(&text.stdout);
    assert_eq!(views.len(), 4, "{}", text.stdout);
    assert!(
        views[0].ends_with("\nNext 6 at your stop in 6 min\n"),
        "{}",
        views[0]
    );
    for view in &views[1..] {
        assert!(
            view.ends_with(&format!(
                "\nTo follow the next one: subway follow 635 --trip {next}\n"
            )),
            "{view}"
        );
    }
    assert!(
        views[3].contains("\nThis train's trip is over · next 6 at your stop in 1 min\n"),
        "{}",
        views[3]
    );
}

/// The header times of the snapshots in `fixtures/follow/rerouted-next/`, as in
/// [`REROUTED`]: the same refreshes of the B D F M feed, cut to the F followed there and the
/// three others due at Jay St-MetroTech around it, `041250_F..S54R` and `041700_F..S54R`
/// before it, and `042500_F..S54R` after it.
const REROUTED_NEXT: [i64; 4] = REROUTED;

/// Watch mode follows the third F due at Jay St-MetroTech in `fixtures/follow/rerouted-next/`,
/// the one the MTA cuts short at 2 Av: while it's coming, the one after it is under the
/// track; once it's no longer due there, the next is the first due from now, in the headline,
/// and so it is in the last view, once it's rerouted, at 80 and 40 columns.
#[test]
fn watch_gives_the_next_train_when_rerouted() {
    let dirs = ["1", "2", "3", "4"].map(|dir| fixtures("follow/rerouted-next").join(dir));
    let dirs = dirs.each_ref().map(std::path::PathBuf::as_path);
    let args = [
        "follow",
        "jay st",
        "-l",
        "F",
        "-d",
        "down",
        "--next",
        "3",
        "--watch",
        "--interval",
        "10",
        "--no-alerts",
    ];
    let runs = std::thread::scope(|scope| {
        [80, 40]
            .map(|width| {
                (
                    width,
                    scope.spawn(move || run_sequence(&dirs, &REROUTED_NEXT, &args, width)),
                )
            })
            .map(|(width, run)| (width, run.join().unwrap()))
    });
    for (width, run) in runs {
        assert_eq!((run.code, run.stderr.as_str()), (0, ""));
        let views = frames(&run.stdout);
        assert_eq!(views.len(), 4, "{}", run.stdout);
        assert!(
            views[0].ends_with("\n\nNext F at your stop in 21 min\n"),
            "{}",
            views[0]
        );
        let no_longer = if width == 80 {
            [
                "\nNo longer due at Jay St-MetroTech · next F there in 5 min\n",
                "\nNo longer due at Jay St-MetroTech · next F there in 2 min\n",
            ]
        } else {
            [
                "\nNo longer due at Jay St-MetroTech\nnext F there in 5 min\n",
                "\nNo longer due at Jay St-MetroTech\nnext F there in 2 min\n",
            ]
        };
        for (view, headline) in views[1..3].iter().zip(no_longer) {
            assert!(view.contains(headline), "{view}");
            assert!(!view.contains("Next F here"), "{view}");
        }
        insta::with_settings!({
            description => format!("subway follow jay st -l F -d down --next 3 --watch, rerouted, with the next train, at {width} columns"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("recorded_watch_rerouted_next_{width}"), views[3]);
        });
    }
}

/// Where the data has no other train on the line due at the station, nothing is said of one,
/// and `next_at_station` is `null`: the A of `fixtures/follow/elsewhere/2` is the only one
/// there.
#[test]
fn no_next_train_in_the_data() {
    let feeds = fixtures("follow/elsewhere/2");
    let picked = ["follow", "w 4 st", "-l", "A", "-d", "down", "--no-alerts"];
    for width in [80, 40] {
        let text = follow(&feeds, 1_798_027_869, &picked, width);
        assert!(!text.to_lowercase().contains("next a"), "{text}");
        assert!(text.ends_with("last stop\n") || width == 40, "{text}");
    }
    let json = [&picked[..], &["--json"]].concat();
    let json = parse(&follow(&feeds, 1_798_027_869, &json, 80));
    assert_eq!(json["next_at_station"], serde_json::Value::Null);
}

/// ARR-3: feed text in a followed trip is untrusted: a route ID or stop ID with an
/// escape sequence never reaches the output, in text or JSON. The route is `?`, and
/// such a stop is left out, as any that isn't a station is.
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
            stop("636S", minute(8)),
        ],
    )]);
    let dir = synthetic_fixtures();
    std::fs::write(dir.path().join("gtfs.pb"), hostile.encode_to_vec()).unwrap();
    let text = follow(dir.path(), NOW, &["follow", "--trip", "130000_6..S01R"], 80);
    assert!(
        !text.chars().any(|c| c.is_control() && c != '\n'),
        "{text:?}"
    );
    assert!(text.starts_with(" ?   "), "{text}");
    assert!(
        text.ends_with(
            "\n  ?   position unknown\n  \
               ●   14 St-Union Sq    1 min\n  \
               │\n  \
               ●   Astor Pl          8       last stop\n"
        ),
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
    assert_eq!(stop_ids, ["635S", "636S"]);
}

/// The recorded ghost `130000_6..N03R`, still at Brooklyn Bridge 7½ minutes after it
/// was due to leave, with its times at Astor Pl and Union Sq passed: it's drawn at
/// Brooklyn Bridge, with `no train yet`, not at the last stop it was due at. It has all of
/// the way to go, so the minutes to each stop count from now, and it isn't due at any.
/// Picked at Union Sq, it comes after the trains that can be there sooner.
#[test]
fn recorded_ghost_is_at_its_first_stop() {
    let ghosts = fixtures("ghosts");
    let args = ["follow", "--trip", "130000_6..N03R", "--no-alerts"];
    let text = follow(&ghosts, NOW, &args, 80);
    let train = "\n  6   Brooklyn Bridge-City Hall            no train yet\n";
    assert!(text.contains(train), "{text}");
    assert!(
        text.contains("\n  ●   Astor Pl                     6?\n"),
        "{text}"
    );
    assert!(!text.contains("due?"), "{text}");
    insta::with_settings!({
        description => "subway follow --trip 130000_6..N03R at 80 columns, the recorded ghost",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("recorded_ghost_80", text);
    });
    let picked = follow(
        &ghosts,
        NOW,
        &[
            "follow",
            "union sq",
            "-l",
            "6",
            "-d",
            "up",
            "--next",
            "2",
            "--no-alerts",
        ],
        80,
    );
    assert!(picked.contains(train), "{picked}");
    let headline = "\nMaybe 7+ min to 14 St-Union Sq · next 6 there in 5 min\n";
    assert!(picked.contains(headline), "{picked}");
    let stop = "\n  ◉   14 St-Union Sq               7? min  your stop\n";
    assert!(picked.contains(stop), "{picked}");
    let next = follow(
        &ghosts,
        NOW,
        &["follow", "union sq", "-l", "6", "-d", "up", "--no-alerts"],
        80,
    );
    assert!(
        next.contains("\n5 min to 14 St-Union Sq · at Canal St\n"),
        "{next}"
    );
}

/// A real train waiting at its first stop, the Woodlawn 4 held at Crown Hts-Utica Av in
/// the ghosts snapshot, with one assigned: it's `waiting to leave`, and its stop has no
/// minutes, with nothing to doubt.
#[test]
fn recorded_train_waiting_to_leave() {
    let args = ["follow", "--trip", "130300_4..N06R", "--no-alerts"];
    let text = follow(&fixtures("ghosts"), NOW, &args, 80);
    assert!(!text.contains('⚠') && !text.contains('?'), "{text}");
    insta::with_settings!({
        description => "subway follow --trip 130300_4..N06R at 80 columns, at its terminal",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("recorded_waiting_80", text);
    });
}

/// When the downtown 6 of `fixtures/follow/` was last on its way to its last stop, in
/// Unix seconds, as the recording has it: 04:58:19 on December 19, 2026, half an hour
/// after those snapshots.
const NEAR_END: i64 = 1_797_674_299;

/// The refresh after it reached its last stop, in Unix seconds: 04:59:19, a minute later.
/// The recording's trip was gone by then, too.
const END: i64 = NEAR_END + 60;

/// A 1 to 7 feed generated at `time` with `entity`.
fn feed_at(time: i64, entity: Vec<FeedEntity>) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut feed = feed(entity);
    feed.header.timestamp = Some(time.unsigned_abs());
    std::fs::write(dir.path().join("gtfs.pb"), feed.encode_to_vec()).unwrap();
    dir
}

/// A 1 to 7 feed at [`NEAR_END`] with the downtown 6 of `fixtures/follow/` on its way to
/// Brooklyn Bridge, due there 67 seconds later, as the recording has it in
/// `gtfs-1797674303.pb`.
fn near_the_end() -> TempDir {
    let trip_id = "023950_6..S";
    feed_at(
        NEAR_END,
        vec![
            trip(
                trip_id,
                "6",
                Some(true),
                vec![stop("640S", NEAR_END + 67 - NOW)],
            ),
            vehicle(trip_id, VehicleStopStatus::IncomingAt, "640S", 38),
        ],
    )
}

/// A 1 to 7 feed at [`END`] without the trips followed here.
fn after_the_end() -> TempDir {
    feed_at(END, Vec::new())
}

/// Watch mode follows the train picked at 86 St over the recorded snapshots, one line
/// of JSON per refresh: as picked, then renamed to its base ID, with the ID it had, then
/// near its last stop, then, gone from the feed when its last stop was due, ended; and it
/// ends there, exit 0, without Ctrl-C.
#[test]
fn watch_follows_a_train_to_the_end() {
    let (near, after) = (near_the_end(), after_the_end());
    let run = run_sequence(
        &[
            &fixtures("follow/1"),
            &fixtures("follow/2"),
            near.path(),
            after.path(),
        ],
        &[RECORDED[0], RECORDED[1], NEAR_END, END],
        &[
            "follow",
            "86 st lex",
            "-l",
            "6",
            "-d",
            "down",
            "-w",
            "--interval",
            "10",
            "--no-alerts",
            "--json",
        ],
        80,
    );
    assert_eq!((run.code, run.stderr.as_str()), (0, ""));
    let lines: Vec<serde_json::Value> = run
        .stdout
        .lines()
        .map(|line| parse(&format!("{line}\n")))
        .collect();
    let summary: Vec<(&str, &str, &serde_json::Value)> = lines
        .iter()
        .map(|json| {
            (
                json["trip"]["trip_id"].as_str().unwrap(),
                json["status"].as_str().unwrap(),
                &json["successor_of"],
            )
        })
        .collect();
    let renamed = serde_json::json!({"trip_id": "023950_6..S01R", "matched_by": "base_id"});
    assert_eq!(
        summary,
        [
            ("023950_6..S01R", "running", &serde_json::Value::Null),
            ("023950_6..S", "running", &renamed),
            ("023950_6..S", "running", &renamed),
            ("023950_6..S", "ended", &renamed),
        ]
    );
    assert_eq!(lines[0]["updated"], "2026-12-19T04:28:34-05:00");
    assert_eq!(lines[1]["updated"], "2026-12-19T04:29:04-05:00");
    assert_eq!(lines[3]["missing_since"], "2026-12-19T04:58:19-05:00");
    assert_eq!(lines[3]["updated"], "2026-12-19T04:59:19-05:00");
    assert_eq!(lines[0]["station"]["name"], "86 St");
}

/// Without `--json`, the same, each view after the last, as off a terminal; the last
/// says the trip is over, with the train at its last stop and no minutes, at 80 and 40
/// columns.
#[test]
fn watch_ends_with_the_trip() {
    let (recorded, near, after) = (fixtures("follow/2"), near_the_end(), after_the_end());
    let watch = |width| {
        run_sequence(
            &[&recorded, near.path(), after.path()],
            &[RECORDED[1], NEAR_END, END],
            &[
                "follow",
                "--trip",
                "023950_6..S",
                "--watch",
                "--interval",
                "10",
                "--no-alerts",
            ],
            width,
        )
    };
    // At once, as each takes two refreshes.
    let runs = std::thread::scope(|scope| {
        [80, 40]
            .map(|width| (width, scope.spawn(move || watch(width))))
            .map(|(width, run)| (width, run.join().unwrap()))
    });
    for (width, run) in runs {
        assert_eq!((run.code, run.stderr.as_str()), (0, ""));
        let views = frames(&run.stdout);
        assert_eq!(views.len(), 3, "{}", run.stdout);
        assert!(views[0].contains("\n  6   on its way\n"), "{}", views[0]);
        assert!(
            views[2].contains("\nThis train's trip is over "),
            "{}",
            views[2]
        );
        let last = views[2].lines().last().unwrap();
        assert!(last.starts_with("  6   Brooklyn Bridge"), "{last}");
        assert!(last.ends_with("  last stop"), "{last}");
        insta::with_settings!({
            description => format!("subway follow --trip 023950_6..S --watch, ended, at {width} columns"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("recorded_watch_ended_{width}"), views[2]);
        });
    }
}

/// The header times of the snapshots in `fixtures/follow/rerouted/`, in Unix seconds:
/// 07:45:06, 07:45:40, 07:47:37 and 07:48:05 on December 23, 2026.
const REROUTED: [i64; 4] = [1_798_029_906, 1_798_029_940, 1_798_030_057, 1_798_030_085];

/// Watch mode follows an F to Jay St-MetroTech that the MTA cuts short at 2 Av between the
/// first two snapshots. Two minutes after that, not before, it says that the train won't stop
/// there, and ends, exit 0: with `--json`, as `"rerouted"`, still in the feed.
#[test]
fn watch_ends_when_the_train_is_sent_elsewhere() {
    let dirs = ["1", "2", "3", "4"].map(|dir| fixtures("follow/rerouted").join(dir));
    let dirs = dirs.each_ref().map(std::path::PathBuf::as_path);
    let jay = ["jay st", "-l", "F", "-d", "down"];
    let watch = |picked: &[&str], more: &[&str], width| {
        let args = [
            &["follow"],
            picked,
            &["--watch", "--interval", "10", "--no-alerts"],
            more,
        ];
        run_sequence(&dirs, &REROUTED, &args.concat(), width)
    };
    let (json, texts) = std::thread::scope(|scope| {
        let json = scope.spawn(|| watch(&jay, &["--json"], 80));
        let texts = [80, 40].map(|width| (width, scope.spawn(move || watch(&jay, &[], width))));
        (
            json.join().unwrap(),
            texts.map(|(width, run)| (width, run.join().unwrap())),
        )
    });
    assert_eq!((json.code, json.stderr.as_str()), (0, ""));
    let lines: Vec<serde_json::Value> = json
        .stdout
        .lines()
        .map(|line| parse(&format!("{line}\n")))
        .collect();
    let statuses: Vec<&str> = lines
        .iter()
        .map(|json| json["status"].as_str().unwrap())
        .collect();
    assert_eq!(statuses, ["running", "running", "running", "rerouted"]);
    assert_eq!(lines[3]["missing_since"], serde_json::Value::Null);
    for (width, run) in texts {
        assert_eq!((run.code, run.stderr.as_str()), (0, ""));
        let views = frames(&run.stdout);
        assert_eq!(views.len(), 4, "{}", run.stdout);
        assert!(views[0].contains("\n21 min to Jay St-MetroTech"));
        for view in &views[1..3] {
            assert!(view.contains("\nNo longer due at Jay St-MetroTech"));
            assert!(view.contains("\n⚠ Goes to 2 Av this time, not Kings Hwy"));
        }
        insta::with_settings!({
            description => format!("subway follow jay st -l F -d down --watch, sent elsewhere, at {width} columns"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("recorded_watch_rerouted_{width}"), views[3]);
        });
    }
}

/// The A of `fixtures/follow/elsewhere/2`, which the MTA had just sent to Lefferts Blvd at
/// 07:11:09 on December 23, 2026, goes there, with a warning that it doesn't go to Far
/// Rockaway, on one line or two. The JSON has that too, but not of the refresh before.
#[test]
fn recorded_train_sent_to_another_last_stop() {
    let feeds = |dir| fixtures("follow/elsewhere").join(dir);
    let picked = ["follow", "w 4 st", "-l", "A", "-d", "down", "--no-alerts"];
    for width in [80, 40] {
        let text = follow(&feeds("2"), 1_798_027_869, &picked, width);
        insta::with_settings!({
            description => format!("{} at {width} columns, sent elsewhere", picked.join(" ")),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("recorded_elsewhere_{width}"), text);
        });
    }
    let json = |dir, now| {
        let args = [&picked[..], &["--json"]].concat();
        let trip = parse(&follow(&feeds(dir), now, &args, 80))["trip"].clone();
        (trip["headsign"].clone(), trip["rerouted_from"].clone())
    };
    let far_rockaway = "Far Rockaway-Mott Av";
    let before = (far_rockaway.into(), serde_json::Value::Null);
    assert_eq!(json("1", 1_798_027_839), before);
    let after = ("Ozone Park-Lefferts Blvd".into(), far_rockaway.into());
    assert_eq!(json("2", 1_798_027_869), after);
}

/// The C of `fixtures/follow/other-tracks/`, which the MTA sent down the F's tracks between
/// 06:05:05 and 06:05:35 on December 23, 2026, still stops at W 4 St, but at the F's platform:
/// a warning says so from then on, on one line or two.
#[test]
fn recorded_train_sent_to_another_platform() {
    let feeds = |dir| fixtures("follow/other-tracks").join(dir);
    let picked = ["follow", "w 4 st", "-l", "C", "-d", "down", "--no-alerts"];
    let before = follow(&feeds("1"), 1_798_023_905, &picked, 80);
    assert!(!before.contains('⚠'), "{before}");
    for width in [80, 40] {
        let text = follow(&feeds("2"), 1_798_023_935, &picked, width);
        insta::with_settings!({
            description => format!("{} at {width} columns, sent down other tracks", picked.join(" ")),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("recorded_other_platform_{width}"), text);
        });
    }
}

/// The D trip `060250_D..S07R` of `fixtures/last-stops/not-started/`, at 09:43:15 on December
/// 23, 2026, has only two of its stops listed: it goes to Coney Island all the same, and the
/// second of the two isn't its last, in the first line or on the track.
#[test]
fn recorded_list_cut_short() {
    let args = ["follow", "--trip", "060250_D..S07R", "--no-alerts"];
    for width in [80, 40] {
        let text = follow(
            &fixtures("last-stops/not-started"),
            1_798_036_995,
            &args,
            width,
        );
        assert!(!text.contains("last stop Bedford"), "{text}");
        insta::with_settings!({
            description => format!("subway {} at {width} columns, two stops listed", args.join(" ")),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("recorded_list_cut_short_{width}"), text);
        });
    }
}

/// The L of `fixtures/follow/night/1`, at 01:43:29 on December 23, 2026, ends at 8 Av, which
/// its feed lists without a time: that's its last stop, not 6 Av, in the text, with or
/// without a station; the JSON has only the stops with a time.
#[test]
fn recorded_l_at_night() {
    let feeds = fixtures("follow/night/1");
    let trip = ["--trip", "006300_L..N"];
    let sixth = ["6 av", "-l", "L", "-d", "up"];
    let view = |picked: &[&str], more: &[&str], width| {
        let args = [&["follow"], picked, &["--no-alerts"], more].concat();
        follow(&feeds, 1_798_008_209, &args, width)
    };
    for (name, picked) in [("trip", &trip[..]), ("6_av", &sixth)] {
        for width in [80, 40] {
            insta::with_settings!({
                description => format!("subway follow {} at {width} columns, at night", picked.join(" ")),
                omit_expression => true,
            }, {
                insta::assert_snapshot!(
                    format!("recorded_night_{name}_{width}"),
                    view(picked, &[], width)
                );
            });
        }
    }
    let json = parse(&view(&trip, &["--json"], 80));
    assert_eq!(json["trip"]["headsign"], "8 Av");
    let stops = json["trip"]["stops"].as_array().unwrap();
    assert_eq!(stops.last().unwrap()["stop_id"], "L02N");
}

/// The feed in `fixtures/<path>`, parsed.
fn recorded_feed(path: &str) -> FeedMessage {
    subway::feeds::parse(&std::fs::read(fixtures(path)).unwrap()).unwrap()
}

/// A trip ID changed altogether mid-line, as the recording saw a 1 at 96 St become
/// `020700_1..S03R`, is followed on at once, on the first refresh it's missing on, by
/// where and when the new trip stops.
#[test]
fn recorded_reassignment() {
    let at = |seconds| Timestamp::from_second(seconds).unwrap();
    let before = recorded_feed("follow/4/gtfs.pb");
    let (_, trip) = trip_stops([&before], "008600_1..S03R", at(REASSIGNED[0])).unwrap();
    let followed = Followed::found(trip, &before, at(REASSIGNED[0]));
    let after = recorded_feed("follow/5/gtfs.pb");
    let next = followed.next(&after, at(REASSIGNED[1]));
    assert_eq!(next.status, Status::Running);
    assert_eq!(next.trip.trip_id, "020700_1..S03R");
    let successor = next.successor_of.unwrap();
    assert_eq!(
        (successor.trip_id.as_str(), successor.by),
        ("008600_1..S03R", Match::Continuity)
    );
}

/// The ghosts snapshot lists the 6 `130600_6..N`, a train, and beside it its
/// schedule's trip `130600_6..N01R`, with the same base ID. If the train leaves the
/// feed for a refresh, here the same snapshot without it, it's missing: the trip
/// beside it is another train, so it doesn't take over; and when the train comes back,
/// it's followed again.
#[test]
fn recorded_twin_never_takes_over() {
    let at = Timestamp::from_second(NOW).unwrap();
    let snapshot = recorded_feed("ghosts/gtfs.pb");
    let (_, trip) = trip_stops([&snapshot], "130600_6..N", at).unwrap();
    let followed = Followed::found(trip, &snapshot, at);
    assert!(followed.neighbors.contains("130600_6..N01R"));
    let mut without = snapshot.clone();
    without.entity.retain(|entity| {
        entity
            .trip_update
            .as_ref()
            .and_then(|trip| trip.trip.trip_id.as_deref())
            != Some("130600_6..N")
    });
    assert!(trip_stops([&without], "130600_6..N01R", at).is_some());
    let gap = followed.next(&without, at);
    assert_eq!(
        (gap.status, gap.trip.trip_id.as_str()),
        (Status::Missing, "130600_6..N")
    );
    let back = gap.next(&snapshot, at);
    assert_eq!((back.status, back.successor_of), (Status::Running, None));
}

/// `follow --watch` refreshes as the config file's `interval` setting says, as a
/// board does, when `--interval` isn't given; notes about the settings are on stderr
/// and in each line of JSON, as is the one about the favorite `follow`, which the
/// command hides.
#[test]
fn watch_honors_the_interval_setting() {
    let (near, after) = (near_the_end(), after_the_end());
    let config = "[settings]\ninterval = 10\nwindw = 5\n\n[favorites.follow]\nstation = \"L08\"\n";
    let started = Instant::now();
    let run = run_configured(
        &[near.path(), after.path()],
        &[NEAR_END, END],
        &["follow", "--trip", "023950_6..S", "-w", "--json"],
        80,
        Some(config),
    );
    assert!(
        started.elapsed() < Duration::from_secs(25),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.stderr.matches("Note:").count(), 2, "{}", run.stderr);
    assert!(
        run.stderr.contains("hidden by the command"),
        "{}",
        run.stderr
    );
    assert!(run.stderr.contains("windw"), "{}", run.stderr);
    let lines: Vec<serde_json::Value> = run
        .stdout
        .lines()
        .map(|line| parse(&format!("{line}\n")))
        .collect();
    assert_eq!(lines.len(), 2);
    for json in &lines {
        let notes = json["warnings"]["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 2, "{json}");
        assert!(notes[1].as_str().unwrap().contains("windw"), "{json}");
    }
}

/// The warning for a train that hasn't left its first stop on time.
const GHOST: &str = "⚠ It should have left by now, so it may not come";

/// The warning for a trip no train is assigned to yet.
const UNASSIGNED: &str = "⚠ No train is assigned to this trip yet, so it may not come";

/// The lines of `view` that start with ⚠.
fn warnings(view: &str) -> Vec<&str> {
    view.lines().filter(|line| line.starts_with('⚠')).collect()
}

/// A train that may not come says why, on a line of its own under the headline: one
/// that hasn't left its first stop on time, as the board marks with `?`, here picked
/// at Union Sq, after the uptown 6s that can be there sooner, or one no train is assigned to yet. A train with
/// one assigned has no such line. The JSON says `assigned` and `likely_ghost`. As the
/// library draws it, with color off and in color; the escape character is shown as
/// `␛`.
#[test]
fn trains_that_may_not_run() {
    let dir = synthetic_fixtures();
    let ghost = follow(
        dir.path(),
        NOW,
        &["follow", "union sq", "-l", "6", "-d", "up", "--next", "2"],
        80,
    );
    let lines = synthetic_view_lines("129900_6..N03R", Some("635"), 80);
    assert_eq!(ghost, plain(&lines));
    assert_eq!(warnings(&ghost), [GHOST]);
    assert!(
        ghost.contains("\nMaybe 10+ min to 14 St-Union Sq "),
        "{ghost}"
    );
    assert!(ghost.contains(" 10? min  your stop\n"), "{ghost}");
    insta::with_settings!({
        description => "subway follow union sq -l 6 -d up --next 2 at 80 columns, a likely ghost",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("synthetic_ghost_80", ghost);
    });
    insta::with_settings!({
        description => "subway follow union sq -l 6 -d up --next 2 at 80 columns, a likely ghost, TrueColor",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("synthetic_ghost_80_truecolor", truecolor(&lines));
    });

    let unassigned = follow(dir.path(), NOW, &["follow", "--trip", "130300_6..N03R"], 80);
    assert_eq!(warnings(&unassigned), [UNASSIGNED]);
    assert!(unassigned.contains("maybe in 41+ min"), "{unassigned}");
    let assigned = follow(dir.path(), NOW, &["follow", "--trip", "130100_6..N01R"], 80);
    assert!(!assigned.contains('⚠'), "{assigned}");

    let json = |trip_id: &str| {
        let json = parse(&follow(
            dir.path(),
            NOW,
            &["follow", "--trip", trip_id, "--json"],
            80,
        ));
        (
            json["trip"]["assigned"].clone(),
            json["trip"]["likely_ghost"].clone(),
        )
    };
    assert_eq!(json("129900_6..N03R"), (false.into(), true.into()));
    assert_eq!(json("130300_6..N03R"), (false.into(), false.into()));
    assert_eq!(json("130100_6..N01R"), (true.into(), false.into()));
}

/// In the recorded snapshot of `fixtures/ghosts/`, the Parkchester 6 that the
/// recording saw sit at Brooklyn Bridge and vanish, 7½ minutes late with no train
/// assigned, is a likely ghost; the Pelham Bay Park 6 there, 1½ minutes late with no
/// train assigned, isn't yet, but has no train; and the Woodlawn 4 held at its
/// terminal 4½ minutes, a real train with one assigned, has no warning.
#[test]
fn recorded_trains_that_may_not_run() {
    let ghosts = fixtures("ghosts");
    let text = |trip_id: &str| {
        let args = ["follow", "--trip", trip_id, "--no-alerts"];
        follow(&ghosts, NOW, &args, 80)
    };
    assert_eq!(warnings(&text("130000_6..N03R")), [GHOST]);
    assert_eq!(warnings(&text("130600_6..N01R")), [UNASSIGNED]);
    assert_eq!(warnings(&text("130300_4..N06R")), [""; 0]);
}

/// The favorites the favorite tests read: a station's L going down, a station saved
/// without lines, a favorite named like a station elsewhere, one with a walking time,
/// and one of two stations.
const FAVORITES: &str = r#"[favorites.usq]
station = "635"
lines = ["L"]
direction = "S"

[favorites.work]
station = "635"

[favorites."bedford av"]
station = "635"
lines = ["6"]
direction = "N"

[favorites.home]
station = "L08"
direction = "N"
walk = 6

[[favorites.commute.stations]]
station = "L08"
lines = ["L"]
direction = "N"

[[favorites.commute.stations]]
station = "G33"
lines = ["G"]
"#;

/// `subway follow` with `args` on the main fixtures, with a config file holding
/// `config`.
fn with_config(config: &str, args: &[&str]) -> Run {
    run_configured(&[&fixtures("")], &[FIXTURES_NOW], args, 80, Some(config))
}

/// The arguments of the command a usage error suggests, after `subway`.
fn suggested(stderr: &str) -> Vec<String> {
    let start = stderr.find("`subway follow ").unwrap() + "`subway ".len();
    let end = start + stderr[start..].find('`').unwrap();
    stderr[start..end]
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// A favorite of one station follows the next train on its saved line in its saved
/// direction, as the station with them as `-l` and `-d` does, with notes in the JSON
/// as for a board; with color off, and as JSON, indented.
#[test]
fn follow_a_favorite() {
    let favorite = with_config(FAVORITES, &["follow", "usq"]);
    assert_eq!((favorite.code, favorite.stderr.as_str()), (0, ""));
    let station = with_config(FAVORITES, &["follow", "union sq", "-l", "L", "-d", "down"]);
    assert_eq!(favorite.stdout, station.stdout);
    insta::with_settings!({
        description => "subway follow usq at 80 columns, usq saving 14 St-Union Sq's L going down",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("favorite_usq_80", favorite.stdout);
    });
    let json = with_config(FAVORITES, &["follow", "usq", "--json"]);
    assert_eq!(json.code, 0);
    let json = parse(&json.stdout);
    assert_eq!(json["station"]["name"], "14 St-Union Sq");
    assert_eq!(json["warnings"]["notes"], serde_json::json!([]));
    insta::with_settings!({
        description => "subway follow usq --json, indented",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("favorite_usq_json", serde_json::to_string_pretty(&json).unwrap());
    });
}

/// `-l` and `-d` on the command line win over a favorite's, as on its board, and
/// `-d both` leaves the direction to pick; `--next` picks a later train; the
/// favorite's walking time doesn't count for the train followed, and nothing is said about
/// it. With `--trip`, the favorite is the station of that trip's train.
#[test]
fn options_with_a_favorite() {
    let overridden = with_config(FAVORITES, &["follow", "usq", "-l", "6", "-d", "up"]);
    let station = with_config(FAVORITES, &["follow", "635", "-l", "6", "-d", "up"]);
    assert_eq!((overridden.code, &overridden.stdout), (0, &station.stdout));
    let both = with_config(FAVORITES, &["follow", "usq", "-d", "both"]);
    assert_eq!(both.code, 2);
    assert_eq!(
        suggested(&both.stderr),
        ["follow", "usq", "-l", "L", "-d", "up"]
    );

    let first = with_config(FAVORITES, &["follow", "home"]);
    let second = with_config(FAVORITES, &["follow", "home", "--next", "2"]);
    assert_eq!((first.code, second.code), (0, 0));
    assert_eq!(first.stderr, "");
    assert_ne!(first.stdout.lines().nth(1), second.stdout.lines().nth(1));
    assert!(!first.stdout.contains("walk"), "{}", first.stdout);
    let by_trip = with_config(
        FAVORITES,
        &["follow", "usq", "--trip", "065600_L..N", "--json"],
    );
    assert_eq!((by_trip.code, by_trip.stderr.as_str()), (0, ""));
    let json = parse(&by_trip.stdout);
    assert_eq!(json["trip"]["trip_id"], "065600_L..N");
    assert_eq!(json["station"]["name"], "14 St-Union Sq");
}

/// A line picks a station that the words didn't find only if they begin a part of its
/// name, as `tremont av` does of West Farms Sq-E Tremont Av. `116 st -l A` isn't Rockaway
/// Park-Beach 116 St, the only one the station list gives the A, which also stops at the
/// B and C's late at night: the stations of that name are listed, or the one there is
/// stays, with a word that the line doesn't normally stop there.
#[test]
fn a_line_picks_by_the_beginning_of_a_part() {
    let tremont = with_config("", &["follow", "tremont av", "-l", "2"]);
    assert_eq!(tremont.code, 2);
    assert!(
        tremont.stderr.starts_with("West Farms Sq-E Tremont Av has"),
        "{}",
        tremont.stderr
    );
    for line in ["A", "S"] {
        let several = with_config("", &["follow", "116 st", "-l", line]);
        assert_eq!(several.code, 2);
        let said = several.stderr.split_whitespace().collect::<Vec<_>>();
        let said = said.join(" ");
        assert!(
            said.starts_with(&format!(
                "116 st matches several stations, and the {line} doesn't normally stop at any \
                 of them: A16 "
            )),
            "{said}"
        );
        assert!(
            said.contains(&format!(
                " The {line} stops at Rockaway Park-Beach 116 St (H15). "
            )),
            "{said}"
        );
    }
    let one = with_config("", &["follow", "25 st", "-l", "A"]);
    assert_eq!(one.code, 2);
    let start = "The A doesn't normally stop at 25 St; the R does";
    assert!(one.stderr.starts_with(start), "{}", one.stderr);
}

/// A favorite written by hand can name its station by a name that others share: its
/// saved line tells which, for `follow`, the board and the alerts alike. `-l` doesn't
/// change that: it only picks a train there.
#[test]
fn a_favorites_line_picks_its_station() {
    let config = "[favorites.barclays]\nstation = \"Atlantic Av\"\nlines = [\"Q\"]\n\
                  direction = \"N\"\n";
    let station = |args: &[&str]| {
        let run = with_config(config, &[args, &["--json"]].concat());
        assert_eq!((run.code, run.stderr.as_str()), (0, ""), "{args:?}");
        parse(&run.stdout)["station"]["name"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    for command in ["follow", "show", "alerts"] {
        assert_eq!(station(&[command, "barclays"]), "Atlantic Av-Barclays Ctr");
        assert_eq!(
            station(&[command, "barclays", "-l", "2"]),
            "Atlantic Av-Barclays Ctr"
        );
    }
    // The L, which stops at the station that the words mean by themselves.
    let elsewhere = with_config(config, &["follow", "barclays", "-l", "L"]);
    assert_eq!(elsewhere.code, 1);
    assert!(
        elsewhere
            .stderr
            .starts_with("The L doesn't normally stop at Atlantic Av-Barclays Ctr;"),
        "{}",
        elsewhere.stderr
    );
}

/// A favorite saved without lines at a station of several, or a favorite of several
/// stations, is a usage error (exit 2) whose suggested command picks a train: by the
/// favorite with a line and direction, or by the first station's stop ID with its saved
/// line and direction.
#[test]
fn favorites_that_dont_pick_a_train() {
    let work = with_config(FAVORITES, &["follow", "work"]);
    assert_eq!((work.code, work.stdout.as_str()), (2, ""));
    assert!(
        work.stderr
            .starts_with("14 St-Union Sq has several lines, both ways;"),
        "{}",
        work.stderr
    );
    let commute = with_config(FAVORITES, &["follow", "commute"]);
    assert_eq!((commute.code, commute.stdout.as_str()), (2, ""));
    assert_eq!(
        commute.stderr,
        "commute has 2 stations; follow a train at one of them, as in `subway follow L08\n\
         -d up`.\n  Stations: Bedford Av (L) and Bedford-Nostrand Avs (G)\n"
    );
    // A first station of several lines: the example names the saved line there, or
    // with a saved line that doesn't stop there, one that does, so it follows a train.
    let more = format!("{FAVORITES}{SEVERAL}");
    let across = with_config(&more, &["follow", "across"]);
    assert_eq!(across.code, 2);
    assert_eq!(
        suggested(&across.stderr),
        ["follow", "R20", "-l", "6", "-d", "up"]
    );
    let wrong = with_config(&more, &["follow", "wrong"]);
    assert_eq!(wrong.code, 2);
    let args = suggested(&wrong.stderr);
    assert!(!args.contains(&"G".to_owned()), "{args:?}");
    // Down, as the favorite `down` saves, at a station of several lines.
    let down = with_config(&more, &["follow", "down"]);
    assert_eq!(down.code, 2);
    assert_eq!(
        suggested(&down.stderr),
        ["follow", "down", "-l", "N", "-d", "down"]
    );
    for run in [work, commute, across, wrong, down] {
        let args = suggested(&run.stderr);
        assert_eq!(args.first().map(String::as_str), Some("follow"));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let again = with_config(&more, &args);
        assert_eq!(again.code, 0, "{args:?}: {}", again.stderr);
    }
}

/// The words of `command` as a POSIX shell would split them, for commands that quote
/// words in single quotes, and a single quote or a backslash in double quotes, as
/// `subway` writes them: enough for the commands it suggests.
fn shell_words(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let (mut single, mut double, mut escaped) = (false, false, false);
    for c in command.chars() {
        if escaped {
            word.get_or_insert_with(String::new).push(c);
            escaped = false;
            continue;
        }
        match c {
            '\'' if !double => {
                single = !single;
                word.get_or_insert_with(String::new);
            }
            '"' if !single => {
                double = !double;
                word.get_or_insert_with(String::new);
            }
            '\\' if !single => escaped = true,
            c if c.is_whitespace() && !single && !double => words.extend(word.take()),
            c => word.get_or_insert_with(String::new).push(c),
        }
    }
    words.extend(word);
    words
}

/// A favorite whose name isn't a plain word for the shell, such as `my home` or `a;b`,
/// is quoted in the command the usage error suggests, which picks a train when pasted.
#[test]
fn favorite_names_are_quoted_in_suggestions() {
    let config = "[favorites.\"my home\"]\nstation = \"635\"\n\n\
                  [favorites.\"a;b\"]\nstation = \"635\"\n\n\
                  [favorites.\"bob's \\\\\"]\nstation = \"635\"\n";
    for (name, quoted) in [
        ("my home", "'my home'"),
        ("a;b", "'a;b'"),
        ("bob's \\", "'bob'\"'\"'s '\"\\\\\""),
    ] {
        let run = with_config(config, &["follow", name]);
        assert_eq!((run.code, run.stdout.as_str()), (2, ""));
        let start = run.stderr.find("`subway ").unwrap() + 1;
        let end = start + run.stderr[start..].find('`').unwrap();
        let command = run.stderr[start..end].replace('\n', " ");
        assert!(
            command.starts_with(&format!("subway follow {quoted} -l ")),
            "{command}"
        );
        let args = shell_words(&command);
        assert_eq!(args[..3], ["subway", "follow", name]);
        let args: Vec<&str> = args[1..].iter().map(String::as_str).collect();
        let again = with_config(config, &args);
        assert_eq!(again.code, 0, "{args:?}: {}", again.stderr);
    }
}

/// Favorites of several stations whose first is 14 St-Union Sq, with one of its lines
/// or with a line that doesn't stop there, and one saving a direction without lines.
const SEVERAL: &str = r#"
[[favorites.across.stations]]
station = "635"
lines = ["6"]
direction = "N"

[[favorites.across.stations]]
station = "G33"

[[favorites.wrong.stations]]
station = "635"
lines = ["G"]
direction = "N"

[[favorites.wrong.stations]]
station = "L08"

[favorites.down]
station = "635"
direction = "S"
"#;

/// A favorite's walking time counts for the next train only: the next is one the rider can
/// walk to in time, due in as many minutes or more, as a board wouldn't dim it; the train
/// followed is the next due, whatever the walk. Here the downtown 6s at Union Sq are due in
/// 1, 10 and 18 minutes. One that isn't valid gets the note it gets on a board, and doesn't
/// count.
#[test]
fn walking_time_counts_for_the_next_train() {
    let followed = |walk: &str| {
        let config = format!(
            "[favorites.usq]\nstation = \"635\"\nlines = [\"6\"]\ndirection = \"S\"\n{walk}"
        );
        let run = with_config(&config, &["follow", "usq", "--no-alerts"]);
        assert_eq!(run.code, 0, "{}", run.stderr);
        let json = with_config(&config, &["follow", "usq", "--json"]);
        let trip_id = parse(&json.stdout)["trip"]["trip_id"].clone();
        (
            run.stdout.lines().last().unwrap().to_owned(),
            trip_id,
            run.stderr,
        )
    };
    let first = serde_json::json!("063250_6..S01X035");
    let next_in = |minutes| format!("Next 6 at your stop in {minutes} min");
    assert_eq!(followed(""), (next_in(10), first.clone(), String::new()));
    assert_eq!(
        followed("walk = 10\n"),
        (next_in(10), first.clone(), String::new())
    );
    assert_eq!(
        followed("walk = 11\n"),
        (next_in(18), first.clone(), String::new())
    );
    // So it does with `--trip` and the favorite.
    let config = "[favorites.usq]\nstation = \"635\"\nwalk = 11\n";
    let by_trip = with_config(
        config,
        &[
            "follow",
            "usq",
            "--trip",
            "063250_6..S01X035",
            "--no-alerts",
        ],
    );
    assert_eq!(by_trip.stdout.lines().last(), Some(next_in(18).as_str()));
    let (next, trip_id, stderr) = followed("walk = \"abc\"\n");
    assert_eq!((next, trip_id), (next_in(10), first));
    assert!(
        stderr.starts_with("Note: Favorite \"usq\" has walk = \"abc\""),
        "{stderr}"
    );
    let board = with_config(
        "[favorites.usq]\nstation = \"635\"\nwalk = \"abc\"\n",
        &["usq", "--no-alerts"],
    );
    let note = stderr.lines().next().unwrap();
    assert!(board.stderr.contains(note), "{}", board.stderr);
}

/// A favorite's name wins over a station's, as for a board: with a favorite called
/// `bedford av`, `subway follow bedford av` follows its 6 at Union Sq; and `work`, a
/// favorite, no longer matches York St as a station name would.
#[test]
fn a_favorite_shadows_a_station() {
    let shadowed = with_config(FAVORITES, &["follow", "bedford av"]);
    assert_eq!(shadowed.code, 0, "{}", shadowed.stderr);
    assert!(
        shadowed.stdout.contains("\nAt 14 St-Union Sq now\n"),
        "{}",
        shadowed.stdout
    );
    assert!(shadowed.stdout.starts_with(" 6 "), "{}", shadowed.stdout);
    let without = with_config("", &["follow", "work"]);
    assert!(without.stderr.starts_with("York St "), "{}", without.stderr);
    let with = with_config(FAVORITES, &["follow", "work"]);
    assert!(!with.stderr.contains("York St"), "{}", with.stderr);
}

/// A config file that isn't valid TOML gets the board's note, on stderr and in the
/// JSON's notes, and `subway follow` goes on with stations only.
#[test]
fn broken_config() {
    let text = with_config("favorites = [", &["follow", "bedford av", "-d", "up"]);
    assert_eq!(text.code, 0, "{}", text.stderr);
    assert!(text.stderr.starts_with("Note: "), "{}", text.stderr);
    assert!(
        text.stderr.ends_with("Skipping favorites and settings.\n"),
        "{}",
        text.stderr
    );
    assert!(
        text.stdout.contains("\n  ◉   Bedford Av "),
        "{}",
        text.stdout
    );
    let json = with_config(
        "favorites = [",
        &["follow", "bedford av", "-d", "up", "--json"],
    );
    let json = parse(&json.stdout);
    let notes = json["warnings"]["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 1);
    assert!(
        notes[0]
            .as_str()
            .unwrap()
            .ends_with("Skipping favorites and settings.")
    );
    let favorite = with_config("favorites = [", &["follow", "zzzz"]);
    assert_eq!(favorite.code, 1);
    assert!(
        favorite
            .stderr
            .contains("If it's a favorite, see the note above"),
        "{}",
        favorite.stderr
    );
}
