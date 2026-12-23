//! `subway follow`: one train along its trip.
//!
//! The train is picked one of two ways:
//!
//! - **At a station**, with its line and direction (`subway follow union sq -l L -d
//!   down`): the next train due there on that line in that direction, or with
//!   `--next`, a later one. `-l` and `-d` can be left out where the station settles
//!   them, with one line, or trains leaving one way only, as at a terminal; otherwise
//!   leaving them out is a usage error that lists the station's lines and directions
//!   ([`CliError::PickOneTrain`]), rather than a guess. The station can be a favorite
//!   of one station, whose name wins over a station's but not over a stop ID, as for
//!   a board ([`find_target`]), and whose saved lines and direction apply unless `-l`
//!   or `-d` gives others; a favorite of several stations is a usage error
//!   ([`CliError::FavoriteOfSeveralStations`]). Where a name could mean several
//!   stations, the line picks one it stops at ([`StationBy::WordsAndLines`]), which a
//!   board's `-l` doesn't: `bergen st -l F` is one station, and `atlantic av -l Q` isn't
//!   the L's Atlantic Av. If it stops at none of them, a train rerouted there can still
//!   be picked, and if there's none, the error says why. `subway follow` alone doesn't stand
//!   for the default favorite, as `subway` alone does: it prints the help.
//! - **By its trip ID** (`subway follow --trip 066150_L..S`), as `subway <station>
//!   --trips` or the board's JSON gives it. The route in an ID doesn't say reliably
//!   which feed has the trip: the Rockaway Park shuttle's (`H`) are in the A C E
//!   feed, and a train can be in a feed that isn't its route's, as a D was in the A C
//!   E feed of the snapshot in `tests/fixtures/ghosts/`. So every feed is fetched and
//!   searched, as for a board.
//!
//! Either way, the train is then the trip of that ID ([`trip_stops`]), with where it is,
//! the stops it has left and those still ahead of it, drawn by [`TripView`]. A trip the
//! feeds list twice is taken once, the copy that's running. The next train at a station is
//! the next one that has yet to leave it, by where it is, not by its time there: one that
//! has just left can still be due.
//!
//! The service alerts that concern it ([`relevant_to_train`]) come under it, as under a
//! board: fetched beside the feeds and kept between refreshes the same way
//! ([`source::feeds_and_alerts`]), and left out by the same options and setting.
//!
//! With `--json`, the trip is printed as [JSON](json::Follow) instead: one object on
//! one line, from the same data.

use std::collections::HashSet;
use std::io::{self, Write as _};
use std::time::Duration;

use super::output::{shell_word, shell_words};
use super::target::{
    StationBy, Stop, UserConfig, Uses, Walk, any_stops_at, find_target, read_config,
    station_by_stop_id,
};
use super::watch::{Frame, watch, watch_json};
use super::{CliError, LineEnd, NoTrain, NotStopping, Output, Sink, TrainChoices, source};
use crate::alerts::{Alert, AlertCache, Relevant, relevant_to_train};
use crate::arrivals::{
    Filter, GRACE, NEXT_HORIZON, PassedStop, Trip, TripStop, feed_route, feed_trips, is_line,
    line_matches, line_route, stale_minutes, trip_stops, upcoming,
};
use crate::cli::{Filters, FollowArgs};
use crate::direction::Direction;
use crate::feeds::{Feed, FeedSet, FeedSource, FetchError};
use crate::gtfs_rt::{FeedMessage, StopTimeUpdate};
use crate::json::{self, FailedFeed};
use crate::render::{Text, TripView};
use crate::stations::Complex;
use crate::time::Timestamp;
use crate::trips::Followed;

/// Shows the train `args` picks, or with `--json`, prints it as JSON; with `--watch`,
/// again every `--interval` seconds, until its trip ends or is lost.
///
/// # Errors
///
/// [`find_target`]'s errors for the station or favorite;
/// [`CliError::FavoriteOfSeveralStations`] for a favorite of several stations;
/// [`CliError::PickOneTrain`] if the station, the favorite and the options don't settle
/// one line and one direction, before anything is fetched;
/// [`CliError::FeedsUnavailable`] if no trip feed loads, or in watch mode, none has
/// since watching began; [`CliError::NoTrainToFollow`], [`CliError::LineEndsThere`] and
/// [`CliError::NoTripId`] if there's no train to pick at the station; [`CliError::TripNotFound`] if no feed has
/// the trip; [`CliError::Output`]; and in watch mode, [`CliError::Interrupt`].
pub fn run(args: &FollowArgs, output: &mut Output) -> Result<(), CliError> {
    let mut config = read_config(Uses::FavoritesAndSettings, &mut output.stderr);
    let settings = config.settings(&mut output.stderr);
    let (pick, notes) = Pick::new(args, config, &mut output.stderr)?;
    let mut sources = Sources {
        alerts: args.show_alerts(&settings).then(AlertCache::new),
        session: None,
    };
    if args.watch {
        let interval = Duration::from_secs(args.interval_seconds(&settings));
        if args.json {
            return watch_json(interval, &mut output.stdout, || {
                let (current, now) = sources.refresh(&pick, interval, &notes)?;
                Ok(Frame {
                    content: current.json(now)?,
                    last: current.followed.is_over(),
                    bell: false,
                })
            });
        }
        return watch(interval, &mut output.stdout, |width| {
            let (current, now) = sources.refresh(&pick, interval, &notes)?;
            Ok(Frame {
                content: current.draw(now, width, args.all_stops),
                last: current.followed.is_over(),
                bell: false,
            })
        });
    }
    let (session, now) = sources.refresh(&pick, Duration::ZERO, &notes)?;
    if args.json {
        output.stdout.write_all(&session.json(now)?)?;
        return Ok(());
    }
    for line in session.draw(now, output.stdout.width(), args.all_stops) {
        output.stdout.line(&line)?;
    }
    Ok(())
}

/// What the train is shown from, kept from one refresh to the next in watch mode.
struct Sources {
    /// The service alerts, fetched only when due for a refresh, with the last good copy
    /// kept if a fetch fails, as for a board (ALR-8); `None` if they aren't shown.
    alerts: Option<AlertCache>,
    /// The train, once it's picked.
    session: Option<Session>,
}

impl Sources {
    /// Fetches the trip feeds, and the alerts beside them if they're shown, and follows
    /// the train into them: picks it, the first time, with the `notes` written to
    /// stderr, or follows it on from the last refresh, retrying every `interval` if no
    /// feed loads. Gives the train and the time it's as of.
    ///
    /// # Errors
    ///
    /// [`Session::start`]'s, the first time.
    fn refresh(
        &mut self,
        pick: &Pick,
        interval: Duration,
        notes: &[String],
    ) -> Result<(&Session, Timestamp), CliError> {
        let (fetched, alerts) = source::feeds_and_alerts(self.alerts.as_mut());
        let now = source::now();
        let session = match &mut self.session {
            Some(session) => {
                session.refresh(fetched, now, interval);
                session
            }
            none => none.insert(Session {
                notes: notes.to_vec(),
                ..Session::start(pick, fetched, now)?
            }),
        };
        session.alerts = alerts;
        Ok((session, now))
    }
}

/// How the train to follow is picked.
#[derive(Debug, Clone, PartialEq)]
enum Pick {
    /// At a station, on a line, in a direction: the `next`th train due there,
    /// counting from 1.
    AtStation {
        /// The station.
        station: &'static Complex,
        /// The line, as [`line_name`](crate::arrivals::line_name) gives it.
        line: String,
        /// The direction.
        direction: Direction,
        /// Which train, counting from 1 (`--next`).
        next: u32,
    },
    /// By its trip ID, already checked to be one a feed may give.
    ByTrip(String),
}

impl Pick {
    /// How `args` pick the train: by `--trip`, or at the station or one-station
    /// favorite their words name, with the favorite's lines and direction unless `-l`
    /// or `-d` gives others, as for a board, then with what the station settles. A
    /// favorite's name wins over a station's but not over a stop ID, as for a board;
    /// its walking time doesn't count. Gives the notes written to stderr about the
    /// user's `config` and the favorite, for the JSON.
    ///
    /// # Errors
    ///
    /// [`find_target`]'s, [`CliError::FavoriteOfSeveralStations`] for a favorite of
    /// several stations, and [`CliError::PickOneTrain`] if the station and the options
    /// don't settle one line and one direction.
    fn new(
        args: &FollowArgs,
        config: UserConfig,
        stderr: &mut Sink,
    ) -> Result<(Self, Vec<String>), CliError> {
        let Some(query) = args.query() else {
            // `clap` requires a station or a trip ID.
            let notes = config.notes().to_vec();
            return Ok((Pick::ByTrip(args.trip.clone().unwrap_or_default()), notes));
        };
        let filters = Filters {
            lines: args.lines.clone(),
            direction: args.direction.clone(),
        };
        // A favorite's name in the example command is quoted for the shell as one
        // word where it isn't a plain word; a station's words each.
        let typed_query = if config.is_favorite(&query) {
            shell_word(&query)
        } else {
            shell_words(&query)
        };
        let target = find_target(
            &query,
            &filters,
            Walk::Unused,
            config,
            StationBy::WordsAndLines,
            stderr,
        )?;
        let [stop] = target.stops.as_slice() else {
            return Err(several_stations(&query, &target.stops));
        };
        // The direction as typed, or as the favorite saves it.
        let typed = match &args.direction {
            Some(given) => given.direction.map(|_| given.typed.clone()),
            None => stop.direction.map(|way| word(way).to_owned()),
        };
        let pick = pick_at(
            &typed_query,
            stop.station,
            &stop.lines,
            stop.direction,
            typed.as_deref(),
            args.next,
        )?;
        Ok((pick, target.notes))
    }

