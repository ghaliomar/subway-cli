//! What can go wrong in a command, and how it's reported: a message on stderr and an
//! exit code (OUT-5).
//!
//! | Code | Meaning |
//! |---|---|
//! | 0 | success |
//! | 1 | not found, network failure, config error, a favorite's station that isn't there or is its last, a default favorite that's gone or hidden by a command or a stop ID, no train to follow, a trip that isn't in the feeds ([`EXIT_FAILURE`]) |
//! | 2 | usage error, ambiguous station, a favorite's name that's empty, a command's name or a stop ID, that starts with `-` or that has a character that doesn't show as itself, no station and no default favorite, `--walk` with a favorite of several stations, `--bell` without `--watch` or where a station shows both directions, `-d` in `subway alerts` without a station, a favorite or `-l`, a station a favorite has more than once without `-l` to pick one, words that could mean several of its stations, `subway follow` at a station without one line and one direction to pick a train on, or with a favorite of several stations ([`EXIT_USAGE`]) |
//!
//! Every failure is a [`CliError`] variant, which knows its message and its code, so
//! the wording of each message lives in one place.

use std::io::{self, Write as _};
use std::process::ExitCode;

use super::fav::refused_name;
use super::output::{name_argument, shell_word};
use super::target::{any_stops_at, resolve_station_on};
use super::{Output, Sink};
use crate::arrivals::line_route;
use crate::config::ConfigError;
use crate::direction::Direction;
use crate::feeds::{FeedSource, FetchError};
use crate::render::{Span, Style, Text, terminal_safe};
use crate::stations::{Complex, MAX_QUERY, Platform, best_where, complexes, normalize};

/// The most of a favorite's stations [`CliError::NotInFavorite`]'s message lists; it
/// says how many more there are.
const MAX_LISTED: usize = 10;

/// The most stations [`CliError::AmbiguousStation`]'s message says a line does stop at.
const MAX_POINTED_AT: usize = 3;

/// The longest name, in bytes, that [`CliError::AmbiguousStation`]'s message looks up again,
/// for an example of a longer one and for stations that the list has no room for, which
/// takes a few searches: longer than any station's.
const MAX_EXAMPLE: usize = 100;

/// The exit code for a command that couldn't do what was asked: something wasn't
/// found, the network failed, or the config file is broken (OUT-5).
pub const EXIT_FAILURE: u8 = 1;

/// The exit code for a command that was used wrongly, including a station name that
/// fits several stations: the user has to change the command (OUT-5). `clap` uses the
/// same code for the usage errors it finds.
pub const EXIT_USAGE: u8 = 2;

/// What a station has to pick a train to follow on, for [`CliError::PickOneTrain`]: the
/// lines that stop there and the directions trains leave in, and what was settled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrainChoices {
    /// The station's name, as the platforms of the lines given have it.
    pub station: String,
    /// The lines that stop at the station, as riders name them.
    pub lines: Vec<String>,
    /// The directions trains leave the station in, on the line if one is settled, each
    /// with its platform signs' labels, or "Northbound" or "Southbound" if they have
    /// none.
    pub directions: Vec<(Direction, String)>,
    /// Whether one line was given with `-l`, or the station has only one.
    pub line_settled: bool,
    /// Whether `-l` gave several lines.
    pub several_lines: bool,
    /// Whether a direction was given with `-d`, or trains leave the station one way
    /// only, on the line if one is settled.
    pub direction_settled: bool,
    /// A command that picks a train there, with what was given: the rider's first
    /// line, or the station's, and a direction that line has there, each only if the
    /// station doesn't settle it.
    pub example: String,
    /// The direction given with `-d`, as `up` or `down`, if no train on the lines
    /// leaves the station that way, so the example leaves it out.
    pub impossible_direction: Option<String>,
    /// The lines given with `-l`, or a favorite's, if none of them normally stops at the
    /// station; `None` if one does, or none was given.
    pub not_stopping: Option<NotStopping>,
}

/// A favorite written by hand whose station's name fits several stations, for
/// [`CliError::AmbiguousStation`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnclearFavorite {
    /// The favorite's name, in lowercase.
    pub name: String,
    /// The command that saves it again with the stop ID of the first station listed, and
    /// all else it has; `None` if `subway fav add` can't without dropping something, as
    /// from a favorite of several stations, so it has to be fixed in the config file.
    pub save_again: Option<String>,
}

/// Lines given that don't normally stop at the station, for [`TrainChoices`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotStopping {
    /// The lines.
    pub lines: Vec<String>,
    /// A command that picks a train there on a line that does stop there, unlike
    /// [`TrainChoices::example`], which keeps the rider's.
    pub example: String,
}

impl TrainChoices {
    /// The message: what the station has, what picks the train, and an example, then its
    /// lines and its directions. If the lines given don't normally stop there, that comes
    /// first, with those that do and an example on one: asked only for what's missing, a
    /// rider would give a direction just to learn that no train is due.
    fn message(&self) -> Vec<Text> {
        let what = match (self.line_settled, self.direction_settled) {
            (false, false) => "several lines, both ways",
            (false, true) => "several lines",
            _ => "trains both ways",
        };
        // Worded from the options the example adds to what was settled.
        let with_line = !self.line_settled && self.example.contains(" -l ");
        let with_direction = !self.direction_settled && self.example.contains(" -d ");
        let pick = match (self.several_lines && with_line, with_line, with_direction) {
            (true, _, true) => "pick one line with -l and a direction with -d",
            (true, _, false) => "pick one line with -l",
            (false, true, false) => "pick the train to follow with -l",
            (false, false, true) => "pick the train to follow with -d",
            _ => "pick the train to follow with -l and -d",
        };
        let directions: Vec<String> = self
            .directions
            .iter()
            .map(|(direction, label)| match direction {
                Direction::North => format!("up (↑ {label})"),
                Direction::South => format!("down (↓ {label})"),
            })
            .collect();
        let plain = Style::new();
        let (before, after) = match &self.not_stopping {
            None => (String::new(), format!(" has {what}; {pick}")),
            Some(NotStopping { lines, example }) => (
                format!("The {} normally stop at ", dont(lines)),
                format!(
                    "; the {}, as in `{example}`. If the {} stops there now, at night or \
                     rerouted, {pick}",
                    does(&self.lines),
                    lines.join(" or ")
                ),
            ),
        };
        vec![
            line(&[
                (&before, plain),
                (&self.station, plain.bold()),
                (&format!("{after}, as in `{}`.", self.example), plain),
                (
                    &self
                        .impossible_direction
                        .as_ref()
                        .map_or_else(String::new, |typed| {
                            format!(" No train leaves there going {typed}.")
                        }),
                    plain,
                ),
            ]),
            Text::from(format!("  Lines: {}", self.lines.join(" "))),
            Text::from(format!("  Directions: {}", directions.join(", "))),
        ]
    }
}

/// The trains due at a station on a line, in a direction, for
/// [`CliError::NoTrainToFollow`]: fewer than there'd need to be to follow one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoTrain {
    /// The station's name, as the line's platform has it.
    pub station: String,
    /// The line, as riders name it.
    pub line: String,
    /// The direction, as the station's platform signs say it, with its arrow:
    /// "↓ Canarsie - Rockaway Parkway".
    pub direction: String,
    /// How many trains there are.
    pub found: usize,
    /// Which train was asked for, counting from 1 (`--next`).
    pub next: u32,
    /// The lines that normally stop at the station, if this one doesn't, which is why
    /// there's none; empty if it does.
    pub stopping: Vec<String>,
    /// The trip feeds that couldn't be loaded, each as what it is and why, such as
    /// `L (timed out)`: the train may be in one of them.
    pub failures: Vec<String>,
}

impl NoTrain {
    /// The message: what the MTA's data lists, not what's due, since it can list a trip
    /// later that's due in the same hours, and a feed that didn't load may have one.
    fn message(&self) -> Text {
        let NoTrain {
            station,
            line,
            direction,
            found,
            next,
            ..
        } = self;
        let due = format!("going {direction} due at {station} in the next 3 hours");
        let mut message = Text::new();
        if !self.stopping.is_empty() {
            message.push(
                format!(
                    "The {line} doesn't normally stop at {station}; the {}. ",
                    does(&self.stopping)
                ),
                Style::new(),
            );
        }
        let lists = if *found == 0 {
            format!("The MTA's data lists no {line} train {due}.")
        } else {
            let trains = if *found == 1 { "train" } else { "trains" };
            format!(
                "The MTA's data lists only {found} {trains} on the {line} {due}, so there's no \
                 train {next} to follow."
            )
        };
        let plain = Style::new();
        message.push(lists, plain);
        if self.stopping.is_empty() && self.failures.is_empty() {
            message.push(" The MTA may list one later.", plain);
        }
        if !self.failures.is_empty() {
            message.push(
                format!(
                    " Some of it couldn't be loaded, so a train may be missing: {}.",
                    listed(&self.failures)
                ),
                plain,
            );
        }
        message
    }
}

/// A station where the trains on a line, going one way, end, for
/// [`CliError::LineEndsThere`]: a train there can't be caught, only followed to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineEnd {
    /// The station's name, as the line's platform has it.
    pub station: String,
    /// The line, as riders name it.
    pub line: String,
    /// The direction asked for.
    pub direction: Direction,
    /// Whether trains can go on from there, as the station's signs for that way say, but
    /// none in the MTA's data does: another line's, or this one's at other times.
    pub others_go_on: bool,
    /// The stop that the next train to end there makes before it, and the command that
    /// picks that train at it, if the MTA's data has one.
    pub earlier: Option<(String, String)>,
}

impl LineEnd {
    /// The message: that the trains end there, and how to follow one that's coming.
    fn message(&self) -> Text {
        let arrow = match self.direction {
            Direction::North => '↑',
            Direction::South => '↓',
        };
        let LineEnd { station, line, .. } = self;
        let mut message = if self.others_go_on {
            format!(
                "The {line} trains going {arrow} in the MTA's data all end at {station}, so it \
                 lists none to catch there."
            )
        } else {
            format!("{line} trains going {arrow} end at {station}, so there's none to catch there.")
        };
        message.push_str(" To follow one on its way there, pick it at an earlier stop");
        if let Some((name, command)) = &self.earlier {
            message.push_str(", as in `");
            message.push_str(command);
            message.push_str("` for ");
            message.push_str(name);
        }
        message.push('.');
        Text::from(message)
    }
}

