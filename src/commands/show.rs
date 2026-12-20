//! `subway show`: the board of upcoming trains at a station (CLI-11).
//!
//! Each board needs all eight trip feeds and, unless `--no-alerts` is given, the
//! service alerts. They're fetched at the same time, so the alerts add nothing to the
//! wait (ALR-8). A feed or the alerts failing doesn't stop the board: it shows what
//! loaded and says what didn't. Only when no feed at all loads is there nothing to
//! show (ARR-2).
//!
//! A favorite of several stations gets a board for each, one above the other
//! ([`draw_boards`]), all from the same fetch. Each flags its own directions with ⚠,
//! and the last ends with the warnings and the alerts of every station, each once
//! ([`Relevant::merge`]), since they'd be the same under each.
//!
//! # Watch mode
//!
//! With `--watch`, the board is fetched and drawn again every `--interval` seconds
//! until Ctrl-C (BRD-11). On a terminal each board replaces the last, with the cursor
//! hidden; anywhere else, each follows the last after a blank line
//! ([`Screen`](crate::term::Screen)). The
//! alerts are kept between boards and fetched again only every few minutes, and if
//! that fails, the last ones that loaded are still shown (ALR-8).
//!
//! Ctrl-C ends watching with exit code 0, leaving the last board on the screen and
//! the cursor visible. So do `SIGTERM`, what `kill` and `timeout` send, and `SIGHUP`
//! on Unix, which would otherwise end the process at once and leave the cursor hidden
//! in a terminal that may still be in use. On a terminal, the signal is caught on a
//! thread of its own, which
//! waits for a board being drawn to be finished, so the last board is never left half
//! drawn; it doesn't wait for feeds being fetched, which can take up to their 10
//! second timeout.
//!
//! Ctrl-Z on Unix shows the cursor before the program stops, so the shell has one,
//! and when it's continued with `fg`, the screen is cleared and the board drawn again
//! from the top, since the shell's lines are where it would have moved back to.
//!
//! With `--bell`, a board that shows a train come within reach rings the terminal's
//! bell, once for each train ([`should_ring`]), when stdout is a terminal. It needs one
//! direction at every station, given or the only one the station shows
//! ([`CliError::BellBothWays`]), and looks as far ahead as it needs, whatever the
//! board's `--window`. On a terminal, the board's footer says where the bell stands
//! ([`status`]): counting down, set, or rung, and for which train.
//!
//! A refresh where no feed loads doesn't end watching: the board is drawn again from
//! the last feeds that loaded, with the minutes counted from the current time, so
//! trains that have left drop off, and a warning says the feeds are being retried.
//! As that data ages, the board also says how old it is (ARR-7). Only if no feed has
//! loaded since watching began does it end, as a single board would, with exit
//! code 1 (ARR-2).
//!
//! # JSON
//!
//! With `--json`, the board is printed as [JSON](json::Board) instead: one object on
//! one line, from the same data: the trains, the ⚠ on a direction, the alerts and the
//! warnings, and the notes written to stderr too; for a favorite of several stations,
//! each station's board. It lists every alert in full, as `subway alerts` does,
//! rather than the board's first four cut to two lines, and gives when they start as
//! a time rather than as the board words it. With
//! `--watch`, each refresh prints one more line (JSON Lines), even on a terminal:
//! nothing is redrawn in place. Errors are the same as without `--json`, on stderr.

use std::io::Write as _;
use std::time::{Duration, Instant};

use jiff::SignedDuration;

use super::output::note;
use super::target::{Stop, Target, Uses, Walk, find_target, read_config};
use super::watch::{Frame, watch, watch_json};
use super::{CliError, Output, source};
use crate::alerts::{Alert, AlertCache, Relevant, board_routes, relevant};
use crate::arrivals::{
    Arrival, Filter, first_after, line_names, line_route, stale_minutes, upcoming,
};
use crate::bell::{Rung, Status, Watched, should_ring, status};
use crate::cli::ShowArgs;
use crate::config::Settings;
use crate::direction::Direction;
use crate::feeds::{FeedSet, FeedSource, FetchError};
use crate::json::{self, FailedFeed};
use crate::render::{Board, Text, draw_boards};
use crate::time::Timestamp;

/// Shows the board for the station or favorite in `args`, or with `--json`, prints it
/// as JSON. Without a station, it's the default favorite's board, as if its name had
/// been typed ([`UserConfig::default_favorite`](super::target::UserConfig::default_favorite)).
///
/// # Errors
///
/// [`CliError::BellWithoutWatch`] for `--bell` without `--watch`, the station errors of
/// [`find_target`], the default favorite's errors without a station,
/// [`CliError::BellBothWays`] for `--bell` where a station shows both directions,
/// [`CliError::FeedsUnavailable`] if no trip feed loads, and
/// [`CliError::Output`]. In watch mode, also [`CliError::Interrupt`]; it never ends
/// with `Ok`, since Ctrl-C ends the process. A config file that can't be read isn't an
/// error: the board is shown after a note on stderr (CFG-3). Neither is a setting
/// that's left out, which gets a note too.
pub fn run(args: &ShowArgs, output: &mut Output) -> Result<(), CliError> {
    if args.bell.is_some() && !args.watch {
        return Err(CliError::BellWithoutWatch);
    }
    let mut config = read_config(Uses::FavoritesAndSettings, &mut output.stderr);
    let settings = config.settings(&mut output.stderr);
    let query = match args.query() {
        Some(query) => query,
        None => config.default_favorite()?,
    };
    let favorite = config.is_favorite(&query);
    let terminal = output
        .stdout
        .stream()
        .is_some_and(crate::term::Stream::is_terminal);
    let walk = Walk::Used(args.walk);
    let target = find_target(&query, &args.filters, walk, config, &mut output.stderr)?;
    let mut sources = Sources::new(args, &settings);
    if let Some(minutes) = args.bell {
        let directions = bell_directions(&query, &target, favorite)?;
        sources.bell = Some(Bell {
            minutes,
            directions,
            rung: Rung::new(),
            line: terminal,
        });
        if let Some(interval) = sources.interval
            && let Some(warning) = slow_bell(minutes, interval)
        {
            // Off a terminal the bell never rings, so there's nothing to miss. Nothing
            // more can be done if stderr is broken, and the board can still be shown.
            if terminal {
                let _ = output.stderr.wrapped(&warning);
            }
        }
    }
    let request = Request {
        target: &target,
        window_minutes: args.window_minutes(&settings),
        hint: &args.alerts_hint(&query),
        trips: args.trips,
    };
    if args.json {
        return match sources.interval {
            Some(interval) => watch_json(interval, &mut output.stdout, || {
                Ok(Frame {
                    content: request.json(&mut sources)?,
                    last: false,
                    bell: false,
                })
            }),
            None => Ok(output.stdout.write_all(&request.json(&mut sources)?)?),
        };
    }
    if let Some(interval) = sources.interval {
        return watch(interval, &mut output.stdout, |width| {
            request.board(&mut sources, width)
        });
    }
    for line in request.board(&mut sources, output.stdout.width())?.content {
        output.stdout.line(&line)?;
    }
    Ok(())
}