    /// The station the train is picked at, if it is.
    fn station(&self) -> Option<&'static Complex> {
        match self {
            Pick::AtStation { station, .. } => Some(station),
            Pick::ByTrip(_) => None,
        }
    }

    /// The trip ID of the train picked, in `feeds` at `now`.
    ///
    /// At a station, the trains are those due there on the line and in the direction
    /// within [`NEXT_HORIZON`], soonest first, as the board would list them, but a trip
    /// the feeds list twice counts once, and a train that has already left the station
    /// doesn't count ([`trips_at`]): the board lists it for [`GRACE`] after it was due,
    /// as it could still be there. One that's standing there does.
    ///
    /// # Errors
    ///
    /// [`CliError::LineEndsThere`] if there are none because they end at the station,
    /// [`CliError::NoTrainToFollow`] if there aren't as many trains as `next` asks
    /// for, and [`CliError::NoTripId`] if the one picked has no trip ID.
    fn trip_id(&self, feeds: &FeedSet, now: Timestamp) -> Result<String, CliError> {
        let (station, line, direction, next) = match self {
            Pick::ByTrip(trip_id) => return Ok(trip_id.clone()),
            Pick::AtStation {
                station,
                line,
                direction,
                next,
            } => (station, line, *direction, *next),
        };
        let platforms: Vec<&str> = station.stop_ids().collect();
        let filter = Filter {
            lines: vec![line.clone()],
            direction: Some(direction),
        };
        let coming = trips_at(feeds, &platforms, now);
        let mut seen = HashSet::new();
        let trains: Vec<_> = upcoming(feeds.messages(), &platforms, now, NEXT_HORIZON, &filter)
            .into_iter()
            .filter(|train| {
                train
                    .trip_id
                    .as_ref()
                    .is_none_or(|trip_id| coming.contains(trip_id) && seen.insert(trip_id.clone()))
            })
            .collect();
        let index = usize::try_from(next.saturating_sub(1)).unwrap_or(usize::MAX);
        let Some(train) = trains.get(index) else {
            let end = trains
                .is_empty()
                .then(|| line_end(feeds, station, line, direction, now))
                .flatten();
            if let Some(end) = end {
                return Err(CliError::LineEndsThere(Box::new(end)));
            }
            let label = directions(station, Some(line))
                .into_iter()
                .find(|(way, _)| *way == direction)
                .map_or_else(|| unlabeled(direction).to_owned(), |(_, label)| label);
            let arrow = match direction {
                Direction::North => '↑',
                Direction::South => '↓',
            };
            return Err(CliError::NoTrainToFollow(Box::new(NoTrain {
                station: stop_name(station, std::slice::from_ref(line)).to_owned(),
                line: line.clone(),
                direction: format!("{arrow} {label}"),
                found: trains.len(),
                next,
                stopping: if station.has_route(line_route(line)) {
                    Vec::new()
                } else {
                    station.routes.clone()
                },
                failures: failures(&feeds.failures),
            })));
        };
        train.trip_id.clone().ok_or(CliError::NoTripId)
    }
}

/// The IDs of the trips in `feeds` at `now` whose trains have still to leave one of
/// `platforms`, by where they are rather than by their times: those that [`trip_stops`]
/// would give with a stop there among the [stops ahead](Trip::stops), which leave out
/// those a train has passed though its trip still lists them. In the 24-hour recording,
/// 1.6% of the next trains on the A, C and E had.
///
/// All of them at once, since looking a trip up reads its whole feed, and an untrusted
/// one can list any number of trips due at the station.
fn trips_at(feeds: &FeedSet, platforms: &[&str], now: Timestamp) -> HashSet<String> {
    let mut found = HashSet::new();
    let mut coming = HashSet::new();
    for trip in feeds.messages().flat_map(|feed| feed_trips(feed, now)) {
        // The first feed that has a trip counts.
        if found.insert(trip.trip_id.clone())
            && trip
                .stops
                .iter()
                .any(|stop| platforms.contains(&stop.platform()))
        {
            coming.insert(trip.trip_id);
        }
    }
    coming
}

/// The end of `line` at `station`, if that's why no train on it leaves there going
/// `direction`: every trip on it that `feeds` list calling there, going that way, ends
/// there, or if they list none, the platform signs have no word for that way, though the
/// line stops there. The signs alone wouldn't do: the 6 ends at Brooklyn Bridge, where
/// the 4 goes on under the same ones, and a line can end short, at night or for work.
///
/// The earlier stop suggested is where the next train to get there, at `now`, stops
/// before it.
fn line_end(
    feeds: &FeedSet,
    station: &'static Complex,
    line: &str,
    direction: Direction,
    now: Timestamp,
) -> Option<LineEnd> {
    let platforms: Vec<&str> = station.stop_ids().collect();
    let mut calling = HashSet::new();
    let mut ends = false;
    for trip in feeds
        .messages()
        .flat_map(|feed| &feed.entity)
        .filter_map(|entity| entity.trip_update.as_ref())
        .filter(|trip| {
            feed_route(trip.trip.route_id.as_deref().unwrap_or(""))
                .is_some_and(|(route, express)| line_matches(line, route, express))
        })
    {
        let stops = &trip.stop_time_update;
        let Some(index) = stops.iter().position(|stop| {
            directed_stop(stop.stop_id.as_deref().unwrap_or(""))
                .is_some_and(|(platform, way)| way == direction && platforms.contains(&platform))
        }) else {
            continue;
        };
        // At night, the L lists its last stop, 8 Av, first, without a time, so 6 Av
        // looks like the last. Such a trip doesn't say where it ends.
        if is_timed(&stops[index]) {
            if index + 1 < stops.len() {
                return None;
            }
            ends |= stops.iter().all(is_timed);
        }
        calling.extend(trip.trip.trip_id.as_deref());
    }
    let has_sign = leaves(station, line).contains(&direction);
    if !ends && has_sign {
        return None;
    }
    let earlier = feeds
        .messages()
        .flat_map(|feed| feed_trips(feed, now))
        .filter(|trip| calling.contains(trip.trip_id.as_str()))
        .filter_map(|trip| match trip.stops.as_slice() {
            [.., before, _] => Some(before.clone()),
            _ => None,
        })
        // As the trains picked at a station are.
        .filter(|stop| (-GRACE..=NEXT_HORIZON).contains(&stop.time.duration_since(now)))
        .min_by_key(|stop| stop.time)
        .and_then(|stop| {
            let at = station_by_stop_id(stop.platform())?;
            let command = command_at(at, stop.platform(), line, direction);
            Some((stop.name.to_owned(), command))
        });
    Some(LineEnd {
        station: stop_name(station, &[line.to_owned()]).to_owned(),
        line: line.to_owned(),
        direction,
        others_go_on: has_sign,
        earlier,
    })
}

/// Whether a trip's list has a time for `stop`.
fn is_timed(stop: &StopTimeUpdate) -> bool {
    [stop.arrival, stop.departure]
        .into_iter()
        .flatten()
        .any(|event| event.time.is_some())
}

/// The platform and direction of a stop ID as a feed gives it: `635N` is platform 635,
/// northbound.
fn directed_stop(stop_id: &str) -> Option<(&str, Direction)> {
    if let Some(platform) = stop_id.strip_suffix('N') {
        return Some((platform, Direction::North));
    }
    let platform = stop_id.strip_suffix('S')?;
    Some((platform, Direction::South))
}

/// The train at `station`, typed as `query`, as a command line would give it, on the
/// line of those `given` (with `-l`, or saved with a favorite), or the station's only
/// one, going `direction` (`typed` so), or the station's only way: the `next`th due
/// there.
///
/// # Errors
///
/// [`CliError::PickOneTrain`] if that doesn't settle one line and one direction.
fn pick_at(
    query: &str,
    station: &'static Complex,
    given: &[String],
    direction: Option<Direction>,
    typed: Option<&str>,
    next: u32,
) -> Result<Pick, CliError> {
    let line = match given {
        [line] => Some(line.clone()),
        [] if station.routes.len() == 1 => Some(station.routes[0].clone()),
        _ => None,
    };
    let directions = directions(station, line.as_deref());
    let settled = match (direction, directions.as_slice()) {
        (Some(direction), _) => Some(direction),
        (None, [(direction, _)]) => Some(*direction),
        (None, _) => None,
    };
    match (line, settled) {
        (Some(line), Some(direction)) => Ok(Pick::AtStation {
            station,
            line,
            direction,
            next,
        }),
        (line, settled) => {
            let none_stops = !given.is_empty() && !any_stops_at(given, station);
            let not_stopping = none_stops.then(|| NotStopping {
                lines: given.to_vec(),
                example: example(query, station, &[], direction, typed),
            });
            // Lines without a sign there leave the way the others do.
            let directions = if none_stops {
                self::directions(station, None)
            } else {
                directions
            };
            Err(CliError::PickOneTrain(Box::new(TrainChoices {
                station: stop_name(station, given).to_owned(),
                lines: station.routes.clone(),
                line_settled: line.is_some(),
                several_lines: given.len() > 1,
                direction_settled: settled.is_some(),
                example: example(query, station, given, direction, typed),
                impossible_direction: direction
                    .filter(|way| {
                        !candidate_lines(station, given)
                            .iter()
                            .any(|line| leaves(station, line).contains(way))
                    })
                    .map(|way| word(way).to_owned()),
                not_stopping,
                directions,
            })))
        }
    }
}

/// What `station` is called where `lines` stop: the name of their platforms there, or the
/// whole station's if those have several names, or none of `lines` stops there. A station
/// can join platforms of different names, and a rider who asks for the 6 at Brooklyn
/// Bridge wouldn't know the J's Chambers St.
fn stop_name<'a>(station: &'a Complex, lines: &[String]) -> &'a str {
    let mut names = station
        .platforms
        .iter()
        .filter(|platform| {
            lines.iter().any(|line| {
                platform
                    .routes
                    .iter()
                    .any(|route| route == line_route(line))
            })
        })
        .map(|platform| platform.name.as_str());
    match names.next() {
        Some(first) if names.all(|name| name == first) => first,
        _ => &station.name,
    }
}

/// How `-d` names `direction`: `up` or `down`.
fn word(direction: Direction) -> &'static str {
    match direction {
        Direction::North => "up",
        Direction::South => "down",
    }
}

