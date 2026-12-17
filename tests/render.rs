//! Boards and alert lists drawn from real MTA data, captured as fixtures.
//!
//! The snapshots in `snapshots/` are drawn with color off at 60, 80, 120 and 160
//! columns, and one board in color too. They're the reference for the layout: review
//! any change to them with `cargo insta review`.
//!
//! `fixtures/python-render/` holds what the Python version of `subway` printed for the
//! same scenarios at 80 and 120 columns, and `snapshots_match_python_render` compares
//! the 80- and 120-column snapshots with it, line by line. The Rust layout is meant to
//! be faithful to it, not identical; when these tests were added, the only difference
//! was the trailing spaces that Rich, which drew the Python version's output, left on
//! some lines, and the comparison ignores them. Those files were recorded from the
//! earlier Python implementation, and the maintainer refreshes them; don't edit them by
//! hand.
//!
//! The clock is frozen at the newest feed header, as for the arrivals tests, and the
//! scenarios are what the CLI would draw for the command lines they're named after.

use std::path::Path;
use std::sync::LazyLock;

use jiff::{SignedDuration, Timestamp};
use subway::alerts::{Alert, board_routes, disruptions, parse, relevant};
use subway::arrivals::{Arrival, Filter, first_after, stale_minutes, upcoming};
use subway::direction::Direction;
use subway::feeds;
use subway::gtfs_rt::FeedMessage;
use subway::render::{Board, ColorMode, Text, alert_list};
use subway::stations::{Complex, complex_for_stop, complexes};

/// The widths every scenario is drawn at: a narrow terminal, the usual 80 columns, and
/// two wide enough for the side-by-side layout.
const WIDTHS: [usize; 4] = [60, 80, 120, 160];

/// The default window, 30 minutes.
const WINDOW: u32 = 30;

/// The fixture feeds by file name, in sorted order, parsed once.
static FEEDS: LazyLock<Vec<(&str, FeedMessage)>> = LazyLock::new(|| {
    [
        ("gtfs-l.pb", &include_bytes!("fixtures/gtfs-l.pb")[..]),
        ("gtfs-nqrw.pb", &include_bytes!("fixtures/gtfs-nqrw.pb")[..]),
        ("gtfs.pb", &include_bytes!("fixtures/gtfs.pb")[..]),
    ]
    .into_iter()
    .map(|(name, bytes)| (name, feeds::parse(bytes).unwrap()))
    .collect()
});

/// The fixture's service alerts, parsed once.
static ALERTS: LazyLock<Vec<Alert>> =
    LazyLock::new(|| parse(include_bytes!("fixtures/alerts.json")).unwrap());

/// The fixture feeds, except those named in `except`.
fn feeds(except: &[&str]) -> Vec<FeedMessage> {
    FEEDS
        .iter()
        .filter(|(name, _)| !except.contains(name))
        .map(|(_, feed)| feed.clone())
        .collect()
}

/// "Now" for the fixtures: the newest feed header timestamp.
fn snapshot_now() -> Timestamp {
    let newest = FEEDS
        .iter()
        .filter_map(|(_, feed)| feed.header.timestamp)
        .max()
        .unwrap();
    Timestamp::from_second(i64::try_from(newest).unwrap()).unwrap()
}

/// What the CLI would show for a station: `subway <args> [-l <lines>] [-d <direction
/// word>]`, with or without alerts.
struct Scenario {
    /// A platform of the station.
    stop_id: &'static str,
    /// The station as typed, for the alerts hint.
    args: &'static str,
    /// The `-l` lines.
    lines: Vec<String>,
    /// The `-d` direction word, if any.
    direction: Option<&'static str>,
    /// Whether to show alerts (`--alerts`, the default) or not (`--no-alerts`).
    alerts: bool,
}

impl Scenario {
    /// `subway <args> --no-alerts` at the station with `stop_id`.
    fn new(stop_id: &'static str, args: &'static str) -> Self {
        Scenario {
            stop_id,
            args,
            lines: Vec::new(),
            direction: None,
            alerts: false,
        }
    }

    /// With `-l <lines>`.
    fn lines(mut self, lines: &[&str]) -> Self {
        self.lines = lines.iter().map(|&line| line.to_owned()).collect();
        self
    }

    /// With `-d <word>`.
    fn direction(mut self, word: &'static str) -> Self {
        self.direction = Some(word);
        self
    }

    /// With alerts.
    fn with_alerts(mut self) -> Self {
        self.alerts = true;
        self
    }

