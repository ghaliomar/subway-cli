//! One train's trip: the stops still ahead of it, for `subway follow`.
//!
//! ```text
//!  6   Brooklyn Bridge-City Hall                                  updated 04:28:38
//! trip 023950_6..S01R
//!      2  125 St
//!      3  116 St
//!  ›  15  14 St-Union Sq
//!     30  Brooklyn Bridge-City Hall
//! ```
//!
//! The header has the train's route badge and where it's going, in bold, and the time
//! the view is for, as a board's does; under it, dim, the trip's ID, whole, since it's
//! what names the train in another command. Then a row for each stop still ahead,
//! with the minutes until the train is due there, `now` within the minute, as on a
//! board's rows; stops it was due at before now are one row, the last, as `now`. The station the train was picked at, if one was named, is marked
//! with `›` and bold, so it shows without colors too.
//!
//! A train that may not come gets a warning: one that hasn't left its first stop on
//! time, as the board marks with `?`, or one whose trip no train is assigned to yet.
//! Warnings, in yellow as under a board, come between the header and the stops,
//! rather than under them: a trip can have forty stops, more than a terminal has rows,
//! and watch mode cuts a frame at the bottom. So does what became of a trip that's no
//! longer in the feed ([`Status`]): missing for now, ended or lost, each with its last
//! known stops under it, those of a trip that has ended or is lost with the times
//! they were due, as the minutes would all be `now`. A trip found under another ID
//! than before
//! ([`Followed::successor_of`]) says the ID it had, after its own.

use super::alerts::yellow;
use super::{Span, Style, Text, badge, wrap, wrap_hanging};
use crate::alerts::Relevant;
use crate::arrivals::{Trip, TripStop};
use crate::stations::Complex;
use crate::time::{Timestamp, clock, time_of_day};
use crate::trips::{Followed, Status};

/// Columns for a stop's minutes, right-aligned: `now`, or up to 999 minutes. Longer
/// times, which only a broken feed gives, take what they need.
const TIME_WIDTH: usize = 3;

/// The warning for a train that hasn't left its first stop on time
/// ([`Trip::likely_ghost`]).
const GHOST_WARNING: &str = "This train hasn't left its first stop on time, so it may not come";

/// The warning for a trip no train is assigned to yet ([`Trip::assigned`]).
const UNASSIGNED_WARNING: &str = "No train is assigned to this trip yet, so it may not come";

/// Columns for a stop's time of day, right-aligned, for a trip that's over:
/// `12:59 PM` is the widest.
const CLOCK_WIDTH: usize = 8;

/// What `subway follow` shows: one trip, and what the rider asked for.
/// [`draw`](TripView::draw) lays it out for a terminal width.
///
/// Every field is an input, including `now`, so drawing is a pure function.
#[derive(Debug, Clone, Copy)]
pub struct TripView<'a> {
    /// The trip, with the stops still ahead of it as last seen, and what became of it.
    pub followed: &'a Followed,
    /// The time the view is for: the minutes count from here, and the header says
    /// "updated" at this time.
    pub now: Timestamp,
    /// The station the train was picked at (`subway follow <station>`), whose stop is
    /// marked; `None` for a trip given by its ID.
    pub station: Option<&'a Complex>,
    /// How old the data is, in whole minutes, if it's old enough to warn about
    /// ([`stale_minutes`](crate::arrivals::stale_minutes)).
    pub stale_minutes: Option<i64>,
    /// Set in watch mode when no feed loaded on this refresh, so the trip is as the
    /// last feeds that did have it: how many seconds until the next try. It gets a
    /// warning: "Couldn't reach the MTA's realtime feeds; retrying every 30 s".
    pub retrying_every: Option<u64>,
    /// The sources that couldn't be loaded, each as what it is and why, such as
    /// `L (timed out)`. Each gets a warning: "Couldn't load …".
    pub failures: &'a [String],
    /// The service alerts for the train, to list under it as a board does; `None` if
    /// they aren't shown.
    pub alerts: Option<&'a Relevant<'a>>,
    /// The command that lists all the alerts for its line, for the line that says how
    /// many more there are, as [`Board::hint`](super::Board::hint).
    pub hint: &'a str,
    /// Whether to show every stop, rather than fold those far from the train and the
    /// station.
    pub all_stops: bool,
}

