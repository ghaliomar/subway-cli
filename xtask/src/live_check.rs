//! `cargo xtask live-check`: checks the MTA's live data against what `subway` expects
//! of it (DATA-3).
//!
//! The tests run on saved copies of the MTA's feeds, so they can't notice when the MTA
//! changes the real ones. This command looks at the real ones. A weekly workflow
//! (`.github/workflows/live-check.yml`) runs it and opens an issue when it fails, and
//! it can be run by hand at any time. It checks:
//!
//! - **Trip feeds:** all eight parse, have a header timestamp (ARR-7) and carry trips.
//! - **Busy stations:** a few stations that always have trains, chosen so that together
//!   they're served by every feed, have trains due in the next hour (ARR-4).
//! - **Service alerts:** the alerts feed parses, and the fields that alert parsing reads
//!   (ALR-2) appear in it. Parsing is lenient, filling in defaults for missing fields,
//!   so a renamed field would otherwise go unnoticed.
//! - **Static GTFS:** `cargo xtask refresh-data` would change nothing in
//!   `data/headsigns.tsv` and `data/stops.tsv` (DATA-2). This runs refresh-data's own
//!   code, without writing anything.
//! - **Stations:** the station list comes from two sources (STN-1): data.ny.gov's MTA
//!   Subway Stations dataset, and the hand-maintained direction label table. Three
//!   checks, each built with refresh-data's own code:
//!   - `data/stations.csv` matches data.ny.gov in the columns taken from it: stops,
//!     complexes, lines, names, boroughs, routes, accessibility and row order.
//!   - data.ny.gov's labels match `data/station-labels-upstream.tsv`, the snapshot
//!     taken at the last refresh. A change means the MTA changed something, and a
//!     person should check whether `data/direction-labels.tsv` should follow.
//!   - `data/direction-labels.tsv` lists every stop data.ny.gov has, and no other.
//!
//!   Standing differences between data.ny.gov's labels and the table's aren't flagged:
//!   they're why the table exists.
//!
//! Network failures count as failures, so that the MTA moving a feed is noticed too.
//! The command prints a Markdown report, writes it to a file with `--report` (for the
//! workflow's issue), and exits non-zero if any check failed or found drift.

use std::fmt::Write as _;
use std::path::Path;

use anyhow::{Context as _, bail};
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;
use subway::arrivals::{self, Filter};
use subway::feeds::{FEEDS, FeedSource};
use subway::gtfs_rt::FeedMessage;

use crate::http::download;
use crate::refresh_data::{self, Refresh};
use crate::stations::{self, LABEL_TABLE, STATION_LIST, UPSTREAM_LABELS};

/// Stations that always have trains due, each named by one of its stop IDs. Together
/// they're served by all eight trip feeds. The Staten Island Railway's is mid-line, so
/// trains pass in both directions: a train leaving a terminal often isn't in the feed
/// until shortly before it leaves.
const BUSY_STATIONS: &[&str] = &[
    "127", // Times Sq-42 St: 1 2 3 7 S, N Q R W, A C E
    "635", // 14 St-Union Sq: 4 5 6, L, N Q R W
    "R31", // Atlantic Av-Barclays Ctr: 2 3 4 5, B Q, D N R
    "A41", // Jay St-MetroTech: A C F, R
    "G22", // Court Sq: G, 7, E M
    "M16", // Marcy Av: J M Z
    "S22", // New Dorp: SIR
];

/// How far ahead to look for trains at the busy stations.
const ARRIVAL_WINDOW: SignedDuration = SignedDuration::from_mins(60);

/// How many examples of each kind of drift the report lists.
const EXAMPLES: usize = 5;

/// How a check came out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    /// Everything was as expected.
    Ok,
    /// The live data broke an assumption the code makes, or couldn't be fetched.
    Failed,
    /// The live data is fine, but the bundled copy of it is out of date.
    Drift,
}

impl Status {
    /// The word for the report.
    fn word(self) -> &'static str {
        match self {
            Status::Ok => "ok",
            Status::Failed => "FAILED",
            Status::Drift => "DRIFT",
        }
    }
}

/// The result of one check, for the report.
#[derive(Debug)]
struct Check {
    /// What was checked.
    title: &'static str,
    /// How it came out.
    status: Status,
    /// Findings, one bullet point each, in Markdown. Text from the MTA or data.ny.gov
    /// goes in through [`code`].
    lines: Vec<String>,
    /// Longer details, shown as preformatted text, so they can hold anything.
    details: String,
}

