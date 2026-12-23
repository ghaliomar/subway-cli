//! Trains that may not come, "ghosts", end to end: scheduled trips that sit at their
//! first stop past their departure time, which the board marks with `?` and explains
//! once, and the JSON flags as `likely_ghost` (ARR-4, BRD-4, BRD-5, BRD-7).
//!
//! Two kinds of fixtures, as no saved feed in `fixtures/` has a ghost on a board:
//!
//! - **A feed built here** ([`synthetic_feed`]) for the precise cases: at 14 St-Union
//!   Sq, a trip with no train assigned 6 minutes late leaving its first stop (marked),
//!   one 3 minutes late (not marked), an assigned trip 11 minutes late (marked), a
//!   real train held at its terminal for 7 minutes, assigned (not marked), and a trip
//!   that has left its first stop, with predictions in the past (not marked).
//! - **A real snapshot** in `fixtures/ghosts/`, unmodified copies of three files of
//!   the 24-hour recording of December 18 to 19, 2026: `gtfs.pb` is
//!   `gtfs-1797648455.pb`, `gtfs-l.pb` is `gtfs-l-1797648455.pb` and `gtfs-ace.pb` is
//!   `gtfs-ace-1797648455.pb`, fetched together on Friday, December 18, 2026 at
//!   21:47:35 New York time; the newest header, the L's, says 21:47:32
//!   ([`NOW`]). At Union Sq it shows two ghosts that the recording saw sit at
//!   their first stop and vanish without leaving: a Parkchester 6, `130000_6..N03R`,
//!   no train assigned, 7½ minutes late leaving Brooklyn Bridge and due `now`, and a
//!   Brooklyn Bridge 6, `128300_6..S01R`, no train assigned, 24½ minutes late leaving
//!   Pelham Bay Park and due in 27 minutes. Beside them, two trips still at their
//!   first stop aren't marked: a Woodlawn 4, `130300_4..N06R`, a real train held 4½
//!   minutes at Crown Hts-Utica Av, assigned, which left 2½ minutes later; and a
//!   Pelham Bay Park 6, `130600_6..N01R`, no train assigned, 1½ minutes late, which
//!   the recording saw turn out a ghost too, but which can't be told from a real
//!   train yet. Its L and A C E feeds have no trip the rule marks, as those feeds drop
//!   trips no train runs.

use std::path::Path;
use std::sync::LazyLock;

use jiff::{SignedDuration, Timestamp};
use prost::Message as _;
use subway::arrivals::{Arrival, Filter, first_after, likely_ghost, upcoming};
use subway::direction::Direction;
use subway::gtfs_rt::{
    FeedEntity, FeedHeader, FeedMessage, NyctTripDescriptor, StopTimeEvent, StopTimeUpdate,
    TripDescriptor, TripUpdate,
};
use subway::render::{Board, ColorMode, Text, draw_boards};
use subway::stations::complex_for_stop;

/// "Now", in Unix seconds: Friday, December 18, 2026, 21:47:32 New York time. It's
/// the header time of the recorded snapshot's newest feed, the L's (its others are a
/// second or two older), and the header time of the feed built here, so both are
/// shown as of the time their data is from.
const NOW: i64 = 1_797_648_452;

/// What the board says under the trains when it marks one.
const NOTE: &str = "? train hasn't left its first stop on time, so it may not come";

/// The recorded snapshot's feeds, by file name.
fn recorded() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/ghosts"
    ))
}

/// The recorded snapshot's feeds, parsed once, by file name.
static RECORDED: LazyLock<Vec<(&str, FeedMessage)>> = LazyLock::new(|| {
    ["gtfs.pb", "gtfs-l.pb", "gtfs-ace.pb"]
        .into_iter()
        .map(|name| {
            let bytes = std::fs::read(recorded().join(name)).unwrap();
            (name, subway::feeds::parse(&bytes).unwrap())
        })
        .collect()
});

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
/// [`NOW`] and no arrival, as the MTA lists it.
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

