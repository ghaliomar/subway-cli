//! Arrivals on the saved feeds, against the results recorded in `golden/arrivals.tsv`.
//!
//! The file holds, for scenarios at several stations, the arrivals after the line and
//! direction filter: Union Sq with line, direction and window options, 86 St, Bedford
//! Av, the ends of the L, 1 and 6, Times Sq, Grand Central, Atlantic Av and Coney
//! Island. Every field must match: route, express flag, direction, platform, time,
//! headsign (ARR-5), trip ID, and order. If a change makes this test fail on purpose, update
//! the file as [`golden`] describes, and review its diff.

#[path = "support/golden.rs"]
mod golden;

use jiff::{SignedDuration, Timestamp};
use subway::arrivals::{Arrival, Filter, upcoming};
use subway::direction::Direction;
use subway::feeds::parse;

/// The golden file's name in `tests/golden/`.
const FILE: &str = "arrivals.tsv";

/// The recorded results.
const EXPECTED: &str = include_str!("golden/arrivals.tsv");

/// The comments at the top of the golden file.
const HEADER: &str = "\
# Arrivals on the saved feeds, checked by tests/arrivals_golden.rs.
# scenario<TAB>name<TAB>platforms<TAB>lines<TAB>direction<TAB>window in minutes
# arrival<TAB>route<TAB>express<TAB>direction<TAB>platform<TAB>Unix time<TAB>headsign<TAB>trip ID
";

/// One scenario: what was asked, and the arrivals recorded for it.
struct Scenario<'a> {
    /// Its `scenario` line, as in the golden file.
    line: &'a str,
    /// A name for messages, such as "union sq -l L".
    name: &'a str,
    /// Platform stop IDs.
    platforms: Vec<&'a str>,
    /// The filter: lines and direction.
    filter: Filter,
    /// The window.
    window: SignedDuration,
    /// The expected arrivals, one line each, in [`describe`]'s format.
    arrivals: Vec<&'a str>,
}

/// An arrival as an `arrival` line of the golden file. A trip without an ID has an
/// empty last field.
fn describe(arrival: &Arrival) -> String {
    let direction = arrival.direction.letter();
    format!(
        "arrival\t{}\t{}\t{direction}\t{}\t{}\t{}\t{}",
        arrival.route,
        u8::from(arrival.express),
        arrival.platform,
        arrival.time.as_second(),
        arrival.headsign,
        arrival.trip_id.as_deref().unwrap_or("")
    )
}

/// Parses the golden file into scenarios.
fn scenarios() -> Vec<Scenario<'static>> {
    let mut scenarios: Vec<Scenario> = Vec::new();
    for line in EXPECTED.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields[..] {
            ["scenario", name, platforms, lines, direction, window] => scenarios.push(Scenario {
                line,
                name,
                platforms: platforms.split_whitespace().collect(),
                filter: Filter {
                    lines: lines
                        .split(',')
                        .filter(|l| !l.is_empty())
                        .map(String::from)
                        .collect(),
                    direction: match direction {
                        "N" => Some(Direction::North),
                        "S" => Some(Direction::South),
                        _ => None,
                    },
                },
                window: SignedDuration::from_mins(window.parse().unwrap()),
                arrivals: Vec::new(),
            }),
            ["arrival", _, _, _, _, _, _, _] => {
                scenarios.last_mut().unwrap().arrivals.push(line);
            }
            _ => panic!("malformed golden line: {line:?}"),
        }
    }
    scenarios
}

/// ARR-3 to ARR-5: every scenario gives the recorded arrivals, in the same order. All
/// differences are reported together.
#[test]
fn arrivals_match_golden_file() {
    let feeds: Vec<_> = [
        &include_bytes!("fixtures/gtfs-l.pb")[..],
        &include_bytes!("fixtures/gtfs-nqrw.pb")[..],
        &include_bytes!("fixtures/gtfs.pb")[..],
    ]
    .into_iter()
    .map(|bytes| parse(bytes).unwrap())
    .collect();
    let newest = feeds
        .iter()
        .filter_map(|f| f.header.timestamp)
        .max()
        .unwrap();
    let now = Timestamp::from_second(i64::try_from(newest).unwrap()).unwrap();

    let scenarios = scenarios();
    assert!(scenarios.len() > 20, "only {} scenarios", scenarios.len());
    let found: Vec<Vec<String>> = scenarios
        .iter()
        .map(|scenario| {
            upcoming(
                &feeds,
                &scenario.platforms,
                now,
                scenario.window,
                &scenario.filter,
            )
            .iter()
            .map(describe)
            .collect()
        })
        .collect();
    if golden::updating() {
        let mut lines = Vec::new();
        for (scenario, found) in scenarios.iter().zip(&found) {
            lines.push(scenario.line.to_owned());
            lines.extend(found.iter().cloned());
        }
        golden::write(FILE, HEADER, &lines);
        return;
    }

    let mut differences = Vec::new();
    let mut total = 0;
    for (scenario, found) in scenarios.iter().zip(&found) {
        total += scenario.arrivals.len();
        if *found != scenario.arrivals {
            differences.push(format!(
                "{}:\n  expected {:#?}\n  found    {found:#?}",
                scenario.name, scenario.arrivals
            ));
        }
    }
    assert!(total > 400, "only {total} arrivals in the golden file");
    assert!(
        differences.is_empty(),
        "{} of {} scenarios differ from {FILE}:\n{}",
        differences.len(),
        scenarios.len(),
        differences.join("\n")
    );
}