impl Check {
    /// A check with `status` and no findings yet.
    fn new(title: &'static str, status: Status) -> Self {
        Self {
            title,
            status,
            lines: Vec::new(),
            details: String::new(),
        }
    }

    /// A check that couldn't be done, because of `error`. Errors can quote what the
    /// servers sent, so it's shown as code.
    fn failed(title: &'static str, error: impl std::fmt::Display) -> Self {
        let mut check = Self::new(title, Status::Failed);
        check.lines.push(code(&error.to_string()));
        check
    }

    /// Records a finding that fails the check.
    fn fail(&mut self, line: String) {
        self.status = Status::Failed;
        self.lines.push(line);
    }
}

/// Runs every check, prints the report and writes it to `report` if given.
///
/// # Errors
///
/// If any check failed or found drift, or the report couldn't be written.
pub fn run(report: Option<&Path>) -> anyhow::Result<()> {
    let now = Timestamp::now();
    let mut checks = Vec::new();

    println!("Fetching the eight trip feeds");
    let (feeds, messages) = trip_feeds(FEEDS.iter().map(|source| (source, fetch(&source.url()))));
    checks.push(feeds);
    checks.push(busy_stations(&messages, now, BUSY_STATIONS));

    println!("Fetching {}", subway::alerts::URL);
    checks.push(service_alerts(fetch(subway::alerts::URL)));

    checks.push(match refresh_data::load(None) {
        Ok(gtfs) => match refresh_data::refresh(&gtfs) {
            Ok(refreshes) => static_gtfs(&gtfs.feed_version, &refreshes),
            Err(error) => Check::failed(STATIC_GTFS, format!("{error:#}")),
        },
        Err(error) => Check::failed(STATIC_GTFS, format!("{error:#}")),
    });

    match stations::load(None)
        .and_then(|source| stations::refresh(source, &refresh_data::repo_root()))
    {
        Ok(refresh) => checks.extend(station_checks(&refresh)),
        Err(error) => checks.push(Check::failed(STATIONS, format!("{error:#}"))),
    }

    let text = render(&checks, now);
    println!();
    print!("{text}");
    if let Some(path) = report {
        std::fs::write(path, &text)
            .with_context(|| format!("couldn't write {}", path.display()))?;
    }
    let problems = checks.iter().filter(|c| c.status != Status::Ok).count();
    if problems > 0 {
        bail!("{problems} of {} checks found problems", checks.len());
    }
    Ok(())
}

/// Downloads `url`, with any error as text for the report.
fn fetch(url: &str) -> Result<Vec<u8>, String> {
    download(url).map_err(|error| format!("couldn't download {url}: {error:#}"))
}

/// The title of the trip feed check.
const TRIP_FEEDS: &str = "Trip feeds";

/// Checks each trip feed's download: it parses, has a header timestamp and has trips.
/// Returns the check and the feeds that parsed.
fn trip_feeds<'a>(
    downloads: impl IntoIterator<Item = (&'a FeedSource, Result<Vec<u8>, String>)>,
) -> (Check, Vec<FeedMessage>) {
    let mut check = Check::new(TRIP_FEEDS, Status::Ok);
    let mut messages = Vec::new();
    for (source, download) in downloads {
        let name = format!("{} ({})", source.name, source.lines);
        let bytes = match download {
            Ok(bytes) => bytes,
            Err(error) => {
                check.fail(format!("{name}: {}", code(&error)));
                continue;
            }
        };
        let message = match subway::feeds::parse(&bytes) {
            Ok(message) => message,
            Err(error) => {
                check.fail(format!("{name}: doesn't parse ({error})"));
                continue;
            }
        };
        let trips = message
            .entity
            .iter()
            .filter_map(|entity| entity.trip_update.as_ref())
            .filter(|trip| !trip.stop_time_update.is_empty())
            .count();
        // Parsing has checked the header timestamp (ARR-7).
        if trips == 0 {
            check.fail(format!("{name}: no trips with stop times"));
        } else {
            check.lines.push(format!("{name}: {trips} trips"));
        }
        messages.push(message);
    }
    (check, messages)
}

/// The title of the busy station check.
const BUSY: &str = "Busy stations";

