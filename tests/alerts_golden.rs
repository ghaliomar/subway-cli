//! Service alerts from `fixtures/alerts.json`, with the clock frozen at the newest
//! trip feed header, against the results recorded in two golden files:
//!
//! - `golden/alerts.tsv`: every alert as it's parsed, with its classification and
//!   timing: kind, label, urgency, whether it affects service, active, upcoming start,
//!   lead time, periods, scopes, header, "when" and description;
//! - `golden/alert-relevance.tsv`: the relevance groups the alerts are sorted into, in
//!   order, the flagged directions and the board's alerts, for scenarios at stations
//!   (Union Sq, 86 St on the Lexington Av line, Bedford Av, which has no alerts, Times
//!   Sq, Grand Central, Flushing, Myrtle-Wyckoff, 5 Av/53 St, St George, 116 St, Coney
//!   Island, Van Cortlandt, Far Rockaway), with and without lines and directions, and
//!   for lines alone; then the system-wide disruptions.
//!
//! If a change makes these tests fail on purpose, update the files as [`golden`]
//! describes, and review their diff.

#[path = "support/golden.rs"]
mod golden;

use std::collections::BTreeSet;

use jiff::Timestamp;
use subway::alerts::{Alert, disruptions, parse, relevant};
use subway::direction::Direction;
use subway::feeds;

/// The golden file of parsed alerts, in `tests/golden/`.
const ALERTS_FILE: &str = "alerts.tsv";

/// The recorded alerts.
const EXPECTED_ALERTS: &str = include_str!("golden/alerts.tsv");

/// The comments at the top of [`ALERTS_FILE`].
const ALERTS_HEADER: &str = "\
# Service alerts in tests/fixtures/alerts.json as parsed, checked by tests/alerts_golden.rs.
# alert<TAB>ID<TAB>kind<TAB>label<TAB>urgent<TAB>affects service<TAB>active<TAB>upcoming start\
<TAB>lead seconds<TAB>periods<TAB>route|stop|direction scopes<TAB>header<TAB>when<TAB>description
";

/// The golden file of relevance groups, in `tests/golden/`.
const RELEVANCE_FILE: &str = "alert-relevance.tsv";

/// The recorded relevance groups and disruptions.
const EXPECTED_RELEVANCE: &str = include_str!("golden/alert-relevance.tsv");

/// The comments at the top of [`RELEVANCE_FILE`].
const RELEVANCE_HEADER: &str = "\
# Which alerts concern a station or lines, checked by tests/alerts_golden.rs.
# scenario<TAB>name<TAB>stop IDs<TAB>routes<TAB>direction, then its groups of alert IDs
";

/// The names of a scenario's lines after its `scenario` line, in order.
const GROUPS: [&str; 5] = ["here", "line", "elsewhere", "flagged", "board"];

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
/// golden file.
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

/// An alert as an `alert` line of the golden file.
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

/// ALR-2 to ALR-4: every alert parses, and is classified and timed, as recorded.
#[test]
fn alerts_match_golden_file() {
    let now = snapshot_now();
    let alerts = parse(include_bytes!("fixtures/alerts.json")).unwrap();
    let found: Vec<String> = alerts.iter().map(|alert| describe(alert, now)).collect();
    if golden::updating() {
        golden::write(ALERTS_FILE, ALERTS_HEADER, &found);
        return;
    }

    let expected: Vec<&str> = EXPECTED_ALERTS
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect();
    assert_eq!(found.len(), expected.len(), "alerts in {ALERTS_FILE}");
    let differences: Vec<String> = expected
        .iter()
        .zip(&found)
        .filter(|(expected, found)| *expected != found)
        .map(|(expected, found)| format!("  expected {expected:?}\n  found    {found:?}"))
        .collect();
    assert!(
        differences.is_empty(),
        "{} of {} alerts differ from {ALERTS_FILE}:\n{}",
        differences.len(),
        alerts.len(),
        differences.join("\n")
    );
}

/// ALR-5, ALR-7: every scenario sorts the alerts into the recorded groups, in the same
/// order, with the same flagged directions and board alerts, and the system-wide
/// disruptions are the recorded ones. All differences are reported together.
#[test]
fn relevance_matches_golden_file() {
    let now = snapshot_now();
    let alerts = parse(include_bytes!("fixtures/alerts.json")).unwrap();
    // Each scenario's lines and the disruptions line, recorded and found, with the
    // scenario's name for messages.
    let mut expected: Vec<(&str, &str)> = Vec::new();
    let mut found: Vec<(&str, String)> = Vec::new();
    let mut scenario = "";
    let mut scenarios = 0;
    for line in EXPECTED_RELEVANCE.lines() {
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
                found.push((name, line.to_owned()));
                found.extend(
                    GROUPS
                        .iter()
                        .zip([
                            ids(&rel.here),
                            ids(&rel.line),
                            ids(&rel.elsewhere),
                            flagged.join(" "),
                            ids(&rel.board_alerts()),
                        ])
                        .map(|(group, ids)| (name, format!("{group}\t{ids}"))),
                );
                expected.push((name, line));
            }
            [group, _] if GROUPS.contains(&group) => expected.push((scenario, line)),
            ["disruptions", _] => {
                expected.push(("disruptions", line));
                found.push((
                    "disruptions",
                    format!("disruptions\t{}", ids(&disruptions(&alerts, now))),
                ));
            }
            _ if line.starts_with('#') => {}
            _ => panic!("malformed golden line: {line:?}"),
        }
    }
    if golden::updating() {
        let lines: Vec<String> = found.into_iter().map(|(_, line)| line).collect();
        golden::write(RELEVANCE_FILE, RELEVANCE_HEADER, &lines);
        return;
    }

    assert!(scenarios > 30, "only {scenarios} scenarios");
    assert_eq!(expected.len(), found.len(), "lines in {RELEVANCE_FILE}");
    let differences: Vec<String> = expected
        .iter()
        .zip(&found)
        .filter(|((_, expected), (_, found))| expected != found)
        .map(|((name, expected), (_, found))| {
            format!("  {name}:\n    expected {expected:?}\n    found    {found:?}")
        })
        .collect();
    assert!(
        differences.is_empty(),
        "{} lines differ from {RELEVANCE_FILE}:\n{}",
        differences.len(),
        differences.join("\n")
    );
}
