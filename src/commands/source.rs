//! Where `show`, `alerts` and `follow` get their data: the MTA's realtime feeds, and
//! the clock.
//!
//! Normally that's the network ([`feeds::fetch_all`], [`alerts::fetch`]) and the
//! system clock. The core modules take their data and "now" as arguments, so they're
//! tested without either; this module is the one place the commands ask for them.
//!
//! # Test hooks
//!
//! The binary's own tests run it end to end, which would need the network and give
//! different trains every time. Built with the `test-hooks` Cargo feature, two
//! environment variables replace the network and the clock:
//!
//! - `SUBWAY_FIXTURES=<dir>`: the trip feeds are read from the directory, each from
//!   `<name>.pb` (`gtfs.pb`, `gtfs-l.pb`, …; [`feeds::FEEDS`]). A feed without a
//!   file is left out, neither loaded nor failed, so tests need saved copies only of
//!   the feeds they use. The alerts are read from `alerts.json`.
//!
//!   To make a source fail, a test changes its file: a feed file that isn't a feed,
//!   or an `alerts.json` that isn't the alerts feed's JSON, fails as `bad data`, the
//!   same way a garbled download does; a directory without `alerts.json` fails the
//!   alerts as `no connection`, as when the MTA can't be reached. A file given in
//!   place of a directory fails every trip feed.
//! - `SUBWAY_NOW=<unix seconds>`: "now" is frozen at that time, usually the newest
//!   feed's timestamp, so the trains in saved feeds are still to come. A value that
//!   isn't a whole number of seconds stops the program with a panic, since it can
//!   only be a mistake in a test.
//!
//! Watch mode reads the feeds again on every refresh. For a test of what it does as
//! trips change, each variable can give a sequence: `SUBWAY_FIXTURES` several
//! directories, separated as in `PATH` (`:`, or `;` on Windows), and `SUBWAY_NOW`
//! several times, separated by commas. Each read of the trip feeds takes the next
//! directory, and "now" is the time in the same place in its list, the one for the
//! latest read; past the end of a list, its last stays. The alerts are always read
//! from the first directory. A single directory and a single time, as most tests
//! give, are a sequence of one.
//!
//! The feature is off by default and never enabled in release builds: the variables
//! do nothing in a binary built without it, and a build with both the feature and
//! optimizations fails to compile (see the crate root).

#[cfg(feature = "test-hooks")]
use std::ffi::OsStr;
#[cfg(feature = "test-hooks")]
use std::path::{Path, PathBuf};
#[cfg(feature = "test-hooks")]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use crate::alerts::{self, Alert, AlertCache};
#[cfg(feature = "test-hooks")]
use crate::feeds::FEEDS;
use crate::feeds::{self, FeedSet, FetchError};
use crate::time::Timestamp;

/// The eight trip feeds, fetched in parallel (ARR-1), or with test hooks, those
/// saved in `SUBWAY_FIXTURES`, in the next of its directories.
#[must_use]
pub fn trip_feeds() -> FeedSet {
    #[cfg(feature = "test-hooks")]
    if let Some(dirs) = std::env::var_os(FIXTURES_VAR) {
        let step = READS.fetch_add(1, Ordering::SeqCst);
        return feeds_from(&fixture_dir(&dirs, step));
    }
    feeds::fetch_all()
}

/// The service alerts (ALR-1), or with test hooks, those saved in the first
/// directory of `SUBWAY_FIXTURES`.
///
/// # Errors
///
/// Why they couldn't be loaded (OUT-6).
pub fn service_alerts() -> Result<Vec<Alert>, FetchError> {
    #[cfg(feature = "test-hooks")]
    if let Some(dirs) = std::env::var_os(FIXTURES_VAR) {
        return alerts_in(&dirs);
    }
    alerts::fetch()
}

/// Fetches the trip feeds and, if there's a cache, the alerts through it, at the same
/// time (ARR-1, ALR-8), so the alerts add nothing to the wait.
///
/// The alerts are those the cache has, even if its latest fetch failed, or if it has
/// none, why the latest fetch failed. They're a copy, so the cache isn't left
/// borrowed: alerts are a few dozen short texts, so copying them costs nothing
/// noticeable.
#[must_use]
pub fn feeds_and_alerts(
    cache: Option<&mut AlertCache>,
) -> (FeedSet, Option<Result<Vec<Alert>, FetchError>>) {
    std::thread::scope(|scope| {
        let alerts = cache.map(|cache| {
            scope.spawn(move || match cache.get(Instant::now(), service_alerts) {
                Some(alerts) => Ok(alerts.to_vec()),
                // The cache has an error whenever it has no alerts.
                None => Err(cache.error().cloned().unwrap_or(FetchError::Other)),
            })
        });
        let feeds = trip_feeds();
        let alerts = alerts.map(|thread| {
            thread
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        });
        (feeds, alerts)
    })
}