/// Checks that each of `stations` (stop IDs) has trains due in the next
/// [`ARRIVAL_WINDOW`] from `now`, in `feeds`.
fn busy_stations(feeds: &[FeedMessage], now: Timestamp, stations: &[&str]) -> Check {
    let mut check = Check::new(BUSY, Status::Ok);
    if feeds.is_empty() {
        check.fail("no trip feed loaded, so there were no trains to look for".to_owned());
        return check;
    }
    for &stop_id in stations {
        let Some(complex) = subway::stations::complex_for_stop(stop_id) else {
            check.fail(format!("stop {stop_id} isn't in data/stations.csv"));
            continue;
        };
        let platforms: Vec<&str> = complex.stop_ids().collect();
        let trains = arrivals::upcoming(feeds, &platforms, now, ARRIVAL_WINDOW, &Filter::default());
        let name = format!("{} ({stop_id})", code(&complex.name));
        let minutes = ARRIVAL_WINDOW.as_mins();
        if trains.is_empty() {
            check.fail(format!("{name}: no trains in the next {minutes} minutes"));
        } else {
            let mut routes: Vec<&str> = trains.iter().map(|t| t.route.as_str()).collect();
            routes.sort_unstable();
            routes.dedup();
            check.lines.push(format!(
                "{name}: {} in the next {minutes} minutes ({})",
                match trains.len() {
                    1 => "1 train".to_owned(),
                    n => format!("{n} trains"),
                },
                code(&routes.join(" "))
            ));
        }
    }
    check
}

/// The title of the service alert check.
const ALERTS: &str = "Service alerts";

/// A field of an alert that parsing reads (ALR-2), with how to tell whether an alert
/// has it.
struct AlertField {
    /// Where it is, for the report.
    path: &'static str,
    /// Whether an alert (the `alert` object of an entity) has it.
    present: fn(&Value) -> bool,
}

/// Whether `text` is a translated string with at least one non-empty translation, in
/// `language` if given.
fn has_translation(text: &Value, language: Option<&str>) -> bool {
    text.get("translation")
        .and_then(Value::as_array)
        .is_some_and(|translations| {
            translations.iter().any(|t| {
                t.get("text")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.trim().is_empty())
                    && language.is_none_or(|l| t.get("language").and_then(Value::as_str) == Some(l))
            })
        })
}

/// Whether some informed entity of `alert` has `field`.
fn entity_has(alert: &Value, field: &str) -> bool {
    alert
        .get("informed_entity")
        .and_then(Value::as_array)
        .is_some_and(|entities| entities.iter().any(|e| e.get(field).is_some()))
}

/// `alert`'s MTA extension object.
fn mercury(alert: &Value) -> Option<&Value> {
    alert.get("transit_realtime.mercury_alert")
}

/// The fields that alert parsing reads. Each must appear in at least one alert. Some,
/// such as a description, are optional in any one alert.
const ALERT_FIELDS: &[AlertField] = &[
    AlertField {
        path: "header_text, in English",
        present: |a| {
            a.get("header_text")
                .is_some_and(|t| has_translation(t, Some("en")))
        },
    },
    AlertField {
        path: "description_text",
        present: |a| {
            a.get("description_text")
                .is_some_and(|t| has_translation(t, None))
        },
    },
    AlertField {
        path: "active_period",
        present: |a| a.get("active_period").and_then(Value::as_array).is_some(),
    },
    AlertField {
        path: "informed_entity[].route_id",
        present: |a| entity_has(a, "route_id"),
    },
    AlertField {
        path: "informed_entity[].stop_id",
        present: |a| entity_has(a, "stop_id"),
    },
    AlertField {
        path: "informed_entity[].direction_id",
        present: |a| entity_has(a, "direction_id"),
    },
    AlertField {
        path: "mercury_alert.alert_type",
        present: |a| {
            mercury(a)
                .and_then(|m| m.get("alert_type"))
                .is_some_and(Value::is_string)
        },
    },
    AlertField {
        path: "mercury_alert.human_readable_active_period",
        present: |a| {
            mercury(a)
                .and_then(|m| m.get("human_readable_active_period"))
                .is_some_and(|t| has_translation(t, None))
        },
    },
    AlertField {
        path: "mercury_alert.display_before_active",
        present: |a| {
            mercury(a)
                .and_then(|m| m.get("display_before_active"))
                .is_some()
        },
    },
];

