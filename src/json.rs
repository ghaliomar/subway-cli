//! JSON output, for `--json`: what scripts, status bars and launchers read instead of
//! the text, whose layout changes with the terminal's width.
//!
//! The JSON is part of `subway`'s public interface, like the command line, and is
//! documented field by field in the book's JSON chapter (docs/src/json.md); the Rust
//! library isn't. So the JSON has
//! its own types here, built from the core's, rather than `Serialize` on the core's
//! types: the library can change without changing the format.
//!
//! # The format
//!
//! Each command prints one object on one line ([`write_line`]), and in watch mode one
//! per refresh (JSON Lines). Every object starts with [`SCHEMA`], the format's
//! version. Adding a field keeps it; removing or renaming one, or changing what one
//! means, raises it.
//!
//! Field names are `snake_case`. A field that has no value is `null` rather than left
//! out, so every object of a kind has the same fields.
//!
//! # Feed text
//!
//! Some strings come from the MTA's feeds, which are untrusted, and the core checks
//! them as it reads them, for the JSON as for the board: alert text has its control
//! characters, bidi controls and invisible characters removed and is cut to length
//! ([`parse`](crate::alerts::parse)), and a route or trip ID that isn't a few printable
//! ASCII characters isn't used
//! ([`feed_route`](crate::arrivals::feed_route),
//! [`feed_trip_id`](crate::arrivals::feed_trip_id)).
//!
//! As a second line of defense, [`write_line`] escapes every control character, bidi
//! control and invisible character left in a string: `serde_json` escapes the ASCII
//! control characters, and this also escapes DEL, the C1 controls and the bidi
//! controls, which a terminal could act on too, and the invisible bidi marks and
//! zero-width characters ([`is_invisible`]), as `\u` escapes. So JSON printed on a
//! terminal can't retitle it, clear it or reorder its text, and a string that looks
//! the same as another but differs shows the difference.

use std::io::{self, Write};
use std::path::Path;

use serde::Serialize;
use serde_json::ser::Formatter;

use crate::alerts::{self, is_bidi_control, is_invisible};
use crate::arrivals;
use crate::config::{self, Favorites};
use crate::direction::Direction;
use crate::feeds::{FeedSource, FetchError};
use crate::headsigns;
use crate::render;
use crate::stations::{Access, Complex, Match, Platform, complex_for_stop};
use crate::time::{Timestamp, rfc3339};
use crate::trips;

/// The version of the JSON format, the `schema` field of every object.
pub const SCHEMA: u32 = 1;

/// Writes `value` as compact JSON on one line, ending with a newline, in a single write,
/// so a line is never left half written; then flushes `writer`, so a reader gets each
/// line as soon as it's written. Control characters, bidi controls and invisible
/// characters in strings are escaped (see the [module docs](self)).
///
/// ```
/// let mut out = Vec::new();
/// subway::json::write_line(&mut out, &["8 Av", "a\u{1b}[2J\u{9b}\u{202e}"]).unwrap();
/// assert_eq!(out, br#"["8 Av","a\u001b[2J\u009b\u202e"]
/// "#);
/// ```
///
/// # Errors
///
/// Any error writing to `writer`.
pub fn write_line(writer: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    writer.write_all(&line(value)?)?;
    writer.flush()
}

/// `value` as [`write_line`] writes it: compact JSON with control characters escaped,
/// and a newline.
///
/// # Errors
///
/// `value`'s error if it can't be serialized, which none of this module's types
/// have.
pub fn line(value: &impl Serialize) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    value.serialize(&mut serde_json::Serializer::with_formatter(
        &mut line,
        TerminalSafe,
    ))?;
    line.push(b'\n');
    Ok(line)
}

/// `serde_json`'s compact format, but with every control character, bidi control and
/// invisible character in strings escaped, not just the ASCII control characters JSON
/// requires.
struct TerminalSafe;

impl Formatter for TerminalSafe {
    /// Writes a piece of a string that `serde_json` doesn't escape itself, escaping
    /// DEL, the C1 controls, the bidi controls and the invisible characters. They're
    /// all in the Basic Multilingual Plane, so a `\u` escape of four digits fits each.
    fn write_string_fragment<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        fragment: &str,
    ) -> io::Result<()> {
        let mut start = 0;
        for (index, c) in fragment.char_indices() {
            if c.is_control() || is_bidi_control(c) || is_invisible(c) {
                writer.write_all(&fragment.as_bytes()[start..index])?;
                write!(writer, "\\u{:04x}", u32::from(c))?;
                start = index + c.len_utf8();
            }
        }
        writer.write_all(&fragment.as_bytes()[start..])
    }
}

/// A station: what `subway search` lists, and what a board is for.
#[derive(Debug, Serialize)]
pub struct Station<'a> {
    /// The station's name, such as "14 St-Union Sq".
    name: &'a str,
    /// Its platforms' stop IDs. The first is the one the text output shows for the
    /// station; any of them names it in a command.
    stop_ids: Vec<&'a str>,
    /// The routes that stop there, as riders name them.
    lines: &'a [String],
    /// Its borough, such as "Manhattan".
    borough: &'a str,
}

impl<'a> Station<'a> {
    /// The JSON for `station`.
    #[must_use]
    pub fn new(station: &'a Complex) -> Self {
        Station {
            name: &station.name,
            stop_ids: station.stop_ids().collect(),
            lines: &station.routes,
            borough: &station.borough,
        }
    }
}

/// What `subway search --json` prints: the stations that match, best first, as the
/// table lists them (CLI-15), with their accessibility.
#[derive(Debug, Serialize)]
pub struct Search<'a> {
    /// [`SCHEMA`].
    schema: u32,
    /// The stations.
    stations: Vec<FoundStation<'a>>,
    /// What's wrong, or may be.
    warnings: Notes<'a>,
}

impl<'a> Search<'a> {
    /// The JSON for the search results `found`, with the `notes` written to stderr.
    #[must_use]
    pub fn new(found: &[Match], notes: &'a [String]) -> Self {
        Search {
            schema: SCHEMA,
            stations: found
                .iter()
                .map(|found| FoundStation {
                    station: Station::new(found.complex),
                    accessibility: Accessibility::new(found.complex),
                })
                .collect(),
            warnings: Notes { notes },
        }
    }
}

/// A station found by `subway search`: a [`Station`], with its accessibility.
#[derive(Debug, Serialize)]
struct FoundStation<'a> {
    /// The station's fields.
    #[serde(flatten)]
    station: Station<'a>,
    /// How accessible it is.
    accessibility: Accessibility<'a>,
}

/// How accessible a station is to riders who need step-free access, as the MTA's data
/// says: as a whole, and platform by platform.
#[derive(Debug, Serialize)]
struct Accessibility<'a> {
    /// The whole station's [`Access`] ([`Complex::access`]), as [`access`] names it.
    access: Option<&'static str>,
    /// Its platforms, in the order of its `stop_ids`.
    platforms: Vec<PlatformAccessibility<'a>>,
}

impl<'a> Accessibility<'a> {
    /// The accessibility of `station`.
    fn new(station: &'a Complex) -> Self {
        Accessibility {
            access: station.access().map(access),
            platforms: station
                .platforms
                .iter()
                .map(PlatformAccessibility::new)
                .collect(),
        }
    }
}

/// How accessible one platform of a station is.
#[derive(Debug, Serialize)]
struct PlatformAccessibility<'a> {
    /// The platform's stop ID.
    stop_id: &'a str,
    /// The routes that stop there, as riders name them.
    lines: &'a [String],
    /// Its [`Access`], as [`access`] names it, or `None` if the MTA's data doesn't
    /// say.
    access: Option<&'static str>,
    /// Whether it's accessible for trains going railroad north, or `None` if the MTA's
    /// data doesn't say.
    northbound: Option<bool>,
    /// Whether it's accessible for trains going railroad south, or `None` if the MTA's
    /// data doesn't say.
    southbound: Option<bool>,
    /// The MTA's notes on which way a platform accessible in one direction only is
    /// accessible, such as "Uptown local only", or `None` if there are none.
    notes: Option<&'a str>,
}

impl<'a> PlatformAccessibility<'a> {
    /// The accessibility of `platform`.
    fn new(platform: &'a Platform) -> Self {
        let accessibility = &platform.accessibility;
        PlatformAccessibility {
            stop_id: &platform.stop_id,
            lines: &platform.routes,
            access: accessibility.access.map(access),
            northbound: accessibility.north,
            southbound: accessibility.south,
            notes: Some(accessibility.notes.as_str()).filter(|notes| !notes.is_empty()),
        }
    }
}

/// The JSON's name for `access`.
fn access(access: Access) -> &'static str {
    match access {
        Access::Accessible => "accessible",
        Access::NorthOnly => "north_only",
        Access::SouthOnly => "south_only",
        Access::Partial => "partial",
        Access::No => "no",
    }
}