/// The error for `subway follow` with a favorite of several `stops`, typed as `query`:
/// it lists them, with a command that picks a train at the first, by its stop ID, with
/// its saved direction and those of its saved lines that stop there.
fn several_stations(query: &str, stops: &[Stop]) -> CliError {
    let stations = stops
        .iter()
        .map(|stop| {
            let name = stop.station.name.clone();
            if stop.lines.is_empty() {
                name
            } else {
                format!("{name} ({})", stop.lines.join(" "))
            }
        })
        .collect();
    let example = stops.first().map_or_else(String::new, |first| {
        let station = first.station;
        let stop_id = station.first_stop_id();
        let typed = first.direction.map(word);
        // Its saved lines that stop there; one that doesn't would follow no train.
        let lines: Vec<String> = first
            .lines
            .iter()
            .filter(|line| station.routes.iter().any(|route| route == line_route(line)))
            .cloned()
            .collect();
        match pick_at(stop_id, station, &lines, first.direction, typed, 1) {
            Ok(Pick::AtStation {
                line, direction, ..
            }) => command_at(station, stop_id, &line, direction),
            Err(CliError::PickOneTrain(choices)) => choices.example,
            Ok(Pick::ByTrip(_)) | Err(_) => format!("subway follow {stop_id}"),
        }
    });
    CliError::FavoriteOfSeveralStations {
        name: query.to_lowercase(),
        stations,
        example,
    }
}

/// The command that picks the next train on `line`, going `direction`, at the stop
/// `stop_id` of `station`, with only the options the station doesn't settle.
fn command_at(station: &Complex, stop_id: &str, line: &str, direction: Direction) -> String {
    let mut command = format!("subway follow {stop_id}");
    if station.routes != [line] {
        command.push_str(" -l ");
        command.push_str(line);
    }
    if directions(station, Some(line)).len() != 1 {
        command.push_str(" -d ");
        command.push_str(word(direction));
    }
    command
}

/// A command that picks a train at `station`, typed as `query`, for the message that
/// the options don't pick one ([`TrainChoices::example`]): with the rider's first line of
/// those `given`, or else the station's first, preferring one that leaves in the
/// direction given, if any, then that direction if the line leaves that way, or else
/// the line's first there. Each only
/// if the station doesn't settle it, so the command picks a train on a line that stops
/// there, in a direction it leaves in; but the line also if one was given with a name, as
/// it can be what picks the station: `bergen st` alone is two.
fn example(
    query: &str,
    station: &Complex,
    given: &[String],
    direction: Option<Direction>,
    typed: Option<&str>,
) -> String {
    let lines = candidate_lines(station, given);
    let leaves = |line: &str| leaves(station, line);
    let line = lines
        .iter()
        .find(|line| direction.is_none_or(|way| leaves(line).contains(&way)))
        .or(lines.first())
        .map_or("L", String::as_str);
    let by_line = !given.is_empty() && station_by_stop_id(query).is_none();
    let mut example = format!("subway follow {query}");
    if station.routes.len() != 1 || by_line {
        example.push_str(" -l ");
        example.push_str(line);
    }
    let ways = leaves(line);
    // The direction as typed, if the line leaves that way: not, say, up at a terminal
    // where every line ends.
    let typed = typed.filter(|_| direction.is_some_and(|way| ways.contains(&way)));
    let way = match (typed, ways.as_slice()) {
        (Some(typed), _) => Some(typed),
        (None, [_]) => None,
        (None, [Direction::South, ..]) => Some("down"),
        (None, _) => Some("up"),
    };
    if let Some(way) = way {
        example.push_str(" -d ");
        example.push_str(way);
    }
    example
}

/// The lines an example may pick a train on at `station`, of those `given` with `-l`:
/// those that stop there, or else all those given, or without any, the station's.
fn candidate_lines(station: &Complex, given: &[String]) -> Vec<String> {
    let stopping: Vec<String> = given
        .iter()
        .filter(|line| station.routes.iter().any(|route| route == line_route(line)))
        .cloned()
        .collect();
    match (stopping.is_empty(), given.is_empty()) {
        (false, _) => stopping,
        (true, false) => given.to_vec(),
        (true, true) => station.routes.clone(),
    }
}

/// The directions trains on `line` leave `station` in ([`directions`]).
fn leaves(station: &Complex, line: &str) -> Vec<Direction> {
    directions(station, Some(line))
        .into_iter()
        .map(|(way, _)| way)
        .collect()
}

/// The directions trains on `line`, or on any line, leave `station` in, north before
/// south, each with its platform signs' labels, each once, joined by ` · `, as a
/// board's headings say them. Only platforms serving the line's route count. A
/// direction whose platforms have no label, a terminal's onward side, is left out;
/// if both are, as for a line that doesn't stop at the station, both are listed, as
/// "Northbound" and "Southbound".
fn directions(station: &Complex, line: Option<&str>) -> Vec<(Direction, String)> {
    let route = line.map(line_route);
    let platforms: Vec<_> = station
        .platforms
        .iter()
        .filter(|platform| route.is_none_or(|route| platform.routes.iter().any(|r| r == route)))
        .collect();
    let labeled: Vec<(Direction, String)> = [Direction::North, Direction::South]
        .into_iter()
        .filter_map(|direction| {
            let mut labels: Vec<&str> = Vec::new();
            for platform in &platforms {
                let label = platform.label(direction);
                if !label.is_empty() && !labels.contains(&label) {
                    labels.push(label);
                }
            }
            (!labels.is_empty()).then(|| (direction, labels.join(" · ")))
        })
        .collect();
    if labeled.is_empty() {
        [Direction::North, Direction::South]
            .into_iter()
            .map(|direction| (direction, unlabeled(direction).to_owned()))
            .collect()
    } else {
        labeled
    }
}

/// What a direction is called where the platform signs say nothing.
fn unlabeled(direction: Direction) -> &'static str {
    match direction {
        Direction::North => "Northbound",
        Direction::South => "Southbound",
    }
}

/// The train being followed, and the data it's shown from, kept from one refresh to
/// the next in watch mode.
#[derive(Debug, Clone, PartialEq)]
struct Session {
    /// The station the train was picked at, if it was.
    station: Option<&'static Complex>,
    /// The trip, and what became of it.
    followed: Followed,
    /// The feed the trip is in: on each refresh, it's looked for there, and so are
    /// trips that continue it.
    source: &'static FeedSource,
    /// What that feed said, the last time it loaded: how old the data on the train is.
    feed: FeedMessage,
    /// The trip feeds that couldn't be loaded on the latest refresh.
    failed: Vec<(&'static FeedSource, FetchError)>,
    /// In watch mode, when no feed loaded on the latest refresh, so the trip is as the
    /// last feeds that did have it: the seconds until the next try.
    retrying_every: Option<u64>,
    /// The service alerts as of the latest refresh, for every line, or why there are
    /// none; `None` if they aren't shown.
    alerts: Option<Result<Vec<Alert>, FetchError>>,
    /// The notes written to stderr, such as about the config file's settings, for the
    /// JSON.
    notes: Vec<String>,
}

impl Session {
    /// Picks the train as `pick` says in the feeds just `fetched`, at `now`, without
    /// alerts or notes.
    ///
    /// # Errors
    ///
    /// [`CliError::FeedsUnavailable`] if no feed loaded, [`Pick::trip_id`]'s errors,
    /// and [`CliError::TripNotFound`] if no feed has the trip.
    fn start(pick: &Pick, mut fetched: FeedSet, now: Timestamp) -> Result<Self, CliError> {
        if fetched.all_failed() {
            return Err(CliError::FeedsUnavailable(fetched.failures));
        }
        let trip_id = pick.trip_id(&fetched, now)?;
        let Some((index, trip)) = trip_stops(fetched.messages(), &trip_id, now) else {
            return Err(CliError::TripNotFound {
                trip_id,
                failures: failures(&fetched.failures),
            });
        };
        let feed = fetched.feeds.swap_remove(index);
        Ok(Session {
            station: pick.station(),
            followed: Followed::found(trip, &feed.message, now),
            source: feed.source,
            feed: feed.message,
            failed: fetched.failures,
            retrying_every: None,
            alerts: None,
            notes: Vec::new(),
        })
    }

    /// Follows the trip into the feeds just `fetched`, at `now` ([`Followed::next`]):
    /// in its feed, if that loaded and still has it; otherwise in any other feed that
    /// does, which it's then followed in, as a train can move to another route's feed;
    /// otherwise in its feed, if that loaded, where something may have taken over. If
    /// no feed loaded, the trip stays as it was, from the last feeds that loaded, and
    /// the view says it's retrying every `interval`.
    fn refresh(&mut self, fetched: FeedSet, now: Timestamp, interval: Duration) {
        if fetched.all_failed() {
            self.failed = fetched.failures;
            self.retrying_every = Some(interval.as_secs());
            return;
        }
        self.retrying_every = None;
        self.failed.clone_from(&fetched.failures);
        let trip_id = self.followed.trip.trip_id.as_str();
        let own = fetched.feeds.iter().find(|feed| feed.source == self.source);
        let has = |feed: &&Feed| trip_stops([&feed.message], trip_id, now).is_some();
        let elsewhere = fetched
            .feeds
            .iter()
            .filter(|feed| feed.source != self.source)
            .find(has);
        match (own, elsewhere) {
            (Some(own), _) if has(&own) => self.followed = self.followed.next(&own.message, now),
            (_, Some(other)) if !self.followed.is_over() => {
                self.followed = self.followed.next(&other.message, now);
                self.source = other.source;
            }
            (Some(own), _) => self.followed = self.followed.next(&own.message, now),
            (None, _) => {}
        }
        if let Some(feed) = fetched
            .feeds
            .into_iter()
            .find(|feed| feed.source == self.source)
        {
            self.feed = feed.message;
        }
    }

    /// What couldn't be loaded on the latest refresh, as the view warns about it: the
    /// feed the train is in, if that's one of them, and the alerts, if there are none to
    /// show. The other feeds say nothing about this train, so they're left to the JSON,
    /// which names every one that failed. When no feed could be reached, the view warns
    /// about that instead of the train's.
    fn warnings(&self) -> Vec<String> {
        let own: Vec<_> = self
            .failed
            .iter()
            .filter(|(source, _)| self.retrying_every.is_none() && *source == self.source)
            .cloned()
            .collect();
        let mut warnings = failures(&own);
        if let Some(Err(error)) = &self.alerts {
            warnings.push(format!("service alerts ({error})"));
        }
        warnings
    }