/// The direction `--bell` rings for at each station of `target`, which `query` names,
/// a `favorite` or not: the one given with `-d` or saved with the favorite, or else
/// the only one the station shows ([`shown_direction`]), as at the end of a line. It
/// rings for one platform's trains, since a bell for either would help no one. `None`
/// for a station whose platforms serve none of the lines asked for, which shows no
/// direction: whatever train comes there, rerouted, counts.
///
/// # Errors
///
/// [`CliError::BellBothWays`] if a station shows both directions, naming each such
/// station once, and the favorite if `query` is one.
fn bell_directions(
    query: &str,
    target: &Target,
    favorite: bool,
) -> Result<Vec<Option<Direction>>, CliError> {
    let mut both = Vec::new();
    let directions = target
        .stops
        .iter()
        .map(|stop| match stop.direction {
            Some(direction) => Some(direction),
            None => match shown_direction(stop) {
                Shown::One(direction) => Some(direction),
                Shown::Neither => None,
                Shown::Both => {
                    if !both.contains(&stop.station.name) {
                        both.push(stop.station.name.clone());
                    }
                    None
                }
            },
        })
        .collect();
    if both.is_empty() {
        return Ok(directions);
    }
    let name = query.to_lowercase();
    let example = match target.stops.as_slice() {
        [stop] if favorite => Some(save_with_direction(&name, stop)),
        _ => None,
    };
    Err(CliError::BellBothWays {
        favorite: favorite.then_some(name),
        stations: both,
        several: target.stops.len() > 1,
        example,
    })
}

/// A command that saves the favorite `name`, of the one station `stop`, again with a
/// direction, for [`CliError::BellBothWays`]: by the station's stop ID, with the stop's
/// lines and walking time, so they're kept, as `subway fav add home L08 -l L -d up
/// --walk 3`. `fav add` replaces the favorite whole, so they have to be given again.
/// The name is quoted for the shell where it isn't a plain word ([`shell_word`]), as
/// `subway fav add 'my home' L08 -d up`.
fn save_with_direction(name: &str, stop: &Stop) -> String {
    let mut command = format!(
        "subway fav add {} {}",
        shell_word(name),
        stop.station.first_stop_id()
    );
    if !stop.lines.is_empty() {
        command.push_str(" -l ");
        command.push_str(&stop.lines.join(","));
    }
    command.push_str(" -d up");
    if let Some(walk) = stop.walk.filter(|&walk| walk > 0) {
        command.push_str(" --walk ");
        command.push_str(&walk.to_string());
    }
    command
}

/// `word` as a shell would take it as one argument: as it is if it's made only of
/// letters, digits and `-_.,+@%/:=`, which no shell treats specially, and otherwise in
/// single quotes, each single quote in it written `'\''`, so a name with a space, a
/// `;` or a `$` is copied as the one word it is.
fn shell_word(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.,+@%/:=".contains(c));
    if plain {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// Which directions a board for `stop` without a direction shows headings for, as
/// [`Board::sections`] does from the platforms' signs: those of the platforms that
/// serve the stop's lines, or all of them without lines. A station at the end of a
/// line has no sign for the onward direction, so it shows one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    /// Both.
    Both,
    /// Only this one.
    One(Direction),
    /// Neither: no platform there serves the lines.
    Neither,
}

/// The directions a board for `stop` shows when no direction is asked for ([`Shown`]).
fn shown_direction(stop: &Stop) -> Shown {
    let lines = line_names(stop.lines.iter().map(String::as_str));
    let routes: Vec<&str> = lines.iter().map(|line| line_route(line)).collect();
    let signed = |direction| {
        stop.station
            .platforms
            .iter()
            .filter(|platform| {
                routes.is_empty()
                    || platform
                        .routes
                        .iter()
                        .any(|route| routes.contains(&route.as_str()))
            })
            .any(|platform| !platform.label(direction).is_empty())
    };
    match (signed(Direction::North), signed(Direction::South)) {
        (true, true) => Shown::Both,
        (true, false) => Shown::One(Direction::North),
        (false, true) => Shown::One(Direction::South),
        (false, false) => Shown::Neither,
    }
}

/// A note for when watch mode refreshes every `interval`, too seldom for `--bell` at
/// `minutes`: a train stays within reach for about one minute more than that, as the
/// minutes shown are rounded down, so one can come within reach and leave it between
/// two refreshes without ringing. `None` if refreshes are often enough.
fn slow_bell(minutes: u32, interval: Duration) -> Option<Text> {
    let reach = u64::from(minutes) + 1;
    let seconds = interval.as_secs();
    (seconds > reach * 60).then(|| {
        note(&format!(
            "Refreshing every {seconds} s, a train can come within reach of --bell \
             {minutes} and leave it between two refreshes, about {reach} minutes, without \
             ringing. Use --interval {} or less, or give --bell more minutes.",
            reach * 60
        ))
    })
}

/// What a board is asked to show: everything but the data, which is fetched anew for
/// each board.
struct Request<'a> {
    /// The station, lines and direction.
    target: &'a Target,
    /// How many minutes ahead to show trains (`--window`).
    window_minutes: u32,
    /// The command that lists all the alerts for this board (CLI-12).
    hint: &'a str,
    /// Whether to give each train's trip ID (`--trips`, [`Board::trips`]).
    trips: bool,
}