/// What `subway show --json` prints: a board of upcoming trains at a station
/// (CLI-11), with what the text board says, or for a favorite of several stations,
/// the boards of all of them.
#[derive(Debug, Serialize)]
pub struct Board<'a> {
    /// [`SCHEMA`].
    schema: u32,
    /// The station, or a favorite's first station.
    station: Station<'a>,
    /// When the board is for: what the minutes count from ([`rfc3339`]).
    updated: String,
    /// The walking time to the station, or a favorite's first station
    /// ([`BoardStation::walk`]).
    walk: Option<u32>,
    /// The directions the board shows, or the first board of a favorite's
    /// ([`BoardStation::directions`]).
    directions: Vec<Section<'a>>,
    /// Each station's board, in order: one for a station, one for each of a
    /// favorite's stations. The first is the board [`station`](Board::station),
    /// [`walk`](Board::walk) and [`directions`](Board::directions) are, as they were
    /// before a favorite could have several stations.
    boards: Vec<BoardStation<'a>>,
    /// The service alerts for the stations and lines on the boards, at the stations
    /// first, then line-wide, then elsewhere on the lines, each once; `None` with
    /// `--no-alerts`, or if they couldn't be loaded, which [`Warnings::failed_feeds`]
    /// then says.
    alerts: Option<Vec<Alert<'a>>>,
    /// What's wrong, or may be.
    warnings: Warnings<'a>,
}

/// One station's board, among the boards of [`Board::boards`].
#[derive(Debug, Serialize)]
struct BoardStation<'a> {
    /// The station.
    station: Station<'a>,
    /// The walking time to its platform in effect, in minutes, which its board's header
    /// says and dims the trains due sooner for: `--walk`'s, or else the favorite's
    /// for the station ([`walking`](render::Board::walking)). `None` without one,
    /// or with `0`.
    walk: Option<u32>,
    /// The directions the board shows, north before south ([`render::Board::sections`]).
    /// When it shows none but names the next train after the window, that train's
    /// direction ([`render::Board::next_section`]). Otherwise none: when no platform of
    /// the station serves the lines asked for and none of their trains is due, or when
    /// the one direction asked for is a terminal's onward side.
    directions: Vec<Section<'a>>,
}

impl<'a> BoardStation<'a> {
    /// The JSON for `board`'s station and directions.
    fn new(board: &'a render::Board<'a>) -> Self {
        let mut sections = board.sections();
        sections.extend(board.next_section());
        let directions = sections
            .into_iter()
            .map(|section| Section {
                direction: section.direction.letter(),
                label: section.labels.join(" · "),
                service_change: board
                    .alerts
                    .is_some_and(|alerts| alerts.flagged_directions.contains(&section.direction)),
                next: if section.arrivals.is_empty() {
                    board
                        .next_after_window(Some(section.direction))
                        .map(|arrival| Arrival::new(arrival, board))
                } else {
                    None
                },
                arrivals: section
                    .arrivals
                    .iter()
                    .map(|arrival| Arrival::new(arrival, board))
                    .collect(),
            })
            .collect();
        BoardStation {
            station: Station::new(board.station),
            walk: board.walking(),
            directions,
        }
    }
}

impl<'a> Board<'a> {
    /// The JSON for `boards`, one for each station, the last of which has the alerts
    /// of all of them, as `subway show` draws them, the sources that `failed` to load
    /// and the `notes` written to stderr.
    ///
    /// # Panics
    ///
    /// If there are no `boards`.
    #[must_use]
    pub fn new(
        boards: &'a [render::Board<'a>],
        failed: &'a [FailedFeed],
        notes: &'a [String],
    ) -> Self {
        let (first, last) = (
            boards.first().expect("a board"),
            boards.last().expect("a board"),
        );
        let now = first.now;
        let alerts = last.alerts.map(|relevant| grouped(relevant, now));
        let BoardStation {
            station,
            walk,
            directions,
        } = BoardStation::new(first);
        Board {
            schema: SCHEMA,
            station,
            updated: rfc3339(now),
            walk,
            directions,
            boards: boards.iter().map(BoardStation::new).collect(),
            alerts,
            warnings: Warnings {
                stale_minutes: first.stale_minutes,
                failed_feeds: failed,
                notes,
            },
        }
    }
}

/// One direction's section of a board (BRD-3).
#[derive(Debug, Serialize)]
struct Section<'a> {
    /// The railroad direction: `N` or `S`.
    direction: &'static str,
    /// What the platform signs say for it, each platform's label once, joined by ` · `.
    label: String,
    /// Whether an alert at the station changes service that way now, which the board
    /// marks with ⚠ after the heading ([`flagged_directions`]).
    ///
    /// [`flagged_directions`]: alerts::Relevant::flagged_directions
    service_change: bool,
    /// The trains due within the window, soonest first.
    arrivals: Vec<Arrival<'a>>,
    /// When there are none, the first train after the window, if the feeds have one in
    /// the next few hours: the one the board names in "next in 52 min" (BRD-5).
    next: Option<Arrival<'a>>,
}

/// A train due at the station.
#[derive(Debug, Serialize)]
struct Arrival<'a> {
    /// The line, as riders name it, or `None` if the feed's route isn't one (the board's
    /// `?`, [`UNKNOWN_ROUTE`](arrivals::UNKNOWN_ROUTE)).
    line: Option<&'a str>,
    /// Whether it runs as its line's express.
    express: bool,
    /// Where it's going, or `None` if nothing says (the board's `?`,
    /// [`headsigns::UNKNOWN`]).
    headsign: Option<&'a str>,
    /// The stop ID of the platform and direction it arrives at, such as `635N`.
    stop_id: String,
    /// The feed's ID for its trip, if it has one.
    trip_id: Option<&'a str>,
    /// When it's predicted to arrive ([`rfc3339`]).
    time: String,
    /// Whole minutes until then, rounded down and never below 0, as on the board's
    /// rows (ARR-6).
    minutes: i64,
    /// Whether it's due in at least the walking time given with `--walk`, so it can be
    /// walked to in time, and isn't dimmed for it on the board
    /// ([`catchable`](render::Board::catchable)). Always `true` without a walking time.
    catchable: bool,
    /// Whether the train hasn't left its first stop on time, so it may not come, which
    /// the board marks with `?` ([`likely_ghost`](arrivals::likely_ghost)).
    likely_ghost: bool,
}

impl<'a> Arrival<'a> {
    /// The JSON for `arrival`, on `board`.
    fn new(arrival: &'a arrivals::Arrival, board: &render::Board) -> Self {
        let now = board.now;
        Arrival {
            line: Some(arrival.route.as_str()).filter(|&line| line != arrivals::UNKNOWN_ROUTE),
            express: arrival.express,
            headsign: Some(arrival.headsign).filter(|&headsign| headsign != headsigns::UNKNOWN),
            stop_id: format!("{}{}", arrival.platform, arrival.direction.letter()),
            trip_id: arrival.trip_id.as_deref(),
            time: rfc3339(arrival.time),
            minutes: arrival.minutes(now),
            catchable: board.catchable(arrival),
            likely_ghost: arrival.likely_ghost,
        }
    }
}

/// What `subway follow --json` prints: one train's trip, where the train is on it, and
/// the stops behind and ahead of it.
#[derive(Debug, Serialize)]
pub struct Follow<'a> {
    /// [`SCHEMA`].
    schema: u32,
    /// When the trip is for: what the minutes count from ([`rfc3339`]).
    updated: String,
    /// The station the train was picked at, or `None` for a trip given by its ID.
    station: Option<Station<'a>>,
    /// The trip.
    trip: FollowedTrip<'a>,
    /// What became of it ([`trips::Status`]): `running`, `missing`, `ended` or `lost`; or
    /// `rerouted`, if it's running but won't stop at the station any more
    /// ([`render::TripView::rerouted`]).
    status: &'static str,
    /// When it was last in the feed ([`rfc3339`]), if it isn't now; `None` while it's
    /// running.
    missing_since: Option<String>,
    /// The trip it continues, if it was found under another ID than before
    /// ([`trips::Followed::successor_of`]).
    successor_of: Option<SuccessorOf<'a>>,
    /// The next train due at the station after this one, on its line and going its way, as
    /// the text says when it is ([`render::TripView::next`]), so that a script can follow that
    /// one instead; `None` without a station, as with `--trip`, or if there's none to say.
    next_at_station: Option<NextAtStation<'a>>,
    /// The service alerts for the train's line and direction, at the stops ahead of it
    /// or that it skips, then along the line, then elsewhere on it, urgent ones first in
    /// each; `None` with `--no-alerts`, or if they couldn't be loaded, which
    /// [`FollowWarnings::failed_feeds`] then says.
    alerts: Option<Vec<Alert<'a>>>,
    /// What's wrong, or may be.
    warnings: FollowWarnings<'a>,
}

/// The trip a followed trip continues, under the ID it had before.
#[derive(Debug, Serialize)]
struct SuccessorOf<'a> {
    /// The ID it had before.
    trip_id: &'a str,
    /// How it was found: `base_id`, for the same trip with the same base ID, or
    /// `continuity`, for a trip continuing it, at its next stop when it was due there
    /// ([`trips::Match`]).
    matched_by: &'static str,
}

