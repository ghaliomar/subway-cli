//! Upcoming trains at a station, from realtime trip updates.
//!
//! # Routes
//!
//! Feeds identify routes by IDs that aren't always what riders call them: the 42 St
//! shuttle is `GS`, and the 6 express is `6X`. [`route_name`] maps them to the names
//! on signs and maps (ARR-3).
//!
//! # Lines
//!
//! What a rider asks for with `-l`, or saves in a favorite, is a *line*: a route, such
//! as `F` for every F train, or the express of one of [`EXPRESS_ROUTES`], such as `FX`
//! for the F express only. [`line_name`] names a line as typed, [`is_line`] says
//! whether it exists, and [`line_matches`] whether a train is one of its. Alerts and
//! platforms are by route, so for them a line counts as its route ([`line_route`]).
//!
//! # Arrivals at a station
//!
//! Each trip update lists the stops still ahead of one train. [`upcoming`] looks for
//! each train's first stop at one of the station's platforms and takes its predicted
//! time there (ARR-4). A few rules make the list match what a rider on the platform
//! sees:
//!
//! - Only the first matching stop counts, so a train is listed once even if its route
//!   comes back through the station.
//! - A train whose last stop is the station is left out: it ends there, and nobody can
//!   board it. The last stop is the last one listed, but for the L at night, whose feed
//!   lists 8 Av, the last stop of trains to Manhattan, first and without a time.
//! - A prediction up to 30 seconds in the past is a train in the station now
//!   ([`GRACE`]); anything older has left.
//! - Every feed is searched, not just those of the station's usual routes, so trains
//!   rerouted through the station show up too.
//!
//! # Trains that may not come
//!
//! The MTA's 1 to 7 feed carries scheduled trips that no train runs: they sit at their
//! first stop with frozen predictions, for an hour or more, while trains run past,
//! and then disappear. A board shows them as coming, "2 min", then "now", then gone.
//! [`likely_ghost`] picks them out from one snapshot, so the board can mark them with
//! `?` rather than hide them: the rule also catches a few real trains that left very
//! late (see its docs for the thresholds and how they were measured).
//!
//! # One trip
//!
//! [`trip_stops`] gives one trip, by its trip ID, with every stop still ahead of it
//! and its predicted time there, for following one train along its trip rather than
//! watching one station. The feeds can list a trip twice, a train's real trip and a
//! copy of its schedule that no train runs; it takes the copy that has left its first
//! stop, or else the one predicted later ([`trip_stops`] says why).
//!
//! Predicted times don't say where a train is: a train held between two stops is due at
//! the next one "now", and then a minute ago. The feeds also give the position of each
//! train that's running ([`VehiclePosition`]), and [`Position`] is read from it, with
//! the stops the train has left ([`already_left`]).
//!
//! Not every position is a train's. The feeds of the lettered lines, but for the L's,
//! give one for a trip that no train is assigned to as well, and move it along the
//! schedule: "stopped" at each stop from the time it's due there. If a train is assigned
//! later, the trip goes back to where that train is, often its first stop. So the
//! position of a trip without a train says only whether it's still at its first stop,
//! and never that a train is at a stop or has left one. The 1 to 7 and the L give no
//! position for such a trip, and the Staten Island Railway says that every trip has a
//! train, but for those about an hour away.
//!
//! Nor is every predicted time a prediction. Once a trip of the Staten Island Railway has
//! left its first stop, its feed often gives it a time at its last stop that's the length
//! of its whole run from the feed's own time, 42 minutes for a local, and later with each
//! refresh, until the trip leaves the feed ([`has_last_time`]). In a recording, it did for
//! every trip at night, and in the morning for nearly all to St George. So that time is
//! worked out instead, from the stop before and the trips that haven't started, whose
//! times are right ([`Trip::stops`]). Real times there stand. Boards leave out a train at
//! its last stop, so they never show it.
//!
//! # Stale data
//!
//! Each feed says when it was generated. If the MTA stops updating a feed, its
//! predictions go stale without any error, so the board warns when the oldest feed is
//! more than two minutes old ([`stale_minutes`], ARR-7).

use std::collections::{HashMap, HashSet};

use jiff::{SignedDuration, Timestamp};

use crate::direction::Direction;
use crate::gtfs_rt::{
    FeedEntity, FeedMessage, StopTimeUpdate, TripUpdate, VehiclePosition, VehicleStopStatus,
};
use crate::{headsigns, stations};

/// Feed route IDs that riders know by another name (ARR-3): the three shuttles are all
/// "S", and the Staten Island Railway is "SIR".
const ROUTE_ALIASES: [(&str, &str); 5] = [
    ("GS", "S"),
    ("FS", "S"),
    ("H", "S"),
    ("SS", STATEN_ISLAND_RAILWAY),
    ("SI", STATEN_ISLAND_RAILWAY),
];

/// The Staten Island Railway, as riders name it ([`route_name`]).
pub const STATEN_ISLAND_RAILWAY: &str = "SIR";

/// The route riders know for a feed route ID, and whether it's that route's express
/// (ARR-3).
///
/// ```
/// use subway::arrivals::route_name;
///
/// assert_eq!(route_name("6"), ("6", false));
/// assert_eq!(route_name("6X"), ("6", true));
/// assert_eq!(route_name("GS"), ("S", false));
/// assert_eq!(route_name("SI"), ("SIR", false));
/// ```
#[must_use]
pub fn route_name(route_id: &str) -> (&str, bool) {
    if let Some(&(_, name)) = ROUTE_ALIASES.iter().find(|(id, _)| *id == route_id) {
        return (name, false);
    }
    // A two-character ID ending in X is an express: 6X, 7X, FX.
    match route_id.strip_suffix('X') {
        Some(route) if route.chars().count() == 1 => (route, true),
        _ => (route_id, false),
    }
}

/// A line as a user typed it (`-l`, or a favorite's `lines`), as riders name it:
/// ASCII-uppercased, with a feed route ID's name mapped by [`route_name`] (CLI-5). An
/// express keeps its `X`, since `-l 6X` asks for the 6 express only
/// ([`Filter::lines`]); `gs` is the S and `si` the SIR, as the board names them.
///
/// Only ASCII letters are uppercased, so `ß` stays itself rather than becoming `SS`,
/// a name of the SIR. Whether the result is a real line is [`is_line`]'s question.
///
/// Every function here that takes a line takes it as this gives it, except
/// [`upcoming`], whose [`Filter`] takes lines in any case.
///
/// ```
/// use subway::arrivals::line_name;
///
/// assert_eq!(line_name("fx"), "FX");
/// assert_eq!(line_name("6"), "6");
/// assert_eq!(line_name("gs"), "S");
/// assert_eq!(line_name("si"), "SIR");
/// assert_eq!(line_name("sir"), "SIR");
/// assert_eq!(line_name("ß"), "ß");
/// ```
#[must_use]
pub fn line_name(line: &str) -> String {
    match route_name(&line.to_ascii_uppercase()) {
        (route, true) => format!("{route}X"),
        (route, false) => route.to_owned(),
    }
}

/// Lines as typed, `-l` values or a favorite's `lines` (CLI-5, CFG-2): each value can
/// hold several, separated by commas or whitespace, and each is named as [`line_name`]
/// names it. Empty items and repeats are dropped; the rest keep their first places.
///
/// ```
/// use subway::arrivals::line_names;
///
/// assert_eq!(line_names(["f", "FX,F", " gs  s ", ",,"]), ["F", "FX", "S"]);
/// ```
#[must_use]
pub fn line_names<'a>(values: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut seen = HashSet::new();
    values
        .into_iter()
        .flat_map(|value| value.split(|c: char| c == ',' || c.is_whitespace()))
        .filter(|line| !line.is_empty())
        .map(line_name)
        .filter(|line| seen.insert(line.clone()))
        .collect()
}

/// The routes whose expresses the feeds tell apart, with route IDs such as `6X`: the
/// 6 and 7 expresses, and the F express in Brooklyn. These are the only express lines
/// ([`is_line`]).
///
/// The list is kept by hand: it's the routes with an `X` route ID in the MTA's static
/// schedule (`routes.txt`) and realtime feeds. If the MTA adds one, a train on it is
/// still shown, as an express, but `-l` won't take its line until it's added here.
pub const EXPRESS_ROUTES: [&str; 3] = ["6", "7", "F"];

/// Whether `line`, as [`line_name`] gives it, is a subway line (CLI-5): a route that
/// stops at some station ([`stations::routes`]), or the express of one of
/// [`EXPRESS_ROUTES`].
///
/// ```
/// use subway::arrivals::is_line;
///
/// assert!(is_line("F"));
/// assert!(is_line("FX"));
/// assert!(is_line("SIR"));
/// assert!(!is_line("AX"));
/// assert!(!is_line("T"));
/// ```
#[must_use]
pub fn is_line(line: &str) -> bool {
    match route_name(line) {
        (route, true) => EXPRESS_ROUTES.contains(&route),
        (route, false) => stations::routes().contains(&route),
    }
}

/// The route a line names, express or not, with the line as [`line_name`] gives it:
/// the F for both `F` and `FX`. Alerts, platforms and stations are by route, so a line
/// counts as its route for them.
///
/// ```
/// use subway::arrivals::line_route;
///
/// assert_eq!(line_route("FX"), "F");
/// assert_eq!(line_route("F"), "F");
/// assert_eq!(line_route("SIR"), "SIR");
/// ```
#[must_use]
pub fn line_route(line: &str) -> &str {
    route_name(line).0
}

/// Whether a train on `route`, an express or not, is one of `line`'s, with `line` as
/// [`line_name`] gives it: `F` is every F train, `FX` only the F expresses.
///
/// ```
/// use subway::arrivals::line_matches;
///
/// assert!(line_matches("F", "F", false));
/// assert!(line_matches("F", "F", true));
/// assert!(line_matches("FX", "F", true));
/// assert!(!line_matches("FX", "F", false));
/// assert!(!line_matches("G", "F", false));
/// ```
#[must_use]
pub fn line_matches(line: &str, route: &str, express: bool) -> bool {
    let (wanted, express_only) = route_name(line);
    wanted == route && (express || !express_only)
}

/// The longest route name a feed may give, in characters ([`feed_route`]). The
/// longest real one is `SIR`.
const MAX_ROUTE_LEN: usize = 4;

/// The route a feed's route ID names and whether it's that route's express, as
/// [`route_name`] maps it, if the name is 1 to 4 ASCII letters and digits; `None` if
/// it isn't (ARR-3).
///
/// Feeds are untrusted, and route names are drawn as badges on the board, so anything
/// else, such as an escape sequence, never gets that far: the board shows a train
/// whose route ID is rejected as route `?` ([`UNKNOWN_ROUTE`]), and an alert drops a
/// scope that names one.
///
/// ```
/// use subway::arrivals::feed_route;
///
/// assert_eq!(feed_route("6X"), Some(("6", true)));
/// assert_eq!(feed_route("SI"), Some(("SIR", false)));
/// assert_eq!(feed_route("6\u{1b}[2J"), None);
/// assert_eq!(feed_route(""), None);
/// ```
#[must_use]
pub fn feed_route(route_id: &str) -> Option<(&str, bool)> {
    let (name, express) = route_name(route_id);
    let plain = (1..=MAX_ROUTE_LEN).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric());
    plain.then_some((name, express))
}

/// The route of a train whose feed route ID isn't a route name ([`feed_route`]).
pub const UNKNOWN_ROUTE: &str = "?";

/// The longest trip ID a feed may give, in characters ([`feed_trip_id`]). Real ones
/// are under 20, such as `063100_6..S01R`.
pub const MAX_TRIP_ID_LEN: usize = 64;

/// A feed's trip ID, if it's 1 to [`MAX_TRIP_ID_LEN`] printable ASCII characters
/// (`!` to `~`, so no spaces); `None` if it isn't.
///
/// Feeds are untrusted, and trip IDs are shown as they are, in JSON. An ID with control
/// characters could reach a terminal through a script that decodes the JSON, and a
/// huge one would make every line of output huge, so neither is kept. Nor is one cut
/// short, since a shortened ID no longer names its trip.
///
/// ```
/// use subway::arrivals::feed_trip_id;
///
/// assert_eq!(feed_trip_id("063100_6..S01R"), Some("063100_6..S01R"));
/// assert_eq!(feed_trip_id("6\u{1b}[2J"), None);
/// assert_eq!(feed_trip_id(&"1".repeat(65)), None);
/// assert_eq!(feed_trip_id(""), None);
/// ```
#[must_use]
pub fn feed_trip_id(trip_id: &str) -> Option<&str> {
    let plain = (1..=MAX_TRIP_ID_LEN).contains(&trip_id.len())
        && trip_id.bytes().all(|b| b.is_ascii_graphic());
    plain.then_some(trip_id)
}

/// How far in the past a prediction can be and still count (ARR-4): a train predicted
/// to arrive a few seconds ago is usually still in the station.
pub const GRACE: SignedDuration = SignedDuration::from_secs(30);

/// A train due at the station.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrival {
    /// The route, as riders name it ([`route_name`]), or [`UNKNOWN_ROUTE`] if the feed's
    /// route ID isn't a route name ([`feed_route`]).
    pub route: String,
    /// Whether the train runs as its route's express, such as the 6 express.
    pub express: bool,
    /// The railroad direction it's going in.
    pub direction: Direction,
    /// Where it's going ([`headsigns::headsign`]).
    pub headsign: &'static str,
    /// The platform's stop ID, without the direction letter: `635`, not `635N`.
    pub platform: String,
    /// The predicted arrival (or departure) time.
    pub time: Timestamp,
    /// The feed's ID for the train's trip, such as `063100_6..S01R`: it names the same
    /// train from one refresh to the next. `None` if the feed gives none, or one that
    /// isn't 1 to [`MAX_TRIP_ID_LEN`] printable ASCII characters ([`feed_trip_id`]).
    pub trip_id: Option<String>,
    /// Whether the train hasn't left its first stop on time, so it may not come
    /// ([`likely_ghost`]). The board marks its time with `?`.
    pub likely_ghost: bool,
}

impl Arrival {
    /// Whole minutes until the train arrives, rounded down and never below 0 (ARR-6).
    /// The board shows 0 as "now".
    #[must_use]
    pub fn minutes(&self, now: Timestamp) -> i64 {
        (self.time.duration_since(now).as_secs() / 60).max(0)
    }
}

/// Which trains to show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    /// Only these lines ([`line_name`]), in any case; empty for all. "6" also matches
    /// the 6 express, and "6X" matches only the 6 express ([`line_matches`]).
    pub lines: Vec<String>,
    /// Only this direction; `None` for both.
    pub direction: Option<Direction>,
}