/// What boards are drawn from, kept from one board to the next in watch mode.
struct Sources {
    /// The service alerts, fetched only when due for a refresh, with the last good
    /// copy kept if a fetch fails (ALR-8); `None` with `--no-alerts`.
    alerts: Option<AlertCache>,
    /// The last trip feeds of which at least one loaded, if any have.
    feeds: Option<FeedSet>,
    /// How often watch mode refreshes the board; `None` for a single board.
    interval: Option<Duration>,
    /// The bell of `--bell`, if it was given.
    bell: Option<Bell>,
}

/// The bell of `--bell`, kept from one board to the next in watch mode.
struct Bell {
    /// How many minutes before the rider has to leave a train rings it.
    minutes: u32,
    /// The direction it rings for at each of the target's stations, in order
    /// ([`bell_directions`]).
    directions: Vec<Option<Direction>>,
    /// The trains that have rung it.
    rung: Rung,
    /// Whether the board says where it stands ([`status`]): only when stdout is a
    /// terminal, the only place it rings.
    line: bool,
}

impl Bell {
    /// The trains the bell can ring for at each of `stops` at `now`, from `feeds`: on
    /// the stop's lines, in the direction it rings for there, due within the board's
    /// window, `window_minutes`, or if it's further, within the stop's walking time
    /// plus the bell's minutes, and a minute more, as the minutes shown are rounded
    /// down. So a bell that counts from a long walk still sees the trains it rings for,
    /// though the board doesn't show them.
    fn candidates(
        &self,
        stops: &[Stop],
        feeds: &FeedSet,
        now: Timestamp,
        window_minutes: u32,
    ) -> Vec<Vec<Arrival>> {
        stops
            .iter()
            .zip(&self.directions)
            .map(|(stop, direction)| {
                let reach = stop.walk.unwrap_or(0) + self.minutes + 1;
                let window = SignedDuration::from_mins(window_minutes.max(reach).into());
                let platforms: Vec<&str> = stop.station.stop_ids().collect();
                let filter = Filter {
                    lines: stop.lines.clone(),
                    direction: *direction,
                };
                upcoming(feeds.messages(), &platforms, now, window, &filter)
            })
            .collect()
    }

    /// Whether the bell rings at `now`, with `candidates`, the trains it can ring for
    /// at each of `stops` ([`Bell::candidates`]): whether one has come within reach,
    /// counting each station's walking time ([`should_ring`]). Those that have are
    /// remembered, so they don't ring again. With where it stands then, if the board
    /// says so ([`status`]).
    fn ring<'a>(
        &mut self,
        stops: &'a [Stop],
        candidates: &'a [Vec<Arrival>],
        now: Timestamp,
    ) -> (bool, Option<Status<'a>>) {
        let watched: Vec<Watched> = stops
            .iter()
            .zip(candidates)
            .map(|(stop, arrivals)| Watched {
                station: &stop.station.name,
                arrivals,
                walk: stop.walk,
            })
            .collect();
        let (ringing, rung) =
            should_ring(&watched, self.minutes, now, std::mem::take(&mut self.rung));
        self.rung = rung;
        let line = self
            .line
            .then(|| status(&watched, self.minutes, now, &self.rung));
        (!ringing.is_empty(), line)
    }
}

impl Sources {
    /// What the boards `args` ask for are drawn from, before anything is fetched:
    /// alerts unless `--no-alerts`, or `alerts = false` in `settings`, leaves them out,
    /// and with `--watch`, the interval from `--interval`, or else `settings` (CLI-11).
    /// The bell of `--bell` is set once the target's directions are known.
    fn new(args: &ShowArgs, settings: &Settings) -> Self {
        Sources {
            alerts: args.show_alerts(settings).then(AlertCache::new),
            feeds: None,
            interval: args
                .watch
                .then(|| Duration::from_secs(args.interval_seconds(settings))),
            bell: None,
        }
    }
}