/// Why a command failed.
#[derive(Debug)]
pub enum CliError {
    /// No station matches what was typed (CLI-9).
    NoStation {
        /// What was typed, or a favorite's saved station.
        query: String,
        /// The favorite whose saved station `query` is, if it's one: its station may
        /// have been renamed or removed since it was saved, or mistyped in the file.
        favorite: Option<String>,
        /// Whether favorites were skipped because the config file couldn't be read
        /// (CFG-3), or can't be read because its `favorites` isn't a table, so `query`
        /// may have been meant as one: the note about the file then comes just before
        /// this error.
        favorites_skipped: bool,
    },
    /// Several stations match what was typed about equally well (CLI-10).
    AmbiguousStation {
        /// What was typed, or a favorite's saved station.
        query: String,
        /// The stations that match, best first.
        stations: Vec<&'static Complex>,
        /// The lines given with `-l`, or saved with the favorite: any of them stops at
        /// each of the stations, or none at any, as the stations where they don't are
        /// left out otherwise. Empty if there are none.
        lines: Vec<String>,
        /// The favorite whose saved station `query` is, if it's one.
        favorite: Option<UnclearFavorite>,
    },
    /// `subway search` found nothing (CLI-15).
    NoSearchResults {
        /// Whether it looked only for accessible stations (`--accessible`).
        accessible: bool,
    },
    /// A favorite's name can't be empty or only whitespace (CLI-16): `subway ''` would
    /// show it.
    EmptyName,
    /// A favorite's name can't be longer than [`MAX_QUERY`] characters (CLI-16):
    /// `subway <name>` rejects station words that long, so it could never show the
    /// favorite.
    LongName,
    /// A favorite can't have this name, because `subway <name>` runs a command (CLI-16,
    /// CFG-4).
    ReservedName {
        /// The name as typed.
        name: String,
    },
    /// A favorite's name can't have control characters, line breaks, bidi controls,
    /// invisible characters or spaces other than the plain one (CLI-16): they'd let two
    /// names that look the same differ, as `home` and `home` with a zero-width space,
    /// which `fav list` and `fav rm` couldn't tell apart, or make a name look like
    /// another.
    HiddenCharacters {
        /// The characters, each once, in the order they first come in the name.
        found: Vec<char>,
    },
    /// A favorite can't have this name, because it's a stop ID, which always means its
    /// station (CLI-8, CLI-16): `subway <name>` would show the station.
    StopIdName {
        /// The stop ID, uppercased, as the other messages show stop IDs.
        stop_id: String,
        /// The station whose stop ID it is, by name.
        station: String,
    },
    /// A favorite's name can't start with `-` (CLI-16): `subway -w` reads it as an
    /// option, and so would the commands `subway` suggests with the name in them,
    /// quoted or not.
    OptionName {
        /// The name as typed, trimmed.
        name: String,
    },
    /// There's no favorite to remove, or to make the default, by this name (CLI-17).
    NoFavorite {
        /// The name as typed.
        name: String,
    },
    /// The favorite to remove, or to make the default, is one the reader skips for
    /// having no station (CFG-2), as the note before this error says.
    SkippedFavorite {
        /// The name as typed.
        name: String,
        /// Whether it was to be removed whole, which takes its entry out of the config
        /// file by hand, rather than needing it fixed first.
        removing: bool,
    },
    /// `--walk` was given with a favorite of several stations (CLI-11): each station
    /// has its own walking time, so one for all of them would mean nothing.
    WalkForSeveral {
        /// The favorite's name, in lowercase.
        name: String,
        /// How many stations it has.
        stations: usize,
    },
    /// `--bell` was given without `--watch`: it rings when a train gets close, which
    /// only a board that stays up can see.
    BellWithoutWatch,
    /// `subway alerts` was given `-d` with one direction, but no station, favorite or
    /// `-l` for it to narrow: the list for the whole system has no direction, so `-d`
    /// would do nothing, and a rider expecting a shorter list might not notice.
    DirectionWithoutTarget {
        /// The direction given.
        direction: Direction,
        /// Whether `--upcoming` was given, for the example.
        upcoming: bool,
    },
    /// `--bell` was given where a station shows trains both ways: it rings for one
    /// direction, since a bell for either platform would help no one.
    BellBothWays {
        /// The favorite's name, in lowercase, if the stations are a favorite's, which
        /// can save a direction.
        favorite: Option<String>,
        /// The stations that show both directions, by name.
        stations: Vec<String>,
        /// Whether the favorite has several stations: `-d` then applies to all of
        /// them, and each can save its own direction.
        several: bool,
        /// For a favorite of one station, a command that saves it again with a
        /// direction, its lines and its walking time: `subway fav add home L08 -l L -d
        /// up --walk 3`.
        example: Option<String>,
    },
    /// `subway fav rm --station` was given a station the favorite doesn't have
    /// (CLI-17).
    NotInFavorite {
        /// The favorite's name, in lowercase.
        name: String,
        /// The station's name.
        station: String,
        /// The favorite's stations, as the config file names them.
        stations: Vec<String>,
    },
    /// `subway fav rm --station` was given a station the favorite has several entries
    /// of, with different lines, and no `-l` to pick one (CLI-17).
    SeveralEntries {
        /// The favorite's name, in lowercase.
        name: String,
        /// The station's name.
        station: String,
        /// The entries, as the config file names them, each with its lines.
        entries: Vec<String>,
        /// The command that removes one of them, for the message; `None` for a favorite
        /// whose name has characters that don't show as themselves.
        example: Option<String>,
        /// Whether one of them has no lines, which `-l ''` picks.
        lineless: bool,
    },
    /// `subway fav rm --station` was given words that could mean several of the favorite's
    /// stations (CLI-17), as `atlantic av` is both the L's Atlantic Av and, for the Q,
    /// Atlantic Av-Barclays Ctr.
    SeveralNamed {
        /// What was typed.
        query: String,
        /// The favorite's name, in lowercase.
        name: String,
        /// The stations, each with its stop ID and the lines the favorite has there.
        stations: Vec<String>,
        /// Whether `-l` can pick each of them, as the example does the first.
        by_lines: bool,
        /// The command that removes the first of them, for the message; `None` for a
        /// favorite whose name has characters that don't show as themselves.
        example: Option<String>,
    },
    /// `subway fav rm --station` was given a favorite's only station (CLI-17): a
    /// favorite can't be left without one.
    OnlyStation {
        /// The favorite's name, in lowercase.
        name: String,
        /// The station's name.
        station: String,
    },
    /// `subway fav default` was given a favorite that a command hides (CFG-4), or a
    /// stop ID, so `subway` alone couldn't show it either.
    HiddenFavorite {
        /// The favorite's name, in lowercase, which is the command's or the stop ID.
        name: String,
        /// The station whose stop ID the name is, by name, if that's what hides it,
        /// rather than a command.
        station: Option<String>,
    },
    /// `show` was given no station, and there's no default favorite to show instead
    /// (CLI-3): options alone, as in `subway -w`, or `subway show`.
    NoDefault {
        /// Whether the config file was skipped because it couldn't be read (CFG-3), so
        /// it may name a default: the note about the file then comes just before this
        /// error.
        favorites_skipped: bool,
    },
    /// The default favorite, which `show` shows without a station, isn't one of the
    /// favorites: it was removed by hand, or the default was written by hand.
    DefaultGone {
        /// The default's name, in lowercase.
        name: String,
        /// Whether there are any favorites, one of which could be the default instead.
        any_favorites: bool,
        /// Whether the file has some that the reader skips for having no station, which
        /// `subway fav list` says how to fix.
        any_skipped: bool,
        /// Whether the favorites can't be read, because the config file's `favorites`
        /// isn't a table, so the default may well be among them: the note about the
        /// file then comes just before this error.
        favorites_unreadable: bool,
    },
    /// The default favorite is one the reader skips for having no station (CFG-2), as
    /// the note before this error says.
    DefaultSkipped {
        /// The default's name, in lowercase.
        name: String,
    },
    /// The default favorite is hidden by a command (CFG-4), or a stop ID, as the note
    /// before this error says.
    DefaultHidden {
        /// The favorite's name, in lowercase, which is the command's or the stop ID.
        name: String,
        /// The station whose stop ID the name is, by name, if that's what hides it,
        /// rather than a command.
        station: Option<String>,
    },
    /// `subway follow` was given a favorite of several stations: it follows a train
    /// at one station.
    FavoriteOfSeveralStations {
        /// The favorite's name, in lowercase.
        name: String,
        /// Its stations, each with the lines saved for it, if any: "Bedford Av (L)".
        stations: Vec<String>,
        /// A command that picks a train at the first, with its saved lines and
        /// direction, or with `--trip`, follows that trip there; empty if there's none to
        /// give, as for a trip ID that can't go in a command as it is.
        example: String,
    },
    /// `subway follow <station>` wasn't given, and the station doesn't settle, one line
    /// and one direction to pick the train on: what it has instead.
    PickOneTrain(Box<TrainChoices>),
    /// `subway follow <station>` found no train, or fewer than `--next` asks for, on
    /// the line and in the direction asked for, in the next few hours.
    NoTrainToFollow(Box<NoTrain>),
    /// `subway follow <station>` found no train because those on the line, in the
    /// direction asked for, end at the station.
    LineEndsThere(Box<LineEnd>),
    /// The train `subway follow <station>` picked has no trip ID in the feed, or one
    /// that isn't trusted ([`feed_trip_id`](crate::arrivals::feed_trip_id)), so it
    /// can't be told from other trains.
    NoTripId,
    /// The trip `subway follow --trip` was given isn't in the trip feeds that loaded.
    TripNotFound {
        /// The trip ID as given.
        trip_id: String,
        /// The trip feeds that couldn't be loaded, each as what it is and why, such as
        /// `L (timed out)`: the trip may be in one of them.
        failures: Vec<String>,
    },
    /// The trip `subway <station> --trip` was given has no stop at the station, ahead, left
    /// or without a time, in the feed it's in.
    TripNotAtStation {
        /// The trip ID as given.
        trip_id: String,
        /// The station, as the trip's line names it.
        station: String,
    },
    /// The config file couldn't be found, read, written or parsed (CFG-3). Only
    /// `subway fav` fails with it: `show` and `alerts` go on without favorites, after
    /// a note with the same message.
    Config(ConfigError),
    /// None of the MTA's trip feeds could be loaded, so there's no board to show
    /// (ARR-2). Each feed that failed comes with why, so the message can say what
    /// went wrong: usually the network is down, but it may be a missing CA
    /// certificates package, a server error or a garbled response (OUT-6).
    FeedsUnavailable(Vec<(&'static FeedSource, FetchError)>),
    /// The service alerts couldn't be loaded, so `subway alerts` has nothing to show
    /// (CLI-14).
    AlertsUnavailable(FetchError),
    /// Writing the output failed.
    Output(io::Error),
    /// Watch mode couldn't arrange to catch Ctrl-C, so it couldn't end cleanly
    /// (BRD-11). It doesn't start.
    Interrupt(ctrlc::Error),
}

impl CliError {
    /// The process's exit code for this error (OUT-5).
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        match self {
            // A reader that stops early, as `subway search st | head` does, isn't a
            // failure.
            CliError::Output(error) if error.kind() == io::ErrorKind::BrokenPipe => 0,
            CliError::AmbiguousStation { .. }
            | CliError::PickOneTrain(_)
            | CliError::FavoriteOfSeveralStations { .. }
            | CliError::NoDefault { .. }
            | CliError::SeveralEntries { .. }
            | CliError::SeveralNamed { .. }
            | CliError::WalkForSeveral { .. }
            | CliError::BellWithoutWatch
            | CliError::EmptyName
            | CliError::LongName
            | CliError::ReservedName { .. }
            | CliError::HiddenCharacters { .. }
            | CliError::StopIdName { .. }
            | CliError::OptionName { .. }
            | CliError::DirectionWithoutTarget { .. }
            | CliError::BellBothWays { .. } => EXIT_USAGE,
            CliError::NoStation { .. }
            | CliError::NoSearchResults { .. }
            | CliError::NoFavorite { .. }
            | CliError::SkippedFavorite { .. }
            | CliError::DefaultSkipped { .. }
            | CliError::NotInFavorite { .. }
            | CliError::OnlyStation { .. }
            | CliError::HiddenFavorite { .. }
            | CliError::DefaultGone { .. }
            | CliError::DefaultHidden { .. }
            | CliError::NoTrainToFollow(_)
            | CliError::LineEndsThere(_)
            | CliError::NoTripId
            | CliError::TripNotFound { .. }
            | CliError::TripNotAtStation { .. }
            | CliError::Config(_)
            | CliError::FeedsUnavailable(_)
            | CliError::AlertsUnavailable(_)
            | CliError::Output(_)
            | CliError::Interrupt(_) => EXIT_FAILURE,
        }
    }

    /// The message for stderr, one [`Text`] per line before wrapping. Empty if there's
    /// nothing to say.
    #[must_use]
    pub fn message(&self) -> Vec<Text> {
        let bold = Style::new().bold();
        let plain = Style::new();
        match self {
            CliError::NoStation {
                query,
                favorite,
                favorites_skipped,
            } => {
                let mut message = line(&[("No station matches ", plain), (query, bold)]);
                if let Some(favorite) = favorite {
                    message.push(format!(" (favorite `{favorite}`)"), plain);
                }
                let suggestion = if *favorites_skipped {
                    ". If it's a favorite, see the note above; otherwise try a stop ID, or \
                     `subway search <words>`."
                } else {
                    ". Try a stop ID, or `subway search <words>`."
                };
                message.push(suggestion, plain);
                vec![message]
            }
            CliError::AmbiguousStation {
                query,
                stations,
                lines,
                favorite,
            } => ambiguous(query, stations, lines, favorite.as_ref()),
            CliError::NoSearchResults { accessible: false } => {
                vec![Text::from("No matching stations.")]
            }
            CliError::NoSearchResults { accessible: true } => {
                vec![Text::from("No matching accessible stations.")]
            }
            CliError::EmptyName
            | CliError::LongName
            | CliError::ReservedName { .. }
            | CliError::HiddenCharacters { .. }
            | CliError::StopIdName { .. }
            | CliError::OptionName { .. } => vec![self.name_message()],
            CliError::NoFavorite { name } => vec![line(&[
                ("No favorite named ", plain),
                (name, bold),
                (".", plain),
            ])],
            CliError::NotInFavorite { .. }
            | CliError::SkippedFavorite { .. }
            | CliError::OnlyStation { .. }
            | CliError::SeveralEntries { .. }
            | CliError::SeveralNamed { .. }
            | CliError::WalkForSeveral { .. } => vec![self.station_message()],
            CliError::BellBothWays { .. } => self.bell_message(),
            CliError::BellWithoutWatch => vec![Text::from(
                "--bell works only with --watch (-w), which keeps the board up to ring when \
                 a train gets close.",
            )],
            CliError::DirectionWithoutTarget {
                direction,
                upcoming,
            } => vec![direction_without_target(*direction, *upcoming)],
            CliError::HiddenFavorite { .. }
            | CliError::NoDefault { .. }
            | CliError::DefaultGone { .. }
            | CliError::DefaultSkipped { .. }
            | CliError::DefaultHidden { .. } => vec![self.default_message()],
            CliError::PickOneTrain(choices) => choices.message(),
            CliError::FavoriteOfSeveralStations { .. }
            | CliError::NoTrainToFollow(_)
            | CliError::LineEndsThere(_)
            | CliError::NoTripId
            | CliError::TripNotFound { .. }
            | CliError::TripNotAtStation { .. } => self.follow_message(),
            CliError::Config(error) => vec![Text::from(error.to_string())],
            CliError::FeedsUnavailable(failures) => vec![feeds_unavailable(failures)],
            CliError::AlertsUnavailable(reason) => vec![Text::from(format!(
                "Couldn't load service alerts ({reason}). Try again in a moment."
            ))],
            CliError::Output(error) if error.kind() == io::ErrorKind::BrokenPipe => Vec::new(),
            CliError::Output(error) => vec![Text::from(format!("Couldn't write output: {error}"))],
            CliError::Interrupt(error) => vec![Text::from(format!(
                "Couldn't start watching: Ctrl-C can't be caught ({error})."
            ))],
        }
    }

    /// The message for the errors about the name `fav add` was given: one line before
    /// wrapping.
    fn name_message(&self) -> Text {
        let bold = Style::new().bold();
        let plain = Style::new();
        match self {
            CliError::EmptyName => line(&[
                ("A favorite needs a name, such as ", plain),
                ("home", bold),
                (".", plain),
            ]),
            CliError::LongName => line(&[(
                &format!(
                    "A favorite's name can be at most {MAX_QUERY} characters; pick another name."
                ),
                plain,
            )]),
            CliError::ReservedName { name } => line(&[
                (name, bold),
                (" is a subway command; pick another name.", plain),
            ]),
            CliError::HiddenCharacters { found } => hidden_characters(found),
            CliError::OptionName { name } => line(&[
                (name, bold),
                (
                    " starts with -, so subway would read it as an option; pick another name.",
                    plain,
                ),
            ]),
            CliError::StopIdName { stop_id, station } => line(&[
                (stop_id, bold),
                (
                    &format!(
                        " is the stop ID of {station}, and a stop ID always means its station; \
                         pick another name."
                    ),
                    plain,
                ),
            ]),
            _ => Text::new(),
        }
    }

    /// The message for the errors about a favorite's stations: one line before
    /// wrapping.
    fn station_message(&self) -> Text {
        let bold = Style::new().bold();
        let plain = Style::new();
        match self {
            CliError::SkippedFavorite { name, removing } => {
                let why = if *removing {
                    "\" can't be removed while it's skipped (see the note above); delete it \
                     from the config file."
                } else {
                    "\" can't be used until it's fixed (see the note above)."
                };
                line(&[("The favorite \"", plain), (name, bold), (why, plain)])
            }
            CliError::NotInFavorite {
                name,
                station,
                stations,
            } => {
                let is = if stations.len() == 1 {
                    "its station is"
                } else {
                    "its stations are"
                };
                line(&[
                    (name, bold),
                    (
                        &format!(" doesn't have {station}; {is} {}.", listed(stations)),
                        plain,
                    ),
                ])
            }
            CliError::SeveralNamed {
                query,
                name,
                stations,
                by_lines,
                example,
            } => {
                let how = if *by_lines {
                    "with -l or by its stop ID"
                } else {
                    "by its stop ID"
                };
                let example = as_in(example.as_deref());
                line(&[
                    (query, bold),
                    (" could mean several stations of ", plain),
                    (name, bold),
                    (
                        &format!(": {}. Pick one {how}{example}.", listed(stations)),
                        plain,
                    ),
                ])
            }
            CliError::SeveralEntries {
                name,
                station,
                entries,
                example,
                lineless,
            } => {
                let lineless = if *lineless {
                    "; -l '' picks the one without lines"
                } else {
                    ""
                };
                let example = as_in(example.as_deref());
                line(&[
                    (name, bold),
                    (
                        &format!(
                            " has {station} more than once, with other lines: {}. Pick one \
                             with -l{example}{lineless}.",
                            listed(entries)
                        ),
                        plain,
                    ),
                ])
            }
            CliError::OnlyStation { name, station } => line(&[
                (&format!("{station} is the only station of "), plain),
                (name, bold),
                ("; remove the favorite with ", plain),
                (&format!("`subway fav rm {}`", name_argument(name)), plain),
                (" instead.", plain),
            ]),
            CliError::WalkForSeveral { name, stations } => line(&[
                ("--walk can't be used with ", plain),
                (name, bold),
                (
                    &format!(
                        ", which has {stations} stations, each with its own walking time. \
                         Leave it out, or change a station's {}.",
                        change_station(name, "direction")
                    ),
                    plain,
                ),
            ]),
            _ => Text::new(),
        }
    }

    /// The message for [`CliError::BellBothWays`]: one line before wrapping.
    fn bell_message(&self) -> Vec<Text> {
        let bold = Style::new().bold();
        let plain = Style::new();
        match self {
            CliError::BellBothWays {
                favorite: None,
                stations,
                ..
            } => vec![line(&[
                ("--bell rings for one direction, and ", plain),
                (&listed(stations), bold),
                (
                    " shows trains both ways. Pick one with -d up or -d down.",
                    plain,
                ),
            ])],
            CliError::BellBothWays {
                favorite: Some(name),
                stations,
                several: false,
                example,
            } => {
                let end = if example.is_some() {
                    ", or save one with the favorite:"
                } else {
                    "."
                };
                let mut lines = vec![line(&[
                    ("--bell rings for one direction, and ", plain),
                    (name, bold),
                    (
                        &format!(
                            " shows trains both ways at {}. Pick one with -d up or -d \
                             down{end}",
                            listed(stations)
                        ),
                        plain,
                    ),
                ])];
                // On a line of its own, and never wrapped, so it can be copied whole.
                if let Some(example) = example {
                    let mut command = Text::from("  ");
                    command.push_span(Span::atomic(example.as_str(), plain));
                    lines.push(command);
                }
                lines
            }
            CliError::BellBothWays {
                favorite: Some(name),
                stations,
                several: true,
                ..
            } => vec![line(&[
                (
                    "--bell rings for one direction at each station, and ",
                    plain,
                ),
                (name, bold),
                (
                    &format!(
                        " shows trains both ways at {}. Pick one for all of them with -d up \
                         or -d down, or save one for a station {}.",
                        listed(stations),
                        change_station(name, "walking time")
                    ),
                    plain,
                ),
            ])],
            _ => Vec::new(),
        }
    }

    /// The message for the errors about the default favorite, which `subway` alone
    /// shows: one line before wrapping.
    fn default_message(&self) -> Text {
        let bold = Style::new().bold();
        let plain = Style::new();
        match self {
            CliError::HiddenFavorite { name, station } => line(&[
                ("The favorite \"", plain),
                (name, bold),
                (
                    &format!(
                        "\" is hidden by {}, so it can't be the default. Rename it in the \
                         config file (`subway fav list` shows where) first.",
                        hider(name, station.as_deref())
                    ),
                    plain,
                ),
            ]),
            CliError::NoDefault {
                favorites_skipped: true,
            } => Text::from(
                "No station given, and the config file, which may name a default favorite, \
                 was skipped (see the note above). Name a station, as in \
                 `subway union sq -w`, or fix the file.",
            ),
            CliError::NoDefault {
                favorites_skipped: false,
            } => Text::from(
                "No station given, and there's no default favorite to show. Name a station, \
                 as in `subway union sq -w`, or make a favorite the default with \
                 `subway fav default <name>`.",
            ),
            CliError::DefaultGone {
                name,
                favorites_unreadable: true,
                ..
            } => line(&[
                ("The default favorite \"", plain),
                (name, bold),
                (
                    "\" can't be shown, since the favorites in the config file can't be read \
                     (see the note above). Name a station, as in `subway union sq -w`, or fix \
                     the file.",
                    plain,
                ),
            ]),
            CliError::DefaultGone {
                name,
                any_favorites,
                any_skipped,
                favorites_unreadable: false,
            } => {
                let fix = if *any_favorites {
                    "\" isn't one of your favorites. Make another one the default with \
                     `subway fav default <name>`, or clear it with \
                     `subway fav default --clear`."
                } else if *any_skipped {
                    "\" isn't one of your favorites, and those in the config file are skipped \
                     (`subway fav list` says why). Fix one, then make it the default with \
                     `subway fav default <name>`, or clear the default with \
                     `subway fav default --clear`."
                } else {
                    "\" isn't one of your favorites, and there are none yet. Save one with \
                     `subway fav add <name> <station>`, then make it the default with \
                     `subway fav default <name>`, or clear the default with \
                     `subway fav default --clear`."
                };
                line(&[
                    ("The default favorite \"", plain),
                    (name, bold),
                    (fix, plain),
                ])
            }
            CliError::DefaultSkipped { name } => line(&[
                ("The default favorite \"", plain),
                (name, bold),
                (
                    "\" can't be shown until it's fixed (see the note above). Name a station, \
                     as in `subway union sq -w`, or fix the favorite.",
                    plain,
                ),
            ]),
            CliError::DefaultHidden { name, station } => line(&[
                ("The default favorite \"", plain),
                (name, bold),
                (
                    &format!(
                        "\" is hidden by {}. Rename it as the note above says, then make it \
                         the default again with `subway fav default <name>`.",
                        hider(name, station.as_deref())
                    ),
                    plain,
                ),
            ]),
            _ => Text::new(),
        }
    }
}

impl CliError {
    /// The message for the errors of `subway follow` about the train it picks, one
    /// [`Text`] per line before wrapping.
    fn follow_message(&self) -> Vec<Text> {
        let bold = Style::new().bold();
        let plain = Style::new();
        match self {
            CliError::FavoriteOfSeveralStations {
                name,
                stations,
                example,
            } => vec![
                line(&[
                    (name, bold),
                    (
                        &if example.is_empty() {
                            format!(
                                " has {} stations; follow a train at one of them.",
                                stations.len()
                            )
                        } else {
                            format!(
                                " has {} stations; follow a train at one of them, as in \
                                 `{example}`.",
                                stations.len()
                            )
                        },
                        plain,
                    ),
                ]),
                Text::from(format!("  Stations: {}", listed(stations))),
            ],
            CliError::NoTrainToFollow(none) => vec![none.message()],
            CliError::LineEndsThere(end) => vec![end.message()],
            CliError::NoTripId => vec![Text::from(
                "That train has no trip ID in the MTA's data that subway can use, so it \
                 can't be followed. Try another with --next.",
            )],
            CliError::TripNotFound { trip_id, failures } => {
                let mut message = line(&[("Trip ", plain), (trip_id, bold)]);
                if failures.is_empty() {
                    message.push(" isn't in the MTA's realtime feeds", plain);
                } else {
                    message.push(
                        format!(
                            " isn't in the MTA's realtime feeds that loaded; couldn't load {}",
                            listed(failures)
                        ),
                        plain,
                    );
                }
                message.push(
                    ". It may have ended, or not be running yet. `subway <station> --trips` \
                     shows the trips due at a station.",
                    plain,
                );
                vec![message]
            }
            CliError::TripNotAtStation { trip_id, station } => vec![line(&[
                ("Trip ", plain),
                (trip_id, bold),
                (" doesn't stop at ", plain),
                (station, bold),
                (
                    " in the MTA's realtime feeds, so it can't be followed with that station \
                     as yours. `subway follow --trip` with the trip ID alone follows it.",
                    plain,
                ),
            ])],
            _ => Vec::new(),
        }
    }
}

/// How to change one of the several stations of the favorite `name`: with `subway fav
/// add --append`, giving its lines and its `other` setting again, or in the config file
/// for a name `fav add` refuses ([`refused_name`]).
fn change_station(name: &str, other: &str) -> String {
    if refused_name(name).is_some() {
        return "in the config file (`subway fav list` shows where)".to_owned();
    }
    format!(
        "with `subway fav add {} <station> -l <lines> -d <direction> --walk <minutes> \
         --append`, which replaces that station's entry, so give its lines and {other} again",
        shell_word(name)
    )
}

/// What hides the favorite `name`, for [`CliError::HiddenFavorite`] and
/// [`CliError::DefaultHidden`]: the command of that name, or if it's the stop ID of a
/// `station`, the stop ID, which always means its station.
fn hider(name: &str, station: Option<&str>) -> String {
    match station {
        Some(station) => format!(
            "the stop ID {}, which always means its station, {station}",
            name.trim().to_uppercase()
        ),
        None => format!("the command `subway {name}`"),
    }
}

/// The message for [`CliError::HiddenCharacters`]: what a favorite's name can't have,
/// and which of them this one has, `found`, by code point, since they don't show as
/// themselves, or would make the message misleading.
fn hidden_characters(found: &[char]) -> Text {
    let them = if found.len() == 1 { "it" } else { "them" };
    Text::from(format!(
        "A favorite's name can't have control characters, line breaks, bidi controls, \
         invisible characters or spaces other than the plain one, which let names that look \
         the same differ; this one has {}. Type the name again without {them}.",
        code_points(found)
    ))
}

/// The characters `found` in a name, listed by code point, as in `U+200B and U+00AD`.
pub(super) fn code_points(found: &[char]) -> String {
    let codes: Vec<String> = found
        .iter()
        .map(|&c| format!("U+{:04X}", u32::from(c)))
        .collect();
    listed(&codes)
}

/// The message for [`CliError::DirectionWithoutTarget`]: what `-d` needs, and an
/// example with lines, in `direction`, and with `--upcoming` if `upcoming`.
fn direction_without_target(direction: Direction, upcoming: bool) -> Text {
    // The direction as parsed, not as typed, which may have spaces around it.
    let direction = match direction {
        Direction::North => "up",
        Direction::South => "down",
    };
    let upcoming = if upcoming { " --upcoming" } else { "" };
    Text::from(format!(
        "-d needs a station, a favorite or lines to narrow down to one direction, as in \
         `subway alerts{upcoming} -l L -d {direction}`."
    ))
}

/// The message for feeds that all failed (ARR-2, OUT-6): why, then a suggestion to
/// check the connection if that's what the reasons point to.
///
/// If every feed failed for the same reason, that reason is given; otherwise each
/// distinct reason, once, in feed order. Checking the connection helps only when the
/// feeds couldn't be reached or timed out, so the suggestion is left out when any
/// other reason is among them: a server error or a missing CA certificates package
/// has nothing to do with the connection.
fn feeds_unavailable(failures: &[(&FeedSource, FetchError)]) -> Text {
    let mut reasons: Vec<&FetchError> = Vec::new();
    for (_, reason) in failures {
        if !reasons.contains(&reason) {
            reasons.push(reason);
        }
    }
    let mut message = "Couldn't load the MTA's realtime feeds".to_owned();
    if !reasons.is_empty() {
        let reasons: Vec<String> = reasons.iter().map(ToString::to_string).collect();
        message.push_str(" (");
        message.push_str(&reasons.join(", "));
        message.push(')');
    }
    message.push('.');
    let connection = !reasons.is_empty()
        && reasons
            .iter()
            .all(|reason| matches!(reason, FetchError::NoConnection | FetchError::TimedOut));
    if connection {
        message.push_str(" Check your connection and try again.");
    }
    Text::from(message)
}

/// The message for [`CliError::AmbiguousStation`]: the `stations` that `query` matches,
/// with their stop IDs, and how to pick one ([`how_to_pick`]). With `given` lines, it
/// says whether they stop at the stations, and if not, where they do
/// ([`stopping_elsewhere`]). For the station of a `favorite`, it names it.
fn ambiguous(
    query: &str,
    stations: &[&Complex],
    given: &[String],
    favorite: Option<&UnclearFavorite>,
) -> Vec<Text> {
    let bold = Style::new().bold();
    let plain = Style::new();
    let on_the_lines = stations.iter().all(|station| any_stops_at(given, station));
    let several = if given.is_empty() {
        " matches several stations:".to_owned()
    } else if on_the_lines {
        format!(" matches several stations on the {}:", listed(given))
    } else {
        format!(
            " matches several stations, and the {} normally stop at any of them:",
            dont(given)
        )
    };
    let saved = favorite.map_or_else(String::new, |favorite| {
        format!(" (favorite `{}`)", favorite.name)
    });
    let mut lines = vec![line(&[(query, bold), (&saved, plain), (&several, plain)])];
    for station in stations {
        let stop_id = format!("{:>4}", station.first_stop_id());
        let description = station.describe();
        lines.push(line(&[
            ("  ", plain),
            (&stop_id, bold),
            ("  ", plain),
            (&description, plain),
        ]));
    }
    if !given.is_empty() && !on_the_lines {
        lines.extend(stopping_elsewhere(query, given));
    }
    lines.push(match favorite {
        Some(favorite) => how_to_fix(favorite),
        None => how_to_pick(query, stations, given),
    });
    lines
}

/// How to pick one of the `stations` that `query` matches: by its stop ID or by adding a
/// word, with an example. With `given` lines, the example is words that name one of the
/// `stations` listed, since `86 st lex` would be one they don't stop at.
fn how_to_pick(query: &str, stations: &[&Complex], given: &[String]) -> Text {
    let bold = Style::new().bold();
    let plain = Style::new();
    if given.is_empty() {
        return line(&[
            (
                "Add a line, route or borough to narrow it down (e.g. ",
                plain,
            ),
            ("86 st lex", bold),
            ("), or use the stop ID on the left.", plain),
        ]);
    }
    match longer_name(query, stations, given) {
        Some((what, example)) => line(&[
            ("Use the stop ID on the left, or add ", plain),
            (what, plain),
            (" (e.g. ", plain),
            (&example, bold),
            (").", plain),
        ]),
        None => Text::from("Use the stop ID on the left."),
    }
}

/// `query` with words added that name one of the `stations` it matches, with the `given`
/// lines too, and what they are: the name of the line that the station is on, as the list
/// shows it, or else the rest of the station's name. The first of the `stations` that
/// has such words. `None` if none does, or `query` is no name to add to.
fn longer_name(
    query: &str,
    stations: &[&Complex],
    given: &[String],
) -> Option<(&'static str, String)> {
    if query.len() > MAX_EXAMPLE {
        return None;
    }
    let typed = normalize(query);
    let typed: Vec<&str> = typed.split(' ').collect();
    stations.iter().find_map(|station| {
        let names_it = |words: &String| {
            resolve_station_on(words, given)
                .is_ok_and(|named| named.first_stop_id() == station.first_stop_id())
        };
        // The last part of a line's name first, which is the most telling: the F's
        // Bergen St is on the 6th Av - Culver.
        let by_line = station
            .platforms
            .iter()
            .flat_map(|platform| platform.line.rsplit(" - "))
            .map(|part| format!("{query} {}", part.to_lowercase()))
            .find(names_it)
            .map(|words| ("the line's name after the station's", words));
        by_line.or_else(|| {
            let names = station.platforms.iter().map(|p| normalize(&p.name));
            names
                .map(|name| {
                    let rest = name.split(' ').filter(|word| !typed.contains(word));
                    format!("{query} {}", rest.collect::<Vec<_>>().join(" "))
                })
                .find(names_it)
                .map(|words| ("more of the station's name", words))
        })
    })
}

/// Where the `given` lines, which stop at none of the stations that `query` matches, do
/// stop, by a name with the same words: `116 st` with the A isn't Rockaway Park-Beach
/// 116 St, but could be meant so. So could a station that the words fit as well as those
/// listed, which had no room for it: `blv` with the E, Sutphin Blvd. A line of text for each of the lines, or for several
/// that stop at the same ones.
fn stopping_elsewhere(query: &str, given: &[String]) -> Vec<Text> {
    let words = format!(" {} ", normalize(query));
    let named = |platform: &&Platform| format!(" {} ", normalize(&platform.name)).contains(&words);
    let mut elsewhere: Vec<(Vec<String>, Vec<String>)> = Vec::new();
    for asked in given {
        let route = line_route(asked);
        let left_out = if query.len() > MAX_EXAMPLE {
            Vec::new()
        } else {
            best_where(query, |complex| complex.has_route(route))
        };
        let mut stops: Vec<String> = complexes()
            .iter()
            .filter_map(|complex| {
                let on_the_line = |platform: &&Platform| {
                    let mut routes = platform.routes.iter();
                    routes.any(|stopping| stopping == route)
                };
                let mut platforms = complex.platforms.iter().filter(on_the_line);
                if left_out.contains(&complex) {
                    platforms.next()
                } else {
                    platforms.find(named)
                }
            })
            .map(|platform| format!("{} ({})", platform.name, platform.stop_id))
            .collect();
        if stops.len() > MAX_POINTED_AT {
            let more = stops.len() - MAX_POINTED_AT;
            stops.truncate(MAX_POINTED_AT);
            stops.push(format!("{more} more"));
        }
        if stops.is_empty() {
            continue;
        }
        match elsewhere.iter_mut().find(|(_, others)| *others == stops) {
            Some((lines, _)) => lines.push(asked.clone()),
            None => elsewhere.push((vec![asked.clone()], stops)),
        }
    }
    elsewhere
        .iter()
        .map(|(lines, stops)| {
            let verb = if lines.len() == 1 { "stops" } else { "stop" };
            Text::from(format!(
                "The {} {verb} at {}.",
                listed(lines),
                listed(stops)
            ))
        })
        .collect()
}

/// How to fix `favorite`, whose station's name fits the several stations listed: by saving
/// it again by stop ID, or in the config file.
fn how_to_fix(favorite: &UnclearFavorite) -> Text {
    let bold = Style::new().bold();
    let plain = Style::new();
    let Some(command) = &favorite.save_again else {
        return line(&[
            (
                "Give it the stop ID of the one you mean, on the left, as its station in the \
                 config file (",
                plain,
            ),
            ("subway fav list", bold),
            (" shows where).", plain),
        ]);
    };
    let mut text = Text::from(
        "Save the favorite again with the stop ID of the one you mean, on the left, as in ",
    );
    text.push_span(Span::atomic(command.as_str(), bold))
        .push(".", plain);
    text
}

/// `lines` as the subject of what they don't do: `G doesn't`, `G and 7 don't`.
fn dont(lines: &[String]) -> String {
    let verb = if lines.len() == 1 { "doesn't" } else { "don't" };
    format!("{} {verb}", listed(lines))
}

/// `lines` as the subject of what they do, as a station's lines are listed: `L does`,
/// `4 5 6 do`.
fn does(lines: &[String]) -> String {
    let verb = if lines.len() == 1 { "does" } else { "do" };
    format!("{} {verb}", lines.join(" "))
}

/// The `example` command, if there's one, to end a sentence with.
fn as_in(example: Option<&str>) -> String {
    example.map_or_else(String::new, |command| format!(", as in `{command}`"))
}

/// `items` as a message lists them: `a`, `a and b`, `a, b and c`, or past
/// [`MAX_LISTED`] of them, the first that many and how many more there are.
pub(super) fn listed(items: &[String]) -> String {
    if items.len() > MAX_LISTED {
        return format!(
            "{} and {} more",
            items[..MAX_LISTED].join(", "),
            items.len() - MAX_LISTED
        );
    }
    match items.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        Some((last, _)) => last.clone(),
        None => String::new(),
    }
}

