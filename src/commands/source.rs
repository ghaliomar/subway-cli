//! Where `show` and `alerts` get their data: the MTA's realtime feeds, and the clock.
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
//!   file is left out, neither loaded nor failed, as the Python version's tests did
//!   with their three saved feeds. The alerts are read from `alerts.json`.
//!
//!   To make a source fail, a test changes its file: a feed file that isn't a feed,
//!   or an `alerts.json` that isn't the alerts feed's JSON, fails as `bad data`, the
//!   same way a garbled download does; a directory without `alerts.json` fails the
//!   alerts as `no connection`, as when the MTA can't be reached.
//! - `SUBWAY_NOW=<unix seconds>`: "now" is frozen at that time, usually the newest
//!   feed's timestamp, so the trains in saved feeds are still to come. A value that
//!   isn't a whole number of seconds stops the program with a panic, since it can
//!   only be a mistake in a test.
//!
//! The feature is off by default and never enabled in release builds: the variables
//! do nothing in a binary built without it, and a build with both the feature and
//! optimizations fails to compile (see the crate root).

#[cfg(feature = "test-hooks")]
use std::ffi::OsStr;
#[cfg(feature = "test-hooks")]
use std::path::Path;

use crate::alerts::{self, Alert};
#[cfg(feature = "test-hooks")]
use crate::feeds::FEEDS;
use crate::feeds::{self, FeedSet, FetchError};
use crate::time::Timestamp;

/// The eight trip feeds, fetched in parallel (ARR-1), or with test hooks, those
/// saved in `SUBWAY_FIXTURES`.
#[must_use]
pub fn trip_feeds() -> FeedSet {
    #[cfg(feature = "test-hooks")]
    if let Some(dir) = std::env::var_os(FIXTURES_VAR) {
        return feeds_from(Path::new(&dir));
    }
    feeds::fetch_all()
}

/// The service alerts (ALR-1), or with test hooks, those saved in `SUBWAY_FIXTURES`.
///
/// # Errors
///
/// Why they couldn't be loaded (OUT-6).
pub fn service_alerts() -> Result<Vec<Alert>, FetchError> {
    #[cfg(feature = "test-hooks")]
    if let Some(dir) = std::env::var_os(FIXTURES_VAR) {
        return alerts_from(Path::new(&dir));
    }
    alerts::fetch()
}

/// The current time, or with test hooks, the time in `SUBWAY_NOW`.
#[must_use]
pub fn now() -> Timestamp {
    #[cfg(feature = "test-hooks")]
    if let Some(value) = std::env::var_os(NOW_VAR) {
        return frozen_now(&value);
    }
    Timestamp::now()
}

/// The environment variable naming the directory of saved feeds (test hooks only).
#[cfg(feature = "test-hooks")]
const FIXTURES_VAR: &str = "SUBWAY_FIXTURES";

/// The environment variable that freezes the clock (test hooks only).
#[cfg(feature = "test-hooks")]
const NOW_VAR: &str = "SUBWAY_NOW";

/// The trip feeds saved in `dir`, in [`FEEDS`] order. Feeds without a file are left
/// out; a file that can't be read or isn't a feed is a failure, as a download would
/// be.
#[cfg(feature = "test-hooks")]
fn feeds_from(dir: &Path) -> FeedSet {
    FeedSet::from_responses(FEEDS.iter().filter_map(|source| {
        match std::fs::read(dir.join(format!("{}.pb", source.name))) {
            Ok(bytes) => Some((source, Ok(bytes))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => Some((source, Err(FetchError::Other))),
        }
    }))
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

/// The time `value` gives, in Unix seconds.
///
/// # Panics
///
/// If `value` isn't a whole number of seconds in range: a mistake in a test.
#[cfg(feature = "test-hooks")]
fn frozen_now(value: &OsStr) -> Timestamp {
    value
        .to_str()
        .and_then(|value| value.parse::<i64>().ok())
        .and_then(|seconds| Timestamp::from_second(seconds).ok())
        .unwrap_or_else(|| {
            panic!(
                "{NOW_VAR} must be a time in Unix seconds, not {}",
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

    /// Test hooks: `SUBWAY_NOW` is Unix seconds.
    #[test]
    fn frozen_clock() {
        assert_eq!(
            frozen_now(OsStr::new("1794673435")),
            Timestamp::from_second(1_794_673_435).unwrap()
        );
    }

    /// Test hooks: anything else is a mistake, and says so.
    #[test]
    #[should_panic(expected = "SUBWAY_NOW must be a time in Unix seconds")]
    fn bad_frozen_clock() {
        let _ = frozen_now(OsStr::new("noon"));
    }
}
