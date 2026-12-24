//! Boards and alert lists drawn from real MTA data, captured as fixtures.
//!
//! The snapshots in `snapshots/` are drawn with color off at 60, 80, 120 and 160
//! columns, and one board in color too. They're the reference for the layout: review
//! any change to them with `cargo insta review`.
//!
//! The clock is frozen at the newest feed header, as for the arrivals tests, and the
//! scenarios are what the CLI would draw for the command lines they're named after.

use std::sync::LazyLock;

use jiff::{SignedDuration, Timestamp};
use subway::alerts::{Alert, Relevant, board_routes, disruptions, parse, relevant};
use subway::arrivals::{Arrival, Filter, first_after, stale_minutes, upcoming};
use subway::direction::Direction;
use subway::feeds;
use subway::gtfs_rt::FeedMessage;
use subway::render::{Board, ColorMode, Text, alert_list, draw_boards};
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
    /// The `--walk` minutes, if any.
    walk: Option<u32>,
    /// Whether to give each train's trip ID (`--trips`).
    trips: bool,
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
            walk: None,
            trips: false,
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

    /// With `--walk <minutes>`.
    fn walk(mut self, minutes: u32) -> Self {
        self.walk = Some(minutes);
        self
    }

    /// With `--trips`.
    fn trips(mut self) -> Self {
        self.trips = true;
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
            walk: self.walk,
            later: &later,
            stale_minutes: stale_minutes(&feeds, now),
            retrying_every: None,
            failures: &[],
            alerts: self.alerts.then_some(&relevant),
            hint: &hint,
            footer: true,
            trips: self.trips,
            bell: None,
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
        walk: None,
        later: &later,
        stale_minutes: stale,
        retrying_every: None,
        failures: &failures,
        alerts: None,
        hint: "subway alerts union sq",
        footer: true,
        trips: false,
        bell: None,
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

/// Lines in color, in 24-bit mode, with the escape character shown as `␛`.
fn truecolor(lines: &[Text]) -> String {
    lines
        .iter()
        .map(|line| line.render(ColorMode::TrueColor).replace('\u{1b}', "␛") + "\n")
        .collect()
}

/// BRD-1, BRD-4: `subway union sq --walk 6`, with color off and in color, at 40, 80
/// and side by side at 120 columns: the times below 6 minutes are dimmed, as those of a
/// minute or less always are, and the header says `6 min walk`, dim, with color off
/// too; at 40 columns, where the name doesn't fit beside it and the time, under the
/// time. The trains are the same as without `--walk`, and so is the rest of the
/// header. The escape character is shown as `␛`.
#[test]
fn walk_snapshots() {
    let without = Scenario::new("635", "union sq");
    let with = Scenario::new("635", "union sq").walk(6);
    for width in [40, 80, 120] {
        let lines = with.draw(width);
        let plain_lines = plain(&lines);
        let header = if width < 44 { 2 } else { 1 };
        let rows = |text: &str| -> Vec<String> {
            text.lines()
                .skip_while(|line| !line.starts_with('↑'))
                .map(str::to_owned)
                .collect()
        };
        let before = plain(&without.draw(width));
        assert_eq!(rows(&plain_lines), rows(&before), "{width}");
        assert_eq!(
            plain_lines.lines().count(),
            before.lines().count() + header - 1,
            "{width}"
        );
        assert!(plain_lines.contains("6 min walk"), "{width}");
        insta::with_settings!({
            description => format!("subway union sq --walk 6 at {width} columns"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("board_union_sq_walk_6_{width}"), plain_lines);
        });
        insta::with_settings!({
            description => format!("subway union sq --walk 6 at {width} columns, TrueColor"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("board_union_sq_walk_6_{width}_truecolor"), truecolor(&lines));
        });
    }
}

/// What the CLI would show for a favorite of the stations in `scenarios`, each with
/// its own lines and direction, at each of `widths`: one board each, stacked, with
/// the alerts of all of them, each once, under the last, which `hint` lists in full.
fn draw_stacked(
    scenarios: &[Scenario],
    hint: &str,
    widths: impl IntoIterator<Item = usize>,
) -> Vec<Vec<Text>> {
    let feeds = feeds(&[]);
    let now = snapshot_now();
    let trains: Vec<(Vec<Arrival>, Vec<Arrival>)> = scenarios
        .iter()
        .map(|scenario| scenario.arrivals(&feeds, now))
        .collect();
    let parts: Vec<Relevant> = scenarios
        .iter()
        .zip(&trains)
        .map(|(scenario, (arrivals, _))| {
            let station = scenario.station();
            let routes = board_routes(&scenario.lines, &station.routes, arrivals);
            let stop_ids: Vec<&str> = station.stop_ids().collect();
            relevant(
                ALERTS.iter(),
                now,
                &routes,
                &stop_ids,
                scenario.parsed_direction(),
            )
        })
        .collect();
    let mut merged = Relevant::merge(&parts, now);
    merged.flagged_directions = parts.last().unwrap().flagged_directions.clone();
    let last = scenarios.len() - 1;
    let boards: Vec<Board> = scenarios
        .iter()
        .zip(&trains)
        .enumerate()
        .map(|(index, (scenario, (arrivals, later)))| Board {
            station: scenario.station(),
            arrivals,
            now,
            lines: &scenario.lines,
            direction: scenario.parsed_direction(),
            window_minutes: WINDOW,
            walk: scenario.walk,
            later,
            stale_minutes: stale_minutes(&feeds, now),
            retrying_every: None,
            failures: &[],
            alerts: Some(if index == last {
                &merged
            } else {
                &parts[index]
            }),
            hint,
            footer: index == last,
            trips: false,
            bell: None,
        })
        .collect();
    widths
        .into_iter()
        .map(|width| draw_boards(&boards, width))
        .collect()
}

/// A favorite `commute` of 86 St on the Lexington Av line, downtown, 4 minutes'
/// walk away, and 14 St-Union Sq for the 4, 5 and 6, whose alerts are much the same.
fn commute() -> Vec<Scenario> {
    vec![
        Scenario::new("626", "commute").direction("down").walk(4),
        Scenario::new("635", "commute").lines(&["4", "5", "6"]),
    ]
}

/// A favorite of the same two stations as [`commute`], each with its own walking time:
/// 4 minutes to 86 St, 9 to 14 St-Union Sq.
fn two_walks() -> Vec<Scenario> {
    vec![
        Scenario::new("626", "commute").direction("down").walk(4),
        Scenario::new("635", "commute")
            .lines(&["4", "5", "6"])
            .walk(9),
    ]
}

/// BRD-1, BRD-4: a favorite of two stations, each with its own walking time: each
/// board's header says its own, and dims its own trains for it, with color off and
/// in color, at 40, 80 and side by side at 120 columns. A station without one says
/// nothing, as for [`commute`]'s second. The escape character is shown as `␛`.
#[test]
fn stacked_walk_snapshots() {
    let hint = "subway alerts commute";
    for (width, lines) in
        [40, 80, 120]
            .into_iter()
            .zip(draw_stacked(&two_walks(), hint, [40, 80, 120]))
    {
        let text = plain(&lines);
        assert_eq!(text.matches("4 min walk").count(), 1, "{text}");
        assert_eq!(text.matches("9 min walk").count(), 1, "{text}");
        insta::with_settings!({
            description => format!("subway commute, of 86 St lex -d down with 4 min walk and union sq -l 4,5,6 with 9, at {width} columns"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("board_commute_walks_{width}"), text);
        });
        insta::with_settings!({
            description => format!("subway commute, of 86 St lex -d down with 4 min walk and union sq -l 4,5,6 with 9, at {width} columns, TrueColor"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("board_commute_walks_{width}_truecolor"), truecolor(&lines));
        });
    }
    let text = plain(&draw_stacked(&commute(), hint, [80]).remove(0));
    assert_eq!(text.matches("min walk").count(), 1, "{text}");
    assert!(
        text.lines()
            .next()
            .unwrap()
            .ends_with("4 min walk · updated 11:23:55"),
        "{text}"
    );
}

/// BRD-1 to BRD-8, ALR-5: a favorite of two stations, one board each, stacked, each
/// with its own heading, the first with its ⚠ for a service change downtown, and the
/// alerts of both under the last, each once, at most four, with how many more there
/// are; with color off at 80 columns and side by side at 120, and in color at 80. The
/// escape character is shown as `␛`.
#[test]
fn stacked_board_snapshots() {
    let hint = "subway alerts commute";
    for (width, lines) in [80, 120]
        .into_iter()
        .zip(draw_stacked(&commute(), hint, [80, 120]))
    {
        insta::with_settings!({
            description => format!("subway commute, of 86 St lex -d down and union sq -l 4,5,6, at {width} columns"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("board_commute_{width}"), plain(&lines));
        });
    }
    let lines = draw_stacked(&commute(), hint, [80]).remove(0);
    let text = truecolor(&lines);
    insta::with_settings!({
        description => "subway commute, of 86 St lex -d down and union sq -l 4,5,6, at 80 columns, TrueColor",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("board_commute_80_truecolor", text);
    });
}

/// ALR-5, BRD-8: under stacked boards, an alert for both stations is listed once, and
/// one board's alerts, drawn alone, are those of its station.
#[test]
fn stacked_boards_list_alerts_once() {
    let text = plain(&draw_stacked(&commute(), "", [200]).remove(0));
    // The 4, 5 and 6 skip 86 St downtown: here for one, elsewhere for the other.
    assert_eq!(text.matches("skip 86 St").count(), 1, "{text}");
    assert_eq!(text.matches("updated ").count(), 2, "{text}");
    assert_eq!(text.matches("more alert").count(), 1, "{text}");
    let one = Scenario::new("626", "commute")
        .direction("down")
        .walk(4)
        .with_alerts();
    let alone = plain(&draw_stacked(&commute()[..1], &one.hint(), [200]).remove(0));
    assert_eq!(alone, plain(&one.draw(200)));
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
    let hint = "subway alerts commute";
    for (width, lines) in ALL_WIDTHS.zip(draw_stacked(&commute(), hint, ALL_WIDTHS)) {
        assert_fits(&lines, width, "commute");
    }
    for (width, lines) in ALL_WIDTHS.zip(draw_stacked(&two_walks(), hint, ALL_WIDTHS)) {
        assert_fits(&lines, width, "commute with walks");
    }
    let walk = Scenario::new("635", "union sq").walk(6);
    for (width, lines) in ALL_WIDTHS.zip(walk.draw_at(ALL_WIDTHS)) {
        assert_fits(&lines, width, "union sq --walk 6");
    }
    for (name, list) in alert_lists(&ALERTS) {
        for width in ALL_WIDTHS {
            assert_fits(&draw_list(&list, width), width, name);
        }
    }
}

/// BRD-1 to BRD-8, ALR-LINE, BRD-10: every station's board and alert list fits too,
/// from the fixtures, with and without a line filter, the filtered one with the
/// longest walking time in its header, at the widths where the layout changes and a
/// few between. Station names and platform labels vary more than the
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
            .walk(60)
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

/// `subway union sq --trips`: with color off at 40, 80 and side by side at 120
/// columns, and in color at 80. Each train has a row of its own, with its trip ID,
/// dim, after its time, or at 40 columns, where the IDs don't fit there, on the line
/// below, under the destination. The trains are the same as without `--trips`, and so
/// are the header and headings. The escape character is shown as `␛`.
#[test]
fn trips_snapshots() {
    let without = Scenario::new("635", "union sq");
    let with = Scenario::new("635", "union sq").trips();
    let (arrivals, _) = with.arrivals(&feeds(&[]), snapshot_now());
    let ids: Vec<&str> = arrivals
        .iter()
        .filter_map(|a| a.trip_id.as_deref())
        .collect();
    assert_eq!(ids.len(), arrivals.len());
    for width in [40, 80, 120] {
        let lines = with.draw(width);
        let text = plain(&lines);
        for id in &ids {
            assert_eq!(text.matches(id).count(), 1, "{width}: {id}");
        }
        let headings = |text: &str| -> Vec<String> {
            text.lines()
                .filter(|line| !line.starts_with("  "))
                .map(str::to_owned)
                .collect()
        };
        assert_eq!(
            headings(&text),
            headings(&plain(&without.draw(width))),
            "{width}"
        );
        assert!(lines.iter().all(|line| line.width() <= width), "{width}");
        insta::with_settings!({
            description => format!("subway union sq --trips at {width} columns"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("board_union_sq_trips_{width}"), text);
        });
    }
    insta::with_settings!({
        description => "subway union sq --trips at 80 columns, TrueColor",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("board_union_sq_trips_80_truecolor", truecolor(&with.draw(80)));
    });
}

/// #40: the bell's line, under the trains, at 40 and 80 columns, for `subway bedford av
/// -d up --walk 2 --bell 1 -w` on a terminal: five minutes after the fixtures' time,
/// counting down to the uptown L at 11:35:38, then three minutes later, when it has
/// just rung for it. Without colors, then in `TrueColor` at 80 columns, where the
/// countdown is dim and the ring bold.
#[test]
fn bell_snapshots() {
    use subway::bell::{Rung, Watched, should_ring, status};

    let feeds = feeds(&[]);
    let station = complex_for_stop("L08").unwrap();
    let platforms: Vec<&str> = station.stop_ids().collect();
    let filter = Filter {
        lines: Vec::new(),
        direction: Some(Direction::North),
    };
    let window = SignedDuration::from_mins(WINDOW.into());
    let mut rung = Rung::new();
    let mut frames: Vec<[Vec<Text>; 2]> = Vec::new();
    for offset in [300, 480] {
        let now = snapshot_now() + SignedDuration::from_secs(offset);
        let arrivals = upcoming(&feeds, &platforms, now, window, &filter);
        let later = first_after(&feeds, &platforms, now, window, &filter);
        let watched = [Watched {
            station: &station.name,
            arrivals: &arrivals,
            walk: Some(2),
        }];
        let (_, next) = should_ring(&watched, 1, now, rung);
        rung = next;
        let status = status(&watched, 1, now, &rung);
        let board = Board {
            station,
            arrivals: &arrivals,
            now,
            lines: &[],
            direction: Some(Direction::North),
            window_minutes: WINDOW,
            walk: Some(2),
            later: &later,
            stale_minutes: stale_minutes(&feeds, now),
            retrying_every: None,
            failures: &[],
            alerts: None,
            hint: "",
            footer: true,
            trips: false,
            bell: Some(&status),
        };
        frames.push([board.draw(40), board.draw(80)]);
    }
    for (index, width) in [40, 80].into_iter().enumerate() {
        let text: Vec<String> = frames.iter().map(|frame| plain(&frame[index])).collect();
        let text = text.join("\n");
        assert!(text.contains("Bell in 3 min, for the L to 8 Av"), "{text}");
        assert!(text.contains("Bell rang just now!"), "{text}");
        assert_fits(&frames[0][index], width, "bell countdown");
        assert_fits(&frames[1][index], width, "bell rung");
        insta::with_settings!({
            description => format!("subway bedford av -d up --walk 2 --bell 1 -w at {width} columns, counting down, then just rung"),
            omit_expression => true,
        }, {
            insta::assert_snapshot!(format!("board_bedford_av_bell_{width}"), text);
        });
    }
    let text: Vec<String> = frames.iter().map(|frame| truecolor(&frame[1])).collect();
    insta::with_settings!({
        description => "subway bedford av -d up --walk 2 --bell 1 -w at 80 columns, counting down, then just rung, TrueColor",
        omit_expression => true,
    }, {
        insta::assert_snapshot!("board_bedford_av_bell_80_truecolor", text.join("\n"));
    });
}