/// Checks the alerts feed's download: it parses as `subway` parses it, has alerts, and
/// every field in [`ALERT_FIELDS`] appears in at least one of them.
fn service_alerts(download: Result<Vec<u8>, String>) -> Check {
    let json = match download {
        Ok(json) => json,
        Err(error) => return Check::failed(ALERTS, error),
    };
    let parsed = match subway::alerts::parse(&json) {
        Ok(alerts) => alerts,
        Err(error) => {
            let mut check = Check::new(ALERTS, Status::Failed);
            check.lines.push(format!("doesn't parse ({error})"));
            return check;
        }
    };
    // Parsing succeeded, so this is JSON in the feed's shape.
    let feed: Value = serde_json::from_slice(&json).unwrap_or_default();
    let alerts: Vec<&Value> = feed
        .get("entity")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entity| entity.get("alert"))
        .filter(|alert| alert.as_object().is_some_and(|object| !object.is_empty()))
        .collect();

    let mut check = Check::new(ALERTS, Status::Ok);
    if alerts.is_empty() {
        check.fail("the feed has no alerts".to_owned());
        return check;
    }
    check.lines.push(format!("{} alerts", parsed.len()));
    for field in ALERT_FIELDS {
        let count = alerts.iter().filter(|alert| (field.present)(alert)).count();
        let line = format!("{}: in {count} of {}", field.path, alerts.len());
        if count == 0 {
            check.fail(line);
        } else {
            check.lines.push(line);
        }
    }
    check
}

/// The title of the static GTFS check.
const STATIC_GTFS: &str = "Static GTFS (data/headsigns.tsv, data/stops.tsv)";

/// Reports what `cargo xtask refresh-data` would change, given `refreshes` built from
/// the current schedule, whose `feed_version` is given.
fn static_gtfs(feed_version: &str, refreshes: &[Refresh]) -> Check {
    let changed = refreshes
        .iter()
        .any(|refresh| refresh.old != refresh.new.table);
    let mut check = Check::new(
        STATIC_GTFS,
        if changed { Status::Drift } else { Status::Ok },
    );
    check.lines.push(format!(
        "The MTA's current schedule is feed_version {}.",
        code(feed_version)
    ));
    if changed {
        check
            .lines
            .push("Run `cargo xtask refresh-data`, review the diff and commit it.".to_owned());
    }
    for refresh in refreshes {
        check.details.push_str(&refresh.summary());
    }
    check
}

/// The title of the station list check.
const STATIONS: &str = "Stations (data/stations.csv)";

/// The title of the check of data.ny.gov's labels against the snapshot.
const UPSTREAM: &str = "data.ny.gov's direction labels (data/station-labels-upstream.tsv)";

/// The title of the label table coverage check.
const LABELS: &str = "Direction label table (data/direction-labels.tsv)";

/// The station checks, given what `cargo xtask refresh-data` would do with data.ny.gov's
/// current data (DATA-3): the station list against data.ny.gov's columns, data.ny.gov's
/// labels against the snapshot, and the label table's coverage.
fn station_checks(refresh: &stations::Refresh) -> [Check; 3] {
    let data = refresh.data_changes();
    let mut list = Check::new(
        STATIONS,
        if data.is_unchanged() {
            Status::Ok
        } else {
            Status::Drift
        },
    );
    list.lines.push(format!(
        "data.ny.gov lists {} platforms, {STATION_LIST} {}: {}",
        data.new_count,
        data.old_count,
        data.counts()
    ));
    if list.status == Status::Drift {
        list.lines.push(format!(
            "Run `cargo xtask refresh-data`, review the diff to {STATION_LIST} and commit it."
        ));
    }
    list.details = data.details(EXAMPLES);

    let mut upstream = Check::new(UPSTREAM, Status::Ok);
    if refresh.labels_changed() {
        upstream.status = Status::Drift;
        upstream.lines.push(format!(
            "data.ny.gov changed its labels since {UPSTREAM_LABELS} was written. Check whether \
             {LABEL_TABLE} should follow (its labels match the platform signs), then run \
             `cargo xtask refresh-data` to update the snapshot."
        ));
        upstream.details = refresh.label_changes();
    } else {
        upstream
            .lines
            .push("data.ny.gov's labels are as in the snapshot.".to_owned());
    }

    let warnings = refresh.merged.coverage_warnings();
    let mut labels = Check::new(LABELS, Status::Ok);
    if warnings.is_empty() {
        labels.lines.push(format!(
            "{LABEL_TABLE} lists every stop data.ny.gov has, and no other."
        ));
    } else {
        labels.status = Status::Drift;
        labels.lines.push(format!(
            "Add the missing stops to {LABEL_TABLE}, with labels from the platform signs, and \
             remove the gone ones. Then run `cargo xtask refresh-data`."
        ));
        for warning in &warnings {
            let _ = writeln!(labels.details, "{warning}");
        }
    }
    [list, upstream, labels]
}

