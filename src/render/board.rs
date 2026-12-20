//! The departure board: a station's upcoming trains, by direction.
//!
//! ```text
//! 14 St-Union Sq                                                  updated 11:23:55
//! ↑ Uptown & Queens · 8 Av · Uptown & The Bronx
//!    4   Woodlawn                 now   7  15  25
//!    L   8 Av                       2   6  10  18  23
//!
//! ↓ Downtown & Brooklyn · Brooklyn
//!    L   Canarsie-Rockaway Pkwy   now   4   9  13  18  22  27
//! ```
//!
//! # Directions and their labels
//!
//! The board has a section for each [railroad direction](crate::direction): ↑ for
//! north, ↓ for south. Railroad north isn't always compass north (in Brooklyn it
//! usually means towards Manhattan, whichever way the track runs), so a section isn't
//! headed "Northbound". It's headed with what the platform signs say for that
//! direction ([`Platform::label`](crate::stations::Platform::label)), such as
//! "Manhattan" at Bedford Av. A complex has several platforms, so a heading lists each
//! distinct label once: "Uptown & Queens · 8 Av · Uptown & The Bronx" at Union Sq. The
//! arrow stays, so the heading and the train's direction always agree.
//!
//! Some platforms have no label for a direction: at a terminal, the onward side goes
//! nowhere. A direction with no labels and no trains is left out, and one with trains
//! but no labels falls back to "Northbound" or "Southbound".
//!
//! # Rows
//!
//! Each row is a route and destination, with the minutes until each train across. The
//! badge and destination columns are as wide as the widest on the whole board, so the
//! times line up in both sections. A time of a minute or less is dimmed: that train is
//! probably leaving before you get there. So is any time below the rider's walking
//! time to the platform, if they gave one ([`Board::walk`]): those trains stay on the
//! board, in case they run for it, and the header says the walking time, `6 min walk`,
//! so the dimming has a reason, even without colors, where it doesn't show. When the
//! times don't all fit, the row ends in a dim `…`.
//!
//! A train that hasn't left its first stop on time, and so may not come
//! ([`Arrival::likely_ghost`]), has its time dimmed and followed by `?`: `9?`, `now?`.
//! The `?` takes the space after the minutes, so they stay aligned with the other
//! times, and it shows without colors too. A board that shows one says what it means
//! on a line of its own under the trains, once ([`GHOST_NOTE`]); stacked boards say
//! it once, under the last, with the warnings.
//!
//! On a terminal at least [120 columns](SIDE_BY_SIDE_WIDTH) wide, the two sections sit
//! side by side; otherwise one is above the other.
//!
//! # Trip IDs
//!
//! With [`Board::trips`] (`--trips`), the board gives each train's trip ID
//! ([`Arrival::trip_id`]), so a rider can name exactly that train in another command.
//! Each train then has a row of its own, with its ID after its time, dim and whole:
//! an ID cut short would name no trip. Where the IDs don't fit beside the times with
//! the destinations uncut, as on a narrow terminal, each goes on the line below its
//! row instead, under the destination, as the header's walking time moves below the
//! time when it doesn't fit beside it. A train the feed gives no usable ID has none.
//!
//! # The bell
//!
//! In watch mode with `--bell`, on a terminal, the footer has a line saying where the
//! bell stands ([`Board::bell`], [`bell::status`](crate::bell::status)), after what `?`
//! means and before the warnings: dim while it counts down, "Bell in 4 min, for the 6 to
//! Pelham Bay Park", or is set, "Bell set for 5 min"; bold once it has rung, "Bell rang
//! 2 min ago! The 6 to Pelham Bay Park is due in 3 min", so a muted terminal still shows
//! the bell at work. Stacked boards have one, under the last.

use std::collections::HashSet;

use super::alerts::{alert_line, yellow};
use super::{Span, Style, Text, badge, display_width, wrap, wrap_hanging};
use crate::alerts::Relevant;
use crate::arrivals::{Arrival, line_names, line_route, route_name};
use crate::bell::{Status, Walking};
use crate::direction::Direction;
use crate::stations::Complex;
use crate::time::{Timestamp, clock, time_of_day};

/// The narrowest terminal that shows the two directions side by side (BRD-6). Two
/// columns of 58 fit a full row of times.
pub const SIDE_BY_SIDE_WIDTH: usize = 120;

/// The gap between the two side-by-side columns (BRD-6).
const COLUMN_GAP: usize = 4;

/// The widest a destination gets before it's cut with `…` (BRD-4). Most fit; the
/// longest ("Brooklyn Bridge-City Hall") would push the times too far right.
const HEADSIGN_MAX: usize = 24;

/// Columns per time: up to three for the minutes or `now`, right-aligned, and a space
/// (BRD-4).
const TIME_CELL: usize = 4;

/// Times of this many minutes or less are dimmed (BRD-4): you probably won't make that
/// train.
const SOON_MINUTES: i64 = 1;

/// Columns of a row before its destination: two spaces of indent, then after the badge,
/// two more (BRD-4).
const ROW_INDENT: usize = 2;

/// The gap between a row's badge and its destination (BRD-4).
const BADGE_GAP: usize = 2;

/// What the board says under the trains when it marks one with `?`, as a likely ghost
/// ([`Arrival::likely_ghost`]), after a dim `?`.
const GHOST_NOTE: &str = "train hasn't left its first stop on time, so it may not come";

/// The most alerts under the board (BRD-8). The board is about trains; the rest are a
/// `subway alerts` away, and the board says how many there are.
const MAX_ALERTS: usize = 4;

/// What a departure board shows: the station and its trains, and what the rider asked
/// for. [`draw`](Board::draw) lays it out for a terminal width.
///
/// Every field is an input, including `now`, so drawing is a pure function: the same
/// board always draws the same lines.
///
/// ```
/// use subway::arrivals::Arrival;
/// use subway::direction::Direction;
/// use subway::render::Board;
/// use subway::stations::complex_for_stop;
/// use subway::time::Timestamp;
///
/// let now = Timestamp::from_second(1_794_673_435).unwrap(); // 11:23:55 in New York
/// let train = |direction, headsign, minutes: i64| Arrival {
///     route: "L".to_owned(),
///     express: false,
///     direction,
///     headsign,
///     platform: "L08".to_owned(),
///     time: now + jiff::SignedDuration::from_secs(minutes * 60 + 10),
///     trip_id: None,
///     likely_ghost: false,
/// };
/// let arrivals = [
///     train(Direction::North, "8 Av", 0),
///     train(Direction::South, "Canarsie-Rockaway Pkwy", 3),
///     train(Direction::North, "8 Av", 4),
/// ];
/// let board = Board {
///     station: complex_for_stop("L08").unwrap(),
///     arrivals: &arrivals,
///     now,
///     lines: &[],
///     direction: None,
///     window_minutes: 30,
///     walk: None,
///     later: &[],
///     stale_minutes: None,
///     retrying_every: None,
///     failures: &[],
///     alerts: None,
///     hint: "subway alerts bedford av",
///     footer: true,
///     trips: false,
///     bell: None,
/// };
/// let lines: Vec<String> = board.draw(60).iter().map(|line| line.plain()).collect();
/// assert_eq!(
///     lines,
///     [
///         "Bedford Av                                  updated 11:23:55",
///         "↑ Manhattan",
///         "   L   8 Av                   now   4",
///         "",
///         "↓ Canarsie - Rockaway Parkway",
///         "   L   Canarsie-Rockaway Pkwy   3",
///     ]
/// );
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Board<'a> {
    /// The station.
    pub station: &'a Complex,
    /// The trains to show, soonest first, as [`upcoming`](crate::arrivals::upcoming)
    /// gives them with the same lines and direction.
    pub arrivals: &'a [Arrival],
    /// The time the board is for: the minutes count from here, and the header says
    /// "updated" at this time.
    pub now: Timestamp,
    /// The lines asked for with `-l` ([`line_name`](crate::arrivals::line_name)), in any
    /// case; empty for all. They're shown as badges in the header, `FX` as the F
    /// express's, and only platforms serving their routes count for the labels.
    pub lines: &'a [String],
    /// The one direction asked for, or `None` for both.
    pub direction: Option<Direction>,
    /// How many minutes ahead the arrivals go, for "No trains in the next 30 min".
    pub window_minutes: u32,
    /// How many minutes it takes the rider to reach the platform (`--walk`), if they
    /// said: the times of trains due sooner, which they can't walk to in time, are
    /// dimmed ([`Board::catchable`]). They're still shown, and the window still counts
    /// from [`now`](Board::now). The header says it ([`Board::walking`]). `None`, or
    /// `Some(0)`, dims none of them for this, and the header says nothing.
    pub walk: Option<u32>,
    /// The first train in each direction after the window, if the feeds have one
    /// ([`first_after`](crate::arrivals::first_after)), for "next in 52 min" when no
    /// train is due sooner that way.
    pub later: &'a [Arrival],
    /// How old the data is, in whole minutes, if it's old enough to warn about
    /// ([`stale_minutes`](crate::arrivals::stale_minutes)).
    pub stale_minutes: Option<i64>,
    /// Set in watch mode when no feed loaded on this refresh, so the trains are from
    /// the last feeds that did: how many seconds until the next try. It gets a
    /// warning: "Couldn't reach the MTA's realtime feeds; retrying every 30 s".
    pub retrying_every: Option<u64>,
    /// The sources that couldn't be loaded, each as what it is and why, such as
    /// `1 2 3 4 5 6 7 S (timed out)` or `service alerts (no connection)`. Each gets a
    /// warning: "Couldn't load …".
    pub failures: &'a [String],
    /// The service alerts for the station and lines on the board
    /// ([`relevant`](crate::alerts::relevant) to the station's stops, the direction,
    /// and the routes [`board_routes`](crate::alerts::board_routes) gives for these
    /// lines and arrivals), or `None` to leave them out: with
    /// `--no-alerts`, or when they couldn't be loaded (a [failure](Board::failures)).
    /// The direction headings are flagged with ⚠ from them too.
    pub alerts: Option<&'a Relevant<'a>>,
    /// The command that lists all the alerts for this board, such as `subway alerts
    /// union sq -l L`, for the line that says how many more there are.
    pub hint: &'a str,
    /// Whether the board ends with its warnings and alerts (BRD-7, BRD-8): `true` for a
    /// board on its own. Boards stacked for a favorite's stations ([`draw_boards`])
    /// share them, since they come from the same fetch, so all but the last leave
    /// them out, and the last has the alerts of every station, and says what `?`
    /// means if any of them marks a train with it. The direction headings are flagged
    /// with ⚠ from [`alerts`](Board::alerts) either way.
    pub footer: bool,
    /// Whether to give each train's trip ID ([`Arrival::trip_id`]), with `--trips`: each
    /// train then has a row of its own, with its ID after its time, dim and never cut,
    /// or under the destination on the line below if the IDs don't fit beside the
    /// times with the destinations uncut. The JSON always has them.
    pub trips: bool,
    /// Where watch mode's bell stands (`--bell`), for a line in the
    /// [footer](Board::footer), or `None` for no line: without `--bell`, or when the
    /// output isn't a terminal, where the bell never rings. It's drawn with the footer
    /// only, so stacked boards, which may each have it, show it once, under the last.
    pub bell: Option<&'a Status<'a>>,
}

