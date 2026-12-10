//! Service alerts give the same results as the Python version of `subway`, on the
//! fixture.
//!
//! `fixtures/alerts-parity.tsv` holds what the Python version made of
//! `fixtures/alerts.json`, with the clock frozen at the newest trip feed header:
//!
//! - every alert as `parse()` read it, with its classification and timing: kind, label,
//!   urgency, whether it affects service, active, upcoming start, lead time, periods,
//!   scopes, header, "when" and description;
//! - the groups `relevant()` sorted the alerts into, in order, the flagged directions
//!   and the board's alerts, for scenarios at stations (Union Sq, 86 St on the
//!   Lexington Av line, Bedford Av, which has no alerts, Times Sq, Grand Central,
//!   Flushing, Myrtle-Wyckoff, 5 Av/53 St, St George, 116 St, Coney Island, Van
//!   Cortlandt, Far Rockaway), with and without lines and directions, and for lines
//!   alone;
//! - the system-wide `disruptions()`.
//!
//! The fixture was recorded from the earlier Python implementation, and the maintainer
//! refreshes it; don't edit it by hand.

use std::collections::BTreeSet;

use jiff::Timestamp;
use subway::alerts::{Alert, disruptions, parse, relevant};
use subway::direction::Direction;
use subway::feeds;

/// The Python version's results.
const EXPECTED: &str = include_str!("fixtures/alerts-parity.tsv");

/// "Now" for the fixtures: the newest trip feed header timestamp, as for arrivals.
fn snapshot_now() -> Timestamp {
    let newest = [
        &include_bytes!("fixtures/gtfs-l.pb")[..],
        &include_bytes!("fixtures/gtfs-nqrw.pb")[..],
        &include_bytes!("fixtures/gtfs.pb")[..],
    ]
    .into_iter()
    .filter_map(|bytes| feeds::parse(bytes).unwrap().header.timestamp)
    .max()
    .unwrap();
    Timestamp::from_second(i64::try_from(newest).unwrap()).unwrap()
}

/// Text with backslashes, tabs, newlines and carriage returns escaped, as in the
/// fixture.
fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

/// Unix seconds, or `-` for none or the beginning of time.
fn unix(time: Option<Timestamp>) -> String {
    match time {
        Some(time) if time != Timestamp::MIN => time.as_second().to_string(),
        _ => "-".to_owned(),
    }
}

/// An alert as an `alert` line of the fixture.
fn describe(alert: &Alert, now: Timestamp) -> String {
    let periods: Vec<String> = alert
        .periods
        .iter()
        .map(|p| format!("{}..{}", unix(Some(p.start)), unix(p.end)))
        .collect();
    let scopes: Vec<String> = alert
        .scopes
        .iter()
        .map(|s| {
            format!(
                "{}|{}|{}",
                s.route.as_deref().unwrap_or("-"),
                s.stop_id.as_deref().unwrap_or("-"),
                s.direction.map_or("-", Direction::letter)
            )
        })
        .collect();
    [
        "alert".to_owned(),
        alert.id.clone(),
        alert.kind.clone(),
        alert.label().to_owned(),
        u8::from(alert.urgent()).to_string(),
        u8::from(alert.affects_service()).to_string(),
        u8::from(alert.active(now)).to_string(),
        unix(alert.upcoming_start(now)),
        alert.lead.as_secs().to_string(),
        periods.join(" "),
        scopes.join(" "),
        escape(&alert.header),
        escape(&alert.when),
        escape(&alert.description),
    ]
    .join("\t")
}

/// Alert IDs, space-separated.
fn ids(alerts: &[&Alert]) -> String {
    alerts
        .iter()
        .map(|a| a.id.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

/// ALR-2 to ALR-4: every alert parses, and is classified and timed, as in the Python
/// version.
#[test]
fn alerts_match_python() {
    let now = snapshot_now();
    let alerts = parse(include_bytes!("fixtures/alerts.json")).unwrap();
    let expected: Vec<&str> = EXPECTED
        .lines()
        .filter(|line| line.starts_with("alert\t"))
        .collect();
    assert_eq!(alerts.len(), expected.len());
    let differences: Vec<String> = alerts
        .iter()
        .zip(&expected)
        .map(|(alert, python)| (describe(alert, now), python))
        .filter(|(rust, python)| rust != *python)
        .map(|(rust, python)| format!("  Python {python:?}\n  Rust   {rust:?}"))
        .collect();
    assert!(
        differences.is_empty(),
        "{} of {} alerts differ from Python:\n{}",
        differences.len(),
        alerts.len(),
        differences.join("\n")
    );
}

/// ALR-5, ALR-7: every scenario sorts the alerts into the same groups, in the same
/// order, with the same flagged directions and board alerts, and the same disruptions,
/// as the Python version. All differences are reported together.
#[test]
fn relevance_matches_python() {
    let now = snapshot_now();
    let alerts = parse(include_bytes!("fixtures/alerts.json")).unwrap();
    // Group lines are prefixed with their scenario's name, for messages.
    let mut found: Vec<String> = Vec::new();
    let mut expected: Vec<String> = Vec::new();
    let mut scenario = "";
    let mut scenarios = 0;
    for line in EXPECTED.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields[..] {
            ["scenario", name, stop_ids, routes, direction] => {
                scenario = name;
                scenarios += 1;
                let stop_ids: Vec<&str> = stop_ids.split_whitespace().collect();
                let routes: Vec<&str> = routes.split_whitespace().collect();
                let direction = match direction {
                    "N" => Some(Direction::North),
                    "S" => Some(Direction::South),
                    _ => None,
                };
                let rel = relevant(&alerts, now, &routes, &stop_ids, direction);
                let flagged: BTreeSet<&str> =
                    rel.flagged_directions.iter().map(|d| d.letter()).collect();
                let flagged: Vec<&str> = flagged.into_iter().collect();
                found.extend([
                    format!("{name}: here\t{}", ids(&rel.here)),
                    format!("{name}: line\t{}", ids(&rel.line)),
                    format!("{name}: elsewhere\t{}", ids(&rel.elsewhere)),
                    format!("{name}: flagged\t{}", flagged.join(" ")),
                    format!("{name}: board\t{}", ids(&rel.board_alerts())),
                ]);
            }
            ["here" | "line" | "elsewhere" | "flagged" | "board", _] => {
                expected.push(format!("{scenario}: {line}"));
            }
            ["disruptions", _] => {
                expected.push(line.to_owned());
                found.push(format!("disruptions\t{}", ids(&disruptions(&alerts, now))));
            }
            _ if line.starts_with('#') || line.starts_with("alert\t") => {}
            _ => panic!("malformed fixture line: {line:?}"),
        }
    }
    assert!(scenarios > 30, "only {scenarios} scenarios");
    let differences: Vec<String> = expected
        .iter()
        .zip(&found)
        .filter(|(python, rust)| python != rust)
        .map(|(python, rust)| format!("  Python {python:?}\n  Rust   {rust:?}"))
        .collect();
    assert_eq!(expected.len(), found.len());
    assert!(
        differences.is_empty(),
        "{} lines differ from Python:\n{}",
        differences.len(),
        differences.join("\n")
    );
}