/// The trains due at any of `platforms` from `now` until `window` from now, soonest
/// first (ARR-4).
///
/// `platforms` are stop IDs without direction letters, usually all of a station
/// complex's. Trains with equal times keep the order of `feeds` and of the trips in
/// them.
#[must_use]
pub fn upcoming<'a>(
    feeds: impl IntoIterator<Item = &'a FeedMessage>,
    platforms: &[&str],
    now: Timestamp,
    window: SignedDuration,
    filter: &Filter,
) -> Vec<Arrival> {
    let lines = line_names(filter.lines.iter().map(String::as_str));
    let mut arrivals: Vec<Arrival> = feeds
        .into_iter()
        .flat_map(|feed| {
            let clock = feed_clock(feed, now);
            feed.entity
                .iter()
                .filter_map(|entity| entity.trip_update.as_ref())
                .map(move |trip| (trip, clock))
        })
        .filter_map(|(trip, clock)| {
            let (route, express) = feed_route(trip.trip.route_id.as_deref().unwrap_or(""))
                .unwrap_or((UNKNOWN_ROUTE, false));
            if !lines.is_empty() && !lines.iter().any(|line| line_matches(line, route, express)) {
                return None;
            }
            let (platform, direction, time) = first_stop_at(trip, platforms)?;
            let until = time.duration_since(now);
            if until < -GRACE || until > window {
                return None;
            }
            let trip_id = trip.trip.trip_id.as_deref();
            Some(Arrival {
                route: route.to_owned(),
                express,
                direction,
                headsign: headsigns::headsign(trip_id.unwrap_or(""), last_stop_id(trip)),
                platform: platform.to_owned(),
                time,
                trip_id: trip_id.and_then(feed_trip_id).map(str::to_owned),
                likely_ghost: likely_ghost(trip, clock),
            })
        })
        .collect();
    // A stable sort: trains due at the same second keep the feeds' order.
    arrivals.sort_by_key(|arrival| arrival.time);
    if let Some(direction) = filter.direction {
        arrivals.retain(|arrival| arrival.direction == direction);
    }
    arrivals
}

/// How late a trip no train is assigned to can be leaving its first stop before it's
/// a [likely ghost](likely_ghost).
pub const UNASSIGNED_GHOST_AFTER: SignedDuration = SignedDuration::from_mins(5);

/// How late any trip can be leaving its first stop before it's a [likely
/// ghost](likely_ghost), assigned or not.
pub const GHOST_AFTER: SignedDuration = SignedDuration::from_mins(10);

/// Whether `trip` looks like a scheduled trip that no train will run, a "ghost", at
/// `now`: it hasn't left its first stop, and either no train is assigned to it and it
/// was due to leave at least [`UNASSIGNED_GHOST_AFTER`] ago, or it was due to leave at
/// least [`GHOST_AFTER`] ago.
///
/// A trip hasn't left its first stop when its first stop time update has a departure
/// time but no arrival: the 1 to 7 feed lists a trip's origin that way until the train
/// leaves, and then drops it, so the first stop listed has an arrival. (The L's lists
/// some origins with an arrival too, which this doesn't count.) Whether a train is
/// assigned is the MTA's `is_assigned`
/// ([`NyctTripDescriptor`](crate::gtfs_rt::NyctTripDescriptor)); a trip without it
/// counts as not assigned.
///
/// The thresholds come from a 24-hour recording of the 1 to 7, L and A C E feeds
/// (December 18 to 19, 2026, every 30 seconds). Every one of the 2,352 real trains
/// that left a 1 to 7 terminal had a train assigned, nearly always while still there,
/// a median of 6 minutes before its departure time; only 16 left 5 minutes or more
/// after their predicted departure, and 2 after 10. The rule catches 137 of the 210
/// ghost trips, and marks 6 real trains a day network-wide, which still came, late;
/// so the board marks these trips rather than hiding them. A ghost can't be told from a real train until
/// it's late, so near its first stop it's marked only in the last minutes before it's
/// due, if at all. A real train held at its terminal for a few minutes isn't marked:
/// it has a train assigned. The L and A C E feeds drop the trips no train runs at
/// about their time, and A C E trips never list their origin with only a departure,
/// so the rule hardly ever applies there.
///
/// It needs nothing but the snapshot, so a one-off board can use it. `now` should be
/// the time the feed is for, [`feed_clock`], as [`upcoming`] passes it: lateness
/// counts by the feed's own clock, so a feed that has stopped updating, whose trains
/// all look later and later by the wall clock, doesn't mark real trains.
#[must_use]
pub fn likely_ghost(trip: &TripUpdate, now: Timestamp) -> bool {
    let Some(first) = trip.stop_time_update.first() else {
        return false;
    };
    if first.arrival.and_then(|event| event.time).is_some() {
        return false;
    }
    let Some(departure) = first
        .departure
        .and_then(|event| event.time)
        .and_then(|seconds| Timestamp::from_second(seconds).ok())
    else {
        return false;
    };
    let late = now.duration_since(departure);
    // The extension is decoded only for a trip late enough for it to matter.
    late >= GHOST_AFTER || (late >= UNASSIGNED_GHOST_AFTER && trip.trip.is_assigned() != Some(true))
}

/// The time `feed` is for, by which [`likely_ghost`] counts lateness: the time it was
/// generated, from its header, or `now` if that's earlier or the header doesn't say.
///
/// A feed's predictions are as of its header's time. If the MTA stops updating it,
/// or `subway` keeps showing the last one it got (watch mode, while the feeds can't be
/// reached), the wall clock moves on but the trips don't, and every trip still at
/// its first stop would look later and later.
#[must_use]
pub fn feed_clock(feed: &FeedMessage, now: Timestamp) -> Timestamp {
    feed.header
        .timestamp
        .and_then(|seconds| i64::try_from(seconds).ok())
        .and_then(|seconds| Timestamp::from_second(seconds).ok())
        .map_or(now, |generated| generated.min(now))
}

/// How far ahead [`first_after`] looks. Predictions further out are rare, mostly
/// scheduled trips the MTA may still drop, and from an untrusted feed they could be
/// anything, so the board doesn't name them.
pub const NEXT_HORIZON: SignedDuration = SignedDuration::from_hours(3);

/// The first train in each direction due after `window` from `now`, but no more than
/// [`NEXT_HORIZON`] from now, among those [`upcoming`] gives: what the board names
/// when no train is due sooner, "next in 52 min" (BRD-5). North before south; empty if
/// the feeds have none.
#[must_use]
pub fn first_after<'a>(
    feeds: impl IntoIterator<Item = &'a FeedMessage>,
    platforms: &[&str],
    now: Timestamp,
    window: SignedDuration,
    filter: &Filter,
) -> Vec<Arrival> {
    let mut later: Vec<Arrival> = Vec::new();
    for arrival in upcoming(feeds, platforms, now, NEXT_HORIZON, filter) {
        if arrival.time.duration_since(now) > window
            && !later.iter().any(|a| a.direction == arrival.direction)
        {
            later.push(arrival);
        }
    }
    later.sort_by_key(|a| a.direction != Direction::North);
    later
}

/// Where and when a trip first stops at one of `platforms`, if it does and boarding is
/// possible there (ARR-4).
///
/// `None` if the trip never stops at the platforms, if that stop is its last (it ends
/// there, see [`last_stop`]), if the stop has no predicted time, or if the stop ID's last letter isn't a
/// direction. Later stops at the platforms never count.
fn first_stop_at<'t>(
    trip: &'t TripUpdate,
    platforms: &[&str],
) -> Option<(&'t str, Direction, Timestamp)> {
    let updates = &trip.stop_time_update;
    let (index, update, platform, letter) =
        updates.iter().enumerate().find_map(|(index, update)| {
            // "635N": platform 635, northbound.
            let mut chars = update.stop_id.as_deref()?.chars();
            let letter = chars.next_back()?;
            let platform = chars.as_str();
            platforms
                .contains(&platform)
                .then_some((index, update, platform, letter))
        })?;
    if last_stop(trip) == Some(index) {
        return None;
    }
    let direction = match letter {
        'N' => Direction::North,
        'S' => Direction::South,
        _ => return None,
    };
    let seconds = update
        .arrival
        .and_then(|event| event.time)
        .or_else(|| update.departure.and_then(|event| event.time))?;
    Some((platform, direction, Timestamp::from_second(seconds).ok()?))
}

/// The place of the last stop of `trip` among those it lists: the last one, unless one
/// listed without a time is the end of the line for trains that way
/// ([`stations::is_line_end`]). `None` if it lists no stops, or [too few to say where it
/// goes](is_cut_short).
///
/// At night, the L's feed lists 8 Av without a time, and first, or now and then in the
/// middle, for every train to Manhattan. The last one listed is then 6 Av, where trains go
/// on. In the recordings, the few other stops listed without a time, for a refresh or two,
/// weren't the end of a line.
pub(crate) fn last_stop(trip: &TripUpdate) -> Option<usize> {
    let updates = &trip.stop_time_update;
    let listed_last = updates.last()?.stop_id.as_deref();
    let line_end = updates.iter().rposition(|update| {
        stop_time(update).is_none()
            && update.stop_id.as_deref().is_some_and(|stop_id| {
                listed_last.is_some_and(|last| same_direction(stop_id, last))
                    && stations::is_line_end(stop_id)
            })
    });
    let last = line_end.unwrap_or(updates.len() - 1);
    (!is_cut_short(trip, updates[last].stop_id.as_deref())).then_some(last)
}

/// How many stops a trip without a train lists at most for its list not to say where it goes
/// ([`is_cut_short`]).
pub(crate) const CUT_SHORT: usize = 2;

/// Whether the list of `trip`, whose last stop is `last`, ends there only because the feed
/// has cut it short: it has at most [`CUT_SHORT`] stops, no train is assigned to it, and its ID
/// says it goes elsewhere. In the recordings, two D trips that hadn't left Norwood-205 St did
/// so for up to 13 minutes, until all their 36 stops came back. A trip that runs elsewhere
/// than its ID says has more stops than that until its train nears its end.
fn is_cut_short(trip: &TripUpdate, last: Option<&str>) -> bool {
    trip.stop_time_update.len() <= CUT_SHORT
        && trip.trip.has_nyct()
        && trip.trip.is_assigned() != Some(true)
        && headsigns::rerouted_from(trip.trip.trip_id(), last).is_some()
}

/// The stop ID of the last stop of `trip` ([`last_stop`]), if that's known.
fn last_stop_id(trip: &TripUpdate) -> Option<&str> {
    trip.stop_time_update[last_stop(trip)?].stop_id.as_deref()
}

/// The platform of the stop `stop_id`, which is its ID without the direction letter.
fn platform_of(stop_id: &'static str) -> &'static str {
    let mut chars = stop_id.chars();
    chars.next_back();
    chars.as_str()
}

/// One of the stops still ahead of a trip ([`Trip::stops`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TripStop {
    /// The stop's ID, with its direction letter, such as `635S`, as the bundled stop
    /// table has it ([`headsigns::known_stop`]).
    pub stop_id: &'static str,
    /// The stop's name, from the bundled stop table.
    pub name: &'static str,
    /// When the train is predicted there: its arrival, or without one, its departure.
    pub time: Timestamp,
}

impl TripStop {
    /// The stop's platform, its stop ID without the direction letter: `635`, not
    /// `635S`, as a station's platforms are named
    /// ([`Complex::stop_ids`](crate::stations::Complex::stop_ids)).
    #[must_use]
    pub fn platform(&self) -> &'static str {
        platform_of(self.stop_id)
    }
}

/// Where a train is along its trip, as the feed reports it, rather than as its
/// predicted times suggest: they can run ahead of a train that's held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    /// It hasn't started: it's waiting at the first of its [stops](Trip::stops), its
    /// origin.
    NotStarted,
    /// It's stopped at the first of its [stops](Trip::stops).
    AtStop,
    /// It has left the stop before the first of its [stops](Trip::stops), and is on its
    /// way there.
    OnTheWay,
}

/// A stop that a train has left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PassedStop {
    /// The stop's ID, with its direction letter, such as `635S`, as the bundled stop
    /// table has it ([`headsigns::known_stop`]).
    pub stop_id: &'static str,
    /// The stop's name, from the bundled stop table.
    pub name: &'static str,
    /// When the train was found to have left, by the feed's clock; `None` if it wasn't
    /// seen to, and is only known to have: by the stops of a train behind it, or because
    /// it has got further since it was last seen.
    pub left_at: Option<Timestamp>,
}

impl PassedStop {
    /// A stop the train has left, without having been seen to.
    #[must_use]
    pub fn unseen(stop_id: &'static str, name: &'static str) -> Self {
        PassedStop {
            stop_id,
            name,
            left_at: None,
        }
    }

    /// The stop's platform, as [`TripStop::platform`] gives it.
    #[must_use]
    pub fn platform(&self) -> &'static str {
        platform_of(self.stop_id)
    }
}

/// One trip, with the stops still ahead of it: what [`trip_stops`] gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trip {
    /// The feed's ID for the trip, such as `063100_6..S01R`, 1 to [`MAX_TRIP_ID_LEN`]
    /// printable ASCII characters ([`feed_trip_id`]).
    pub trip_id: String,
    /// The route, as riders name it ([`route_name`]), or [`UNKNOWN_ROUTE`] if the feed's
    /// route ID isn't a route name ([`feed_route`]).
    pub route: String,
    /// Whether the train runs as its route's express.
    pub express: bool,
    /// The railroad direction it's going in, from its stops' IDs, if they say.
    pub direction: Option<Direction>,
    /// Where it's going ([`headsigns::headsign`]).
    pub headsign: &'static str,
    /// Where a trip with its ID goes otherwise, if this one goes somewhere else: the MTA
    /// sent its train to another last stop, and kept the ID.
    pub rerouted_from: Option<&'static str>,
    /// The stops still ahead of it, in the order it reaches them, each with its
    /// predicted time, as the feed lists them. A stop the feed gives no time for is
    /// left out, and so is one that isn't in the bundled stop table: some feeds list
    /// points on the track between two stations beside the stations, such as `A39N`
    /// between High St and Fulton St, where trains don't stop for riders. The stops
    /// listed before the one the feed reports the train at are left out too: it has
    /// passed them, and the list is behind.
    ///
    /// Where the feed gives no real time at the last stop of a Staten Island Railway trip
    /// ([`has_last_time`]), the time there is as long after the stop before as in the
    /// trips that haven't started. If the last stop is the only one left, it's that long
    /// from now, so at the latest.
    pub stops: Vec<TripStop>,
    /// The IDs of the stops that the feed lists without a time, in its order, so they
    /// aren't among [`stops`](Trip::stops), though the train still makes them. At night,
    /// the L's feed lists the last stop of trains to Manhattan, 8 Av, so, and first. Each
    /// is there once, so there are never more than bundled stops.
    pub untimed: Vec<&'static str>,
    /// Whether the trip hasn't left its first stop: the feed lists that stop with a
    /// departure and no arrival, as it does a trip's origin until the train leaves, and
    /// doesn't report the train further on in its run. Its first stop is then where the
    /// train is, however long ago it was due to leave.
    pub at_first_stop: bool,
    /// Where the train is, if the feed says; `None` if it doesn't. If no train is
    /// assigned to the trip ([`Trip::assigned`]), it's [`Position::NotStarted`] until
    /// the trip leaves its first stop by its schedule, and then `None`: no train is
    /// known to be anywhere. (A [followed](crate::trips::Followed) trip stays there.)
    pub position: Option<Position>,
    /// Whether a train is assigned to the trip, as the MTA's extension says
    /// ([`is_assigned`](crate::gtfs_rt::TripDescriptor::is_assigned)): `Some(false)`
    /// if it says not, or doesn't say, which is how every feed but the L's says not;
    /// `None` if no trip in the feed has the extension, so nothing can be told.
    pub assigned: Option<bool>,
    /// Whether the trip hasn't left its first stop on time, so it may not come
    /// ([`likely_ghost`]).
    pub likely_ghost: bool,
}

