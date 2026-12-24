//! The track of a followed train, drawn like a commit graph: a stop on each row, and
//! the train's badge on the line between them, or at one.
//!
//! ```text
//!   ○   Bleecker St
//!   6   on its way
//!   ●   Astor Pl                     1
//!   │
//!   ◉   14 St-Union Sq               2 min   your stop
//!   ●   23 St-Baruch College         4
//!   ┊   24 stops not shown
//!   ●   Parkchester                 45       last stop
//! ```
//!
//! A list of times with a mark at the rider's stop was read as saying the train is at
//! the mark, so here the train is the only thing that can be taken for one: its own
//! badge, in its line's color. Everything else is a shape on the track: `○` a stop it
//! has left, `●` one ahead, `◉` the rider's. The shapes and the words beside them say it
//! all without colors too.
//!
//! The words are ones that can't be taken for something else, as riders took others: the
//! train's row says `train is here`, as `at the station` was read as the rider's station;
//! a fold says `9 stops not shown`, as `9 more stops` was read as the stops to go; and one
//! number has its unit, the rider's stop's if it has one, as `2   your stop` was read as
//! two stops.
//!
//! Which rows there are ([`Track::rows`]) is decided apart from how each is drawn, and
//! so that they hold still: a rider glances back at a view in watch mode, and should find
//! the train further down the same track, not a new one. So a piece of track, a fold and
//! the train between two stops take one row each, and one takes another's place, and from
//! a few stops before the rider's to a few past it, the rows are fixed ([`Track::near`]),
//! with what's [above](Track::above) them.

use std::ops::RangeInclusive;

use super::{Span, Style, Text, display_width};

/// How many stops before the rider's the rows are fixed from: once the train is at the
/// first of them, it moves down through them, and those it has left stay.
const NEAR: usize = 4;

/// How many stops are shown after the rider's, or after those around the train, before
/// the rest are folded. The rows stay fixed until the train has left the last of those
/// after the rider's.
const AFTER: usize = 3;

/// The columns names keep on a terminal too narrow for the row, below about 40.
const NAME_MIN: usize = 8;

/// The gap between the badge and the names, and before and after the minutes.
const GAP: usize = 2;

/// The unit of the minutes, on [one row](Track::unit).
const UNIT: &str = " min";

/// Columns for the minutes, right-aligned: `due`, or up to 999. Longer times, which only
/// a broken feed gives, take what they need.
const TIME_WIDTH: usize = 3;

/// What the badge's row says of a trip with no train.
pub(super) const NO_TRAIN_YET: &str = "no train yet";

/// What the rider's stop is called, beside it.
const YOUR_STOP: &str = "your stop";

/// Where the train is, as the feed reports it, relative to the first stop ahead of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// At it, the trip's first stop, which it hasn't left.
    Waiting,
    /// Stopped at it.
    Stopped,
    /// On its way there from the stop before.
    OnTheWay,
    /// The feed doesn't say.
    Unknown,
    /// Due at it, the trip's last stop, when the trip ended: all that's known is that it
    /// was due.
    Over,
    /// Nowhere: the trip has ended, and no train was ever assigned to it. No stop was left,
    /// and there's no badge on the track.
    Nowhere,
}

impl Place {
    /// Whether it's at the stop, rather than on the track before it, as far as is known. If
    /// it's nowhere, there's nothing on the track before it either.
    pub(super) fn at_stop(self) -> bool {
        !matches!(self, Place::OnTheWay | Place::Unknown)
    }
}

/// What's known of the train.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Seen {
    /// Its trip is in the feed.
    Now,
    /// Its trip is missing from the feed, or over: its [`Place`] is where it was last seen.
    Before,
    /// There's no train, only a trip on the schedule. Its badge shows where one would be,
    /// dim, and the words beside it say that there's none.
    Never,
}