/// The next train at the station a followed train was picked at.
#[derive(Debug, Serialize)]
struct NextAtStation<'a> {
    /// The feed's ID for its trip, as `subway follow --trip` takes it.
    trip_id: &'a str,
    /// When it's due at the station, as the MTA's data has it ([`rfc3339`]).
    time: String,
    /// Whole minutes until then, rounded down and never below 0, as for the stops of the train
    /// followed: the text counts one that's late from now, so it can say more.
    minutes: i64,
    /// Whether it hasn't left its first stop on time, so it may not come
    /// ([`likely_ghost`](arrivals::likely_ghost)).
    likely_ghost: bool,
    /// Whether a train is assigned to its trip, as for the train followed
    /// ([`FollowedTrip::assigned`]): `false` is the text's `?` too.
    assigned: Option<bool>,
}

/// The trip `subway follow` shows.
#[derive(Debug, Serialize)]
struct FollowedTrip<'a> {
    /// The feed's ID for it.
    trip_id: &'a str,
    /// Its line, as riders name it, or `None` if the feed's route isn't one (the text's
    /// `?`).
    line: Option<&'a str>,
    /// Whether it runs as its line's express.
    express: bool,
    /// Its railroad direction, `N` or `S`, or `None` if its stops don't say.
    direction: Option<&'static str>,
    /// Where it's going, or `None` if nothing says (the text's `?`).
    headsign: Option<&'a str>,
    /// Where it normally goes, if the MTA has sent its train somewhere else
    /// ([`trips::Followed::rerouted_from`]).
    rerouted_from: Option<&'static str>,
    /// Where it is relative to the first of [`stops`](FollowedTrip::stops)
    /// ([`arrivals::Position`]): `not_started`, `at_stop`, or `on_the_way` to it; `None` if
    /// the feed doesn't say, or if no train is assigned to the trip and it's past its first
    /// stop. A trip that's no longer in the feed is where it was last seen.
    position: Option<&'static str>,
    /// The stops it has left, as far as they're known ([`trips::Followed::passed`]),
    /// the first it left first.
    passed: Vec<LeftStop>,
    /// The stops still ahead of it, in order, the one it's at included.
    stops: Vec<FollowedStop>,
    /// Whether a train is assigned to it ([`arrivals::Trip::assigned`]), or `None` if
    /// the feed doesn't say for any trip.
    assigned: Option<bool>,
    /// Whether it hasn't left its first stop on time, so it may not come
    /// ([`likely_ghost`](arrivals::likely_ghost)).
    likely_ghost: bool,
}

/// One of the stops a followed trip has left.
#[derive(Debug, Serialize)]
struct LeftStop {
    /// The stop's ID, with its direction letter, such as `635S`.
    stop_id: &'static str,
    /// The stop's name.
    name: &'static str,
    /// When it left, as seen between two refreshes ([`rfc3339`]), or `None` if it wasn't
    /// seen to ([`arrivals::PassedStop::left_at`]).
    left_at: Option<String>,
}

/// One of the stops still ahead of a followed trip.
#[derive(Debug, Serialize)]
struct FollowedStop {
    /// The stop's ID, with its direction letter, such as `635S`.
    stop_id: &'static str,
    /// The stop's name.
    name: &'static str,
    /// When the train is predicted there ([`rfc3339`]).
    time: String,
    /// Whole minutes until then, rounded down and never below 0, as the text shows
    /// them.
    minutes: i64,
    /// Whether it's at the station the train was picked at, the text's "your stop".
    picked: bool,
}

/// What's wrong with the data `subway follow` shows, or may be.
#[derive(Debug, Serialize)]
struct FollowWarnings<'a> {
    /// How many whole minutes old the data of the train's feed is, if the text warns
    /// about it.
    stale_minutes: Option<i64>,
    /// The sources that couldn't be loaded on this refresh: all of them, not just the
    /// train's feed, the only one the text names.
    failed_feeds: &'a [FailedFeed],
    /// The notes written to stderr, such as that a setting is left out, without their
    /// "Note:".
    notes: &'a [String],
}

impl<'a> Follow<'a> {
    /// The JSON for `view`, with the sources that `failed` to load and the `notes`
    /// written to stderr.
    #[must_use]
    pub fn new(
        view: &'a render::TripView<'a>,
        failed: &'a [FailedFeed],
        notes: &'a [String],
    ) -> Self {
        let followed = view.followed;
        let trip = &followed.trip;
        Follow {
            schema: SCHEMA,
            updated: rfc3339(view.now),
            station: view.station.map(Station::new),
            trip: FollowedTrip {
                trip_id: &trip.trip_id,
                line: Some(trip.route.as_str()).filter(|&line| line != arrivals::UNKNOWN_ROUTE),
                express: trip.express,
                direction: trip.direction.map(Direction::letter),
                headsign: Some(trip.headsign).filter(|&headsign| headsign != headsigns::UNKNOWN),
                rerouted_from: followed.rerouted_from,
                position: trip.position.map(|position| match position {
                    arrivals::Position::NotStarted => "not_started",
                    arrivals::Position::AtStop => "at_stop",
                    arrivals::Position::OnTheWay => "on_the_way",
                }),
                passed: followed
                    .passed
                    .iter()
                    .map(|stop| LeftStop {
                        stop_id: stop.stop_id,
                        name: stop.name,
                        left_at: stop.left_at.map(rfc3339),
                    })
                    .collect(),
                stops: trip
                    .stops
                    .iter()
                    .map(|stop| FollowedStop {
                        stop_id: stop.stop_id,
                        name: stop.name,
                        time: rfc3339(stop.time),
                        minutes: view.minutes(stop),
                        picked: view.at_station(stop),
                    })
                    .collect(),
                assigned: trip.assigned,
                likely_ghost: trip.likely_ghost,
            },
            status: match followed.status {
                trips::Status::Running if view.rerouted() => "rerouted",
                trips::Status::Running => "running",
                trips::Status::Missing => "missing",
                trips::Status::Ended => "ended",
                trips::Status::Lost => "lost",
            },
            missing_since: (followed.status != trips::Status::Running)
                .then(|| rfc3339(followed.seen_at)),
            successor_of: followed.successor_of.as_ref().map(|successor| SuccessorOf {
                trip_id: &successor.trip_id,
                matched_by: match successor.by {
                    trips::Match::BaseId => "base_id",
                    trips::Match::Continuity => "continuity",
                },
            }),
            next_at_station: view.next.map(|next| NextAtStation {
                trip_id: &next.trip_id,
                time: rfc3339(next.time),
                minutes: (next.time.duration_since(view.now).as_secs() / 60).max(0),
                likely_ghost: next.likely_ghost,
                assigned: next.assigned,
            }),
            alerts: view.alerts.map(|relevant| grouped(relevant, view.now)),
            warnings: FollowWarnings {
                stale_minutes: view.stale_minutes,
                failed_feeds: failed,
                notes,
            },
        }
    }
}

/// A service alert, as the board lists it (BRD-8), with what `subway alerts` adds:
/// when it applies, in the MTA's words, and its details.
#[derive(Debug, Serialize)]
struct Alert<'a> {
    /// The MTA's kind of alert, such as "Delays" or "Planned - Stops Skipped".
    kind: &'a str,
    /// Whether it's about something going wrong (ALR-3), such as delays, rather than
    /// planned work or a notice.
    urgent: bool,
    /// How it relates to the station or lines (ALR-5), or `None` in the lists that
    /// aren't grouped: the system-wide disruptions and the alerts coming up.
    group: Option<Group>,
    /// The lines it names.
    routes: Vec<&'a str>,
    /// Its one-line summary.
    header: &'a str,
    /// When it starts, if it isn't under way yet but starts soon
    /// ([`upcoming_start`](alerts::Alert::upcoming_start)), as the board's "from 12:01
    /// PM" ([`rfc3339`]); `None` if it's under way. In the alerts coming up, when it
    /// next starts ([`next_start`](alerts::Alert::next_start)), always set.
    starts: Option<String>,
    /// The MTA's own words for when it applies, such as "Weekends, 9:45 PM Fri to 5 AM
    /// Mon", if it gives any. The text shows them only for alerts that aren't urgent
    /// and don't start soon; the JSON has them whenever there are some.
    when: Option<&'a str>,
    /// Its details, as paragraphs separated by `\n`, if it has any: what `subway
    /// alerts` shows under it.
    description: Option<&'a str>,
}

impl<'a> Alert<'a> {
    /// The JSON for `alert`, in `group`, at `now`.
    fn new(alert: &'a alerts::Alert, group: Option<Group>, now: Timestamp) -> Self {
        let starts = if alert.active(now) {
            None
        } else {
            alert.upcoming_start(now)
        };
        Alert::starting(alert, group, starts)
    }