/// The footer's line about the bell (`--bell`), `width` columns wide, wrapped with a
/// hanging indent: dim while it counts down or is set, bold once it has rung.
fn bell_lines(status: &Status, width: usize) -> Vec<Text> {
    // A number and its unit are joined by a no-break space here, so they wrap as one
    // ([`together`]).
    let ago = |minutes: i64| {
        if minutes == 0 {
            "just now".to_owned()
        } else {
            format!("{minutes}\u{a0}min ago")
        }
    };
    let (text, style) = match *status {
        Status::Countdown { minutes, train } => (
            format!("Bell in {minutes}\u{a0}min, for {}", train.describe()),
            Style::new().dimmed(),
        ),
        Status::Set { minutes, walking } => {
            let counting = match walking {
                Walking::None => String::new(),
                Walking::Same(walk) => format!(", counting your {walk}\u{a0}min walk"),
                Walking::One { minutes, station } => {
                    format!(", counting your {minutes}\u{a0}min walk to {station}")
                }
                Walking::Several => ", counting your walks".to_owned(),
            };
            (
                format!("Bell set for {minutes}\u{a0}min{counting}"),
                Style::new().dimmed(),
            )
        }
        Status::Rang {
            ago: minutes,
            due,
            train,
        } => {
            let at = train
                .station
                .map_or_else(String::new, |station| format!(" at {station}"));
            let due = match due {
                0 => "now".to_owned(),
                due => format!("in {due}\u{a0}min"),
            };
            // "the 6 …", at the start of a sentence.
            let mut name = train.train();
            name.replace_range(..1, "T");
            (
                format!("Bell rang {}! {name} is due{at} {due}", ago(minutes)),
                Style::new().bold(),
            )
        }
        Status::Left {
            ago: minutes,
            several,
            next,
        } => {
            let left = if several {
                "Those trains have left."
            } else {
                "That train has left."
            };
            let next = next.map_or_else(String::new, |wait| {
                format!(" Next bell in {wait}\u{a0}min.")
            });
            (
                format!("Bell rang {}! {left}{next}", ago(minutes)),
                Style::new().bold(),
            )
        }
    };
    let mut lines = wrap(
        &together(&text, style),
        width.saturating_sub(BELL_INDENT).max(1),
        None,
    );
    for line in lines.iter_mut().skip(1) {
        let mut indented = Text::from(" ".repeat(BELL_INDENT));
        indented.append(line.clone());
        *line = indented;
    }
    lines
}

/// How far the bell's line is indented where it wraps, so it reads as one note.
const BELL_INDENT: usize = 2;

/// `text` in `style`, with each word holding a no-break space, such as a number and
/// its unit, `4 min`, made an atomic span, with a plain space instead, so that
/// wrapping never splits it: "Next bell in 1" at the end of one line and "min." on the
/// next would read wrong.
fn together(text: &str, style: Style) -> Text {
    let mut out = Text::new();
    for (index, word) in text.split(' ').enumerate() {
        if index > 0 {
            out.push(" ", style);
        }
        if word.contains('\u{a0}') {
            out.push_span(Span::atomic(word.replace('\u{a0}', " "), style));
        } else {
            out.push(word, style);
        }
    }
    out
}

/// The heading of a direction whose platforms have no label for it, but with trains
/// (BRD-3).
fn unlabeled(direction: Direction) -> &'static str {
    match direction {
        Direction::North => "Northbound",
        Direction::South => "Southbound",
    }
}

/// One direction's part of the board, before layout: what [`Board::sections`] gives,
/// for other ways of showing the board, such as JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section<'a> {
    /// The direction.
    pub direction: Direction,
    /// The platform labels for the heading, never empty.
    pub labels: Vec<&'a str>,
    /// The trains going that way, soonest first.
    pub arrivals: Vec<&'a Arrival>,
}

/// The widths shared by every row on the board (BRD-4), so times line up across both
/// directions.
#[derive(Clone, Copy)]
struct Columns {
    /// The width of the widest badge.
    badge: usize,
    /// The width of the destination column.
    headsign: usize,
    /// With [`Board::trips`], whether each train's trip ID fits after its time, rather
    /// than on the line below its row.
    ids_beside: bool,
}