/// A stop on the track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Stop {
    /// Its name.
    pub(super) name: &'static str,
    /// The minutes until the train is due there, as shown: `4`, `<1` or `due`. `None` for
    /// a stop the train has left, or if there's nothing to say, as when its time there has
    /// passed while it's still stops away.
    pub(super) minutes: Option<String>,
    /// Whether the minutes are the least they can be, as the train is late, which a `+` after
    /// them says.
    pub(super) at_least: bool,
}

/// A train on its track.
#[derive(Debug, Clone)]
pub(super) struct Track {
    /// The train's badge.
    pub(super) badge: Span,
    /// The color of its line.
    pub(super) line: Style,
    /// The stops it has left, then those ahead, in the order it reaches them.
    pub(super) stops: Vec<Stop>,
    /// How many it has left, and so the place in [`stops`](Track::stops) of the first
    /// ahead.
    pub(super) next: usize,
    /// The place in [`stops`](Track::stops) of the trip's last stop, if it's there.
    pub(super) end: Option<usize>,
    /// Whether its trip started before the first of [`stops`](Track::stops), at a stop that
    /// isn't known.
    pub(super) started_earlier: bool,
    /// Where it is, relative to that stop.
    pub(super) place: Place,
    /// What's known of it.
    pub(super) seen: Seen,
    /// Whether it may not come, which makes its minutes dim, with `?`, as on a board.
    pub(super) doubtful: bool,
    /// The place in [`stops`](Track::stops) of the rider's stop.
    pub(super) picked: Option<usize>,
    /// What to say of the rider's stop, after that it's theirs: `left 8:10 PM`.
    pub(super) note: Option<String>,
    /// Whether to show every stop, with no folds.
    pub(super) all_stops: bool,
}

/// One row of the track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    /// The piece of track before this stop.
    Rail(usize),
    /// The train, on the track before the next stop.
    Train,
    /// This stop, with the train if it's there.
    Stop(usize),
    /// This many stops, left out.
    Fold(usize),
}

/// The columns of the rows.
#[derive(Debug, Clone, Copy)]
struct Columns {
    /// Where the track runs: the middle of the badge, which is one column in, or for an
    /// even width, the column before it, so that it's under the letter of ` 6◆ `.
    node: usize,
    /// Where the names start.
    names: usize,
    /// How wide they are.
    name: usize,
    /// Whether that's enough for all of them.
    whole: bool,
    /// Where the minutes start.
    minutes: usize,
    /// How wide they are, without `?` or `+` and the unit.
    time: usize,
    /// Where the words after them start.
    tags: usize,
}

impl Track {
    /// The track, `width` columns wide.
    pub(super) fn draw(&self, width: usize) -> Vec<Text> {
        let columns = self.columns(width);
        let rows = self.rows();
        let unit = self.unit(&rows);
        rows.into_iter()
            .map(|row| match row {
                Row::Stop(index) => self.stop(index, unit == Some(index), columns, width),
                _ => self.between(row, columns),
            })
            .collect()
    }

    /// The minutes shown for the stop at `index`: none if the train has left it or is
    /// there.
    fn minutes(&self, index: usize) -> Option<&str> {
        let ahead = index > self.next || (index == self.next && !self.place.at_stop());
        self.stops[index].minutes.as_deref().filter(|_| ahead)
    }

    /// Which stop's minutes have their unit, of those in `rows`: the rider's, or if it has
    /// no number, being left, `due` or not on the trip, the first that has one. On every
    /// row, it would be noise.
    fn unit(&self, rows: &[Row]) -> Option<usize> {
        let numbered = |&index: &usize| {
            self.minutes(index)
                .is_some_and(|minutes| minutes.ends_with(|c: char| c.is_ascii_digit()))
        };
        let shown = rows.iter().filter_map(|row| match row {
            Row::Stop(index) => Some(*index),
            _ => None,
        });
        self.picked.into_iter().chain(shown).find(numbered)
    }