    /// The JSON for `alert`, in `group`, starting at `starts`, if given.
    fn starting(alert: &'a alerts::Alert, group: Option<Group>, starts: Option<Timestamp>) -> Self {
        Alert {
            kind: &alert.kind,
            urgent: alert.urgent(),
            group,
            routes: alert.routes(),
            header: &alert.header,
            starts: starts.map(rfc3339),
            when: Some(alert.when.as_str()).filter(|when| !when.is_empty()),
            description: Some(alert.description.as_str())
                .filter(|description| !description.is_empty()),
        }
    }
}

/// The JSON for the alerts in `relevant` at `now`, all of them, group by group: at the
/// station, or the train's stops, then along whole lines, then elsewhere.
fn grouped<'a>(relevant: &alerts::Relevant<'a>, now: Timestamp) -> Vec<Alert<'a>> {
    [
        (Group::Here, &relevant.here),
        (Group::Line, &relevant.line),
        (Group::Elsewhere, &relevant.elsewhere),
    ]
    .into_iter()
    .flat_map(|(group, alerts)| {
        alerts
            .iter()
            .map(move |alert| Alert::new(alert, Some(group), now))
    })
    .collect()
}

/// How an alert relates to the station, lines or train it's listed for (ALR-5), as
/// [`relevant`](alerts::relevant) or [`relevant_to_train`](alerts::relevant_to_train)
/// groups them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    /// It names the station, or for a train, a stop ahead of it or one it skips: `here`.
    Here,
    /// It covers a whole line: `line`.
    Line,
    /// It's about other stops on the lines: `elsewhere`.
    Elsewhere,
}

/// What `subway alerts --json` prints: the alerts in full (CLI-13), as the text list
/// shows them, in the same order, with what its title says they're for. With
/// `--upcoming`, the alerts coming up instead ([`AlertList::upcoming`]).
#[derive(Debug, Serialize)]
pub struct AlertList<'a> {
    /// [`SCHEMA`].
    schema: u32,
    /// The station the alerts are for, the first of a favorite's, or `None` for lines
    /// or the whole system.
    station: Option<Station<'a>>,
    /// The stations the alerts are for, in order: the station, or each of a
    /// favorite's; `None` for lines or the whole system.
    stations: Option<Vec<Station<'a>>>,
    /// The routes the alerts are for, as riders name them, or `None` for the whole
    /// system.
    lines: Option<Vec<&'a str>>,
    /// The one direction the alerts are for, `N` or `S`, or `None` for both.
    direction: Option<&'static str>,
    /// When the list is for: alerts are listed if they're under way then or start
    /// soon after ([`rfc3339`]). In the alerts coming up, if they start after it, by
    /// [`days`](AlertList::days) later.
    updated: String,
    /// For the alerts coming up, how many days ahead the list looks; `None` for the
    /// alerts in effect.
    days: Option<u32>,
    /// The alerts, group by group as the text lists them, or for the alerts coming up,
    /// in order of their next start, without groups.
    alerts: Vec<Alert<'a>>,
    /// What's wrong, or may be.
    warnings: Notes<'a>,
}

impl<'a> AlertList<'a> {
    /// The JSON for the alerts `groups`, each with its group, or `None` when they
    /// aren't grouped, for `stations` (none for lines or the whole system), `routes`
    /// and `direction`, at `now`, with the `notes` written to stderr.
    #[must_use]
    pub fn new(
        stations: &[&'a Complex],
        routes: Option<Vec<&'a str>>,
        direction: Option<Direction>,
        now: Timestamp,
        groups: &[(Option<Group>, &[&'a alerts::Alert])],
        notes: &'a [String],
    ) -> Self {
        AlertList {
            schema: SCHEMA,
            station: stations.first().map(|&station| Station::new(station)),
            stations: (!stations.is_empty()).then(|| {
                stations
                    .iter()
                    .map(|&station| Station::new(station))
                    .collect()
            }),
            lines: routes,
            direction: direction.map(Direction::letter),
            updated: rfc3339(now),
            days: None,
            alerts: groups
                .iter()
                .flat_map(|&(group, alerts)| {
                    alerts
                        .iter()
                        .map(move |alert| Alert::new(alert, group, now))
                })
                .collect(),
            warnings: Notes { notes },
        }
    }

    /// The JSON for the alerts coming up within `days` of `now`, `upcoming`, as
    /// [`upcoming`](alerts::upcoming) gives them, for `stations`, `routes` and
    /// `direction`, with the `notes` written to stderr. They aren't grouped, and each
    /// starts at its next start.
    #[must_use]
    pub fn upcoming(
        stations: &[&'a Complex],
        routes: Option<Vec<&'a str>>,
        direction: Option<Direction>,
        now: Timestamp,
        days: u32,
        upcoming: &[alerts::Upcoming<'a>],
        notes: &'a [String],
    ) -> Self {
        AlertList {
            days: Some(days),
            alerts: upcoming
                .iter()
                .map(|item| Alert::starting(item.alert, None, Some(item.start)))
                .collect(),
            ..AlertList::new(stations, routes, direction, now, &[], notes)
        }
    }
}

/// What `subway fav list --json` prints: the favorites (CLI-18), sorted by name, each
/// with its stations, and where the config file is.
#[derive(Debug, Serialize)]
pub struct FavoriteList<'a> {
    /// [`SCHEMA`].
    schema: u32,
    /// The config file's path, whether or not the file exists yet. A path that isn't
    /// valid Unicode has `�` for what isn't.
    config_file: String,
    /// The favorites, sorted by name.
    favorites: Vec<Favorite<'a>>,
    /// What's wrong, or may be.
    warnings: Notes<'a>,
}

impl<'a> FavoriteList<'a> {
    /// The JSON for the `favorites` in the config file at `path`, with the name of the
    /// `default` favorite, if there's one, and the `notes` written to stderr.
    #[must_use]
    pub fn new(
        path: &Path,
        favorites: &'a Favorites,
        default: Option<&str>,
        notes: &'a [String],
    ) -> Self {
        FavoriteList {
            schema: SCHEMA,
            config_file: path.display().to_string(),
            favorites: favorites
                .iter()
                .map(|(name, favorite)| {
                    Favorite::new(name, favorite, default == Some(name.as_str()))
                })
                .collect(),
            warnings: Notes { notes },
        }
    }
}

/// A favorite (CFG-2): its stations, each with the lines and direction to show there,
/// and the time it takes to walk to it. Its first station's are its own fields too,
/// as they were before a favorite could have several.
#[derive(Debug, Serialize)]
struct Favorite<'a> {
    /// Its name, in lowercase, as `subway <name>` uses it.
    name: &'a str,
    /// Its first station, with the lines and direction to show there.
    #[serde(flatten)]
    first: FavoriteStop<'a>,
    /// Whether it's the default favorite, which `subway` alone shows.
    default: bool,
    /// Its stations, in order, each with the lines and direction to show there: one
    /// for a favorite of one station.
    stations: Vec<FavoriteStop<'a>>,
}

impl<'a> Favorite<'a> {
    /// The JSON for `favorite`, saved as `name`, which is the `default` one or not.
    fn new(name: &'a str, favorite: &'a config::Favorite, default: bool) -> Self {
        Favorite {
            name,
            first: FavoriteStop::new(&favorite.stations[0]),
            default,
            stations: favorite.stations.iter().map(FavoriteStop::new).collect(),
        }
    }
}

/// One of a favorite's stations, with the lines and direction to show there.
#[derive(Debug, Serialize)]
struct FavoriteStop<'a> {
    /// The station.
    station: FavoriteStation<'a>,
    /// The lines it shows, those of its saved lines that are subway lines
    /// ([`known_lines`](config::Stop::known_lines)), as `-l` takes them; empty for
    /// every line.
    lines: Vec<String>,
    /// Its saved lines that aren't subway lines and are left out
    /// ([`unknown_lines`](config::Stop::unknown_lines)), which a note warns about.
    unknown_lines: Vec<String>,
    /// The one direction it shows, `N` or `S`, or `None` for both.
    direction: Option<&'static str>,
}

impl<'a> FavoriteStop<'a> {
    /// The JSON for a favorite's station, `stop`.
    fn new(stop: &'a config::Stop) -> Self {
        FavoriteStop {
            station: FavoriteStation::new(stop),
            lines: stop.known_lines(),
            unknown_lines: stop.unknown_lines(),
            direction: stop.direction.map(Direction::letter),
        }
    }
}

/// A favorite's station, as the config file saves it. The list doesn't look the
/// station up by name, as `subway fav list` doesn't, so a name that's ambiguous or no
/// longer matches can't get in its way.
#[derive(Debug, Serialize)]
struct FavoriteStation<'a> {
    /// The station's name: the one saved with the favorite, or if there's none, the
    /// name of the station its stop ID names, or if it has no stop ID `subway` knows,
    /// the station as the file gives it, which a hand-edited file may give by name.
    name: &'a str,
    /// The stop ID the favorite is saved with, in capitals, if `subway` knows it;
    /// otherwise `None`, as for a station given by name.
    stop_id: Option<String>,
    /// How many minutes it takes to walk to the station's platform, as saved with the
    /// favorite ([`walk`](config::Stop::walk)), or `None` if it has no valid one.
    /// It's here rather than on the favorite, since it belongs to the station.
    walk: Option<u32>,
}

impl<'a> FavoriteStation<'a> {
    /// The JSON for a favorite's station, `favorite`.
    fn new(favorite: &'a config::Stop) -> Self {
        let known = complex_for_stop(&favorite.station);
        let name = if !favorite.name.is_empty() {
            &favorite.name
        } else if let Some(station) = known {
            &station.name
        } else {
            &favorite.station
        };
        FavoriteStation {
            name,
            stop_id: known.map(|_| favorite.station.to_uppercase()),
            walk: favorite.walk,
        }
    }
}

/// What the text output warns about on stderr, for output that has no other warnings.
#[derive(Debug, Serialize)]
struct Notes<'a> {
    /// The notes written to stderr, without their "Note:".
    notes: &'a [String],
}

/// What the text output warns about, under the board or on stderr.
#[derive(Debug, Serialize)]
struct Warnings<'a> {
    /// How many whole minutes old the data is, when it's old enough for the board to
    /// warn about it (ARR-7).
    stale_minutes: Option<i64>,
    /// The feeds that couldn't be loaded.
    failed_feeds: &'a [FailedFeed],
    /// The notes written to stderr, without their "Note:".
    notes: &'a [String],
}