impl TripView<'_> {
    /// The view laid out for a terminal `width` columns wide, as lines to print in
    /// order.
    ///
    /// No line is wider than `width`, down to about 40 columns, but for a trip ID too
    /// long for the line, which is never cut: stop names are cut instead, with `…`.
    #[must_use]
    pub fn draw(&self, width: usize) -> Vec<Text> {
        let dim = Style::new().dimmed();
        let mut lines = self.header(width);
        let mut id = Text::styled("trip ", dim);
        id.push_span(Span::atomic(&self.trip().trip_id, dim));
        if let Some(successor) = &self.followed.successor_of {
            id.push(" (was ", dim);
            id.push_span(Span::atomic(&successor.trip_id, dim));
            id.push(")", dim);
        }
        lines.extend(wrap(&id, width, None));
        lines.extend(self.status(width));
        lines.extend(self.warnings(width));
        lines.extend(self.stops(width));
        lines
    }

    /// The trip, as last seen.
    fn trip(&self) -> &Trip {
        &self.followed.trip
    }

    /// What became of a trip that's no longer in the feed: missing since it was last
    /// seen, or lost since then, in yellow as a warning; or ended, in plain text. Each
    /// says the stops under it are the last known. Nothing for a trip that's running.
    fn status(&self, width: usize) -> Vec<Text> {
        let seen = clock(self.followed.seen_at);
        let (mark, message, style) = match self.followed.status {
            Status::Running => return Vec::new(),
            Status::Missing => (
                "⚠ ",
                format!("Not in the MTA's data since {seen}; these are its last known stops"),
                yellow(),
            ),
            Status::Lost => (
                "⚠ ",
                format!(
                    "Gone from the MTA's data since {seen}, and no train took over its trip; \
                     these were its last known stops"
                ),
                yellow(),
            ),
            Status::Ended => (
                "",
                "This trip has ended; these were its last stops".to_owned(),
                Style::new(),
            ),
        };
        wrap_hanging(
            &Text::styled(mark, style),
            &Text::styled(message, style),
            width,
            None,
        )
    }

    /// The route's badge and where the train is going, in bold, with `updated
    /// HH:MM:SS` (dim, New York time) on the right. A destination too long for the line
    /// wraps beside the time.
    fn header(&self, width: usize) -> Vec<Text> {
        let trip = self.trip();
        let mut title = Text::from(badge(&trip.route, trip.express));
        title.push("  ", Style::new());
        title.push(trip.headsign, Style::new().bold());
        let updated = Text::styled(
            format!("updated {}", clock(self.now)),
            Style::new().dimmed(),
        );
        let mut lines = wrap(&title, width.saturating_sub(updated.width() + 1), None);
        if let Some(first) = lines.first_mut() {
            first.pad_to(width.saturating_sub(updated.width()).max(first.width() + 1));
            first.append(updated);
        }
        lines
    }

    /// Warnings in yellow: that the train may not come ([`TripView::doubt`]), then that
    /// the data is old, then that no feed could be reached on this refresh, in watch
    /// mode, then each source that couldn't be loaded, as under a board. A warning too
    /// long for the line wraps under its text.
    fn warnings(&self, width: usize) -> Vec<Text> {
        let doubt = self.doubt().map(str::to_owned);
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
        doubt
            .into_iter()
            .chain(stale)
            .chain(retrying)
            .chain(failed)
            .flat_map(|warning| wrap_hanging(&mark, &Text::styled(warning, yellow()), width, None))
            .collect()
    }

    /// Why the train may not come, if it may not, while it's followed: it hasn't left
    /// its first stop on time ([`Trip::likely_ghost`]), as the board marks with `?`, or
    /// else no train is assigned to its trip yet ([`Trip::assigned`]), which the feeds
    /// say of the schedule's trips that no train may ever run. One line at most, the
    /// first that applies. Nothing once the trip is over.
    #[must_use]
    pub fn doubt(&self) -> Option<&'static str> {
        let trip = self.trip();
        if self.over() {
            None
        } else if trip.likely_ghost {
            Some(GHOST_WARNING)
        } else if trip.assigned == Some(false) {
            Some(UNASSIGNED_WARNING)
        } else {
            None
        }
    }

    /// Whether `stop` is at the [station](TripView::station) the train was picked at:
    /// one of its platforms, in either direction.
    #[must_use]
    pub fn at_station(&self, stop: &TripStop) -> bool {
        self.station
            .is_some_and(|station| station.stop_ids().any(|id| id == stop.platform()))
    }

    /// Whole minutes until the train is due at `stop`, rounded down and never below 0,
    /// as on a board's rows (ARR-6). The view shows 0 as "now".
    #[must_use]
    pub fn minutes(&self, stop: &TripStop) -> i64 {
        (stop.time.duration_since(self.now).as_secs() / 60).max(0)
    }

    /// Whether the trip is over: it has ended, or it's lost. Its last known stops are
    /// then in the past, and their rows give their times rather than minutes, all of
    /// which would be `now`.
    fn over(&self) -> bool {
        self.followed.is_over()
    }

    /// A row for each stop: a marker, `›` at the station picked at, the minutes until
    /// the train is due there, or for a trip that's over, the time it was due there,
    /// and the stop's name, cut with `…` if it doesn't fit.
    ///
    /// While the trip runs, stops the train was due at before now, which a train held
    /// at its first stop with stale times can have several of, are one row, as `now`,
    /// since the feed lists them as still ahead: the trip's first stop, if it hasn't
    /// left it ([`Trip::at_first_stop`]), where the train is; otherwise the last of
    /// them, which it's at or near. The station picked at keeps its row among them, so
    /// its `›` stays; while the train is still at its first stop, that row says when it
    /// was due there, `-` and `due 9:45 PM`, rather than `now`, since it isn't there. A
    /// trip that's over shows them all, each with its time.
    fn stops(&self, width: usize) -> Vec<Text> {
        let stops = &self.trip().stops;
        let passed = if self.over() {
            0
        } else {
            stops.iter().take_while(|stop| stop.time < self.now).count()
        };
        let shown = if self.trip().at_first_stop {
            0
        } else {
            passed.saturating_sub(1)
        };
        stops
            .iter()
            .enumerate()
            .filter(|&(index, stop)| index >= passed || index == shown || self.at_station(stop))
            .map(|(index, stop)| {
                let here = self.at_station(stop);
                let style = if here {
                    Style::new().bold()
                } else {
                    Style::new()
                };
                // A stop kept among those passed, the station picked at, while the
                // train is still at its first stop: it isn't there now, so the row
                // says when it was due instead.
                let behind = self.trip().at_first_stop && index > 0 && index < passed;
                let due = behind.then(|| {
                    Text::styled(
                        format!(", due {}", time_of_day(stop.time)),
                        Style::new().dimmed(),
                    )
                });
                let marker = if here { '›' } else { ' ' };
                let cell = if self.over() {
                    format!("{:>CLOCK_WIDTH$}", time_of_day(stop.time))
                } else if behind {
                    format!("{:>TIME_WIDTH$}", "-")
                } else {
                    match self.minutes(stop) {
                        0 => format!("{:>TIME_WIDTH$}", "now"),
                        minutes => format!("{minutes:>TIME_WIDTH$}"),
                    }
                };
                let mut row = Text::styled(format!(" {marker} {cell}  "), style);
                let mut name = Text::styled(stop.name, style);
                let after = due.as_ref().map_or(0, Text::width);
                name.truncate(width.saturating_sub(row.width() + after).max(1));
                row.append(name);
                row.extend(due.into_iter().flat_map(|due| due.spans().to_vec()));
                row
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use jiff::SignedDuration;

    use super::*;
    use crate::direction::Direction;
    use crate::headsigns::known_stop;
    use crate::stations::complex_for_stop;
    use crate::trips::{Match, Successor};

    /// The tests' "now": 2026-11-14 08:00 in New York.
    fn now() -> Timestamp {
        "2026-11-14T08:00:00-05:00".parse().unwrap()
    }

    /// A stop at `stop_id`, `seconds` from now.
    fn stop(stop_id: &str, seconds: i64) -> TripStop {
        let (stop_id, name) = known_stop(stop_id).unwrap();
        TripStop {
            stop_id,
            name,
            time: now() + SignedDuration::from_secs(seconds),
        }
    }

    /// A downtown 6 from 86 St to Brooklyn Bridge.
    fn six() -> Trip {
        Trip {
            trip_id: "023950_6..S01R".to_owned(),
            route: "6".to_owned(),
            express: false,
            direction: Some(Direction::South),
            headsign: "Brooklyn Bridge-City Hall",
            stops: vec![
                stop("626S", -10),
                stop("627S", 70),
                stop("635S", 610),
                stop("640S", 1250),
            ],
            at_first_stop: false,
            position: None,
            assigned: Some(true),
            likely_ghost: false,
        }
    }

    /// `trip`, running, as seen at [`now`].
    fn running(trip: Trip) -> Followed {
        Followed::new(trip, now())
    }

    /// A view of `followed` at [`now`], with nothing to warn about.
    fn view(followed: &Followed) -> TripView<'_> {
        TripView {
            followed,
            now: now(),
            station: None,
            stale_minutes: None,
            retrying_every: None,
            failures: &[],
            alerts: None,
            hint: "",
            all_stops: false,
        }
    }

    /// The view's plain text, a line at a time.
    fn plain(view: &TripView, width: usize) -> Vec<String> {
        view.draw(width).iter().map(Text::plain).collect()
    }

    /// The header has the badge, the destination and the time; the trip ID follows,
    /// then a row for each stop, with the minutes until the train is due there, `now`
    /// within the minute or a little past it.
    #[test]
    fn layout() {
        let trip = running(six());
        assert_eq!(
            plain(&view(&trip), 60),
            [
                " 6   Brooklyn Bridge-City Hall              updated 08:00:00",
                "trip 023950_6..S01R",
                "   now  86 St",
                "     1  77 St",
                "    10  14 St-Union Sq",
                "    20  Brooklyn Bridge-City Hall",
            ]
        );
    }

    /// The station picked at is marked with `›`, in bold, and nothing else is.
    #[test]
    fn station_is_marked() {
        let trip = running(six());
        let marked = TripView {
            station: complex_for_stop("635"),
            ..view(&trip)
        };
        let lines = marked.draw(60);
        assert_eq!(lines[4].plain(), " ›  10  14 St-Union Sq");
        assert!(
            lines[4]
                .spans()
                .iter()
                .all(|span| span.style() == Style::new().bold())
        );
        assert_eq!(
            lines
                .iter()
                .filter(|line| line.plain().contains('›'))
                .count(),
            1
        );
        // The header's styles: a badge, then the destination in bold, the time dim.
        let spans = lines[0].spans();
        assert!(spans[0].is_atomic());
        assert_eq!(spans[2].text(), "Brooklyn Bridge-City Hall");
        assert_eq!(spans[2].style(), Style::new().bold());
        assert_eq!(spans.last().unwrap().style(), Style::new().dimmed());
    }

    /// Warnings come in yellow under the trip ID, before the stops.
    #[test]
    fn warnings_before_the_stops() {
        let trip = running(six());
        let failures = ["L (timed out)".to_owned()];
        let warned = TripView {
            stale_minutes: Some(5),
            retrying_every: Some(30),
            failures: &failures,
            ..view(&trip)
        };
        let lines = warned.draw(80);
        assert_eq!(
            lines[2..5].iter().map(Text::plain).collect::<Vec<_>>(),
            [
                "⚠ Data is 5 min old; times may be off",
                "⚠ Couldn't reach the MTA's realtime feeds; retrying every 30 s",
                "⚠ Couldn't load L (timed out)"
            ]
        );
        assert!(lines[2].spans().iter().all(|span| span.style() == yellow()));
        assert_eq!(lines[5].plain(), "   now  86 St");
    }

    /// A trip no longer in the feed says what became of it, before its last known
    /// stops: missing since it was last seen, or lost since then, in yellow, or ended,
    /// in plain text. A trip found under another ID says the ID it had.
    #[test]
    fn what_became_of_it() {
        let mut followed = running(six());
        followed.seen_at = now() - SignedDuration::from_secs(95);
        let status = |status| {
            let followed = Followed {
                status,
                ..followed.clone()
            };
            let lines = view(&followed).draw(80);
            (
                lines[2].plain(),
                lines[2].spans()[0].style(),
                lines[3].plain(),
            )
        };
        assert_eq!(
            status(Status::Missing),
            (
                "⚠ Not in the MTA's data since 07:58:25; these are its last known stops".to_owned(),
                yellow(),
                "   now  86 St".to_owned()
            )
        );
        let (lost, style, _) = status(Status::Lost);
        assert_eq!(
            lost,
            "⚠ Gone from the MTA's data since 07:58:25, and no train took over its trip;"
        );
        assert_eq!(style, yellow());
        assert_eq!(
            status(Status::Ended),
            (
                "This trip has ended; these were its last stops".to_owned(),
                Style::new(),
                "    7:59 AM  86 St".to_owned()
            )
        );
        let ended = Followed {
            status: Status::Ended,
            ..followed.clone()
        };
        assert_eq!(
            plain(&view(&ended), 80)[3..],
            [
                "    7:59 AM  86 St",
                "    8:01 AM  77 St",
                "    8:10 AM  14 St-Union Sq",
                "    8:20 AM  Brooklyn Bridge-City Hall",
            ]
        );
        assert_eq!(plain(&view(&followed), 80)[2], "   now  86 St");

        followed.successor_of = Some(Successor {
            trip_id: "023950_6..S01R".to_owned(),
            by: Match::BaseId,
        });
        followed.trip.trip_id = "023950_6..S".to_owned();
        assert_eq!(
            plain(&view(&followed), 80)[1],
            "trip 023950_6..S (was 023950_6..S01R)"
        );
    }

    /// On a narrow terminal, the destination wraps beside the time, and stop names are
    /// cut with `…`; a trip ID too long for the line is never cut.
    #[test]
    fn narrow() {
        let mut trip = running(six());
        assert_eq!(
            plain(&view(&trip), 40)[..3],
            [
                " 6   Brooklyn           updated 08:00:00",
                "Bridge-City Hall",
                "trip 023950_6..S01R",
            ]
        );
        assert_eq!(plain(&view(&trip), 30)[7], "    20  Brooklyn Bridge-City …");
        trip.trip.trip_id = "1".repeat(64);
        let lines = plain(&view(&trip), 40);
        assert!(lines.contains(&"1".repeat(64)), "{lines:?}");
    }

    /// Stops the train was due at before now are one row, the last of them, as `now`:
    /// a train held at its first stop with stale times shows where it is, once. A
    /// moving train, due at its next stop in a moment, is shown as it is.
    #[test]
    fn passed_stops_are_one_row() {
        let mut stale = running(six());
        stale.trip.stops[0].time = now() - SignedDuration::from_mins(9);
        stale.trip.stops[1].time = now() - SignedDuration::from_mins(7);
        stale.trip.stops[2].time = now() - SignedDuration::from_secs(1);
        let lines = plain(&view(&stale), 60);
        assert_eq!(
            lines[2..],
            [
                "   now  14 St-Union Sq",
                "    20  Brooklyn Bridge-City Hall"
            ]
        );
        // Held at its first stop, the train is there, not at the last stop it was due
        // at; and the station picked at keeps its row, though it was due before now.
        let mut held = stale.clone();
        held.trip.at_first_stop = true;
        let marked = TripView {
            station: complex_for_stop("627"),
            ..view(&held)
        };
        assert_eq!(
            plain(&marked, 60)[2..],
            [
                "   now  86 St",
                " ›   -  77 St, due 7:53 AM",
                "    20  Brooklyn Bridge-City Hall"
            ]
        );
        let moving = running(six());
        assert_eq!(
            plain(&view(&moving), 60)[2],
            "   now  86 St",
            "due 10 s ago"
        );
        assert_eq!(plain(&view(&moving), 60).len(), 6);
        // A trip that's over shows them all, each with its time.
        let ended = Followed {
            status: Status::Ended,
            ..stale
        };
        assert_eq!(plain(&view(&ended), 60).len(), 7);
    }

    /// A train that may not come says why, once, first among the warnings: that it
    /// hasn't left its first stop on time, or else that no train is assigned to its
    /// trip; nothing when a train is, or the feed doesn't say, or once the trip is
    /// over.
    #[test]
    fn trains_that_may_not_run() {
        let doubt = |assigned, likely_ghost, status| {
            let mut followed = running(Trip {
                assigned,
                likely_ghost,
                ..six()
            });
            followed.status = status;
            let stale = TripView {
                stale_minutes: Some(3),
                ..view(&followed)
            };
            let lines: Vec<String> = stale.draw(80).iter().map(Text::plain).collect();
            (stale.doubt(), lines[2].clone())
        };
        let ghost = "This train hasn't left its first stop on time, so it may not come";
        let unassigned = "No train is assigned to this trip yet, so it may not come";
        let stale = "⚠ Data is 3 min old; times may be off".to_owned();
        assert_eq!(
            doubt(Some(false), true, Status::Running),
            (Some(ghost), format!("⚠ {ghost}"))
        );
        assert_eq!(
            doubt(Some(true), true, Status::Running),
            (Some(ghost), format!("⚠ {ghost}"))
        );
        assert_eq!(doubt(None, true, Status::Missing).0, Some(ghost));
        assert_eq!(
            doubt(Some(false), false, Status::Running),
            (Some(unassigned), format!("⚠ {unassigned}"))
        );
        assert_eq!(
            doubt(Some(true), false, Status::Running),
            (None, stale.clone())
        );
        assert_eq!(doubt(None, false, Status::Running), (None, stale));
        assert_eq!(doubt(Some(false), true, Status::Ended).0, None);
        assert_eq!(doubt(Some(false), true, Status::Lost).0, None);
    }
}
