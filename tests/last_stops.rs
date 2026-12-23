//! Where real trains end, and what a board shows for it (ARR-4, ARR-5), where the end of
//! the list of a trip's stops doesn't say.
//!
//! The feed in `fixtures/last-stops/night/` is from a recording of the MTA's feeds on
//! Wednesday, December 23, 2026, fetched at 01:23:29 New York time and cut to its three L
//! trains to Manhattan, each as the feed had it. They all go to 8 Av. The feed lists it
//! last for the one that hasn't left Canarsie yet, `010300_L..N`; first, without a time,
//! for `006300_L..N`; and second, without a time, for `008300_L..N`.
//!
//! The one in `fixtures/last-stops/rerouted/` is of the same day, at 08:25:41, cut to two
//! of its A trains and three E trains. The A `043250_A..S58R`, which its ID sends to Far
//! Rockaway, ran to Lefferts Blvd all the way, and the E `055300_E..N55R`, to 179 St, had
//! just been sent to Jamaica Center. The A `044700_A..S58R` goes where its ID says, as does
//! the E `055800_E..N66R`, to Jamaica Center, where the ID of the E `047000_E..N`, short of
//! a shape, says nothing.
//!
//! The one in `fixtures/last-stops/not-started/` is of that day too, at 09:43:15, cut to the
//! two D trains that hadn't left Norwood-205 St. The first, `060250_D..S07R`, lists only its
//! first two stops, as it had for a minute, and did for 12 more until the other 34 came back.

use jiff::{SignedDuration, Timestamp};
use subway::arrivals::{Arrival, Filter, trip_stops, upcoming};
use subway::gtfs_rt::FeedMessage;

/// The L's feed at night, and its time.
fn night() -> (FeedMessage, Timestamp) {
    parse(include_bytes!("fixtures/last-stops/night/gtfs-l.pb"))
}

/// The A C E feed with trains sent elsewhere, and its time.
fn rerouted() -> (FeedMessage, Timestamp) {
    parse(include_bytes!("fixtures/last-stops/rerouted/gtfs-ace.pb"))
}

/// The B D F M feed with a trip whose stops are cut short, and its time.
fn not_started() -> (FeedMessage, Timestamp) {
    parse(include_bytes!(
        "fixtures/last-stops/not-started/gtfs-bdfm.pb"
    ))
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

/// A train the MTA sent elsewhere goes where its stops end, on the board and followed, and
/// followed, says where its ID would have it go. The others go where their IDs say. Trains
/// to Jamaica Center all show the same name for it, and for the stop itself, though the
/// static schedule has another.
#[test]
fn a_rerouted_train_goes_where_its_stops_end() {
    let (feed, now) = rerouted();
    let going: Vec<(String, &str)> = ["A61", "G06"]
        .iter()
        .flat_map(|stop_id| board(&feed, stop_id, now))
        .map(|train| (train.trip_id.unwrap(), train.headsign))
        .collect();
    let center = "Jamaica Center-Parsons/Archer";
    let expected = [
        (
            "043250_A..S58R",
            "Ozone Park-Lefferts Blvd",
            Some("Far Rockaway-Mott Av"),
        ),
        ("044700_A..S58R", "Far Rockaway-Mott Av", None),
        ("047000_E..N", center, None),
        ("055300_E..N55R", center, Some("Jamaica-179 St")),
        ("055800_E..N66R", center, None),
    ];
    let shown = expected.map(|(trip_id, headsign, _)| (trip_id.to_owned(), headsign));
    assert_eq!(going, shown);
    for (trip_id, headsign, from) in expected {
        let (_, trip) = trip_stops([&feed], trip_id, now).unwrap();
        assert_eq!(
            (trip.headsign, trip.rerouted_from),
            (headsign, from),
            "{trip_id}"
        );
        assert_eq!(trip.stops.last().unwrap().name, headsign, "{trip_id}");
    }
}

/// A trip that no train is assigned to, and that lists only its first two stops, goes where
/// its ID says, on the board and followed, not to the second of them, where the board has it
/// too. Without the MTA's extension, which says that there's no train, it's as any other.
#[test]
fn a_list_cut_short_does_not_say_where_a_trip_goes() {
    let (mut feed, now) = not_started();
    let coney_island = "Coney Island-Stillwell Av";
    let trains = [("060250_D..S07R", 2), ("063350_D..S07R", 36)];
    for stop_id in ["D01", "D03"] {
        let shown: Vec<(String, &str)> = board(&feed, stop_id, now)
            .into_iter()
            .map(|train| (train.trip_id.unwrap(), train.headsign))
            .collect();
        let expected = trains.map(|(trip_id, _)| (trip_id.to_owned(), coney_island));
        assert_eq!(shown, expected, "{stop_id}");
    }
    for (trip_id, stops) in trains {
        let (_, trip) = trip_stops([&feed], trip_id, now).unwrap();
        assert_eq!(trip.stops.len(), stops, "{trip_id}");
        assert_eq!(
            (trip.headsign, trip.rerouted_from),
            (coney_island, None),
            "{trip_id}"
        );
    }
    for update in feed
        .entity
        .iter_mut()
        .filter_map(|e| e.trip_update.as_mut())
    {
        update.trip.nyct = None;
    }
    let (_, trip) = trip_stops([&feed], "060250_D..S07R", now).unwrap();
    assert_eq!(trip.headsign, "Bedford Park Blvd");
}
