//! `subway follow`: one train along its trip.
//!
//! The train is picked one of two ways:
//!
//! - **At a station**, with its line and direction (`subway follow union sq -l L -d
//!   down`): the next train due there on that line in that direction, or with
//!   `--next`, a later one. `-l` and `-d` can be left out where the station settles
//!   them, with one line, or trains leaving one way only, as at a terminal; otherwise
//!   leaving them out is a usage error that lists the station's lines and directions
//!   ([`CliError::PickOneTrain`]), rather than a guess.
//! - **By its trip ID** (`subway follow --trip 066150_L..S`), as `subway <station>
//!   --trips` or the board's JSON gives it. The route in an ID doesn't say reliably
//!   which feed has the trip: the Rockaway Park shuttle's (`H`) are in the A C E
//!   feed, and a train can be in a feed that isn't its route's, as a D was in the A C
//!   E feed of the snapshot in `tests/fixtures/ghosts/`. So every feed is fetched and
//!   searched, as for a board.
//!
//! Either way, the train is then the trip of that ID ([`trip_stops`]), with the stops
//! still ahead of it, drawn by [`TripView`]. A trip the feeds list twice is taken
//! once, the copy that's running.
//!
//! With `--json`, the trip is printed as [JSON](json::Follow) instead: one object on
//! one line, from the same data.

use std::collections::HashSet;
use std::io::Write as _;

use super::target::resolve_station;
use super::{CliError, Output, TrainChoices, source};
use crate::arrivals::{
    Filter, NEXT_HORIZON, Trip, line_route, stale_minutes, trip_stops, upcoming,
};
use crate::cli::{FollowArgs, parse_lines};
use crate::direction::Direction;
use crate::feeds::FeedSet;
use crate::json::{self, FailedFeed};
use crate::render::TripView;
use crate::stations::Complex;
use crate::time::Timestamp;

/// Shows the train `args` picks, or with `--json`, prints it as JSON.
///
/// # Errors
///
/// [`resolve_station`]'s errors for the station; [`CliError::PickOneTrain`] if the
/// station and options don't settle one line and one direction, before anything is
/// fetched; [`CliError::FeedsUnavailable`] if no trip feed loads;
/// [`CliError::NoTrainToFollow`] and [`CliError::NoTripId`] if there's no train to
/// pick at the station; [`CliError::TripNotFound`] if no feed has the trip; and
/// [`CliError::Output`].
pub fn run(args: &FollowArgs, output: &mut Output) -> Result<(), CliError> {
    let pick = Pick::new(args)?;
    let feeds = source::trip_feeds();
    let now = source::now();
    let followed = Followed::find(&pick, &feeds, now)?;
    let failures = failures(&feeds);
    let view = TripView {
        trip: &followed.trip,
        now,
        station: followed.station,
        stale_minutes: stale_minutes(feeds.messages(), now),
        failures: &failures,
    };
    if args.json {
        let failed: Vec<FailedFeed> = feeds
            .failures
            .iter()
            .map(|(source, error)| FailedFeed::trip_feed(source, error))
            .collect();
        output
            .stdout
            .write_all(&json::line(&json::Follow::new(&view, &failed))?)?;
        return Ok(());
    }
    for line in view.draw(output.stdout.width()) {
        output.stdout.line(&line)?;
    }
    Ok(())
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
    /// How `args` pick the train: by `--trip`, or at the station, with the line and
    /// direction given, or else settled by the station.
    ///
    /// # Errors
    ///
    /// [`CliError::NoStationToFollow`] if no station matches, [`resolve_station`]'s
    /// other errors, and [`CliError::PickOneTrain`] if the station and the options don't
    /// settle one line and one direction.
    fn new(args: &FollowArgs) -> Result<Self, CliError> {
        let Some(query) = args.query() else {
            // `clap` requires a station or a trip ID.
            return Ok(Pick::ByTrip(args.trip.clone().unwrap_or_default()));
        };
        let station = resolve_station(&query).map_err(|error| match error {
            CliError::NoStation { query, .. } => CliError::NoStationToFollow { query },
            other => other,
        })?;
        let given = parse_lines(&args.lines);
        let line = match given.as_slice() {
            [line] => Some(line.clone()),
            [] if station.routes.len() == 1 => Some(station.routes[0].clone()),
            _ => None,
        };
        let directions = directions(station, line.as_deref());
        let given_direction = args.direction.as_ref().and_then(|given| given.direction);
        let direction = match (given_direction, directions.as_slice()) {
            (Some(direction), _) => Some(direction),
            (None, [(direction, _)]) => Some(*direction),
            (None, _) => None,
        };
        match (line, direction) {
            (Some(line), Some(direction)) => Ok(Pick::AtStation {
                station,
                line,
                direction,
                next: args.next,
            }),
            (line, direction) => Err(CliError::PickOneTrain(Box::new(TrainChoices {
                station: station.name.clone(),
                lines: station.routes.clone(),
                line_settled: line.is_some(),
                several_lines: given.len() > 1,
                direction_settled: direction.is_some(),
                example: example(&query, station, &given, given_direction, args),
                impossible_direction: args
                    .direction
                    .as_ref()
                    .filter(|typed| {
                        typed.direction.is_some_and(|way| {
                            !candidate_lines(station, &given)
                                .iter()
                                .any(|line| leaves(station, line).contains(&way))
                        })
                    })
                    .and_then(|typed| typed.direction)
                    .map(|way| match way {
                        Direction::North => "up".to_owned(),
                        Direction::South => "down".to_owned(),
                    }),
                directions,
            }))),
        }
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
    /// the feeds list twice counts once.
    ///
    /// # Errors
    ///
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
        let mut seen = HashSet::new();
        let trains: Vec<_> = upcoming(feeds.messages(), &platforms, now, NEXT_HORIZON, &filter)
            .into_iter()
            .filter(|train| {
                train
                    .trip_id
                    .as_ref()
                    .is_none_or(|trip_id| seen.insert(trip_id.clone()))
            })
            .collect();
        let index = usize::try_from(next.saturating_sub(1)).unwrap_or(usize::MAX);
        let Some(train) = trains.get(index) else {
            let label = directions(station, Some(line))
                .into_iter()
                .find(|(way, _)| *way == direction)
                .map_or_else(|| unlabeled(direction).to_owned(), |(_, label)| label);
            let arrow = match direction {
                Direction::North => '↑',
                Direction::South => '↓',
            };
            return Err(CliError::NoTrainToFollow {
                station: station.name.clone(),
                line: line.clone(),
                direction: format!("{arrow} {label}"),
                found: trains.len(),
                next,
            });
        };
        train.trip_id.clone().ok_or(CliError::NoTripId)
    }
}

