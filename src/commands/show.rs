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
//! hidden; anywhere else, each follows the last after a blank line ([`Screen`]). The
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

use std::io::{self, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use jiff::SignedDuration;

use super::target::{Stop, Target, Uses, Walk, find_target, read_config};
use super::{CliError, Output, Sink, source};
use crate::alerts::{Alert, AlertCache, Relevant, board_routes, relevant};
use crate::arrivals::{Arrival, first_after, stale_minutes, upcoming};
use crate::cli::ShowArgs;
use crate::config::Settings;
use crate::feeds::{FeedSet, FeedSource, FetchError};
use crate::json::{self, FailedFeed};
use crate::render::{Board, ColorMode, Text, draw_boards};
use crate::term::{Screen, Stream};
use crate::time::Timestamp;

/// Shows the board for the station or favorite in `args`, or with `--json`, prints it
/// as JSON. Without a station, it's the default favorite's board, as if its name had
/// been typed ([`UserConfig::default_favorite`](super::target::UserConfig::default_favorite)).
///
/// # Errors
///
/// The station errors of [`find_target`], the default favorite's errors without a
/// station, [`CliError::FeedsUnavailable`] if no trip feed loads, and
/// [`CliError::Output`]. In watch mode, also [`CliError::Interrupt`]; it never ends
/// with `Ok`, since Ctrl-C ends the process. A config file that can't be read isn't an
/// error: the board is shown after a note on stderr (CFG-3). Neither is a setting
/// that's left out, which gets a note too.
pub fn run(args: &ShowArgs, output: &mut Output) -> Result<(), CliError> {
    let mut config = read_config(Uses::FavoritesAndSettings, &mut output.stderr);
    let settings = config.settings(&mut output.stderr);
    let query = match args.query() {
        Some(query) => query,
        None => config.default_favorite()?,
    };
    let walk = Walk::Used(args.walk);
    let target = find_target(&query, &args.filters, walk, config, &mut output.stderr)?;
    let request = Request {
        target: &target,
        window_minutes: args.window_minutes(&settings),
        hint: &args.alerts_hint(&query),
        trips: args.trips,
    };
    let mut sources = Sources::new(args, &settings);
    if args.json {
        return match sources.interval {
            Some(interval) => Err(watch_json(&request, interval, sources, &mut output.stdout)),
            None => Ok(output.stdout.write_all(&request.json(&mut sources)?)?),
        };
    }
    if let Some(interval) = sources.interval {
        return Err(watch(&request, interval, sources, &mut output.stdout));
    }
    for line in request.board(&mut sources, output.stdout.width())? {
        output.stdout.line(&line)?;
    }
    Ok(())
}

/// Draws the board on `stdout` every `interval` until Ctrl-C ends the process, or
/// something fails, which it returns (BRD-11).
///
/// On a terminal, the boards are drawn in place, laid out for the terminal's size at
/// the time, and written straight to the process's stdout, so the control codes reach
/// the terminal even when colors are off. Anywhere else, they're written to `stdout`
/// one after the other, laid out for its width: so are they on a legacy Windows
/// console, which can't be redrawn ([`Stream::redraws_in_place`]), but there the width
/// is the console's at the time. On a Windows console, the boards are a column
/// narrower than it ([`board_width`]).
fn watch(request: &Request, interval: Duration, sources: Sources, stdout: &mut Sink) -> CliError {
    let mode = stdout.mode();
    let terminal = stdout.stream().filter(|stream| stream.is_terminal());
    let console = cfg!(windows) && terminal.is_some();
    let Some(stream) = terminal.filter(|stream| stream.redraws_in_place()) else {
        if let Err(error) = ctrlc::set_handler(|| std::process::exit(0)) {
            return CliError::Interrupt(error);
        }
        let width = stdout.width();
        let size = move || (terminal.map_or(width, Stream::width), None);
        let screen = Mutex::new(Screen::new(stdout, false));
        return redraw(request, interval, sources, &screen, mode, size, console);
    };
    let screen = Arc::new(Mutex::new(Screen::new(io::stdout(), true)));
    let on_interrupt = Arc::clone(&screen);
    if let Err(error) = ctrlc::set_handler(move || {
        // The lock is held until the process exits, so the main loop can't start a
        // frame after the last one. Nothing more can be done if the terminal can't be
        // written to.
        let mut screen = lock(&on_interrupt);
        let _ = screen.finish();
        std::process::exit(0);
    }) {
        return CliError::Interrupt(error);
    }
    #[cfg(unix)]
    on_suspend(Arc::clone(&screen));
    let size = || (stream.width(), stream.height());
    let error = redraw(request, interval, sources, &screen, mode, size, console);
    // Restore the cursor before the message about what went wrong.
    let _ = lock(&screen).finish();
    error
}

/// Prints the board as JSON on `stdout` every `interval`, one line each (JSON Lines),
/// until Ctrl-C ends the process, or something fails, which it returns (BRD-11).
///
/// Nothing is redrawn, even on a terminal: each line follows the last. Ctrl-C waits
/// for a line being written to be finished, so a program reading the lines never gets
/// half of one.
fn watch_json(
    request: &Request,
    interval: Duration,
    mut sources: Sources,
    stdout: &mut Sink,
) -> CliError {
    let writing = Arc::new(Mutex::new(()));
    let on_interrupt = Arc::clone(&writing);
    if let Err(error) = ctrlc::set_handler(move || {
        // Held until the process exits, so no line is started after it.
        let _writing = lock(&on_interrupt);
        std::process::exit(0);
    }) {
        return CliError::Interrupt(error);
    }
    loop {
        let started = Instant::now();
        let line = match request.json(&mut sources) {
            Ok(line) => line,
            Err(error) => return error,
        };
        let written = {
            let _writing = lock(&writing);
            stdout.write_all(&line).and_then(|()| stdout.flush())
        };
        if let Err(error) = written {
            return error.into();
        }
        std::thread::sleep(pause(interval, started.elapsed()));
    }
}

/// Keeps the terminal usable when watching is suspended with Ctrl-Z (`SIGTSTP`), and
/// the board whole when it continues (`SIGCONT`), on a thread of its own: the cursor
/// is shown before the program stops, and when it continues, the screen is cleared and
/// the board drawn again ([`Screen::suspend`], [`Screen::resume`]).
///
/// The screen stays locked while the program is stopped, so no board is drawn
/// half-way through. If the signals can't be caught, which shouldn't happen, Ctrl-Z
/// still stops the program, as it would without this, with the cursor hidden.
#[cfg(unix)]
fn on_suspend(screen: Arc<Mutex<Screen<io::Stdout>>>) {
    use signal_hook::consts::{SIGCONT, SIGTSTP};
    use signal_hook::iterator::Signals;
    use signal_hook::low_level::emulate_default_handler;

    let Ok(mut signals) = Signals::new([SIGTSTP, SIGCONT]) else {
        return;
    };
    std::thread::spawn(move || {
        for signal in signals.forever() {
            let mut screen = lock(&screen);
            // Nothing more can be done if the terminal can't be written to.
            if signal == SIGTSTP {
                let _ = screen.suspend();
                // Stop, as Ctrl-Z would have without the handler.
                let _ = emulate_default_handler(SIGTSTP);
            } else {
                let _ = screen.resume();
            }
        }
    });
}

/// Draws the board on `screen` every `interval`, in color mode `mode`, at the `(width,
/// height)` that `size` gives each time, until something fails, which it returns.
/// On a Windows `console`, the boards are a column narrower ([`board_width`]).
///
/// The screen is locked while each board is drawn, so the Ctrl-C handler can wait for
/// it to be finished. The interval counts from the start of each refresh, fetching
/// included ([`pause`]).
fn redraw<W: Write>(
    request: &Request,
    interval: Duration,
    mut sources: Sources,
    screen: &Mutex<Screen<W>>,
    mode: ColorMode,
    size: impl Fn() -> (usize, Option<usize>),
    console: bool,
) -> CliError {
    loop {
        let started = Instant::now();
        let (width, height) = size();
        let lines = match request.board(&mut sources, board_width(width, console)) {
            Ok(lines) => lines,
            Err(error) => return error,
        };
        if let Err(error) = lock(screen).frame(&lines, mode, width, height) {
            return error.into();
        }
        std::thread::sleep(pause(interval, started.elapsed()));
    }
}

/// The width to lay out a board for in watch mode, on a terminal `width` columns wide:
/// a column less on a Windows `console`, so no line fills a whole row.
///
/// Windows consoles move the cursor to the next row as soon as a character is written
/// in the last column, unless `DISABLE_NEWLINE_AUTO_RETURN` is set in their mode,
/// which nothing here sets: switching on ANSI codes sets only
/// `ENABLE_VIRTUAL_TERMINAL_PROCESSING`, and setting it here would take `unsafe` code.
/// The newline after a line as wide as the console then adds a blank row, so the
/// frame takes more rows than counted, and redrawing it in place drifts down the
/// screen; printed one after another, the boards get blank lines. Elsewhere the
/// cursor waits at the end of a full row, and the newline only moves it down.
fn board_width(width: usize, console: bool) -> usize {
    if console {
        width.saturating_sub(1).max(1)
    } else {
        width
    }
}

/// How long to wait before the next refresh, `interval` after the start of one that
/// took `took` (BRD-11): fetching the feeds can take up to their 10 second timeout, so
/// waiting the whole interval after it would space boards further apart than
/// `--interval`, and make "retrying every 30 s" untrue. A refresh that took longer than
/// the interval is followed by the next at once.
fn pause(interval: Duration, took: Duration) -> Duration {
    interval.saturating_sub(took)
}

/// Locks `screen`, or in JSON watch mode, the right to write a line, even if a thread
/// panicked while holding it: writing is all it's locked for, the next frame redraws
/// everything anyway, and Ctrl-C never cuts a line of JSON short.
fn lock<T>(screen: &Mutex<T>) -> MutexGuard<'_, T> {
    screen.lock().unwrap_or_else(PoisonError::into_inner)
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
}