    /// The stops from [`NEAR`] before the rider's to [`AFTER`] past it, if the train is at
    /// one of them or between two, and so the rows are fixed. On its way to the first, it's
    /// still farther away; on its way from the last, it's past them.
    pub(super) fn near(&self) -> Option<RangeInclusive<usize>> {
        let picked = self.picked?;
        let near = picked.saturating_sub(NEAR)..=picked + AFTER;
        let farther = self.next == *near.start() && picked >= NEAR && !self.place.at_stop();
        (near.contains(&self.next) && !farther).then_some(near)
    }

    /// The row above the first stop known, where it's the first shown and the train isn't on
    /// its way there: a piece of track, if the trip [started earlier](Track::started_earlier).
    ///
    /// A train found on its way to a stop, with none it has left known, takes the first row.
    /// Once it's there, it's on the stop's own, and the track it came by takes its place, so
    /// that the stops stay where they are. A train that starts at the first stop has no row
    /// above it.
    ///
    /// Once the train has left that stop, the row stays where the others do: near the rider's,
    /// and with every stop shown. Elsewhere, the train takes a row under the stop then, and
    /// without the one above, those further down don't move.
    fn above(&self) -> Option<Row> {
        let stays = self.next == 0 || self.all_stops || self.near().is_some();
        (self.started_earlier && stays).then_some(Row::Rail(0))
    }

    /// Which rows there are.
    ///
    /// While the train is [near](Track::near) the rider's stop, every stop from [`NEAR`]
    /// before it, and the train's next. Farther away, the last stop left, the next two, a fold and the rider's
    /// stop. Once it's past the rider's stop and [`AFTER`] more, the rider's stop, a fold,
    /// the last stop left and the next two. Without a rider's stop, the last two left and
    /// the next two. Then in each case [`AFTER`] more, a fold and the trip's last stop.
    ///
    /// The track is drawn around the train, up to the rider's stop, and as far past it as
    /// the train has gone; the stops beyond are packed. So as the train leaves the rider's
    /// stop, the moment that matters most, everything down to that stop stays where it is,
    /// and what's below moves down by the one row the train takes. With every stop shown,
    /// it's drawn between all of them: between some only, it reads as a longer way there.
    ///
    /// A fold always stands for two stops or more: one alone is shown in its place. The
    /// first row can be one, for the stops left before the first shown. While the rows are
    /// fixed, how many those are is too. With none, there can be one [above](Track::above) the
    /// first stop.
    fn rows(&self) -> Vec<Row> {
        let count = self.stops.len();
        let next = self.next;
        let before = !self.place.at_stop();
        let mut shown = vec![self.all_stops; count];
        // Whether the piece of track before each stop is drawn, if the one before it is
        // shown too.
        let mut joined = vec![self.all_stops; count];
        let mark = |marks: &mut [bool], from: usize, to: usize| {
            for index in from..=to.min(count.saturating_sub(1)) {
                if let Some(mark) = marks.get_mut(index) {
                    *mark = true;
                }
            }
        };
        let mut end = next + 1;
        match (self.near(), self.picked) {
            (Some(near), Some(picked)) => {
                mark(&mut shown, *near.start(), picked);
                // From the first, for when there's one stop before it, shown too.
                mark(&mut joined, *near.start(), picked.max(next));
                // At the last of these, the train's next stop is one more.
                mark(&mut shown, next, next + 1);
                end = picked;
            }
            (None, Some(picked)) if picked >= next => {
                mark(&mut shown, next.saturating_sub(1), next + 1);
                mark(&mut shown, picked, picked);
                mark(&mut joined, next, picked);
                end = picked;
            }
            (None, Some(picked)) => {
                // The train has left AFTER more, so there's always a fold between the rider's
                // stop and the last one left.
                mark(&mut shown, picked, picked);
                mark(&mut shown, next.saturating_sub(1), next + 1);
                mark(&mut joined, next, next + 1);
            }
            (_, None) => {
                mark(&mut shown, next.saturating_sub(2), next + 1);
                mark(&mut joined, next.saturating_sub(1), next + 1);
            }
        }
        mark(&mut shown, end + 1, end + AFTER);
        if let Some(last) = shown.last_mut() {
            *last = true;
        }

        let mut rows = Vec::new();
        let mut index = 0;
        while index < count {
            let hidden = shown[index..].iter().take_while(|&&shown| !shown).count();
            if hidden > 1 {
                rows.push(Row::Fold(hidden));
                index += hidden;
                continue;
            }
            if before && index == next {
                rows.push(Row::Train);
            } else if joined[index] && matches!(rows.last(), Some(Row::Stop(_))) {
                rows.push(Row::Rail(index));
            }
            rows.push(Row::Stop(index));
            index += 1;
        }
        if next >= count {
            // It has no stops ahead, so it's past the last one.
            rows.push(Row::Train);
        }
        if rows.first() == Some(&Row::Stop(0)) {
            rows.splice(..0, self.above());
        }
        rows
    }