/// A feed that couldn't be loaded (ARR-2, ALR-8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FailedFeed {
    /// The feed: a trip feed's name, as in its URL, such as `gtfs-ace`, or `alerts` for
    /// the service alerts.
    feed: &'static str,
    /// The lines a trip feed carries, such as `["A", "C", "E"]`; none for the alerts.
    lines: Vec<&'static str>,
    /// Why, in a few words, as the board says it: `timed out`, `HTTP 503`, `bad data`.
    reason: String,
}

impl FailedFeed {
    /// The trip feed `source`, which failed with `error`.
    #[must_use]
    pub fn trip_feed(source: &'static FeedSource, error: &FetchError) -> Self {
        FailedFeed {
            feed: source.name,
            lines: source.lines.split(' ').collect(),
            reason: error.to_string(),
        }
    }

    /// The service alerts, which failed with `error`.
    #[must_use]
    pub fn alerts(error: &FetchError) -> Self {
        FailedFeed {
            feed: "alerts",
            lines: Vec::new(),
            reason: error.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stations::{complex_for_stop, search};

    /// The line [`write_line`] writes for `value`, without its newline.
    fn line(value: &impl Serialize) -> String {
        let mut out = Vec::new();
        write_line(&mut out, value).unwrap();
        let text = String::from_utf8(out).unwrap();
        text.strip_suffix('\n').unwrap().to_owned()
    }

    /// Every control character, bidi control and invisible character in a string is
    /// escaped, keys included, and the JSON still reads back as the same text. Other
    /// characters, such as `·`, `↑`, accents, other scripts and emoji, are left as
    /// they are.
    #[test]
    fn controls_are_escaped() {
        let hostile = "a\u{0}\u{7}\u{8}\t\n\r\u{1b}]0;x\u{7f}\u{80}\u{85}\u{9b}\u{9f}\
                       \u{202a}\u{202e}\u{2066}\u{2069}\u{200b}\u{200c}\u{200d}\u{200e}\u{200f}\
                       \u{61c}\u{2060}\u{feff}\u{2061}\u{2062}\u{2063}\u{2064}\u{180e}\
                       ·↑ é 東京 Москва 🚇 b";
        let value = serde_json::json!({ hostile: [hostile] });
        let json = line(&value);
        let escaped = concat!(
            r"a\u0000\u0007\b\t\n\r\u001b]0;x\u007f\u0080\u0085\u009b\u009f",
            r"\u202a\u202e\u2066\u2069\u200b\u200c\u200d\u200e\u200f\u061c\u2060\ufeff",
            r"\u2061\u2062\u2063\u2064\u180e",
            "·↑ é 東京 Москва 🚇 b",
        );
        assert_eq!(json, format!(r#"{{"{escaped}":["{escaped}"]}}"#));
        assert!(
            !json
                .chars()
                .any(|c| c.is_control() || is_bidi_control(c) || is_invisible(c))
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&json).unwrap(),
            value
        );
    }

    /// A station has its name, every platform's stop ID, first the one the text output
    /// shows, its routes and its borough.
    #[test]
    fn station() {
        let union_sq = complex_for_stop("L03").unwrap();
        assert_eq!(
            line(&Station::new(union_sq)),
            r#"{"name":"14 St-Union Sq","stop_ids":["R20","L03","635"],"lines":["N","Q","R","W","L","4","5","6"],"borough":"Manhattan"}"#
        );
    }

    /// "Now" in the board tests: 2026-11-14 11:23:55 New York time.
    fn now() -> Timestamp {
        Timestamp::from_second(1_794_673_435).unwrap()
    }

    /// An L train at Bedford Av going `direction` to `headsign`, `seconds` from
    /// [`now`], on the trip `trip_id`.
    fn l_train(
        direction: crate::direction::Direction,
        headsign: &'static str,
        seconds: i64,
        trip_id: Option<&str>,
    ) -> arrivals::Arrival {
        arrivals::Arrival {
            route: "L".to_owned(),
            express: false,
            direction,
            headsign,
            platform: "L08".to_owned(),
            time: now() + jiff::SignedDuration::from_secs(seconds),
            trip_id: trip_id.map(str::to_owned),
            likely_ghost: false,
        }
    }

    /// A Bedford Av board at [`now`] with `arrivals`, `later` trains and `alerts`, and
    /// data 5 minutes old.
    fn bedford<'a>(
        arrivals: &'a [arrivals::Arrival],
        later: &'a [arrivals::Arrival],
        alerts: Option<&'a alerts::Relevant<'a>>,
    ) -> render::Board<'a> {
        render::Board {
            station: complex_for_stop("L08").unwrap(),
            arrivals,
            now: now(),
            lines: &[],
            direction: None,
            window_minutes: 30,
            walk: None,
            later,
            stale_minutes: Some(5),
            retrying_every: None,
            failures: &[],
            alerts,
            hint: "subway alerts bedford av",
            footer: true,
            trips: false,
            bell: None,
        }
    }

    /// A downtown L followed at [`now`], due at 3 Av in 20 seconds and Bedford Av in 200,
    /// its position not known; it was seen to leave 14 St-Union Sq 90 seconds ago, and is
    /// inferred to have left 6 Av before.
    fn followed_l() -> trips::Followed {
        let at = |seconds| now() + jiff::SignedDuration::from_secs(seconds);
        let stop = |stop_id, name, seconds| arrivals::TripStop {
            stop_id,
            name,
            time: at(seconds),
        };
        let trip = arrivals::Trip {
            trip_id: "066150_L..S".to_owned(),
            route: "L".to_owned(),
            express: false,
            direction: Some(crate::direction::Direction::South),
            headsign: "Canarsie-Rockaway Pkwy",
            rerouted_from: None,
            stops: vec![stop("L05S", "3 Av", 20), stop("L08S", "Bedford Av", 200)],
            untimed: Vec::new(),
            at_first_stop: false,
            position: None,
            assigned: Some(true),
            likely_ghost: false,
        };
        let left = |stop_id, name, left_at| arrivals::PassedStop {
            stop_id,
            name,
            left_at,
        };
        let passed = vec![
            left("L02S", "6 Av", None),
            left("L03S", "14 St-Union Sq", Some(at(-90))),
        ];
        trips::Followed {
            passed,
            ..trips::Followed::new(trip, now())
        }
    }

    /// A followed train's JSON says where it is, `null` where the feed doesn't, the
    /// stops it has left, each with when, or `null` where that's inferred, and which of
    /// those ahead was picked; and the alerts, `null` if they aren't shown, or in their
    /// groups.
    #[test]
    fn followed_train() {
        let followed = followed_l();
        let alert = alerts::Alert {
            id: "1".to_owned(),
            kind: "Delays".to_owned(),
            header: "[L] trains are delayed".to_owned(),
            description: String::new(),
            when: String::new(),
            periods: Vec::new(),
            lead: jiff::SignedDuration::ZERO,
            scopes: Vec::new(),
        };
        let relevant = alerts::Relevant {
            here: vec![&alert],
            elsewhere: vec![&alert],
            ..alerts::Relevant::default()
        };
        let json = |position, alerts| -> serde_json::Value {
            let mut followed = followed.clone();
            followed.trip.position = position;
            let view = render::TripView {
                followed: &followed,
                now: now(),
                station: complex_for_stop("L08"),
                stale_minutes: None,
                retrying_every: None,
                failures: &[],
                alerts,
                hint: "",
                all_stops: false,
                next: None,
            };
            serde_json::from_str(&line(&Follow::new(&view, &[], &[]))).unwrap()
        };
        let known = json(Some(arrivals::Position::OnTheWay), Some(&relevant));
        assert_eq!(known["trip"]["position"], "on_the_way");
        assert_eq!(
            known["trip"]["passed"],
            serde_json::json!([
                {"stop_id": "L02S", "name": "6 Av", "left_at": null},
                {
                    "stop_id": "L03S",
                    "name": "14 St-Union Sq",
                    "left_at": "2026-11-14T11:22:25-05:00",
                },
            ])
        );
        assert_eq!(
            known["trip"]["stops"],
            serde_json::json!([
                {
                    "stop_id": "L05S",
                    "name": "3 Av",
                    "time": "2026-11-14T11:24:15-05:00",
                    "minutes": 0,
                    "picked": false,
                },
                {
                    "stop_id": "L08S",
                    "name": "Bedford Av",
                    "time": "2026-11-14T11:27:15-05:00",
                    "minutes": 3,
                    "picked": true,
                },
            ])
        );
        let groups: Vec<&serde_json::Value> = known["alerts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|alert| &alert["group"])
            .collect();
        assert_eq!(groups, ["here", "elsewhere"]);
        let stopped = json(Some(arrivals::Position::AtStop), None);
        assert_eq!(stopped["trip"]["position"], "at_stop");
        let waiting = json(Some(arrivals::Position::NotStarted), None);
        assert_eq!(waiting["trip"]["position"], "not_started");
        assert_eq!(stopped["alerts"], serde_json::Value::Null);
        let unknown = json(None, None);
        assert_eq!(unknown["trip"]["position"], serde_json::Value::Null);
        assert!(
            unknown["trip"]
                .as_object()
                .unwrap()
                .contains_key("position")
        );
    }

    /// CLI-11, BRD-3, BRD-5, ARR-6, ALR-4: a board has each direction it shows, with
    /// its label, whether the board flags it with ⚠, and its trains, whose minutes are
    /// rounded down; a direction with none has the next train after the window instead.
    /// Alerts go in their groups, with when they start if they haven't yet, when they
    /// apply in the MTA's words and their details, each `null` if empty, and the
    /// warnings say how old the data is, what failed and what notes were written.
    #[test]
    fn board() {
        use crate::direction::Direction::{North, South};

        let arrivals = [
            l_train(North, "8 Av", 59, Some("065600_L..N")),
            l_train(North, "8 Av", 200, None),
        ];
        let later = [
            l_train(North, "8 Av", 2000, Some("ignored")),
            l_train(South, "Canarsie-Rockaway Pkwy", 3125, Some("066150_L..S")),
        ];
        let alert = alerts::Alert {
            id: "1".to_owned(),
            kind: "Delays".to_owned(),
            header: "[L] trains are delayed".to_owned(),
            description: "Allow extra time.\nOr walk.".to_owned(),
            when: String::new(),
            periods: Vec::new(),
            lead: jiff::SignedDuration::ZERO,
            scopes: vec![alerts::Scope {
                route: Some("L".to_owned()),
                stop_id: None,
                direction: None,
            }],
        };
        let soon = alerts::Alert {
            id: "2".to_owned(),
            kind: "Planned - Reroute".to_owned(),
            header: "[L] reroute".to_owned(),
            description: String::new(),
            when: "Sat and Sun, all day".to_owned(),
            periods: vec![alerts::Period {
                start: Timestamp::from_second(1_794_675_660).unwrap(),
                end: None,
            }],
            lead: jiff::SignedDuration::from_hours(1),
            ..alert.clone()
        };
        let relevant = alerts::Relevant {
            line: vec![&alert],
            elsewhere: vec![&soon],
            flagged_directions: [South].into(),
            ..alerts::Relevant::default()
        };
        let board = bedford(&arrivals, &later, Some(&relevant));
        let failed = [FailedFeed::trip_feed(
            &crate::feeds::FEEDS[1],
            &FetchError::Http(503),
        )];
        let notes = ["Skipping favorites.".to_owned()];
        assert_eq!(
            line(&Board::new(std::slice::from_ref(&board), &failed, &notes)),
            concat!(
                r#"{"schema":1,"#,
                r#""station":{"name":"Bedford Av","stop_ids":["L08"],"lines":["L"],"borough":"Brooklyn"},"#,
                r#""updated":"2026-11-14T11:23:55-05:00","walk":null,"#,
                r#""directions":["#,
                r#"{"direction":"N","label":"Manhattan","service_change":false,"arrivals":["#,
                r#"{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"065600_L..N","time":"2026-11-14T11:24:54-05:00","minutes":0,"catchable":true,"likely_ghost":false},"#,
                r#"{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":null,"time":"2026-11-14T11:27:15-05:00","minutes":3,"catchable":true,"likely_ghost":false}"#,
                r#"],"next":null},"#,
                r#"{"direction":"S","label":"Canarsie - Rockaway Parkway","service_change":true,"arrivals":[],"next":"#,
                r#"{"line":"L","express":false,"headsign":"Canarsie-Rockaway Pkwy","stop_id":"L08S","trip_id":"066150_L..S","time":"2026-11-14T12:16:00-05:00","minutes":52,"catchable":true,"likely_ghost":false}"#,
                r#"}],"#,
                r#""boards":[{"station":{"name":"Bedford Av","stop_ids":["L08"],"lines":["L"],"borough":"Brooklyn"},"#,
                r#""walk":null,"directions":["#,
                r#"{"direction":"N","label":"Manhattan","service_change":false,"arrivals":["#,
                r#"{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"065600_L..N","time":"2026-11-14T11:24:54-05:00","minutes":0,"catchable":true,"likely_ghost":false},"#,
                r#"{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":null,"time":"2026-11-14T11:27:15-05:00","minutes":3,"catchable":true,"likely_ghost":false}"#,
                r#"],"next":null},"#,
                r#"{"direction":"S","label":"Canarsie - Rockaway Parkway","service_change":true,"arrivals":[],"next":"#,
                r#"{"line":"L","express":false,"headsign":"Canarsie-Rockaway Pkwy","stop_id":"L08S","trip_id":"066150_L..S","time":"2026-11-14T12:16:00-05:00","minutes":52,"catchable":true,"likely_ghost":false}"#,
                r#"}]}],"#,
                r#""alerts":[{"kind":"Delays","urgent":true,"group":"line","routes":["L"],"header":"[L] trains are delayed","starts":null,"when":null,"description":"Allow extra time.\nOr walk."},"#,
                r#"{"kind":"Planned - Reroute","urgent":false,"group":"elsewhere","routes":["L"],"header":"[L] reroute","starts":"2026-11-14T12:01:00-05:00","when":"Sat and Sun, all day","description":null}],"#,
                r#""warnings":{"stale_minutes":5,"failed_feeds":[{"feed":"gtfs-ace","lines":["A","C","E"],"reason":"HTTP 503"}],"#,
                r#""notes":["Skipping favorites."]}}"#,
            )
        );
    }

    /// CLI-11, BRD-3, BRD-8: boards for a favorite's stations have each station's
    /// board in `boards`, in order, each with its own walking time, `null` for a
    /// station without one, and its own directions, flagged from its own alerts; the
    /// first is also `station`, `walk` and `directions`, and the alerts are the last
    /// board's, which has those of every station.
    #[test]
    fn boards_of_several_stations() {
        use crate::direction::Direction::{North, South};

        let arrivals = [l_train(North, "8 Av", 59, None)];
        let union_sq = [arrivals::Arrival {
            platform: "L03".to_owned(),
            ..l_train(South, "Canarsie-Rockaway Pkwy", 200, None)
        }];
        let alert = alerts::Alert {
            id: "1".to_owned(),
            kind: "Delays".to_owned(),
            header: "[L] trains are delayed".to_owned(),
            description: String::new(),
            when: String::new(),
            periods: Vec::new(),
            lead: jiff::SignedDuration::ZERO,
            scopes: Vec::new(),
        };
        let first = alerts::Relevant {
            flagged_directions: [North].into(),
            ..alerts::Relevant::default()
        };
        let merged = alerts::Relevant {
            line: vec![&alert],
            ..alerts::Relevant::default()
        };
        let boards = [
            render::Board {
                direction: Some(North),
                walk: Some(6),
                footer: false,
                ..bedford(&arrivals, &[], Some(&first))
            },
            render::Board {
                station: complex_for_stop("L03").unwrap(),
                lines: &[],
                direction: Some(South),
                ..bedford(&union_sq, &[], Some(&merged))
            },
        ];
        let value: serde_json::Value =
            serde_json::from_str(&line(&Board::new(&boards, &[], &[]))).unwrap();
        let summary = |board: &serde_json::Value| {
            (
                board["station"]["name"].as_str().unwrap().to_owned(),
                board["walk"].as_u64(),
                board["directions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|d| {
                        (
                            d["direction"].as_str().unwrap().to_owned(),
                            d["service_change"].as_bool().unwrap(),
                            d["arrivals"].as_array().unwrap().len(),
                        )
                    })
                    .collect::<Vec<_>>(),
            )
        };
        let listed: Vec<_> = value["boards"]
            .as_array()
            .unwrap()
            .iter()
            .map(summary)
            .collect();
        assert_eq!(
            listed,
            [
                (
                    "Bedford Av".to_owned(),
                    Some(6),
                    vec![("N".to_owned(), true, 1)]
                ),
                (
                    "14 St-Union Sq".to_owned(),
                    None,
                    vec![("S".to_owned(), false, 1)]
                ),
            ]
        );
        assert_eq!(value["boards"][1]["walk"], serde_json::Value::Null);
        assert_eq!(summary(&value), listed[0]);
        let headers: Vec<&str> = value["alerts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|alert| alert["header"].as_str().unwrap())
            .collect();
        assert_eq!(headers, ["[L] trains are delayed"]);
    }

    /// A train whose route isn't a line, or whose destination nothing says, has `null`
    /// for its line or headsign rather than the board's `?`.
    #[test]
    fn unknown_line_and_headsign() {
        use crate::direction::Direction::North;

        let mut train = l_train(North, headsigns::UNKNOWN, 120, None);
        train.route = arrivals::UNKNOWN_ROUTE.to_owned();
        let json = line(&Arrival::new(&train, &bedford(&[], &[], None)));
        assert_eq!(
            json,
            r#"{"line":null,"express":false,"headsign":null,"stop_id":"L08N","trip_id":null,"time":"2026-11-14T11:25:55-05:00","minutes":2,"catchable":true,"likely_ghost":false}"#
        );
    }

    /// BRD-4, BRD-5: with a walking time, a train is `catchable` if the minutes until
    /// it, rounded down, are at least the walking time, in `arrivals` and in `next`
    /// alike; without one, or with 0, every train is. The board's `walk`, and its
    /// board's in `boards`, is the walking time, `null` without one or with 0, which
    /// dims nothing, as the board's header then says nothing.
    #[test]
    fn catchable() {
        use crate::direction::Direction::{North, South};

        let arrivals = [
            l_train(North, "8 Av", 59, None),
            l_train(North, "8 Av", 179, None),
            l_train(North, "8 Av", 180, None),
        ];
        let later = [l_train(South, "Canarsie-Rockaway Pkwy", 3125, None)];
        for (walk, shown, expected) in [
            (None, None, [true, true, true, true]),
            (Some(0), None, [true, true, true, true]),
            (Some(3), Some(3), [false, false, true, true]),
            (Some(52), Some(52), [false, false, false, true]),
            (Some(53), Some(53), [false, false, false, false]),
        ] {
            let board = render::Board {
                walk,
                ..bedford(&arrivals, &later, None)
            };
            let value: serde_json::Value =
                serde_json::from_str(&line(&Board::new(std::slice::from_ref(&board), &[], &[])))
                    .unwrap();
            let directions = value["directions"].as_array().unwrap();
            let mut catchable: Vec<bool> = directions[0]["arrivals"]
                .as_array()
                .unwrap()
                .iter()
                .map(|arrival| arrival["catchable"].as_bool().unwrap())
                .collect();
            catchable.push(directions[1]["next"]["catchable"].as_bool().unwrap());
            assert_eq!(catchable, expected, "{walk:?}");
            assert_eq!(value["walk"], serde_json::json!(shown), "{walk:?}");
            assert_eq!(value["boards"][0]["walk"], value["walk"], "{walk:?}");
        }
    }

    /// ALR-4: an alert under way has no `starts`, even when another of its periods
    /// starts within its lead time; one that isn't under way yet starts at the first
    /// such period.
    #[test]
    fn alert_starts() {
        let period = |from: i64, minutes: i64| alerts::Period {
            start: now() + jiff::SignedDuration::from_mins(from),
            end: Some(now() + jiff::SignedDuration::from_mins(from + minutes)),
        };
        let mut alert = alerts::Alert {
            id: "1".to_owned(),
            kind: "Planned - Reroute".to_owned(),
            header: "[L] reroute".to_owned(),
            description: String::new(),
            when: String::new(),
            periods: vec![period(-30, 60), period(60, 60)],
            lead: jiff::SignedDuration::from_hours(2),
            scopes: Vec::new(),
        };
        assert!(alert.active(now()) && alert.upcoming_start(now()).is_some());
        let json = line(&Alert::new(&alert, Some(Group::Line), now()));
        assert!(json.contains(r#","starts":null,"#), "{json}");

        alert.periods.remove(0);
        let json = line(&Alert::new(&alert, Some(Group::Line), now()));
        assert!(
            json.contains(r#","starts":"2026-11-14T12:23:55-05:00","#),
            "{json}"
        );
    }

    /// BRD-8, ALR-5: without alerts, `alerts` is `null`, not empty; alerts are listed
    /// here first, then line-wide, then elsewhere, whatever their urgency.
    #[test]
    fn board_alerts() {
        let board = bedford(&[], &[], None);
        let json = line(&Board::new(std::slice::from_ref(&board), &[], &[]));
        assert!(json.contains(r#","alerts":null,"#), "{json}");
        assert!(
            json.contains(r#""warnings":{"stale_minutes":5,"failed_feeds":[],"notes":[]}"#),
            "{json}"
        );

        let alert = |kind: &str, header: &str| alerts::Alert {
            id: header.to_owned(),
            kind: kind.to_owned(),
            header: header.to_owned(),
            description: String::new(),
            when: String::new(),
            periods: Vec::new(),
            lead: jiff::SignedDuration::ZERO,
            scopes: Vec::new(),
        };
        let (here, line_wide, elsewhere) = (
            alert("Station Notice", "here"),
            alert("Delays", "line"),
            alert("Planned - Suspended", "elsewhere"),
        );
        let relevant = alerts::Relevant {
            here: vec![&here],
            line: vec![&line_wide],
            elsewhere: vec![&elsewhere],
            ..alerts::Relevant::default()
        };
        let board = bedford(&[], &[], Some(&relevant));
        let value: serde_json::Value =
            serde_json::from_str(&line(&Board::new(std::slice::from_ref(&board), &[], &[])))
                .unwrap();
        let groups: Vec<(&str, &str, bool)> = value["alerts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|alert| {
                (
                    alert["header"].as_str().unwrap(),
                    alert["group"].as_str().unwrap(),
                    alert["urgent"].as_bool().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            groups,
            [
                ("here", "here", false),
                ("line", "line", true),
                ("elsewhere", "elsewhere", false)
            ]
        );
    }

    /// CLI-13, ALR-5, ALR-7: an alert list says which station, lines and direction it's
    /// for, `null` when it isn't for one, and lists its alerts group by group, in
    /// order; the system-wide disruptions have no group. The notes are its only
    /// warnings.
    #[test]
    fn alert_list() {
        let alert = |kind: &str, header: &str| alerts::Alert {
            id: header.to_owned(),
            kind: kind.to_owned(),
            header: header.to_owned(),
            description: String::new(),
            when: String::new(),
            periods: Vec::new(),
            lead: jiff::SignedDuration::ZERO,
            scopes: Vec::new(),
        };
        let (here, line_wide) = (alert("Station Notice", "a"), alert("Delays", "b"));
        let station = complex_for_stop("L08").unwrap();
        let notes = ["Skipping favorites.".to_owned()];
        let list = AlertList::new(
            &[station],
            Some(vec!["L"]),
            Some(crate::direction::Direction::North),
            now(),
            &[
                (Some(Group::Here), &[&here][..]),
                (Some(Group::Line), &[&line_wide]),
                (Some(Group::Elsewhere), &[]),
            ],
            &notes,
        );
        assert_eq!(
            line(&list),
            concat!(
                r#"{"schema":1,"#,
                r#""station":{"name":"Bedford Av","stop_ids":["L08"],"lines":["L"],"borough":"Brooklyn"},"#,
                r#""stations":[{"name":"Bedford Av","stop_ids":["L08"],"lines":["L"],"borough":"Brooklyn"}],"#,
                r#""lines":["L"],"direction":"N","updated":"2026-11-14T11:23:55-05:00","days":null,"#,
                r#""alerts":[{"kind":"Station Notice","urgent":false,"group":"here","routes":[],"header":"a","starts":null,"when":null,"description":null},"#,
                r#"{"kind":"Delays","urgent":true,"group":"line","routes":[],"header":"b","starts":null,"when":null,"description":null}],"#,
                r#""warnings":{"notes":["Skipping favorites."]}}"#,
            )
        );

        let list = AlertList::new(&[], None, None, now(), &[(None, &[&line_wide])], &[]);
        assert_eq!(
            line(&list),
            concat!(
                r#"{"schema":1,"station":null,"stations":null,"lines":null,"direction":null,"#,
                r#""updated":"2026-11-14T11:23:55-05:00","days":null,"#,
                r#""alerts":[{"kind":"Delays","urgent":true,"group":null,"routes":[],"header":"b","starts":null,"when":null,"description":null}],"#,
                r#""warnings":{"notes":[]}}"#,
            )
        );
    }

    /// The alerts coming up have how many days ahead the list looks, and each alert
    /// its next start, even one far beyond its lead time, without a group.
    #[test]
    fn upcoming_alert_list() {
        let start = now() + jiff::SignedDuration::from_hours(72);
        let alert = alerts::Alert {
            id: "1".to_owned(),
            kind: "Planned - Reroute".to_owned(),
            header: "[L] reroute".to_owned(),
            description: String::new(),
            when: "Weekends".to_owned(),
            periods: vec![alerts::Period { start, end: None }],
            lead: jiff::SignedDuration::ZERO,
            scopes: vec![alerts::Scope {
                route: Some("L".to_owned()),
                stop_id: None,
                direction: None,
            }],
        };
        let upcoming = [alerts::Upcoming {
            start,
            alert: &alert,
        }];
        let list = AlertList::upcoming(&[], Some(vec!["L"]), None, now(), 7, &upcoming, &[]);
        assert_eq!(
            line(&list),
            concat!(
                r#"{"schema":1,"station":null,"stations":null,"lines":["L"],"direction":null,"#,
                r#""updated":"2026-11-14T11:23:55-05:00","days":7,"#,
                r#""alerts":[{"kind":"Planned - Reroute","urgent":false,"group":null,"routes":["L"],"header":"[L] reroute","starts":"2026-11-17T11:23:55-05:00","when":"Weekends","description":null}],"#,
                r#""warnings":{"notes":[]}}"#,
            )
        );
        let list = AlertList::upcoming(&[], None, None, now(), 1, &[], &[]);
        assert!(line(&list).contains(r#""days":1,"alerts":[],"#));
    }

    /// CLI-18, CFG-2: a favorite list has the config file's path and each favorite by
    /// name, with its station's name, stop ID and walking time, the lines it shows
    /// apart from those that don't exist, its direction, and whether it's the default. Text from the
    /// file, which anyone could have edited, is escaped like the feeds'.
    #[test]
    fn favorite_list() {
        let favorites = Favorites::from([
            (
                "home".to_owned(),
                config::Favorite::from(config::Stop {
                    station: "l08".to_owned(),
                    name: String::new(),
                    lines: vec!["L".to_owned(), "ZZ".to_owned()],
                    direction: Some(crate::direction::Direction::North),
                    walk: Some(6),
                }),
            ),
            (
                "x\u{1b}]0;x\u{7}".to_owned(),
                config::Favorite::from(config::Stop {
                    station: "bedford\u{9b}2J".to_owned(),
                    ..config::Stop::default()
                }),
            ),
        ]);
        let notes = ["Favorite \"home\" names ZZ.".to_owned()];
        let list = FavoriteList::new(Path::new("config.toml"), &favorites, Some("home"), &notes);
        assert_eq!(
            line(&list),
            concat!(
                r#"{"schema":1,"config_file":"config.toml","favorites":["#,
                r#"{"name":"home","station":{"name":"Bedford Av","stop_id":"L08","walk":6},"#,
                r#""lines":["L"],"unknown_lines":["ZZ"],"direction":"N","default":true,"#,
                r#""stations":[{"station":{"name":"Bedford Av","stop_id":"L08","walk":6},"#,
                r#""lines":["L"],"unknown_lines":["ZZ"],"direction":"N"}]},"#,
                r#"{"name":"x\u001b]0;x\u0007","station":{"name":"bedford\u009b2J","stop_id":null,"walk":null},"#,
                r#""lines":[],"unknown_lines":[],"direction":null,"default":false,"#,
                r#""stations":[{"station":{"name":"bedford\u009b2J","stop_id":null,"walk":null},"#,
                r#""lines":[],"unknown_lines":[],"direction":null}]}],"#,
                r#""warnings":{"notes":["Favorite \"home\" names ZZ."]}}"#,
            )
        );
        // Without a default, or with one that names no favorite, none is the default.
        for default in [None, Some("gone")] {
            let list = FavoriteList::new(Path::new("config.toml"), &favorites, default, &[]);
            assert!(!line(&list).contains(r#""default":true"#), "{default:?}");
        }
        let empty = Favorites::new();
        assert_eq!(
            line(&FavoriteList::new(Path::new("c.toml"), &empty, None, &[])),
            r#"{"schema":1,"config_file":"c.toml","favorites":[],"warnings":{"notes":[]}}"#
        );
    }

    /// CLI-18, CFG-2: a favorite of several stations has each, in order, in
    /// `stations`, with its own walking time, lines and direction; its own fields are
    /// its first station's.
    #[test]
    fn favorite_list_with_several_stations() {
        let commute = config::Favorite {
            stations: vec![
                config::Stop {
                    station: "L08".to_owned(),
                    name: "Bedford Av".to_owned(),
                    lines: vec!["L".to_owned()],
                    direction: Some(crate::direction::Direction::North),
                    walk: Some(6),
                },
                config::Stop {
                    station: "G28".to_owned(),
                    lines: vec!["G".to_owned(), "QQ".to_owned()],
                    ..config::Stop::default()
                },
            ],
        };
        let favorites = Favorites::from([("commute".to_owned(), commute)]);
        assert_eq!(
            line(&FavoriteList::new(
                Path::new("c.toml"),
                &favorites,
                None,
                &[]
            )),
            concat!(
                r#"{"schema":1,"config_file":"c.toml","favorites":["#,
                r#"{"name":"commute","station":{"name":"Bedford Av","stop_id":"L08","walk":6},"#,
                r#""lines":["L"],"unknown_lines":[],"direction":"N","default":false,"#,
                r#""stations":[{"station":{"name":"Bedford Av","stop_id":"L08","walk":6},"#,
                r#""lines":["L"],"unknown_lines":[],"direction":"N"},"#,
                r#"{"station":{"name":"Nassau Av","stop_id":"G28","walk":null},"#,
                r#""lines":["G"],"unknown_lines":["QQ"],"direction":null}]}],"#,
                r#""warnings":{"notes":[]}}"#,
            )
        );
    }

    /// ARR-2, ALR-8: a trip feed that failed is named as in its URL, with its lines; the
    /// alerts as `alerts`, without lines.
    #[test]
    fn failed_feeds() {
        let l = FailedFeed::trip_feed(&crate::feeds::FEEDS[6], &FetchError::TimedOut);
        assert_eq!(
            line(&l),
            r#"{"feed":"gtfs-l","lines":["L"],"reason":"timed out"}"#
        );
        let numbers = FailedFeed::trip_feed(&crate::feeds::FEEDS[0], &FetchError::BadData);
        assert_eq!(
            line(&numbers),
            r#"{"feed":"gtfs","lines":["1","2","3","4","5","6","7","S"],"reason":"bad data"}"#
        );
        let alerts = FailedFeed::alerts(&FetchError::NoConnection);
        assert_eq!(
            line(&alerts),
            r#"{"feed":"alerts","lines":[],"reason":"no connection"}"#
        );
    }

    /// CLI-15: search results are in the order found, under the schema version, each
    /// with its accessibility, and with the notes.
    #[test]
    fn search_results() {
        let notes = ["Elevators may be out.".to_owned()];
        let json = line(&Search::new(&search("bedford av"), &notes));
        assert!(
            json.starts_with(
                r#"{"schema":1,"stations":[{"name":"Bedford Av","stop_ids":["L08"],"lines":["L"],"borough":"Brooklyn","accessibility":{"access":"accessible","platforms":[{"stop_id":"L08","lines":["L"],"access":"accessible","northbound":true,"southbound":true,"notes":null}]}},"#
            ),
            "{json}"
        );
        assert!(
            json.ends_with(r#"}],"warnings":{"notes":["Elevators may be out."]}}"#),
            "{json}"
        );
        assert_eq!(
            line(&Search::new(&[], &[])),
            r#"{"schema":1,"stations":[],"warnings":{"notes":[]}}"#
        );
    }

    /// A station's accessibility as a whole and by platform: 14 St-Union Sq is partly
    /// accessible, and Wilson Av only northbound, with the MTA's note.
    #[test]
    fn station_accessibility() {
        let union_sq = line(&Accessibility::new(complex_for_stop("635").unwrap()));
        assert_eq!(
            union_sq,
            r#"{"access":"partial","platforms":[{"stop_id":"R20","lines":["N","Q","R","W"],"access":"accessible","northbound":true,"southbound":true,"notes":null},{"stop_id":"L03","lines":["L"],"access":"accessible","northbound":true,"southbound":true,"notes":null},{"stop_id":"635","lines":["4","5","6"],"access":"no","northbound":false,"southbound":false,"notes":null}]}"#
        );
        let wilson = line(&Accessibility::new(complex_for_stop("L20").unwrap()));
        assert_eq!(
            wilson,
            r#"{"access":"north_only","platforms":[{"stop_id":"L20","lines":["L"],"access":"north_only","northbound":true,"southbound":false,"notes":"Manhattan-bound only"}]}"#
        );
    }
}