impl Request<'_> {
    /// Fetches the trip feeds and, if `sources` keeps alerts, the alerts, both at once,
    /// and draws the boards `width` columns wide, one for each station (CLI-11), as a
    /// frame that rings the bell if `sources` has one that a train rings
    /// ([`frame`](Request::frame)).
    ///
    /// # Errors
    ///
    /// [`view`](Request::view)'s.
    fn board(&self, sources: &mut Sources, width: usize) -> Result<Frame<Vec<Text>>, CliError> {
        let (feeds, alerts) = fetch(sources.alerts.as_mut());
        self.frame(sources, feeds, alerts, source::now(), width)
    }

    /// Fetches the trip feeds and alerts as [`board`](Request::board) does, and gives
    /// the board as a line of JSON (CLI-11).
    ///
    /// # Errors
    ///
    /// [`to_json`](Request::to_json)'s.
    fn json(&self, sources: &mut Sources) -> Result<Vec<u8>, CliError> {
        let (feeds, alerts) = fetch(sources.alerts.as_mut());
        self.to_json(sources, feeds, alerts, source::now())
    }

    /// Draws the boards `width` columns wide at `now`, one above the other
    /// ([`draw_boards`]), from the trip feeds just `fetched` and the `alerts`, if
    /// they're shown: the alerts, or why there are none. The frame rings the bell if
    /// `sources` has one that a train on the boards rings. It's never the last: a
    /// board is watched until Ctrl-C.
    ///
    /// # Errors
    ///
    /// [`view`](Request::view)'s.
    fn frame(
        &self,
        sources: &mut Sources,
        fetched: FeedSet,
        alerts: Option<Result<Vec<Alert>, FetchError>>,
        now: Timestamp,
        width: usize,
    ) -> Result<Frame<Vec<Text>>, CliError> {
        let (content, bell) = self.view(sources, fetched, alerts, now, |boards, _| {
            draw_boards(boards, width)
        })?;
        Ok(Frame {
            content,
            last: false,
            bell,
        })
    }

    /// The board at `now` as a line of JSON, from the same data as
    /// [`draw`](Request::draw), with the notes written to stderr while finding the
    /// station.
    ///
    /// # Errors
    ///
    /// [`view`](Request::view)'s.
    fn to_json(
        &self,
        sources: &mut Sources,
        fetched: FeedSet,
        alerts: Option<Result<Vec<Alert>, FetchError>>,
        now: Timestamp,
    ) -> Result<Vec<u8>, CliError> {
        let (line, _) = self.view(sources, fetched, alerts, now, |boards, failed| {
            json::line(&json::Board::new(boards, failed, &self.target.notes))
        })?;
        Ok(line?)
    }

    /// Works out the boards at `now`, one for each of the target's stations, from the
    /// trip feeds just `fetched` and the `alerts`, if they're shown: the alerts, or why
    /// there are none. Then gives them to `show`, with the sources that couldn't be
    /// loaded on this refresh, for JSON. All but the last leave out the warnings and
    /// alerts, and the last has the alerts of every station
    /// ([`Board::footer`]). Gives what `show` gives, and whether the bell rings, if
    /// `sources` has one: whether a train on the boards has come within reach
    /// ([`Bell::ring`]).
    ///
    /// If no feed was fetched in watch mode, the trains are from the last feeds in
    /// `sources` that loaded, counted from `now`, and the board warns that the feeds
    /// are being retried (BRD-11). Otherwise the fetched feeds replace them.
    ///
    /// # Errors
    ///
    /// [`CliError::FeedsUnavailable`] if no feed was fetched and there are none from
    /// before, or it's a single board (ARR-2).
    fn view<T>(
        &self,
        sources: &mut Sources,
        fetched: FeedSet,
        alerts: Option<Result<Vec<Alert>, FetchError>>,
        now: Timestamp,
        show: impl FnOnce(&[Board], &[FailedFeed]) -> T,
    ) -> Result<(T, bool), CliError> {
        // The trip feeds that failed on this refresh.
        let failed_now: Vec<(&'static FeedSource, FetchError)>;
        let retrying_every = if fetched.all_failed() {
            match sources.interval {
                Some(interval) if sources.feeds.is_some() => {
                    failed_now = fetched.failures;
                    Some(interval.as_secs())
                }
                _ => return Err(CliError::FeedsUnavailable(fetched.failures)),
            }
        } else {
            failed_now = fetched.failures.clone();
            sources.feeds = Some(fetched);
            None
        };
        let Some(feeds) = &sources.feeds else {
            return Err(CliError::FeedsUnavailable(Vec::new()));
        };
        let window = SignedDuration::from_mins(self.window_minutes.into());
        let trains: Vec<(Vec<Arrival>, Vec<Arrival>)> = self
            .target
            .stops
            .iter()
            .map(|stop| {
                let platforms: Vec<&str> = stop.station.stop_ids().collect();
                let filter = stop.filter();
                (
                    upcoming(feeds.messages(), &platforms, now, window, &filter),
                    first_after(feeds.messages(), &platforms, now, window, &filter),
                )
            })
            .collect();
        let stops = &self.target.stops;
        let candidates = sources.bell.as_ref().map_or_else(Vec::new, |bell| {
            bell.candidates(stops, feeds, now, self.window_minutes)
        });
        let (bell, line) = match sources.bell.as_mut() {
            Some(bell) => bell.ring(stops, &candidates, now),
            None => (false, None),
        };

        // Each source that failed, as what it is and why: "L (timed out)" (ARR-2,
        // ALR-8). When none could be reached, the warning about retrying says so
        // instead. The JSON names every source that failed on this refresh.
        let mut failures: Vec<String> = if retrying_every.is_some() {
            Vec::new()
        } else {
            failed_now
                .iter()
                .map(|(source, error)| format!("{} ({error})", source.lines))
                .collect()
        };
        let mut failed: Vec<FailedFeed> = failed_now
            .iter()
            .map(|(source, error)| FailedFeed::trip_feed(source, error))
            .collect();
        let alerts = match alerts {
            Some(Ok(alerts)) => Some(alerts),
            Some(Err(error)) => {
                failures.push(format!("service alerts ({error})"));
                failed.push(FailedFeed::alerts(&error));
                None
            }
            None => None,
        };
        let relevant = alerts
            .as_deref()
            .map(|alerts| station_alerts(&self.target.stops, &trains, alerts, now));
        let merged = relevant.as_ref().map(|(_, merged)| merged);
        let relevant = relevant.as_ref().map(|(parts, _)| parts);

        let stale = stale_minutes(feeds.messages(), now);
        let last = self.target.stops.len() - 1;
        let boards: Vec<Board> = self
            .target
            .stops
            .iter()
            .zip(&trains)
            .enumerate()
            .map(|(index, (stop, (arrivals, later)))| Board {
                station: stop.station,
                arrivals,
                now,
                lines: &stop.lines,
                direction: stop.direction,
                window_minutes: self.window_minutes,
                walk: stop.walk,
                later,
                stale_minutes: stale,
                retrying_every,
                failures: &failures,
                alerts: if index == last {
                    merged
                } else {
                    relevant.map(|parts| &parts[index])
                },
                hint: self.hint,
                footer: index == last,
                trips: self.trips,
                // Drawn with the footer only, so once, under the last board.
                bell: line.as_ref(),
            })
            .collect();
        Ok((show(&boards, &failed), bell))
    }
}

/// The `alerts` at `now` for each of `stops`, whose trains are `trains` (arrivals,
/// then the first after the window), for its board to flag its directions with ⚠; and
/// those of all of them, each once, with the last station's flags, for the last board,
/// which lists them (BRD-8, ALR-5).
fn station_alerts<'a>(
    stops: &[Stop],
    trains: &[(Vec<Arrival>, Vec<Arrival>)],
    alerts: &'a [Alert],
    now: Timestamp,
) -> (Vec<Relevant<'a>>, Relevant<'a>) {
    let parts: Vec<Relevant> = stops
        .iter()
        .zip(trains)
        .map(|(stop, (arrivals, _))| {
            let platforms: Vec<&str> = stop.station.stop_ids().collect();
            let routes = board_routes(&stop.lines, &stop.station.routes, arrivals);
            relevant(alerts, now, &routes, &platforms, stop.direction)
        })
        .collect();
    let mut merged = Relevant::merge(&parts, now);
    if let Some(last) = parts.last() {
        merged
            .flagged_directions
            .clone_from(&last.flagged_directions);
    }
    (parts, merged)
}