impl Board<'_> {
    /// The board laid out for a terminal `width` columns wide, as lines to print in
    /// order (BRD-1 to BRD-8).
    ///
    /// No line is wider than `width`, down to about 40 columns: long headings wrap,
    /// destinations are cut, and rows show fewer times.
    #[must_use]
    pub fn draw(&self, width: usize) -> Vec<Text> {
        let (mut lines, marked) = self.body(width);
        if self.footer {
            lines.extend(self.footer_lines(width, false, marked));
        }
        lines
    }

    /// The board's header and trains, `width` columns wide, without its
    /// [footer](Board::footer), and whether they mark a train with `?`
    /// ([`Arrival::likely_ghost`]): only a train whose time is shown counts.
    fn body(&self, width: usize) -> (Vec<Text>, bool) {
        let sections = self.sections();
        let mut lines = self.header(width);
        let side_by_side = sections.len() == 2 && width >= SIDE_BY_SIDE_WIDTH;
        let column_width = if side_by_side {
            (width - COLUMN_GAP) / 2
        } else {
            width
        };
        let columns = Columns::new(&sections, column_width, self.trips);
        let mut marked = false;
        let drawn: Vec<Vec<Text>> = sections
            .iter()
            .map(|section| {
                let (lines, shows) = self.section(section, columns, column_width);
                marked |= shows;
                lines
            })
            .collect();
        match drawn.as_slice() {
            [] => {
                marked |= self.next_is_marked(None);
                lines.extend(wrap(&self.no_trains(None), width, None));
            }
            [left, right] if side_by_side => {
                lines.extend(beside(left, right, column_width + COLUMN_GAP));
            }
            _ => {
                for (index, section) in drawn.into_iter().enumerate() {
                    if index > 0 {
                        lines.push(Text::new());
                    }
                    lines.extend(section);
                }
            }
        }
        (lines, marked)
    }

    /// The board's [footer](Board::footer), `width` columns wide: what `?` means, if
    /// `marked`, then the warnings and the alerts. If `apart`, as under the last of
    /// several boards, whose footer is about all of them rather than the last
    /// station's trains, with a blank line before what `?` means and the warnings, as
    /// before the alerts.
    fn footer_lines(&self, width: usize, apart: bool, marked: bool) -> Vec<Text> {
        let mut lines = Vec::new();
        let mut notes = Vec::new();
        if marked {
            let dim = Style::new().dimmed();
            notes.extend(wrap_hanging(
                &Text::styled("? ", dim),
                &Text::styled(GHOST_NOTE, dim),
                width,
                None,
            ));
        }
        if let Some(status) = self.bell {
            notes.extend(bell_lines(status, width));
        }
        notes.extend(self.warnings(width));
        if apart && !notes.is_empty() {
            lines.push(Text::new());
        }
        lines.extend(notes);
        if let Some(alerts) = self.alerts {
            let block = self.alerts_block(alerts, width);
            if !block.is_empty() {
                lines.push(Text::new());
                lines.extend(block);
            }
        }
        lines
    }

    /// The alerts under the board (BRD-8): up to [`MAX_ALERTS`] of those at the station
    /// and line-wide, urgent ones first, then how many more there are and where to see
    /// them. Empty if there are none at all.
    fn alerts_block(&self, alerts: &Relevant, width: usize) -> Vec<Text> {
        let candidates = alerts.board_alerts();
        let shown = candidates.len().min(MAX_ALERTS);
        let mut lines: Vec<Text> = candidates[..shown]
            .iter()
            .flat_map(|alert| alert_line(alert, self.now, width))
            .collect();
        let more = candidates.len() - shown + alerts.elsewhere.len();
        if more > 0 {
            let plural = if more == 1 { "" } else { "s" };
            let dim = Style::new().dimmed();
            let mut text = Text::styled(format!("+ {more} more alert{plural} on these lines"), dim);
            let indent = Text::styled("  ", dim);
            if !self.hint.is_empty() {
                // The command is kept whole, on the next line if it doesn't fit beside
                // the count, so it can be copied as one: a name split over two lines
                // would paste as two commands. Only one wider than a whole line is
                // wrapped, as no line of the board is wider than the terminal.
                text.push(" · ", dim);
                if indent.width() + display_width(self.hint) <= width {
                    text.push_span(Span::atomic(self.hint, dim));
                } else {
                    text.push(self.hint, dim);
                }
            }
            lines.extend(wrap_hanging(&indent, &text, width, None));
        }
        lines
    }

    /// Warnings in yellow under the trains (BRD-7): that the data is old, then that
    /// no feed could be reached on this refresh, in watch mode (BRD-11), then each
    /// source that couldn't be loaded. A warning too long for the line wraps under its
    /// text.
    fn warnings(&self, width: usize) -> Vec<Text> {
        let stale = self
            .stale_minutes
            .map(|minutes| format!("Data is {minutes} min old; times may be off"));
        let retrying = self.retrying_every.map(|seconds| {
            format!("Couldn't reach the MTA's realtime feeds; retrying every {seconds} s")
        });
        let failed = self
            .failures
            .iter()
            .map(|failure| format!("Couldn't load {failure}"));
        let mark = Text::styled("⚠ ", yellow());
        stale
            .into_iter()
            .chain(retrying)
            .chain(failed)
            .flat_map(|warning| wrap_hanging(&mark, &Text::styled(warning, yellow()), width, None))
            .collect()
    }

    /// The `-l` lines, as [`line_name`](crate::arrivals::line_name) gives them, sorted
    /// and without duplicates.
    fn wanted(&self) -> Vec<String> {
        let mut wanted = line_names(self.lines.iter().map(String::as_str));
        wanted.sort();
        wanted
    }

    /// The directions the board shows, north before south, each with its heading's
    /// labels and its trains (BRD-2, BRD-3). A direction with no labels and no trains,
    /// the onward side of a terminal, is left out.
    #[must_use]
    pub fn sections(&self) -> Vec<Section<'_>> {
        // A line counts as its route here: the F express stops at the F's platforms.
        let lines = self.wanted();
        let wanted: Vec<&str> = lines.iter().map(|line| line_route(line)).collect();
        let with_trains: HashSet<&str> =
            self.arrivals.iter().map(|a| a.platform.as_str()).collect();
        // With a line filter, only platforms serving those lines count, plus any where
        // a train is arriving anyway: a reroute.
        let platforms: Vec<_> = self
            .station
            .platforms
            .iter()
            .filter(|p| {
                wanted.is_empty()
                    || p.routes.iter().any(|r| wanted.contains(&r.as_str()))
                    || with_trains.contains(p.stop_id.as_str())
            })
            .collect();
        let directions = match self.direction {
            Some(direction) => vec![direction],
            None => vec![Direction::North, Direction::South],
        };
        directions
            .into_iter()
            .filter_map(|direction| {
                let arrivals: Vec<&Arrival> = self
                    .arrivals
                    .iter()
                    .filter(|a| a.direction == direction)
                    .collect();
                let mut labels: Vec<&str> = Vec::new();
                for platform in &platforms {
                    let label = platform.label(direction);
                    if !label.is_empty() && !labels.contains(&label) {
                        labels.push(label);
                    }
                }
                if labels.is_empty() {
                    if arrivals.is_empty() {
                        // The onward side of a terminal.
                        return None;
                    }
                    labels.push(unlabeled(direction));
                }
                Some(Section {
                    direction,
                    labels,
                    arrivals,
                })
            })
            .collect()
    }

    /// When the board has no [section](Board::sections) but still names the next train
    /// after the window, as "No trains in the next 30 min · next in 52 min" under the
    /// header (BRD-5): a section for that train's direction, headed with its platform's
    /// label for that direction, or "Northbound" or "Southbound" if the platform has
    /// none, with no trains in the window. That happens when the train is on a line
    /// whose platform counts only once a train is due in the window, a reroute.
    /// `None` if the board has sections, or names no next train.
    #[must_use]
    pub fn next_section(&self) -> Option<Section<'_>> {
        if !self.sections().is_empty() {
            return None;
        }
        let next = self.next_after_window(None)?;
        let label = self
            .station
            .platforms
            .iter()
            .find(|platform| platform.stop_id == next.platform)
            .map(|platform| platform.label(next.direction))
            .filter(|label| !label.is_empty())
            .unwrap_or(unlabeled(next.direction));
        Some(Section {
            direction: next.direction,
            labels: vec![label],
            arrivals: Vec::new(),
        })
    }

    /// The station's name in bold, the `-l` routes' badges, and `updated HH:MM:SS`
    /// (dim, New York time) on the right (BRD-1). A name too long for the line wraps
    /// beside the time.
    ///
    /// With a [walking time](Board::walking), the header says so, dim, before the
    /// time: `6 min walk · updated 11:23:55`. It's text, so it shows without colors
    /// too, where the dimming it explains doesn't. The station's name comes first: if
    /// it doesn't fit on the line beside both, it's laid out as without a walking
    /// time, which moves to the right of the line below, under the time: beside the
    /// name's second line if it wraps, since the name is wrapped to leave the time's
    /// room, which is more than it needs; otherwise on a line of its own.
    fn header(&self, width: usize) -> Vec<Text> {
        let dim = Style::new().dimmed();
        let mut title = Text::styled(self.station.name.as_str(), Style::new().bold());
        for (index, line) in self.wanted().iter().enumerate() {
            title.push(if index == 0 { "  " } else { " " }, Style::new());
            let (route, express) = route_name(line);
            title.push_span(badge(route, express));
        }
        let updated = format!("updated {}", clock(self.now));
        let (right, below) = match self.walking() {
            Some(minutes) => {
                let walk = format!("{minutes} min walk");
                let beside = Text::styled(format!("{walk} · {updated}"), dim);
                if title.width() + 1 + beside.width() <= width {
                    (beside, None)
                } else {
                    (Text::styled(updated, dim), Some(walk))
                }
            }
            None => (Text::styled(updated, dim), None),
        };
        let title_width = width.saturating_sub(right.width() + 1);
        let mut lines = wrap(&title, title_width, None);
        if let Some(first) = lines.first_mut() {
            first.pad_to(width.saturating_sub(right.width()).max(first.width() + 1));
            first.append(right);
        }
        if let Some(walk) = below {
            let walk = Text::styled(walk, dim);
            match lines.get_mut(1) {
                Some(second) if second.width() + 1 + walk.width() <= width => {
                    second.pad_to(width - walk.width());
                    second.append(walk);
                }
                _ => {
                    let mut line = Text::new();
                    line.pad_to(width.saturating_sub(walk.width()));
                    line.append(walk);
                    lines.push(line);
                }
            }
        }
        lines
    }

    /// The walking time in effect, in minutes: [`walk`](Board::walk), unless it's `0`,
    /// which dims nothing for it, so there's none. It's what the header shows, and the
    /// board's JSON gives.
    #[must_use]
    pub fn walking(&self) -> Option<u32> {
        self.walk.filter(|&minutes| minutes > 0)
    }

    /// One direction's heading and rows, `width` columns wide (BRD-3 to BRD-5), and
    /// whether they mark a train with `?`. The heading ends with a yellow ⚠ if an alert
    /// changes service at the station in that direction now.
    fn section(&self, section: &Section, columns: Columns, width: usize) -> (Vec<Text>, bool) {
        let bold = Style::new().bold();
        let arrow = match section.direction {
            Direction::North => "↑ ",
            Direction::South => "↓ ",
        };
        let mut heading = Text::styled(section.labels.join(" · "), bold);
        let flagged = self
            .alerts
            .is_some_and(|alerts| alerts.flagged_directions.contains(&section.direction));
        if flagged {
            heading.push(" ⚠", yellow().bold());
        }
        let mut lines = wrap_hanging(&Text::styled(arrow, bold), &heading, width, None);
        if section.arrivals.is_empty() {
            let indent = Text::styled("  ", Style::new().dimmed());
            let message = self.no_trains(Some(section.direction));
            lines.extend(wrap_hanging(&indent, &message, width, None));
            return (lines, self.next_is_marked(Some(section.direction)));
        }
        let mut marked = false;
        let rows = if self.trips {
            section.arrivals.iter().map(|&train| vec![train]).collect()
        } else {
            rows(&section.arrivals)
        };
        for trains in rows {
            let (row, shows) = self.row(&trains, columns, width);
            marked |= shows;
            lines.push(row);
            if self.trips
                && !columns.ids_beside
                && let Some(trip_id) = &trains[0].trip_id
            {
                // Under the destination.
                let mut below = Text::from(" ".repeat(ROW_INDENT + columns.badge + BADGE_GAP));
                below.push_span(trip_id_span(trip_id));
                lines.push(below);
            }
        }
        (lines, marked)
    }

    /// Whether the train that "No trains in the next 30 min · next in 52 min" names
    /// for `direction`, as [`next_after_window`](Board::next_after_window) finds it,
    /// is marked with `?` ([`Arrival::likely_ghost`]).
    fn next_is_marked(&self, direction: Option<Direction>) -> bool {
        self.next_after_window(direction)
            .is_some_and(|next| next.likely_ghost)
    }

    /// "No trains in the next 30 min", dim, then when the next train going `direction`
    /// (for `None`, the board's direction, or either) is due, if the feeds have one
    /// (BRD-5): "· next in 52 min" up to an hour away, then its clock time, "· next at
    /// 5:22 PM". [`first_after`] looks only a few hours ahead, so a time without a date
    /// is never ambiguous, even past midnight.
    ///
    /// The minutes are rounded up, and so is the clock time, while the rows' minutes
    /// are rounded down ([`Arrival::minutes`]): the train is past the window, and
    /// rounding down could put it inside, "No trains in the next 30 min · next in 30
    /// min", or with a 90-minute window at 8:00:30, "· next at 9:30 AM".
    ///
    /// A likely ghost ([`Arrival::likely_ghost`]) is marked as in the rows, with `?`
    /// after its time: "· next in 52 min?". The whole line is dim anyway. With
    /// [`Board::trips`], the train's trip ID follows: "· next in 52 min · trip
    /// `066150_L..S`".
    ///
    /// [`first_after`]: crate::arrivals::first_after
    fn no_trains(&self, direction: Option<Direction>) -> Text {
        let none = format!("No trains in the next {} min", self.window_minutes);
        let message = match self.next_after_window(direction) {
            None => none,
            Some(next) => {
                let until = next.time.duration_since(self.now);
                let seconds = until.as_secs() + i64::from(until.subsec_nanos() > 0);
                let minutes = (seconds + 59) / 60;
                let mark = if next.likely_ghost { "?" } else { "" };
                let mut message = if minutes <= 60 {
                    format!("{none} · next in {minutes} min{mark}")
                } else {
                    let at = time_of_day(minute_up(next.time));
                    format!("{none} · next at {at}{mark}")
                };
                if self.trips
                    && let Some(trip_id) = &next.trip_id
                {
                    message = format!("{message} · trip {trip_id}");
                }
                message
            }
        };
        Text::styled(message, Style::new().dimmed())
    }

    /// The first train after the window going `direction`, or for `None`, the board's
    /// direction, or either: the one that "No trains in the next 30 min · next in 52
    /// min" names (BRD-5). `None` if the feeds have none ([`Board::later`]).
    #[must_use]
    pub fn next_after_window(&self, direction: Option<Direction>) -> Option<&Arrival> {
        self.later
            .iter()
            .filter(|a| {
                direction
                    .or(self.direction)
                    .is_none_or(|d| a.direction == d)
            })
            .min_by_key(|a| a.time)
    }

    /// Whether the rider can walk to `arrival` in time: whether the minutes until it,
    /// as the board shows them, rounded down ([`Arrival::minutes`]), are at least
    /// their [walking time](Board::walk). Always, without one.
    #[must_use]
    pub fn catchable(&self, arrival: &Arrival) -> bool {
        self.walk
            .is_none_or(|walk| arrival.minutes(self.now) >= i64::from(walk))
    }

    /// One row: the badge, the destination and the minutes until each train, cut to
    /// `width` with a dim `…` if they don't all fit (BRD-4), and whether it marks a
    /// train with `?`. A time is dimmed if it's a minute or less, if the train can't be
    /// walked to in time ([`Board::catchable`]), or if it's a likely ghost
    /// ([`Arrival::likely_ghost`]), whose time is followed by `?` in the space after
    /// it, so the minutes stay where they'd be without it.
    fn row(&self, trains: &[&Arrival], columns: Columns, width: usize) -> (Text, bool) {
        let first = trains[0];
        let mut line = Text::from(" ".repeat(ROW_INDENT));
        let route = badge(&first.route, first.express);
        let gap = columns.badge - route.width() + BADGE_GAP;
        line.push_span(route);
        line.push(" ".repeat(gap), Style::new());
        line.append(Text::from(first.headsign).fit(columns.headsign).clone());
        line.push(" ", Style::new());
        let times_width = width.saturating_sub(line.width());
        let fits = (times_width / TIME_CELL).max(1);
        let shown = if trains.len() <= fits {
            trains.len()
        } else {
            fits - 1
        };
        let mut marked = false;
        for train in &trains[..shown] {
            let minutes = train.minutes(self.now);
            let cell = if minutes == 0 {
                "now".to_owned()
            } else {
                minutes.to_string()
            };
            let ghost = train.likely_ghost;
            marked |= ghost;
            let style = if ghost || minutes <= SOON_MINUTES || !self.catchable(train) {
                Style::new().dimmed()
            } else {
                Style::new()
            };
            let mark = if ghost { '?' } else { ' ' };
            line.push(format!("{cell:>w$}{mark}", w = TIME_CELL - 1), style);
        }
        if shown < trains.len() {
            line.push(
                format!("{:>w$}", "…", w = TIME_CELL - 1),
                Style::new().dimmed(),
            );
        }
        if self.trips
            && columns.ids_beside
            && let Some(trip_id) = &first.trip_id
        {
            line.push(" ", Style::new());
            line.push_span(trip_id_span(trip_id));
        }
        line.trim_end();
        (line, marked)
    }
}

/// A train's trip ID as [`Board::trips`] shows it: dim, and atomic, so it's never cut
/// or split, even on a line too narrow for it.
fn trip_id_span(trip_id: &str) -> Span {
    Span::atomic(trip_id, Style::new().dimmed())
}

/// Several boards laid out for a terminal `width` columns wide, one above the other in
/// order, with a blank line between them, as `subway` shows a favorite of several
/// stations (BRD-1 to BRD-8). Each is drawn as it is on its own, its heading
/// included; whether it ends with warnings and alerts is up to its
/// [`footer`](Board::footer). Of several boards, the last has a blank line before
/// its warnings as well as its alerts, since they're about all the boards. A footer
/// says what `?` means if its board, or one before it since the last footer, marks a
/// train with it, so stacked boards say it once, under the last.
#[must_use]
pub fn draw_boards(boards: &[Board], width: usize) -> Vec<Text> {
    let mut lines = Vec::new();
    let mut marked = false;
    for (index, board) in boards.iter().enumerate() {
        if index > 0 {
            lines.push(Text::new());
        }
        let (body, shows) = board.body(width);
        marked |= shows;
        lines.extend(body);
        if board.footer {
            lines.extend(board.footer_lines(width, boards.len() > 1, marked));
            marked = false;
        }
    }
    lines
}