impl Trip {
    /// Whether the train hasn't left its trip's first stop.
    pub(crate) fn not_started(&self) -> bool {
        self.at_first_stop || self.position == Some(Position::NotStarted)
    }

    /// The place among the [stops](Trip::stops) of the one whose time says what the train
    /// does next: leaves its first, or reaches the next one.
    pub(crate) fn coming(&self) -> usize {
        let there = self.position == Some(Position::AtStop);
        usize::from(there && !self.not_started() && self.assigned != Some(false))
    }

    /// How long ago, at `at`, the train should have done what it does next, if it hasn't by
    /// then, by the MTA's times. `None` for a trip without a train that by its schedule is on
    /// its way: nothing can be told of it. One still at its first stop has all of the way to
    /// go, whether a train comes for it or not.
    pub(crate) fn overdue(&self, at: Timestamp) -> Option<SignedDuration> {
        let late = at.duration_since(self.stops.get(self.coming())?.time);
        let known = self.assigned != Some(false) || self.not_started();
        (known && !late.is_negative()).then_some(late)
    }

    /// When the train is due at the stop at `index` of its [stops](Trip::stops), if it was
    /// `overdue` for what it does next ([`Trip::overdue`]).
    ///
    /// When it is, the feed often leaves the times further on as they are, and the minutes
    /// would run down while the train stands still. It still has all of the way to go, so the
    /// times after that count from now. In a 24-hour recording, trains three minutes late or
    /// more came 6 to 7 minutes after the feed's time, and a minute and a half after this one.
    pub(crate) fn due(&self, index: usize, overdue: Option<SignedDuration>) -> Option<Timestamp> {
        let time = self.stops.get(index)?.time;
        let late = overdue.filter(|_| index > self.coming());
        Some(late.map_or(time, |late| time.checked_add(late).unwrap_or(time)))
    }
}

/// The trip `trip_id` in `feeds` at `now`, with the stops still ahead of it and their
/// predicted times, and the position among `feeds` of the feed it's in. `None` if no
/// feed has a trip of that ID, or if `trip_id` isn't a trip ID a feed may give
/// ([`feed_trip_id`]). Whether it's a [likely ghost](likely_ghost) counts by the feed's
/// clock ([`feed_clock`]).
///
/// The first feed that has the trip counts. If it lists the trip more than once, which
/// the 1 to 7 feed does when a train runs a trip that its schedule also lists as a
/// trip no train is assigned to, the copy that has left its first stop counts over one
/// still at it, which is the schedule's, frozen there, and between copies alike, the
/// one predicted to reach its last stop later, since the schedule's predictions are
/// stale. Copies alike in both count in the feed's order.
///
/// The stops are as the feed lists them, the stops still ahead of the train, from the
/// one it's reported at if that's further along. Their times aren't checked against the
/// clock: a trip's first stop is often due a few seconds ago, as the train pulls in.
#[must_use]
pub fn trip_stops<'a>(
    feeds: impl IntoIterator<Item = &'a FeedMessage>,
    trip_id: &str,
    now: Timestamp,
) -> Option<(usize, Trip)> {
    let trip_id = feed_trip_id(trip_id)?;
    feeds.into_iter().enumerate().find_map(|(index, feed)| {
        let copy = listed_copy(feed, trip_id)?;
        Some((index, trip_of(copy, trip_id, &FeedFacts::of(feed, now))))
    })
}

/// The copy of the trip `trip_id` in `feed` that [`trip_stops`] takes, if it lists it.
fn listed_copy<'f>(feed: &'f FeedMessage, trip_id: &str) -> Option<&'f TripUpdate> {
    preferred_copy(
        feed.entity
            .iter()
            .filter_map(|entity| entity.trip_update.as_ref())
            .filter(|trip| trip.trip.trip_id.as_deref() == Some(trip_id)),
    )
}

/// What a feed says about all its trips that [`Trip`] needs from it.
struct FeedFacts {
    /// The time the feed is for ([`feed_clock`]).
    clock: Timestamp,
    /// Whether it says which trips have a train ([`reports_assignments`]).
    reports_assignments: bool,
    /// The position of each trip's train, by trip ID ([`vehicles`]).
    vehicles: HashMap<String, VehiclePosition>,
    /// How long its Staten Island Railway trips take to get to their last stop from the
    /// one before, by the IDs of the two ([`last_legs`]).
    last_legs: HashMap<(&'static str, &'static str), SignedDuration>,
}

impl FeedFacts {
    /// The facts of `feed` at `now`.
    fn of(feed: &FeedMessage, now: Timestamp) -> Self {
        let vehicles = vehicles(feed);
        FeedFacts {
            clock: feed_clock(feed, now),
            reports_assignments: reports_assignments(feed),
            last_legs: last_legs(feed, &vehicles),
            vehicles,
        }
    }

    /// When a Staten Island Railway train that has left its first stop, now at `position` by
    /// `vehicle`, gets to the last of the stops `ahead` of it, by the time of the stop
    /// before and the feed's other trips ([`Trip::stops`]). `None` if they don't say, or
    /// if the train is there.
    fn last_time(
        &self,
        ahead: &[TripStop],
        position: Option<Position>,
        vehicle: Option<&VehiclePosition>,
    ) -> Option<Timestamp> {
        let (before, last) = match ahead {
            // While it's at the stop before, it hasn't left, however long ago it was due there.
            [before, last] if position == Some(Position::AtStop) => {
                ((before.stop_id, before.time.max(self.clock)), last)
            }
            [.., before, last] => ((before.stop_id, before.time), last),
            // It has left the stop before, where the feed still has it, by now.
            [last] => {
                let (stop_id, _) = headsigns::known_stop(vehicle?.stop_id.as_deref()?)?;
                ((stop_id, self.clock), last)
            }
            [] => return None,
        };
        let leg = self.last_legs.get(&(before.0, last.stop_id))?;
        before.1.checked_add(*leg).ok()
    }
}

/// How long the trips of the Staten Island Railway in `feed` that haven't started, by its
/// `vehicles`, take to get to their last stop from the one before, by the IDs of the two:
/// the shortest, if they differ, as one that's late to start can have a later time only
/// there. [`EXPRESS_LAST_LEG`] is always among them; the other feeds, whose trips have the
/// right times, add none.
fn last_legs(
    feed: &FeedMessage,
    vehicles: &HashMap<String, VehiclePosition>,
) -> HashMap<(&'static str, &'static str), SignedDuration> {
    let mut legs = HashMap::from([EXPRESS_LAST_LEG]);
    for trip in feed
        .entity
        .iter()
        .filter_map(|entity| entity.trip_update.as_ref())
        .filter(|trip| is_staten_island_railway(trip))
    {
        let vehicle = vehicles.get(trip.trip.trip_id());
        let place = place(trip, vehicle, None);
        if let (Some(Position::NotStarted), [.., before, last]) =
            (place.position, place.ahead.as_slice())
        {
            let leg = last.time.duration_since(before.time);
            legs.entry((before.stop_id, last.stop_id))
                .and_modify(|shortest: &mut SignedDuration| *shortest = leg.min(*shortest))
                .or_insert(leg);
        }
    }
    legs
}

/// The way from New Dorp to St George on the rush hour's express, by its schedule. Its last
/// trips of the morning run when none is left to start, so the feed can't tell
/// ([`last_legs`]).
const EXPRESS_LAST_LEG: ((&str, &str), SignedDuration) =
    (("S22N", "S31N"), SignedDuration::from_mins(13));

/// How much later than the time worked out for a last stop ([`FeedFacts::last_time`]) a
/// Staten Island Railway train can be due there for the feed to know ([`gives_last_time`]).
const LAST_LEG_SLACK: SignedDuration = SignedDuration::from_mins(1);

/// How far off a Staten Island Railway train's last stop can be, once it's the only one left,
/// for the feed to know ([`gives_last_time`]). The longest way there without a stop, that of
/// a train express to St George, takes 13 minutes, and the shortest run takes 25.
const LAST_LEG_LONGEST: SignedDuration = SignedDuration::from_mins(18);

/// Whether the feed whose facts are `facts` says when `trip`, whose train is at `place` by
/// `vehicle`, is due at its last stop. The Staten Island Railway's
/// often doesn't for a trip on its way: it gives a whole run of the trip from its own time,
/// at every refresh, which is told by how long it leaves for the way from the stop before.
/// Just after the start, when that's about right, so is the time. `true` if the way isn't
/// known.
fn gives_last_time(
    trip: &TripUpdate,
    place: &Place,
    vehicle: Option<&VehiclePosition>,
    facts: &FeedFacts,
) -> bool {
    let ahead = place.ahead.as_slice();
    let Some(last) = ahead.last().filter(|_| is_staten_island_railway(trip)) else {
        return true;
    };
    if ahead.len() == 1 {
        return last.time.duration_since(facts.clock) <= LAST_LEG_LONGEST;
    }
    facts
        .last_time(ahead, place.position, vehicle)
        .is_none_or(|time| last.time.duration_since(time) <= LAST_LEG_SLACK)
}

/// Whether `feed` says at `now` when the trip `trip_id` is due at its last stop. The Staten
/// Island Railway's often doesn't for a trip on its way ([One trip](self#one-trip)).
/// `true` if it doesn't have the trip.
#[must_use]
pub fn has_last_time(feed: &FeedMessage, trip_id: &str, now: Timestamp) -> bool {
    let Some(trip) = listed_copy(feed, trip_id).filter(|trip| is_staten_island_railway(trip))
    else {
        return true;
    };
    let facts = FeedFacts::of(feed, now);
    let vehicle = facts.vehicles.get(trip_id);
    let assigned = assigned(trip, facts.reports_assignments);
    let place = place(trip, vehicle, assigned);
    gives_last_time(trip, &place, vehicle, &facts)
}

/// Whether `trip` is on the Staten Island Railway.
fn is_staten_island_railway(trip: &TripUpdate) -> bool {
    let route = trip.trip.route_id.as_deref().and_then(feed_route);
    route.is_some_and(|(route, _)| route == STATEN_ISLAND_RAILWAY)
}

/// Whether `feed` says which trips have a train assigned: whether any of its trips has
/// the MTA's extension. All eight feeds have it on every trip. Whether it says so of any
/// trip isn't enough to go by: on a quiet line, none may have a train for a while.
fn reports_assignments(feed: &FeedMessage) -> bool {
    feed.entity
        .iter()
        .filter_map(|entity| entity.trip_update.as_ref())
        .any(|trip| trip.trip.has_nyct())
}

/// Whether a train is assigned to `trip` ([`Trip::assigned`]), if its feed says
/// ([`reports_assignments`]).
fn assigned(trip: &TripUpdate, reported: bool) -> Option<bool> {
    reported.then(|| trip.trip.is_assigned() == Some(true))
}

/// The positions of trains in `feed`, by trip ID; the first for a trip with several.
///
/// They're decoded here, all of the feed's at once, which takes about a tenth of the
/// time the feed itself does, and only for following a trip: a board never gets here.
fn vehicles(feed: &FeedMessage) -> HashMap<String, VehiclePosition> {
    let mut vehicles = HashMap::new();
    for vehicle in feed.entity.iter().filter_map(FeedEntity::vehicle_position) {
        if let Some(trip_id) = vehicle.trip.as_ref().and_then(|trip| trip.trip_id.clone()) {
            vehicles.entry(trip_id).or_insert(vehicle);
        }
    }
    vehicles
}

/// Every trip in `feed` at `now` whose trip ID is one a feed may give
/// ([`feed_trip_id`]), each once, in the feed's order, as [`trip_stops`] would give it:
/// of a trip listed more than once, the copy it takes. For finding a trip again under
/// another ID ([`Followed::next`](crate::trips::Followed::next)).
#[must_use]
pub fn feed_trips(feed: &FeedMessage, now: Timestamp) -> Vec<Trip> {
    let facts = FeedFacts::of(feed, now);
    let mut order: Vec<&str> = Vec::new();
    let mut copies: HashMap<&str, Vec<&TripUpdate>> = HashMap::new();
    for trip in feed
        .entity
        .iter()
        .filter_map(|entity| entity.trip_update.as_ref())
    {
        let Some(trip_id) = trip.trip.trip_id.as_deref().and_then(feed_trip_id) else {
            continue;
        };
        copies
            .entry(trip_id)
            .or_insert_with(|| {
                order.push(trip_id);
                Vec::new()
            })
            .push(trip);
    }
    order
        .into_iter()
        .filter_map(|trip_id| {
            let copy = preferred_copy(copies.get(trip_id)?.iter().copied())?;
            Some(trip_of(copy, trip_id, &facts))
        })
        .collect()
}

/// Of the trips in `feed` at `now` whose trip ID has the base `base`
/// ([`base_trip_id`]), but that `skip` doesn't leave out, the one [`trip_stops`]'s
/// rule takes, as if they
/// were copies of one trip: one that has left its first stop over one still at it,
/// then the one due at its last stop later, then the first. `None` if there's none.
#[must_use]
pub fn trip_with_base(
    feed: &FeedMessage,
    base: &str,
    now: Timestamp,
    skip: impl Fn(&str) -> bool,
) -> Option<Trip> {
    let matching = feed
        .entity
        .iter()
        .filter_map(|entity| entity.trip_update.as_ref())
        .filter(|trip| {
            trip.trip
                .trip_id
                .as_deref()
                .and_then(feed_trip_id)
                .is_some_and(|trip_id| base_trip_id(trip_id) == Some(base) && !skip(trip_id))
        });
    let copy = preferred_copy(matching)?;
    Some(trip_of(
        copy,
        copy.trip.trip_id.as_deref()?,
        &FeedFacts::of(feed, now),
    ))
}

/// The trip IDs in `feed` that a feed may give ([`feed_trip_id`]).
#[must_use]
pub fn trip_ids(feed: &FeedMessage) -> HashSet<String> {
    feed.entity
        .iter()
        .filter_map(|entity| entity.trip_update.as_ref()?.trip.trip_id.as_deref())
        .filter_map(feed_trip_id)
        .map(str::to_owned)
        .collect()
}

/// A trip ID's base: everything up to and including the direction letter after its
/// route, such as `105400_2..N` for `105400_2..N14R`. `None` if it has none: no `_`,
/// or no `N` or `S` after the route and its dots.
///
/// The MTA changes a trip's ID mid-trip, now and then, by dropping what follows the
/// direction letter, the trip's stopping pattern: in a 24-hour recording, 76 of the 80
/// changes on the 1 to 7. The base stays, and names the same trip.
///
/// ```
/// use subway::arrivals::base_trip_id;
///
/// assert_eq!(base_trip_id("105400_2..N14R"), Some("105400_2..N"));
/// assert_eq!(base_trip_id("105400_2..N"), Some("105400_2..N"));
/// assert_eq!(base_trip_id("068400_GS.S01R"), Some("068400_GS.S"));
/// assert_eq!(base_trip_id("105400_2..X"), None);
/// assert_eq!(base_trip_id("105400"), None);
/// ```
#[must_use]
pub fn base_trip_id(trip_id: &str) -> Option<&str> {
    let start = trip_id.find('_')? + 1;
    let shape = &trip_id[start..];
    let dots = shape.find('.')?;
    let after = shape[dots..].trim_start_matches('.');
    let letter = shape.len() - after.len();
    match after.bytes().next()? {
        b'N' | b'S' => Some(&trip_id[..=start + letter]),
        _ => None,
    }
}