/// Seconds from [`NOW`] to ten seconds into minute `minutes`, so the board shows
/// `minutes`.
fn minute(minutes: i64) -> i64 {
    minutes * 60 + 10
}

/// The 1 to 7 feed built here: trains at Union Sq (`635`), some still at their first
/// stop, late.
fn synthetic_feed() -> FeedMessage {
    let entity = vec![
        // No train assigned, 6 minutes late leaving Brooklyn Bridge: marked.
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
        // No train assigned, 3 minutes late: not yet.
        trip(
            "130300_6..N03R",
            "6",
            None,
            vec![
                origin("640N", -180),
                stop("635N", minute(7)),
                stop("631N", minute(12)),
                stop("608N", minute(37)),
            ],
        ),
        // Assigned, 11 minutes late leaving Woodlawn: marked.
        trip(
            "128900_4..S06R",
            "4",
            Some(true),
            vec![
                origin("401S", -660),
                stop("631S", minute(6)),
                stop("635S", minute(9)),
                stop("640S", minute(13)),
                stop("250S", minute(36)),
            ],
        ),
        // A real train held at Crown Hts-Utica Av for 7 minutes, assigned: not marked,
        // as it would be without a train assigned.
        trip(
            "130000_4..N06R",
            "4",
            Some(true),
            vec![
                origin("250N", -420),
                stop("635N", minute(15)),
                stop("631N", minute(18)),
                stop("401N", minute(56)),
            ],
        ),
        // On its way, its predictions late: not marked, however late.
        trip(
            "127500_6..S01R",
            "6",
            None,
            vec![
                stop("631S", -900),
                stop("635S", minute(2)),
                stop("640S", minute(8)),
            ],
        ),
    ];
    FeedMessage {
        header: FeedHeader {
            gtfs_realtime_version: "1.0".to_owned(),
            timestamp: Some(NOW.unsigned_abs()),
        },
        entity,
    }
}

/// The arrivals at the station with stop `stop_id` in `feeds` at `now`, within
/// `window` minutes, with `filter`, and the first train each way after the window.
fn arrivals(
    feeds: &[&FeedMessage],
    stop_id: &str,
    now: Timestamp,
    window: u32,
    filter: &Filter,
) -> (Vec<Arrival>, Vec<Arrival>) {
    let platforms: Vec<&str> = complex_for_stop(stop_id).unwrap().stop_ids().collect();
    let window = SignedDuration::from_mins(window.into());
    (
        upcoming(feeds.iter().copied(), &platforms, now, window, filter),
        first_after(feeds.iter().copied(), &platforms, now, window, filter),
    )
}

/// A board for the station with stop `stop_id`, with no alerts, as `subway <station>
/// --no-alerts` draws it.
fn board<'a>(
    stop_id: &str,
    now: Timestamp,
    (arrivals, later): &'a (Vec<Arrival>, Vec<Arrival>),
    window: u32,
) -> Board<'a> {
    Board {
        station: complex_for_stop(stop_id).unwrap(),
        arrivals,
        now,
        lines: &[],
        direction: None,
        window_minutes: window,
        walk: None,
        later,
        stale_minutes: None,
        retrying_every: None,
        failures: &[],
        alerts: None,
        hint: "",
        footer: true,
        trips: false,
        bell: None,
    }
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

/// [`NOW`] as a timestamp.
fn now() -> Timestamp {
    Timestamp::from_second(NOW).unwrap()
}

/// The recorded feeds.
fn recorded_feeds() -> Vec<&'static FeedMessage> {
    RECORDED.iter().map(|(_, feed)| feed).collect()
}