/// The current time, or with test hooks, the time in `SUBWAY_NOW` for the latest
/// read of the trip feeds.
#[must_use]
pub fn now() -> Timestamp {
    #[cfg(feature = "test-hooks")]
    if let Some(value) = std::env::var_os(NOW_VAR) {
        let step = READS.load(Ordering::SeqCst).saturating_sub(1);
        return frozen_now(&value, step);
    }
    Timestamp::now()
}

/// How many times the trip feeds have been read from `SUBWAY_FIXTURES` (test hooks
/// only), which says which of its directories, and of `SUBWAY_NOW`'s times, is the
/// current one.
#[cfg(feature = "test-hooks")]
static READS: AtomicUsize = AtomicUsize::new(0);

/// The directory of `dirs`, a value of `SUBWAY_FIXTURES`, for read number `step`,
/// counting from 0: the one in that place, or past the end, the last.
#[cfg(feature = "test-hooks")]
fn fixture_dir(dirs: &OsStr, step: usize) -> PathBuf {
    let dirs: Vec<PathBuf> = std::env::split_paths(dirs).collect();
    dirs.get(step).or(dirs.last()).cloned().unwrap_or_default()
}

/// The environment variable naming the directory of saved feeds (test hooks only).
#[cfg(feature = "test-hooks")]
const FIXTURES_VAR: &str = "SUBWAY_FIXTURES";

/// The environment variable that freezes the clock (test hooks only).
#[cfg(feature = "test-hooks")]
const NOW_VAR: &str = "SUBWAY_NOW";