/// A line of text from pieces in their styles.
fn line(parts: &[(&str, Style)]) -> Text {
    let mut text = Text::new();
    for &(part, style) in parts {
        text.push(part, style);
    }
    text
}

impl From<ConfigError> for CliError {
    fn from(error: ConfigError) -> Self {
        CliError::Config(error)
    }
}

impl From<io::Error> for CliError {
    fn from(error: io::Error) -> Self {
        CliError::Output(error)
    }
}

/// Writes `error`'s message to `stderr` and returns the exit code to end the process
/// with (OUT-1, OUT-5).
///
/// Messages are wrapped to the stream's width, except those that name a file: a path
/// split across lines can't be copied whole.
pub fn report(error: &CliError, stderr: &mut Sink) -> ExitCode {
    let has_path = matches!(error, CliError::Config(_) | CliError::Output(_));
    for line in error.message() {
        let written = if has_path {
            stderr.line(&line)
        } else {
            stderr.wrapped(&line)
        };
        // Nothing more can be done if stderr is broken too.
        if written.is_err() {
            break;
        }
    }
    ExitCode::from(error.exit_code())
}

/// Writes `clap`'s message for a usage error, or the help or version it was asked
/// for, and returns the exit code to end the process with.
///
/// Errors go to stderr, help and the version to stdout, each in its stream's color
/// mode (OUT-1, OUT-2). Help asked for by giving no arguments goes to stdout too,
/// though it exits with [`EXIT_USAGE`] (CLI-3): the command was incomplete, so a
/// script that ran it shouldn't see success.
///
/// If the help or version can't be written to stdout, that's reported like any other
/// output error ([`CliError::Output`]): a message on stderr and exit code 1, so
/// `subway --help > file` on a full disk doesn't look like it worked. A reader that
/// went away (`subway --help | head -1`) isn't a failure, and says nothing (OUT-5).
pub fn report_usage(error: &clap::Error, output: &mut Output) -> ExitCode {
    let help = error.kind() == clap::error::ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand;
    let to_stderr = error.use_stderr() && !help;
    let sink = if to_stderr {
        &mut output.stderr
    } else {
        &mut output.stdout
    };
    // The text is already styled; the sink strips the styles if its stream gets no
    // colors. clap repeats values as they were typed, so anything else that could
    // control the terminal is taken out first (OUT-7).
    let text = terminal_safe(&error.render().ansi().to_string());
    let written = write!(sink, "{text}").and_then(|()| sink.flush());
    let code = ExitCode::from(u8::try_from(error.exit_code()).unwrap_or(EXIT_USAGE));
    match written {
        // Nothing more can be done if stderr is broken.
        Err(error) if !to_stderr && error.kind() != io::ErrorKind::BrokenPipe => {
            report(&CliError::Output(error), &mut output.stderr)
        }
        _ => code,
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::path::PathBuf;

    use std::collections::BTreeSet;

    use super::*;
    use crate::commands::target::resolve_station;
    use crate::feeds::FEEDS;
    use crate::render::ColorMode;

    /// Reports `error` to a buffer, returning what was written.
    fn reported(error: &CliError) -> String {
        let mut buffer = Vec::new();
        let _ = report(error, &mut Sink::new(&mut buffer, ColorMode::Off, 80));
        String::from_utf8(buffer).unwrap()
    }

    /// CLI-9, OUT-5: no match exits 1, suggesting a stop ID or a search.
    #[test]
    fn no_station() {
        let error = CliError::NoStation {
            query: "xyzzy".to_owned(),
            favorite: None,
            favorites_skipped: false,
        };
        assert_eq!(error.exit_code(), EXIT_FAILURE);
        assert_eq!(
            reported(&error),
            "No station matches xyzzy. Try a stop ID, or `subway search <words>`.\n"
        );
    }

    /// CLI-9, OUT-5: a favorite whose saved station matches nothing is named.
    #[test]
    fn no_station_for_favorite() {
        let error = CliError::NoStation {
            query: "Z99".to_owned(),
            favorite: Some("gone".to_owned()),
            favorites_skipped: false,
        };
        assert_eq!(error.exit_code(), EXIT_FAILURE);
        assert_eq!(
            reported(&error),
            "No station matches Z99 (favorite `gone`). Try a stop ID, or `subway search\n\
             <words>`.\n"
        );
    }

    /// CLI-9, CFG-3, OUT-5: with favorites skipped, no match points to the note about
    /// the config file in case a favorite was meant, then to a stop ID or a search.
    #[test]
    fn no_station_without_favorites() {
        let error = CliError::NoStation {
            query: "home".to_owned(),
            favorite: None,
            favorites_skipped: true,
        };
        assert_eq!(error.exit_code(), EXIT_FAILURE);
        assert_eq!(
            reported(&error),
            "No station matches home. If it's a favorite, see the note above; otherwise try a\n\
             stop ID, or `subway search <words>`.\n"
        );
    }

    /// CLI-10, OUT-5: an ambiguous name lists the stations with their stop IDs, and
    /// exits 2. Long lines wrap to the width.
    #[test]
    fn ambiguous_station() {
        let stations = ["626", "Q04"].map(|id| crate::stations::complex_for_stop(id).unwrap());
        let error = CliError::AmbiguousStation {
            query: "86 st".to_owned(),
            stations: stations.to_vec(),
            lines: Vec::new(),
            favorite: None,
        };
        assert_eq!(error.exit_code(), EXIT_USAGE);
        assert_eq!(
            reported(&error),
            "86 st matches several stations:\n\
             \x20  626  86 St [4 5 6] — Lexington Av, Manhattan\n\
             \x20  Q04  86 St [Q] — Second Av, Manhattan\n\
             Add a line, route or borough to narrow it down (e.g. 86 st lex), or use the stop\n\
             ID on the left.\n"
        );
    }

    /// CLI-10: with lines given, an ambiguous name says that they stop at every station
    /// listed, or at none, and doesn't ask for a line, but gives an example of a longer
    /// name of one of those.
    #[test]
    fn ambiguous_station_with_lines() {
        let first = |lines: &[&str]| {
            let stations = ["F20", "236"].map(|id| crate::stations::complex_for_stop(id).unwrap());
            let message = CliError::AmbiguousStation {
                query: "bergen st".to_owned(),
                stations: stations.to_vec(),
                lines: lines.iter().map(|&line| line.to_owned()).collect(),
                favorite: None,
            }
            .message();
            assert_eq!(
                message.last().unwrap().plain(),
                "Use the stop ID on the left, or add the line's name after the station's \
                 (e.g. bergen st culver)."
            );
            assert_eq!(message.len(), 4);
            message[0].plain()
        };
        assert_eq!(
            first(&["F", "2"]),
            "bergen st matches several stations on the F and 2:"
        );
        assert_eq!(
            first(&["L"]),
            "bergen st matches several stations, and the L doesn't normally stop at any of \
             them:"
        );
        assert_eq!(
            first(&["L", "7"]),
            "bergen st matches several stations, and the L and 7 don't normally stop at any \
             of them:"
        );
    }

    /// CLI-10: for every name that several stations share, with the lines of two of them
    /// and with a line that stops at none, the example in the message is a longer name
    /// that means one of the stations listed, with the same lines.
    #[test]
    fn examples_name_a_station_listed() {
        let names: BTreeSet<&str> = complexes()
            .iter()
            .flat_map(|complex| &complex.platforms)
            .flat_map(|platform| platform.name.split(['-', '/']))
            .collect();
        let (mut by_line, mut by_name) = (0, 0);
        for name in names {
            let Err(CliError::AmbiguousStation { stations, .. }) = resolve_station(name) else {
                continue;
            };
            let two = stations[..2]
                .iter()
                .map(|station| station.routes[0].clone());
            let routes = crate::stations::routes().iter();
            let mut none = routes.filter(|route| !stations.iter().any(|s| s.has_route(route)));
            let none = vec![(*none.next().unwrap()).to_owned()];
            for lines in [two.collect(), none] {
                let Err(error) = resolve_station_on(name, &lines) else {
                    continue;
                };
                let CliError::AmbiguousStation { stations, .. } = &error else {
                    panic!("{name}: {error:?}");
                };
                let last = error.message().last().unwrap().plain();
                let (what, example) = last
                    .strip_suffix(").")
                    .and_then(|last| last.split_once(" (e.g. "))
                    .unwrap_or_else(|| panic!("{name} {lines:?}: {last}"));
                if what.ends_with("or add the line's name after the station's") {
                    by_line += 1;
                } else {
                    assert!(
                        what.ends_with("or add more of the station's name"),
                        "{what}"
                    );
                    by_name += 1;
                }
                let meant = resolve_station_on(example, &lines).unwrap();
                assert!(
                    stations.contains(&meant),
                    "{example} {lines:?}: {}",
                    meant.describe()
                );
            }
        }
        assert!(by_line > 50 && by_name > 0, "{by_line} {by_name}");
        // Not searched for with a name longer than any station's.
        let long = format!("bay pkwy{}", " ".repeat(MAX_EXAMPLE));
        let message = resolve_station_on(&long, &["7".to_owned()]).unwrap_err();
        assert_eq!(
            message.message().last().unwrap().plain(),
            "Use the stop ID on the left."
        );
    }

    /// CLI-10: lines that stop at none of the stations listed, but at one whose name has
    /// the words after others, are said to stop there, which the words alone don't choose;
    /// with many such, the first three are named.
    #[test]
    fn where_the_lines_do_stop() {
        let said = |query: &str, lines: &[&str]| -> Vec<String> {
            let lines: Vec<String> = lines.iter().map(|&line| line.to_owned()).collect();
            let texts = stopping_elsewhere(query, &lines);
            texts.iter().map(Text::plain).collect()
        };
        assert_eq!(said("36 st", &["A"]), ["The A stops at Beach 36 St (H09)."]);
        assert_eq!(
            said("116 st", &["A", "S", "7"]),
            ["The A and S stop at Rockaway Park-Beach 116 St (H15)."]
        );
        assert_eq!(
            said("beach", &["B", "S"]),
            [
                "The B stops at Brighton Beach (D40).",
                "The S stops at Beach 90 St (H12), Beach 98 St (H13), Beach 105 St (H14) and 1 \
                 more.",
            ]
        );
        // One that the ten `Blvd`s listed leave out.
        assert_eq!(
            said("blv", &["E"]),
            ["The E stops at Sutphin Blvd-Archer Av-JFK Airport (G06)."]
        );
        // Only the platforms the line is at count, and only whole words.
        assert_eq!(said("8 st", &["1"]), Vec::<String>::new());
    }

    /// CLI-9, CLI-10: the query and stop IDs are bold, where the stream has colors.
    #[test]
    fn station_errors_in_color() {
        let error = CliError::NoStation {
            query: "xyzzy".to_owned(),
            favorite: None,
            favorites_skipped: false,
        };
        let lines = error.message();
        assert_eq!(
            lines[0].render(ColorMode::TrueColor),
            "No station matches \x1b[1mxyzzy\x1b[0m. Try a stop ID, or `subway search <words>`."
        );
    }

    /// CLI-17: removing a station a favorite doesn't have says which it has, the first
    /// ten of them and how many more; removing one it has several entries of says to
    /// pick one with `-l` (exit 2); and
    /// removing its only station says to remove the favorite instead; both exit 1.
    #[test]
    fn favorite_station_errors() {
        let stations = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect();
        for (error, expected) in [
            (
                CliError::NotInFavorite {
                    name: "commute".to_owned(),
                    station: "Court Sq".to_owned(),
                    stations: stations(&["Bedford Av", "G28", "Nassau Av"]),
                },
                "commute doesn't have Court Sq; its stations are Bedford Av, G28 and Nassau Av.",
            ),
            (
                CliError::NotInFavorite {
                    name: "many".to_owned(),
                    station: "Court Sq".to_owned(),
                    stations: (1..=12).map(|i| format!("S{i}")).collect(),
                },
                "many doesn't have Court Sq; its stations are S1, S2, S3, S4, S5, S6, S7, S8, \
                 S9, S10 and 2 more.",
            ),
            (
                CliError::NotInFavorite {
                    name: "home".to_owned(),
                    station: "Court Sq".to_owned(),
                    stations: stations(&["Bedford Av"]),
                },
                "home doesn't have Court Sq; its station is Bedford Av.",
            ),
            (
                CliError::OnlyStation {
                    name: "home".to_owned(),
                    station: "Bedford Av".to_owned(),
                },
                "Bedford Av is the only station of home; remove the favorite with \
                 `subway fav rm home` instead.",
            ),
        ] {
            assert_eq!(error.exit_code(), EXIT_FAILURE, "{error:?}");
            let lines = error.message();
            assert_eq!(lines.len(), 1, "{error:?}");
            assert_eq!(lines[0].plain(), expected);
        }
        // A station the favorite has more than once, without -l, is a usage error,
        // which says how to pick one without lines when there's one.
        for (lineless, end) in [
            (false, "`."),
            (true, "`; -l '' picks the one without lines."),
        ] {
            let error = CliError::SeveralEntries {
                name: "usq".to_owned(),
                station: "14 St-Union Sq".to_owned(),
                entries: stations(&["14 St-Union Sq (4 5 6)", "14 St-Union Sq (L)"]),
                example: Some("subway fav rm usq --station union sq -l 4,5,6".to_owned()),
                lineless,
            };
            assert_eq!(error.exit_code(), EXIT_USAGE);
            assert_eq!(
                error.message()[0].plain(),
                format!(
                    "usq has 14 St-Union Sq more than once, with other lines: 14 St-Union Sq \
                     (4 5 6) and 14 St-Union Sq (L). Pick one with -l, as in \
                     `subway fav rm usq --station union sq -l 4,5,6{end}"
                )
            );
        }
    }

    /// CLI-16, OUT-5: a favorite's name with characters that don't show as themselves
    /// is a usage error, exit 2, that names them by code point, rather than print
    /// them.
    #[test]
    fn hidden_characters_in_a_name() {
        let one = CliError::HiddenCharacters {
            found: vec!['\u{200b}'],
        };
        assert_eq!(one.exit_code(), EXIT_USAGE);
        assert_eq!(
            one.message()[0].plain(),
            "A favorite's name can't have control characters, line breaks, bidi controls, \
             invisible characters or spaces other than the plain one, which let names that \
             look the same differ; this one has U+200B. Type the name again without it."
        );
        let two = CliError::HiddenCharacters {
            found: vec!['\u{202e}', '\u{1b}'],
        };
        assert!(
            two.message()[0]
                .plain()
                .ends_with("this one has U+202E and U+001B. Type the name again without them."),
            "{:?}",
            two.message()
        );
    }

    /// CLI-16, OUT-5: a stop ID can't be a favorite's name, a usage error, exit 2, that
    /// says why, the name in bold.
    #[test]
    fn stop_id_name() {
        let error = CliError::StopIdName {
            stop_id: "L08".to_owned(),
            station: "Bedford Av".to_owned(),
        };
        assert_eq!(error.exit_code(), EXIT_USAGE);
        let lines = error.message();
        assert_eq!(lines.len(), 1);
        assert_eq!(
            lines[0].plain(),
            "L08 is the stop ID of Bedford Av, and a stop ID always means its station; pick \
             another name."
        );
        assert!(
            lines[0]
                .render(ColorMode::TrueColor)
                .starts_with("\x1b[1mL08\x1b[0m is"),
            "{lines:?}"
        );
    }

    /// CLI-16, OUT-5: a name starting with `-` is a usage error, exit 2, that says why.
    #[test]
    fn option_name() {
        let error = CliError::OptionName {
            name: "-w".to_owned(),
        };
        assert_eq!(error.exit_code(), EXIT_USAGE);
        assert_eq!(
            error.message()[0].plain(),
            "-w starts with -, so subway would read it as an option; pick another name."
        );
    }

    /// Lists in messages name every item up to ten, and past that, the first ten and
    /// how many more there are.
    #[test]
    fn listed_items() {
        let items = |count: usize| (1..=count).map(|i| format!("S{i}")).collect::<Vec<_>>();
        assert_eq!(listed(&[]), "");
        assert_eq!(listed(&items(1)), "S1");
        assert_eq!(listed(&items(2)), "S1 and S2");
        assert_eq!(
            listed(&items(10)),
            "S1, S2, S3, S4, S5, S6, S7, S8, S9 and S10"
        );
        assert_eq!(
            listed(&items(11)),
            "S1, S2, S3, S4, S5, S6, S7, S8, S9, S10 and 1 more"
        );
    }

    /// CLI-11: `--walk` with a favorite of several stations is a usage error, exit 2,
    /// that says how to give each station its walking time.
    #[test]
    fn walk_for_several_stations() {
        let error = CliError::WalkForSeveral {
            name: "commute".to_owned(),
            stations: 2,
        };
        assert_eq!(error.exit_code(), EXIT_USAGE);
        let lines = error.message();
        assert_eq!(lines.len(), 1);
        assert_eq!(
            lines[0].plain(),
            "--walk can't be used with commute, which has 2 stations, each with its own \
             walking time. Leave it out, or change a station's with `subway fav add commute \
             <station> -l <lines> -d <direction> --walk <minutes> --append`, which replaces \
             that station's entry, so give its lines and direction again."
        );
    }

    /// `--bell` where a station shows trains both ways is a usage error, exit 2, that
    /// says how to pick one direction: with -d, or for a favorite, saved with it; for a
    /// favorite of several stations, with -d for all of them or a direction saved for
    /// each station that has none. So is `--bell` without `--watch`.
    #[test]
    fn bell_both_ways() {
        let error = CliError::BellBothWays {
            favorite: None,
            stations: vec!["Bedford Av".to_owned()],
            several: false,
            example: None,
        };
        assert_eq!(error.exit_code(), EXIT_USAGE);
        let lines = error.message();
        assert_eq!(lines.len(), 1);
        assert_eq!(
            lines[0].plain(),
            "--bell rings for one direction, and Bedford Av shows trains both ways. Pick \
             one with -d up or -d down."
        );

        let error = CliError::BellBothWays {
            favorite: Some("home".to_owned()),
            stations: vec!["Bedford Av".to_owned()],
            several: false,
            example: Some("subway fav add home L08 -l L -d up --walk 3".to_owned()),
        };
        assert_eq!(error.exit_code(), EXIT_USAGE);
        let lines = error.message();
        assert_eq!(
            lines.iter().map(Text::plain).collect::<Vec<_>>(),
            [
                "--bell rings for one direction, and home shows trains both ways at Bedford \
                 Av. Pick one with -d up or -d down, or save one with the favorite:",
                "  subway fav add home L08 -l L -d up --walk 3",
            ]
        );
        // The command is never cut across lines, even on a narrow terminal.
        let mut out = Vec::new();
        let mut stderr = Sink::new(&mut out, crate::render::ColorMode::Off, 30);
        let _ = report(&error, &mut stderr);
        drop(stderr);
        let out = String::from_utf8(out).unwrap();
        assert!(
            out.lines()
                .any(|line| line.trim() == "subway fav add home L08 -l L -d up --walk 3"),
            "{out}"
        );

        let error = CliError::BellBothWays {
            favorite: Some("commute".to_owned()),
            stations: vec!["Bedford Av".to_owned(), "Nassau Av".to_owned()],
            several: true,
            example: None,
        };
        assert_eq!(error.exit_code(), EXIT_USAGE);
        assert_eq!(CliError::BellWithoutWatch.exit_code(), EXIT_USAGE);
        assert_eq!(
            CliError::BellWithoutWatch.message()[0].plain(),
            "--bell works only with --watch (-w), which keeps the board up to ring when a \
             train gets close."
        );
        let lines = error.message();
        assert_eq!(lines.len(), 1);
        assert_eq!(
            lines[0].plain(),
            "--bell rings for one direction at each station, and commute shows trains both \
             ways at Bedford Av and Nassau Av. Pick one for all of them with -d up or -d \
             down, or save one for a station with `subway fav add commute <station> -l \
             <lines> -d <direction> --walk <minutes> --append`, which replaces that \
             station's entry, so give its lines and walking time again."
        );
    }

    /// A favorite's name in a command meant to be copied is quoted for the shell where
    /// it isn't a plain word, so `my home` and `a;b` paste as the one name they are; in
    /// the prose around it, it's as saved.
    #[test]
    fn favorite_names_in_commands_are_quoted() {
        for (name, quoted) in [("my home", "'my home'"), ("a;b", "'a;b'"), ("home", "home")] {
            let only = CliError::OnlyStation {
                name: name.to_owned(),
                station: "Bedford Av".to_owned(),
            };
            assert_eq!(
                only.message()[0].plain(),
                format!(
                    "Bedford Av is the only station of {name}; remove the favorite with \
                     `subway fav rm {quoted}` instead."
                )
            );
            let walk = CliError::WalkForSeveral {
                name: name.to_owned(),
                stations: 2,
            };
            assert_eq!(
                walk.message()[0].plain(),
                format!(
                    "--walk can't be used with {name}, which has 2 stations, each with its own \
                     walking time. Leave it out, or change a station's with `subway fav add \
                     {quoted} <station> -l <lines> -d <direction> --walk <minutes> --append`, \
                     which replaces that station's entry, so give its lines and direction \
                     again."
                )
            );
            let bell = CliError::BellBothWays {
                favorite: Some(name.to_owned()),
                stations: vec!["Bedford Av".to_owned()],
                several: true,
                example: None,
            };
            assert!(
                bell.message()[0].plain().starts_with(&format!(
                    "--bell rings for one direction at each station, and {name} shows trains \
                     both ways at Bedford Av. Pick one for all of them with -d up or -d down, \
                     or save one for a station with `subway fav add {quoted} <station> "
                )),
                "{name}"
            );
        }
    }

    /// OUT-5: `-d` in `subway alerts` without a station, a favorite or `-l` is a usage
    /// error, exit 2, that says what it needs, with an example in the direction given,
    /// and with `--upcoming` if it was given.
    #[test]
    fn direction_without_target() {
        for (direction, upcoming, expected) in [
            (
                Direction::North,
                false,
                "-d needs a station, a favorite or lines to narrow down to one direction, \
                 as in `subway alerts -l L -d up`.",
            ),
            (
                Direction::South,
                true,
                "-d needs a station, a favorite or lines to narrow down to one direction, \
                 as in `subway alerts --upcoming -l L -d down`.",
            ),
        ] {
            let error = CliError::DirectionWithoutTarget {
                direction,
                upcoming,
            };
            assert_eq!(error.exit_code(), EXIT_USAGE);
            let lines = error.message();
            assert_eq!(
                lines.iter().map(Text::plain).collect::<Vec<_>>(),
                [expected]
            );
        }
    }

    /// A favorite named like a stop ID is hidden by it, as one named after a command is
    /// by the command, so it can't be the default, which is shown as if typed: the
    /// messages say which stop ID and station hide it, exit 1.
    #[test]
    fn favorites_hidden_by_a_stop_id() {
        let station = || Some("Bedford Av".to_owned());
        for (error, expected) in [
            (
                CliError::DefaultHidden {
                    name: "l08".to_owned(),
                    station: station(),
                },
                "The default favorite \"l08\" is hidden by the stop ID L08, which always means \
                 its station, Bedford Av. Rename it as the note above says, then make it the \
                 default again with `subway fav default <name>`.",
            ),
            (
                CliError::HiddenFavorite {
                    name: "l08".to_owned(),
                    station: station(),
                },
                "The favorite \"l08\" is hidden by the stop ID L08, which always means its \
                 station, Bedford Av, so it can't be the default. Rename it in the config file \
                 (`subway fav list` shows where) first.",
            ),
        ] {
            assert_eq!(error.exit_code(), EXIT_FAILURE, "{error:?}");
            assert_eq!(error.message()[0].plain(), expected);
        }
    }

    /// CLI-3, OUT-5: without a station or a default favorite, the error says how to
    /// set one, or to fix the config file if it was skipped, and exits 2 as a usage
    /// error. A default that's gone or hidden by a command says how to fix it, with
    /// the favorite's name in quotes, and exits 1, as `fav default` with a hidden
    /// favorite does. With no favorites at all, it says to save one first, or if
    /// there are some but they're skipped, to fix one, unless the favorites can't be
    /// read, when it points to the note about the file instead.
    #[test]
    fn default_favorite_errors() {
        let name = || "home".to_owned();
        let search = || "search".to_owned();
        let gone = |any_favorites, any_skipped, favorites_unreadable| CliError::DefaultGone {
            name: name(),
            any_favorites,
            any_skipped,
            favorites_unreadable,
        };
        for (error, code, expected) in [
            (
                CliError::NoDefault {
                    favorites_skipped: false,
                },
                EXIT_USAGE,
                "No station given, and there's no default favorite to show. Name a station, \
                 as in `subway union sq -w`, or make a favorite the default with \
                 `subway fav default <name>`.",
            ),
            (
                CliError::NoDefault {
                    favorites_skipped: true,
                },
                EXIT_USAGE,
                "No station given, and the config file, which may name a default favorite, \
                 was skipped (see the note above). Name a station, as in \
                 `subway union sq -w`, or fix the file.",
            ),
            (
                gone(true, false, false),
                EXIT_FAILURE,
                "The default favorite \"home\" isn't one of your favorites. Make another one \
                 the default with `subway fav default <name>`, or clear it with \
                 `subway fav default --clear`.",
            ),
            (
                gone(false, false, false),
                EXIT_FAILURE,
                "The default favorite \"home\" isn't one of your favorites, and there are none \
                 yet. Save one with `subway fav add <name> <station>`, then make it the \
                 default with `subway fav default <name>`, or clear the default with \
                 `subway fav default --clear`.",
            ),
            (
                gone(false, true, false),
                EXIT_FAILURE,
                "The default favorite \"home\" isn't one of your favorites, and those in the \
                 config file are skipped (`subway fav list` says why). Fix one, then make it \
                 the default with `subway fav default <name>`, or clear the default with \
                 `subway fav default --clear`.",
            ),
            (
                gone(false, false, true),
                EXIT_FAILURE,
                "The default favorite \"home\" can't be shown, since the favorites in the \
                 config file can't be read (see the note above). Name a station, as in \
                 `subway union sq -w`, or fix the file.",
            ),
            (
                CliError::DefaultSkipped { name: name() },
                EXIT_FAILURE,
                "The default favorite \"home\" can't be shown until it's fixed (see the note \
                 above). Name a station, as in `subway union sq -w`, or fix the favorite.",
            ),
            (
                CliError::DefaultHidden {
                    name: search(),
                    station: None,
                },
                EXIT_FAILURE,
                "The default favorite \"search\" is hidden by the command `subway search`. \
                 Rename it as the note above says, then make it the default again with \
                 `subway fav default <name>`.",
            ),
            (
                CliError::HiddenFavorite {
                    name: search(),
                    station: None,
                },
                EXIT_FAILURE,
                "The favorite \"search\" is hidden by the command `subway search`, so it can't \
                 be the default. Rename it in the config file (`subway fav list` shows where) \
                 first.",
            ),
        ] {
            assert_eq!(error.exit_code(), code, "{error:?}");
            let lines = error.message();
            assert_eq!(lines.len(), 1, "{error:?}");
            assert_eq!(lines[0].plain(), expected);
        }
        // The favorite's name is bold too, where the stream has colors.
        let lines = gone(true, false, false).message();
        assert!(
            lines[0]
                .render(ColorMode::TrueColor)
                .starts_with("The default favorite \"\x1b[1mhome\x1b[0m\" isn't"),
            "{:?}",
            lines[0]
        );
    }

    /// OUT-5, CFG-3: a broken config file says where it's broken, and exits 1.
    #[test]
    fn config_errors() {
        let error = CliError::from(ConfigError::Malformed {
            path: PathBuf::from("config.toml"),
            position: Some((3, 7)),
            message: "expected `=`".to_owned(),
        });
        assert_eq!(error.exit_code(), EXIT_FAILURE);
        assert_eq!(
            reported(&error),
            "config.toml isn't valid TOML at line 3, column 7: expected `=`\n"
        );

        // Not wrapped, so the path can be copied whole.
        let path = PathBuf::from("/a-long-directory-name".repeat(5)).join("config.toml");
        let error = CliError::from(ConfigError::Malformed {
            path: path.clone(),
            position: None,
            message: "expected `=`".to_owned(),
        });
        assert_eq!(
            reported(&error),
            format!("{} isn't valid TOML: expected `=`\n", path.display())
        );
    }

    /// Every feed failing, with `reasons` given to the feeds in feed order.
    fn all_failed(reasons: &[FetchError]) -> CliError {
        CliError::FeedsUnavailable(FEEDS.iter().zip(reasons.iter().cloned()).collect())
    }

    /// ARR-2, OUT-5, OUT-6: no trip feed loaded exits 1, saying why. If the feeds
    /// couldn't be reached or timed out, it suggests checking the connection.
    #[test]
    fn feeds_unavailable() {
        let error = all_failed(&vec![FetchError::NoConnection; 8]);
        assert_eq!(error.exit_code(), EXIT_FAILURE);
        assert_eq!(
            reported(&error),
            "Couldn't load the MTA's realtime feeds (no connection). Check your connection\n\
             and try again.\n"
        );
        let error = all_failed(&vec![FetchError::TimedOut; 8]);
        assert_eq!(
            error.message()[0].plain(),
            "Couldn't load the MTA's realtime feeds (timed out). Check your connection and \
             try again."
        );
        let error = all_failed(&[
            FetchError::TimedOut,
            FetchError::NoConnection,
            FetchError::TimedOut,
        ]);
        assert_eq!(
            error.message()[0].plain(),
            "Couldn't load the MTA's realtime feeds (timed out, no connection). Check your \
             connection and try again."
        );
    }

    /// ARR-2, OUT-5, OUT-6: feeds that all failed for another reason say so, without
    /// blaming the connection.
    #[test]
    fn feeds_unavailable_not_the_connection() {
        for (reason, expected) in [
            (
                FetchError::MissingCertificates,
                "Couldn't load the MTA's realtime feeds (no CA certificates on this system; \
                 install its CA certificates package, such as ca-certificates).",
            ),
            (
                FetchError::Tls,
                "Couldn't load the MTA's realtime feeds (secure connection failed).",
            ),
            (
                FetchError::Http(503),
                "Couldn't load the MTA's realtime feeds (HTTP 503).",
            ),
            (
                FetchError::Http(429),
                "Couldn't load the MTA's realtime feeds (HTTP 429).",
            ),
            (
                FetchError::BadData,
                "Couldn't load the MTA's realtime feeds (bad data).",
            ),
        ] {
            let error = all_failed(&vec![reason; 8]);
            assert_eq!(error.exit_code(), EXIT_FAILURE);
            assert_eq!(error.message()[0].plain(), expected);
        }
    }

    /// ARR-2, OUT-6: feeds that failed for different reasons list each reason once,
    /// in feed order, and the connection is suggested only if every reason points to
    /// it.
    #[test]
    fn feeds_unavailable_mixed_reasons() {
        let error = all_failed(&[
            FetchError::Http(503),
            FetchError::TimedOut,
            FetchError::Http(503),
            FetchError::Http(429),
            FetchError::TimedOut,
        ]);
        assert_eq!(error.exit_code(), EXIT_FAILURE);
        assert_eq!(
            error.message()[0].plain(),
            "Couldn't load the MTA's realtime feeds (HTTP 503, timed out, HTTP 429)."
        );
        // Some feed always fails when all do, but with none, the message still reads
        // well.
        assert_eq!(
            CliError::FeedsUnavailable(Vec::new()).message()[0].plain(),
            "Couldn't load the MTA's realtime feeds."
        );
    }

    /// CLI-14, OUT-5, OUT-6: alerts that can't be loaded exit 1, with the reason.
    #[test]
    fn alerts_unavailable() {
        let error = CliError::AlertsUnavailable(FetchError::Http(503));
        assert_eq!(error.exit_code(), EXIT_FAILURE);
        assert_eq!(
            reported(&error),
            "Couldn't load service alerts (HTTP 503). Try again in a moment.\n"
        );
    }

    /// BRD-11, OUT-5: watch mode that can't catch Ctrl-C doesn't start, and exits 1.
    #[test]
    fn interrupt() {
        let error = CliError::Interrupt(ctrlc::Error::MultipleHandlers);
        assert_eq!(error.exit_code(), EXIT_FAILURE);
        assert!(
            reported(&error).starts_with("Couldn't start watching: Ctrl-C can't be caught ("),
            "{}",
            reported(&error)
        );
    }

    /// A stream that fails every write with an error of this kind.
    struct Failing(io::ErrorKind);

    impl Write for Failing {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(self.0, "no space left"))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// Reports the usage "error" for `args` with stdout failing with `kind`, returning
    /// the exit code and what was written to stderr.
    fn usage_reported(args: &[&str], kind: io::ErrorKind) -> (ExitCode, String) {
        let args = args.iter().map(std::ffi::OsString::from);
        let error = crate::cli::parse(args, 80, || false).unwrap_err();
        let mut stderr = Vec::new();
        let mut output = Output {
            stdout: Sink::new(Failing(kind), ColorMode::Off, 80),
            stderr: Sink::new(&mut stderr, ColorMode::Off, 80),
        };
        let code = report_usage(&error, &mut output);
        drop(output);
        (code, String::from_utf8(stderr).unwrap())
    }

    /// OUT-5, CLI-7: help or a version that can't be written, on a full disk say, is a
    /// failure with a message, except when the reader has gone away, which says
    /// nothing; `--help` and `--version` then still exit 0, and help for no arguments
    /// 2 (CLI-3).
    #[test]
    fn usage_output_errors() {
        for args in [
            &["subway", "--help"][..],
            &["subway", "--version"],
            &["subway"],
        ] {
            assert_eq!(
                usage_reported(args, io::ErrorKind::StorageFull),
                (
                    ExitCode::from(EXIT_FAILURE),
                    "Couldn't write output: no space left\n".to_owned()
                ),
                "{args:?}"
            );
        }
        for (args, code) in [
            (&["subway", "--help"][..], 0),
            (&["subway", "--version"], 0),
            (&["subway"], EXIT_USAGE),
        ] {
            assert_eq!(
                usage_reported(args, io::ErrorKind::BrokenPipe),
                (ExitCode::from(code), String::new()),
                "{args:?}"
            );
        }
    }

    /// OUT-5: output that can't be written is a failure, except when the reader has
    /// gone away, which says nothing and exits 0.
    #[test]
    fn output_errors() {
        let error = CliError::from(io::Error::other("disk full"));
        assert_eq!(error.exit_code(), EXIT_FAILURE);
        assert_eq!(reported(&error), "Couldn't write output: disk full\n");

        let error = CliError::from(io::Error::from(io::ErrorKind::BrokenPipe));
        assert_eq!(error.exit_code(), 0);
        assert_eq!(reported(&error), "");
    }
}