/// ARR-4: of the trips built here, the two late enough are likely ghosts, and the
/// others aren't: a trip without a train 3 minutes late, a real train held at its
/// terminal, a trip on its way.
#[test]
fn which_trips_are_likely_ghosts() {
    let feed = synthetic_feed();
    let marked: Vec<(&str, bool)> = feed
        .entity
        .iter()
        .filter_map(|e| e.trip_update.as_ref())
        .map(|t| (t.trip.trip_id.as_deref().unwrap(), likely_ghost(t, now())))
        .collect();
    assert_eq!(
        marked,
        [
            ("129900_6..N03R", true),
            ("130300_6..N03R", false),
            ("128900_4..S06R", true),
            ("130000_4..N06R", false),
            ("127500_6..S01R", false),
        ]
    );
}

/// BRD-4, BRD-7: the board built here marks the two likely ghosts' times with `?`
/// in the space after them, the digits where they'd be without it, and says once,
/// under the trains, what `?` means; at 80 columns and side by side at 120, with color
/// off and in color, where the marked times and the `?` are dim. The escape character
/// is shown as `␛`.
#[test]
fn synthetic_board_snapshots() {
    let feed = synthetic_feed();
    let trains = arrivals(&[&feed], "635", now(), 30, &Filter::default());
    let board = board("635", now(), &trains, 30);
    for width in [80, 120] {
        let lines = board.draw(width);
        let text = plain(&lines);
        assert_eq!(text.matches(NOTE).count(), 1, "{text}");
        assert_eq!(text.matches('?').count(), 3, "{text}");
        insta::with_settings!({
            description => format!("ghosts built in the test at Union Sq, at {width} columns"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("synthetic_union_sq_{width}"), text);
        });
        insta::with_settings!({
            description => format!("ghosts built in the test at Union Sq, at {width} columns, TrueColor"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("synthetic_union_sq_{width}_truecolor"), truecolor(&lines));
        });
    }
}

/// BRD-4: a marked time keeps its digits where an unmarked one would have them: only
/// the space after it changes.
#[test]
fn marks_keep_times_aligned() {
    let feed = synthetic_feed();
    let mut trains = arrivals(&[&feed], "635", now(), 30, &Filter::default());
    let marked = plain(&board("635", now(), &trains, 30).draw(80));
    for arrival in &mut trains.0 {
        arrival.likely_ghost = false;
    }
    let unmarked = plain(&board("635", now(), &trains, 30).draw(80));
    let rows = |text: &str| -> Vec<String> {
        text.lines()
            .filter(|line| line.starts_with("   "))
            .map(str::to_owned)
            .collect()
    };
    let (marked, unmarked) = (rows(&marked), rows(&unmarked));
    assert_eq!(marked.len(), unmarked.len());
    for (with, without) in marked.iter().zip(&unmarked) {
        assert_eq!(with.replace('?', " ").trim_end(), without, "{with:?}");
    }
    assert!(
        marked.contains(&"   6   Parkchester                4?  7".to_owned()),
        "{marked:?}"
    );
}

/// BRD-5, BRD-7: a likely ghost named as the next train, when none is due in the
/// window, is marked too, `next in 10 min?`, and the board says what `?` means.
#[test]
fn next_train_marked() {
    let feed = synthetic_feed();
    let filter = Filter {
        lines: vec!["4".to_owned()],
        direction: Some(Direction::South),
    };
    let trains = arrivals(&[&feed], "635", now(), 5, &filter);
    let mut board = board("635", now(), &trains, 5);
    let lines = ["4".to_owned()];
    board.lines = &lines;
    board.direction = Some(Direction::South);
    let text = plain(&board.draw(80));
    assert!(
        text.contains("  No trains in the next 5 min · next in 10 min?\n"),
        "{text}"
    );
    assert!(text.ends_with(&format!("{NOTE}\n")), "{text}");
}

/// BRD-7: without a marked train, there's no `?` and no line saying what it means.
#[test]
fn no_note_without_a_mark() {
    let feed = synthetic_feed();
    let filter = Filter {
        lines: vec!["4".to_owned()],
        direction: Some(Direction::North),
    };
    let trains = arrivals(&[&feed], "635", now(), 30, &filter);
    let text = plain(&board("635", now(), &trains, 30).draw(80));
    assert!(!text.contains('?'), "{text}");
}