    /// The columns for a terminal `width` columns wide: as wide as the trip's longest
    /// name, of those not shown too, so they don't shift as the train moves. Where that
    /// leaves no room for the minutes, their unit and `your stop`, the gaps are narrower,
    /// and then names are cut.
    fn columns(&self, width: usize) -> Columns {
        let badge = self.badge.width();
        let names = 1 + badge + GAP;
        let widest = |widths: &mut dyn Iterator<Item = usize>| widths.max().unwrap_or(0);
        let longest = widest(&mut self.stops.iter().map(|stop| display_width(stop.name)));
        let minutes = self.stops.iter().filter_map(|stop| stop.minutes.as_deref());
        let time = widest(&mut minutes.map(display_width)).max(TIME_WIDTH);
        let mark = usize::from(self.doubtful || self.stops.iter().any(|stop| stop.at_least));
        let your_stop = if self.picked.is_some() {
            GAP + display_width(YOUR_STOP)
        } else {
            0
        };
        let unit = display_width(UNIT);
        // With room to spare, the words don't move for a `?` or `+`: its column is always
        // there.
        let (gap, after) = if names + longest + GAP + time + 1 + unit + your_stop <= width {
            (GAP, time + 1 + unit)
        } else {
            (1, time + mark + unit)
        };
        let room = width.saturating_sub(names + gap + after + your_stop);
        let name = longest.min(room.max(NAME_MIN));
        Columns {
            node: 1 + badge.saturating_sub(1) / 2,
            names,
            name,
            whole: name == longest,
            minutes: names + name + gap,
            time,
            tags: names + name + gap + after + GAP,
        }
    }

    /// `row`, which isn't a stop's, as text.
    fn between(&self, row: Row, columns: Columns) -> Text {
        let dim = Style::new().dimmed();
        let (mut text, words) = match row {
            Row::Stop(_) => return Text::new(),
            // The track up to the next stop is behind the train.
            Row::Rail(index) if index <= self.next => return Self::node("│", dim, columns),
            Row::Rail(_) => return Self::node("│", self.line, columns),
            Row::Fold(hidden) => (
                Self::node("┊", dim, columns),
                format!("{hidden} stops not shown"),
            ),
            Row::Train => (self.train(), self.state().to_owned()),
        };
        text.pad_to(columns.names);
        text.push(words, dim);
        text
    }

    /// `glyph` on the track.
    fn node(glyph: &str, style: Style, columns: Columns) -> Text {
        let mut text = Text::from(" ".repeat(columns.node));
        text.push(glyph, style);
        text
    }

    /// The train's badge on the track, dim instead of in its color if there's no train.
    fn train(&self) -> Text {
        let mut text = Text::from(" ");
        text.push_span(if self.seen == Seen::Never {
            Span::atomic(self.badge.text(), Style::new().dimmed())
        } else {
            self.badge.clone()
        });
        text
    }

    /// Whether the train is reported at a stop now.
    fn is_here(&self) -> bool {
        self.place == Place::Stopped && self.seen == Seen::Now
    }