/// Of the `copies` of one trip in a feed, the one [`trip_stops`] takes: one that has
/// left its first stop over one still at it, then the one predicted to reach its last
/// stop later, then the first. `None` if there are none.
///
/// Each copy is ranked once, so a feed of many copies, each with many stops, takes
/// time in proportion to its size: feeds are untrusted.
fn preferred_copy<'t>(copies: impl Iterator<Item = &'t TripUpdate>) -> Option<&'t TripUpdate> {
    let mut best: Option<((bool, Option<i64>), &TripUpdate)> = None;
    for copy in copies {
        let rank = copy_rank(copy);
        if best.as_ref().is_none_or(|(best, _)| rank > *best) {
            best = Some((rank, copy));
        }
    }
    best.map(|(_, copy)| copy)
}

/// How [`preferred_copy`] ranks a copy of a trip, higher first: whether it has left
/// its first stop, then its predicted time at its last stop, if it has one.
fn copy_rank(trip: &TripUpdate) -> (bool, Option<i64>) {
    #[cfg(test)]
    RANKED.with(|ranked| ranked.set(ranked.get() + 1));
    let last_time = trip.stop_time_update.iter().rev().find_map(stop_time);
    (!at_first_stop(trip), last_time)
}

#[cfg(test)]
thread_local! {
    /// How many times [`copy_rank`] has ranked a copy on this thread, for the test
    /// that each copy is ranked once.
    static RANKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Whether `trip` hasn't left its first stop: the feed lists that stop with a
/// departure time and no arrival time, as it lists a trip's origin until the train
/// leaves ([`likely_ghost`]).
fn at_first_stop(trip: &TripUpdate) -> bool {
    trip.stop_time_update.first().is_some_and(|first| {
        first.arrival.and_then(|event| event.time).is_none()
            && first.departure.and_then(|event| event.time).is_some()
    })
}

/// Whether the train of `trip` hasn't left its first stop ([`Trip::at_first_stop`]), by the
/// stops it lists ([`at_first_stop`]) and its train's position, `vehicle`.
///
/// Now and then the 1 to 7's feed lists a stop on the way as it does an origin, as for a 6
/// at Parkchester, 32nd on its run, so the train's place in its run decides, if it's past
/// the first. Not without a train `assigned`: then the vehicle, if there's one, is that of
/// another trip with the same ID, done with its run.
fn is_at_first_stop(
    trip: &TripUpdate,
    vehicle: Option<&VehiclePosition>,
    assigned: Option<bool>,
) -> bool {
    let further_on = assigned == Some(true)
        && vehicle
            .and_then(|vehicle| vehicle.current_stop_sequence)
            .is_some_and(|place| place > 1);
    at_first_stop(trip) && !further_on
}

/// A stop time update's predicted time, in Unix seconds: its arrival, or else its
/// departure.
fn stop_time(update: &StopTimeUpdate) -> Option<i64> {
    update
        .arrival
        .and_then(|event| event.time)
        .or_else(|| update.departure.and_then(|event| event.time))
}

/// `trip`, whose trip ID is `trip_id`, as a [`Trip`], with what its feed's `facts`
/// tell.
fn trip_of(trip: &TripUpdate, trip_id: &str, facts: &FeedFacts) -> Trip {
    let (route, express) =
        feed_route(trip.trip.route_id.as_deref().unwrap_or("")).unwrap_or((UNKNOWN_ROUTE, false));
    let direction = trip.stop_time_update.iter().find_map(|update| {
        match update.stop_id.as_deref()?.chars().next_back()? {
            'N' => Some(Direction::North),
            'S' => Some(Direction::South),
            _ => None,
        }
    });
    let assigned = assigned(trip, facts.reports_assignments);
    let vehicle = facts.vehicles.get(trip_id);
    let at_first_stop = is_at_first_stop(trip, vehicle, assigned);
    let mut place = place(trip, vehicle, assigned);
    if route == STATEN_ISLAND_RAILWAY
        && place.position != Some(Position::NotStarted)
        && !gives_last_time(trip, &place, vehicle, facts)
        && let Some(time) = facts.last_time(&place.ahead, place.position, vehicle)
        && let Some(last) = place.ahead.last_mut()
    {
        last.time = time;
    }
    Trip {
        trip_id: trip_id.to_owned(),
        route: route.to_owned(),
        express,
        direction,
        headsign: headsigns::headsign(trip_id, last_stop_id(trip)),
        rerouted_from: headsigns::rerouted_from(trip_id, last_stop_id(trip)),
        stops: place.ahead,
        untimed: untimed_stops(&trip.stop_time_update),
        at_first_stop,
        position: place.position,
        assigned,
        likely_ghost: at_first_stop && likely_ghost(trip, facts.clock),
    }
}

/// The stops riders know among `updates`, each with its predicted time
/// ([`Trip::stops`]).
fn known_stops(updates: &[StopTimeUpdate]) -> Vec<TripStop> {
    updates
        .iter()
        .filter_map(|update| {
            let time = Timestamp::from_second(stop_time(update)?).ok()?;
            let (stop_id, name) = headsigns::known_stop(update.stop_id.as_deref()?)?;
            Some(TripStop {
                stop_id,
                name,
                time,
            })
        })
        .collect()
}

/// The IDs of the stops riders know among `updates` that have no time
/// ([`Trip::untimed`]).
fn untimed_stops(updates: &[StopTimeUpdate]) -> Vec<&'static str> {
    let mut seen = HashSet::new();
    updates
        .iter()
        .filter(|update| stop_time(update).is_none())
        .filter_map(|update| headsigns::known_stop(update.stop_id.as_deref()?))
        .map(|(stop_id, _)| stop_id)
        .filter(|stop_id| seen.insert(*stop_id))
        .collect()
}

/// The stops a train has left, as far as one snapshot of its feed tells
/// ([`already_left`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AlreadyLeft {
    /// The last stops it has left, in the order it left them, if the feed names any.
    pub stops: Vec<PassedStop>,
    /// How many stops it can have left in all, those included.
    pub at_most: usize,
}

/// What `feed` says about the stops that the train of the trip `trip_id` has left, from
/// the train's position; nothing if the trip isn't in it, or its train's position isn't,
/// as before the trip starts, or if no train is assigned to it.
///
/// Trip updates list only the stops ahead. But the A, C and E, among others, report a
/// train that has just left a stop as still there, though its trip no longer lists that
/// stop; and now and then a train at a stop while its trip still lists the ones before.
#[must_use]
pub fn already_left(feed: &FeedMessage, trip_id: &str) -> AlreadyLeft {
    let vehicle = feed
        .entity
        .iter()
        .filter_map(FeedEntity::vehicle_position)
        .find(|vehicle| {
            vehicle
                .trip
                .as_ref()
                .and_then(|trip| trip.trip_id.as_deref())
                == Some(trip_id)
        });
    listed_copy(feed, trip_id).map_or_default(|trip| {
        let assigned = assigned(trip, reports_assignments(feed));
        place(trip, vehicle.as_ref(), assigned).left
    })
}

/// Where a trip's train is along it, as [`place`] works it out.
struct Place {
    /// The stops it has yet to leave ([`Trip::stops`]).
    ahead: Vec<TripStop>,
    /// Where it is relative to the first of those ([`Trip::position`]).
    position: Option<Position>,
    /// What's known of those it has left.
    left: AlreadyLeft,
}

/// Where the train of `trip` is, by the stops the trip lists and the train's position,
/// `vehicle`, if the feed gives it, and whether a train is `assigned` to the trip
/// ([`Trip::assigned`]).
///
/// - A trip still at its first stop hasn't started, whatever its train: one whose feed
///   says so ([`is_at_first_stop`]), or whose train is stopped at the first stop listed, or
///   on its way there, without having made a stop before ([`has_started`]). The lettered
///   lines report a train "stopped at" its first stop for a moment before it leaves.
/// - Without a train, nothing else is known: the vehicle is the schedule's (see [One
///   trip](self#one-trip)).
/// - A train on its way to the first stop listed, or stopped there, is just that.
/// - A train stopped at a stop the trip no longer lists has just left it, whether riders
///   know that stop or it's only a point on the track ([`is_platform`]). That's how the
///   lettered lines but the L report every train between two stops: in a 24-hour
///   recording of the A C E, no train that had started was reported any other way.
/// - A train stopped at a stop further down the list has passed those before.
/// - A position that names anything else, such as a stop in the other direction, says
///   nothing.
fn place(trip: &TripUpdate, vehicle: Option<&VehiclePosition>, assigned: Option<bool>) -> Place {
    let updates = &trip.stop_time_update;
    let unknown = |ahead| Place {
        ahead,
        position: None,
        left: AlreadyLeft::default(),
    };
    let not_started = |ahead| Place {
        position: Some(Position::NotStarted),
        ..unknown(ahead)
    };
    let ahead = known_stops(updates);
    let Some(first) = ahead.first() else {
        return unknown(ahead);
    };
    if is_at_first_stop(trip, vehicle, assigned) {
        // The first stop listed could be one riders don't know, left out of `ahead`.
        let there = updates[0].stop_id.as_deref() == Some(first.stop_id);
        return if there {
            not_started(ahead)
        } else {
            unknown(ahead)
        };
    }
    let Some((vehicle, stop_id)) =
        vehicle.and_then(|vehicle| Some((vehicle, vehicle.stop_id.as_deref()?)))
    else {
        return unknown(ahead);
    };
    let started = has_started(vehicle);
    if !started && first.stop_id == stop_id {
        return not_started(ahead);
    }
    if assigned == Some(false) {
        return unknown(ahead);
    }
    let listed = updates
        .iter()
        .position(|update| update.stop_id.as_deref() == Some(stop_id));
    // The stops before the one the vehicle names.
    let before = stops_before(trip, vehicle);
    match (vehicle.current_status(), listed) {
        (VehicleStopStatus::StoppedAt, Some(index)) => {
            let passed: Vec<PassedStop> = known_stops(&updates[..index])
                .into_iter()
                .map(|stop| PassedStop::unseen(stop.stop_id, stop.name))
                .collect();
            let ahead = known_stops(&updates[index..]);
            let position = match ahead.first() {
                Some(first) if first.stop_id == stop_id => Some(Position::AtStop),
                // At a point on the track before it.
                Some(_) if started => Some(Position::OnTheWay),
                _ => None,
            };
            Place {
                ahead,
                position,
                left: AlreadyLeft {
                    at_most: before.max(passed.len()),
                    stops: passed,
                },
            }
        }
        (VehicleStopStatus::StoppedAt, None)
            if is_platform(stop_id) && same_direction(stop_id, first.stop_id) =>
        {
            let stops: Vec<PassedStop> = headsigns::known_stop(stop_id)
                .map(|(stop_id, name)| PassedStop::unseen(stop_id, name))
                .into_iter()
                .collect();
            Place {
                ahead,
                position: Some(Position::OnTheWay),
                left: AlreadyLeft {
                    at_most: before.saturating_add(stops.len()),
                    stops,
                },
            }
        }
        (VehicleStopStatus::IncomingAt | VehicleStopStatus::InTransitTo, Some(index))
            if started && known_stops(&updates[..index]).is_empty() =>
        {
            Place {
                ahead,
                position: Some(Position::OnTheWay),
                left: AlreadyLeft {
                    stops: Vec::new(),
                    at_most: before,
                },
            }
        }
        _ => unknown(ahead),
    }
}

/// Whether the train of `vehicle` has left its first stop, by its place in its run
/// ([`VehiclePosition::current_stop_sequence`]): at its first stop, it has none, or 0 on
/// the L. (On the 1 to 7 it's 1, but their trips say themselves that they're still there,
/// see [`at_first_stop`].)
fn has_started(vehicle: &VehiclePosition) -> bool {
    vehicle.current_stop_sequence.is_some_and(|place| place > 0)
}

/// How many stops the train of `trip` can have made before the one `vehicle` names, by
/// its place in the train's run ([`VehiclePosition::current_stop_sequence`]): none if
/// it has no place, as before the train leaves its first stop.
fn stops_before(trip: &TripUpdate, vehicle: &VehiclePosition) -> usize {
    // The 1 to 7 count from 1.
    let first = trip
        .trip
        .route_id
        .as_deref()
        .is_some_and(|route| route.starts_with(|c: char| c.is_ascii_digit()));
    vehicle
        .current_stop_sequence
        .map_or(0, |place| place.saturating_sub(u32::from(first)))
        .try_into()
        .unwrap_or(usize::MAX)
}

/// Whether `stop_id` looks like a platform's: a letter or digit for the line, two digits
/// and a direction, as all of the bundled stops' do, and those of the points on the track
/// that the feeds list beside them, such as `A39N`.
fn is_platform(stop_id: &str) -> bool {
    let [line, tens, ones, b'N' | b'S'] = stop_id.as_bytes() else {
        return false;
    };
    line.is_ascii_alphanumeric() && tens.is_ascii_digit() && ones.is_ascii_digit()
}

/// Whether two platform stop IDs are in the same direction, by their last letters.
fn same_direction(a: &str, b: &str) -> bool {
    a.as_bytes().last() == b.as_bytes().last()
}

/// How old a feed can get before the board warns that times may be off (ARR-7).
pub const STALE_AFTER: SignedDuration = SignedDuration::from_mins(2);

/// How old the oldest feed is: `now` minus its header timestamp. `None` if no feed
/// says when it was generated.
#[must_use]
pub fn oldest_feed_age<'a>(
    feeds: impl IntoIterator<Item = &'a FeedMessage>,
    now: Timestamp,
) -> Option<SignedDuration> {
    feeds
        .into_iter()
        .filter_map(|feed| i64::try_from(feed.header.timestamp?).ok())
        .filter_map(|seconds| Timestamp::from_second(seconds).ok())
        .map(|generated| now.duration_since(generated))
        .max()
}

/// How many whole minutes old the data is, if the oldest feed is more than
/// [`STALE_AFTER`] old (ARR-7): the board then says "Data is N min old".
#[must_use]
pub fn stale_minutes<'a>(
    feeds: impl IntoIterator<Item = &'a FeedMessage>,
    now: Timestamp,
) -> Option<i64> {
    oldest_feed_age(feeds, now)
        .filter(|age| *age > STALE_AFTER)
        .map(|age| age.as_secs() / 60)
}

#[cfg(test)]
mod tests {
    use prost::Message as _;

    use super::*;
    use crate::gtfs_rt::{
        FeedEntity, FeedHeader, NyctTripDescriptor, StopTimeEvent, StopTimeUpdate, TripDescriptor,
    };

    /// "Now" in these tests: 2026-11-14 11:23:55 New York time.
    const NOW: i64 = 1_794_673_435;

    /// A thirty-minute window.
    const WINDOW: SignedDuration = SignedDuration::from_mins(30);