    /// The station.
    fn station(&self) -> &'static Complex {
        complex_for_stop(self.stop_id).unwrap()
    }

    /// The direction asked for.
    fn parsed_direction(&self) -> Option<Direction> {
        self.direction
            .and_then(|word| subway::direction::parse(word).unwrap())
    }

    /// The `subway alerts` command for the "+ N more" line (CLI-12).
    fn hint(&self) -> String {
        let mut hint = vec!["subway alerts", self.args];
        let lines = self.lines.join(",");
        if !lines.is_empty() {
            hint.extend(["-l", &lines]);
        }
        if let Some(word) = self.direction {
            hint.extend(["-d", word]);
        }
        hint.join(" ")
    }

    /// The arrivals from `feeds` at `now`, and the first train each way after the
    /// window, as `subway show` finds them.
    fn arrivals(&self, feeds: &[FeedMessage], now: Timestamp) -> (Vec<Arrival>, Vec<Arrival>) {
        let station = self.station();
        let platforms: Vec<&str> = station.stop_ids().collect();
        let filter = Filter {
            lines: self.lines.clone(),
            direction: self.parsed_direction(),
        };
        let window = SignedDuration::from_mins(WINDOW.into());
        (
            upcoming(feeds, &platforms, now, window, &filter),
            first_after(feeds, &platforms, now, window, &filter),
        )
    }

    /// The board at each of `widths`, from all the fixture feeds and alerts at the
    /// fixtures' "now".
    fn draw_at(&self, widths: impl IntoIterator<Item = usize>) -> Vec<Vec<Text>> {
        let feeds = feeds(&[]);
        let now = snapshot_now();
        let (arrivals, later) = self.arrivals(&feeds, now);
        let station = self.station();
        let routes = board_routes(&self.lines, &station.routes, &arrivals);
        let stop_ids: Vec<&str> = station.stop_ids().collect();
        let relevant = relevant(
            ALERTS.iter(),
            now,
            &routes,
            &stop_ids,
            self.parsed_direction(),
        );
        let hint = self.hint();
        let board = Board {
            station,
            arrivals: &arrivals,
            now,
            lines: &self.lines,
            direction: self.parsed_direction(),
            window_minutes: WINDOW,
            later: &later,
            stale_minutes: stale_minutes(&feeds, now),
            retrying_every: None,
            failures: &[],
            alerts: self.alerts.then_some(&relevant),
            hint: &hint,
        };
        widths.into_iter().map(|width| board.draw(width)).collect()
    }

    /// The board at `width`.
    fn draw(&self, width: usize) -> Vec<Text> {
        self.draw_at([width]).remove(0)
    }
}

/// The boards to snapshot, by name: each is `subway <name>`.
fn boards() -> Vec<(&'static str, Scenario)> {
    vec![
        ("union_sq", Scenario::new("635", "union sq")),
        (
            "union_sq_l_L",
            Scenario::new("635", "union sq").lines(&["L"]),
        ),
        (
            "union_sq_d_up",
            Scenario::new("635", "union sq").direction("up"),
        ),
        (
            "union_sq_alerts",
            Scenario::new("635", "union sq").with_alerts(),
        ),
        (
            "86_st_lex_alerts",
            Scenario::new("626", "86 st lex").with_alerts(),
        ),
        ("bedford_av", Scenario::new("L08", "bedford av")),
        ("canarsie_terminal", Scenario::new("L29", "canarsie")),
    ]
}

/// Lines as text, one per line, without styles.
fn plain(lines: &[Text]) -> String {
    lines.iter().map(|line| line.plain() + "\n").collect()
}

/// BRD-1 to BRD-9: the fixture boards, with color off, at each width.
#[test]
fn board_snapshots() {
    for (name, scenario) in boards() {
        for width in WIDTHS {
            let text = plain(&scenario.draw(width));
            insta::with_settings!({
                description => format!("subway {} at {width} columns", name.replace('_', " ")),
                omit_expression => true,
            }, {
                insta::assert_snapshot!(format!("board_{name}_{width}"), text);
            });
        }
    }
}

/// BRD-7: five minutes later, with the N Q R W feed and the alerts failing: the data is
/// old, and both failures are listed under the trains.
#[test]
fn warnings_snapshots() {
    for (width, lines) in WIDTHS.into_iter().zip(draw_warnings(WIDTHS)) {
        let text = plain(&lines);
        insta::with_settings!({
            description => format!(
                "subway union sq at {width} columns, 5 min later, with N Q R W and alerts failing"
            ),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("board_warnings_{width}"), text);
        });
    }
}