/// The trip feeds saved in `dir`, in [`FEEDS`] order. Feeds without a file are left
/// out; a file that can't be read or isn't a feed is a failure, as a download would
/// be. A file in place of the directory fails every feed: checked here, since
/// Windows reports a path through a file as not found, not as "not a directory".
#[cfg(feature = "test-hooks")]
fn feeds_from(dir: &Path) -> FeedSet {
    let not_a_directory = dir.is_file();
    FeedSet::from_responses(FEEDS.iter().filter_map(|source| {
        if not_a_directory {
            return Some((source, Err(FetchError::Other)));
        }
        match std::fs::read(dir.join(format!("{}.pb", source.name))) {
            Ok(bytes) => Some((source, Ok(bytes))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => Some((source, Err(FetchError::Other))),
        }
    }))
}

/// The alerts saved in the first directory of `dirs`, a value of `SUBWAY_FIXTURES`,
/// whichever read of the trip feeds the program is at.
#[cfg(feature = "test-hooks")]
fn alerts_in(dirs: &OsStr) -> Result<Vec<Alert>, FetchError> {
    alerts_from(&fixture_dir(dirs, 0))
}

/// The alerts saved as `alerts.json` in `dir`. A missing file fails as if the MTA
/// couldn't be reached; one that isn't the feed's JSON, as bad data.
#[cfg(feature = "test-hooks")]
fn alerts_from(dir: &Path) -> Result<Vec<Alert>, FetchError> {
    match std::fs::read(dir.join("alerts.json")) {
        Ok(json) => alerts::parse(&json),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(FetchError::NoConnection),
        Err(_) => Err(FetchError::Other),
    }
}

/// The time `value`, a value of `SUBWAY_NOW`, gives for read number `step` of the
/// trip feeds, counting from 0: the time in that place among its comma-separated
/// times, in Unix seconds, or past the end, the last.
///
/// # Panics
///
/// If that time isn't a whole number of seconds in range: a mistake in a test.
#[cfg(feature = "test-hooks")]
fn frozen_now(value: &OsStr, step: usize) -> Timestamp {
    value
        .to_str()
        .and_then(|value| {
            let times: Vec<&str> = value.split(',').collect();
            times.get(step).or(times.last()).copied()
        })
        .and_then(|time| time.parse::<i64>().ok())
        .and_then(|seconds| Timestamp::from_second(seconds).ok())
        .unwrap_or_else(|| {
            panic!(
                "{NOW_VAR} must be times in Unix seconds, separated by commas, not {}",
                value.display()
            )
        })
}

#[cfg(all(test, feature = "test-hooks"))]
mod tests {
    use super::*;

    /// The repository's saved feeds and alerts.
    fn fixtures() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures"))
    }

    /// Test hooks: the saved feeds load in feed order, and feeds without a file are
    /// left out rather than failed.
    #[test]
    fn saved_feeds() {
        let set = feeds_from(fixtures());
        let loaded: Vec<&str> = set.feeds.iter().map(|feed| feed.source.name).collect();
        assert_eq!(loaded, ["gtfs", "gtfs-nqrw", "gtfs-l"]);
        assert_eq!(set.failures, []);
    }

    /// Test hooks, ARR-2: a file that isn't a feed fails as bad data.
    #[test]
    fn broken_feed() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("gtfs-l.pb"), "not a feed").unwrap();
        let set = feeds_from(dir.path());
        assert_eq!(set.feeds, []);
        assert_eq!(set.failures, [(&FEEDS[6], FetchError::BadData)]);
        assert!(set.all_failed());
    }

    /// Test hooks: a file in place of the directory fails every feed, on Windows too,
    /// where reading through it is "not found".
    #[test]
    fn file_in_place_of_a_directory() {
        let set = feeds_from(&fixtures().join("alerts.json"));
        assert_eq!(set.feeds, []);
        assert_eq!(set.failures.len(), FEEDS.len());
        assert!(set.all_failed());
    }

    /// Test hooks, ALR-1: alerts load from `alerts.json`; a broken file is bad data,
    /// and a missing one fails as if the network were down.
    #[test]
    fn saved_alerts() {
        assert_eq!(alerts_from(fixtures()).unwrap().len(), 48);
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(alerts_from(dir.path()), Err(FetchError::NoConnection));
        std::fs::write(dir.path().join("alerts.json"), "[]").unwrap();
        assert_eq!(alerts_from(dir.path()), Err(FetchError::BadData));
    }

    /// Test hooks: `SUBWAY_NOW` is Unix seconds, or several, separated by commas, one
    /// for each read of the trip feeds, the last staying.
    #[test]
    fn frozen_clock() {
        let second = |seconds| Timestamp::from_second(seconds).unwrap();
        assert_eq!(
            frozen_now(OsStr::new("1794673435"), 0),
            second(1_794_673_435)
        );
        assert_eq!(
            frozen_now(OsStr::new("1794673435"), 3),
            second(1_794_673_435)
        );
        let times = OsStr::new("100,130,161");
        let at: Vec<Timestamp> = (0..5).map(|step| frozen_now(times, step)).collect();
        assert_eq!(at, [100, 130, 161, 161, 161].map(second));
    }

    /// Test hooks: anything else is a mistake, and says so.
    #[test]
    #[should_panic(expected = "SUBWAY_NOW must be times in Unix seconds")]
    fn bad_frozen_clock() {
        let _ = frozen_now(OsStr::new("noon"), 0);
    }

    /// Test hooks: a time in a sequence that isn't one is a mistake too.
    #[test]
    #[should_panic(expected = "SUBWAY_NOW must be times in Unix seconds")]
    fn bad_time_in_a_sequence() {
        let _ = frozen_now(OsStr::new("100,,161"), 1);
    }

    /// Test hooks: the alerts come from the first directory of a sequence, whatever
    /// the others hold, however many reads of the trip feeds came first.
    #[test]
    fn alerts_from_the_first_directory() {
        // As after a few refreshes: no other test reads the trip feeds through the
        // hooks, which need the environment variables.
        READS.fetch_add(3, Ordering::SeqCst);
        let empty = tempfile::tempdir().unwrap();
        let first_full = std::env::join_paths([fixtures(), empty.path()]).unwrap();
        assert_eq!(alerts_in(&first_full).unwrap().len(), 48);
        let first_empty = std::env::join_paths([empty.path(), fixtures()]).unwrap();
        assert_eq!(alerts_in(&first_empty), Err(FetchError::NoConnection));
    }

    /// Test hooks: `SUBWAY_FIXTURES` is a directory, or several, separated as in
    /// `PATH`, one for each read of the trip feeds, the last staying.
    #[test]
    fn fixture_sequence() {
        let one = fixtures().as_os_str();
        assert_eq!(fixture_dir(one, 0), fixtures());
        assert_eq!(fixture_dir(one, 7), fixtures());
        let dirs = std::env::join_paths([Path::new("a"), Path::new("b/c")]).unwrap();
        let read: Vec<PathBuf> = (0..3).map(|step| fixture_dir(&dirs, step)).collect();
        assert_eq!(read, [PathBuf::from("a"), "b/c".into(), "b/c".into()]);
    }
}