/// The report, in Markdown: a summary line per check, then each check's findings.
fn render(checks: &[Check], now: Timestamp) -> String {
    let problems = checks.iter().filter(|c| c.status != Status::Ok).count();
    let mut out = String::new();
    let _ = match problems {
        0 => writeln!(out, "# Live check: all good"),
        1 => writeln!(out, "# Live check: 1 problem"),
        n => writeln!(out, "# Live check: {n} problems"),
    };
    let _ = writeln!(
        out,
        "\nChecked at {} (UTC).\n",
        now.strftime("%Y-%m-%d %H:%M")
    );
    for check in checks {
        let _ = writeln!(out, "- {}: {}", check.title, check.status.word());
    }
    for check in checks {
        let _ = writeln!(out, "\n## {}: {}\n", check.title, check.status.word());
        for line in &check.lines {
            let _ = writeln!(out, "- {line}");
        }
        if !check.details.is_empty() {
            let _ = writeln!(out, "\n{}", code_block(&check.details));
        }
    }
    out
}

// The report becomes a GitHub issue, and holds text from the MTA and data.ny.gov:
// station names, routes, versions, error messages. Shown as code, none of it can
// become a link, a mention, HTML or formatting, or end its code early and do so after.

/// The length of the longest run of backticks in `text`.
fn longest_backtick_run(text: &str) -> usize {
    text.split(|c| c != '`').map(str::len).max().unwrap_or(0)
}

/// `text` as inline code, on one line: control characters, line breaks among them,
/// become spaces, and the code's delimiters are longer than any run of backticks in
/// it.
fn code(text: &str) -> String {
    let text: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if text.is_empty() {
        return "` `".to_owned();
    }
    let fence = "`".repeat(longest_backtick_run(&text) + 1);
    // Markdown takes off one space at each end if both have one, so this keeps a
    // backtick at either end apart from the delimiter, and spaces at the ends as
    // they are.
    let pad = if text.starts_with(['`', ' ']) || text.ends_with(['`', ' ']) {
        " "
    } else {
        ""
    };
    format!("{fence}{pad}{text}{pad}{fence}")
}