    /// An instant `offset` seconds after [`NOW`].
    fn at(offset: i64) -> Timestamp {
        Timestamp::from_second(NOW + offset).unwrap()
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

    /// A trip update.
    fn trip(trip_id: &str, route_id: &str, stops: Vec<StopTimeUpdate>) -> TripUpdate {
        TripUpdate {
            trip: TripDescriptor {
                trip_id: Some(trip_id.to_owned()),
                route_id: Some(route_id.to_owned()),
                nyct: None,
            },
            stop_time_update: stops,
        }
    }

    /// A feed generated at [`NOW`], holding these trips.
    fn feed(trips: Vec<TripUpdate>) -> FeedMessage {
        FeedMessage {
            header: FeedHeader {
                gtfs_realtime_version: "1.0".to_owned(),
                timestamp: Some(NOW.unsigned_abs()),
            },
            entity: trips
                .into_iter()
                .enumerate()
                .map(|(i, trip)| FeedEntity {
                    id: i.to_string(),
                    trip_update: Some(trip),
                    vehicle: None,
                })
                .collect(),
        }
    }

    /// Arrivals at Union Sq's 4 5 6 platform (`635`) in [`WINDOW`].
    fn at_635(feed: &FeedMessage, filter: &Filter) -> Vec<Arrival> {
        upcoming([feed], &["635"], at(0), WINDOW, filter)
    }

    /// ARR-4: a trip's first stop at the station gives one arrival, with its route,
    /// direction, platform, time, headsign and trip ID.
    #[test]
    fn one_arrival() {
        let feed = feed(vec![trip(
            "063100_6..S01R",
            "6",
            vec![stop("631S", 60), stop("635S", 300), stop("640S", 900)],
        )]);
        let arrivals = at_635(&feed, &Filter::default());
        assert_eq!(
            arrivals,
            [Arrival {
                route: "6".to_owned(),
                express: false,
                direction: Direction::South,
                headsign: headsigns::headsign("063100_6..S01R", Some("640S")),
                platform: "635".to_owned(),
                time: at(300),
                trip_id: Some("063100_6..S01R".to_owned()),
                likely_ghost: false,
            }]
        );
    }

    /// ARR-3: a trip ID is kept only if it's 1 to 64 printable ASCII characters; the
    /// train is still listed without one.
    #[test]
    fn untrusted_trip_ids() {
        let longest = format!("063100_6..S01R{}", "x".repeat(50));
        for (trip_id, kept) in [
            ("063100_6..S01R", true),
            (longest.as_str(), true),
            (&format!("{longest}x"), false),
            ("063100_6..S01R\u{1b}]0;x\u{7}", false),
            ("063100_6..S01R\u{9b}", false),
            ("063100_6..S01R\u{7f}", false),
            ("!063100_6..S01R~", true),
            ("\u{202e}063100_6..S01R", false),
            ("063100 6..S01R", false),
            ("063100_6..S01R·", false),
            ("", false),
        ] {
            let feed = feed(vec![trip(
                trip_id,
                "6",
                vec![stop("635S", 300), stop("640S", 900)],
            )]);
            let arrivals = at_635(&feed, &Filter::default());
            assert_eq!(arrivals.len(), 1, "{trip_id:?}");
            let expected = kept.then(|| trip_id.to_owned());
            assert_eq!(arrivals[0].trip_id, expected, "{trip_id:?}");
        }
    }

    /// ARR-4: a train that ends at the station isn't listed.
    #[test]
    fn terminating_trains_are_left_out() {
        let feed = feed(vec![trip(
            "1_6..S",
            "6",
            vec![stop("631S", 60), stop("635S", 300)],
        )]);
        assert_eq!(at_635(&feed, &Filter::default()), []);
    }

    /// The last stop is the last one listed, unless one listed without a time, anywhere in
    /// the list, is the end of the line for trains that way: 8 Av for the L to Manhattan.
    /// Another stop without a time isn't, nor is the other end of the line, nor one with a
    /// time.
    #[test]
    fn last_stops() {
        let untimed = |stop_id| StopTimeUpdate {
            arrival: None,
            ..stop(stop_id, 0)
        };
        let timed = |stop_id| stop(stop_id, 60);
        for (stops, last) in [
            (
                vec![timed("L03N"), timed("L02N"), timed("L01N")],
                Some("L01N"),
            ),
            (
                vec![untimed("L01N"), timed("L03N"), timed("L02N")],
                Some("L01N"),
            ),
            (
                vec![timed("L03N"), untimed("L01N"), timed("L02N")],
                Some("L01N"),
            ),
            (
                vec![timed("L03N"), timed("L02N"), untimed("L01N")],
                Some("L01N"),
            ),
            (vec![untimed("L01N")], Some("L01N")),
            (
                vec![untimed("L05N"), timed("L03N"), timed("L02N")],
                Some("L02N"),
            ),
            (
                vec![timed("L01N"), timed("L03N"), timed("L02N")],
                Some("L02N"),
            ),
            (
                vec![untimed("L01S"), timed("L02S"), timed("L03S")],
                Some("L03S"),
            ),
            (
                vec![untimed("L01N"), timed("L02S"), timed("L03S")],
                Some("L03S"),
            ),
            (vec![timed("L03N"), untimed("nope")], Some("nope")),
            (vec![], None),
        ] {
            let trip = trip("1_L..N", "L", stops);
            assert_eq!(last_stop_id(&trip), last, "{:?}", trip.stop_time_update);
        }
    }

    /// A list of one or two stops of a trip without a train doesn't say where it goes, unless
    /// that's where its ID says it does, as for the shuttle, or its ID says nothing. A longer
    /// one does, and so does that of a train, which may be near its end.
    #[test]
    fn last_stop_of_a_short_list() {
        let lefferts = ["A63S", "A64S", "A65S"];
        let shuttle = ["902S", "901S"];
        for (trip_id, stops, train, known) in [
            ("043250_A..S58R", &lefferts[1..], false, false),
            ("043250_A..S58R", &lefferts[2..], false, false),
            ("043250_A..S58R", &lefferts[..], false, true),
            ("043250_A..S58R", &lefferts[1..], true, true),
            ("043250_A..S", &lefferts[1..], false, true),
            ("068400_GS.S01R", &shuttle[..], false, true),
        ] {
            let list = (60..).step_by(60).zip(stops);
            let mut trip = trip(
                trip_id,
                "A",
                list.map(|(time, stop_id)| stop(stop_id, time)).collect(),
            );
            let nyct = NyctTripDescriptor {
                is_assigned: train.then_some(true),
            };
            trip.trip.nyct = Some(nyct.encode_to_vec());
            assert_eq!(
                last_stop(&trip).is_some(),
                known,
                "{trip_id} {stops:?} {train}"
            );
        }
    }

    /// ARR-4: only the first stop at the station counts, even if it's out of the
    /// window and a later one isn't.
    #[test]
    fn only_the_first_matching_stop_counts() {
        let feed = feed(vec![trip(
            "1_6..S",
            "6",
            vec![stop("635S", -120), stop("635N", 300), stop("640S", 900)],
        )]);
        assert_eq!(at_635(&feed, &Filter::default()), []);
    }

    /// ARR-4: the window runs from 30 seconds ago to `window` from now, inclusive.
    #[test]
    fn window_edges() {
        let times = |offset| {
            let feed = feed(vec![trip(
                "1_6..S",
                "6",
                vec![stop("635S", offset), stop("640S", offset + 60)],
            )]);
            at_635(&feed, &Filter::default()).len()
        };
        assert_eq!(times(-30), 1, "30 seconds ago is still in the station");
        assert_eq!(times(-31), 0);
        assert_eq!(times(1800), 1, "the end of the window is included");
        assert_eq!(times(1801), 0);
    }

    /// ARR-4: without an arrival time, the departure time counts; with neither, the
    /// trip is skipped.
    #[test]
    fn departure_time_fallback() {
        let mut departing = stop("635S", 0);
        departing.departure = Some(StopTimeEvent {
            time: Some(NOW + 240),
        });
        departing.arrival = None;
        let mut timeless = departing.clone();
        timeless.departure = None;
        let mut empty_arrival = departing.clone();
        empty_arrival.arrival = Some(StopTimeEvent { time: None });

        for (update, expected) in [
            (departing, Some(at(240))),
            (empty_arrival, Some(at(240))),
            (timeless, None),
        ] {
            let feed = feed(vec![trip("1_6..S", "6", vec![update, stop("640S", 900)])]);
            let times: Vec<Timestamp> = at_635(&feed, &Filter::default())
                .iter()
                .map(|a| a.time)
                .collect();
            assert_eq!(times, expected.into_iter().collect::<Vec<_>>());
        }
    }

    /// ARR-4: a stop ID whose last letter isn't N or S matches the platform but gives
    /// no arrival: without a direction, it belongs on neither side of the board.
    #[test]
    fn unknown_direction_letter() {
        let feed = feed(vec![trip(
            "1_6..S",
            "6",
            vec![stop("635X", 60), stop("640S", 900)],
        )]);
        assert_eq!(at_635(&feed, &Filter::default()), []);
    }

    /// ARR-4: arrivals are sorted by time; equal times keep the feeds' order.
    #[test]
    fn sorted_by_time_then_feed_order() {
        let first = feed(vec![
            trip("a_6..S", "6", vec![stop("635S", 300), stop("640S", 900)]),
            trip("b_4..S", "4", vec![stop("635S", 120), stop("640S", 900)]),
        ]);
        let second = feed(vec![trip(
            "c_5..S",
            "5",
            vec![stop("635S", 300), stop("640S", 900)],
        )]);
        let routes: Vec<String> = upcoming(
            [&first, &second],
            &["635"],
            at(0),
            WINDOW,
            &Filter::default(),
        )
        .into_iter()
        .map(|a| a.route)
        .collect();
        assert_eq!(routes, ["4", "6", "5"]);
    }

    /// ARR-4, ARR-3: the line filter uses rider route names in any case, so "6" also
    /// matches the 6 express.
    #[test]
    fn line_filter() {
        let mixed = feed(vec![
            trip("a_6X..S", "6X", vec![stop("635S", 60), stop("640S", 900)]),
            trip("b_4..S", "4", vec![stop("635S", 120), stop("640S", 900)]),
        ]);
        let filter = Filter {
            lines: vec!["6".to_owned()],
            direction: None,
        };
        let arrivals = at_635(&mixed, &filter);
        assert_eq!(arrivals.len(), 1);
        assert_eq!(
            (arrivals[0].route.as_str(), arrivals[0].express),
            ("6", true)
        );

        let gs = feed(vec![trip(
            "a_GS.S",
            "GS",
            vec![stop("902S", 60), stop("901S", 300)],
        )]);
        let filter = Filter {
            lines: vec!["s".to_owned()],
            direction: None,
        };
        assert_eq!(upcoming([&gs], &["902"], at(0), WINDOW, &filter).len(), 1);
    }

    /// ARR-4, BRD-5: past the window, the first train each way, north first, with the
    /// filter applied; none when the feeds have nothing later.
    #[test]
    fn first_trains_after_the_window() {
        let trips = feed(vec![
            trip("a_6..S", "6", vec![stop("635S", 600), stop("640S", 4000)]),
            trip("b_6..S", "6", vec![stop("635S", 2400), stop("640S", 4000)]),
            trip("c_6..S", "6", vec![stop("635S", 3000), stop("640S", 4000)]),
            trip("d_4..N", "4", vec![stop("635N", 2000), stop("640N", 4000)]),
            trip("e_6..N", "6", vec![stop("635N", 2700), stop("640N", 4000)]),
        ]);
        let later = |lines: &[&str]| -> Vec<(String, Direction, i64)> {
            let filter = Filter {
                lines: lines.iter().map(|&line| line.to_owned()).collect(),
                direction: None,
            };
            first_after([&trips], &["635"], at(0), WINDOW, &filter)
                .into_iter()
                .map(|a| (a.route, a.direction, a.time.duration_since(at(0)).as_secs()))
                .collect()
        };
        assert_eq!(
            later(&[]),
            [
                ("4".to_owned(), Direction::North, 2000),
                ("6".to_owned(), Direction::South, 2400),
            ]
        );
        assert_eq!(
            later(&["6"]),
            [
                ("6".to_owned(), Direction::North, 2700),
                ("6".to_owned(), Direction::South, 2400),
            ]
        );
        assert_eq!(later(&["L"]), []);

        // A train due just as the window ends is in it, not after it.
        let edge = feed(vec![
            trip("a_6..S", "6", vec![stop("635S", 1800), stop("640S", 4000)]),
            trip("b_6..S", "6", vec![stop("635S", 1801), stop("640S", 4000)]),
        ]);
        let after = first_after([&edge], &["635"], at(0), WINDOW, &Filter::default());
        assert_eq!(after.len(), 1, "{after:?}");
        assert_eq!(after[0].time, at(1801));
    }

    /// ARR-4, BRD-5: the next train is looked for only up to `NEXT_HORIZON` ahead: a
    /// prediction further out is left out, however a feed gives it.
    #[test]
    fn first_after_stops_at_the_horizon() {
        let horizon = NEXT_HORIZON.as_secs();
        let trips = feed(vec![
            trip(
                "a_6..S",
                "6",
                vec![stop("635S", horizon), stop("640S", horizon + 60)],
            ),
            trip(
                "b_6..N",
                "6",
                vec![stop("635N", horizon + 1), stop("629N", horizon + 60)],
            ),
            trip(
                "c_6..N",
                "6",
                vec![stop("635N", 9 * 86_400), stop("629N", 9 * 86_400 + 60)],
            ),
        ]);
        let later = first_after([&trips], &["635"], at(0), WINDOW, &Filter::default());
        assert_eq!(later.len(), 1, "{later:?}");
        assert_eq!(later[0].direction, Direction::South);
        assert_eq!(NEXT_HORIZON, SignedDuration::from_hours(3));
    }

    /// ARR-4, CLI-5: an express line, "6X", matches only the 6 express, and "6" next
    /// to it still matches every 6.
    #[test]
    fn express_line_filter() {
        let mixed = feed(vec![
            trip("a_6X..S", "6X", vec![stop("635S", 60), stop("640S", 900)]),
            trip("b_6..S", "6", vec![stop("635S", 120), stop("640S", 900)]),
            trip("c_4..S", "4", vec![stop("635S", 180), stop("640S", 900)]),
        ]);
        let trains = |lines: &[&str]| -> Vec<(String, bool)> {
            let filter = Filter {
                lines: lines.iter().map(|&line| line.to_owned()).collect(),
                direction: None,
            };
            at_635(&mixed, &filter)
                .into_iter()
                .map(|a| (a.route, a.express))
                .collect()
        };
        let express = || ("6".to_owned(), true);
        let local = || ("6".to_owned(), false);
        assert_eq!(trains(&["6x"]), [express()]);
        assert_eq!(trains(&["6X", "6"]), [express(), local()]);
        assert_eq!(trains(&["6"]), [express(), local()]);
    }

    /// ARR-3: only route names of 1 to 4 ASCII letters and digits, after mapping, are
    /// taken from a feed.
    #[test]
    fn feed_routes() {
        for (route_id, expected) in [
            ("6", Some(("6", false))),
            ("6X", Some(("6", true))),
            ("GS", Some(("S", false))),
            ("SS", Some(("SIR", false))),
            ("ABCD", Some(("ABCD", false))),
            ("ABCDE", None),
            ("", None),
            ("X", Some(("X", false))),
            ("fx", Some(("fx", false))),
            ("\u{1b}X", None),
            ("6\u{1b}[2J", None),
            ("6 ", None),
            ("é", None),
            ("６", None),
            ("\u{202e}L", None),
            ("L\u{9b}", None),
        ] {
            assert_eq!(feed_route(route_id), expected, "{route_id:?}");
        }
    }

    /// ARR-3, ARR-4: a train whose route ID isn't a route name is still listed, as
    /// route `?`, never with the feed's text; a missing route ID is `?` too.
    #[test]
    fn hostile_route_ids() {
        let mut unnamed = trip("c_6..S", "", vec![stop("635S", 180), stop("640S", 900)]);
        unnamed.trip.route_id = None;
        let feed = feed(vec![
            trip(
                "a_6..S",
                "\u{1b}]0;pwned\u{7}6",
                vec![stop("635S", 60), stop("640S", 900)],
            ),
            trip(
                "b_6X..S",
                "\u{1b}X",
                vec![stop("635S", 120), stop("640S", 900)],
            ),
            unnamed,
        ]);
        let routes: Vec<(String, bool)> = at_635(&feed, &Filter::default())
            .into_iter()
            .map(|a| (a.route, a.express))
            .collect();
        assert_eq!(routes, vec![("?".to_owned(), false); 3]);
        let six = Filter {
            lines: vec!["6".to_owned()],
            direction: None,
        };
        assert_eq!(at_635(&feed, &six), []);
    }

    /// ARR-4: the direction filter applies after sorting.
    #[test]
    fn direction_filter() {
        let feed = feed(vec![
            trip("a_6..S", "6", vec![stop("635S", 60), stop("640S", 900)]),
            trip("b_6..N", "6", vec![stop("635N", 120), stop("631N", 900)]),
        ]);
        let filter = Filter {
            lines: Vec::new(),
            direction: Some(Direction::North),
        };
        let arrivals = at_635(&feed, &filter);
        assert_eq!(arrivals.len(), 1);
        assert_eq!(arrivals[0].direction, Direction::North);
    }

    /// A stop time update at `stop_id` with only a departure, `offset` seconds after
    /// [`NOW`]: how the MTA lists a trip's origin until it leaves.
    fn origin(stop_id: &str, offset: i64) -> StopTimeUpdate {
        StopTimeUpdate {
            stop_id: Some(stop_id.to_owned()),
            arrival: None,
            departure: Some(StopTimeEvent {
                time: Some(NOW + offset),
            }),
        }
    }

    /// A 6 from Brooklyn Bridge (`640N`), due to leave there `late` seconds before
    /// [`NOW`] and at Union Sq in 6 minutes, with `is_assigned` as given.
    fn waiting(late: i64, assigned: Option<bool>) -> TripUpdate {
        let mut trip = trip(
            "1_6..N",
            "6",
            vec![origin("640N", -late), stop("635N", 360), stop("631N", 600)],
        );
        trip.trip.nyct = Some(
            NyctTripDescriptor {
                is_assigned: assigned,
            }
            .encode_to_vec(),
        );
        trip
    }

    /// A trip that hasn't left its first stop is a likely ghost from 5 minutes late
    /// without a train assigned, and from 10 minutes late with one, never earlier.
    #[test]
    fn likely_ghost_thresholds() {
        for (late, assigned, expected) in [
            (180, None, false),
            (299, None, false),
            (300, None, true),
            (300, Some(false), true),
            (3600, None, true),
            (299, Some(false), false),
            (300, Some(true), false),
            (540, Some(true), false),
            (599, Some(true), false),
            (600, Some(true), true),
            (-120, None, false),
        ] {
            assert_eq!(
                likely_ghost(&waiting(late, assigned), at(0)),
                expected,
                "{late} s late, assigned {assigned:?}"
            );
        }
        let mut bare = waiting(300, Some(true));
        bare.trip.nyct = None;
        assert!(likely_ghost(&bare, at(0)), "no extension is not assigned");
        assert!(!likely_ghost(&waiting(299, Some(true)), at(0)));
    }

    /// A trip whose first stop has an arrival has left its origin, however late, and a
    /// trip with no departure time, or no stops, is never a likely ghost.
    #[test]
    fn likely_ghost_needs_a_waiting_origin() {
        let mut departed = waiting(3600, None);
        departed.stop_time_update.remove(0);
        assert!(!likely_ghost(&departed, at(0)));
        let mut both = waiting(3600, None);
        both.stop_time_update[0].arrival = Some(StopTimeEvent {
            time: Some(NOW - 3600),
        });
        assert!(!likely_ghost(&both, at(0)), "the L lists some origins so");
        let mut timeless = waiting(3600, None);
        timeless.stop_time_update[0].departure = Some(StopTimeEvent { time: None });
        assert!(!likely_ghost(&timeless, at(0)));
        let mut empty_arrival = waiting(3600, None);
        empty_arrival.stop_time_update[0].arrival = Some(StopTimeEvent { time: None });
        assert!(
            likely_ghost(&empty_arrival, at(0)),
            "an arrival without a time is none"
        );
        let mut nothing = waiting(3600, None);
        nothing.stop_time_update.clear();
        assert!(!likely_ghost(&nothing, at(0)));
    }

    /// ARR-4, ARR-7: lateness counts by the feed's clock: a feed generated 10 minutes
    /// ago, whose trips are as they were then, doesn't mark a trip that was only 3
    /// minutes late then, though it's 13 by the wall clock; a fresh one does. A header
    /// in the future, or none, counts as now.
    #[test]
    fn lateness_counts_by_the_feed_clock() {
        let marked_late = |late: i64, generated: Option<i64>| -> Vec<bool> {
            let mut trips = feed(vec![waiting(late, None)]);
            trips.header.timestamp = generated.map(|offset| (NOW + offset).unsigned_abs());
            at_635(&trips, &Filter::default())
                .iter()
                .map(|a| a.likely_ghost)
                .collect()
        };
        let marked = |generated| marked_late(780, generated);
        assert_eq!(marked(Some(-600)), [false]);
        assert_eq!(marked(Some(-480)), [true]);
        assert_eq!(marked(Some(0)), [true]);
        assert_eq!(marked(Some(600)), [true]);
        assert_eq!(marked(None), [true]);
        // A trip 3 minutes late stays unmarked under a header 10 minutes ahead, which
        // would make it 13 minutes late if the header counted.
        assert_eq!(marked_late(180, Some(600)), [false]);
        let mut stale = feed(Vec::new());
        stale.header.timestamp = Some((NOW - 600).unsigned_abs());
        assert_eq!(feed_clock(&stale, at(0)), at(-600));
        stale.header.timestamp = Some((NOW + 600).unsigned_abs());
        assert_eq!(feed_clock(&stale, at(0)), at(0));
        stale.header.timestamp = Some(u64::MAX);
        assert_eq!(feed_clock(&stale, at(0)), at(0));
    }

    /// ARR-4: `upcoming` and `first_after` say which trains are likely ghosts, and
    /// still list them.
    #[test]
    fn arrivals_say_likely_ghost() {
        let trips = feed(vec![
            waiting(420, None),
            waiting(120, None),
            trip("b_6..N", "6", vec![stop("635N", 2400), stop("631N", 2600)]),
        ]);
        let ghosts: Vec<bool> = at_635(&trips, &Filter::default())
            .iter()
            .map(|a| a.likely_ghost)
            .collect();
        assert_eq!(ghosts, [true, false]);
        let mut later = waiting(1200, Some(true));
        later.stop_time_update[1] = stop("635N", 2000);
        let trips = feed(vec![later]);
        let after = first_after([&trips], &["635"], at(0), WINDOW, &Filter::default());
        assert_eq!(after.len(), 1);
        assert!(after[0].likely_ghost);
    }

    /// Each copy of a trip is ranked once, however many there are, so a hostile feed
    /// of many copies, one with many stops without times, takes time in proportion to
    /// its size, not to the copies times the stops.
    #[test]
    fn copies_are_ranked_once() {
        let mut timeless = stop("635S", 0);
        timeless.arrival = None;
        let mut long = trip("1_6..S", "6", vec![timeless; 10_000]);
        long.stop_time_update.insert(0, stop("631S", 60));
        let copies: Vec<TripUpdate> = std::iter::once(long)
            .chain(std::iter::repeat_n(
                trip("1_6..S", "6", vec![stop("631S", 30)]),
                1_000,
            ))
            .collect();
        let trips = feed(copies);
        RANKED.with(|ranked| ranked.set(0));
        let (_, found) = trip_stops([&trips], "1_6..S", at(0)).unwrap();
        assert_eq!(found.stops[0].time, at(60));
        assert_eq!(RANKED.with(std::cell::Cell::get), 1_001);
    }

    /// `feed` with the position of the train of `trip_id` added: `status` at `stop_id`,
    /// `sequence` stops into its run.
    fn with_vehicle(
        mut feed: FeedMessage,
        trip_id: &str,
        status: VehicleStopStatus,
        stop_id: &str,
        sequence: Option<u32>,
    ) -> FeedMessage {
        let vehicle = VehiclePosition {
            trip: Some(TripDescriptor {
                trip_id: Some(trip_id.to_owned()),
                route_id: None,
                nyct: None,
            }),
            current_stop_sequence: sequence,
            current_status: Some(status.into()),
            stop_id: Some(stop_id.to_owned()),
        };
        feed.entity.push(FeedEntity {
            id: format!("{trip_id} vehicle"),
            trip_update: None,
            vehicle: Some(vehicle.encode_to_vec()),
        });
        feed
    }

    /// The IDs of `stops`.
    fn left_ids(left: &AlreadyLeft) -> Vec<&str> {
        assert!(left.stops.iter().all(|stop| stop.left_at.is_none()));
        left.stops.iter().map(|stop| stop.stop_id).collect()
    }

    /// Where a train is, from the position its feed gives, and what that says of the
    /// stops it has left: at the first stop listed; on its way there; just gone from one
    /// no longer listed; or at one further down the list, past those before it. A
    /// position that fits none of these says nothing, and leaves the stops as listed.
    #[test]
    fn positions() {
        use Position::{AtStop, NotStarted, OnTheWay};
        use VehicleStopStatus::{InTransitTo, IncomingAt, StoppedAt};
        let all: &[&str] = &["631S", "635S", "640S"];
        for (status, stop_id, sequence, position, ahead, left, at_most) in [
            (StoppedAt, "631S", Some(5), Some(AtStop), all, &[][..], 4),
            (IncomingAt, "631S", Some(5), Some(OnTheWay), all, &[], 4),
            (InTransitTo, "631S", Some(5), Some(OnTheWay), all, &[], 4),
            // It has just left 51 St.
            (
                StoppedAt,
                "630S",
                Some(4),
                Some(OnTheWay),
                all,
                &["630S"],
                4,
            ),
            // At one further down.
            (
                StoppedAt,
                "635S",
                Some(6),
                Some(AtStop),
                &all[1..],
                &["631S"],
                5,
            ),
            (
                StoppedAt,
                "640S",
                Some(1),
                Some(AtStop),
                &all[2..],
                &["631S", "635S"],
                2,
            ),
            // Without a place in its run, it hasn't started, so it isn't on its way.
            (InTransitTo, "631S", None, Some(NotStarted), all, &[], 0),
            (IncomingAt, "631S", None, Some(NotStarted), all, &[], 0),
            (InTransitTo, "635S", None, None, all, &[], 0),
            (StoppedAt, "631S", None, Some(NotStarted), all, &[], 0),
            (StoppedAt, "631S", Some(0), Some(NotStarted), all, &[], 0),
            (InTransitTo, "631S", Some(0), Some(NotStarted), all, &[], 0),
            // But it can have just left its first stop.
            (StoppedAt, "630S", None, Some(OnTheWay), all, &["630S"], 1),
            // Not a position that says anything.
            (InTransitTo, "635S", Some(6), None, all, &[], 0),
            (InTransitTo, "630S", Some(4), None, all, &[], 0),
            (StoppedAt, "630N", Some(4), None, all, &[], 0),
            (StoppedAt, "", Some(4), None, all, &[], 0),
            (StoppedAt, "garbageS", Some(4), None, all, &[], 0),
            (StoppedAt, "6S", Some(4), None, all, &[], 0),
            (StoppedAt, "\u{e9}9S", Some(4), None, all, &[], 0),
        ] {
            let case = format!("{status:?} {stop_id} {sequence:?}");
            let listed = feed(vec![trip(
                "1_6..S",
                "6",
                vec![stop("631S", 0), stop("635S", 300), stop("640S", 900)],
            )]);
            let feed = with_vehicle(listed, "1_6..S", status, stop_id, sequence);
            let (_, trip) = trip_stops([&feed], "1_6..S", at(0)).unwrap();
            assert_eq!(trip.position, position, "{case}");
            let stops: Vec<&str> = trip.stops.iter().map(|stop| stop.stop_id).collect();
            assert_eq!(stops, ahead, "{case}");
            assert_eq!(feed_trips(&feed, at(0)), [trip], "{case}");
            let known = already_left(&feed, "1_6..S");
            assert_eq!(left_ids(&known), left, "{case}");
            assert_eq!(known.at_most, at_most, "{case}");
        }
    }

    /// Without a train's position, or with another trip's, nothing is known; a trip
    /// still at its first stop hasn't started, whatever its train; and one that lists no stops
    /// has no place to be.
    #[test]
    fn positions_without_a_train() {
        use VehicleStopStatus::{InTransitTo, StoppedAt};
        let position = |feed: &FeedMessage| {
            let left = already_left(feed, "1_6..S");
            let (_, trip) = trip_stops([feed], "1_6..S", at(0)).unwrap();
            (trip.position, trip.stops.len(), left)
        };
        let nothing = AlreadyLeft::default();
        let listed = || {
            feed(vec![trip(
                "1_6..S",
                "6",
                vec![stop("631S", 0), stop("635S", 9)],
            )])
        };
        assert_eq!(position(&listed()), (None, 2, nothing.clone()));
        let other = with_vehicle(listed(), "2_6..S", StoppedAt, "631S", Some(5));
        assert_eq!(position(&other), (None, 2, nothing.clone()));
        assert_eq!(already_left(&other, "3_6..S"), nothing);

        let waiting = || {
            let stops = vec![origin("631S", 60), stop("635S", 300)];
            feed(vec![trip("1_6..S", "6", stops)])
        };
        let there = (Some(Position::NotStarted), 2, nothing.clone());
        assert_eq!(position(&waiting()), there);
        let ahead = with_vehicle(waiting(), "1_6..S", StoppedAt, "635S", Some(5));
        assert_eq!(position(&ahead), there);
        // A first stop riders don't know isn't one of the trip's.
        let yard = feed(vec![trip(
            "1_6..S",
            "6",
            vec![origin("XXXS", 60), stop("635S", 300)],
        )]);
        assert_eq!(position(&yard), (None, 1, nothing.clone()));

        let empty = feed(vec![trip("1_6..S", "6", Vec::new())]);
        let empty = with_vehicle(empty, "1_6..S", InTransitTo, "631S", Some(5));
        assert_eq!(position(&empty), (None, 0, nothing));
    }

    /// Of a trip that no train is assigned to, only whether it's still at its first stop
    /// is known: its vehicle is the schedule's, "stopped" at one stop after the other.
    /// Its list is as the feed gives it, and no stop has been left.
    #[test]
    fn positions_without_an_assigned_train() {
        use VehicleStopStatus::{InTransitTo, IncomingAt, StoppedAt};
        let nyct = |is_assigned| Some(NyctTripDescriptor { is_assigned }.encode_to_vec());
        let not_started = Some(Position::NotStarted);
        for (status, stop_id, sequence, position) in [
            (InTransitTo, "D43N", None, not_started),
            (IncomingAt, "D43N", None, not_started),
            (StoppedAt, "D43N", None, not_started),
            (StoppedAt, "D43N", Some(5), None),
            (InTransitTo, "D43N", Some(5), None),
            // Past the first stops listed, just gone from one, and further down.
            (StoppedAt, "D42N", None, None),
            (StoppedAt, "D42N", Some(1), None),
            (StoppedAt, "D44N", None, None),
            (StoppedAt, "D44N", Some(4), None),
        ] {
            for assigned in [None, Some(false)] {
                let stops = vec![stop("D43N", 0), stop("D42N", 90), stop("D41N", 180)];
                let mut listed = trip("1_Q..N", "Q", stops);
                listed.trip.nyct = nyct(assigned);
                let feed = with_vehicle(feed(vec![listed]), "1_Q..N", status, stop_id, sequence);
                let (_, trip) = trip_stops([&feed], "1_Q..N", at(0)).unwrap();
                let case = format!("{status:?} {stop_id} {sequence:?} {assigned:?}");
                assert_eq!(trip.assigned, Some(false), "{case}");
                assert_eq!(trip.position, position, "{case}");
                assert_eq!(trip.stops.len(), 3, "{case}");
                assert_eq!(already_left(&feed, "1_Q..N"), AlreadyLeft::default());
            }
        }
    }

    /// Of two vehicles for one trip, the first counts, for where the train is and for the
    /// stops it has left alike.
    #[test]
    fn the_first_of_two_vehicles() {
        use VehicleStopStatus::StoppedAt;
        let stops = vec![stop("631S", 0), stop("635S", 300), stop("640S", 900)];
        let mut feed = feed(vec![trip("1_6..S", "6", stops)]);
        for (stop_id, sequence) in [("635S", 6), ("640S", 7)] {
            feed = with_vehicle(feed, "1_6..S", StoppedAt, stop_id, Some(sequence));
        }
        let (_, trip) = trip_stops([&feed], "1_6..S", at(0)).unwrap();
        assert_eq!(trip.position, Some(Position::AtStop));
        assert_eq!(trip.stops[0].stop_id, "635S");
        let left = already_left(&feed, "1_6..S");
        assert_eq!((left_ids(&left), left.at_most), (vec!["631S"], 5));
    }

    /// A train at a point on the track, which riders don't know as a stop, such as
    /// `A39N` between High St (`A40N`) and Fulton St (`A38N`), or on its way to one, is
    /// on its way to the next stop, and the lettered lines count stops from 0.
    #[test]
    fn positions_between_stations() {
        use Position::OnTheWay;
        use VehicleStopStatus::{IncomingAt, StoppedAt};
        for (listed, status, sequence, position, ahead, left, at_most) in [
            (
                &["A39N", "A38N"][..],
                StoppedAt,
                Some(9),
                Some(OnTheWay),
                1,
                &[][..],
                9,
            ),
            (
                &["A39N", "A38N"],
                IncomingAt,
                Some(9),
                Some(OnTheWay),
                1,
                &[],
                9,
            ),
            (&["A38N"], StoppedAt, Some(9), Some(OnTheWay), 1, &[], 9),
            (
                &["A40N", "A39N", "A38N"],
                StoppedAt,
                Some(9),
                Some(OnTheWay),
                1,
                &["A40N"],
                9,
            ),
            (
                &["A40N", "A39N", "A38N"],
                IncomingAt,
                Some(9),
                None,
                2,
                &[],
                0,
            ),
            // Not started.
            (&["A39N", "A38N"], StoppedAt, None, None, 1, &[], 0),
            (&["A39N", "A38N"], IncomingAt, None, None, 1, &[], 0),
        ] {
            let case = format!("{listed:?} {status:?} {sequence:?}");
            let stops = listed.iter().map(|id| stop(id, 60)).collect();
            let feed = feed(vec![trip("1_A..N", "A", stops)]);
            let feed = with_vehicle(feed, "1_A..N", status, "A39N", sequence);
            let (_, trip) = trip_stops([&feed], "1_A..N", at(0)).unwrap();
            assert_eq!(trip.position, position, "{case}");
            assert_eq!(trip.stops.len(), ahead, "{case}");
            let known = already_left(&feed, "1_A..N");
            assert_eq!(left_ids(&known), left, "{case}");
            assert_eq!(known.at_most, at_most, "{case}");
        }
    }

    /// Real trains, in each of the ways the feeds report them (`tests/ghosts.rs` and
    /// `tests/follow.rs` say where the snapshots are from): on the 1 to 7 and the L, at
    /// the next stop or on the way there; on the A C E, also at the stop just left
    /// (an A gone from Broadway Junction), or at one further down the list (an A at
    /// Beach 60 St that still lists Beach 67 St); one that hasn't started, "on its way" to
    /// its first stop or, just before it leaves, "stopped" there; and a Q without a train,
    /// past five stops by its schedule, then with one, at the start of its trip.
    ///
    /// The snapshots in `tests/fixtures/follow/leaving/` are from December 18, 2026, at
    /// 18:58:00, 18:58:30 and 18:59:01, cut to the trips of the downtown C, each as the
    /// feed had it; `trips::tests` says where those in `unassigned/` are from.
    #[test]
    fn real_positions() {
        let ace = include_bytes!("../tests/fixtures/ghosts/gtfs-ace.pb");
        let l = include_bytes!("../tests/fixtures/ghosts/gtfs-l.pb");
        let numbered = include_bytes!("../tests/fixtures/follow/1/gtfs.pb");
        let later = include_bytes!("../tests/fixtures/follow/3/gtfs.pb");
        let waiting = include_bytes!("../tests/fixtures/follow/leaving/1/gtfs-ace.pb");
        let leaving = include_bytes!("../tests/fixtures/follow/leaving/2/gtfs-ace.pb");
        let left_it = include_bytes!("../tests/fixtures/follow/leaving/3/gtfs-ace.pb");
        let unassigned = include_bytes!("../tests/fixtures/follow/unassigned/1/gtfs-nqrw.pb");
        let assigned = include_bytes!("../tests/fixtures/follow/unassigned/3/gtfs-nqrw.pb");
        let not_started = Some(Position::NotStarted);
        for (bytes, trip_id, position, next, left, at_most) in [
            (
                &numbered[..],
                "023950_6..S01R",
                Some(Position::OnTheWay),
                "621S",
                &[][..],
                18,
            ),
            (
                later,
                "023950_6..S",
                Some(Position::AtStop),
                "621S",
                &[],
                18,
            ),
            (l, "129450_L..S", Some(Position::OnTheWay), "L12S", &[], 8),
            (
                ace,
                "122350_A..N55R",
                Some(Position::AtStop),
                "A12N",
                &[],
                30,
            ),
            (
                ace,
                "124700_A..S57R",
                Some(Position::OnTheWay),
                "A55S",
                &["A51S"],
                22,
            ),
            (
                ace,
                "121700_A..S58R",
                Some(Position::AtStop),
                "H07S",
                &["H06S"],
                31,
            ),
            // At its terminal, Ozone Park-Lefferts Blvd.
            (ace, "132400_A..N54R", not_started, "A65N", &[], 0),
            // 168 St, then 163 St-Amsterdam Av.
            (waiting, "113950_C..S04R", not_started, "A09S", &[], 0),
            (leaving, "113950_C..S04R", not_started, "A09S", &[], 0),
            (
                left_it,
                "113950_C..S04R",
                Some(Position::AtStop),
                "A10S",
                &[],
                1,
            ),
            (unassigned, "007450_Q..N39X002", None, "D38N", &[], 0),
            (assigned, "007450_Q..N39X002", not_started, "D43N", &[], 0),
        ] {
            let feed = FeedMessage::decode(bytes).unwrap();
            let (_, trip) = trip_stops([&feed], trip_id, at(0)).unwrap();
            assert_eq!(trip.position, position, "{trip_id}");
            assert_eq!(trip.stops[0].stop_id, next, "{trip_id}");
            let known = already_left(&feed, trip_id);
            assert_eq!(left_ids(&known), left, "{trip_id}");
            assert_eq!(known.at_most, at_most, "{trip_id}");
        }
    }

    /// A train that's further on in its run isn't at its first stop, though its trip lists
    /// the next stop as the 1 to 7's do an origin, and it isn't a likely ghost either; a
    /// real 6 at Parkchester was listed so. But the schedule's copy of a trip is at its
    /// first stop, whatever the vehicle of a train that ran a trip of that ID.
    #[test]
    fn listed_as_an_origin_on_the_way() {
        use VehicleStopStatus::StoppedAt;
        for (sequence, assigned, waits) in [
            (None, true, true),
            (Some(1), true, true),
            (Some(2), true, false),
            (Some(38), false, true),
        ] {
            let feed = feed(vec![waiting(900, Some(assigned))]);
            let first = feed.entity[0].trip_update.as_ref().unwrap();
            let id = first.trip.trip_id().to_owned();
            let stop_id = first.stop_time_update[0].stop_id().to_owned();
            let feed = with_vehicle(feed, &id, StoppedAt, &stop_id, sequence);
            let (_, trip) = trip_stops([&feed], &id, at(0)).unwrap();
            let case = format!("{sequence:?} {assigned}");
            assert_eq!(trip.at_first_stop, waits, "{case}");
            assert_eq!(trip.likely_ghost, waits, "{case}");
            let position = if waits {
                Position::NotStarted
            } else {
                Position::AtStop
            };
            assert_eq!(trip.position, Some(position), "{case}");
        }

        // From December 18, 2026, at 21:02:06, cut to the trips of the uptown 6.
        let bytes = include_bytes!("../tests/fixtures/follow/parkchester/1/gtfs.pb");
        let feed = FeedMessage::decode(&bytes[..]).unwrap();
        let (_, trip) = trip_stops([&feed], "121150_6..N", Timestamp::MAX).unwrap();
        assert_eq!(trip.stops[0].name, "Parkchester");
        assert!(!trip.at_first_stop);
        assert_eq!(trip.position, Some(Position::AtStop));
    }

    /// The last stop of a Staten Island Railway train that has left its first stop, which
    /// its feed puts a whole run away, is as long after the one before as in the trips that
    /// haven't started, the shortest if they differ, or from now if the train should have
    /// left that one; if it's the only one left, that long from the feed's time. The feed's
    /// time stands if it's no more than a minute later than that, or 18 minutes from now
    /// with that stop alone left, if no trip tells, if the train is there, for a trip that
    /// hasn't started, and on every other line. The express to St George needs no other
    /// trip to tell.
    #[test]
    fn last_stop_of_the_staten_island_railway() {
        use VehicleStopStatus::StoppedAt;
        // The time at the last stop of a trip through `listed`, whose train is stopped at
        // `at_stop`, `place` stops into its run. Each of the `others` has the stop it's at,
        // how long after it the last one is, and its place, if it has started.
        let last = |listed: &[(&str, i64)],
                    route: &str,
                    at_stop: &str,
                    place: Option<u32>,
                    others: &[(&str, i64, Option<u32>)]| {
            let listed = listed.iter().map(|(id, time)| stop(id, *time)).collect();
            let mut trips = vec![trip("1_SI.S", route, listed)];
            for (i, (from, leg, _)) in others.iter().enumerate() {
                let stops = vec![stop(from, 3000), stop("S09S", 3000 + leg)];
                trips.push(trip(&format!("other{i}_SI.S"), "SI", stops));
            }
            let mut feed = with_vehicle(feed(trips), "1_SI.S", StoppedAt, at_stop, place);
            for (i, (from, _, place)) in others.iter().enumerate() {
                feed = with_vehicle(feed, &format!("other{i}_SI.S"), StoppedAt, from, *place);
            }
            let (_, trip) = trip_stops([&feed], "1_SI.S", at(5)).unwrap();
            trip.stops.last().unwrap().time.as_second() - NOW
        };
        let two = &[("S11S", 60), ("S09S", 2520)][..];
        let one = &two[1..];
        let others = &[
            ("S11S", 210, None),
            ("S11S", 180, None),
            ("S11S", 200, None),
            // On its way, its last stop is wrong too.
            ("S11S", 20, Some(19)),
        ][..];
        assert_eq!(last(two, "SI", "S13S", Some(18), others), 240);
        assert_eq!(last(two, "SS", "S11S", Some(19), others), 240);
        assert_eq!(last(one, "SI", "S11S", Some(19), others), 180);
        // Just gone from its first stop, it has no place in its run yet.
        assert_eq!(last(two, "SI", "S13S", None, others), 240);

        // Held at the stop before; on its way there, late, the time is as long after the
        // feed's there, as it is for any other line.
        let held = &[("S11S", -600), ("S09S", 2520)];
        assert_eq!(last(held, "SI", "S11S", Some(19), others), 180);
        assert_eq!(last(held, "SI", "S13S", Some(18), others), -420);

        // Other runs are shorter, and real times stand.
        let given = |time| [("S11S", 60), ("S09S", time)];
        assert_eq!(last(&given(1500), "SI", "S13S", Some(18), others), 240);
        assert_eq!(last(&given(301), "SI", "S13S", Some(18), others), 240);
        assert_eq!(last(&given(300), "SI", "S13S", Some(18), others), 300);
        assert_eq!(last(&given(90), "SI", "S13S", Some(18), others), 90);
        let alone = |time| last(&[("S09S", time)], "SI", "S11S", Some(19), others);
        assert_eq!(alone(1500), 180);
        assert_eq!(alone(1081), 180);
        assert_eq!(alone(1080), 1080);
        assert_eq!(alone(60), 60);

        let express = &[("S22N", 60), ("S31N", 2160)];
        assert_eq!(last(express, "SI", "S21N", Some(11), &[]), 840);
        assert_eq!(last(&express[1..], "SI", "S22N", Some(12), &[]), 780);

        assert_eq!(last(two, "SI", "S13S", Some(18), &[]), 2520);
        assert_eq!(
            last(two, "SI", "S13S", Some(18), &[("S13S", 180, None)]),
            2520
        );
        assert_eq!(last(one, "SI", "S09S", Some(20), others), 2520);
        assert_eq!(last(two, "SI", "S11S", None, others), 2520);
        assert_eq!(last(two, "1", "S13S", Some(18), others), 2520);
    }

    /// What a train does next is leave its first stop, or reach the next, or the one after the
    /// stop it's at. If that's overdue, it's due at the stops after that as much later. Not if
    /// it isn't due yet, nor for a trip without a train that has left by its schedule.
    #[test]
    fn overdue_trains_are_due_later() {
        use Position::{AtStop, NotStarted, OnTheWay};
        let shown = |assigned, position, times: [i64; 3]| {
            let ids = ["631S", "635S", "640S"];
            let stops = ids
                .iter()
                .zip(times)
                .map(|(id, time)| stop(id, time))
                .collect();
            let feed = feed(vec![trip("1_6..S", "6", stops)]);
            let (_, mut trip) = trip_stops([&feed], "1_6..S", at(0)).unwrap();
            (trip.assigned, trip.position, trip.at_first_stop) = (assigned, position, false);
            let due = |index| trip.due(index, trip.overdue(at(0))).unwrap().as_second() - NOW;
            [due(0), due(1), due(2)]
        };
        let (train, none) = (Some(true), Some(false));
        let late = [-300, 60, 120];
        for assigned in [train, none, None] {
            assert_eq!(shown(assigned, Some(NotStarted), late), [-300, 360, 420]);
            let early = [1200, 1260, 1320];
            assert_eq!(shown(assigned, Some(NotStarted), early), early);
        }
        assert_eq!(shown(train, Some(OnTheWay), late), [-300, 360, 420]);
        assert_eq!(shown(train, None, late), [-300, 360, 420]);
        assert_eq!(shown(train, Some(AtStop), late), late);
        assert_eq!(shown(train, Some(AtStop), [-300, -60, 0]), [-300, -60, 60]);
        assert_eq!(shown(none, None, late), late);
    }

    /// A board doesn't take trains' positions into account: it's the same with and
    /// without them, a train reported past the station included.
    #[test]
    fn boards_ignore_positions() {
        let listed = || {
            feed(vec![trip(
                "1_6..S",
                "6",
                vec![stop("631S", 0), stop("635S", 300), stop("640S", 900)],
            )])
        };
        let past = with_vehicle(
            listed(),
            "1_6..S",
            VehicleStopStatus::StoppedAt,
            "640S",
            Some(9),
        );
        let board = at_635(&past, &Filter::default());
        assert_eq!(board.len(), 1);
        assert_eq!(board, at_635(&listed(), &Filter::default()));
    }

    /// A trip by its ID: its route, direction, headsign and every stop the feed lists,
    /// with the stop's name from the bundled table and its time; the first feed that
    /// has it counts. A trip no feed has, or an ID a feed may not give, is `None`.
    #[test]
    fn one_trip() {
        let first = feed(vec![trip(
            "063100_6..S01R",
            "6",
            vec![stop("631S", 60), stop("635S", 300), stop("640S", 900)],
        )]);
        let second = feed(vec![
            trip(
                "066150_L..S",
                "L",
                vec![stop("L03S", 120), stop("L08S", 600)],
            ),
            trip("063100_6..S01R", "6", vec![stop("640S", 30)]),
        ]);
        let (index, found) = trip_stops([&first, &second], "063100_6..S01R", at(0)).unwrap();
        assert_eq!(index, 0);
        assert_eq!(
            found,
            Trip {
                trip_id: "063100_6..S01R".to_owned(),
                route: "6".to_owned(),
                express: false,
                direction: Some(Direction::South),
                headsign: headsigns::headsign("063100_6..S01R", Some("640S")),
                rerouted_from: None,
                untimed: Vec::new(),
                at_first_stop: false,
                position: None,
                assigned: None,
                likely_ghost: false,
                stops: vec![
                    TripStop {
                        stop_id: "631S",
                        name: "Grand Central-42 St",
                        time: at(60),
                    },
                    TripStop {
                        stop_id: "635S",
                        name: "14 St-Union Sq",
                        time: at(300),
                    },
                    TripStop {
                        stop_id: "640S",
                        name: "Brooklyn Bridge-City Hall",
                        time: at(900),
                    },
                ],
            }
        );
        assert_eq!(found.stops[1].platform(), "635");
        let (index, l) = trip_stops([&first, &second], "066150_L..S", at(0)).unwrap();
        assert_eq!(
            (index, l.route.as_str(), l.headsign),
            (1, "L", "Bedford Av")
        );
        assert_eq!(trip_stops([&first, &second], "063100_6..N01R", at(0)), None);
        assert_eq!(
            trip_stops([&first], "063100_6..S01", at(0)),
            None,
            "a whole ID only"
        );

        // A trip whose ID a feed may not give isn't found, even if a feed has it.
        let hostile = "063100_6..S01R\u{1b}[2J";
        let bad = feed(vec![trip(hostile, "6", vec![stop("635S", 300)])]);
        assert_eq!(trip_stops([&bad], hostile, at(0)), None);
    }

    /// A trip's stops are only those the bundled table has: a point on the track
    /// between two stations, such as `A39N`, isn't one, nor is a stop ID with an escape
    /// sequence. A stop without a time is left out, and a route that isn't one is `?`.
    #[test]
    fn trip_stops_from_untrusted_feeds() {
        let mut timeless = stop("633S", 0);
        timeless.arrival = None;
        let mut unknown = trip(
            "1_6..S",
            "6\u{1b}[2J",
            vec![
                stop("632S", 60),
                timeless,
                stop("634S\u{1b}]0;x\u{7}", 180),
                stop("A39S", 240),
            ],
        );
        unknown.stop_time_update.push(origin("635S", 300));
        let trips = feed(vec![unknown]);
        let (_, found) = trip_stops([&trips], "1_6..S", at(0)).unwrap();
        assert_eq!(found.route, UNKNOWN_ROUTE);
        let stops: Vec<(&str, &str)> = found.stops.iter().map(|s| (s.stop_id, s.name)).collect();
        assert_eq!(stops, [("632S", "33 St"), ("635S", "14 St-Union Sq"),]);
        assert_eq!(found.untimed, ["633S"], "still listed");
        assert_eq!(
            found.stops[1].time,
            at(300),
            "a departure counts without an arrival"
        );
    }

    /// A stop listed without a time over and over is kept once: feeds are untrusted, and
    /// what looks through [`Trip::untimed`] would take longer with each copy.
    #[test]
    fn untimed_stops_are_there_once() {
        let untimed = |stop_id| StopTimeUpdate {
            arrival: None,
            ..stop(stop_id, 0)
        };
        let mut stops = vec![stop("632S", 60)];
        stops.extend((0..1000).flat_map(|_| [untimed("634S"), untimed("633S")]));
        let trips = feed(vec![trip("1_6..S", "6", stops)]);
        let (_, found) = trip_stops([&trips], "1_6..S", at(0)).unwrap();
        assert_eq!(found.untimed, ["634S", "633S"]);
    }

    /// A trip says whether a train is assigned to it, as the MTA's extension does, or
    /// not when the extension doesn't say, even if no trip in the feed has a train; and
    /// nothing when no trip has the extension, or none that can be read; and whether it's
    /// a likely ghost, by the feed's clock.
    #[test]
    fn trip_assignment_and_ghosts() {
        let found = |trips: Vec<TripUpdate>, trip_id: &str| {
            let (_, trip) = trip_stops([&feed(trips)], trip_id, at(0)).unwrap();
            (trip.assigned, trip.likely_ghost)
        };
        let assigned = waiting(60, Some(true));
        let mut unknown = trip("b_6..N", "6", vec![stop("635N", 60), stop("631N", 300)]);
        assert_eq!(
            found(vec![assigned.clone(), unknown.clone()], "1_6..N"),
            (Some(true), false)
        );
        assert_eq!(
            found(vec![assigned, unknown.clone()], "b_6..N"),
            (Some(false), false)
        );
        assert_eq!(found(vec![unknown.clone()], "b_6..N"), (None, false));
        unknown.trip.nyct = Some(
            NyctTripDescriptor {
                is_assigned: Some(false),
            }
            .encode_to_vec(),
        );
        assert_eq!(found(vec![unknown.clone()], "b_6..N"), (Some(false), false));
        // A feed that only ever says `false`, as the L's does for trips without a
        // train yet, still says it: a trip without the extension there isn't assigned.
        let mut silent = trip("c_6..N", "6", vec![stop("635N", 90), stop("631N", 300)]);
        silent.trip.nyct = None;
        assert_eq!(found(vec![unknown, silent], "c_6..N"), (Some(false), false));
        assert_eq!(
            found(vec![waiting(420, None)], "1_6..N"),
            (Some(false), true)
        );
        let mut garbled = trip("d_6..N", "6", vec![stop("635N", 60), stop("631N", 300)]);
        garbled.trip.nyct = Some(vec![0xff]);
        assert_eq!(found(vec![garbled], "d_6..N"), (None, false));
        assert_eq!(
            found(vec![waiting(660, Some(true))], "1_6..N"),
            (Some(true), true)
        );
        let mut stale = feed(vec![waiting(420, None)]);
        stale.header.timestamp = Some((NOW - 300).unsigned_abs());
        let (_, trip) = trip_stops([&stale], "1_6..N", at(0)).unwrap();
        assert!(!trip.likely_ghost, "2 minutes late by the feed's clock");
    }

    /// The feeds can list a trip twice: the copy that has left its first stop counts
    /// over one still at it, then the one due at its last stop later, then the first.
    #[test]
    fn copies_of_a_trip() {
        // A schedule's copy, frozen at its first stop with stale times, and the
        // train's, near the end of the line.
        let ghost = trip(
            "124450_6..N",
            "6",
            vec![
                origin("640N", -3780),
                stop("635N", -3300),
                stop("601N", -750),
            ],
        );
        let running = trip(
            "124450_6..N",
            "6",
            vec![stop("602N", 78), stop("601N", 228)],
        );
        let names = |trips: Vec<TripUpdate>| -> Vec<&str> {
            let (_, found) = trip_stops([&feed(trips)], "124450_6..N", at(0)).unwrap();
            found.stops.iter().map(|stop| stop.name).collect()
        };
        let train = ["Buhre Av", "Pelham Bay Park"];
        assert_eq!(names(vec![ghost.clone(), running.clone()]), train);
        assert_eq!(names(vec![running.clone(), ghost.clone()]), train);
        // Even a copy at its first stop predicted later doesn't count over one that
        // has left it.
        let late_ghost = trip(
            "124450_6..N",
            "6",
            vec![origin("640N", 60), stop("601N", 3000)],
        );
        assert_eq!(names(vec![late_ghost.clone(), running.clone()]), train);
        // Between copies alike, the one due at its last stop later.
        let behind = trip(
            "124450_6..N",
            "6",
            vec![stop("603N", 60), stop("601N", 400)],
        );
        assert_eq!(
            names(vec![behind.clone(), running.clone()]),
            ["Middletown Rd", "Pelham Bay Park"]
        );
        assert_eq!(
            names(vec![running.clone(), behind]),
            ["Middletown Rd", "Pelham Bay Park"]
        );
        let still = trip("124450_6..N", "6", vec![origin("601N", 600)]);
        assert_eq!(
            names(vec![still, late_ghost]),
            ["Brooklyn Bridge-City Hall", "Pelham Bay Park"]
        );
        // And between copies alike in both, the first.
        let twin = trip(
            "124450_6..N",
            "6",
            vec![stop("603N", 78), stop("601N", 228)],
        );
        assert_eq!(names(vec![running.clone(), twin.clone()]), train);
        assert_eq!(
            names(vec![twin, running]),
            ["Middletown Rd", "Pelham Bay Park"]
        );
    }

    /// Every trip in a feed, each once, in the feed's order, as `trip_stops` gives it:
    /// a trip listed twice is the copy it takes, and a trip whose ID a feed may not
    /// give is left out.
    #[test]
    fn every_trip_once() {
        let ghost = trip(
            "124450_6..N",
            "6",
            vec![origin("640N", -3780), stop("601N", -750)],
        );
        let running = trip(
            "124450_6..N",
            "6",
            vec![stop("602N", 78), stop("601N", 228)],
        );
        let trips = feed(vec![
            ghost,
            trip("066150_L..S", "L", vec![stop("L03S", 120)]),
            trip("6\u{1b}[2J", "6", vec![stop("635S", 300)]),
            running,
        ]);
        let found = feed_trips(&trips, at(0));
        let ids: Vec<&str> = found.iter().map(|trip| trip.trip_id.as_str()).collect();
        assert_eq!(ids, ["124450_6..N", "066150_L..S"]);
        assert_eq!(
            Some(&found[0]),
            trip_stops([&trips], "124450_6..N", at(0))
                .map(|(_, t)| t)
                .as_ref()
        );
        assert_eq!(found[0].stops[0].name, "Buhre Av");
    }

    /// A base ID is everything up to the direction letter after the route, however
    /// many dots come before it; without one, there's none.
    #[test]
    fn base_trip_ids() {
        for (trip_id, base) in [
            ("105400_2..N14R", Some("105400_2..N")),
            ("063250_6..S01X035", Some("063250_6..S")),
            ("125650_L..N", Some("125650_L..N")),
            ("068400_GS.S01R", Some("068400_GS.S")),
            ("113800_H..N21R", Some("113800_H..N")),
            ("105400_2..", None),
            ("105400_2N", None),
            ("_2..S", Some("_2..S")),
            ("105400_2..s01", None),
            ("", None),
        ] {
            assert_eq!(base_trip_id(trip_id), base, "{trip_id:?}");
        }
    }

    /// ARR-7: the oldest feed's age decides, and only more than two minutes is stale.
    #[test]
    fn staleness() {
        let fresh = feed(Vec::new());
        let mut older = feed(Vec::new());
        older.header.timestamp = Some((NOW - 90).unsigned_abs());
        let feeds = [&fresh, &older];
        assert_eq!(
            oldest_feed_age(feeds, at(0)),
            Some(SignedDuration::from_secs(90))
        );
        assert_eq!(stale_minutes(feeds, at(0)), None);
        assert_eq!(
            stale_minutes(feeds, at(30)),
            None,
            "exactly two minutes is fine"
        );
        assert_eq!(stale_minutes(feeds, at(31)), Some(2));
        assert_eq!(stale_minutes(feeds, at(269)), Some(5));
    }

    /// ARR-7: feeds without a timestamp don't count, and no feeds means no age.
    #[test]
    fn staleness_without_timestamps() {
        let mut undated = feed(Vec::new());
        undated.header.timestamp = None;
        assert_eq!(oldest_feed_age([&undated], at(0)), None);
        assert_eq!(oldest_feed_age(&[], at(0)), None);
        assert_eq!(stale_minutes([&undated], at(600)), None);
    }

    /// ARR-6: minutes round down and never go below 0.
    #[test]
    fn minutes() {
        let arrival = |offset| Arrival {
            route: "6".to_owned(),
            express: false,
            direction: Direction::South,
            headsign: "?",
            platform: "635".to_owned(),
            time: at(offset),
            trip_id: None,
            likely_ghost: false,
        };
        assert_eq!(arrival(-25).minutes(at(0)), 0);
        assert_eq!(arrival(0).minutes(at(0)), 0);
        assert_eq!(arrival(59).minutes(at(0)), 0);
        assert_eq!(arrival(60).minutes(at(0)), 1);
        assert_eq!(arrival(299).minutes(at(0)), 4);
        let half_second_later = at(0).checked_add(SignedDuration::from_millis(500)).unwrap();
        assert_eq!(arrival(60).minutes(half_second_later), 0);
    }

    /// ARR-3: route names and express flags.
    #[test]
    fn route_name_examples() {
        for (route_id, expected) in [
            ("6", ("6", false)),
            ("6X", ("6", true)),
            ("GS", ("S", false)),
            ("FS", ("S", false)),
            ("SI", ("SIR", false)),
        ] {
            assert_eq!(route_name(route_id), expected, "{route_id:?}");
        }
    }

    /// ARR-3: every alias, and IDs that only look like expresses.
    #[test]
    fn route_names_edge_cases() {
        assert_eq!(route_name("H"), ("S", false));
        assert_eq!(route_name("SS"), ("SIR", false));
        assert_eq!(route_name("7X"), ("7", true));
        assert_eq!(route_name("FX"), ("F", true));
        assert_eq!(
            route_name("X"),
            ("X", false),
            "one character isn't an express"
        );
        assert_eq!(
            route_name("ABX"),
            ("ABX", false),
            "three characters aren't either"
        );
        assert_eq!(route_name("SIR"), ("SIR", false));
        assert_eq!(route_name(""), ("", false));
    }
}