    /// What the train is doing, in words, beside its badge. Of a trip that's over, that
    /// it's at its last stop isn't known, so nothing; nor of one that no train ran.
    fn state(&self) -> &'static str {
        match self.place {
            Place::Over | Place::Nowhere => "",
            _ if self.seen == Seen::Never => NO_TRAIN_YET,
            Place::Unknown => "position unknown",
            _ if self.seen == Seen::Before => "last seen here",
            Place::Waiting => "waiting to leave",
            Place::Stopped => "train is here",
            Place::OnTheWay => "on its way",
        }
    }

    /// The row of the stop at `index`: its node, or the train if it's there, its name, the
    /// minutes until the train is due, with their `unit` or not, and what there is to say
    /// about it, the rider's stop first.
    ///
    /// Where it doesn't all fit, `last stop` goes first, along with cutting any name;
    /// then what else follows the first thing said, which the view says in its first line
    /// too; then the name is cut further. Without minutes, the words can start further
    /// left than on other rows.
    fn stop(&self, index: usize, unit: bool, columns: Columns, width: usize) -> Text {
        let stop = &self.stops[index];
        let (dim, bold) = (Style::new().dimmed(), Style::new().bold());
        let left = index < self.next;
        let here = index == self.next && self.place.at_stop() && self.place != Place::Nowhere;
        let picked = self.picked == Some(index);

        let mut tags: Vec<(String, Style)> = Vec::new();
        if picked {
            tags.push((YOUR_STOP.to_owned(), if left { dim } else { bold }));
        }
        if let Some(note) = self.note.as_ref().filter(|_| picked) {
            tags.push((note.clone(), dim));
        }
        if here && !self.state().is_empty() {
            // That the train is here is what the row is for; the rest is less sure.
            let style = if self.is_here() { Style::new() } else { dim };
            tags.push((self.state().to_owned(), style));
        }
        // Where the train of a trip that's over is drawn needs explaining, however narrow
        // the terminal.
        let over = here && self.place == Place::Over;
        if !left && self.end == Some(index) && (columns.whole || over) {
            tags.push(("last stop".to_owned(), dim));
        }
        // What's said of the rider's stop or the train is never dropped altogether.
        let needed = usize::from(picked || here);
        let minutes = self.minutes(index);
        let mut name = Text::styled(
            stop.name,
            if left {
                dim
            } else if picked || (here && self.seen != Seen::Never) {
                bold
            } else {
                Style::new()
            },
        );
        name.truncate(columns.name);
        // Where the tags start, and how much room that leaves the name.
        let (start, room) = loop {
            let tag = tags
                .iter()
                .map(|(tag, _)| display_width(tag))
                .sum::<usize>()
                + 3 * tags.len().saturating_sub(1);
            let (start, room) = if minutes.is_some() {
                (columns.tags, columns.name)
            } else {
                let start = columns.tags.min(width.saturating_sub(tag));
                (start, start.saturating_sub(columns.names + GAP))
            };
            let fits = start + tag <= width && name.width() <= room;
            if fits || tags.len() <= needed {
                break (start, room);
            }
            tags.pop();
        };
        if !tags.is_empty() {
            name.truncate(room.max(NAME_MIN));
        }

        let mut row = if here {
            self.train()
        } else if left {
            Self::node("○", dim, columns)
        } else if picked {
            Self::node("◉", self.line.bold(), columns)
        } else {
            Self::node("●", self.line, columns)
        };
        row.pad_to(columns.names);
        row.append(name);
        if let Some(minutes) = minutes {
            row.pad_to(columns.minutes);
            let style = if picked { bold } else { Style::new() };
            // There's room for one mark, and that the train may not come matters more.
            let (mark, style) = match (self.doubtful, stop.at_least) {
                (true, _) => ("?", dim),
                (false, true) => ("+", style),
                (false, false) => ("", style),
            };
            let unit = if unit { UNIT } else { "" };
            row.push(
                format!("{minutes:>w$}{mark}{unit}", w = columns.time),
                style,
            );
        }
        for (position, (tag, style)) in tags.into_iter().enumerate() {
            if position == 0 {
                row.pad_to(start);
            } else {
                row.push(" · ", dim);
            }
            row.push(tag, style);
        }
        row
    }
}