    /// Gives `show` the view of the train at `now`, with the alerts that concern it, if
    /// they're shown and loaded, and with stops folded.
    fn view<T>(&self, now: Timestamp, show: impl FnOnce(&TripView) -> T) -> T {
        let relevant = match &self.alerts {
            Some(Ok(alerts)) => Some(train_alerts(&self.followed, alerts, now)),
            Some(Err(_)) | None => None,
        };
        show(&TripView {
            followed: &self.followed,
            now,
            station: self.station,
            stale_minutes: stale_minutes([&self.feed], now),
            retrying_every: self.retrying_every,
            failures: &self.warnings(),
            alerts: relevant.as_ref(),
            hint: &alerts_command(&self.followed.trip),
            all_stops: false,
        })
    }

    /// The train at `now`, laid out `width` columns wide, with every stop if `all_stops`
    /// (`--all-stops`). It's for the text only: the JSON has every stop anyway.
    fn draw(&self, now: Timestamp, width: usize, all_stops: bool) -> Vec<Text> {
        self.view(now, |view| TripView { all_stops, ..*view }.draw(width))
    }

    /// The train at `now` as a line of JSON, with everything that failed to load on the
    /// latest refresh.
    fn json(&self, now: Timestamp) -> io::Result<Vec<u8>> {
        let mut failed: Vec<FailedFeed> = self
            .failed
            .iter()
            .map(|(source, error)| FailedFeed::trip_feed(source, error))
            .collect();
        if let Some(Err(error)) = &self.alerts {
            failed.push(FailedFeed::alerts(error));
        }
        self.view(now, |view| {
            json::line(&json::Follow::new(view, &failed, &self.notes))
        })
    }
}

/// Those of `alerts` that concern the train `followed` at `now`
/// ([`relevant_to_train`]): on its route, in its direction, at the stops ahead of it or
/// those it skips.
fn train_alerts<'a>(followed: &Followed, alerts: &'a [Alert], now: Timestamp) -> Relevant<'a> {
    let trip = &followed.trip;
    let ahead: Vec<&str> = trip.stops.iter().map(TripStop::platform).collect();
    let passed: Vec<&str> = followed.passed.iter().map(PassedStop::platform).collect();
    relevant_to_train(alerts, now, &trip.route, trip.direction, &ahead, &passed)
}

/// The command that lists every alert for `trip`'s line and direction, for the count of
/// those not shown ([`TripView::hint`]): `subway alerts -l F -d down`. Empty if the
/// feed's route isn't a line `-l` takes, as no command lists them then.
fn alerts_command(trip: &Trip) -> String {
    if !is_line(&trip.route) {
        return String::new();
    }
    let mut command = format!("subway alerts -l {}", trip.route);
    if let Some(direction) = trip.direction {
        command.push_str(" -d ");
        command.push_str(word(direction));
    }
    command
}

