//! Arrivals give the same results as the Python version of `subway`, on the fixtures.
//!
//! `fixtures/arrivals-parity.tsv` holds what the Python version's `upcoming()` returned,
//! after its command line's direction filter, for scenarios at several stations: Union
//! Sq with line, direction and window options, 86 St, Bedford Av, the ends of the L, 1
//! and 6, Times Sq, Grand Central, Atlantic Av and Coney Island. Every field must
//! match: route, express flag, direction, platform, time, and order.
//!
//! Headsigns are compared against what the bundled tables give (ARR-5), which the
//! generating script computed independently. They may differ from the Python version's,
//! which used tables from 2021. The fixture was recorded from the earlier Python
//! implementation, and the maintainer refreshes it; don't edit it by hand.

use jiff::{SignedDuration, Timestamp};
use subway::arrivals::{Arrival, Filter, upcoming};
use subway::direction::Direction;
use subway::feeds::parse;

/// The Python version's results.
const EXPECTED: &str = include_str!("fixtures/arrivals-parity.tsv");

/// One scenario: what was asked, and the arrivals the Python version found.
struct Scenario<'a> {
    /// A name for messages, such as "union sq -l L".
    name: &'a str,
    /// Platform stop IDs.
    platforms: Vec<&'a str>,
    /// The filter: lines and direction.
    filter: Filter,
    /// The window.
    window: SignedDuration,
    /// The expected arrivals, one line each, in [`describe`]'s format.
    arrivals: Vec<String>,
}

/// An arrival as a line in the fixture's format, minus Python's own headsign:
/// route, express, direction, platform, Unix time, headsign.
fn describe(arrival: &Arrival) -> String {
    let direction = arrival.direction.letter();
    format!(
        "{}\t{}\t{direction}\t{}\t{}\t{}",
        arrival.route,
        u8::from(arrival.express),
        arrival.platform,
        arrival.time.as_second(),
        arrival.headsign
    )
}

/// Parses the fixture into scenarios.
fn scenarios() -> Vec<Scenario<'static>> {
    let mut scenarios: Vec<Scenario> = Vec::new();
    for line in EXPECTED.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields[..] {
            ["scenario", name, platforms, lines, direction, window] => scenarios.push(Scenario {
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
            [
                "arrival",
                route,
                express,
                direction,
                platform,
                time,
                _python,
                expected,
            ] => {
                let row = [route, express, direction, platform, time, expected].join("\t");
                scenarios.last_mut().unwrap().arrivals.push(row);
            }
            _ => panic!("malformed fixture line: {line:?}"),
        }
    }
    scenarios
}

/// ARR-3 to ARR-5: every scenario gives the Python version's arrivals, in the same
/// order. All differences are reported together.
#[test]
fn arrivals_match_python() {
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
    let mut differences = Vec::new();
    let mut total = 0;
    for scenario in &scenarios {
        let found: Vec<String> = upcoming(
            &feeds,
            &scenario.platforms,
            now,
            scenario.window,
            &scenario.filter,
        )
        .iter()
        .map(describe)
        .collect();
        total += scenario.arrivals.len();
        if found != scenario.arrivals {
            differences.push(format!(
                "{}:\n  Python {:#?}\n  Rust   {found:#?}",
                scenario.name, scenario.arrivals
            ));
        }
    }
    assert!(total > 400, "only {total} arrivals in the fixture");
    assert!(
        differences.is_empty(),
        "{} of {} scenarios differ from Python:\n{}",
        differences.len(),
        scenarios.len(),
        differences.join("\n")
    );
}