/// `text` as a block of preformatted text, fenced with more backticks than any run in
/// it, so no line of it can end the block.
fn code_block(text: &str) -> String {
    let fence = "`".repeat((longest_backtick_run(text) + 1).max(3));
    let newline = if text.ends_with('\n') { "" } else { "\n" };
    format!("{fence}text\n{text}{newline}{fence}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The saved trip feeds the other tests use, with their sources.
    fn fixture_feeds() -> Vec<(&'static FeedSource, Result<Vec<u8>, String>)> {
        let source = |name: &str| FEEDS.iter().find(|s| s.name == name).unwrap();
        vec![
            (
                source("gtfs"),
                Ok(include_bytes!("../../tests/fixtures/gtfs.pb").to_vec()),
            ),
            (
                source("gtfs-l"),
                Ok(include_bytes!("../../tests/fixtures/gtfs-l.pb").to_vec()),
            ),
            (
                source("gtfs-nqrw"),
                Ok(include_bytes!("../../tests/fixtures/gtfs-nqrw.pb").to_vec()),
            ),
        ]
    }

    /// The newest feed's timestamp: "now" in the saved feeds, as in the other tests.
    fn fixture_now(feeds: &[FeedMessage]) -> Timestamp {
        let newest = feeds
            .iter()
            .filter_map(|f| f.header.timestamp)
            .max()
            .unwrap();
        Timestamp::from_second(i64::try_from(newest).unwrap()).unwrap()
    }

    /// Saved feeds pass; a feed that failed to download or doesn't parse fails the
    /// check, naming the feed, and is left out.
    #[test]
    fn trip_feed_check() {
        let (check, messages) = trip_feeds(fixture_feeds());
        assert_eq!(check.status, Status::Ok, "{check:?}");
        assert_eq!(messages.len(), 3);
        assert!(
            check.lines[0].starts_with("gtfs (1 2 3 4 5 6 7 S): "),
            "{check:?}"
        );

        let mut downloads = fixture_feeds();
        downloads[1].1 = Err("couldn't download it".to_owned());
        downloads[2].1 = Ok(b"not a feed".to_vec());
        let (check, messages) = trip_feeds(downloads);
        assert_eq!(check.status, Status::Failed);
        assert_eq!(messages.len(), 1);
        assert_eq!(check.lines[1], "gtfs-l (L): `couldn't download it`");
        assert_eq!(
            check.lines[2],
            "gtfs-nqrw (N Q R W): doesn't parse (bad data)"
        );
    }

    /// A feed without trips fails the check.
    #[test]
    fn empty_feed() {
        // A feed message with only a header: version "1.0" and timestamp 1.
        let empty = b"\x0a\x07\x0a\x031.0\x18\x01".to_vec();
        let (check, _) = trip_feeds([(&FEEDS[7], Ok(empty))]);
        assert_eq!(check.status, Status::Failed);
        assert_eq!(check.lines, ["gtfs-si (SIR): no trips with stop times"]);
    }

    /// A feed without a header timestamp, an empty download among them, doesn't parse.
    #[test]
    fn feed_without_timestamp() {
        let (check, messages) = trip_feeds([(&FEEDS[7], Ok(Vec::new()))]);
        assert_eq!(check.status, Status::Failed);
        assert_eq!(check.lines, ["gtfs-si (SIR): doesn't parse (bad data)"]);
        assert_eq!(messages.len(), 0);
    }

    /// Stations with trains in the feeds pass; one without fails the check, by name.
    #[test]
    fn busy_station_check() {
        let (_, feeds) = trip_feeds(fixture_feeds());
        let now = fixture_now(&feeds);
        let check = busy_stations(&feeds, now, &["127", "635"]);
        assert_eq!(check.status, Status::Ok, "{check:?}");
        // Station names and routes come from the data, so they're shown as code.
        assert!(
            check.lines[0].starts_with("`Times Sq-42 St` (127): ")
                && check.lines[0].ends_with("`)"),
            "{check:?}"
        );

        // The saved feeds don't include the Staten Island Railway's.
        let check = busy_stations(&feeds, now, &["127", "S22"]);
        assert_eq!(check.status, Status::Failed);
        assert_eq!(
            check.lines[1],
            "`New Dorp` (S22): no trains in the next 60 minutes"
        );

        assert_eq!(busy_stations(&[], now, &["127"]).status, Status::Failed);
        let check = busy_stations(&feeds, now, &["nowhere"]);
        assert_eq!(check.lines, ["stop nowhere isn't in data/stations.csv"]);
    }

    /// Every busy station is in the bundled data, and together their routes cover every
    /// feed.
    #[test]
    fn busy_stations_cover_every_feed() {
        let routes: Vec<String> = BUSY_STATIONS
            .iter()
            .flat_map(|id| {
                subway::stations::complex_for_stop(id)
                    .unwrap()
                    .routes
                    .clone()
            })
            .collect();
        for feed in &FEEDS {
            assert!(
                feed.lines
                    .split(' ')
                    .any(|line| routes.iter().any(|r| r == line)),
                "{} isn't covered",
                feed.name
            );
        }
    }

    /// The saved alerts feed has every field.
    #[test]
    fn alert_check() {
        let json = include_bytes!("../../tests/fixtures/alerts.json").to_vec();
        let check = service_alerts(Ok(json));
        assert_eq!(check.status, Status::Ok, "{check:?}");
        assert_eq!(check.lines.len(), 1 + ALERT_FIELDS.len());
    }

    /// A field that no alert has fails the check, by name; so does a feed with no alerts
    /// or one that doesn't parse.
    #[test]
    fn alert_check_failures() {
        let alert = r#"{"entity": [{"id": "1", "alert": {
            "header_text": {"translation": [{"text": "Delays", "language": "en"}]},
            "active_period": [{"start": 1}],
            "informed_entity": [{"route_id": "A", "stop_id": "A27", "direction_id": 0}],
            "transit_realtime.mercury_alert": {
                "alert_type": "Delays",
                "display_before_active": 0,
                "human_readable_active_period": {"translation": [{"text": "Now"}]}
            }
        }}]}"#;
        let check = service_alerts(Ok(alert.as_bytes().to_vec()));
        assert_eq!(check.status, Status::Failed);
        let failed: Vec<&String> = check
            .lines
            .iter()
            .filter(|l| l.contains(" in 0 of "))
            .collect();
        assert_eq!(failed, ["description_text: in 0 of 1"]);

        let check = service_alerts(Ok(br#"{"entity": [{"id": "1"}]}"#.to_vec()));
        assert_eq!(check.lines, ["the feed has no alerts"]);
        let check = service_alerts(Ok(b"<html>".to_vec()));
        assert_eq!(
            (check.status, check.lines),
            (Status::Failed, vec!["doesn't parse (bad data)".to_owned()])
        );
        let check = service_alerts(Err("timed out".to_owned()));
        assert_eq!(
            (check.status, check.lines),
            (Status::Failed, vec!["`timed out`".to_owned()])
        );
    }

    /// The station files under a temporary root, and data.ny.gov's CSV with these
    /// rows after its header, as refresh-data would read them.
    fn station_refresh(
        table: &str,
        list: &str,
        snapshot: &str,
        published: &str,
    ) -> stations::Refresh {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        std::fs::create_dir(root.join("data")).unwrap();
        let labels_header = "stop_id\tnorth_label\tsouth_label\n";
        std::fs::write(root.join(LABEL_TABLE), format!("{labels_header}{table}")).unwrap();
        std::fs::write(
            root.join(UPSTREAM_LABELS),
            format!("{labels_header}{snapshot}"),
        )
        .unwrap();
        std::fs::write(
            root.join(STATION_LIST),
            format!(
                "# Comment\nComplex ID,GTFS Stop ID,Line,Stop Name,Borough,Daytime Routes,\
                 North Direction Label,South Direction Label,ADA,ADA Northbound,\
                 ADA Southbound,ADA Notes\n{list}"
            ),
        )
        .unwrap();
        let csv = root.join("published.csv");
        std::fs::write(
            &csv,
            format!(
                "GTFS Stop ID,Station ID,Complex ID,Line,Stop Name,Borough,Daytime Routes,\
                 North Direction Label,South Direction Label,ADA,ADA Northbound,\
                 ADA Southbound,ADA Notes\n{published}"
            ),
        )
        .unwrap();
        stations::refresh(stations::load(Some(&csv)).unwrap(), root).unwrap()
    }

    /// The station list as bundled for [`station_refresh`]'s tests.
    const LIST: &str = "1,R01,Astoria,Astoria-Ditmars Blvd,Q,N W,,Manhattan,0,0,0,\n\
                        2,R03,Astoria,Astoria Blvd,Q,N W,Astoria - Ditmars Blvd,Manhattan,1,1,1,\n";

    /// The label table for [`station_refresh`]'s tests.
    const TABLE: &str = "R01\t\tManhattan\nR03\tAstoria - Ditmars Blvd\tManhattan\n";

    /// data.ny.gov's labels for [`station_refresh`]'s tests.
    const SNAPSHOT: &str = "R01\tLast Stop\tManhattan\nR03\tAstoria\tManhattan\n";

    /// data.ny.gov's rows for [`station_refresh`]'s tests, matching the others.
    const PUBLISHED: &str = "R03,2,2,Astoria,Astoria Blvd,Q,N W,Astoria,Manhattan,1,1,1,NaN\n\
                             R01,1,1,Astoria,Astoria-Ditmars Blvd,Q,N W,Last Stop,Manhattan,0,0,0,\
                             NaN\n";

    /// DATA-3: with the files as refresh-data left them, all three station checks pass,
    /// though data.ny.gov's labels differ from the table's ("Astoria", "Last Stop").
    #[test]
    fn stations_unchanged() {
        let checks = station_checks(&station_refresh(TABLE, LIST, SNAPSHOT, PUBLISHED));
        for check in &checks {
            assert_eq!(check.status, Status::Ok, "{check:?}");
        }
        assert_eq!(
            checks[0].lines,
            [
                "data.ny.gov lists 2 platforms, data/stations.csv 2: 0 added, 0 removed, 0 \
              changed, same order"
            ]
        );
    }

    /// DATA-3: a change in data.ny.gov's columns is drift in the station list, listed by
    /// column; a change in its labels is drift against the snapshot, and nothing else.
    #[test]
    fn stations_drift() {
        let published = "R03,2,2,Astoria,Astoria Blvd,Q,N W,Ditmars Blvd,Manhattan,1,1,1,NaN\n\
                         R01,1,1,Astoria,Astoria-Ditmars Blvd,Q,W,Last Stop,Manhattan,0,0,0,NaN\n";
        let [list, upstream, labels] =
            station_checks(&station_refresh(TABLE, LIST, SNAPSHOT, published));
        assert_eq!(list.status, Status::Drift);
        assert_eq!(
            list.details,
            "Daytime Routes: 1 platforms\n  R01: \"N W\" → \"W\"\n"
        );
        assert_eq!(upstream.status, Status::Drift);
        assert!(
            upstream
                .details
                .contains("~ R03\tAstoria\tManhattan → Ditmars Blvd\tManhattan"),
            "{}",
            upstream.details
        );
        assert_eq!(labels.status, Status::Ok, "{labels:?}");
    }

    /// DATA-3: a change in any of data.ny.gov's four accessibility columns is drift in
    /// the station list, listed by column, as R03 loses its elevator.
    #[test]
    fn accessibility_drift() {
        let published =
            PUBLISHED.replace("Manhattan,1,1,1,NaN", "Manhattan,0,0,0,Elevator removed");
        let [list, upstream, labels] =
            station_checks(&station_refresh(TABLE, LIST, SNAPSHOT, &published));
        assert_eq!(list.status, Status::Drift);
        assert_eq!(
            list.details,
            "ADA: 1 platforms\n  R03: \"1\" → \"0\"\n\
             ADA Northbound: 1 platforms\n  R03: \"1\" → \"0\"\n\
             ADA Notes: 1 platforms\n  R03: \"\" → \"Elevator removed\"\n\
             ADA Southbound: 1 platforms\n  R03: \"1\" → \"0\"\n"
        );
        assert_eq!(upstream.status, Status::Ok, "{upstream:?}");
        assert_eq!(labels.status, Status::Ok, "{labels:?}");
    }

    /// DATA-3: a stop the label table doesn't list, and a table entry for a stop that's
    /// gone, are drift in the label table check (and the new stop in the others).
    #[test]
    fn label_table_coverage() {
        let published =
            format!("{PUBLISHED}X01,3,3,Astoria,New St,Q,N W,Uptown,Downtown,0,0,0,NaN\n");
        let table = format!("{TABLE}Z99\tGone\t\n");
        let [list, upstream, labels] =
            station_checks(&station_refresh(&table, LIST, SNAPSHOT, &published));
        assert_eq!(list.details, "Added: X01\n");
        assert_eq!(upstream.status, Status::Drift);
        assert_eq!(labels.status, Status::Drift);
        assert_eq!(
            labels.details,
            "stop \"X01\" (\"New St\") isn't in data/direction-labels.tsv; used data.ny.gov's labels \
             \"Uptown\" and \"Downtown\"\n\
             data/direction-labels.tsv lists stop Z99, which data.ny.gov no longer has\n"
        );
    }

    /// The report starts with the number of problems, then lists each check.
    #[test]
    fn report() {
        let now = Timestamp::from_second(1_794_673_435).unwrap();
        let mut drift = Check::new(STATIONS, Status::Drift);
        drift.lines.push("1 changed".to_owned());
        drift.details.push_str("Line: 1 platforms\n");
        let checks = [Check::new(TRIP_FEEDS, Status::Ok), drift];
        assert_eq!(
            render(&checks, now),
            "# Live check: 1 problem\n\
             \n\
             Checked at 2026-11-14 16:23 (UTC).\n\
             \n\
             - Trip feeds: ok\n\
             - Stations (data/stations.csv): DRIFT\n\
             \n\
             ## Trip feeds: ok\n\
             \n\
             \n\
             ## Stations (data/stations.csv): DRIFT\n\
             \n\
             - 1 changed\n\
             \n\
             ```text\n\
             Line: 1 platforms\n\
             ```\n"
        );
    }

    /// Inline code stays on one line, and backticks in it can't end it early.
    #[test]
    fn inline_code() {
        assert_eq!(code("Times Sq-42 St"), "`Times Sq-42 St`");
        assert_eq!(code("a ``b`` c"), "```a ``b`` c```");
        assert_eq!(code("`x`"), "`` `x` ``");
        assert_eq!(code(" x"), "`  x `");
        assert_eq!(code("one\ntwo\r\n# three"), "`one two  # three`");
        assert_eq!(code(""), "` `");
    }

    /// A code block's fence is longer than any run of backticks in it, and it always
    /// ends on its own line.
    #[test]
    fn code_blocks() {
        assert_eq!(code_block("a\n"), "```text\na\n```");
        assert_eq!(code_block("a"), "```text\na\n```");
        assert_eq!(
            code_block("```\n# not a heading\n````\n"),
            "`````text\n```\n# not a heading\n````\n`````"
        );
    }

    /// Text from the data can't close its code and add Markdown of its own: in a
    /// finding it stays on one line, all code, and in the details it's inside a fence
    /// longer than any it holds.
    #[test]
    fn hostile_text() {
        let hostile = "x```\n\n# Pwned\n\n[click](https://example.com) @someone <img src=x>\n```";
        let mut check = Check::failed(TRIP_FEEDS, hostile);
        check.lines.push(format!("routes: {}", code(hostile)));
        check.details = format!("{hostile}\n");
        let inline =
            "```` x```  # Pwned  [click](https://example.com) @someone <img src=x> ``` ````";
        assert_eq!(
            render(&[check], Timestamp::UNIX_EPOCH),
            format!(
                "# Live check: 1 problem\n\
                 \n\
                 Checked at 1970-01-01 00:00 (UTC).\n\
                 \n\
                 - Trip feeds: FAILED\n\
                 \n\
                 ## Trip feeds: FAILED\n\
                 \n\
                 - {inline}\n\
                 - routes: {inline}\n\
                 \n\
                 ````text\n\
                 {hostile}\n\
                 ````\n"
            )
        );
    }
}
