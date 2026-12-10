//! `subway show`: the board of upcoming trains at a station (CLI-11).
//!
//! Each board needs all eight trip feeds and, unless `--no-alerts` is given, the
//! service alerts. They're fetched at the same time, so the alerts add nothing to the
//! wait (ALR-8). A feed or the alerts failing doesn't stop the board: it shows what
//! loaded and says what didn't. Only when no feed at all loads is there nothing to
//! show (ARR-2).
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
//! the cursor visible. On a terminal, it's caught on a thread of its own, which
//! waits for a board being drawn to be finished, so the last board is never left half
//! drawn; it doesn't wait for feeds being fetched, which can take up to their 10
//! second timeout. If no feed loads, watching ends as a single board would, with
//! exit code 1.

use std::io::{self, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use jiff::SignedDuration;

use super::target::{Target, load_favorites, resolve_target};
use super::{CliError, Output, Sink, source};
use crate::alerts::{Alert, AlertCache, board_routes, relevant};
use crate::arrivals::{stale_minutes, upcoming};
use crate::cli::ShowArgs;
use crate::feeds::{FeedSet, FetchError};
use crate::render::{Board, ColorMode, Text};
use crate::term::Screen;

/// Shows the board for the station or favorite in `args`.
///
/// # Errors
///
/// [`CliError::Config`] if the favorites can't be read, the station errors of
/// [`resolve_target`], [`CliError::FeedsUnavailable`] if no trip feed loads, and
/// [`CliError::Output`]. In watch mode, also [`CliError::Interrupt`]; it never ends
/// with `Ok`, since Ctrl-C ends the process.
pub fn run(args: &ShowArgs, output: &mut Output) -> Result<(), CliError> {
    let favorites = load_favorites()?;
    let target = resolve_target(&args.query(), &args.filters, &favorites)?;
    let request = Request {
        target: &target,
        window_minutes: args.window,
        hint: &args.alerts_hint(),
    };
    let mut alerts = args.show_alerts().then(AlertCache::new);
    if args.watch {
        let interval = Duration::from_secs(args.interval);
        return Err(watch(&request, interval, alerts, &mut output.stdout));
    }
    for line in request.board(alerts.as_mut(), output.stdout.width())? {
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
/// one after the other, laid out for its width.
fn watch(
    request: &Request,
    interval: Duration,
    alerts: Option<AlertCache>,
    stdout: &mut Sink,
) -> CliError {
    let mode = stdout.mode();
    let Some(stream) = stdout.stream().filter(|stream| stream.is_terminal()) else {
        if let Err(error) = ctrlc::set_handler(|| std::process::exit(0)) {
            return CliError::Interrupt(error);
        }
        let width = stdout.width();
        let screen = Mutex::new(Screen::new(stdout, false));
        return redraw(request, interval, alerts, &screen, mode, || (width, None));
    };
    let screen = Arc::new(Mutex::new(Screen::new(io::stdout(), true)));
    let on_interrupt = Arc::clone(&screen);
    if let Err(error) = ctrlc::set_handler(move || {
        // Nothing more can be done if the terminal can't be written to.
        let _ = lock(&on_interrupt).finish();
        std::process::exit(0);
    }) {
        return CliError::Interrupt(error);
    }
    let size = || (stream.width(), stream.height());
    let error = redraw(request, interval, alerts, &screen, mode, size);
    // Restore the cursor before the message about what went wrong.
    let _ = lock(&screen).finish();
    error
}

/// Draws the board on `screen` every `interval`, in color mode `mode`, at the `(width,
/// height)` that `size` gives each time, until something fails, which it returns.
///
/// The screen is locked while each board is drawn, so the Ctrl-C handler can wait for
/// it to be finished.
fn redraw<W: Write>(
    request: &Request,
    interval: Duration,
    mut alerts: Option<AlertCache>,
    screen: &Mutex<Screen<W>>,
    mode: ColorMode,
    size: impl Fn() -> (usize, Option<usize>),
) -> CliError {
    loop {
        let (width, height) = size();
        let lines = match request.board(alerts.as_mut(), width) {
            Ok(lines) => lines,
            Err(error) => return error,
        };
        if let Err(error) = lock(screen).frame(&lines, mode, width, height) {
            return error.into();
        }
        std::thread::sleep(interval);
    }
}

/// Locks `screen`, even if a thread panicked while holding it: drawing is all it's
/// locked for, and the next frame redraws everything anyway.
fn lock<W>(screen: &Mutex<Screen<W>>) -> MutexGuard<'_, Screen<W>> {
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
}

impl Request<'_> {
    /// Fetches the trip feeds and, if there's a cache to keep them in, the alerts, both
    /// at once, and draws the board `width` columns wide (CLI-11).
    ///
    /// The alerts come through `alerts`, which fetches them only when its copy is due
    /// for a refresh, and keeps the last good copy if a fetch fails (ALR-8). `None`
    /// means `--no-alerts`.
    ///
    /// # Errors
    ///
    /// [`CliError::FeedsUnavailable`] if every trip feed failed (ARR-2).
    fn board(&self, alerts: Option<&mut AlertCache>, width: usize) -> Result<Vec<Text>, CliError> {
        let (feeds, alerts) = fetch(alerts);
        if feeds.all_failed() {
            return Err(CliError::FeedsUnavailable);
        }
        let now = source::now();
        let target = self.target;
        let station = target.station;
        let platforms: Vec<&str> = station.stop_ids().collect();
        let window = SignedDuration::from_mins(self.window_minutes.into());
        let arrivals = upcoming(feeds.messages(), &platforms, now, window, &target.filter());

        // Each source that failed, as what it is and why: "L (timed out)" (ARR-2,
        // ALR-8).
        let mut failures: Vec<String> = feeds
            .failures
            .iter()
            .map(|(source, error)| format!("{} ({error})", source.lines))
            .collect();
        let alerts = match alerts {
            Some(Ok(alerts)) => Some(alerts),
            Some(Err(error)) => {
                failures.push(format!("service alerts ({error})"));
                None
            }
            None => None,
        };
        let routes = board_routes(&target.lines, &station.routes, &arrivals);
        let relevant = alerts
            .as_deref()
            .map(|alerts| relevant(alerts, now, &routes, &platforms, target.direction));

        let board = Board {
            station,
            arrivals: &arrivals,
            now,
            lines: &target.lines,
            direction: target.direction,
            window_minutes: self.window_minutes,
            stale_minutes: stale_minutes(feeds.messages(), now),
            failures: &failures,
            alerts: relevant.as_ref(),
            hint: self.hint,
        };
        Ok(board.draw(width))
    }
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