impl Columns {
    /// The badge and destination widths for `sections`, in columns `width` wide.
    ///
    /// The destination column is as wide as the longest destination, up to
    /// [`HEADSIGN_MAX`]. On a terminal too narrow for that and one time, it's narrower,
    /// so rows still fit. If a row has more than one train, it also leaves room for the
    /// `…` after that time: a row shows `fits - 1` times when they don't all fit, with
    /// `fits` counting whole cells, so it takes two cells to show one time and `…`.
    /// Otherwise it leaves room for one time, without the space after it, or with the
    /// `?` there if any train is a likely ghost ([`Arrival::likely_ghost`]).
    ///
    /// With `trips` ([`Board::trips`]), each train has a row of its own, and its trip
    /// ID goes after its time if every ID fits there with the destinations as wide as
    /// without them; otherwise the IDs go below the rows, and the columns are as
    /// without them.
    fn new(sections: &[Section], width: usize, trips: bool) -> Self {
        let trains = || sections.iter().flat_map(|s| s.arrivals.iter());
        let badge = trains()
            .map(|a| badge(&a.route, a.express).width())
            .max()
            .unwrap_or(0);
        let longest = trains()
            .map(|a| display_width(a.headsign))
            .max()
            .unwrap_or(0);
        let more = !trips
            && sections
                .iter()
                .any(|s| rows(&s.arrivals).iter().any(|row| row.len() > 1));
        // A lone time's trailing space is trimmed, but not a `?` in its place.
        let times = if more {
            2 * TIME_CELL
        } else if trains().any(|a| a.likely_ghost) {
            TIME_CELL
        } else {
            TIME_CELL - 1
        };
        let natural = longest.min(HEADSIGN_MAX);
        let widest_id = trains()
            .filter_map(|a| a.trip_id.as_deref())
            .map(display_width)
            .max();
        if trips && let Some(id) = widest_id {
            // A time with its `?` or space, then a space before the ID.
            let beside = ROW_INDENT + badge + BADGE_GAP + natural + 1 + TIME_CELL + 1 + id;
            if beside <= width {
                return Columns {
                    badge,
                    headsign: natural,
                    ids_beside: true,
                };
            }
        }
        let room = width.saturating_sub(ROW_INDENT + badge + BADGE_GAP + 1 + times);
        Columns {
            badge,
            headsign: natural.min(room),
            ids_beside: false,
        }
    }
}

/// The trains grouped into rows by route, express and destination, ordered by each
/// row's soonest train (BRD-4). `arrivals` are soonest first.
fn rows<'a>(arrivals: &[&'a Arrival]) -> Vec<Vec<&'a Arrival>> {
    let mut rows: Vec<Vec<&Arrival>> = Vec::new();
    for &arrival in arrivals {
        let same = |row: &&mut Vec<&Arrival>| {
            let first = row[0];
            first.route == arrival.route
                && first.express == arrival.express
                && first.headsign == arrival.headsign
        };
        match rows.iter_mut().find(same) {
            Some(row) => row.push(arrival),
            None => rows.push(vec![arrival]),
        }
    }
    rows
}

/// `time` rounded up to a whole minute, as [`Board::no_trains`] names it. Time zones'
/// offsets are whole minutes, so a whole minute is whole on any clock.
fn minute_up(time: Timestamp) -> Timestamp {
    let seconds = time.as_second();
    if seconds.rem_euclid(60) == 0 && time.subsec_nanosecond() == 0 {
        return time;
    }
    Timestamp::from_second(seconds.div_euclid(60) * 60 + 60).unwrap_or(time)
}