/// `subway union sq` five minutes later, with the N Q R W feed and the alerts failing,
/// at each of `widths`.
fn draw_warnings(widths: impl IntoIterator<Item = usize>) -> Vec<Vec<Text>> {
    let feeds = feeds(&["gtfs-nqrw.pb"]);
    let now = snapshot_now() + SignedDuration::from_secs(5 * 60 + 20);
    let scenario = Scenario::new("635", "union sq");
    let (arrivals, later) = scenario.arrivals(&feeds, now);
    let failures = [
        "N Q R W (timed out)".to_owned(),
        "service alerts (no connection)".to_owned(),
    ];
    let stale = stale_minutes(&feeds, now);
    assert_eq!(stale, Some(5));
    let board = Board {
        station: scenario.station(),
        arrivals: &arrivals,
        now,
        lines: &[],
        direction: None,
        window_minutes: WINDOW,
        later: &later,
        stale_minutes: stale,
        retrying_every: None,
        failures: &failures,
        alerts: None,
        hint: "subway alerts union sq",
    };
    widths.into_iter().map(|width| board.draw(width)).collect()
}

/// An alert list's title and groups, as `(heading, alerts)`.
type AlertList<'a> = (String, Vec<(&'static str, Vec<&'a Alert>)>);

/// The alert lists to snapshot, by name: what `subway alerts 86 st lex`, `subway
/// alerts -l 7` and `subway alerts` print for the fixture's `alerts`.
fn alert_lists(alerts: &[Alert]) -> Vec<(&'static str, AlertList<'_>)> {
    let now = snapshot_now();
    let lex = complex_for_stop("626").unwrap();
    let routes: Vec<&str> = lex.routes.iter().map(String::as_str).collect();
    let stop_ids: Vec<&str> = lex.stop_ids().collect();
    let station = relevant(alerts, now, &routes, &stop_ids, None);
    let seven = relevant(alerts, now, &["7"], &[], None);
    vec![
        (
            "86_st_lex",
            (
                format!("Alerts · {}", lex.name),
                vec![
                    ("At this station", station.here),
                    ("Line-wide", station.line),
                    ("Elsewhere on these lines", station.elsewhere),
                ],
            ),
        ),
        (
            "l_7",
            (
                "Alerts · 7".to_owned(),
                vec![
                    ("Line-wide", seven.line),
                    ("Planned work and station changes", seven.elsewhere),
                ],
            ),
        ),
        (
            "disruptions",
            (
                "Current disruptions".to_owned(),
                vec![("", disruptions(alerts, now))],
            ),
        ),
    ]
}

/// `list` drawn at `width`.
fn draw_list((title, groups): &AlertList, width: usize) -> Vec<Text> {
    let groups: Vec<(&str, &[&Alert])> = groups
        .iter()
        .map(|(heading, alerts)| (*heading, alerts.as_slice()))
        .collect();
    alert_list(title, &groups, snapshot_now(), width)
}

/// BRD-10, ALR-LINE: the fixture's alerts in the three forms of `subway alerts`, with
/// color off, at each width.
#[test]
fn alert_list_snapshots() {
    for (name, list) in alert_lists(&ALERTS) {
        for width in WIDTHS {
            let text = plain(&draw_list(&list, width));
            insta::with_settings!({
                description => format!("subway alerts {} at {width} columns", name.replace('_', " ")),
                omit_expression => true,
            }, {
                insta::assert_snapshot!(format!("alerts_{name}_{width}"), text);
            });
        }
    }
}

/// BRD-1 to BRD-9, ALR-LINE, OUT-2a: one board in color, in 24-bit and 256-color
/// mode, to pin the styles: the bold name and headings, dim soon times and alert text,
/// the yellow ⚠ of a flagged direction, and the badges' colors. The escape character is
/// shown as `␛`.
#[test]
fn color_snapshots() {
    let lines = Scenario::new("626", "86 st lex").with_alerts().draw(80);
    for (mode, name) in [
        (ColorMode::TrueColor, "truecolor"),
        (ColorMode::Ansi256, "ansi256"),
    ] {
        let text: String = lines
            .iter()
            .map(|line| line.render(mode).replace('\u{1b}', "␛") + "\n")
            .collect();
        insta::with_settings!({
            description => format!("subway 86 st lex at 80 columns, {mode:?}"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("board_86_st_lex_alerts_80_{name}"), text);
        });
    }
}

/// The text an `insta` snapshot file holds, without its header.
fn snapshot_contents(file: &str) -> &str {
    let header = file
        .strip_prefix("---\n")
        .expect("a snapshot starts with ---");
    let end = header
        .find("\n---\n")
        .expect("a snapshot's header ends with ---");
    &header[end + "\n---\n".len()..]
}