/// BRD-1, BRD-7: stacked boards, as for a favorite of several stations, say what `?`
/// means once, under the last, even when only the first marks a train.
#[test]
fn stacked_boards_explain_once() {
    let feed = synthetic_feed();
    let union_sq = arrivals(&[&feed], "635", now(), 30, &Filter::default());
    let quiet = (Vec::new(), Vec::new());
    let mut first = board("635", now(), &union_sq, 30);
    first.footer = false;
    let second = board("L08", now(), &quiet, 30);
    let text = plain(&draw_boards(&[first, second], 80));
    assert_eq!(text.matches(NOTE).count(), 1, "{text}");
    assert!(text.ends_with(&format!("\n\n{NOTE}\n")), "{text}");
}

/// BRD-4, BRD-7: the recorded snapshot's Union Sq board marks its two ghosts, `now?`
/// and `27?`, but not the trips still at their first stop that aren't late enough,
/// and says what `?` means; at 80 columns and side by side at 120, with color off and in color. The
/// escape character is shown as `␛`.
#[test]
fn recorded_board_snapshots() {
    let trains = arrivals(&recorded_feeds(), "635", now(), 30, &Filter::default());
    let marked: Vec<&str> = trains
        .0
        .iter()
        .filter(|a| a.likely_ghost)
        .filter_map(|a| a.trip_id.as_deref())
        .collect();
    assert_eq!(marked, ["130000_6..N03R", "128300_6..S01R"]);
    let board = board("635", now(), &trains, 30);
    for width in [80, 120] {
        let lines = board.draw(width);
        let text = plain(&lines);
        assert!(text.contains("now?"), "{text}");
        assert!(text.contains("27?"), "{text}");
        assert_eq!(text.matches(NOTE).count(), 1, "{text}");
        insta::with_settings!({
            description => format!("recorded snapshot of Dec 18, 2026, 21:47:32, union sq at {width} columns"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("recorded_union_sq_{width}"), text);
        });
        insta::with_settings!({
            description => format!("recorded snapshot of Dec 18, 2026, 21:47:32, union sq at {width} columns, TrueColor"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("recorded_union_sq_{width}_truecolor"), truecolor(&lines));
        });
    }
}

/// ARR-4: no trip in the recorded L and A C E feeds is marked, nor in the saved L
/// feed of `fixtures/`: those feeds drop the trips no train runs, and the rule must
/// not mark their real trains.
#[test]
fn l_and_ace_trips_are_not_marked() {
    let saved_l = subway::feeds::parse(include_bytes!("fixtures/gtfs-l.pb")).unwrap();
    let saved_now = Timestamp::from_second(1_794_673_435).unwrap();
    let recorded_l_ace = RECORDED
        .iter()
        .filter(|(name, _)| *name != "gtfs.pb")
        .map(|(_, feed)| (feed, now()));
    for (feed, at) in recorded_l_ace.chain([(&saved_l, saved_now)]) {
        let trips: Vec<&TripUpdate> = feed
            .entity
            .iter()
            .filter_map(|e| e.trip_update.as_ref())
            .collect();
        assert!(trips.len() > 20, "{}", trips.len());
        for trip in trips {
            assert!(!likely_ghost(trip, at), "{:?}", trip.trip.trip_id);
        }
    }
}