/// Fetches the trip feeds and, if there's a cache, the alerts through it, at the same
/// time (ARR-1, ALR-8).
///
/// The alerts are those the cache has, even if its latest fetch failed, or if it has
/// none, why the latest fetch failed. They're a copy, so the cache isn't left
/// borrowed: alerts are a few dozen short texts, so copying them costs nothing
/// noticeable.
fn fetch(cache: Option<&mut AlertCache>) -> (FeedSet, Option<Result<Vec<Alert>, FetchError>>) {
    std::thread::scope(|scope| {
        let alerts = cache.map(|cache| {
            scope.spawn(
                move || match cache.get(Instant::now(), source::service_alerts) {
                    Some(alerts) => Ok(alerts.to_vec()),
                    // The cache has an error whenever it has no alerts.
                    None => Err(cache.error().cloned().unwrap_or(FetchError::Other)),
                },
            )
        });
        let feeds = source::trip_feeds();
        let alerts = alerts.map(|thread| {
            thread
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        });
        (feeds, alerts)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feeds::FEEDS;
    use crate::stations::complex_for_stop;

    /// "Now" for the saved feeds: the newest feed's timestamp, 11:23:55 in New York.
    fn snapshot_now() -> Timestamp {
        Timestamp::from_second(1_794_673_435).unwrap()
    }

    /// The saved L feed, loaded, and every other feed left out.
    fn l_feed() -> FeedSet {
        let bytes = include_bytes!("../../tests/fixtures/gtfs-l.pb").to_vec();
        FeedSet::from_responses([(&FEEDS[6], Ok(bytes))])
    }

    /// Every feed failed.
    fn outage() -> FeedSet {
        FeedSet::from_responses(
            FEEDS
                .iter()
                .map(|source| (source, Err(FetchError::TimedOut))),
        )
    }

    /// No alerts, no saved feeds yet and no bell; refreshing every `interval` seconds in
    /// watch mode, or a single board.
    fn sources_for(interval: Option<u64>) -> Sources {
        Sources {
            alerts: None,
            feeds: None,
            interval: interval.map(Duration::from_secs),
            bell: None,
        }
    }

    impl Request<'_> {
        /// The lines of the [frame](Request::frame) at `now`, for the tests about what
        /// it shows.
        fn draw(
            &self,
            sources: &mut Sources,
            fetched: FeedSet,
            alerts: Option<Result<Vec<Alert>, FetchError>>,
            now: Timestamp,
            width: usize,
        ) -> Result<Vec<Text>, CliError> {
            Ok(self.frame(sources, fetched, alerts, now, width)?.content)
        }
    }

    /// Bedford Av, both directions, all lines.
    fn bedford() -> Target {
        let stop = Stop {
            station: complex_for_stop("L08").unwrap(),
            lines: Vec::new(),
            direction: None,
            walk: None,
        };
        Target {
            stops: vec![stop],
            notes: Vec::new(),
        }
    }

    /// The board's lines as plain text.
    fn plain(lines: &[Text]) -> Vec<String> {
        lines.iter().map(Text::plain).collect()
    }

    /// BRD-11, ARR-2, ARR-7: in watch mode, a refresh where no feed loads draws the
    /// board from the last feeds that did, counted from the current time, with a
    /// warning; a refresh that loads clears it.
    #[test]
    fn watch_survives_an_outage() {
        let target = bedford();
        let request = Request {
            target: &target,
            window_minutes: 30,
            hint: "",
            trips: false,
        };
        let mut sources = sources_for(Some(30));
        let now = snapshot_now();
        let first = request.draw(&mut sources, l_feed(), None, now, 80).unwrap();
        assert_eq!(
            plain(&first)[2],
            "   L   8 Av                   now   3  11  16  23  26"
        );

        // Five minutes on, the feeds can't be reached: the same trains, five minutes
        // closer, without those that have left, the data's age, and the retrying.
        let later = now + SignedDuration::from_mins(5);
        let down = request
            .draw(&mut sources, outage(), None, later, 80)
            .unwrap();
        // The same feeds, loaded fresh at that time.
        let mut fresh_sources = sources_for(Some(30));
        let fresh = request
            .draw(&mut fresh_sources, l_feed(), None, later, 80)
            .unwrap();
        assert_eq!(plain(&down)[..6], plain(&fresh)[..6]);
        assert_eq!(
            plain(&down)[2],
            "   L   8 Av                     6  11  18  21  26"
        );
        assert_eq!(
            plain(&down)[6..],
            [
                "⚠ Data is 5 min old; times may be off",
                "⚠ Couldn't reach the MTA's realtime feeds; retrying every 30 s",
            ]
        );

        // Back again: no more warnings.
        let back = request.draw(&mut sources, l_feed(), None, now, 80).unwrap();
        assert_eq!(plain(&back), plain(&first));
    }

    /// BRD-1 to BRD-8, BRD-11: a target of several stations draws a board for each,
    /// from the same feeds, in order, with a blank line between them, each with its own
    /// heading, lines, direction and walking time; the warnings come once, under the
    /// last, after a blank line.
    #[test]
    fn boards_for_several_stations() {
        let union_sq = Stop {
            station: complex_for_stop("L03").unwrap(),
            lines: vec!["L".to_owned()],
            direction: Some(crate::direction::Direction::South),
            walk: Some(5),
        };
        let target = Target {
            stops: vec![bedford().stops.remove(0), union_sq.clone()],
            notes: Vec::new(),
        };
        let request = Request {
            target: &target,
            window_minutes: 30,
            hint: "",
            trips: false,
        };
        let alone = |stop: Stop| Target {
            stops: vec![stop],
            notes: Vec::new(),
        };
        let mut sources = sources_for(Some(30));
        let now = snapshot_now();
        let both = plain(&request.draw(&mut sources, l_feed(), None, now, 80).unwrap());
        let draw_alone = |target: &Target, fetched, now| {
            let request = Request { target, ..request };
            plain(
                &request
                    .draw(&mut sources_for(Some(30)), fetched, None, now, 80)
                    .unwrap(),
            )
        };
        let first = draw_alone(&bedford(), l_feed(), now);
        let second = draw_alone(&alone(union_sq.clone()), l_feed(), now);
        assert_eq!(
            both,
            [first.clone(), vec![String::new()], second.clone()].concat()
        );
        assert!(second[0].starts_with("14 St-Union Sq   L  "), "{second:?}");

        // Five minutes on, with the feeds down, the warnings come once, at the end.
        let later = now + SignedDuration::from_mins(5);
        let down = plain(
            &request
                .draw(&mut sources, outage(), None, later, 80)
                .unwrap(),
        );
        let warnings = [
            "⚠ Data is 5 min old; times may be off",
            "⚠ Couldn't reach the MTA's realtime feeds; retrying every 30 s",
        ];
        assert_eq!(down[down.len() - 2..], warnings);
        assert_eq!(down.iter().filter(|line| line.starts_with('⚠')).count(), 2);
        // Apart from the last board's trains, which they aren't about.
        assert_eq!(down[down.len() - 3], "");
    }

    /// Whether the frame `request` gives at `seconds` after the saved feeds' time, from
    /// `fetched`, rings the bell.
    fn rings(request: &Request, sources: &mut Sources, fetched: FeedSet, seconds: i64) -> bool {
        let now = snapshot_now() + SignedDuration::from_secs(seconds);
        request.frame(sources, fetched, None, now, 80).unwrap().bell
    }

    /// Sources for watch mode with the bell at `minutes`, ringing for `directions` at
    /// each station, which nothing has rung yet.
    fn sources_with_bell(minutes: u32, directions: &[Option<Direction>]) -> Sources {
        Sources {
            bell: Some(Bell {
                minutes,
                directions: directions.to_vec(),
                rung: Rung::new(),
                line: true,
            }),
            ..sources_for(Some(30))
        }
    }

    /// BRD-11: with `--bell`, a frame rings when a train comes within reach, counting
    /// from the walking time, once per train; so it does from the last feeds that
    /// loaded when none does. Without a bell, no frame rings.
    #[test]
    fn bell_in_watch_mode() {
        let mut target = bedford();
        target.stops[0].direction = Some(Direction::North);
        target.stops[0].walk = Some(2);
        let request = Request {
            target: &target,
            window_minutes: 30,
            hint: "",
            trips: false,
        };
        let mut sources = sources_with_bell(3, &[Some(Direction::North)]);
        // The uptown L due in 29 seconds can't be reached in time; the next, in 3 min
        // 45 s, with 2 minutes' walk, is within 3 minutes of leaving.
        assert!(rings(&request, &mut sources, l_feed(), 0));
        assert!(!rings(&request, &mut sources, l_feed(), 60));
        // The one after, at 11:35:38, is 5 min 43 s away six minutes on.
        assert!(rings(&request, &mut sources, l_feed(), 360));
        assert!(!rings(&request, &mut sources, l_feed(), 390));
        // With the feeds down, the next, at 11:40:42, from the last that loaded.
        assert!(rings(&request, &mut sources, outage(), 660));
        assert!(!rings(&request, &mut sources, outage(), 690));

        assert!(!rings(&request, &mut sources_for(Some(30)), l_feed(), 0));
    }

    /// The bell's line is in the footer when the board says where the bell stands, as
    /// on a terminal, and not otherwise, while the bell rings the same.
    #[test]
    fn bell_line_on_a_terminal_only() {
        let mut target = bedford();
        target.stops[0].direction = Some(Direction::North);
        target.stops[0].walk = Some(2);
        let request = Request {
            target: &target,
            window_minutes: 30,
            hint: "",
            trips: false,
        };
        let lines = |line: bool| {
            let mut sources = sources_with_bell(3, &[Some(Direction::North)]);
            if let Some(bell) = &mut sources.bell {
                bell.line = line;
            }
            let frame = request
                .frame(&mut sources, l_feed(), None, snapshot_now(), 80)
                .unwrap();
            assert!(frame.bell);
            plain(&frame.content)
        };
        let shown = lines(true);
        assert_eq!(
            shown.last().unwrap(),
            "Bell rang just now! The L to 8 Av is due in 3 min"
        );
        let hidden = lines(false);
        assert_eq!(hidden, shown[..shown.len() - 1]);
    }

    /// The bell looks as far ahead as the walking time and its minutes take it, beyond
    /// the board's window: with 30 minutes' walk and `--bell 5`, the uptown L 31 minutes
    /// away rings, though the board, 30 minutes ahead, doesn't show it.
    #[test]
    fn bell_beyond_the_window() {
        let mut target = bedford();
        target.stops[0].direction = Some(Direction::North);
        target.stops[0].walk = Some(30);
        let request = Request {
            target: &target,
            window_minutes: 30,
            hint: "",
            trips: false,
        };
        let mut sources = sources_with_bell(5, &[Some(Direction::North)]);
        let frame = request
            .frame(&mut sources, l_feed(), None, snapshot_now(), 80)
            .unwrap();
        assert!(frame.bell);
        let lines = plain(&frame.content);
        let rows: Vec<&String> = lines
            .iter()
            .filter(|line| line.starts_with("   L"))
            .collect();
        assert!(!rows.iter().any(|line| line.contains("31")), "{lines:?}");
        assert!(
            lines.contains(&"Bell rang just now! The L to 8 Av is due in 31 min".to_owned()),
            "{lines:?}"
        );
        // Half a minute on, the one after it, at 12:00:15, is 35 minutes away; the next,
        // at 12:04:45, is 40 minutes away half a minute after that.
        assert!(rings(&request, &mut sources, l_feed(), 30));
        assert!(!rings(&request, &mut sources, l_feed(), 60));
    }

    /// BRD-11: with a favorite of several stations, each station's own walking time
    /// counts: here none of the trains at Bedford Av, 30 minutes' walk away, but one at
    /// 14 St-Union Sq, 2 min 38 s away with 2 minutes' walk.
    #[test]
    fn bell_for_several_stations() {
        let north = Some(Direction::North);
        let mut far = bedford().stops.remove(0);
        far.direction = north;
        far.walk = Some(30);
        let union_sq = Stop {
            station: complex_for_stop("L03").unwrap(),
            lines: Vec::new(),
            direction: north,
            walk: Some(2),
        };
        let target = Target {
            stops: vec![far, union_sq],
            notes: Vec::new(),
        };
        let request = Request {
            target: &target,
            window_minutes: 30,
            hint: "",
            trips: false,
        };
        let mut sources = sources_with_bell(1, &[north, north]);
        assert!(rings(&request, &mut sources, l_feed(), 0));
        assert!(!rings(&request, &mut sources, l_feed(), 30));
    }

    /// `--bell` needs one direction at every station: the one given, or the only one a
    /// station shows, as at Canarsie, the end of the L, whose board shows only trains to
    /// Manhattan; 8 Av, the other end, shows both, as does Bedford Av. The stations that
    /// show both are named, each once, with the favorite if the stations are one.
    #[test]
    fn bell_needs_one_direction() {
        use crate::direction::Direction::{North, South};

        let stop = |stop_id: &str, lines: &[&str], direction| Stop {
            station: complex_for_stop(stop_id).unwrap(),
            lines: lines.iter().map(|line| (*line).to_owned()).collect(),
            direction,
            walk: None,
        };
        let alone = |stops: Vec<Stop>| Target {
            stops,
            notes: Vec::new(),
        };
        let directions = |stops: Vec<Stop>| bell_directions("x", &alone(stops), false).unwrap();
        assert_eq!(
            directions(vec![stop("L08", &[], Some(North))]),
            [Some(North)]
        );
        assert_eq!(directions(vec![stop("L29", &[], None)]), [Some(North)]);
        assert_eq!(
            directions(vec![stop("L29", &[], Some(South))]),
            [Some(South)]
        );
        // No platform at Bedford Av serves the 4: no direction shown, none refused.
        assert_eq!(directions(vec![stop("L08", &["4"], None)]), [None]);

        for stop_id in ["L08", "L01"] {
            let error =
                bell_directions("x", &alone(vec![stop(stop_id, &[], None)]), false).unwrap_err();
            assert!(
                matches!(&error, CliError::BellBothWays {
                    favorite: None, stations, several: false, example: None
                } if stations.len() == 1),
                "{error:?}"
            );
        }
        let mut saved = stop("L08", &["L"], None);
        saved.walk = Some(3);
        let error = bell_directions("Home", &alone(vec![saved]), true).unwrap_err();
        assert!(
            matches!(&error, CliError::BellBothWays {
                favorite: Some(name), several: false, example: Some(example), ..
            } if name == "home" && example == "subway fav add home L08 -l L -d up --walk 3"),
            "{error:?}"
        );
        let several = alone(vec![
            stop("L08", &[], Some(North)),
            stop("L03", &["L"], None),
            stop("L03", &["4"], None),
            stop("L29", &[], None),
        ]);
        let error = bell_directions("Commute", &several, true).unwrap_err();
        assert!(
            matches!(
                &error,
                CliError::BellBothWays { favorite: Some(name), stations, several: true, .. }
                    if name == "commute" && stations == &["14 St-Union Sq"]
            ),
            "{error:?}"
        );
    }

    /// The command that saves a favorite with a direction quotes its name for the shell
    /// where it isn't a plain word, so it can be pasted as it is.
    #[test]
    fn shell_words() {
        assert_eq!(shell_word("home"), "home");
        assert_eq!(shell_word("work-2"), "work-2");
        assert_eq!(shell_word("my home"), "'my home'");
        assert_eq!(shell_word("a;b"), "'a;b'");
        assert_eq!(shell_word("$home"), "'$home'");
        assert_eq!(shell_word("bob's"), "'bob'\\''s'");
        assert_eq!(shell_word("café"), "'café'");
        assert_eq!(shell_word(""), "''");
        let stop = Stop {
            station: complex_for_stop("L08").unwrap(),
            lines: Vec::new(),
            direction: None,
            walk: None,
        };
        assert_eq!(
            save_with_direction("my home", &stop),
            "subway fav add 'my home' L08 -d up"
        );
    }

    /// With `--bell`, a refresh too seldom for a train to be within reach on one of them
    /// gets a note saying how often would do.
    #[test]
    fn slow_bell_note() {
        let secs = Duration::from_secs;
        assert!(slow_bell(1, secs(120)).is_none());
        assert!(slow_bell(5, secs(30)).is_none());
        assert_eq!(
            slow_bell(1, secs(180)).unwrap().plain(),
            "Note: Refreshing every 180 s, a train can come within reach of --bell 1 and \
             leave it between two refreshes, about 2 minutes, without ringing. Use \
             --interval 120 or less, or give --bell more minutes."
        );
    }

    /// The words of `line` in dimmed spans.
    fn dimmed(line: &Text) -> Vec<String> {
        line.spans()
            .iter()
            .filter(|span| {
                span.style()
                    .get_effects()
                    .contains(anstyle::Effects::DIMMED)
            })
            .flat_map(|span| span.text().split_whitespace().map(str::to_owned))
            .collect()
    }

    /// BRD-11: in watch mode, which trains are dimmed for the walking time is worked
    /// out again on every refresh, from the minutes counted then, on the board and in
    /// the JSON; so is it from the last feeds that loaded, when none does.
    #[test]
    fn walking_time_in_watch_mode() {
        let mut target = bedford();
        target.stops[0].walk = Some(6);
        let request = Request {
            target: &target,
            window_minutes: 30,
            hint: "",
            trips: false,
        };
        let mut sources = sources_for(Some(30));
        let now = snapshot_now();
        let first = request.draw(&mut sources, l_feed(), None, now, 80).unwrap();
        assert_eq!(
            plain(&first)[2],
            "   L   8 Av                   now   3  11  16  23  26"
        );
        assert_eq!(dimmed(&first[2]), ["now", "3"]);

        // Six minutes on, with the feeds down, the trains from the last feeds that
        // loaded: the 3 has left, and the 11, now a 5, is dimmed.
        let later = now + SignedDuration::from_mins(6);
        let down = request
            .draw(&mut sources, outage(), None, later, 80)
            .unwrap();
        assert_eq!(
            plain(&down)[2],
            "   L   8 Av                     5  10  17  20  25"
        );
        assert_eq!(dimmed(&down[2]), ["5"]);

        // A minute more, with the feeds back, it's a 4, still dimmed.
        let later = now + SignedDuration::from_mins(7);
        let back = request
            .draw(&mut sources, l_feed(), None, later, 80)
            .unwrap();
        assert_eq!(
            plain(&back)[2],
            "   L   8 Av                     4   9  16  19  24  29"
        );
        assert_eq!(dimmed(&back[2]), ["4"]);

        let catchable = |now| {
            let json = json_at(&request, &mut sources_for(Some(30)), l_feed(), None, now);
            json["directions"][0]["arrivals"]
                .as_array()
                .unwrap()
                .iter()
                .map(|arrival| arrival["catchable"].as_bool().unwrap())
                .collect::<Vec<bool>>()
        };
        assert_eq!(catchable(now), [false, false, true, true, true, true]);
        assert_eq!(
            catchable(now + SignedDuration::from_mins(7)),
            [false, true, true, true, true, true]
        );
    }

    /// The JSON line `request` gives at `now` from `fetched` and `alerts`, parsed.
    fn json_at(
        request: &Request,
        sources: &mut Sources,
        fetched: FeedSet,
        alerts: Option<Result<Vec<Alert>, FetchError>>,
        now: Timestamp,
    ) -> serde_json::Value {
        let line = request.to_json(sources, fetched, alerts, now).unwrap();
        let text = String::from_utf8(line).unwrap();
        assert_eq!(text.matches('\n').count(), 1, "{text}");
        assert!(text.ends_with('\n'), "{text}");
        serde_json::from_str(&text).unwrap()
    }

    /// BRD-11, ARR-2, ALR-8, CFG-3: the JSON is the board's data: the same trains, the
    /// feeds that failed on this refresh, and the target's notes. In watch mode, when no
    /// feed loads, the trains come from the last feeds that did, and every feed that
    /// failed is named, while the board says it's retrying instead.
    #[test]
    fn json_survives_an_outage() {
        let mut target = bedford();
        target.notes = vec!["Skipping favorites and settings.".to_owned()];
        let request = Request {
            target: &target,
            window_minutes: 30,
            hint: "",
            trips: false,
        };
        let mut sources = sources_for(Some(30));
        let now = snapshot_now();
        let first = json_at(&request, &mut sources, l_feed(), None, now);
        let trains = |json: &serde_json::Value| -> Vec<i64> {
            json["directions"][0]["arrivals"]
                .as_array()
                .unwrap()
                .iter()
                .map(|arrival| arrival["minutes"].as_i64().unwrap())
                .collect()
        };
        assert_eq!(trains(&first), [0, 3, 11, 16, 23, 26]);
        assert_eq!(first["warnings"]["failed_feeds"], serde_json::json!([]));
        assert_eq!(
            first["warnings"]["notes"],
            serde_json::json!(["Skipping favorites and settings."])
        );

        let later = now + SignedDuration::from_mins(5);
        let alerts = Some(Err(FetchError::NoConnection));
        let down = json_at(&request, &mut sources, outage(), alerts, later);
        assert_eq!(trains(&down), [6, 11, 18, 21, 26]);
        assert_eq!(down["warnings"]["stale_minutes"], 5);
        let failed = down["warnings"]["failed_feeds"].as_array().unwrap();
        assert_eq!(failed.len(), 9);
        assert_eq!(
            failed[6],
            serde_json::json!({"feed": "gtfs-l", "lines": ["L"], "reason": "timed out"})
        );
        assert_eq!(
            failed[8],
            serde_json::json!({"feed": "alerts", "lines": [], "reason": "no connection"})
        );
        assert_eq!(down["alerts"], serde_json::Value::Null);
        assert_eq!(down["warnings"]["notes"], first["warnings"]["notes"]);

        // For a single board, no feed loading is an error, as without --json.
        let result = request.to_json(&mut sources_for(None), outage(), None, now);
        assert!(matches!(result, Err(CliError::FeedsUnavailable(_))));
    }

    /// ARR-2: with nothing ever loaded, or for a single board, no feed loading is an
    /// error.
    #[test]
    fn outage_without_earlier_feeds() {
        let target = bedford();
        let request = Request {
            target: &target,
            window_minutes: 30,
            hint: "",
            trips: false,
        };
        let now = snapshot_now();
        for interval in [Some(30), None] {
            let result = request.draw(&mut sources_for(interval), outage(), None, now, 80);
            assert!(
                matches!(&result, Err(CliError::FeedsUnavailable(failures)) if failures.len() == 8),
                "{interval:?}"
            );
        }
        // A single board never keeps feeds from before, but if it had some, no feed
        // loading would still be an error, not a board from old data.
        let mut single = sources_for(None);
        single.feeds = Some(l_feed());
        let result = request.draw(&mut single, outage(), None, now, 80);
        assert!(matches!(result, Err(CliError::FeedsUnavailable(_))));
    }

    /// CLI-11: the alerts and the interval come from the command line, or else the
    /// config file's settings, or else the defaults; without `--watch`, there's no
    /// interval.
    #[test]
    fn sources_follow_the_settings() {
        use clap::Parser as _;

        let args = |words: &[&str]| {
            let cli = crate::cli::Cli::parse_from([&["subway", "show", "x"], words].concat());
            match cli.command {
                crate::cli::Command::Show(args) => args,
                _ => unreachable!(),
            }
        };
        let settings = Settings {
            interval: Some(15),
            alerts: Some(false),
            ..Settings::default()
        };
        let none = Settings::default();
        let sources = Sources::new(&args(&["-w"]), &settings);
        assert_eq!(sources.interval, Some(Duration::from_secs(15)));
        assert!(sources.alerts.is_none());
        let sources = Sources::new(&args(&["-w", "--interval", "20", "--alerts"]), &settings);
        assert_eq!(sources.interval, Some(Duration::from_secs(20)));
        assert!(sources.alerts.is_some());
        let sources = Sources::new(&args(&["-w"]), &none);
        assert_eq!(sources.interval, Some(Duration::from_secs(30)));
        assert!(sources.alerts.is_some());
        let sources = Sources::new(&args(&[]), &settings);
        assert_eq!(sources.interval, None);
    }

    /// BRD-7, ALR-8: during an outage, alerts that fail are still named.
    #[test]
    fn outage_and_alerts_failure() {
        let target = bedford();
        let request = Request {
            target: &target,
            window_minutes: 30,
            hint: "",
            trips: false,
        };
        let mut sources = sources_for(Some(45));
        let now = snapshot_now();
        request.draw(&mut sources, l_feed(), None, now, 80).unwrap();
        let alerts = Some(Err(FetchError::NoConnection));
        let lines = request
            .draw(&mut sources, outage(), alerts, now, 80)
            .unwrap();
        assert_eq!(
            plain(&lines)[lines.len() - 2..],
            [
                "⚠ Couldn't reach the MTA's realtime feeds; retrying every 45 s",
                "⚠ Couldn't load service alerts (no connection)",
            ]
        );
    }
}