/// The lines of `text` with trailing spaces trimmed, and without trailing blank lines.
fn trimmed_lines(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    while lines.last() == Some(&"") {
        lines.pop();
    }
    lines
}

/// SCOPE-2: every 80- and 120-column snapshot without colors matches what the Python
/// version printed for the same scenario, in `fixtures/python-render/`, line by line.
/// Trailing spaces don't count: Rich, which drew the Python version's output, left
/// them on some lines. A change that makes the layout differ fails here; if it's
/// meant to, say so in the pull request (see CONTRIBUTING.md).
#[test]
fn snapshots_match_python_render() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut names: Vec<String> = std::fs::read_dir(tests.join("snapshots"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        // The command-line tests keep their snapshots here too, as `cli__…`.
        .filter(|name| name.starts_with("render__"))
        .filter(|name| name.ends_with("_80.snap") || name.ends_with("_120.snap"))
        .collect();
    names.sort();
    // Seven boards, one with warnings and three alert lists, at two widths.
    assert_eq!(names.len(), 22, "{names:?}");
    for name in names {
        let scenario = name
            .strip_prefix("render__")
            .and_then(|name| name.strip_suffix(".snap"))
            .unwrap()
            .replace('_', "-");
        let python_file = tests
            .join("fixtures/python-render")
            .join(format!("{scenario}.txt"));
        let python = std::fs::read_to_string(&python_file)
            .unwrap_or_else(|error| panic!("{}: {error}", python_file.display()));
        let snapshot = std::fs::read_to_string(tests.join("snapshots").join(&name))
            .unwrap()
            .replace("\r\n", "\n");
        assert_eq!(
            trimmed_lines(snapshot_contents(&snapshot)),
            trimmed_lines(&python),
            "{name} differs from {}",
            python_file.display()
        );
    }
}

/// The widths the overflow tests check: every one from 40, which is narrower than
/// most terminals, to 200.
const ALL_WIDTHS: std::ops::RangeInclusive<usize> = 40..=200;

/// Checks that no line of `lines` is wider than `width`.
fn assert_fits(lines: &[Text], width: usize, what: &str) {
    for line in lines {
        assert!(
            line.width() <= width,
            "{what} at {width} columns: {:?} is {} wide",
            line.plain(),
            line.width()
        );
    }
}

/// BRD-1 to BRD-8, ALR-LINE, BRD-10: no line of the fixture boards or alert lists is
/// wider than the terminal, at any width from 40 to 200.
#[test]
fn nothing_overflows() {
    for (name, scenario) in boards() {
        for (width, lines) in ALL_WIDTHS.zip(scenario.draw_at(ALL_WIDTHS)) {
            assert_fits(&lines, width, name);
        }
    }
    for (width, lines) in ALL_WIDTHS.zip(draw_warnings(ALL_WIDTHS)) {
        assert_fits(&lines, width, "warnings");
    }
    for (name, list) in alert_lists(&ALERTS) {
        for width in ALL_WIDTHS {
            assert_fits(&draw_list(&list, width), width, name);
        }
    }
}

/// BRD-1 to BRD-8, ALR-LINE, BRD-10: every station's board and alert list fits too,
/// from the fixtures, with and without a line filter, at the widths where the layout
/// changes and a few between. Station names and platform labels vary more than the
/// fixture scenarios show: long names, long headings, reroutes.
#[test]
fn no_station_overflows() {
    let widths = [
        40, 41, 45, 50, 59, 60, 61, 79, 80, 100, 119, 120, 121, 159, 160, 200,
    ];
    let now = snapshot_now();
    for complex in complexes() {
        let all = Scenario::new(complex.first_stop_id(), &complex.name).with_alerts();
        let filtered = Scenario::new(complex.first_stop_id(), &complex.name)
            .lines(
                &complex
                    .routes
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
            )
            .with_alerts();
        for scenario in [all, filtered] {
            for (width, lines) in widths.into_iter().zip(scenario.draw_at(widths)) {
                assert_fits(&lines, width, &complex.name);
            }
        }
        let routes: Vec<&str> = complex.routes.iter().map(String::as_str).collect();
        let stop_ids: Vec<&str> = complex.stop_ids().collect();
        let found = relevant(ALERTS.iter(), now, &routes, &stop_ids, None);
        let list = (
            format!("Alerts · {} ({}) ↓", complex.name, routes.join(" ")),
            vec![
                ("At this station", found.here),
                ("Line-wide", found.line),
                ("Elsewhere on these lines", found.elsewhere),
            ],
        );
        for width in widths {
            assert_fits(&draw_list(&list, width), width, &complex.name);
        }
    }
}