/// ARR-8: the recorded L feed gives `is_assigned` as `false` on the trips no train
/// is assigned to yet, where the 1 to 7 and A C E feeds leave it out, and both read
/// as not assigned.
#[test]
fn assigned_flags_as_recorded() {
    let flags = |name: &str| -> Vec<Option<bool>> {
        let (_, feed) = RECORDED.iter().find(|(file, _)| *file == name).unwrap();
        feed.entity
            .iter()
            .filter_map(|e| e.trip_update.as_ref())
            .map(|t| t.trip.is_assigned())
            .collect()
    };
    let count = |flags: &[Option<bool>], flag| flags.iter().filter(|&&f| f == flag).count();
    let l = flags("gtfs-l.pb");
    assert_eq!((count(&l, Some(true)), count(&l, Some(false))), (18, 9));
    for name in ["gtfs.pb", "gtfs-ace.pb"] {
        let others = flags(name);
        assert_eq!(count(&others, Some(false)), 0, "{name}");
        assert!(count(&others, None) > 0, "{name}");
    }
}

/// ARR-4, ARR-7: lateness counts by the feed's own clock, not the wall clock: ten
/// minutes after the feed built here was generated, as when the MTA stops updating
/// it, no more of its trips are marked: the train held 7 minutes at its terminal, now
/// 17 by the wall clock, still isn't.
#[test]
fn stale_feed_marks_no_more() {
    let feed = synthetic_feed();
    let later = now() + SignedDuration::from_mins(10);
    let marked = |at: Timestamp| -> Vec<(String, bool)> {
        let (arrivals, after) = arrivals(&[&feed], "635", at, 60, &Filter::default());
        arrivals
            .into_iter()
            .chain(after)
            .map(|a| (a.trip_id.unwrap(), a.likely_ghost))
            .collect()
    };
    let unmarked = |at| {
        marked(at)
            .into_iter()
            .filter(|(_, ghost)| !ghost)
            .map(|(trip_id, _)| trip_id)
            .collect::<Vec<_>>()
    };
    assert!(unmarked(now()).contains(&"130000_4..N06R".to_owned()));
    assert!(unmarked(now()).contains(&"130300_6..N03R".to_owned()));
    assert_eq!(unmarked(later), ["130000_4..N06R"]);
    let marked_later: Vec<String> = marked(later)
        .into_iter()
        .filter(|(_, ghost)| *ghost)
        .map(|(trip_id, _)| trip_id)
        .collect();
    assert!(marked_later.is_empty(), "{marked_later:?}");
}

/// A directory with the feed built here, as `SUBWAY_FIXTURES` reads it.
#[cfg(feature = "test-hooks")]
fn synthetic_fixtures() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("gtfs.pb"), synthetic_feed().encode_to_vec()).unwrap();
    dir
}