/// A command that picks a train at `station`, typed as `query`, for the message that
/// `args` don't pick one ([`TrainChoices::example`]): with the rider's first line of
/// those `given`, or else the station's first, preferring one that leaves in the
/// direction given, if any, then that direction if the line leaves that way, or else
/// the line's first there. Each only
/// if the station doesn't settle it, so the command picks a train on a line that stops
/// there, in a direction it leaves in.
fn example(
    query: &str,
    station: &Complex,
    given: &[String],
    direction: Option<Direction>,
    args: &FollowArgs,
) -> String {
    let lines = candidate_lines(station, given);
    let leaves = |line: &str| leaves(station, line);
    let line = lines
        .iter()
        .find(|line| direction.is_none_or(|way| leaves(line).contains(&way)))
        .or(lines.first())
        .map_or("L", String::as_str);
    let mut example = format!("subway follow {query}");
    if station.routes.len() != 1 {
        example.push_str(" -l ");
        example.push_str(line);
    }
    let ways = leaves(line);
    // The direction as typed, if the line leaves that way: not, say, up at a terminal
    // where every line ends.
    let typed = args
        .direction
        .as_ref()
        .filter(|given| given.direction.is_some_and(|way| ways.contains(&way)))
        .map(|given| given.typed.as_str());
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

/// The train being followed: its trip, and where it was picked.
#[derive(Debug, Clone, PartialEq)]
struct Followed {
    /// The trip, with the stops still ahead of it.
    trip: Trip,
    /// The station the train was picked at, if it was.
    station: Option<&'static Complex>,
}

impl Followed {
    /// The train `pick` picks in `feeds` at `now`.
    ///
    /// # Errors
    ///
    /// [`CliError::FeedsUnavailable`] if no feed loaded, [`Pick::trip_id`]'s errors,
    /// and [`CliError::TripNotFound`] if no feed has the trip.
    fn find(pick: &Pick, feeds: &FeedSet, now: Timestamp) -> Result<Self, CliError> {
        if feeds.all_failed() {
            return Err(CliError::FeedsUnavailable(feeds.failures.clone()));
        }
        let trip_id = pick.trip_id(feeds, now)?;
        let Some((_, trip)) = trip_stops(feeds.messages(), &trip_id) else {
            return Err(CliError::TripNotFound {
                trip_id,
                failures: failures(feeds),
            });
        };
        Ok(Followed {
            trip,
            station: pick.station(),
        })
    }
}

/// Each feed in `feeds` that couldn't be loaded, as what it carries and why, as
/// [`TripView::failures`] lists them: "L (timed out)" (ARR-2).
fn failures(feeds: &FeedSet) -> Vec<String> {
    feeds
        .failures
        .iter()
        .map(|(source, error)| format!("{} ({error})", source.lines))
        .collect()
}

#[cfg(test)]
mod tests {
    use clap::Parser as _;

    use super::*;
    use crate::cli::{Cli, Command};
    use crate::render::Text;
    use crate::stations::complex_for_stop;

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
        Pick::new(&args(words))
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
        } = choices(&["union", "sq"]);
        assert_eq!(impossible_direction, None);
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
}
