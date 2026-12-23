//! Where real trains end, and what a board shows for it (ARR-4, ARR-5), where the end of
//! the list of a trip's stops doesn't say.
//!
//! The feed in `fixtures/last-stops/night/` is from a recording of the MTA's feeds on
//! Wednesday, December 23, 2026, fetched at 01:23:29 New York time and cut to its three L
//! trains to Manhattan, each as the feed had it. They all go to 8 Av. The feed lists it
//! last for the one that hasn't left Canarsie yet, `010300_L..N`; first, without a time,
//! for `006300_L..N`; and second, without a time, for `008300_L..N`.

use jiff::{SignedDuration, Timestamp};
use subway::arrivals::{Arrival, Filter, trip_stops, upcoming};
use subway::gtfs_rt::FeedMessage;

/// The L's feed at night, and its time.
fn night() -> (FeedMessage, Timestamp) {
    parse(include_bytes!("fixtures/last-stops/night/gtfs-l.pb"))
}

/// A feed's `bytes` read, and its time, from its header.
fn parse(bytes: &[u8]) -> (FeedMessage, Timestamp) {
    let feed = subway::feeds::parse(bytes).unwrap();
    let time = feed.header.timestamp.unwrap().cast_signed();
    (feed, Timestamp::from_second(time).unwrap())
}

/// The trains of `feed` at the platform `stop_id` from `now` on, soonest first.
fn board(feed: &FeedMessage, stop_id: &str, now: Timestamp) -> Vec<Arrival> {
    let window = SignedDuration::from_hours(2);
    upcoming([feed], &[stop_id], now, window, &Filter::default())
}

/// Every train is on the board at 6 Av, where none of them ends, though it's the last stop
/// with a time for two of them, and goes to 8 Av, on the board and followed. None is listed
/// at 8 Av.
#[test]
fn the_l_ends_at_8_av_at_night() {
    let (feed, now) = night();
    for stop_id in ["L03", "L02"] {
        let trains: Vec<(Option<String>, &str)> = board(&feed, stop_id, now)
            .into_iter()
            .map(|train| (train.trip_id, train.headsign))
            .collect();
        let expected = ["006300_L..N", "008300_L..N", "010300_L..N"]
            .map(|trip_id| (Some(trip_id.to_owned()), "8 Av"));
        assert_eq!(trains, expected, "{stop_id}");
    }
    assert_eq!(board(&feed, "L01", now), []);
    for (trip_id, untimed) in [
        ("006300_L..N", &["L01N"][..]),
        ("008300_L..N", &["L01N"]),
        ("010300_L..N", &[]),
    ] {
        let (_, trip) = trip_stops([&feed], trip_id, now).unwrap();
        assert_eq!(trip.untimed, untimed, "{trip_id}");
        assert_eq!(trip.headsign, "8 Av", "{trip_id}");
    }
}