/// Runs `subway` with `args` on the feeds in `fixtures` at `now`, without colors,
/// `width` columns wide, with no favorites and no alerts; returns its stdout, after
/// checking that it succeeded with nothing on stderr.
#[cfg(feature = "test-hooks")]
fn run(fixtures: &Path, now: i64, args: &[&str], width: usize) -> String {
    let config = tempfile::tempdir().unwrap();
    let output = assert_cmd::Command::new(env!("CARGO_BIN_EXE_subway"))
        .args(args)
        .arg("--no-alerts")
        .env("XDG_CONFIG_HOME", config.path())
        .env("APPDATA", config.path())
        .env("SUBWAY_FIXTURES", fixtures)
        .env("SUBWAY_NOW", now.to_string())
        .env("NO_COLOR", "1")
        .env("COLUMNS", width.to_string())
        .env_remove("COLORTERM")
        .output()
        .unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{args:?}: {stderr}");
    assert_eq!(stderr, "", "{args:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// [`run`] with `--json`, the JSON's trains, in `arrivals` or `next`, each as its
/// trip ID, whether it's a `likely_ghost` and whether it's `catchable`.
#[cfg(feature = "test-hooks")]
fn json_trains(fixtures: &Path, now: i64, args: &[&str]) -> Vec<(String, bool, bool)> {
    let mut args = args.to_vec();
    args.push("--json");
    let json: serde_json::Value = serde_json::from_str(&run(fixtures, now, &args, 80)).unwrap();
    assert_eq!(json["schema"], 1);
    json["directions"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|direction| {
            let mut trains = direction["arrivals"].as_array().unwrap().clone();
            trains.extend(Some(direction["next"].clone()).filter(|next| !next.is_null()));
            trains
        })
        .map(|train| {
            (
                train["trip_id"].as_str().unwrap().to_owned(),
                train["likely_ghost"].as_bool().unwrap(),
                train["catchable"].as_bool().unwrap(),
            )
        })
        .collect()
}

/// CLI-11, BRD-4: the binary draws the board built here as the library does, with
/// color off, at 80 and 120 columns.
#[cfg(feature = "test-hooks")]
#[test]
fn synthetic_board_from_the_binary() {
    let dir = synthetic_fixtures();
    let feed = synthetic_feed();
    let trains = arrivals(&[&feed], "635", now(), 30, &Filter::default());
    for width in [80, 120] {
        let drawn = plain(&board("635", now(), &trains, 30).draw(width));
        assert_eq!(run(dir.path(), NOW, &["union sq"], width), drawn);
    }
}

/// CLI-11, BRD-4, BRD-5: each train in the JSON says whether it's a `likely_ghost`,
/// in `arrivals` and in `next`; `--walk` doesn't change it, and a likely ghost can
/// still be `catchable`.
#[cfg(feature = "test-hooks")]
#[test]
fn json_says_likely_ghost() {
    let dir = synthetic_fixtures();
    let train =
        |trip_id: &str, ghost: bool, catchable: bool| (trip_id.to_owned(), ghost, catchable);
    assert_eq!(
        json_trains(dir.path(), NOW, &["union sq", "--walk", "5"]),
        [
            train("129900_6..N03R", true, false),
            train("130300_6..N03R", false, true),
            train("130000_4..N06R", false, true),
            train("127500_6..S01R", false, false),
            train("128900_4..S06R", true, true),
        ]
    );
    assert_eq!(
        json_trains(
            dir.path(),
            NOW,
            &["union sq", "-l", "4", "-d", "down", "--window", "5"]
        ),
        [train("128900_4..S06R", true, true)]
    );
}

/// ARR-4, ARR-7: ten minutes after the recorded snapshot, the board says its data is
/// old, and marks no more than it did: the Woodlawn 4 held 4½ minutes at its terminal,
/// a real train, 14½ minutes late by the wall clock, still isn't a likely ghost. So is
/// the feed built here, whose train held 7 minutes isn't marked at 17.
#[cfg(feature = "test-hooks")]
#[test]
fn stale_data_marks_no_more() {
    let later = NOW + 600;
    let trains = json_trains(recorded(), later, &["union sq", "-l", "4,5,6", "-d", "up"]);
    let woodlawn = trains
        .iter()
        .find(|(trip_id, ..)| trip_id == "130300_4..N06R")
        .unwrap();
    assert!(!woodlawn.1, "{trains:?}");
    let text = run(
        recorded(),
        later,
        &["union sq", "-l", "4,5,6", "-d", "up"],
        80,
    );
    assert!(text.contains("Data is 10 min old"), "{text}");
    assert!(!text.contains('?'), "{text}");

    let dir = synthetic_fixtures();
    assert_eq!(
        json_trains(dir.path(), later, &["union sq", "-l", "4", "-d", "up"]),
        [("130000_4..N06R".to_owned(), false, true)]
    );
}

/// BRD-4, BRD-7: the recorded snapshot's boards on the L and the A C E, at 14
/// St-Union Sq's L platform, Bedford Av and W 4 St, have no `?` and no line about it.
#[cfg(feature = "test-hooks")]
#[test]
fn recorded_l_and_ace_boards_unmarked() {
    for args in [
        &["union sq", "-l", "L"][..],
        &["bedford av"],
        &["w 4 st", "-l", "A,C,E"],
    ] {
        let text = run(recorded(), NOW, args, 80);
        assert!(text.contains("updated 21:47:32"), "{args:?}: {text}");
        assert!(!text.contains('?'), "{args:?}: {text}");
    }
}
