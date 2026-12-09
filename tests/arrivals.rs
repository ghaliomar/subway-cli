//! Arrivals from real MTA feeds, captured as fixtures: the Python version's
//! `test_arrivals.py`, ported.
//!
//! The clock is frozen at the newest feed header, as the Python tests' `snapshot_now`
//! did, so every prediction in the fixtures is in the future.

use jiff::{SignedDuration, Timestamp};
use prost::Message as _;
use subway::arrivals::{Arrival, Filter, GRACE, stale_minutes, upcoming};
use subway::direction::Direction;
use subway::gtfs_rt::FeedMessage;
use subway::stations::complex_for_stop;

/// The fixture feeds, in the Python tests' order (sorted by file name).
fn feeds() -> Vec<FeedMessage> {
    [
        &include_bytes!("fixtures/gtfs-l.pb")[..],
        &include_bytes!("fixtures/gtfs-nqrw.pb")[..],
        &include_bytes!("fixtures/gtfs.pb")[..],
    ]
    .into_iter()
    .map(|bytes| FeedMessage::decode(bytes).unwrap())
    .collect()
}

/// "Now" for the fixtures: the newest feed header timestamp.
fn snapshot_now(feeds: &[FeedMessage]) -> Timestamp {
    let newest = feeds
        .iter()
        .filter_map(|f| f.header.timestamp)
        .max()
        .unwrap();
    Timestamp::from_second(i64::try_from(newest).unwrap()).unwrap()
}

/// The default window, 30 minutes.
const WINDOW: SignedDuration = SignedDuration::from_mins(30);

/// Arrivals at all of Union Sq's platforms.
fn union_sq(window: SignedDuration, filter: &Filter) -> (Vec<Arrival>, Timestamp) {
    let feeds = feeds();
    let now = snapshot_now(&feeds);
    let complex = complex_for_stop("635").unwrap();
    let platforms: Vec<&str> = complex.stop_ids().collect();
    (upcoming(&feeds, &platforms, now, window, filter), now)
}

/// ARR-4: Union Sq has arrivals on its own routes, in both directions, sorted, within
/// the window, all with headsigns. Ported from `test_union_sq`.
#[test]
fn union_sq_arrivals() {
    let (arrivals, now) = union_sq(WINDOW, &Filter::default());
    assert_ne!(arrivals, []);
    assert!(
        arrivals
            .iter()
            .all(|a| "456LNQRW".contains(a.route.as_str()))
    );
    for direction in [Direction::North, Direction::South] {
        assert!(arrivals.iter().any(|a| a.direction == direction));
    }
    assert!(arrivals.is_sorted_by_key(|a| a.time));
    let (earliest, latest) = (now - GRACE, now + WINDOW);
    assert!(
        arrivals
            .iter()
            .all(|a| earliest <= a.time && a.time <= latest)
    );
    assert!(
        arrivals
            .iter()
            .all(|a| !a.headsign.is_empty() && a.headsign != "?")
    );
}

/// ARR-4: a lowercase line filter keeps only that route. Ported from
/// `test_line_filter`.
#[test]
fn line_filter() {
    let filter = Filter {
        lines: vec!["l".to_owned()],
        direction: None,
    };
    let (arrivals, _) = union_sq(WINDOW, &filter);
    assert_ne!(arrivals, []);
    assert!(arrivals.iter().all(|a| a.route == "L"));
}

/// ARR-4: a shorter window gives fewer arrivals, all within it. Ported from
/// `test_window`.
#[test]
fn window() {
    let five = SignedDuration::from_mins(5);
    let (short, now) = union_sq(five, &Filter::default());
    let (full, _) = union_sq(WINDOW, &Filter::default());
    assert!(short.len() < full.len());
    assert!(short.iter().all(|a| a.time <= now + five));
}

/// ARR-4: at the ends of the L (8 Av northbound, Canarsie southbound), trains ending
/// there aren't listed, but trains leaving are. Ported from
/// `test_trains_terminating_here_are_excluded`.
#[test]
fn trains_terminating_here_are_excluded() {
    let feeds = feeds();
    let now = snapshot_now(&feeds);
    for (stop_id, terminating) in [("L01", Direction::North), ("L29", Direction::South)] {
        let arrivals = upcoming(&feeds, &[stop_id], now, WINDOW, &Filter::default());
        assert_ne!(arrivals, [], "{stop_id}: expected departures the other way");
        assert!(
            arrivals.iter().all(|a| a.direction != terminating),
            "{stop_id}"
        );
    }
}

/// ARR-4: the direction filter keeps one direction.
#[test]
fn direction_filter() {
    let filter = Filter {
        lines: Vec::new(),
        direction: Some(Direction::South),
    };
    let (arrivals, _) = union_sq(WINDOW, &filter);
    assert_ne!(arrivals, []);
    assert!(arrivals.iter().all(|a| a.direction == Direction::South));
}

/// ARR-7: the fixtures are fresh at their own "now", and stale five minutes later.
/// Ported from `test_staleness`.
#[test]
fn staleness() {
    let feeds = feeds();
    let now = snapshot_now(&feeds);
    assert_eq!(stale_minutes(&feeds, now), None);
    assert_eq!(
        stale_minutes(&feeds, now + SignedDuration::from_mins(5)),
        Some(5)
    );
}