/// Each of the feeds that `failed`, as what it carries and why, as
/// [`TripView::failures`] lists them: "L (timed out)" (ARR-2).
fn failures(failed: &[(&'static FeedSource, FetchError)]) -> Vec<String> {
    failed
        .iter()
        .map(|(source, error)| format!("{} ({error})", source.lines))
        .collect()
}

#[cfg(test)]
mod tests {
    use clap::Parser as _;
    use prost::Message as _;

    use super::*;
    use crate::cli::{Cli, Command};
    use crate::feeds::FEEDS;
    use crate::gtfs_rt::{FeedEntity, FeedHeader, StopTimeEvent, TripDescriptor, TripUpdate};
    use crate::stations::complex_for_stop;
    use crate::trips::Status;

    /// The arguments of `subway follow` with `words`.
    fn args(words: &[&str]) -> FollowArgs {
        let cli = Cli::parse_from([&["subway", "follow"], words].concat());
        match cli.command {
            Command::Follow(args) => args,
            other => panic!("not follow: {other:?}"),
        }
    }

    /// What `subway follow` with `words` picks.
    fn pick(words: &[&str]) -> Result<Pick, CliError> {
        let mut stderr = Vec::new();
        let mut sink = Sink::new(&mut stderr, crate::render::ColorMode::Off, 80);
        Pick::new(&args(words), UserConfig::default(), &mut sink).map(|(pick, _)| pick)
    }

    /// At a station, `-l` and `-d` pick the line and direction, and `--next` the train;
    /// a trip ID is taken as it is.
    #[test]
    fn picks() {
        let union_sq = complex_for_stop("635").unwrap();
        assert_eq!(
            pick(&["union", "sq", "-l", "l", "-d", "S", "--next", "2"]).unwrap(),
            Pick::AtStation {
                station: union_sq,
                line: "L".to_owned(),
                direction: Direction::South,
                next: 2,
            }
        );
        assert_eq!(
            pick(&["--trip", "066150_L..S"]).unwrap(),
            Pick::ByTrip("066150_L..S".to_owned())
        );
    }

    /// The station settles what it has only one of: Bedford Av's line, the L, and the
    /// direction at a terminal, Canarsie-Rockaway Pkwy, where trains leave one way.
    #[test]
    fn the_station_settles_what_it_can() {
        assert_eq!(
            pick(&["bedford", "av", "-d", "up"]).unwrap(),
            Pick::AtStation {
                station: complex_for_stop("L08").unwrap(),
                line: "L".to_owned(),
                direction: Direction::North,
                next: 1,
            }
        );
        assert_eq!(
            pick(&["L29"]).unwrap(),
            Pick::AtStation {
                station: complex_for_stop("L29").unwrap(),
                line: "L".to_owned(),
                direction: Direction::North,
                next: 1,
            }
        );
    }

    /// Without one line and one direction, it's a usage error that lists the
    /// station's lines and directions, with what's settled or given; `-d both` and
    /// several lines settle nothing.
    #[test]
    fn several_lines_or_directions() {
        let error = |words: &[&str]| match pick(words) {
            Err(error @ CliError::PickOneTrain(_)) => {
                assert_eq!(error.exit_code(), 2);
                error
            }
            other => panic!("{words:?}: {other:?}"),
        };
        let choices = |words: &[&str]| match error(words) {
            CliError::PickOneTrain(choices) => *choices,
            _ => unreachable!(),
        };
        let TrainChoices {
            station,
            lines,
            directions,
            line_settled,
            several_lines,
            direction_settled,
            example,
            impossible_direction,
            not_stopping,
        } = choices(&["union", "sq"]);
        assert_eq!(impossible_direction, None);
        assert_eq!(not_stopping, None);
        assert_eq!(station, "14 St-Union Sq");
        assert_eq!(lines, ["N", "Q", "R", "W", "L", "4", "5", "6"]);
        assert_eq!(
            directions,
            [
                (
                    Direction::North,
                    "Uptown & Queens · 8 Av · Uptown & The Bronx".to_owned()
                ),
                (
                    Direction::South,
                    "Downtown & Brooklyn · Brooklyn".to_owned()
                ),
            ]
        );
        assert_eq!(
            (line_settled, several_lines, direction_settled),
            (false, false, false)
        );
        assert_eq!(example, "subway follow union sq -l N -d up");

        let choices_l = choices(&["union", "sq", "-l", "L", "-d", "both"]);
        assert_eq!(
            choices_l.directions,
            [
                (Direction::North, "8 Av".to_owned()),
                (Direction::South, "Brooklyn".to_owned()),
            ]
        );
        assert!(choices_l.line_settled && !choices_l.direction_settled);
        assert_eq!(choices_l.example, "subway follow union sq -l L -d up");

        // Several lines given: the first of them that stops there, with the direction
        // as typed.
        let several = choices(&["union", "sq", "-l", "G,6,L", "-d", "Up"]);
        assert!(several.several_lines && !several.line_settled && several.direction_settled);
        assert_eq!(several.example, "subway follow union sq -l 6 -d Up");
        let message = error(&["union", "sq", "-l", "L,6", "-d", "down"]).message();
        assert!(
            message[0].plain().ends_with(
                "has several lines; pick one line with -l, as in `subway follow union sq -l L \
                 -d down`."
            ),
            "{:?}",
            message[0].plain()
        );

        let message: Vec<String> = error(&["bedford av"])
            .message()
            .iter()
            .map(Text::plain)
            .collect();
        assert_eq!(
            message,
            [
                "Bedford Av has trains both ways; pick the train to follow with -d, as in \
                 `subway follow bedford av -d up`.",
                "  Lines: L",
                "  Directions: up (↑ Manhattan), down (↓ Canarsie - Rockaway Parkway)",
            ]
        );
    }

    /// A line that doesn't stop at the station has no platform labels there, so both
    /// directions are listed by their railroad names; given both, it's a pick, for a
    /// train rerouted through the station.
    #[test]
    fn a_line_that_doesnt_stop_there() {
        let bedford = complex_for_stop("L08").unwrap();
        assert_eq!(
            directions(bedford, Some("G")),
            [
                (Direction::North, "Northbound".to_owned()),
                (Direction::South, "Southbound".to_owned()),
            ]
        );
        assert!(matches!(
            pick(&["bedford av", "-l", "G", "-d", "down"]),
            Ok(Pick::AtStation { line, direction: Direction::South, .. }) if line == "G"
        ));
    }

    /// The station that `words` pick a train at, by its first stop ID.
    fn picked_at(words: &[&str]) -> &'static str {
        match pick(words) {
            Ok(Pick::AtStation { station, .. }) => station.first_stop_id(),
            other => panic!("{words:?}: {other:?}"),
        }
    }

    /// The first line of the message for `words`, which don't pick a train.
    fn first_line(words: &[&str]) -> String {
        match pick(words) {
            Err(error) => error.message()[0].plain(),
            other => panic!("{words:?}: {other:?}"),
        }
    }

    /// The message for the train that `words` pick, in feeds without any.
    fn no_train(words: &[&str]) -> String {
        let feeds = FeedSet::from_responses([]);
        let now = Timestamp::from_second(0).unwrap();
        match pick(words).unwrap().trip_id(&feeds, now) {
            Err(error) => error.message()[0].plain(),
            Ok(trip_id) => panic!("{words:?}: {trip_id}"),
        }
    }

    /// The line given tells which station of a name is meant, even where the name is all
    /// of another's and only a part of its own; so do several lines, together. A station
    /// the line stops at stays as the words alone have it, and a stop ID always means its
    /// station.
    #[test]
    fn the_line_picks_the_station() {
        for (words, stop_id) in [
            (["Bergen St", "-l", "F"], "F20"),
            (["bergen st", "-l", "FX"], "F20"),
            (["bergen st", "-l", "3"], "236"),
            (["Atlantic Av", "-l", "L"], "L24"),
            (["Atlantic Av", "-l", "Q"], "R31"),
            (["Atlantic Av", "-l", "4"], "R31"),
            (["86 st", "-l", "q"], "Q04"),
            (["110 st", "-l", "B"], "A17"),
            (["broadway", "-l", "J"], "J27"),
            (["L24", "-l", "Q"], "L24"),
            (["125", "-l", "4"], "A24"),
        ] {
            let words = [&words[..], &["-d", "up"]].concat();
            assert_eq!(picked_at(&words), stop_id, "{words:?}");
        }
        assert_eq!(
            first_line(&["atlantic av", "-l", "Q,R", "-d", "up"]),
            "Atlantic Av-Barclays Ctr has several lines; pick one line with -l, as in \
             `subway follow atlantic av -l Q -d up`."
        );
        // The example keeps the line, without which it'd be another station, or none.
        assert_eq!(
            first_line(&["86 st", "-l", "R"]),
            "86 St has trains both ways; pick the train to follow with -d, as in `subway \
             follow 86 st -l R -d up`."
        );
    }

    /// Where the line stops at several stations of a name, the question lists only
    /// those; where it stops at none, all of them, and the messages say so, rather than
    /// ask for the line or say only that no train is due.
    #[test]
    fn a_line_that_stops_at_several_stations_or_none() {
        let listed = |words: &[&str]| -> Vec<&str> {
            match pick(words) {
                Err(CliError::AmbiguousStation { stations, .. }) => stations
                    .iter()
                    .map(|station| station.first_stop_id())
                    .collect(),
                other => panic!("{words:?}: {other:?}"),
            }
        };
        assert_eq!(listed(&["bay pkwy"]), ["B21", "N07", "F32"]);
        assert_eq!(listed(&["bay pkwy", "-l", "N,D"]), ["B21", "N07"]);
        assert_eq!(
            first_line(&["bay pkwy", "-l", "N,D"]),
            "bay pkwy matches several stations on the N and D:"
        );
        assert_eq!(listed(&["bay pkwy", "-l", "7"]), ["B21", "N07", "F32"]);
        assert_eq!(
            first_line(&["bay pkwy", "-l", "7"]),
            "bay pkwy matches several stations, and the 7 doesn't normally stop at any of \
             them:"
        );
        // Court Sq-23 St, where the G stops, has the words of `court st`, but not as a
        // name.
        assert_eq!(
            first_line(&["court st", "-l", "G"]),
            "The G doesn't normally stop at Borough Hall; the R 2 3 4 5 do, as in `subway \
             follow court st -l R -d up`. If the G stops there now, at night or rerouted, \
             pick the train to follow with -d, as in `subway follow court st -l G -d up`."
        );
        assert_eq!(
            first_line(&["bedford av", "-l", "G,7", "-d", "up"]),
            "The G and 7 don't normally stop at Bedford Av; the L does, as in `subway follow \
             bedford av -d up`. If the G or 7 stops there now, at night or rerouted, pick one line \
             with -l, as in `subway follow bedford av -l G -d up`."
        );
        assert_eq!(
            no_train(&["bedford av", "-l", "G", "-d", "up"]),
            "The G doesn't normally stop at Bedford Av; the L does. The MTA's data lists no G \
             train going ↑ Northbound due at Bedford Av in the next 3 hours."
        );
        assert_eq!(
            no_train(&["bedford av", "-l", "L", "-d", "up"]),
            "The MTA's data lists no L train going ↑ Manhattan due at Bedford Av in the next \
             3 hours. The MTA may list one later."
        );
    }

    /// The messages name the stop as the lines' own platform does, where the station joins
    /// platforms of several names: the 6's is Brooklyn Bridge-City Hall, not the J's
    /// Chambers St. Lines at both, or no line, have the whole station's name.
    #[test]
    fn stops_have_their_lines_names() {
        let name = |lines: &[&str]| {
            let lines: Vec<String> = lines.iter().map(|&line| line.to_owned()).collect();
            stop_name(complex_for_stop("640").unwrap(), &lines)
        };
        assert_eq!(name(&["6"]), "Brooklyn Bridge-City Hall");
        assert_eq!(name(&["6X", "4"]), "Brooklyn Bridge-City Hall");
        assert_eq!(name(&["J"]), "Chambers St");
        assert_eq!(name(&["J", "6"]), "Chambers St");
        assert_eq!(name(&["G"]), "Chambers St");
        assert_eq!(name(&[]), "Chambers St");
        // Court Sq, but the E's platform, the first listed, is Court Sq-23 St.
        let court_sq = complex_for_stop("719").unwrap();
        let [e, g] = ["E", "G"].map(str::to_owned);
        assert_eq!(
            stop_name(court_sq, std::slice::from_ref(&e)),
            "Court Sq-23 St"
        );
        assert_eq!(stop_name(court_sq, &[e, g]), "Court Sq");
        assert!(
            first_line(&["brooklyn bridge", "-l", "6"])
                .starts_with("Brooklyn Bridge-City Hall has trains both ways;")
        );
        assert_eq!(
            no_train(&["brooklyn bridge", "-l", "6", "-d", "up"]),
            "The MTA's data lists no 6 train going ↑ Uptown & The Bronx due at Brooklyn \
             Bridge-City Hall in the next 3 hours. The MTA may list one later."
        );
    }

    /// A line that doesn't stop at a station is said not to before a direction is asked
    /// for, with the lines that do, and the directions their trains leave in. The example
    /// on one of those picks a train on it at the same station, at every station, by its
    /// name or stop ID.
    #[test]
    fn a_line_that_doesnt_stop_there_comes_first() {
        let message: Vec<String> = match pick(&["bedford av", "-l", "F"]) {
            Err(error) => error.message().iter().map(Text::plain).collect(),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            message,
            [
                "The F doesn't normally stop at Bedford Av; the L does, as in `subway follow \
                 bedford av -d up`. If the F stops there now, at night or rerouted, pick the \
                 train to follow with -d, as in `subway follow bedford av -l F -d up`.",
                "  Lines: L",
                "  Directions: up (↑ Manhattan), down (↓ Canarsie - Rockaway Parkway)",
            ]
        );
        let mut checked = 0;
        for station in crate::stations::complexes() {
            let line = ["SIR", "G"]
                .into_iter()
                .find(|&line| !station.has_route(line))
                .unwrap();
            for query in [station.first_stop_id(), &station.name.to_lowercase()] {
                let mut words: Vec<&str> = query.split(' ').collect();
                words.extend(["-l", line]);
                // A name can mean other stations too, or one the line stops at.
                let Err(CliError::PickOneTrain(choices)) = pick(&words) else {
                    continue;
                };
                let Some(NotStopping { example, .. }) = choices.not_stopping else {
                    continue;
                };
                let example: Vec<&str> = example.split(' ').skip(2).collect();
                match pick(&example) {
                    Ok(Pick::AtStation {
                        station: at, line, ..
                    }) => {
                        assert_eq!(at.name, choices.station, "{words:?} → {example:?}");
                        assert!(at.has_route(&line), "{words:?} → {example:?}");
                    }
                    other => panic!("{words:?} → {example:?}: {other:?}"),
                }
                checked += 1;
            }
        }
        assert!(checked > 700, "{checked}");
    }

    /// At 8 Av, where the L starts, the L leaves one way only, so the example picks
    /// no direction for it; and with `-d up`, the example takes a line that leaves
    /// that way.
    #[test]
    fn examples_at_a_terminal() {
        let example = |words: &[&str]| match pick(words) {
            Err(CliError::PickOneTrain(choices)) => choices.example,
            other => panic!("{words:?}: {other:?}"),
        };
        let first = complex_for_stop("L01").unwrap().routes[0].clone();
        let plain = example(&["L01"]);
        assert!(
            plain.starts_with(&format!("subway follow L01 -l {first}")),
            "{plain}"
        );
        let l = example(&["L01", "-l", "L,C"]);
        assert_eq!(l, "subway follow L01 -l L");
        assert!(matches!(
            pick(&["L01", "-l", "L"]),
            Ok(Pick::AtStation {
                direction: Direction::South,
                ..
            })
        ));
        let up = example(&["L01", "-l", "L,E", "-d", "up"]);
        assert_eq!(up, "subway follow L01 -l E -d up");
    }

    /// The message says what the example picks with, and when the direction typed is
    /// one no train leaves the station in, as down at Coney Island, says so rather than
    /// drop it quietly.
    #[test]
    fn messages_match_their_examples() {
        let first = |words: &[&str]| match pick(words) {
            Err(error) => error.message()[0].plain(),
            other => panic!("{words:?}: {other:?}"),
        };
        let l = first(&["L01", "-l", "L,C"]);
        assert!(
            l.ends_with("pick one line with -l, as in `subway follow L01 -l L`."),
            "{l}"
        );
        let plain = first(&["L01"]);
        assert!(
            plain.contains("pick the train to follow with -l"),
            "{plain}"
        );
        let typed = first(&["coney", "island", "-d", " S "]);
        assert!(
            typed.ends_with(" No train leaves there going down."),
            "{typed}"
        );
        let coney = first(&["coney", "island", "-d", "down"]);
        assert!(
            coney.ends_with(" No train leaves there going down."),
            "{coney}"
        );
        assert!(!coney.contains("-d down"), "{coney}");
        let union = first(&["union", "sq", "-d", "down"]);
        assert!(!union.contains("No train leaves"), "{union}");
    }

    /// Every example a usage error suggests picks a train, at every station: on a line
    /// that stops there, leaving in a direction it leaves in there, whatever was
    /// given.
    #[test]
    fn every_example_picks_a_train() {
        let mut checked = 0;
        for station in crate::stations::complexes() {
            let stop_id = station.first_stop_id();
            let two = station
                .routes
                .iter()
                .take(2)
                .cloned()
                .collect::<Vec<_>>()
                .join(",");
            for extra in [
                &[][..],
                &["-d", "up"],
                &["-d", "down"],
                &["-l", two.as_str()],
            ] {
                let words = [&[stop_id][..], extra].concat();
                let Err(CliError::PickOneTrain(choices)) = pick(&words) else {
                    continue;
                };
                let example: Vec<&str> = choices
                    .example
                    .strip_prefix("subway follow ")
                    .unwrap()
                    .split(' ')
                    .collect();
                match pick(&example) {
                    Ok(Pick::AtStation {
                        station: at,
                        line,
                        direction,
                        ..
                    }) => {
                        assert!(
                            station.routes.iter().any(|r| r == line_route(&line)),
                            "{example:?}"
                        );
                        let leaves = directions(at, Some(&line));
                        assert!(
                            leaves
                                .iter()
                                .any(|(way, label)| *way == direction && !label.ends_with("bound")),
                            "{words:?} → {example:?}: {leaves:?}"
                        );
                    }
                    other => panic!("{words:?} → {example:?}: {other:?}"),
                }
                checked += 1;
            }
        }
        assert!(checked > 400, "{checked}");
    }

    /// The feeds saved in `tests/fixtures/`, or in its folder `folder`, and the time of the
    /// newest.
    fn saved(folder: &str) -> (FeedSet, Timestamp) {
        let folder = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures"))
            .join(folder);
        let set = FeedSet::from_responses(FEEDS.iter().filter_map(|source| {
            let bytes = std::fs::read(folder.join(format!("{}.pb", source.name))).ok()?;
            Some((source, Ok(bytes)))
        }));
        let newest = set
            .messages()
            .filter_map(|feed| feed.header.timestamp)
            .max()
            .unwrap();
        (set, Timestamp::from_second(newest.cast_signed()).unwrap())
    }

    /// Wherever the trains on a line end, going one way, in the saved feeds, the message
    /// says so, and the command it suggests picks a train that ends there. No train leaves
    /// a station a way its signs have no word for, so without a trip listed there, they
    /// can be believed.
    #[test]
    fn line_ends_in_saved_feeds() {
        let mut by_trips = Vec::new();
        let mut by_signs = 0;
        for folder in ["", "ghosts"] {
            let (feeds, now) = saved(folder);
            let carried: Vec<&str> = feeds
                .feeds
                .iter()
                .flat_map(|feed| feed.source.lines.split(' '))
                .collect();
            for station in crate::stations::complexes() {
                let lines = station
                    .routes
                    .iter()
                    .filter(|line| carried.contains(&line.as_str()));
                for (line, direction) in
                    lines.flat_map(|line| [(line, Direction::North), (line, Direction::South)])
                {
                    let pick = Pick::AtStation {
                        station,
                        line: line.clone(),
                        direction,
                        next: 1,
                    };
                    let signed = leaves(station, line).contains(&direction);
                    // Looking a train up is slow, and there's one for most.
                    let platforms: Vec<&str> = station.stop_ids().collect();
                    let filter = Filter {
                        lines: vec![line.clone()],
                        direction: Some(direction),
                    };
                    if !upcoming(feeds.messages(), &platforms, now, NEXT_HORIZON, &filter)
                        .is_empty()
                    {
                        assert!(signed, "{pick:?}");
                        continue;
                    }
                    let end = match pick.trip_id(&feeds, now) {
                        Err(CliError::LineEndsThere(end)) => end,
                        other => {
                            assert!(signed, "{pick:?}: {other:?}");
                            continue;
                        }
                    };
                    assert_eq!(end.others_go_on, signed, "{end:?}");
                    let Some((_, command)) = &end.earlier else {
                        by_signs += 1;
                        continue;
                    };
                    let words: Vec<&str> = command.split(' ').skip(2).collect();
                    let trip_id = super::tests::pick(&words)
                        .unwrap()
                        .trip_id(&feeds, now)
                        .unwrap();
                    let (_, trip) = trip_stops(feeds.messages(), &trip_id, now).unwrap();
                    let last = trip.stops.last().unwrap().platform();
                    assert!(station.has_stop(last), "{end:?}: {trip_id} to {last}");
                    if signed {
                        by_trips.push(format!("{line} {} {}", word(direction), end.station));
                    }
                }
            }
        }
        assert!(by_signs > 0);
        assert!(
            by_trips.contains(&"6 down Brooklyn Bridge-City Hall".to_owned()),
            "{by_trips:?}"
        );
    }

    /// A line ends at a station only if every trip listed there does: one that goes on,
    /// even too late to pick, means that it doesn't. Trips one way say nothing about the
    /// other.
    #[test]
    fn a_line_that_ends_there_for_some() {
        let now = Timestamp::from_second(1_797_648_452).unwrap();
        let error = |stops: &[&[&str]], words: &[&str]| {
            let feeds = FeedSet::from_responses(
                stops
                    .iter()
                    .zip(&FEEDS)
                    .map(|(stops, source)| (source, Ok(uptown_6(now, stops)))),
            );
            match pick(words).unwrap().trip_id(&feeds, now) {
                Err(error) => error.message()[0].plain(),
                Ok(trip_id) => trip_id,
            }
        };
        let words = ["125 st lex", "-l", "6", "-d", "up"];
        let short = ["623N", "622N", "621N"];
        let ends = "The 6 trains going ↑ in the MTA's data all end at 125 St, so it lists none to \
                    catch there. To follow one on its way there, pick it at an earlier stop, as in \
                    `subway follow 622 -d up` for 116 St.";
        assert_eq!(error(&[&short], &words), ends);
        // Another goes on after 125 St, but only in over three hours.
        let mut long = vec!["640N"; 200];
        long.extend(["621N", "619N"]);
        assert!(
            error(&[&short, &long], &words).starts_with("The MTA's data lists no 6 train going ↑")
        );
        // The other way, none is listed.
        let down = ["125 st lex", "-l", "6", "-d", "down"];
        assert!(error(&[&short], &down).starts_with("The MTA's data lists no 6 train going ↓"));
        // The next to end there is at its last stop already, or at the one before it only
        // in over three hours: there's none to suggest.
        assert!(error(&[&["621N"]], &words).ends_with(" pick it at an earlier stop."));
        let mut far = vec!["640N"; 200];
        far.extend(["622N", "621N"]);
        assert!(error(&[&far], &words).ends_with(" pick it at an earlier stop."));
    }

    /// The command that picks a train on a line that doesn't normally stop at the station
    /// has the line, even where only one does: the A stops at 163 St at night, but the
    /// station's own line is the C.
    #[test]
    fn commands_keep_a_line_that_isnt_the_stations() {
        let command = |line| {
            let station = complex_for_stop("A10").unwrap();
            command_at(station, "A10", line, Direction::North)
        };
        assert_eq!(command("C"), "subway follow A10 -d up");
        assert_eq!(command("A"), "subway follow A10 -l A -d up");
    }

    /// At night, the L lists its last stop, 8 Av, first and without a time, as recorded:
    /// that's still where it ends, by the signs, and a train can be followed there from a
    /// stop that a board lists it at; and 6 Av, the last stop with a time, isn't its end.
    #[test]
    fn the_l_lists_its_last_stop_first() {
        let now = Timestamp::from_second(1_798_006_678).unwrap();
        let mut feed =
            FeedMessage::decode(uptown_6(now, &["L05N", "L03N", "L02N"]).as_slice()).unwrap();
        let trip = feed.entity[0].trip_update.as_mut().unwrap();
        trip.trip.trip_id = Some("006300_L..N".to_owned());
        trip.trip.route_id = Some("L".to_owned());
        let untimed = StopTimeUpdate {
            stop_id: Some("L01N".to_owned()),
            arrival: None,
            departure: Some(StopTimeEvent { time: None }),
        };
        trip.stop_time_update.insert(0, untimed);
        let feeds = FeedSet::from_responses([(&FEEDS[6], Ok(feed.encode_to_vec()))]);
        let message = |words: &[&str]| match pick(words).unwrap().trip_id(&feeds, now) {
            Err(error) => error.message()[0].plain(),
            Ok(trip_id) => trip_id,
        };
        assert_eq!(
            message(&["8 av", "-l", "L", "-d", "up"]),
            "L trains going ↑ end at 8 Av, so there's none to catch there. To follow one on its \
             way there, pick it at an earlier stop, as in `subway follow L03 -l L -d up` for \
             14 St-Union Sq."
        );
        assert_eq!(message(&["L03", "-l", "L", "-d", "up"]), "006300_L..N");
        let sixth = message(&["6 av", "-l", "L", "-d", "up"]);
        assert!(
            sixth.starts_with("The MTA's data lists no L train going ↑"),
            "{sixth}"
        );
    }

    /// The recorded snapshot `n` in `tests/fixtures/follow/`, as the 1 to 7 feed of a
    /// refresh, with every other feed left out; and its time, from its header.
    fn recorded(n: usize) -> (FeedSet, Timestamp) {
        let bytes = match n {
            1 => include_bytes!("../../tests/fixtures/follow/1/gtfs.pb").to_vec(),
            2 => include_bytes!("../../tests/fixtures/follow/2/gtfs.pb").to_vec(),
            _ => include_bytes!("../../tests/fixtures/follow/3/gtfs.pb").to_vec(),
        };
        let set = FeedSet::from_responses([(&FEEDS[0], Ok(bytes))]);
        let time = set.feeds[0].message.header.timestamp.unwrap();
        (set, Timestamp::from_second(time.cast_signed()).unwrap())
    }

    /// Every feed failed.
    fn outage() -> FeedSet {
        FeedSet::from_responses(
            FEEDS
                .iter()
                .map(|source| (source, Err(FetchError::TimedOut))),
        )
    }

    /// What each row of the track in `lines` is, without the minutes and what follows: its
    /// glyph, and its stop's name or words.
    fn names(lines: &[String]) -> Vec<String> {
        lines[3..]
            .iter()
            .filter(|line| line.chars().count() > 6)
            .map(|line| {
                let glyph = line.chars().nth(2).unwrap();
                let rest: String = line.chars().skip(6).collect();
                format!("{glyph} {}", rest.split("  ").next().unwrap())
            })
            .collect()
    }

    /// The session's view at `now`, as plain text, 80 columns wide.
    fn drawn(session: &Session, now: Timestamp) -> Vec<String> {
        session
            .draw(now, 80, false)
            .iter()
            .map(Text::plain)
            .collect()
    }

    /// The recording renamed the 6 `023950_6..S01R` to `023950_6..S` between
    /// these snapshots: watch mode follows it on, on the same track. The view says nothing
    /// of it, as nothing changes for the rider; the JSON has both IDs.
    #[test]
    fn follows_a_renamed_trip() {
        let pick = Pick::ByTrip("023950_6..S01R".to_owned());
        let (first, at) = recorded(1);
        let mut session = Session::start(&pick, first, at).unwrap();
        assert_eq!(session.source.name, "gtfs");
        let before = drawn(&session, at);
        assert_eq!(
            before[3..9],
            [
                "  ┊   10 stops not shown",
                "  ○   Brook Av",
                "  │",
                "  ○   3 Av-138 St",
                "  6   on its way",
                "  ●   125 St                       1 min"
            ]
        );
        let (second, at) = recorded(2);
        session.refresh(second, at, Duration::from_secs(30));
        assert_eq!(session.followed.status, Status::Running);
        let lines = drawn(&session, at);
        assert_eq!(
            lines[1],
            "Next stop 125 St in <1 min · last stop Brooklyn Bridge-City Hall in 29 min"
        );
        assert_eq!(names(&lines), names(&before));
        assert_eq!(names(&lines).len(), 11, "{lines:?}");
        assert!(
            !lines.iter().any(|line| line.contains("023950")),
            "{lines:?}"
        );
        let json: serde_json::Value = serde_json::from_slice(&session.json(at).unwrap()).unwrap();
        assert_eq!(json["trip"]["trip_id"], "023950_6..S");
        assert_eq!(
            json["successor_of"],
            serde_json::json!({"trip_id": "023950_6..S01R", "matched_by": "base_id"})
        );
        assert_eq!(json["status"], "running");
        assert_eq!(json["missing_since"], serde_json::Value::Null);
    }

    /// The recording lost the 2 `017350_2..N` for two minutes between these
    /// snapshots: it's missing, with the train where it was and its last known stops,
    /// without minutes, then running again, under the same ID.
    #[test]
    fn tolerates_a_short_absence() {
        let pick = Pick::ByTrip("017350_2..N".to_owned());
        let (first, at) = recorded(1);
        let mut session = Session::start(&pick, first, at).unwrap();
        let before = drawn(&session, at);
        assert_eq!(before[2..4], ["", "  2   on its way"]);
        let seen = at;
        let (second, at) = recorded(2);
        session.refresh(second, at, Duration::from_secs(30));
        assert_eq!(session.followed.status, Status::Missing);
        let lines = drawn(&session, at);
        assert_eq!(
            lines[1..6],
            [
                "⚠ Lost track of this train just now · last seen on its way to Simpson St",
                "It isn't in the MTA's data, but may come back.",
                "",
                "  2   last seen here",
                "  ●   Simpson St",
            ]
        );
        assert_eq!(names(&lines[1..])[1..], names(&before)[1..]);
        let json: serde_json::Value = serde_json::from_slice(&session.json(at).unwrap()).unwrap();
        assert_eq!(json["status"], "missing");
        assert_eq!(json["missing_since"], crate::time::rfc3339(seen));
        let (third, at) = recorded(3);
        session.refresh(third, at, Duration::from_secs(30));
        assert_eq!(session.followed.status, Status::Running);
        assert_eq!(session.followed.trip.trip_id, "017350_2..N");
        let back = drawn(&session, at);
        assert_eq!(back[2..4], ["", "  2   on its way"]);
        assert_eq!(names(&back), names(&before));
        assert!(!back.iter().any(|line| line.starts_with('⚠')));
    }

    /// The recording's uptown 1 `025200_1..N03R`, picked at 34 St-Penn Station, over these
    /// snapshots: on its way there, then stopped there, then gone on. The headline and the
    /// train's row say each. As it arrives, nothing else moves: every stop is on its row.
    /// Once it has left, the rider's stop stays on that row too, with when.
    #[test]
    fn arrives_at_the_stop_and_leaves() {
        let station = complex_for_stop("128").unwrap();
        let pick = pick(&["128", "-l", "1", "-d", "up"]).unwrap();
        let (first, at) = recorded(1);
        let mut session = Session::start(&pick, first, at).unwrap();
        assert_eq!(session.station, Some(station));
        assert_eq!(session.followed.trip.trip_id, "025200_1..N03R");
        let coming = drawn(&session, at);
        assert_eq!(coming[1], "1 min to 34 St-Penn Station · left 28 St");
        let row = |lines: &[String], text: &str| {
            let found = lines.iter().skip(2).position(|line| line.contains(text));
            found.unwrap_or_else(|| panic!("no {text}: {lines:?}")) + 2
        };
        let stop = row(&coming, "34 St-Penn Station");
        assert_eq!(coming[stop - 1], "  1   on its way");
        assert_eq!(
            coming[stop],
            "  ◉   34 St-Penn Station            1 min   your stop"
        );

        let (second, at) = recorded(2);
        session.refresh(second, at, Duration::from_secs(30));
        let there = drawn(&session, at);
        assert_eq!(there[1], "At 34 St-Penn Station now");
        assert_eq!(
            there[stop],
            "  1   34 St-Penn Station                    your stop · train is here"
        );
        assert_eq!(there.len(), coming.len());
        for (index, (before, after)) in coming.iter().zip(&there).enumerate().skip(3) {
            if index != stop - 1 && index != stop {
                let name = |line: &str| line.chars().take(32).collect::<String>();
                assert_eq!(name(after), name(before));
            }
        }

        let (third, at) = recorded(3);
        session.refresh(third, at, Duration::from_secs(30));
        let gone = drawn(&session, at);
        assert_eq!(
            gone[1],
            "Left 34 St-Penn Station just now, at 4:30 AM · next Times Sq-42 St"
        );
        assert_eq!(
            gone[stop..stop + 3],
            [
                "  ○   34 St-Penn Station                    your stop · left 4:30 AM",
                "  1   on its way",
                "  ●   Times Sq-42 St               <1 min",
            ]
        );
    }

    /// When no feed loads, the trip stays as the last feeds had it, counted from now,
    /// with the data's age and the retrying; when only its own feed fails, it does
    /// too, with that feed named. Either way, nothing becomes of it.
    #[test]
    fn outages_change_nothing() {
        let pick = Pick::ByTrip("023950_6..S01R".to_owned());
        let (first, at) = recorded(1);
        let mut session = Session::start(&pick, first, at).unwrap();
        let before = drawn(&session, at);
        let later = at + jiff::SignedDuration::from_mins(5);
        session.refresh(outage(), later, Duration::from_secs(45));
        assert_eq!(session.followed.status, Status::Running);
        let warnings = [
            "⚠ Data is 5 min old; times may be off",
            "⚠ Couldn't reach the MTA's realtime feeds; retrying every 45 s",
        ];
        assert_eq!(warned(&session, later), warnings);
        // They're at the end, under the track, which is as it was, five minutes on.
        let lines = drawn(&session, later);
        let (track, end) = lines.split_at(lines.len() - 3);
        assert_eq!(end, [&[""][..], &warnings].concat());
        assert_eq!(names(track), names(&before));
        let next = "  ●   125 St                     due";
        assert!(track.contains(&next.to_owned()), "{track:?}");
        let json: serde_json::Value =
            serde_json::from_slice(&session.json(later).unwrap()).unwrap();
        assert_eq!(
            json["warnings"]["failed_feeds"].as_array().unwrap().len(),
            8
        );

        let l_only = FeedSet::from_responses([
            (&FEEDS[0], Err(FetchError::Http(503))),
            (
                &FEEDS[6],
                Ok(include_bytes!("../../tests/fixtures/gtfs-l.pb").to_vec()),
            ),
        ]);
        session.refresh(l_only, later, Duration::from_secs(30));
        assert_eq!(session.followed.status, Status::Running);
        assert_eq!(session.followed.trip.trip_id, "023950_6..S01R");
        assert_eq!(
            warned(&session, later),
            [
                "⚠ Data is 5 min old; times may be off",
                "⚠ Couldn't load 1 2 3 4 5 6 7 S (HTTP 503)",
            ]
        );
    }

    /// The view's warnings at `now`.
    fn warned(session: &Session, now: Timestamp) -> Vec<String> {
        let mut lines = drawn(session, now);
        lines.retain(|line| line.starts_with('⚠'));
        lines
    }

    /// Only the feed the train is in is warned about: another that fails, or is old,
    /// says nothing about this train, on the first refresh or later. The JSON names
    /// every feed that failed.
    #[test]
    fn warns_about_its_own_feed_only() {
        let pick = Pick::ByTrip("023950_6..S01R".to_owned());
        // The 6's feed, an L feed a month old, and the A C E's, which fails.
        let refresh = |n| {
            let (feeds, at) = recorded(n);
            let mut set = FeedSet::from_responses([
                (&FEEDS[1], Err(FetchError::TimedOut)),
                (
                    &FEEDS[6],
                    Ok(include_bytes!("../../tests/fixtures/gtfs-l.pb").to_vec()),
                ),
            ]);
            set.feeds.extend(feeds.feeds);
            (set, at)
        };
        let failed = |session: &Session, at| {
            let json: serde_json::Value =
                serde_json::from_slice(&session.json(at).unwrap()).unwrap();
            assert_eq!(json["warnings"]["stale_minutes"], serde_json::Value::Null);
            json["warnings"]["failed_feeds"].clone()
        };
        let ace = serde_json::json!([
            {"feed": "gtfs-ace", "lines": ["A", "C", "E"], "reason": "timed out"}
        ]);
        let (first, at) = refresh(1);
        let mut session = Session::start(&pick, first, at).unwrap();
        assert_eq!(session.source.name, "gtfs");
        assert_eq!(warned(&session, at), [""; 0]);
        assert_eq!(failed(&session, at), ace);
        let (second, at) = refresh(2);
        session.refresh(second, at, Duration::from_secs(30));
        assert_eq!(warned(&session, at), [""; 0]);
        assert_eq!(failed(&session, at), ace);
        // Its own feed's age counts, from the snapshot it's in now, not the one 30
        // seconds before.
        assert_eq!(
            warned(&session, at + jiff::SignedDuration::from_secs(165)),
            ["⚠ Data is 2 min old; times may be off"]
        );
    }

    /// A feed at `now` with only the uptown 6 `023950_6..N`, due at each of `stops` a
    /// minute apart from a minute from `now`.
    fn uptown_6(now: Timestamp, stops: &[&str]) -> Vec<u8> {
        let updates = stops
            .iter()
            .zip(1..)
            .map(|(&stop_id, minutes)| StopTimeUpdate {
                stop_id: Some(stop_id.to_owned()),
                arrival: Some(StopTimeEvent {
                    time: Some(now.as_second() + 60 * minutes),
                }),
                departure: None,
            })
            .collect();
        FeedMessage {
            header: FeedHeader {
                gtfs_realtime_version: "1.0".to_owned(),
                timestamp: Some(now.as_second().unsigned_abs()),
            },
            entity: vec![FeedEntity {
                id: "1".to_owned(),
                trip_update: Some(TripUpdate {
                    trip: TripDescriptor {
                        trip_id: Some("023950_6..N".to_owned()),
                        route_id: Some("6".to_owned()),
                        nyct: None,
                    },
                    stop_time_update: updates,
                }),
                vehicle: None,
            }],
        }
        .encode_to_vec()
    }

    /// A trip that two feeds have at once, as when a train moves to another line's feed,
    /// is followed in the one it was found in, whichever comes first. When it's picked, the first feed that has it counts, for whether it has left
    /// the station too.
    #[test]
    fn a_trip_in_two_feeds() {
        let (gtfs, ace) = (&FEEDS[0], &FEEDS[1]);
        let now = Timestamp::from_second(1_797_672_514).unwrap();
        let first = FeedSet::from_responses([(gtfs, Ok(uptown_6(now, &["635N", "631N"])))]);
        let by_id = Pick::ByTrip("023950_6..N".to_owned());
        let mut session = Session::start(&by_id, first, now).unwrap();
        let next =
            |session: &Session| (session.source.name, session.followed.trip.stops[0].stop_id);
        assert_eq!(next(&session), ("gtfs", "635N"));

        let at = now + jiff::SignedDuration::from_secs(30);
        let both = || {
            FeedSet::from_responses([
                (ace, Ok(uptown_6(at, &["629N", "628N"]))),
                (gtfs, Ok(uptown_6(at, &["634N", "631N"]))),
            ])
        };
        session.refresh(both(), at, Duration::from_secs(30));
        assert_eq!(next(&session), ("gtfs", "634N"));

        // At 23 St, 634, the first feed's train, past it, is the one that counts,
        // but at 59 St, 629, it's coming.
        let at_stop = |stop_id| {
            let pick = pick(&[stop_id, "-l", "6", "-d", "up"]).unwrap();
            pick.trip_id(&both(), at)
        };
        assert_eq!(at_stop("629").unwrap(), "023950_6..N");
        assert!(matches!(
            at_stop("634"),
            Err(CliError::NoTrainToFollow(none)) if none.found == 0
        ));
    }

    /// The view has the alerts that concern the train, those at the stops ahead or that
    /// it skips apart from the others on its line, and the command that lists them all,
    /// for its line and direction. Without alerts to show, it has none.
    #[test]
    fn alerts_for_the_view() {
        use crate::alerts::Scope;

        let pick = Pick::ByTrip("023950_6..S01R".to_owned());
        let (first, at) = recorded(1);
        let mut session = Session::start(&pick, first, at).unwrap();
        session.view(at, |view| {
            assert_eq!(view.alerts, None);
            assert_eq!(view.hint, "subway alerts -l 6 -d down");
        });
        let alert = |kind: &str, stop_id: &str| Alert {
            id: String::new(),
            kind: kind.to_owned(),
            header: format!("{kind} at {stop_id}"),
            description: String::new(),
            when: String::new(),
            periods: Vec::new(),
            lead: jiff::SignedDuration::ZERO,
            scopes: vec![Scope {
                route: Some("6".to_owned()),
                stop_id: Some(stop_id.to_owned()),
                direction: Some(Direction::South),
            }],
        };
        // The train is at 125 St, 621, bound for Brooklyn Bridge, 640. Say it left
        // Brook Av, 618, and skipped 3 Av-138 St, 619.
        session.followed.passed = vec![PassedStop {
            stop_id: "618S",
            name: "Brook Av",
            left_at: None,
        }];
        session.alerts = Some(Ok(vec![
            alert("Station Notice", "635"),
            alert("Stops Skipped", "619"),
            alert("Stops Skipped", "618"),
            alert("Station Notice", "601"),
        ]));
        session.view(at, |view| {
            let relevant = view.alerts.unwrap();
            let headers = |alerts: &[&Alert]| -> Vec<String> {
                alerts.iter().map(|alert| alert.header.clone()).collect()
            };
            assert_eq!(
                headers(&relevant.here),
                ["Stops Skipped at 619", "Station Notice at 635"]
            );
            assert_eq!(
                headers(&relevant.elsewhere),
                ["Stops Skipped at 618", "Station Notice at 601"]
            );
            assert_eq!(view.failures, [""; 0]);
        });
        // Alerts that didn't load are warned about even while no feed can be reached,
        // as on a board, and named in the JSON after the feeds.
        session.alerts = Some(Err(FetchError::Http(503)));
        session.refresh(outage(), at, Duration::from_secs(30));
        assert_eq!(
            warned(&session, at),
            [
                "⚠ Couldn't reach the MTA's realtime feeds; retrying every 30 s",
                "⚠ Couldn't load service alerts (HTTP 503)",
            ]
        );
        let json: serde_json::Value = serde_json::from_slice(&session.json(at).unwrap()).unwrap();
        assert_eq!(json["alerts"], serde_json::Value::Null);
        let failed = json["warnings"]["failed_feeds"].as_array().unwrap();
        assert_eq!((failed.len(), &failed[8]["feed"]), (9, &"alerts".into()));
    }

    /// The command that lists the alerts for a train is one `subway` takes: by its
    /// route, which an express shares, and its direction if it has one; none for a
    /// route that isn't a line.
    #[test]
    fn alerts_commands() {
        let (first, at) = recorded(1);
        let (_, six) = trip_stops(first.messages(), "023950_6..S01R", at).unwrap();
        let command = |route: &str, express, direction| {
            alerts_command(&Trip {
                route: route.to_owned(),
                express,
                direction,
                ..six.clone()
            })
        };
        let (north, south) = (Some(Direction::North), Some(Direction::South));
        assert_eq!(command("F", true, south), "subway alerts -l F -d down");
        assert_eq!(command("SIR", false, north), "subway alerts -l SIR -d up");
        assert_eq!(command("S", false, None), "subway alerts -l S");
        assert_eq!(command("?", false, south), "");
        assert_eq!(command("9", false, south), "");
        for command in [command("F", true, south), command("SIR", false, north)] {
            let cli = Cli::try_parse_from(command.split(' ')).unwrap();
            assert!(matches!(cli.command, Command::Alerts(_)));
        }
    }

    /// Watch mode's first refresh is as a single view's: no feed loading is an error,
    /// and so is a trip no feed has.
    #[test]
    fn start_needs_the_trip() {
        let pick = Pick::ByTrip("023950_6..S01R".to_owned());
        let (_, at) = recorded(1);
        assert!(matches!(
            Session::start(&pick, outage(), at),
            Err(CliError::FeedsUnavailable(failures)) if failures.len() == 8
        ));
        let (first, at) = recorded(1);
        let unknown = Pick::ByTrip("999999_6..S".to_owned());
        assert!(matches!(
            Session::start(&unknown, first, at),
            Err(CliError::TripNotFound { failures, .. }) if failures.is_empty()
        ));
    }

    /// A feed generated at `time` with a D trip `trip_id` due at its stops from
    /// `first` seconds after `time` on, encoded as a response.
    fn d_feed(time: i64, trip_id: Option<&str>, first: i64) -> Vec<u8> {
        use prost::Message as _;

        use crate::gtfs_rt::{
            FeedEntity, FeedHeader, FeedMessage, StopTimeEvent, StopTimeUpdate, TripDescriptor,
            TripUpdate,
        };
        let stop = |stop_id: &str, offset: i64| StopTimeUpdate {
            stop_id: Some(stop_id.to_owned()),
            arrival: Some(StopTimeEvent {
                time: Some(time + first + offset),
            }),
            departure: None,
        };
        FeedMessage {
            header: FeedHeader {
                gtfs_realtime_version: "1.0".to_owned(),
                timestamp: Some(time.unsigned_abs()),
            },
            entity: trip_id
                .map(|trip_id| FeedEntity {
                    id: "1".to_owned(),
                    trip_update: Some(TripUpdate {
                        trip: TripDescriptor {
                            trip_id: Some(trip_id.to_owned()),
                            route_id: Some("D".to_owned()),
                            nyct: None,
                        },
                        stop_time_update: vec![stop("A32S", 0), stop("A34S", 1200)],
                    }),
                    vehicle: None,
                })
                .into_iter()
                .collect(),
        }
        .encode_to_vec()
    }

    /// A trip that leaves its feed for another, as a D can for the A C E's, is
    /// followed there, and then looked for there.
    #[test]
    fn follows_a_trip_into_another_feed() {
        let start = 1_797_672_514;
        let at = |time| Timestamp::from_second(time).unwrap();
        let pick = Pick::ByTrip("120000_D..S".to_owned());
        let first = FeedSet::from_responses([
            (&FEEDS[1], Ok(d_feed(start, None, 0))),
            (&FEEDS[2], Ok(d_feed(start, Some("120000_D..S"), 60))),
        ]);
        let mut session = Session::start(&pick, first, at(start)).unwrap();
        assert_eq!(session.source.name, "gtfs-bdfm");
        let moved = FeedSet::from_responses([
            (&FEEDS[1], Ok(d_feed(start + 30, Some("120000_D..S"), 30))),
            (&FEEDS[2], Ok(d_feed(start + 30, None, 0))),
        ]);
        session.refresh(moved, at(start + 30), Duration::from_secs(30));
        assert_eq!(session.followed.status, Status::Running);
        assert_eq!(session.source.name, "gtfs-ace");
        assert_eq!(session.followed.seen_at, at(start + 30));
        // From then on, it's the A C E feed it's missing from.
        let gone = FeedSet::from_responses([
            (&FEEDS[1], Ok(d_feed(start + 60, None, 0))),
            (&FEEDS[2], Ok(d_feed(start + 60, None, 0))),
        ]);
        session.refresh(gone, at(start + 60), Duration::from_secs(30));
        assert_eq!(session.followed.status, Status::Missing);
    }
}