/// Two columns of lines side by side, the right one starting `offset` columns in
/// (BRD-6). The shorter column is padded with blank lines.
fn beside(left: &[Text], right: &[Text], offset: usize) -> Vec<Text> {
    (0..left.len().max(right.len()))
        .map(|index| {
            let mut line = left.get(index).cloned().unwrap_or_default();
            if let Some(right) = right.get(index) {
                line.pad_to(offset);
                line.append(right.clone());
            }
            line.trim_end();
            line
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;

    use super::*;
    use crate::alerts::{Alert, Period, Scope};
    use crate::stations::complex_for_stop;

    /// The tests' "now": 2026-11-14 08:00 in New York.
    fn now() -> Timestamp {
        "2026-11-14T08:00:00-05:00".parse().unwrap()
    }

    /// A train on `route` going `direction` to `headsign`, `minutes` and ten seconds
    /// from now, at `platform`.
    fn train(
        route: &str,
        direction: Direction,
        headsign: &'static str,
        minutes: i64,
        platform: &str,
    ) -> Arrival {
        Arrival {
            route: route.to_owned(),
            express: false,
            direction,
            headsign,
            platform: platform.to_owned(),
            time: now() + SignedDuration::from_secs(minutes * 60 + 10),
            trip_id: None,
            likely_ghost: false,
        }
    }

    /// An L train at Bedford Av.
    fn l_train(direction: Direction, headsign: &'static str, minutes: i64) -> Arrival {
        train("L", direction, headsign, minutes, "L08")
    }

    /// A board for the station with stop `stop_id`, with no filters.
    fn board<'a>(stop_id: &str, arrivals: &'a [Arrival]) -> Board<'a> {
        Board {
            station: complex_for_stop(stop_id).unwrap(),
            arrivals,
            now: now(),
            lines: &[],
            direction: None,
            window_minutes: 30,
            walk: None,
            later: &[],
            stale_minutes: None,
            retrying_every: None,
            failures: &[],
            alerts: None,
            hint: "",
            footer: true,
            trips: false,
            bell: None,
        }
    }

    /// The board's plain text, a line at a time.
    fn plain(board: &Board, width: usize) -> Vec<String> {
        board.draw(width).iter().map(Text::plain).collect()
    }

    /// BRD-1, BRD-3, BRD-4: the station name, each direction under its platform label,
    /// and the times across.
    #[test]
    fn layout_and_labels() {
        let mut arrivals: Vec<Arrival> = [0, 4, 9]
            .into_iter()
            .map(|m| l_train(Direction::North, "8 Av", m))
            .collect();
        arrivals.push(l_train(Direction::South, "Canarsie", 3));
        assert_eq!(
            plain(&board("L08", &arrivals), 80),
            [
                "Bedford Av                                                      updated 08:00:00",
                "↑ Manhattan",
                "   L   8 Av     now   4   9",
                "",
                "↓ Canarsie - Rockaway Parkway",
                "   L   Canarsie   3",
            ]
        );
    }

    /// BRD-1: the header is bold and the time dim, in New York time.
    #[test]
    fn header_styles() {
        let lines = board("L08", &[]).draw(40);
        let spans = lines[0].spans();
        assert_eq!(spans[0].text(), "Bedford Av");
        assert_eq!(spans[0].style(), Style::new().bold());
        let last = spans.last().unwrap();
        assert_eq!(last.text(), "updated 08:00:00");
        assert_eq!(last.style(), Style::new().dimmed());
        assert_eq!(lines[0].width(), 40);
    }

    /// BRD-1: with `-l`, the routes' badges follow the name, sorted and uppercased.
    #[test]
    fn header_badges() {
        let lines = [
            String::from("r"),
            "N".to_owned(),
            "q".to_owned(),
            "N".to_owned(),
        ];
        let mut union_sq = board("635", &[]);
        union_sq.lines = &lines;
        let header = &union_sq.draw(60)[0];
        assert_eq!(
            header.plain(),
            "14 St-Union Sq   N   Q   R                  updated 08:00:00"
        );
        let badges: Vec<_> = header
            .spans()
            .iter()
            .filter(|s| s.is_atomic())
            .cloned()
            .collect();
        assert_eq!(
            badges,
            [badge("N", false), badge("Q", false), badge("R", false)]
        );
    }

    /// BRD-1, BRD-3, CLI-5: lines in any case, express lines included, are named as on
    /// the command line: `fx` is the F express's badge, and only the F's platforms
    /// count for the labels, as for `F`.
    #[test]
    fn express_line_in_any_case() {
        let lines = ["fx".to_owned(), "FX".to_owned()];
        let mut jay = board("A41", &[]);
        jay.lines = &lines;
        let drawn = plain(&jay, 80);
        assert!(drawn[0].starts_with("Jay St-MetroTech   F◆ "), "{drawn:?}");
        assert_eq!(drawn[0].matches('◆').count(), 1, "{drawn:?}");
        assert_eq!(
            drawn[1..],
            [
                "↑ Manhattan",
                "  No trains in the next 30 min",
                "",
                "↓ Euclid - Lefferts - Rockaways - Coney Island",
                "  No trains in the next 30 min",
            ]
        );
    }

    /// BRD-1: a name too long for the line wraps beside the time, keeping badges whole.
    #[test]
    fn long_header_wraps() {
        let lines = ["E".to_owned(), "J".to_owned(), "Z".to_owned()];
        let mut jamaica = board("G06", &[]);
        jamaica.lines = &lines;
        let drawn: Vec<String> = jamaica.draw(40).iter().take(3).map(Text::plain).collect();
        assert_eq!(
            drawn,
            [
                "Sutphin Blvd-Archer     updated 08:00:00",
                "Av-JFK Airport   E   J ",
                " Z ",
            ]
        );
    }

    /// BRD-1, BRD-12: however narrow the terminal, even too narrow for the name to fit
    /// beside the time, a plain space separates the name, or a badge, from `updated`.
    #[test]
    fn header_keeps_a_space_before_updated() {
        let filter = ["E".to_owned(), "J".to_owned(), "Z".to_owned()];
        for (stop_id, lines) in [("G06", &filter[..]), ("G06", &[]), ("L08", &[])] {
            let mut header_board = board(stop_id, &[]);
            header_board.lines = lines;
            for width in 1..=60 {
                let first = &header_board.draw(width)[0];
                let spans = first.spans();
                let [.., before, updated] = spans else {
                    panic!("{width}: {spans:?}");
                };
                assert_eq!(updated.text(), "updated 08:00:00", "{width}");
                assert!(
                    !before.is_atomic()
                        && before.style() == Style::new()
                        && before.text().ends_with(' '),
                    "{stop_id} at {width}: {:?}",
                    first.plain()
                );
            }
        }
    }

    /// BRD-4, BRD-5: a row with more trains than fit ends in `…`, and nothing goes past
    /// the edge.
    #[test]
    fn many_trains_are_cut_off_at_the_edge() {
        let arrivals: Vec<Arrival> = (0..30)
            .map(|m| l_train(Direction::North, "8 Av", m))
            .collect();
        let lines = board("L08", &arrivals).draw(50);
        let row = lines[2].plain();
        assert_eq!(row, "   L   8 Av now   1   2   3   4   5   6   7   …");
        assert!(lines.iter().all(|line| line.width() <= 50));
        // The `…` and the times of a minute or less are dim.
        let dim = Style::new().dimmed();
        let spans = lines[2].spans();
        assert_eq!(spans.last().unwrap().text(), "  …");
        assert_eq!(spans.last().unwrap().style(), dim);
        assert_eq!(spans[3].text(), "now   1 ");
        assert_eq!(spans[3].style(), dim);
        assert_eq!(spans[4].style(), Style::new());
    }

    /// The words of `line` in dim spans.
    fn dim_words(line: &Text) -> Vec<String> {
        line.spans()
            .iter()
            .filter(|span| span.style() == Style::new().dimmed())
            .flat_map(|span| span.text().split_whitespace().map(str::to_owned))
            .collect()
    }

    /// BRD-4: with a walking time, the times below it are dimmed, as the minutes shown
    /// say, rounded down: a train 5 min 59 s away shows 5, so with 6 minutes' walk it's
    /// dimmed, while one 6 minutes away isn't. The trains stay on the board. Without a
    /// walking time, or with 0, only the times of a minute or less are dimmed.
    #[test]
    fn walking_time_dims_trains_you_cant_reach() {
        let mut arrivals: Vec<Arrival> = [0, 2, 6, 9]
            .into_iter()
            .map(|m| l_train(Direction::North, "8 Av", m))
            .collect();
        let mut almost = l_train(Direction::North, "8 Av", 5);
        almost.time = now() + SignedDuration::from_secs(5 * 60 + 59);
        arrivals.insert(2, almost);
        let row = "   L   8 Av now   2   5   6   9";
        for (walk, dim) in [
            (None, &["now"][..]),
            (Some(0), &["now"]),
            (Some(1), &["now"]),
            (Some(3), &["now", "2"]),
            (Some(6), &["now", "2", "5"]),
            (Some(7), &["now", "2", "5", "6"]),
            (Some(60), &["now", "2", "5", "6", "9"]),
        ] {
            let board = Board {
                walk,
                ..board("L08", &arrivals)
            };
            let lines = board.draw(80);
            assert_eq!(lines[2].plain(), row, "{walk:?}");
            assert_eq!(dim_words(&lines[2]), dim, "{walk:?}");
            let catchable: Vec<bool> = arrivals.iter().map(|a| board.catchable(a)).collect();
            let expected: Vec<bool> = (0..arrivals.len()).map(|i| i >= dim.len()).collect();
            // The train due now is catchable without a walking time, though dimmed.
            let expected = if walk.unwrap_or(0) == 0 {
                vec![true; arrivals.len()]
            } else {
                expected
            };
            assert_eq!(catchable, expected, "{walk:?}");
        }
    }

    /// BRD-4, BRD-12: on a narrow terminal, the destination column shrinks to leave
    /// room for a time and, if a row has more trains, the `…` after it.
    #[test]
    fn narrow_rows_show_a_time() {
        let arrivals = [
            l_train(Direction::North, "8 Av", 5),
            l_train(Direction::North, "8 Av", 9),
            l_train(Direction::North, "8 Av", 14),
            l_train(Direction::South, "Canarsie-Rockaway Pkwy", 7),
        ];
        let lines = plain(&board("L08", &arrivals), 36);
        assert_eq!(lines[2], "   L   8 Av                   5   …");
        assert_eq!(lines[5], "   L   Canarsie-Rockaway P…   7");
        // With one train a row, only the time needs room.
        let lines = plain(
            &board("L08", &[arrivals[0].clone(), arrivals[3].clone()]),
            36,
        );
        assert_eq!(lines[2], "   L   8 Av                     5");
        assert_eq!(lines[5], "   L   Canarsie-Rockaway Pkwy   7");
        let lines = plain(
            &board("L08", &[arrivals[0].clone(), arrivals[3].clone()]),
            30,
        );
        assert_eq!(lines[5], "   L   Canarsie-Rockaway …   7");
    }

    /// BRD-4, BRD-12: from 20 to 40 columns, every row with trains shows at least one
    /// time, with express badges and the longest destinations, and fits the width.
    #[test]
    fn every_narrow_row_shows_a_time() {
        let mut express = train("6", Direction::South, "Brooklyn Bridge-City Hall", 2, "635");
        express.express = true;
        let mut arrivals = vec![express.clone()];
        for minutes in [0, 1, 4, 9, 16] {
            arrivals.push(train("4", Direction::North, "Woodlawn", minutes, "631"));
            arrivals.push(train(
                "6",
                Direction::South,
                "Brooklyn Bridge-City Hall",
                minutes + 3,
                "635",
            ));
        }
        arrivals.push(train(
            "5",
            Direction::North,
            "Eastchester-Dyre Av",
            12,
            "631",
        ));
        arrivals.sort_by_key(|a| a.time);
        let union_sq = board("635", &arrivals);
        for width in 20..=40 {
            let lines = plain(&union_sq, width);
            let rows: Vec<&String> = lines
                .iter()
                .filter(|line| line.starts_with("   ") && !line.trim().is_empty())
                .collect();
            assert_eq!(rows.len(), 4, "{width}: {lines:#?}");
            for row in rows {
                // After the badge, only times are numbers: no destination here has one.
                let has_time = row
                    .split_whitespace()
                    .skip(1)
                    .any(|word| word == "now" || word.parse::<u32>().is_ok());
                assert!(has_time, "{width}: {row:?}");
                assert!(display_width(row) <= width, "{width}: {row:?}");
            }
        }
    }

    /// BRD-4: rows are grouped by route, express and destination, ordered by their
    /// soonest train, and badge and destination widths are shared by both directions.
    #[test]
    fn rows_and_shared_columns() {
        let mut express = train("6", Direction::South, "Brooklyn Bridge-City Hall", 2, "626");
        express.express = true;
        let arrivals = [
            train("4", Direction::North, "Woodlawn", 1, "626"),
            train("6", Direction::South, "Brooklyn Bridge-City Hall", 1, "626"),
            express,
            train("4", Direction::North, "Woodlawn", 5, "626"),
            train("6", Direction::North, "Pelham Bay Park", 6, "626"),
            train("6", Direction::South, "Brooklyn Bridge-City Hall", 8, "626"),
        ];
        let lines = plain(&board("626", &arrivals), 80);
        assert_eq!(
            lines[1..],
            [
                "↑ Uptown & The Bronx",
                "   4    Woodlawn                   1   5",
                "   6    Pelham Bay Park            6",
                "",
                "↓ Downtown & Brooklyn",
                "   6    Brooklyn Bridge-City Ha…   1   8",
                "   6◆   Brooklyn Bridge-City Ha…   2",
            ]
        );
    }

    /// BRD-6: at 120 columns and wider, the two directions sit side by side.
    #[test]
    fn side_by_side_when_wide() {
        let arrivals = [
            l_train(Direction::North, "8 Av", 2),
            l_train(Direction::South, "Canarsie", 3),
        ];
        let lines = plain(&board("L08", &arrivals), 140);
        assert_eq!(
            lines[1..],
            [
                format!("↑ Manhattan{}↓ Canarsie - Rockaway Parkway", " ".repeat(61)),
                format!("   L   8 Av       2{}   L   Canarsie   3", " ".repeat(53)),
            ]
        );
        assert_eq!(plain(&board("L08", &arrivals), 119).len(), 6);
        assert_eq!(plain(&board("L08", &arrivals), 120).len(), 3);
    }

    /// BRD-6: with one direction asked for, the board is one column at any width.
    #[test]
    fn one_direction() {
        let arrivals = [l_train(Direction::North, "8 Av", 2)];
        let mut bedford = board("L08", &arrivals);
        bedford.direction = Some(Direction::North);
        assert_eq!(
            plain(&bedford, 160)[1..],
            ["↑ Manhattan", "   L   8 Av   2"]
        );
    }

    /// BRD-3, BRD-5: at a terminal, the onward direction has no label and no trains,
    /// so only the departing side shows, even when it's empty.
    #[test]
    fn terminal_shows_only_departing_direction() {
        let lines = plain(&board("L29", &[]), 80);
        assert_eq!(
            lines[1..],
            ["↑ Manhattan", "  No trains in the next 30 min"]
        );
        let empty = board("L29", &[]).draw(80);
        assert_eq!(empty[2].spans()[0].style(), Style::new().dimmed());
    }

    /// BRD-5: a direction without trains in the window says when its next one is due,
    /// if the feeds know: in minutes, rounded up, up to an hour; at a clock time after
    /// that.
    #[test]
    fn next_train_after_the_window() {
        let later = [
            l_train(Direction::North, "8 Av", 52),
            l_train(Direction::South, "Canarsie", 75),
        ];
        let mut bedford = board("L08", &[]);
        bedford.later = &later;
        assert_eq!(
            plain(&bedford, 80)[1..],
            [
                "↑ Manhattan",
                "  No trains in the next 30 min · next in 53 min",
                "",
                "↓ Canarsie - Rockaway Parkway",
                "  No trains in the next 30 min · next at 9:16 AM",
            ]
        );

        // An hour away, rounded up, is still in minutes; a second more is a clock
        // time, rounded up to the minute too. Fractions of a second round up as well,
        // so a train just past the window is never "next" within it.
        for (seconds, nanos, next) in [
            (30 * 60, 300_000_000, "next in 31 min"),
            (59 * 60 + 1, 0, "next in 60 min"),
            (60 * 60, 0, "next in 60 min"),
            (60 * 60, 1, "next at 9:01 AM"),
            (60 * 60 + 59, 0, "next at 9:01 AM"),
            (61 * 60, 0, "next at 9:01 AM"),
        ] {
            let mut train = l_train(Direction::North, "8 Av", 0);
            train.time = now() + SignedDuration::new(seconds, nanos);
            let later = [train];
            let mut north = board("L08", &[]);
            north.direction = Some(Direction::North);
            north.later = &later;
            assert_eq!(
                plain(&north, 80)[2],
                format!("  No trains in the next 30 min · {next}"),
                "{seconds} s {nanos} ns"
            );
        }

        // With a 90-minute window, a train a second past it isn't "next at" a time
        // inside it.
        let mut train = l_train(Direction::North, "8 Av", 0);
        train.time = now() + SignedDuration::from_secs(90 * 60 + 1);
        let later = [train];
        let mut long = board("L08", &[]);
        long.direction = Some(Direction::North);
        long.window_minutes = 90;
        long.later = &later;
        assert_eq!(
            plain(&long, 80)[2],
            "  No trains in the next 90 min · next at 9:31 AM"
        );
    }

    /// BRD-5: only an empty direction names its next train, and only its own.
    #[test]
    fn next_train_only_where_none_is_due() {
        let arrivals = [l_train(Direction::North, "8 Av", 4)];
        let later = [l_train(Direction::North, "8 Av", 40)];
        let mut bedford = board("L08", &arrivals);
        bedford.later = &later;
        assert_eq!(
            plain(&bedford, 80)[1..],
            [
                "↑ Manhattan",
                "   L   8 Av   4",
                "",
                "↓ Canarsie - Rockaway Parkway",
                "  No trains in the next 30 min",
            ]
        );
    }

    /// BRD-5: on a narrow terminal the message wraps under its indent, and stays dim.
    #[test]
    fn next_train_wraps() {
        let later = [l_train(Direction::North, "8 Av", 40)];
        let mut canarsie = board("L29", &[]);
        canarsie.later = &later;
        assert_eq!(
            plain(&canarsie, 40)[1..],
            [
                "↑ Manhattan",
                "  No trains in the next 30 min · next in",
                "  41 min",
            ]
        );
        let lines = canarsie.draw(40);
        for line in &lines[2..] {
            for span in line.spans().iter().filter(|s| !s.text().trim().is_empty()) {
                assert_eq!(span.style(), Style::new().dimmed(), "{:?}", line.plain());
            }
        }
    }

    /// BRD-3, STN-9: a terminal whose onward direction is labeled `Last Stop`, as the
    /// MTA's data.ny.gov data labels it, still shows only the departing side.
    #[test]
    fn last_stop_label_leaves_out_onward_direction() {
        let csv = "Complex ID,GTFS Stop ID,Line,Stop Name,Borough,Daytime Routes,\
                   North Direction Label,South Direction Label,ADA,ADA Northbound,\
                   ADA Southbound,ADA Notes\n\
                   1,X01,Test Line,End St,Bk,L,Manhattan,Last Stop,0,0,0,\n";
        let terminal = crate::stations::load_complexes(csv, &crate::stations::LabelTable::new());
        let mut end = board("L29", &[]);
        end.station = &terminal[0];
        assert_eq!(
            plain(&end, 80)[1..],
            ["↑ Manhattan", "  No trains in the next 30 min"]
        );
    }

    /// BRD-5: with no section, but a next train named under the header, the next
    /// section is that train's direction, headed as its platform is, or "Northbound"
    /// or "Southbound" if the platform isn't the station's or has no label that way,
    /// with no trains. There's none when the board has
    /// sections, or names no next train.
    #[test]
    fn next_section() {
        let lines = ["7".to_owned()];
        let later = [l_train(Direction::North, "8 Av", 40)];
        let mut board = board("L08", &[]);
        board.lines = &lines;
        assert_eq!(board.next_section(), None);
        board.later = &later;
        assert_eq!(board.sections(), []);
        let section = board.next_section().unwrap();
        assert_eq!(section.direction, Direction::North);
        assert_eq!(section.labels, ["Manhattan"]);
        assert_eq!(section.arrivals, Vec::<&Arrival>::new());

        // A platform of another station, as a hostile feed could give: no label.
        let elsewhere = [train("L", Direction::South, "8 Av", 40, "L03")];
        board.later = &elsewhere;
        assert_eq!(board.next_section().unwrap().labels, ["Southbound"]);

        // The station's own platform, without a label that way: Canarsie's onward side.
        let onward = [train("L", Direction::South, "Canarsie", 40, "L29")];
        let canarsie = complex_for_stop("L29").unwrap();
        assert_eq!(canarsie.platforms[0].label(Direction::South), "");
        let terminal = Board {
            station: canarsie,
            later: &onward,
            ..board
        };
        assert_eq!(terminal.next_section().unwrap().labels, ["Southbound"]);

        // Only a train going the board's direction counts.
        board.direction = Some(Direction::North);
        assert_eq!(board.next_section(), None);

        let arrivals = [l_train(Direction::North, "8 Av", 3)];
        let board = Board {
            later: &later,
            ..self::board("L08", &arrivals)
        };
        assert_eq!(board.next_section(), None);
    }

    /// BRD-3: a direction with trains but no platform label is headed "Northbound" or
    /// "Southbound".
    #[test]
    fn fallback_labels() {
        let arrivals = [l_train(Direction::South, "8 Av", 4)];
        let mut canarsie = board("L29", &arrivals);
        canarsie.arrivals = &arrivals;
        let lines = plain(&canarsie, 80);
        assert_eq!(
            lines[1..],
            [
                "↑ Manhattan",
                "  No trains in the next 30 min",
                "",
                "↓ Southbound",
                "   L   8 Av   4",
            ]
        );
    }

    /// BRD-5: with no direction left at all, the board says there are no trains.
    #[test]
    fn no_sections() {
        let mut canarsie = board("L29", &[]);
        canarsie.direction = Some(Direction::South);
        canarsie.window_minutes = 10;
        assert_eq!(plain(&canarsie, 60)[1..], ["No trains in the next 10 min"]);
    }

    /// BRD-5: with no direction left, the board still names the next train going the
    /// way asked for, and wraps without an indent.
    #[test]
    fn no_sections_next_train() {
        let later = [
            l_train(Direction::South, "Canarsie", 20),
            l_train(Direction::North, "8 Av", 15),
        ];
        let mut canarsie = board("L29", &[]);
        canarsie.direction = Some(Direction::South);
        canarsie.window_minutes = 10;
        canarsie.later = &later;
        assert_eq!(
            plain(&canarsie, 60)[1..],
            ["No trains in the next 10 min · next in 21 min"]
        );
        let narrow = plain(&canarsie, 30);
        assert_eq!(
            narrow[narrow.len() - 2..],
            ["No trains in the next 10 min ·", "next in 21 min"]
        );
    }

    /// BRD-2, BRD-3: with `-l`, only the platforms serving those lines give labels, plus
    /// a platform where one of those lines is arriving on a reroute.
    #[test]
    fn line_filter_picks_labels() {
        let lines = ["l".to_owned()];
        let mut union_sq = board("635", &[]);
        union_sq.lines = &lines;
        assert_eq!(
            plain(&union_sq, 80)[1..],
            [
                "↑ 8 Av",
                "  No trains in the next 30 min",
                "",
                "↓ Brooklyn",
                "  No trains in the next 30 min",
            ]
        );
        let rerouted = [train("L", Direction::North, "8 Av", 3, "R20")];
        union_sq.arrivals = &rerouted;
        assert_eq!(
            plain(&union_sq, 80)[1..3],
            ["↑ Uptown & Queens · 8 Av", "   L   8 Av   3"]
        );
    }

    /// BRD-3: a heading too long for its column wraps under the labels, rather than
    /// running past the edge.
    #[test]
    fn long_headings_wrap() {
        let lines = plain(&board("635", &[]), 40);
        assert_eq!(
            lines[1..4],
            [
                "↑ Uptown & Queens · 8 Av · Uptown & The",
                "  Bronx",
                "  No trains in the next 30 min",
            ]
        );
    }

    /// BRD-7, BRD-11: old data, feeds unreachable in watch mode, and each source that
    /// failed get a yellow warning under the trains, in that order, wrapping under
    /// their text when they're too long.
    #[test]
    fn warnings() {
        let failures = [
            "1 2 3 4 5 6 7 S (timed out)".to_owned(),
            "service alerts (no connection)".to_owned(),
        ];
        let arrivals = [l_train(Direction::North, "8 Av", 2)];
        let mut bedford = board("L08", &arrivals);
        bedford.direction = Some(Direction::North);
        bedford.stale_minutes = Some(5);
        bedford.failures = &failures;
        let lines = bedford.draw(40);
        assert_eq!(
            lines.iter().map(Text::plain).collect::<Vec<_>>()[1..],
            [
                "↑ Manhattan",
                "   L   8 Av   2",
                "⚠ Data is 5 min old; times may be off",
                "⚠ Couldn't load 1 2 3 4 5 6 7 S (timed",
                "  out)",
                "⚠ Couldn't load service alerts (no",
                "  connection)",
            ]
        );
        for line in &lines[3..] {
            assert!(
                line.spans()
                    .iter()
                    .all(|s| s.text().trim().is_empty() || s.style() == yellow())
            );
        }
        // In watch mode, when no feed could be reached, that comes after the data's
        // age and before the other failures (BRD-11).
        bedford.retrying_every = Some(30);
        assert_eq!(
            bedford.draw(80).iter().map(Text::plain).collect::<Vec<_>>()[3..],
            [
                "⚠ Data is 5 min old; times may be off",
                "⚠ Couldn't reach the MTA's realtime feeds; retrying every 30 s",
                "⚠ Couldn't load 1 2 3 4 5 6 7 S (timed out)",
                "⚠ Couldn't load service alerts (no connection)",
            ]
        );
        // With no trains at all, the warnings follow the "No trains" line.
        let mut canarsie = board("L29", &[]);
        canarsie.direction = Some(Direction::South);
        canarsie.stale_minutes = Some(3);
        assert_eq!(
            plain(&canarsie, 80)[1..],
            [
                "No trains in the next 30 min",
                "⚠ Data is 3 min old; times may be off",
            ]
        );
    }

    /// An alert of `kind` with `header` on the 6, under way since an hour ago, and with
    /// a stop if `stop_id` is given.
    fn alert(kind: &str, header: &str, stop_id: Option<&str>) -> Alert {
        Alert {
            id: "id".to_owned(),
            kind: kind.to_owned(),
            header: header.to_owned(),
            description: String::new(),
            when: String::new(),
            periods: vec![Period {
                start: now() - SignedDuration::from_hours(1),
                end: None,
            }],
            lead: SignedDuration::from_hours(1),
            scopes: vec![Scope {
                route: Some("6".to_owned()),
                stop_id: stop_id.map(str::to_owned),
                direction: None,
            }],
        }
    }

    /// BRD-3, BRD-8: a flagged direction's heading ends with ⚠, urgent alerts come
    /// first, alerts elsewhere aren't shown but are counted, with the hint.
    #[test]
    fn board_with_alerts() {
        let arrivals = [
            train("6", Direction::North, "Pelham Bay Park", 3, "626"),
            train("6", Direction::South, "Brooklyn Bridge", 4, "626"),
        ];
        let here = alert(
            "Planned - Stops Skipped",
            "Downtown [4][5][6] skip 86 St",
            Some("626"),
        );
        let delays: Vec<Alert> = (0..2)
            .map(|i| alert("Delays", &format!("Delay {i}"), None))
            .collect();
        let far = alert("Planned - Reroute", "far away", Some("601"));
        let relevant = Relevant {
            here: vec![&here],
            line: delays.iter().collect(),
            elsewhere: vec![&far],
            flagged_directions: HashSet::from([Direction::South]),
        };
        let mut lex = board("626", &arrivals);
        lex.alerts = Some(&relevant);
        lex.hint = "subway alerts 86 st lex";
        let lines = lex.draw(80);
        assert_eq!(
            lines.iter().map(Text::plain).collect::<Vec<_>>()[1..],
            [
                "↑ Uptown & The Bronx",
                "   6   Pelham Bay Park   3",
                "",
                "↓ Downtown & Brooklyn ⚠",
                "   6   Brooklyn Bridge   4",
                "",
                "⚠ Delays    Delay 0",
                "⚠ Delays    Delay 1",
                "• Planned   Downtown  4   5   6  skip 86 St",
                "  + 1 more alert on these lines · subway alerts 86 st lex",
            ]
        );
        let flag = lines[4].spans().last().unwrap();
        assert_eq!(flag.text(), " ⚠");
        assert_eq!(flag.style(), yellow().bold());
        // The count is dim, and the command whole.
        assert!(
            lines[10]
                .spans()
                .iter()
                .all(|span| span.style() == Style::new().dimmed())
        );
        let command = lines[10].spans().last().unwrap();
        assert_eq!(command.text(), "subway alerts 86 st lex");
        assert!(command.is_atomic());
    }

    /// BRD-8: at most four alerts, and the count says how many more there are.
    #[test]
    fn board_alerts_are_capped() {
        let delays: Vec<Alert> = (0..6)
            .map(|i| alert("Delays", &format!("Delay {i}"), None))
            .collect();
        let relevant = Relevant {
            line: delays.iter().collect(),
            ..Relevant::default()
        };
        let mut lex = board("626", &[]);
        lex.alerts = Some(&relevant);
        let lines = plain(&lex, 80);
        assert_eq!(
            lines[lines.len() - 5..],
            [
                "⚠ Delays    Delay 0",
                "⚠ Delays    Delay 1",
                "⚠ Delays    Delay 2",
                "⚠ Delays    Delay 3",
                "  + 2 more alerts on these lines",
            ]
        );
    }

    /// BRD-8: with nothing to show, there's no alerts block at all, not even the blank
    /// line; with only alerts elsewhere, just the count. A count too long for the line
    /// wraps under its text, but the command isn't split: it goes on the next line,
    /// whole, so it can be copied as one, unless it's wider than a line by itself.
    #[test]
    fn alerts_block_only_when_needed() {
        let none = Relevant::default();
        let mut lex = board("626", &[]);
        lex.alerts = Some(&none);
        assert_eq!(plain(&lex, 80), plain(&board("626", &[]), 80));

        let far = alert("Planned - Reroute", "far away", Some("601"));
        let elsewhere = Relevant {
            elsewhere: vec![&far],
            ..Relevant::default()
        };
        lex.alerts = Some(&elsewhere);
        lex.hint = "subway alerts lexington av/59 st -l 4,5,6 -d downtown";
        let lines = plain(&lex, 60);
        assert_eq!(
            lines[lines.len() - 3..],
            [
                "",
                "  + 1 more alert on these lines ·",
                "  subway alerts lexington av/59 st -l 4,5,6 -d downtown",
            ]
        );
        lex.hint = "subway alerts 'my long home name'";
        let lines = plain(&lex, 40);
        assert_eq!(
            lines[lines.len() - 2..],
            [
                "  + 1 more alert on these lines ·",
                "  subway alerts 'my long home name'",
            ]
        );
        // It's still whole where it fills its line exactly, though its first words would
        // fit beside the count, and wraps one column short of that, as any text does.
        lex.hint = "subway alerts lexington av/59 st -l 4,5,6 -d downtown";
        let command = format!("  {}", lex.hint);
        let exact = command.len();
        assert_eq!(plain(&lex, exact).last(), Some(&command));
        assert_ne!(plain(&lex, exact - 1).last(), Some(&command));
        let lines = plain(&lex, 30);
        assert!(
            lines.iter().all(|line| line.chars().count() <= 30),
            "{lines:?}"
        );
    }

    /// BRD-3: without alerts, nothing is flagged.
    #[test]
    fn no_flags_without_alerts() {
        let lines = plain(&board("626", &[]), 80);
        assert!(lines.iter().all(|line| !line.contains('⚠')), "{lines:?}");
    }

    /// BRD-1, BRD-4: with a walking time, the header says it, dim, before the time,
    /// as text, so it shows without colors too; with none, or 0, it says nothing.
    #[test]
    fn header_says_the_walking_time() {
        let bedford = Board {
            walk: Some(6),
            ..board("L08", &[])
        };
        let lines = bedford.draw(80);
        assert_eq!(
            lines[0].plain(),
            "Bedford Av                                         6 min walk · updated 08:00:00"
        );
        let last = lines[0].spans().last().unwrap();
        assert_eq!(last.text(), "6 min walk · updated 08:00:00");
        assert_eq!(last.style(), Style::new().dimmed());
        assert_eq!(bedford.walking(), Some(6));
        for walk in [None, Some(0)] {
            let without = Board {
                walk,
                ..board("L08", &[])
            };
            assert_eq!(
                plain(&without, 80),
                plain(&board("L08", &[]), 80),
                "{walk:?}"
            );
            assert_eq!(without.walking(), None, "{walk:?}");
        }
        // Up to an hour.
        let hour = Board {
            walk: Some(60),
            ..board("L08", &[])
        };
        assert!(plain(&hour, 80)[0].ends_with(" 60 min walk · updated 08:00:00"));
    }

    /// BRD-1, BRD-12: the station's name comes before the walking time. Where the name
    /// doesn't fit on the line beside it and the time, the walking time moves to the
    /// right of the next line, under the time, beside the name's next line if it
    /// wraps; the name wraps just as it does without one.
    #[test]
    fn walking_time_on_a_narrow_header() {
        let filter = ["E".to_owned(), "J".to_owned(), "Z".to_owned()];
        let header = |stop_id: &str, lines: &[String], width: usize| -> Vec<String> {
            let mut walking = board(stop_id, &[]);
            walking.lines = lines;
            walking.walk = Some(6);
            walking
                .draw(width)
                .iter()
                .take(3)
                .map(Text::plain)
                .collect()
        };
        // Just fits.
        assert_eq!(
            header("L08", &[], 40),
            [
                "Bedford Av 6 min walk · updated 08:00:00",
                "↑ Manhattan",
                "  No trains in the next 30 min"
            ]
        );
        assert_eq!(
            header("635", &[], 40)[..2],
            [
                "14 St-Union Sq          updated 08:00:00",
                "                              6 min walk",
            ]
        );
        assert_eq!(
            header("G06", &filter, 40),
            [
                "Sutphin Blvd-Archer     updated 08:00:00",
                "Av-JFK Airport   E   J        6 min walk",
                " Z ",
            ]
        );
        // The walking time comes once, dim, and the name and badges are drawn as
        // without it, at any width; no line is wider than the terminal from 40.
        for (stop_id, lines) in [
            ("L08", &[][..]),
            ("635", &[]),
            ("G06", &[]),
            ("G06", &filter),
        ] {
            for width in 1..=100 {
                let mut without = board(stop_id, &[]);
                without.lines = lines;
                let walking = Board {
                    walk: Some(6),
                    ..without
                };
                let drawn = walking.header(width);
                let text: Vec<String> = drawn.iter().map(Text::plain).collect();
                let at = format!("{stop_id} at {width}: {text:#?}");
                let walk_spans: Vec<_> = drawn
                    .iter()
                    .flat_map(Text::spans)
                    .filter(|span| span.text().contains("6 min walk"))
                    .collect();
                assert_eq!(walk_spans.len(), 1, "{at}");
                assert_eq!(walk_spans[0].style(), Style::new().dimmed(), "{at}");
                let title = |lines: &[Text]| -> Vec<String> {
                    lines
                        .iter()
                        .flat_map(Text::spans)
                        .filter(|span| span.style() != Style::new().dimmed())
                        .map(|span| span.text().trim().to_owned())
                        .filter(|text| !text.is_empty())
                        .collect()
                };
                assert_eq!(title(&drawn), title(&without.header(width)), "{at}");
                if width >= 40 {
                    assert!(drawn.iter().all(|line| line.width() <= width), "{at}");
                }
            }
        }
    }

    /// `train`, as a likely ghost.
    fn ghost(train: Arrival) -> Arrival {
        Arrival {
            likely_ghost: true,
            ..train
        }
    }

    /// The board's note on `?`, as drawn.
    const NOTE: &str = "? train hasn't left its first stop on time, so it may not come";

    /// BRD-4, BRD-7: a likely ghost's time is followed by `?`, in the space after it, so
    /// the minutes stay aligned, `now?` too, and dimmed with its `?`; the board then
    /// says once, after the trains and before the warnings, what `?` means.
    #[test]
    fn likely_ghosts_are_marked() {
        let arrivals = [
            ghost(l_train(Direction::North, "8 Av", 0)),
            l_train(Direction::North, "8 Av", 4),
            ghost(l_train(Direction::North, "8 Av", 9)),
            l_train(Direction::North, "8 Av", 15),
            ghost(l_train(Direction::South, "Canarsie", 12)),
        ];
        let mut bedford = board("L08", &arrivals);
        bedford.stale_minutes = Some(5);
        let lines = bedford.draw(80);
        assert_eq!(
            lines.iter().map(Text::plain).collect::<Vec<_>>()[1..],
            [
                "↑ Manhattan",
                "   L   8 Av     now?  4   9? 15",
                "",
                "↓ Canarsie - Rockaway Parkway",
                "   L   Canarsie  12?",
                NOTE,
                "⚠ Data is 5 min old; times may be off",
            ]
        );
        let dim = Style::new().dimmed();
        let spans = lines[2].spans();
        let styled: Vec<(&str, bool)> = spans[3..]
            .iter()
            .map(|span| (span.text(), span.style() == dim))
            .collect();
        assert_eq!(
            styled,
            [
                ("now?", true),
                ("  4 ", false),
                ("  9?", true),
                (" 15", false)
            ]
        );
        assert!(lines[6].spans().iter().all(|span| span.style() == dim));
    }

    /// BRD-7: the note is there only when a marked time is: not without a likely
    /// ghost, nor when the row is cut before it, nor without a footer.
    #[test]
    fn note_only_with_a_mark_shown() {
        let plain_trains: Vec<Arrival> = (0..3)
            .map(|m| l_train(Direction::North, "8 Av", m * 5))
            .collect();
        assert!(!plain(&board("L08", &plain_trains), 80).contains(&NOTE.to_owned()));

        let mut cut: Vec<Arrival> = (0..30)
            .map(|m| l_train(Direction::North, "8 Av", m))
            .collect();
        cut[29].likely_ghost = true;
        let narrow = plain(&board("L08", &cut), 50);
        assert!(!narrow.iter().any(|line| line.contains('?')), "{narrow:#?}");
        let mut north = board("L08", &cut);
        north.direction = Some(Direction::North);
        let wide = plain(&north, 200);
        assert!(wide.contains(&NOTE.to_owned()), "{wide:#?}");

        north.footer = false;
        assert!(!plain(&north, 200).contains(&NOTE.to_owned()));
    }

    /// BRD-5, BRD-7: a likely ghost named as the next train is marked too, in minutes
    /// or at a clock time, and the board says what `?` means.
    #[test]
    fn next_likely_ghost_is_marked() {
        let later = [
            ghost(l_train(Direction::North, "8 Av", 52)),
            ghost(l_train(Direction::South, "Canarsie", 75)),
        ];
        let mut bedford = board("L08", &[]);
        bedford.later = &later;
        assert_eq!(
            plain(&bedford, 80)[1..],
            [
                "↑ Manhattan",
                "  No trains in the next 30 min · next in 53 min?",
                "",
                "↓ Canarsie - Rockaway Parkway",
                "  No trains in the next 30 min · next at 9:16 AM?",
                NOTE,
            ]
        );
    }

    /// BRD-4, BRD-10: a lone marked time, whose `?` isn't trimmed as a space is, still
    /// fits, however long the destination and narrow the terminal: the destination is
    /// cut shorter to make room for the `?`, which matters below about 36 columns. The
    /// header and headings only promise to fit from 40, so below that only the row is
    /// checked.
    #[test]
    fn lone_marked_time_fits() {
        let arrivals = [ghost(train(
            "6",
            Direction::South,
            "Brooklyn Bridge-City Hall",
            12,
            "635",
        ))];
        for width in 20..=120 {
            let lines = board("635", &arrivals).draw(width);
            for line in &lines {
                if width >= 40 || line.plain().ends_with("12?") {
                    assert!(line.width() <= width, "{width}: {:?}", line.plain());
                }
            }
            assert!(
                lines.iter().any(|line| line.plain().ends_with("12?")),
                "{width}"
            );
        }
    }

    /// BRD-5, BRD-7: a board with no direction to show, which only names the next
    /// train, "No trains in the next 30 min · next in 41 min?", says what `?` means
    /// when that train is a likely ghost, and not when it isn't.
    #[test]
    fn next_without_a_section_is_explained() {
        let lines = ["7".to_owned()];
        let marked = [ghost(l_train(Direction::North, "8 Av", 40))];
        let mut bedford = board("L08", &[]);
        bedford.lines = &lines;
        bedford.later = &marked;
        assert_eq!(bedford.sections(), []);
        let drawn = plain(&bedford, 80);
        assert_eq!(
            drawn[1..],
            ["No trains in the next 30 min · next in 41 min?", NOTE]
        );
        let unmarked = [l_train(Direction::North, "8 Av", 40)];
        bedford.later = &unmarked;
        assert!(!plain(&bedford, 80).contains(&NOTE.to_owned()));
    }

    /// BRD-1, BRD-7: stacked boards say what `?` means once, under the last board,
    /// after a blank line, when an earlier one marks a train; a footer says it for the
    /// boards since the last footer only.
    #[test]
    fn stacked_boards_note_once() {
        let marked = [ghost(l_train(Direction::North, "8 Av", 9))];
        let mut first = board("L08", &marked);
        first.footer = false;
        let second = board("L08", &[]);
        let lines: Vec<String> = draw_boards(&[first, second], 80)
            .iter()
            .map(Text::plain)
            .collect();
        assert_eq!(lines.iter().filter(|line| *line == NOTE).count(), 1);
        assert_eq!(lines[lines.len() - 2..], ["", NOTE]);

        let both_footers: Vec<String> = draw_boards(&[board("L08", &marked), second], 80)
            .iter()
            .map(Text::plain)
            .collect();
        assert_eq!(both_footers.iter().filter(|line| *line == NOTE).count(), 1);
        assert_ne!(both_footers.last().unwrap(), NOTE);
    }

    /// `train` on the trip `trip_id`.
    fn on_trip(trip_id: &str, train: Arrival) -> Arrival {
        Arrival {
            trip_id: Some(trip_id.to_owned()),
            ..train
        }
    }

    /// With `--trips`, each train has a row of its own, soonest first in its direction,
    /// with its trip ID after its time, dim and atomic, and the columns as wide as
    /// without the IDs; a train without one has no ID.
    #[test]
    fn trip_ids_beside_the_times() {
        let arrivals = [
            on_trip("065600_L..N", l_train(Direction::North, "8 Av", 0)),
            on_trip("066150_L..S", l_train(Direction::South, "Canarsie", 3)),
            l_train(Direction::North, "8 Av", 4),
            on_trip("066800_L..N", ghost(l_train(Direction::North, "8 Av", 9))),
        ];
        let with_ids = Board {
            trips: true,
            ..board("L08", &arrivals)
        };
        let lines = with_ids.draw(80);
        assert_eq!(
            lines.iter().map(Text::plain).collect::<Vec<_>>()[1..],
            [
                "↑ Manhattan",
                "   L   8 Av     now  065600_L..N",
                "   L   8 Av       4",
                "   L   8 Av       9? 066800_L..N",
                "",
                "↓ Canarsie - Rockaway Parkway",
                "   L   Canarsie   3  066150_L..S",
                NOTE,
            ]
        );
        let id = lines[2].spans().last().unwrap();
        assert_eq!(id.text(), "065600_L..N");
        assert!(id.is_atomic());
        assert_eq!(id.style(), Style::new().dimmed());
        // Without --trips, the same trains as usual.
        assert_eq!(
            plain(&board("L08", &arrivals), 80)[2],
            "   L   8 Av     now   4   9?"
        );
    }

    /// With `--trips`, where an ID doesn't fit after its time with the destinations
    /// uncut, every ID goes on the line below its row, under the destination, and the
    /// rows are laid out as without IDs. An ID wider than the line is never cut: it
    /// sticks out.
    #[test]
    fn trip_ids_below_when_they_dont_fit() {
        let arrivals = [
            on_trip(
                "063250_6..S01X035",
                train("6", Direction::South, "Brooklyn Bridge-City Hall", 1, "635"),
            ),
            train("6", Direction::South, "Brooklyn Bridge-City Hall", 3, "635"),
            on_trip(
                "064200_5..S08X050",
                train("5", Direction::South, "Bowling Green", 12, "635"),
            ),
        ];
        let with_ids = Board {
            direction: Some(Direction::South),
            trips: true,
            ..board("635", &arrivals)
        };
        // 2 + 3 + 2 + 24 + 1 + 4 + 1 + 17 = 54 columns.
        assert_eq!(
            plain(&with_ids, 54)[2],
            "   6   Brooklyn Bridge-City Ha…   1  063250_6..S01X035"
        );
        assert_eq!(
            plain(&with_ids, 53)[2..],
            [
                "   6   Brooklyn Bridge-City Ha…   1",
                "       063250_6..S01X035",
                "   6   Brooklyn Bridge-City Ha…   3",
                "   5   Bowling Green             12",
                "       064200_5..S08X050",
            ]
        );
        let narrow = plain(&with_ids, 30);
        let row = narrow
            .iter()
            .position(|line| line.starts_with("   6"))
            .unwrap();
        assert_eq!(
            narrow[row..row + 2],
            ["   6   Brooklyn Bridge-Ci…   1", "       063250_6..S01X035"]
        );

        let longest = "1".repeat(64);
        let hostile = [on_trip(&longest, l_train(Direction::North, "8 Av", 2))];
        let board = Board {
            trips: true,
            ..board("L08", &hostile)
        };
        for width in [40, 80] {
            let lines = plain(&board, width);
            assert_eq!(lines[3], format!("       {longest}"), "{width}");
        }
    }

    /// With `--trips`, the next train after the window is named with its trip ID too.
    #[test]
    fn next_train_with_its_trip_id() {
        let later = [on_trip(
            "066150_L..S",
            l_train(Direction::South, "Canarsie", 51),
        )];
        let bedford = Board {
            direction: Some(Direction::South),
            later: &later,
            trips: true,
            ..board("L08", &[])
        };
        assert_eq!(
            plain(&bedford, 80)[2],
            "  No trains in the next 30 min · next in 52 min · trip 066150_L..S"
        );
        let without = Board {
            trips: false,
            ..bedford
        };
        assert_eq!(
            plain(&without, 80)[2],
            "  No trains in the next 30 min · next in 52 min"
        );
    }

    /// The effects of the spans of `line` with text in them, as a list.
    fn effects(line: &Text) -> Vec<anstyle::Effects> {
        line.spans()
            .iter()
            .filter(|span| !span.text().trim().is_empty())
            .map(|span| span.style().get_effects())
            .collect()
    }

    /// The bell's line before it rings: dim, counting down to a train, at its station
    /// on a board of several, or set, with the walking time it counts from.
    #[test]
    fn bell_lines_in_each_state() {
        use crate::bell::{Named, Status, Walking};

        let six = Arrival {
            route: "6".to_owned(),
            headsign: "Pelham Bay Park",
            ..train("6", Direction::North, "x", 7, "626")
        };
        let named = Named {
            arrival: &six,
            station: None,
        };
        let at_union_sq = Named {
            arrival: &six,
            station: Some("14 St-Union Sq"),
        };
        let dim = anstyle::Effects::DIMMED;
        for (status, text, effect) in [
            (
                Status::Countdown {
                    minutes: 4,
                    train: named,
                },
                "Bell in 4 min, for the 6 to Pelham Bay Park",
                dim,
            ),
            (
                Status::Countdown {
                    minutes: 1,
                    train: at_union_sq,
                },
                "Bell in 1 min, for the 6 to Pelham Bay Park at 14 St-Union Sq",
                dim,
            ),
            (
                Status::Set {
                    minutes: 5,
                    walking: Walking::None,
                },
                "Bell set for 5 min",
                dim,
            ),
            (
                Status::Set {
                    minutes: 5,
                    walking: Walking::Same(6),
                },
                "Bell set for 5 min, counting your 6 min walk",
                dim,
            ),
            (
                Status::Set {
                    minutes: 2,
                    walking: Walking::One {
                        minutes: 4,
                        station: "Bedford Av",
                    },
                },
                "Bell set for 2 min, counting your 4 min walk to Bedford Av",
                dim,
            ),
            (
                Status::Set {
                    minutes: 2,
                    walking: Walking::Several,
                },
                "Bell set for 2 min, counting your walks",
                dim,
            ),
        ] {
            let lines = bell_lines(&status, 120);
            assert_eq!(lines.len(), 1, "{status:?}");
            assert_eq!(lines[0].plain(), text);
            assert!(
                effects(&lines[0]).iter().all(|effects| *effects == effect),
                "{status:?}"
            );
        }
    }

    /// The bell's line once it has rung: bold, "just now" for 0 minutes, the train due
    /// "now" at 0, and at its station on a board of several; then whether it, or they,
    /// have left, and when a train will ring it next.
    #[test]
    fn bell_lines_after_ringing() {
        use crate::bell::{Named, Status};

        let six = Arrival {
            route: "6".to_owned(),
            headsign: "Pelham Bay Park",
            ..train("6", Direction::North, "x", 7, "626")
        };
        let named = Named {
            arrival: &six,
            station: None,
        };
        let at_union_sq = Named {
            arrival: &six,
            station: Some("14 St-Union Sq"),
        };
        let bold = anstyle::Effects::BOLD;
        for (status, text, effect) in [
            (
                Status::Rang {
                    ago: 0,
                    due: 5,
                    train: named,
                },
                "Bell rang just now! The 6 to Pelham Bay Park is due in 5 min",
                bold,
            ),
            (
                Status::Rang {
                    ago: 2,
                    due: 0,
                    train: named,
                },
                "Bell rang 2 min ago! The 6 to Pelham Bay Park is due now",
                bold,
            ),
            (
                Status::Rang {
                    ago: 1,
                    due: 3,
                    train: at_union_sq,
                },
                "Bell rang 1 min ago! The 6 to Pelham Bay Park is due at 14 St-Union Sq in 3 min",
                bold,
            ),
            (
                Status::Left {
                    ago: 8,
                    several: false,
                    next: None,
                },
                "Bell rang 8 min ago! That train has left.",
                bold,
            ),
            (
                Status::Left {
                    ago: 8,
                    several: true,
                    next: None,
                },
                "Bell rang 8 min ago! Those trains have left.",
                bold,
            ),
            (
                Status::Left {
                    ago: 0,
                    several: false,
                    next: Some(6),
                },
                "Bell rang just now! That train has left. Next bell in 6 min.",
                bold,
            ),
        ] {
            let lines = bell_lines(&status, 120);
            assert_eq!(lines.len(), 1, "{status:?}");
            assert_eq!(lines[0].plain(), text);
            assert!(
                effects(&lines[0]).iter().all(|effects| *effects == effect),
                "{status:?}"
            );
        }
    }

    /// Where the bell's line wraps, a number stays with its unit: never "in 1" at the
    /// end of a line and "min." at the start of the next.
    #[test]
    fn bell_line_keeps_numbers_with_units() {
        use crate::bell::Status;

        let status = Status::Left {
            ago: 12,
            several: false,
            next: Some(1),
        };
        for width in 20..60 {
            let lines: Vec<String> = bell_lines(&status, width).iter().map(Text::plain).collect();
            assert!(
                lines.iter().any(|line| line.contains("12 min")),
                "{width}: {lines:?}"
            );
            assert!(
                lines.iter().any(|line| line.contains("1 min.")),
                "{width}: {lines:?}"
            );
        }
        let lines: Vec<String> = bell_lines(&status, 44).iter().map(Text::plain).collect();
        assert_eq!(
            lines,
            [
                "Bell rang 12 min ago! That train has left.",
                "  Next bell in 1 min.",
            ]
        );
    }

    /// The bell's line wraps with a hanging indent, never wider than the board, and
    /// comes in the footer after what `?` means and before the warnings, under the last
    /// of stacked boards only.
    #[test]
    fn bell_line_in_the_footer() {
        use crate::bell::{Named, Status};

        let l = Arrival {
            trip_id: Some("065600_L..N".to_owned()),
            likely_ghost: true,
            ..l_train(Direction::North, "8 Av", 9)
        };
        let arrivals = [l.clone()];
        let status = Status::Rang {
            ago: 3,
            due: 9,
            train: Named {
                arrival: &l,
                station: Some("Bedford Av"),
            },
        };
        let failures = ["L (timed out)".to_owned()];
        let with = Board {
            bell: Some(&status),
            failures: &failures,
            ..board("L08", &arrivals)
        };
        let lines = plain(&with, 40);
        let bell = lines
            .iter()
            .position(|line| line.starts_with("Bell"))
            .unwrap();
        assert!(lines[bell - 1].ends_with("so it may not come"), "{lines:?}");
        assert_eq!(
            lines[bell..],
            [
                "Bell rang 3 min ago! The L to 8 Av is",
                "  due at Bedford Av in 9 min",
                "⚠ Couldn't load L (timed out)",
            ]
        );
        for line in with.draw(40) {
            assert!(line.width() <= 40, "{:?}", line.plain());
        }
        let without = plain(&board("L08", &arrivals), 40);
        assert!(!without.iter().any(|line| line.contains("Bell")));

        // Stacked, each board with it, only the last, which has the footer, draws it.
        let first = Board {
            footer: false,
            bell: Some(&status),
            ..board("L08", &arrivals)
        };
        let stacked: Vec<String> = draw_boards(&[first, with], 80)
            .iter()
            .map(Text::plain)
            .collect();
        assert_eq!(
            stacked
                .iter()
                .filter(|line| line.starts_with("Bell rang"))
                .count(),
            1
        );
    }
}