impl Sources {
    /// What the boards `args` ask for are drawn from, before anything is fetched:
    /// alerts unless `--no-alerts`, or `alerts = false` in `settings`, leaves them out,
    /// and with `--watch`, the interval from `--interval`, or else `settings` (CLI-11).
    fn new(args: &ShowArgs, settings: &Settings) -> Self {
        Sources {
            alerts: args.show_alerts(settings).then(AlertCache::new),
            feeds: None,
            interval: args
                .watch
                .then(|| Duration::from_secs(args.interval_seconds(settings))),
        }
    }
}

impl Request<'_> {
    /// Fetches the trip feeds and, if `sources` keeps alerts, the alerts, both at once,
    /// and draws the boards `width` columns wide, one for each station (CLI-11).
    ///
    /// # Errors
    ///
    /// [`draw`](Request::draw)'s.
    fn board(&self, sources: &mut Sources, width: usize) -> Result<Vec<Text>, CliError> {
        let (feeds, alerts) = fetch(sources.alerts.as_mut());
        self.draw(sources, feeds, alerts, source::now(), width)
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
    /// they're shown: the alerts, or why there are none.
    ///
    /// # Errors
    ///
    /// [`view`](Request::view)'s.
    fn draw(
        &self,
        sources: &mut Sources,
        fetched: FeedSet,
        alerts: Option<Result<Vec<Alert>, FetchError>>,
        now: Timestamp,
        width: usize,
    ) -> Result<Vec<Text>, CliError> {
        self.view(sources, fetched, alerts, now, |boards, _| {
            draw_boards(boards, width)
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
        let line = self.view(sources, fetched, alerts, now, |boards, failed| {
            json::line(&json::Board::new(boards, failed, &self.target.notes))
        })?;
        Ok(line?)
    }

    /// Works out the boards at `now`, one for each of the target's stations, from the
    /// trip feeds just `fetched` and the `alerts`, if they're shown: the alerts, or why
    /// there are none. Then gives them to `show`, with the sources that couldn't be
    /// loaded on this refresh, for JSON. All but the last leave out the warnings and
    /// alerts, and the last has the alerts of every station
    /// ([`Board::footer`]).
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
    ) -> Result<T, CliError> {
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
            })
            .collect();
        Ok(show(&boards, &failed))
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

    /// No alerts, and no saved feeds yet; refreshing every `interval` seconds in watch
    /// mode, or a single board.
    fn sources_for(interval: Option<u64>) -> Sources {
        Sources {
            alerts: None,
            feeds: None,
            interval: interval.map(Duration::from_secs),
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

    /// BRD-11, BRD-12: in watch mode, boards on a Windows console are a column
    /// narrower than it, so no line fills a row; elsewhere, they're as wide.
    #[test]
    fn watched_board_width() {
        assert_eq!(board_width(80, false), 80);
        assert_eq!(board_width(80, true), 79);
        assert_eq!(board_width(1, true), 1);
        assert_eq!(board_width(1, false), 1);
    }

    /// BRD-11: boards come every interval, however long fetching took, unless it
    /// took longer than that.
    #[test]
    fn refreshes_count_from_their_start() {
        let secs = Duration::from_secs;
        assert_eq!(pause(secs(30), Duration::ZERO), secs(30));
        assert_eq!(pause(secs(30), secs(4)), secs(26));
        assert_eq!(
            pause(secs(10), Duration::from_millis(9_500)),
            Duration::from_millis(500)
        );
        assert_eq!(pause(secs(10), secs(10)), Duration::ZERO);
        assert_eq!(pause(secs(10), secs(25)), Duration::ZERO);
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
