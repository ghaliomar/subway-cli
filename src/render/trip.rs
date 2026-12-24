//! One train's trip, for `subway follow`: where the train is on its track, and when it's
//! due at the rider's stop.
//!
//! ```text
//!  6   Parkchester                                                updated 20:25:15
//! 2 min to 14 St-Union Sq · left Bleecker St, next Astor Pl
//!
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
//! The header has the train's badge and where it's going, and the time the view is for,
//! as a board's does. Then comes the answer in a sentence ([`TripView::headline`]): the
//! minutes to the station the train was picked at, in bold, and where the train is. Under
//! it is the [track](super::track), with the train on it.
//!
//! The view says the train is at a stop, or between two, only when the feed reports it
//! ([`Trip::position`]): predicted times run ahead of a train that's held. So a train due
//! at its next stop by its times, but not reported there, is `due`, never "now", and one
//! with no position reported is next due somewhere, with nothing said of where it is.
//! Times that can't be true, as when they go down along the track, aren't shown
//! ([`TripView::times`]). Nor does the countdown run down while a train stands still: once
//! it's overdue for what it does next, the times after that count from now
//! ([`TripView::time`]), and from a minute on, they're `3+ min`, at least three, with the
//! reason in the headline: `late leaving 8 Av`.
//!
//! The first words are what a rider should act on, so they don't promise a train that may
//! not come ([`TripView::doubt`]): it's `Maybe 8 min`, over a warning that says why. A train
//! that isn't going where its trip normally does has one too, under that, and so does one
//! that stops at another platform of the rider's station than its line does. Where no train
//! is assigned to the trip, nothing reads as if one were there. Once
//! the train is no longer in the feed ([`Status`]), they say that instead, in yellow. Its
//! track then has no minutes, as nothing updates them, and the train where it was last
//! seen, or once its trip is over, at its last stop; of a trip that no train ever ran, the
//! track has the stops alone, none of them left. So it is in yellow once the MTA has sent the
//! train where it won't stop at the rider's station ([`TripView::rerouted`]), but it's still
//! in the feed then, and on its track with its minutes.
//!
//! The warnings about the data come under the track, with the alerts, so that one that
//! comes and goes doesn't move it.
//!
//! With a station, the view also says when the [next train](NextTrain) like this one is due
//! there. While this one is coming, that's in one dim line under the track, `Next 6 at your stop
//! in 7 min`, as this train is still the answer. Once it has left, or may not come, or won't stop
//! there, the next one is the answer, so it's in the headline instead, where the train was
//! (`Left 14 St-Union Sq 2 min ago · next 6 there in 5 min`); the track has where the train is.
//! One that may not come itself is `maybe` so, as the train followed would be. Whenever the next
//! train is in the headline, the command that follows it is under the track, as the view never
//! switches trains by itself.

use std::iter;

use jiff::SignedDuration;

use super::alerts::{alerts_block, yellow};
use super::badge::line_style;
use super::board::together;
use super::track::{NO_TRAIN_YET, Place, Seen, Stop, Track};
use super::{Style, Text, badge, display_width, wrap, wrap_hanging};
use crate::alerts::Relevant;
use crate::arrivals::{PassedStop, Position, STATEN_ISLAND_RAILWAY, Trip, TripStop};
use crate::headsigns;
use crate::stations::{Complex, Platform};
use crate::time::{Timestamp, clock, time_of_day};
use crate::trips::{Followed, Status, platform};

/// The warning for a train that hasn't left its first stop on time
/// ([`Trip::likely_ghost`]). "Hasn't left on time" would also mean that it left late.
const GHOST_WARNING: &str = "It should have left by now, so it may not come";

/// The warning for a trip no train is assigned to yet ([`Trip::assigned`]).
const UNASSIGNED_WARNING: &str = "No train is assigned to this trip yet, so it may not come";

/// What the view says under the headline of a train missing from the feed.
const MISSING_NOTE: &str = "It isn't in the MTA's data, but may come back.";

/// What a warning starts with.
const WARNING: &str = "⚠ ";

/// How long after a time has come the train counts as late for it, and the view says so.
/// Until then it's just `due`: the feeds' times are often that far off.
const LATE: SignedDuration = SignedDuration::from_mins(1);

/// The narrowest terminal the view is made for, in columns: on a narrower one, it does what
/// it can.
const NARROWEST: usize = 40;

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
    /// `your stop`; `None` for a trip given by its ID.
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
    /// The next train at the [station](TripView::station) after this one, on the same line
    /// and going the same way, if there's one to say; `None` without a station.
    pub next: Option<&'a NextTrain>,
}

/// The next train due at the rider's station after the one followed, on its line and going
/// its way: what [`TripView`] says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextTrain {
    /// Its trip ID, which `subway follow --trip` takes.
    pub trip_id: String,
    /// Its route, as riders name it.
    pub route: String,
    /// When it's due at the station, as the MTA's data has it.
    pub time: Timestamp,
    /// When it's due there as the view shows it: later than [`time`](NextTrain::time) if it's
    /// late for what it does next, as for the train followed.
    pub due: Timestamp,
    /// How late it is for what it does next, if it is: from a minute on, its minutes are the
    /// least they can be.
    pub overdue: Option<SignedDuration>,
    /// Whether it hasn't left its first stop on time ([`Trip::likely_ghost`]).
    pub likely_ghost: bool,
    /// Whether a train is assigned to its trip, as the feed says ([`Trip::assigned`]): with
    /// `Some(false)`, it may not come.
    pub assigned: Option<bool>,
    /// The command that follows it with the rider's station; `None` if it can't be printed so
    /// that every shell takes it as it is.
    pub command: Option<FollowCommand>,
}

/// The command that follows the [next train](NextTrain) with the rider's station marked:
/// `subway follow 635 --trip 063100_6..S01R`, by the stop ID of the platform it's due at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowCommand {
    /// The command, as typed.
    pub full: String,
    /// What it takes after `subway follow`, for where the command doesn't fit:
    /// `635 --trip 063100_6..S01R`.
    pub short: String,
}

impl NextTrain {
    /// Whether it may not come, as the view would say if it were followed
    /// ([`TripView::doubt`]): its minutes get a `?`.
    fn doubtful(&self) -> bool {
        self.likely_ghost || self.assigned == Some(false)
    }
}

/// The stop at the [station](TripView::station) the train was picked at.
#[derive(Debug, Clone, Copy)]
enum Picked<'a> {
    /// It's still ahead: its place among [`Trip::stops`].
    Ahead(usize, &'a TripStop),
    /// The train has left it: its place among [`Followed::passed`].
    Left(usize, &'a PassedStop),
}

/// `text` with its spaces replaced by no-break spaces, for a number and its unit or a
/// time of day, which [`together`] then keeps on one line.
fn whole(text: &str) -> String {
    text.replace(' ', "\u{a0}")
}

/// `part` after the headline's first words, set off with a dot; nothing for `None`.
fn then(part: Option<String>) -> String {
    part.map_or_else(String::new, |part| format!(" · {part}"))
}

/// The time of day `time`, kept on one line.
fn at(time: Timestamp) -> String {
    whole(&time_of_day(time))
}

impl TripView<'_> {
    /// The view laid out for a terminal `width` columns wide, as lines to print in
    /// order.
    ///
    /// No line is wider than `width`. Down to 40 columns, nothing that matters is lost:
    /// long names are cut with `…`, but never the minutes, `your stop` or the train. On
    /// a narrower terminal, lines are cut wherever they end.
    #[must_use]
    pub fn draw(&self, width: usize) -> Vec<Text> {
        let mut lines = self.header(width);
        lines.extend(self.first_lines(width));
        if self.followed.status == Status::Missing {
            let note = Text::styled(MISSING_NOTE, Style::new().dimmed());
            lines.extend(wrap(&note, width, None));
        } else if let Some(doubt) = self.doubt() {
            lines.extend(warn(doubt, width));
        }
        if let Some(elsewhere) = self.elsewhere() {
            lines.extend(warn(&elsewhere, width));
        }
        if let Some(platform) = self.other_platform() {
            let text = together(&platform, yellow());
            lines.extend(wrap_hanging(
                &Text::styled(WARNING, yellow()),
                &text,
                width,
                None,
            ));
        }
        let alerts = self.alerts.map_or_else(Vec::new, |alerts| {
            alerts_block(alerts, self.now, self.hint, width)
        });
        lines.push(Text::new());
        lines.extend(self.track().draw(width));
        let under = self.under_track(width);
        if !under.is_empty() {
            lines.push(Text::new());
            lines.extend(under);
        }
        for block in [
            self.data_warnings()
                .iter()
                .flat_map(|text| warn(text, width))
                .collect(),
            alerts,
        ] {
            if !block.is_empty() {
                lines.push(Text::new());
                lines.extend(block);
            }
        }
        for line in &mut lines {
            line.truncate(width);
        }
        lines
    }

    /// The trip, as last seen.
    fn trip(&self) -> &Trip {
        &self.followed.trip
    }

    /// Whether the trip is in the latest feed: its times are up to date then, and count
    /// down to something.
    fn running(&self) -> bool {
        self.followed.status == Status::Running
    }

    /// Whether the train may not come, while its times count down.
    fn doubtful(&self) -> bool {
        self.running() && self.doubt().is_some()
    }

    /// Whether the train hasn't left its trip's first stop, or hadn't when last seen. Every
    /// part of the view that depends on it asks here, by way of its [place](Self::place).
    fn not_started(&self) -> bool {
        self.trip().not_started()
    }

    /// Whether no train is assigned to the trip ([`Trip::assigned`]), or was when last seen:
    /// there's only the schedule's plan of one, and nothing here may read as if a train
    /// were somewhere.
    fn no_train(&self) -> bool {
        self.trip().assigned == Some(false)
    }

    /// Whether the trip is over without a train ever having been assigned to it: its schedule
    /// has run out, and it made none of its stops.
    fn never_ran(&self) -> bool {
        self.followed.status == Status::Ended && self.no_train()
    }

    /// Where the train is, or was when last seen. Without one, the trip is at its first stop
    /// or nowhere known: a feed can play a schedule through a position too.
    fn place(&self) -> Place {
        match self.trip().position {
            _ if self.not_started() => Place::Waiting,
            _ if self.no_train() => Place::Unknown,
            Some(Position::NotStarted) => Place::Waiting,
            Some(Position::AtStop) => Place::Stopped,
            Some(Position::OnTheWay) => Place::OnTheWay,
            None => Place::Unknown,
        }
    }

    /// Whether the train was sent another way, or past the rider's station, and won't stop
    /// there any more ([`Followed::skips`]), so there's nothing left to follow it for.
    #[must_use]
    pub fn rerouted(&self) -> bool {
        self.station
            .is_some_and(|station| self.followed.skips(station))
    }

    /// The warning that the train is going somewhere else than its trip normally does
    /// ([`Followed::rerouted_from`]). It says no more than that, as the train may only end
    /// sooner, or on its line's other branch. Nothing once the trip is over, or [is for the
    /// rider](Self::rerouted), or if where it's going isn't known.
    fn elsewhere(&self) -> Option<String> {
        let from = self.followed.rerouted_from?;
        let to = self.trip().headsign;
        (!self.followed.is_over() && !self.rerouted() && to != headsigns::UNKNOWN)
            .then(|| format!("Goes to {to} this time, not {from}"))
    }

    /// The warning that the train stops at another platform of the rider's station than its line
    /// normally does, named by the lines there, as a rider waiting at the usual one would miss
    /// it: it's on another level, or down a corridor. Each one's lines are kept on one line, and
    /// they're letters, as so many badges would take two lines more.
    ///
    /// Normally is in the daytime, as in the station data. On a recorded night, the N
    /// and the Q stopped at the R and W's platform at Canal St, where their own is another.
    fn other_platform(&self) -> Option<String> {
        let platforms = &self.station?.platforms;
        let Some(Picked::Ahead(_, stop)) = self.picked() else {
            return None;
        };
        let route = &self.trip().route;
        let usual = platforms
            .iter()
            .find(|usual| usual.routes.contains(route))?;
        let here = platforms
            .iter()
            .find(|here| here.stop_id == stop.platform() && !here.routes.contains(route))?;
        let lines = |platform: &Platform| -> String { whole(&platform.routes.join(" ")) };
        (!self.followed.is_over()).then(|| {
            format!(
                "At {} it stops on the {} platform, not the {} one",
                stop.name,
                lines(here),
                lines(usual)
            )
        })
    }

    /// The name of the trip's last stop, if the feed has no time for it
    /// ([`Followed::untimed_end`]): it's on the track, under those that have one, without
    /// minutes.
    fn untimed_end(&self) -> Option<&'static str> {
        self.followed.untimed_end().map(|(_, name)| name)
    }

    /// The name of the last stop on the track, if that's the trip's last: the last one listed,
    /// if [the trip ends there](Followed::ends_listed), or the one [without a
    /// time](TripView::untimed_end).
    fn end(&self) -> Option<&'static str> {
        let listed = self.trip().stops.last();
        let listed = listed.filter(|_| self.followed.ends_listed());
        listed.map(|stop| stop.name).or_else(|| self.untimed_end())
    }

    /// The stop at the station picked at: the first of those ahead of the train, or if
    /// there's none, the last of those it has left. `None` without a station, or if the
    /// trip doesn't stop there, as when it's rerouted.
    fn picked(&self) -> Option<Picked<'_>> {
        let station = self.station?;
        let stops = self.trip().stops.iter().enumerate();
        let ahead = stops.map(|(index, stop)| Picked::Ahead(index, stop));
        let left = self.followed.passed.iter().enumerate().rev();
        let left = left.map(|(index, stop)| Picked::Left(index, stop));
        ahead.chain(left).find(|picked| match picked {
            Picked::Ahead(_, stop) => self.at_station(stop),
            Picked::Left(_, stop) => station.has_stop(stop.platform()),
        })
    }

    /// The name of the rider's stop when the trip no longer lists it: what `station` is called
    /// where the train's route stops ([`Complex::name_for`]).
    fn name_of<'a>(&self, station: &'a Complex) -> &'a str {
        station.name_for(&[&self.trip().route])
    }

    /// The [headline](TripView::headline), laid out.
    ///
    /// It has one line where it always fits on one, and otherwise two, whatever it says,
    /// so that the track under it doesn't move as a train gets to the next stop and the
    /// headline gets shorter or longer. On two lines, the second is where the train is, the
    /// name of the stop that a [rerouted](Self::rerouted) one won't make, or when the [next
    /// train](TripView::next) is due. If the
    /// first has said it all, it's there [in other words](Self::again), as a blank one would
    /// make two above the track, which look like a mistake. In the few cases that don't fit,
    /// with a long name in 40 columns, it breaks where it must, and the end of the second line
    /// is cut: that's the name of the train's next stop, which is on the track. The next train
    /// is never cut: the first line is, then.
    fn first_lines(&self, width: usize) -> Vec<Text> {
        let (mark, bold, plain) = match self.followed.status {
            Status::Missing | Status::Lost => (WARNING, yellow().bold(), yellow()),
            Status::Running if self.rerouted() => (WARNING, yellow().bold(), yellow()),
            Status::Running | Status::Ended => ("", Style::new().bold(), Style::new()),
        };
        let mark = Text::styled(mark, bold);
        let room = width.saturating_sub(mark.width());
        // A headline with the next train that's longer than counted, as once the trip is over or
        // the train is lost, puts the next train on its own line rather than break it anywhere.
        let next_fits = self.next_in_headline().is_none() || {
            let (first, rest) = self.headline(false);
            display_width(&first) + display_width(&rest) <= room
        };
        let one_line = self.longest_headline() <= room && next_fits;
        let mut wrapped = Vec::new();
        for short in [false, true] {
            let (first, rest) = self.headline(short);
            let (rest, between, place) = if one_line {
                (rest.as_str(), "", "")
            } else {
                self.on_two_lines(&rest)
            };
            let mut line = together(&first, bold);
            line.append(together(rest, plain));
            let place = together(place, plain);
            if line.width() <= room && place.width() <= room {
                wrapped = wrap_hanging(&mark, &line, width, None);
                if !place.is_empty() {
                    let indent = Text::from(" ".repeat(mark.width()));
                    wrapped.extend(wrap_hanging(&indent, &place, width, None));
                }
                break;
            }
            if short && !place.is_empty() && self.next_in_headline().is_some() {
                // The next train is whole on its line, and what this one did is cut if it
                // must be: the track has that too.
                wrapped = wrap_hanging(&mark, &line, width, Some(1));
                let indent = Text::from(" ".repeat(mark.width()));
                wrapped.extend(wrap_hanging(&indent, &place, width, None));
            } else if short {
                if !place.is_empty() {
                    line.push(between, plain);
                    line.append(place);
                }
                let cut = self.running() && !one_line && width >= NARROWEST;
                wrapped = wrap_hanging(&mark, &line, width, cut.then_some(2));
            }
        }
        if !one_line && wrapped.len() < 2 {
            let again = self.again().map(Text::from);
            wrapped.push(
                again
                    .filter(|again| again.width() <= room)
                    .unwrap_or_default(),
            );
        }
        wrapped
    }

    /// `rest` of the [headline](TripView::headline), after its first words, on two lines: what's
    /// on the first of them, what's between the two on one line, and what's on the second.
    fn on_two_lines<'r>(&self, rest: &'r str) -> (&'r str, &'static str, &'r str) {
        // The next train is on a line of its own, whatever comes before it.
        if self.next_in_headline().is_some()
            && let Some((line, next)) = rest.rsplit_once(" · ")
        {
            return (line, " · ", next);
        }
        let between = if self.rerouted() { " at " } else { " · " };
        match rest.split_once(between) {
            Some((line, stop)) if self.rerouted() => (&rest[..line.len() + " at".len()], " ", stop),
            Some((line, place)) => (line, between, place),
            None => (rest, "", ""),
        }
    }

    /// What's under a headline that takes one line of two, as `At Astor Pl now`: the same,
    /// from where the rider is, or without a station, the last stop the train has left. `None`
    /// if there's nothing to say.
    fn again(&self) -> Option<String> {
        let left = self.followed.passed.last();
        match (self.picked(), self.place()) {
            (Some(Picked::Ahead(0, _)), Place::Waiting) => Some("your stop is its first".into()),
            (Some(Picked::Ahead(0, _)), Place::Stopped) => Some("the train is at your stop".into()),
            (Some(Picked::Ahead(0, _)), _) => Some(self.next_is_yours(false)),
            (None, _) => left.map(|stop| format!("left {}", stop.name)),
            _ => None,
        }
    }

    /// How wide the longest [headline](TripView::headline) this train is likely to get is, in
    /// short: that it has left the rider's stop, and that its next is the one with the
    /// longest name, or without a station, when it's due at that one and at its last; or
    /// what's said while it's at its first stop, which has the train's times but not that
    /// name. It counts all the trip's stops, and whether the train has left its first or not,
    /// so it's the same from one refresh to the next. With a station, it counts what's said once
    /// the train has left, with a [next train](TripView::next) that may not come, the longest:
    /// `left 14 St-Union Sq 10 min ago · next 6 there, maybe in 10+ min`, whether there's a next
    /// train now or not, as one can come and go from the data, and be sure or not.
    fn longest_headline(&self) -> usize {
        let left = self.followed.passed.iter().map(|stop| stop.name);
        let ahead = self.trip().stops.iter().map(|stop| stop.name);
        let names = left.chain(ahead).chain(self.untimed_end());
        let station = self.station.map(|station| self.name_of(station));
        let picked = self.picked().map(|picked| match picked {
            Picked::Ahead(_, stop) => stop.name,
            Picked::Left(_, stop) => stop.name,
        });
        let other = names.filter(|&name| Some(name) != picked);
        let longest = other.map(display_width).max().unwrap_or(0);
        let maybe = if self.doubtful() { "Maybe " } else { "" };
        let (moving, waiting) = match picked.or(station) {
            Some(station) => {
                let due = if self.place() == Place::Unknown {
                    "due at "
                } else {
                    ""
                };
                (
                    format!("{maybe}left {station} 10 min ago · next {due}"),
                    format!("{maybe}10 min to {station} · leaves its first stop in 10 min"),
                )
            }
            None => (
                format!("Next stop , {maybe}in 10 min · last stop, {maybe}in 100 min"),
                format!("Was due to leave at 10:00 PM · last stop, {maybe}in 100+ min"),
            ),
        };
        let next = picked.or(station).map_or(0, |station| {
            let route = &self.trip().route;
            let left =
                format!("{maybe}left {station} 10 min ago · next {route} there, maybe in 10+ min");
            display_width(&left)
        });
        (display_width(&moving) + longest)
            .max(display_width(&waiting))
            .max(next)
    }

    /// The first line under the header, as the part that matters most, to be in bold, and
    /// the rest: how long until the train is at the station it was picked at, or that
    /// it's there or has left, and where it is now; without a station, its next stop and
    /// its last. Of a train no longer in the feed, that it isn't, and what was known; of one
    /// [rerouted](Self::rerouted), that it won't stop there. In `short`, with less about where
    /// it is.
    fn headline(&self, short: bool) -> (String, String) {
        if let Some(next) = self.next_in_headline() {
            return self.next_headline(next, short);
        }
        match self.followed.status {
            Status::Running if let Some(station) = self.station.filter(|_| self.rerouted()) => {
                let name = self.name_of(station);
                (
                    "Rerouted".to_owned(),
                    format!(" · this train won't stop at {name}"),
                )
            }
            Status::Running => self.running_headline(short),
            Status::Missing => (
                format!(
                    "Lost track of this {} {}",
                    if self.no_train() { "trip" } else { "train" },
                    self.ago(self.followed.seen_at)
                ),
                then(self.last_known(short)),
            ),
            Status::Lost => (
                "Don't count on this train".to_owned(),
                if short {
                    format!(" · not reported since {}", at(self.followed.seen_at))
                } else {
                    format!(
                        " · the MTA stopped reporting it at {}",
                        at(self.followed.seen_at)
                    )
                },
            ),
            Status::Ended if self.never_ran() => (
                "This trip is over".to_owned(),
                " · no train was assigned to it".to_owned(),
            ),
            // The feed drops a trip about when it's due at its last stop, so that's all
            // that's known, not that it got there.
            Status::Ended if let (None, Some(end)) = (self.over_before(), self.untimed_end()) => (
                "This train's trip is over".to_owned(),
                format!(" · its last stop was {end}"),
            ),
            Status::Ended => (
                "This train's trip is over".to_owned(),
                then(self.over_before().or(self.trip().stops.last()).map(|stop| {
                    let at = at(stop.time);
                    // The track says which is the last stop too.
                    let its = if short || self.over_before().is_some() || self.end().is_none() {
                        ""
                    } else {
                        ", its last stop,"
                    };
                    format!("it was due at {}{its} at {at}", stop.name)
                })),
            ),
        }
    }

    /// The [headline](TripView::headline) of a train in the feed.
    fn running_headline(&self, short: bool) -> (String, String) {
        match (self.picked(), self.station) {
            (Some(Picked::Ahead(0, stop)), _) if self.place().at_stop() => {
                self.at_next(stop, short)
            }
            (Some(Picked::Ahead(index, stop)), _) => self.ahead_headline(index, stop, short),
            (Some(Picked::Left(_, stop)), _) => {
                let left = if self.doubtful() {
                    "Maybe left"
                } else {
                    "Left"
                };
                let late = if short { None } else { self.lateness(false) };
                let position = then(late.or_else(|| self.position(true)));
                match stop.left_at {
                    // The track says when, beside the stop.
                    Some(time) if short => {
                        (format!("{left} {} {}", stop.name, self.ago(time)), position)
                    }
                    Some(time) => (
                        format!("{left} {} {}", stop.name, self.ago(time)),
                        format!(", at {}{position}", at(time)),
                    ),
                    None => (format!("{left} {}", stop.name), position),
                }
            }
            (None, Some(station)) => {
                let due = if self.followed.is_untimed_at(station) {
                    "No time yet for"
                } else {
                    "No longer due at"
                };
                (
                    format!("{due} {}", self.name_of(station)),
                    then(self.position(true)),
                )
            }
            (None, None) => self.trip_headline(short),
        }
    }

    /// The [headline](TripView::headline) of a train on its way to the rider's stop, `stop`,
    /// its place among the stops ahead `index`: when it's there, and where the train is, or
    /// that it's late, and for what.
    fn ahead_headline(&self, index: usize, stop: &TripStop, short: bool) -> (String, String) {
        let next = index == self.coming();
        let (first, rest) = self.ahead_first(index, stop);
        let position = match index {
            // Without a train, nothing is on its way there, late or not.
            _ if self.no_train()
                && self.countdown(index).is_none()
                && self.is_due(stop)
                && (!next || self.is_late(stop)) =>
            {
                Some(NO_TRAIN_YET.to_owned())
            }
            // A train that's due there and on its way there needs no more said, and nor
            // does one that's late, where there's no room for it: the track has the rest.
            _ if next && self.is_due(stop) && short => None,
            0 if self.is_due(stop) && !self.is_late(stop) => None,
            0 => Some(self.next_is_yours(short)),
            _ if next => self.position(short),
            _ => self.lateness(short).or_else(|| self.position(short)),
        };
        (first, rest + &then(position))
    }

    /// What the [headline](TripView::headline) of a train on its way to the rider's stop,
    /// `stop`, its place among the stops ahead `index`, says first: when it's there, as the
    /// part to be in bold and the rest.
    fn ahead_first(&self, index: usize, stop: &TripStop) -> (String, String) {
        let next = index == self.coming();
        let to = format!(" to {}", stop.name);
        let there = format!(" at {}", stop.name);
        match (self.countdown(index), self.doubtful()) {
            (Some(minutes), false) => (minutes, to),
            (Some(minutes), true) => (format!("Maybe {minutes}"), to),
            // It's late there, or has another stop to make or to leave first, so it can't
            // be there.
            (None, _) if !next || self.is_late(stop) => {
                let at = at(stop.time);
                (format!("Was due at {} at {at}", stop.name), String::new())
            }
            (None, false) => ("Due now".to_owned(), there),
            (None, true) => ("Maybe due now".to_owned(), there),
        }
    }

    /// The [headline](TripView::headline) once it's about the `next` train, as this one has
    /// left the rider's stop, may not come or won't stop there: what this one did, or when it
    /// may come, in a few words, then when the next one is due there. Where the first words
    /// don't name the station, the next one is due `at your stop`. In `short`, without how
    /// long ago this one left.
    fn next_headline(&self, next: &NextTrain, short: bool) -> (String, String) {
        let name = self.station.map_or("", |station| self.name_of(station));
        let (first, rest, named) = match self.followed.status {
            Status::Running if self.rerouted() && short => {
                (format!("Won't stop at {name}"), String::new(), true)
            }
            Status::Running if self.rerouted() => (
                "Rerouted".to_owned(),
                format!(" · won't stop at {name}"),
                true,
            ),
            Status::Running => match self.picked() {
                Some(Picked::Left(_, stop)) => {
                    let left = if self.doubtful() {
                        "Maybe left"
                    } else {
                        "Left"
                    };
                    let ago = stop.left_at.filter(|_| !short);
                    let ago = ago.map_or_else(String::new, |time| format!(" {}", self.ago(time)));
                    (format!("{left} {}{ago}", stop.name), String::new(), true)
                }
                Some(Picked::Ahead(0, stop)) if self.place().at_stop() => {
                    let (first, rest) = self.at_next(stop, short);
                    (first, rest, true)
                }
                Some(Picked::Ahead(index, stop)) => {
                    let (first, rest) = self.ahead_first(index, stop);
                    (first, rest, true)
                }
                None => {
                    let due = if self
                        .station
                        .is_some_and(|station| self.followed.is_untimed_at(station))
                    {
                        "No time yet for"
                    } else {
                        "No longer due at"
                    };
                    (format!("{due} {name}"), String::new(), true)
                }
            },
            Status::Missing => {
                let what = if self.no_train() { "trip" } else { "train" };
                let ago = self.ago(self.followed.seen_at);
                (
                    format!("Lost track of this {what} {ago}"),
                    String::new(),
                    false,
                )
            }
            Status::Lost => ("Don't count on this train".to_owned(), String::new(), false),
            Status::Ended if self.never_ran() => {
                ("This trip is over".to_owned(), String::new(), false)
            }
            Status::Ended => ("This train's trip is over".to_owned(), String::new(), false),
        };
        let place = if named { "there" } else { "at your stop" };
        (
            first,
            format!("{rest} · {}", self.next_words(next, "next", place)),
        )
    }

    /// When the `next` train is due at the rider's stop, after `word`, its line and `place`:
    /// `next 6 there in 5 min`; `in 5+ min` if it's late, so at least that; `due there now` once
    /// its time has come. One that may not come is `maybe` so, in words, as the headline says of
    /// the train followed: `next 6 there, maybe in 5 min`.
    fn next_words(&self, next: &NextTrain, word: &str, place: &str) -> String {
        let route = &next.route;
        let maybe = if next.doubtful() { ", maybe" } else { "" };
        if next.due <= self.now {
            return if maybe.is_empty() {
                format!("{word} {route} due {place} now")
            } else {
                format!("{word} {route} {place}{maybe} due now")
            };
        }
        let minutes = self.minutes_to(next.due);
        let least = minutes > 0 && next.overdue.is_some_and(|late| late >= LATE);
        let least = if least { "+" } else { "" };
        let minutes = match minutes {
            0 => "<1".to_owned(),
            minutes => minutes.to_string(),
        };
        format!("{word} {route} {place}{maybe} in\u{a0}{minutes}{least}\u{a0}min")
    }

    /// Whether the train is still the answer for the rider: it's in the feed, still to make
    /// their stop, and nothing says that it may not come or won't stop there. Then the [next
    /// train](TripView::next) is the first one due after it, in a quiet line under the track;
    /// otherwise, it's the first one due from now, in the headline.
    #[must_use]
    pub fn is_coming(&self) -> bool {
        self.running()
            && matches!(self.picked(), Some(Picked::Ahead(..)))
            && !self.doubtful()
            && !self.rerouted()
    }

    /// When the train is due at the rider's stop, as the view shows it, if it's still to make
    /// it: later than the MTA's data says if it's late for what it does next.
    #[must_use]
    pub fn due_at_station(&self) -> Option<Timestamp> {
        match self.picked()? {
            Picked::Ahead(index, _) => self.time(index),
            Picked::Left(..) => None,
        }
    }

    /// The [next train](TripView::next), if the headline says when it's due: if this one
    /// isn't [coming](Self::is_coming).
    fn next_in_headline(&self) -> Option<&NextTrain> {
        self.next
            .filter(|_| self.station.is_some() && !self.is_coming())
    }

    /// The lines under the track, dim: while the train is [coming](Self::is_coming), when the
    /// [next one](TripView::next) is due at the rider's stop, `Next 6 at your stop in 7 min`;
    /// once that's in the headline, the command that follows it, after what it's for, on the
    /// same line where that fits in `width` columns, or else on the line above. Where the
    /// command doesn't fit, what it takes after `subway follow`, `635 --trip 063100_6..S01R`;
    /// nothing if even that doesn't fit, as a command cut short would follow nothing, or worse;
    /// nor if it can't be printed ([`NextTrain::command`]).
    fn under_track(&self, width: usize) -> Vec<Text> {
        let Some(next) = self.next.filter(|_| self.station.is_some()) else {
            return Vec::new();
        };
        let dim = Style::new().dimmed();
        if self.is_coming() {
            let words = self.next_words(next, "Next", "at your stop");
            return vec![together(&words, dim)];
        }
        let Some(command) = &next.command else {
            return Vec::new();
        };
        let label = "To follow the next one:";
        let fits = |line: &str| display_width(line) <= width;
        let one_line = format!("{label} {}", command.full);
        let lines: Vec<&str> = if fits(&one_line) {
            vec![&one_line]
        } else if let Some(line) = [command.full.as_str(), command.short.as_str()]
            .into_iter()
            .find(|line| fits(line))
        {
            if fits(label) {
                vec![label, line]
            } else {
                vec![line]
            }
        } else {
            Vec::new()
        };
        lines
            .into_iter()
            .map(|line| Text::styled(line, dim))
            .collect()
    }

    /// The [headline](TripView::headline) without a station: about the next stop, then the
    /// last. Each says which stop it is before its time, as "1 min to 68 St" is what the
    /// rider's own stop would get. In `short`, the last stop isn't named, unless it has no
    /// time or [isn't listed](Followed::ends_listed): the header says where the train is going.
    fn trip_headline(&self, short: bool) -> (String, String) {
        let stops = &self.trip().stops;
        let (Some(next), Some(last)) = (stops.first(), stops.last()) else {
            return (
                "No stops ahead".to_owned(),
                " of this train in the MTA's data".to_owned(),
            );
        };
        let listed = self.followed.ends_listed();
        let only = stops.len() == 1 && listed;
        let times = self.times();
        let due = |index: usize, stop: &TripStop| {
            let maybe = if self.doubtful() { "maybe " } else { "" };
            let shown = times.get(index).copied().flatten().is_some();
            match self.countdown(index) {
                Some(minutes) if shown && maybe.is_empty() => format!(" in {minutes}"),
                Some(minutes) if shown => format!(", {maybe}in {minutes}"),
                Some(_) => String::new(),
                None if shown && !self.is_late(stop) => format!(", {maybe}due now"),
                None if short && shown => ", late".to_owned(),
                None if short && index == 0 && !only => String::new(),
                None => format!(", was due at {}", at(stop.time)),
            }
        };
        let last_due = due(stops.len() - 1, last);
        let end = match self.trip().headsign {
            _ if listed && short => format!(" · last stop{last_due}"),
            _ if listed => format!(" · last stop {}{last_due}", last.name),
            headsigns::UNKNOWN => String::new(),
            name => format!(" · last stop {name}"),
        };
        if self.place().at_stop() {
            let (first, from) = self.at_next(next, short);
            let end = if only {
                " · its last stop".to_owned()
            } else if self.is_running_late() && self.place() == Place::Stopped {
                // Why the time after it is a least one.
                format!(", late leaving{end}")
            } else {
                end
            };
            (first, from + &end)
        } else if only {
            (format!("Last stop {}{last_due}", last.name), String::new())
        } else {
            (format!("Next stop {}{}", next.name, due(0, next)), end)
        }
    }

    /// What the headline says of `stop`, the next, when the train is at it. At the trip's
    /// first stop, that's when it leaves: a rider there is waiting for that, and the train
    /// may not even be there yet. In `short`, a stop that isn't the rider's isn't named: the
    /// track says which it is.
    fn at_next(&self, stop: &TripStop, short: bool) -> (String, String) {
        if self.place() != Place::Waiting {
            let now = if self.station.is_some() { " now" } else { "" };
            return (format!("At {}{now}", stop.name), String::new());
        }
        let first = match (self.countdown(0), self.doubtful()) {
            (Some(minutes), false) => format!("Leaves in {minutes}"),
            (Some(minutes), true) => format!("Maybe leaves in {minutes}"),
            (None, false) if !self.is_late(stop) => "Due to leave now".to_owned(),
            // For a train that may not come, the warning under it says why.
            (None, _) => format!("Was due to leave at {}", at(stop.time)),
        };
        let from = if short && self.station.is_none() {
            String::new()
        } else {
            format!(" from {}", stop.name)
        };
        (first, from)
    }

    /// Where a train is whose next stop is the rider's, which the headline has just named:
    /// `left Canal St`, or if that stop isn't known or in `short`, `your stop is next`.
    fn next_is_yours(&self, short: bool) -> String {
        match (self.place(), self.followed.passed.last()) {
            (Place::OnTheWay, Some(left)) if !short => format!("left {}", left.name),
            _ => "your stop is next".to_owned(),
        }
    }

    /// What a train that's [late](Self::is_running_late) hasn't done yet, which is why the
    /// minutes are at least so many: `late leaving Canal St`, or on its way, `late reaching
    /// Spring St`. In `short`, `late leaving` and `late to Spring St`. `None` if it isn't, or
    /// there's no train to be late. Nor of a Staten Island Railway train with only its last
    /// stop to go: when it's due there may be worked out ([`Trip::stops`]), and the feed can
    /// keep its trip for half an hour after that.
    fn lateness(&self, short: bool) -> Option<String> {
        let trip = self.trip();
        let next = trip.stops.first()?.name;
        let unsure = trip.route == STATEN_ISLAND_RAILWAY && trip.stops.len() == 1;
        (self.is_running_late() && !self.no_train() && !unsure).then(|| {
            match (self.place().at_stop(), short) {
                (true, false) => format!("late leaving {next}"),
                (true, true) => "late leaving".to_owned(),
                (false, false) => format!("late reaching {next}"),
                (false, true) => format!("late to {next}"),
            }
        })
    }

    /// Where the train is, in words, as reported: `at Canal St`, `left Canal St, next
    /// Spring St`, or `next Spring St` if the stop it left isn't known or in `short`; `next
    /// due at Spring St` if its position isn't reported. At its trip's first stop, `leaves
    /// Canal St in 2 min`, or `waiting to leave Canal St` once that's past. Without a train,
    /// where the trip is `scheduled`, or `was due to leave`. `None` if it has no stops
    /// ahead.
    fn position(&self, short: bool) -> Option<String> {
        let first = self.trip().stops.first()?;
        let next = first.name;
        let left = self.followed.passed.last().filter(|_| !short);
        Some(match (self.place(), left) {
            (Place::Waiting, _) => {
                let origin = if short { "its first stop" } else { next };
                // It can't reach the rider's stop before it leaves, whatever its times say.
                let sooner = matches!(self.picked(), Some(Picked::Ahead(_, stop))
                    if stop.time < first.time);
                match (self.countdown(0), self.no_train()) {
                    (Some(minutes), false) if !sooner => format!("leaves {origin} in {minutes}"),
                    (_, false) => format!("waiting to leave {origin}"),
                    (Some(minutes), true) if !sooner && short => {
                        format!("scheduled to leave in {minutes}")
                    }
                    (Some(minutes), true) if !sooner => {
                        format!("scheduled to leave {origin} in {minutes}")
                    }
                    (Some(_), true) => format!("scheduled to leave {origin}"),
                    (None, true) => format!("was due to leave {origin}"),
                }
            }
            (Place::Stopped | Place::Over, _) => format!("at {next}"),
            (Place::OnTheWay, Some(left)) => format!("left {}, next {next}", left.name),
            (Place::OnTheWay, None) => format!("next {next}"),
            // A schedule can go on past its stops without a train.
            (Place::Unknown, _) if self.no_train() && self.is_late(first) => {
                NO_TRAIN_YET.to_owned()
            }
            (Place::Unknown, _) if self.no_train() => format!("next scheduled at {next}"),
            (Place::Unknown | Place::Nowhere, _) => format!("next due at {next}"),
        })
    }

    /// What was known of a train missing from the feed that matters most to the rider:
    /// when it was expected at their stop, or that it was there or had left; without one,
    /// where it was. In `short`, with less of either.
    fn last_known(&self, short: bool) -> Option<String> {
        let name = |stop| if short { "your stop" } else { stop };
        match (self.picked(), self.station) {
            (Some(Picked::Ahead(0, _)), _) if self.place().at_stop() => self.last_seen(short),
            (Some(Picked::Ahead(_, stop)), _) => Some(format!(
                "{} at {} at {}",
                self.expected(stop),
                name(stop.name),
                at(stop.time)
            )),
            (Some(Picked::Left(_, stop)), _) => {
                let time = stop
                    .left_at
                    .map_or_else(String::new, |time| format!(" at {}", at(time)));
                Some(format!("it left {}{time}", name(stop.name)))
            }
            (None, Some(station)) => {
                let due = if self.followed.is_untimed_at(station) {
                    "still going to"
                } else {
                    "no longer due at"
                };
                Some(format!("it was {due} {}", self.name_of(station)))
            }
            (None, None) => self.last_seen(short),
        }
    }

    /// Where a train missing from the feed was, as it last reported: `last seen at Canal
    /// St`. `None` if it had no stops ahead. In `short`, without the stop it had left.
    fn last_seen(&self, short: bool) -> Option<String> {
        let next = self.trip().stops.first()?.name;
        let left = self.followed.passed.last().filter(|_| !short);
        Some(match (self.place(), left) {
            (Place::Waiting, _) if self.no_train() => format!("it was scheduled to leave {next}"),
            (Place::Waiting, _) => format!("last seen waiting to leave {next}"),
            (Place::Stopped | Place::Over, _) => format!("last seen at {next}"),
            (Place::OnTheWay, Some(left)) => {
                format!("last seen between {} and {next}", left.name)
            }
            (Place::OnTheWay, None) => format!("last seen on its way to {next}"),
            (Place::Unknown | Place::Nowhere, _) => format!("it was next due at {next}"),
        })
    }

    /// `expected`, of a missing train at `stop`, or `was expected` once its time there has
    /// come.
    fn expected(&self, stop: &TripStop) -> &'static str {
        if self.is_due(stop) {
            "was expected"
        } else {
            "expected"
        }
    }

    /// How long ago `time` was, in whole minutes: `15 min ago`, or `just now` under one.
    fn ago(&self, time: Timestamp) -> String {
        match self.now.duration_since(time).as_secs() / 60 {
            ..=0 => "just now".to_owned(),
            minutes => format!("{minutes}\u{a0}min\u{a0}ago"),
        }
    }

    /// The place among [`Trip::stops`] of the stop that's next for the train
    /// ([`Trip::coming`]).
    fn coming(&self) -> usize {
        self.trip().coming()
    }

    /// How long ago the train should have done what it does next, if it hasn't
    /// ([`Trip::overdue`]). `None` once it's not in the feed.
    ///
    /// That it hasn't is known up to when the feed last had it, so when the feeds can't be
    /// reached, or are old, this stops growing: the train may well be moving.
    fn overdue(&self) -> Option<SignedDuration> {
        let known = late_known_until(self.followed.seen_at, self.now);
        self.trip().overdue(known).filter(|_| self.running())
    }

    /// Whether the train is [late](LATE) for what it does next, so that the minutes until
    /// it's at the stops after that are the least they can be.
    fn is_running_late(&self) -> bool {
        self.overdue().is_some_and(|late| late >= LATE)
    }

    /// When the train is due at the stop at `index` of [`Trip::stops`], as shown: later than
    /// the feed says if it's [overdue](Self::overdue) for what it does next ([`Trip::due`]).
    fn time(&self, index: usize) -> Option<Timestamp> {
        self.trip().due(index, self.overdue())
    }

    /// The minutes until the train is due at each of [`Trip::stops`], 0 once it's due;
    /// `None` where there's nothing to say, or what the feed says can't be true.
    ///
    /// - It can be due only at the stop it reaches next: farther on, a time that has
    ///   passed is wrong, as the train isn't there yet. So for a train waiting to leave its
    ///   first, it can't be due anywhere, and without a train, it's soon due nowhere. Nor is
    ///   it under a minute from a stop beyond such a one.
    /// - They can't go down from a stop to a later one, though the feed's sometimes do, and
    ///   it doesn't say which are wrong. The rider's stop always keeps its [time](Self::time),
    ///   as a later one in its place, right or not, could make a rider miss the train.
    ///   Without a rider's stop, or if it has none, the next one does, as what comes first
    ///   is the surest. Going from there both ways, a stop has none if they'd go the wrong
    ///   way from the last that has.
    fn times(&self) -> Vec<Option<i64>> {
        let there = self.place().at_stop();
        let coming = self.coming();
        let picked = match self.picked() {
            Some(Picked::Ahead(index, _)) => index,
            _ => 0,
        };
        let mut wrong = false;
        let mut times: Vec<Option<i64>> = (0..)
            .zip(&self.trip().stops)
            .map(|(index, stop)| {
                let time = self.time(index)?;
                let minutes = self.minutes_to(time);
                let known = if index == 0 && there {
                    false
                } else if time <= self.now
                    && (index != coming || (self.no_train() && self.is_late(stop)))
                {
                    wrong = true;
                    false
                } else {
                    !wrong || minutes > 0 || index == picked
                };
                known.then_some(minutes)
            })
            .collect();
        let known = |&index: &usize| times.get(index).copied().flatten().is_some();
        let Some(from) = iter::once(picked).chain(0..times.len()).find(known) else {
            return times;
        };
        let mut last = times[from];
        for time in &mut times[from..] {
            if *time < last {
                *time = None;
            } else {
                last = *time;
            }
        }
        let mut last = times[from];
        for time in times[..from].iter_mut().rev() {
            if *time > last {
                *time = None;
            } else if time.is_some() {
                last = *time;
            }
        }
        times
    }

    /// Whether the train's time at `stop` has come.
    fn is_due(&self, stop: &TripStop) -> bool {
        stop.time <= self.now
    }

    /// Whether the train is [late](LATE) for its time at `stop`.
    fn is_late(&self, stop: &TripStop) -> bool {
        self.now.duration_since(stop.time) >= LATE
    }

    /// Whole minutes until `time`, rounded down and never below 0.
    fn minutes_to(&self, time: Timestamp) -> i64 {
        (time.duration_since(self.now).as_secs() / 60).max(0)
    }

    /// The minutes until the train is due at the stop at `index` of [`Trip::stops`], whole, or
    /// `<1`; `None` once it's due.
    fn number(&self, index: usize) -> Option<String> {
        let time = self.time(index).filter(|&time| time > self.now)?;
        Some(match self.minutes_to(time) {
            0 => "<1".to_owned(),
            minutes => minutes.to_string(),
        })
    }

    /// Whether the minutes until the stop at `index` are the least they can be, which a `+`
    /// after them says. Under a minute, that would say nothing.
    fn at_least(&self, index: usize) -> bool {
        self.is_running_late()
            && self
                .time(index)
                .is_some_and(|time| self.minutes_to(time) > 0)
    }

    /// The same with the unit, `6 min` or `6+ min`, kept on one line.
    fn countdown(&self, index: usize) -> Option<String> {
        let least = if self.at_least(index) { "+" } else { "" };
        Some(format!("{}{least}\u{a0}min", self.number(index)?))
    }

    /// The train on its track. Once its trip is over, it's at its last stop, where it was
    /// due when it left the feed, with every other behind it: where it was last seen is on
    /// the way there, which isn't where a trip ends. If no train ever ran it, there's none on
    /// the track, and no stop is behind it.
    fn track(&self) -> Track {
        let trip = self.trip();
        let passed = self.followed.passed.len();
        let left = self.followed.passed.iter().map(|stop| Stop {
            name: stop.name,
            minutes: None,
            at_least: false,
        });
        let times = self.times();
        let ahead = trip.stops.iter().zip(times).enumerate();
        let ahead = ahead.map(|(index, (stop, time))| Stop {
            name: stop.name,
            minutes: time
                .filter(|_| self.running())
                .map(|_| self.number(index).unwrap_or_else(|| "due".to_owned())),
            at_least: self.at_least(index),
        });
        let end = self.untimed_end().map(|name| Stop {
            name,
            minutes: None,
            at_least: false,
        });
        let stops: Vec<Stop> = left.chain(ahead).chain(end).collect();
        let last = stops.len().checked_sub(1);
        let (next, place) = match last {
            _ if self.never_ran() => (passed, Place::Nowhere),
            Some(last) if self.followed.status == Status::Ended => (last, Place::Over),
            _ => (passed, self.place()),
        };
        let picked = self.picked().map(|picked| match picked {
            Picked::Ahead(index, _) => passed + index,
            Picked::Left(index, _) => index,
        });
        let picked = picked.or_else(|| {
            let (stop_id, _) = self.followed.untimed_end()?;
            let here = self.station?.has_stop(platform(stop_id));
            here.then(|| stops.len() - 1)
        });
        Track {
            badge: badge(&trip.route, trip.express),
            line: line_style(&trip.route),
            stops,
            next,
            end: last.filter(|_| self.end().is_some()),
            started_earlier: self.followed.started_earlier,
            place,
            seen: if self.no_train() {
                Seen::Never
            } else if self.running() {
                Seen::Now
            } else {
                Seen::Before
            },
            doubtful: self.doubtful(),
            picked,
            note: self.note(),
            all_stops: self.all_stops,
        }
    }

    /// The rider's stop, if the trip is over and the train wasn't seen there or to leave it, as
    /// when its last stops went from the feed at once. All that's known is when it was due
    /// there. `None` if it's the trip's last, where a trip that's over ends anyway.
    fn over_before(&self) -> Option<&TripStop> {
        match self.picked()? {
            Picked::Ahead(index, stop) if self.over_beyond(index) && !self.was_at(index) => {
                Some(stop)
            }
            _ => None,
        }
    }

    /// Whether the trip is over, and ended further on than the stop at `index` of
    /// [`Trip::stops`].
    fn over_beyond(&self, index: usize) -> bool {
        self.followed.status == Status::Ended
            && (index + 1 < self.trip().stops.len() || !self.followed.ends_listed())
    }

    /// Whether the train was at the stop at `index` of [`Trip::stops`] when it was last seen.
    fn was_at(&self, index: usize) -> bool {
        index == 0 && self.place() == Place::Stopped
    }

    /// What to say of the rider's stop on the track, beside that it's theirs: that the
    /// train has `left` it, and when, if that's known, as it has if it was last seen there and
    /// its trip is over; when a missing train was expected
    /// there, unless it was there already; or when a train was due there that's still stops
    /// away, or none is assigned to the trip, or its trip is over with nobody having seen it
    /// leave.
    fn note(&self) -> Option<String> {
        match self.picked()? {
            Picked::Left(_, stop) => Some(match stop.left_at {
                Some(time) => format!("left {}", time_of_day(time)),
                None => "left".to_owned(),
            }),
            Picked::Ahead(index, stop)
                if self.followed.status == Status::Missing
                    && !(index == 0 && self.place().at_stop()) =>
            {
                Some(format!(
                    "{} {}",
                    self.expected(stop),
                    time_of_day(stop.time)
                ))
            }
            Picked::Ahead(index, _) if self.over_beyond(index) && self.was_at(index) => {
                Some("left".to_owned())
            }
            Picked::Ahead(index, stop)
                if self.over_before().is_some()
                    || self.never_ran()
                    || (self.running()
                        && !(index == 0 && self.place().at_stop())
                        && self.number(index).is_none()
                        && self.times().get(index) == Some(&None)) =>
            {
                Some(format!("was due {}", time_of_day(stop.time)))
            }
            Picked::Ahead(..) => None,
        }
    }

    /// The route's badge and where the train is going, in bold, with `updated HH:MM:SS` (dim,
    /// New York time) on the right, or if they don't fit beside each other, only the time. If
    /// that doesn't either, where it's going is under the badge, so that its name stays whole.
    fn header(&self, width: usize) -> Vec<Text> {
        let trip = self.trip();
        let badge = badge(&trip.route, trip.express);
        let indent = badge.width() + 2;
        let going = Text::styled(trip.headsign, Style::new().bold());
        let time = clock(self.now);
        let updated = format!("updated {time}");
        let stamp = [&updated, &time]
            .into_iter()
            .find(|stamp| indent + going.width() + 1 + stamp.len() <= width);
        let mut first = Text::from(badge);
        if stamp.is_some() {
            first.push("  ", Style::new());
            first.append(going.clone());
        }
        let right = stamp.unwrap_or(&updated);
        first.pad_to(width.saturating_sub(right.len()).max(first.width() + 1));
        first.push(right, Style::new().dimmed());
        let mut lines = vec![first];
        if stamp.is_none() {
            let indent = Text::from(" ".repeat(indent));
            lines.extend(wrap_hanging(&indent, &going, width, None));
        }
        lines
    }

    /// The warnings about the data: that it's old, then that no feed could be reached on
    /// this refresh, in watch mode, then each source that couldn't be loaded, as under a
    /// board.
    fn data_warnings(&self) -> Vec<String> {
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
        stale.into_iter().chain(retrying).chain(failed).collect()
    }

    /// Why the train may not come, if it may not, while it's followed: it hasn't left
    /// its first stop on time ([`Trip::likely_ghost`]), as the board marks with `?`, or
    /// else no train is assigned to its trip yet ([`Trip::assigned`]), which the feeds
    /// say of the schedule's trips that no train may ever run. One line at most, the
    /// first that applies. Nothing once the trip is over, or [is for the
    /// rider](TripView::rerouted).
    #[must_use]
    pub fn doubt(&self) -> Option<&'static str> {
        let trip = self.trip();
        if self.followed.is_over() || self.rerouted() {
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

    /// Whole minutes until the train is due at `stop` by the MTA's time, rounded down and
    /// never below 0, as on a board's rows (ARR-6). The view shows 0 as `<1`, or `due` once
    /// its time has come, and more for the stops ahead of a late train.
    #[must_use]
    pub fn minutes(&self, stop: &TripStop) -> i64 {
        self.minutes_to(stop.time)
    }
}

/// Until when, at `now`, a train in a feed as of `seen_at` is known not to have done what it does
/// next, so how late it is for it, as the view counts it: up to now, but no
/// more than a minute past the feed's time, as a train is only known to be late up to when the
/// feed last said where it is. The next train at the station is counted so too, so that its
/// minutes are those the view shows when it's followed.
#[must_use]
pub fn late_known_until(seen_at: Timestamp, now: Timestamp) -> Timestamp {
    seen_at.checked_add(LATE).unwrap_or(seen_at).min(now)
}

/// `text` as a warning, in yellow after a `⚠`, wrapped under itself to `width` columns.
fn warn(text: &str, width: usize) -> Vec<Text> {
    let mark = Text::styled(WARNING, yellow());
    wrap_hanging(&mark, &Text::styled(text, yellow()), width, None)
}

#[cfg(test)]
mod tests {
    use super::super::{ColorMode, Span};
    use super::*;
    use crate::alerts::Alert;
    use crate::direction::Direction;
    use crate::headsigns::known_stop;
    use crate::stations::complex_for_stop;
    use crate::trips::REROUTED_AFTER;

    /// The tests' "now": 2026-12-22 20:25:15 in New York.
    fn now() -> Timestamp {
        "2026-12-22T20:25:15-05:00".parse().unwrap()
    }

    /// The stops of an uptown 6 from Brooklyn Bridge to Parkchester, in order.
    fn uptown() -> Vec<(&'static str, &'static str)> {
        (608..=640)
            .rev()
            .filter_map(|stop| known_stop(&format!("{stop}N")))
            .collect()
    }

    /// The place among [`uptown`]'s stops of the one called `name`.
    fn place_of(name: &str) -> usize {
        uptown().iter().position(|stop| stop.1 == name).unwrap()
    }

    /// The 6 at, or on its way to, the stop `next` of [`uptown`], seen since it was on its
    /// way to the stop `since`, or waiting there if that's the first: it left a stop every
    /// minute and a half, and it's due at `next` in 80 s and at the others 90 s apart.
    fn six(next: usize, position: Option<Position>, since: usize) -> Followed {
        let stops = uptown();
        let after = |seconds: i64| now() + SignedDuration::from_secs(seconds);
        let count = |stops: usize| i64::try_from(stops).unwrap();
        let mut followed = Followed::new(
            Trip {
                trip_id: "121950_6..N01R".to_owned(),
                route: "6".to_owned(),
                express: false,
                direction: Some(Direction::North),
                headsign: "Parkchester",
                rerouted_from: None,
                stops: stops[next..]
                    .iter()
                    .enumerate()
                    .map(|(index, &(stop_id, name))| TripStop {
                        stop_id,
                        name,
                        time: after(80 + 90 * count(index)),
                    })
                    .collect(),
                untimed: Vec::new(),
                at_first_stop: false,
                position,
                assigned: Some(true),
                likely_ghost: false,
            },
            now(),
        );
        followed.passed = stops[since.min(next)..next]
            .iter()
            .rev()
            .enumerate()
            .map(|(index, &(stop_id, name))| PassedStop {
                stop_id,
                name,
                left_at: Some(after(-10 - 90 * count(index))),
            })
            .rev()
            .collect();
        if !followed.passed.is_empty() {
            followed.started_earlier = since > 0;
        }
        followed
    }

    /// [`six`] on its way to, or [at](AT), the stop called `name`, with every stop before
    /// it known.
    fn six_near(name: &str, position: Option<Position>) -> Followed {
        six(place_of(name), position, 0)
    }

    /// Stopped at the next stop.
    const AT: Option<Position> = Some(Position::AtStop);

    /// On its way there.
    const ON_THE_WAY: Option<Position> = Some(Position::OnTheWay);

    /// A view of `followed`, picked at 14 St-Union Sq, with nothing to warn about.
    fn view(followed: &Followed) -> TripView<'_> {
        TripView {
            followed,
            now: now(),
            station: complex_for_stop("635"),
            stale_minutes: None,
            retrying_every: None,
            failures: &[],
            alerts: None,
            hint: "",
            all_stops: false,
            next: None,
        }
    }

    /// The view's plain text, a line at a time.
    fn plain(view: &TripView, width: usize) -> Vec<String> {
        view.draw(width).iter().map(Text::plain).collect()
    }

    /// Checks the view's plain text, `width` columns wide, against `expected`, which
    /// starts with a line break.
    #[track_caller]
    fn check(view: &TripView, width: usize, expected: &str) {
        let drawn = plain(view, width).join("\n");
        assert_eq!(
            drawn,
            expected.trim_matches('\n'),
            "\n--- drawn:\n{drawn}\n"
        );
    }

    /// The rows of the track, and the line the first of them is on.
    fn track_at(view: &TripView, width: usize) -> (usize, Vec<String>) {
        let rows: Vec<String> = view.track().draw(width).iter().map(Text::plain).collect();
        let lines = plain(view, width);
        let start = lines.windows(rows.len()).position(|lines| lines == rows);
        (start.unwrap(), rows)
    }

    /// The rows of the track.
    fn track_rows(view: &TripView, width: usize) -> Vec<String> {
        track_at(view, width).1
    }

    /// The first line under the header.
    fn headline(view: &TripView) -> String {
        plain(view, 200)[1].clone()
    }

    /// Near the rider's stop: the stops from four before it, those left dim, the train
    /// between two, three stops after, a fold and the last. The view the README shows.
    #[test]
    fn near() {
        check(
            &view(&six_near("Astor Pl", ON_THE_WAY)),
            80,
            "
 6   Parkchester                                                updated 20:25:15
2 min to 14 St-Union Sq · left Bleecker St, next Astor Pl

  ○   Brooklyn Bridge-City Hall
  │
  ○   Canal St
  │
  ○   Spring St
  │
  ○   Bleecker St
  6   on its way
  ●   Astor Pl                     1
  │
  ◉   14 St-Union Sq               2 min   your stop
  ●   23 St-Baruch College         4
  ●   28 St                        5
  ●   33 St                        7
  ┊   22 stops not shown
  ●   Parkchester                 41       last stop
",
        );
    }

    /// Where the train is going is whole in the header: on a narrow terminal, the time beside it
    /// loses its word, or it's under the badge.
    #[test]
    fn destination_in_one_piece() {
        let mut followed = six_near("Astor Pl", ON_THE_WAY);
        for (headsign, width, expected) in [
            ("Parkchester", 33, " 6   Parkchester updated 20:25:15"),
            ("Parkchester", 32, " 6   Parkchester        20:25:15"),
            (
                "Ozone Park-Lefferts Blvd",
                40,
                " 6   Ozone Park-Lefferts Blvd   20:25:15",
            ),
            (
                "Jamaica Center-Parsons/Archer",
                43,
                " 6   Jamaica Center-Parsons/Archer 20:25:15",
            ),
            (
                "Jamaica Center-Parsons/Archer",
                42,
                " 6                        updated 20:25:15\n     Jamaica Center-Parsons/Archer",
            ),
        ] {
            followed.trip.headsign = headsign;
            let lines: Vec<String> = view(&followed)
                .header(width)
                .iter()
                .map(Text::plain)
                .collect();
            assert_eq!(lines.join("\n"), expected, "{width}");
        }
    }

    /// An express has its diamond in the header as on the track.
    #[test]
    fn express() {
        let mut followed = six_near("Astor Pl", ON_THE_WAY);
        followed.trip.express = true;
        let view = view(&followed);
        let header = &view.draw(80)[0];
        assert!(
            header.plain().starts_with(" 6◆   Parkchester "),
            "{header:?}"
        );
        assert_eq!(header.spans()[0], badge("6", true));
        assert_eq!(track_rows(&view, 80)[7], "  6◆   on its way");
    }

    /// Farther away: the last stop left, the train, the next two stops, a fold, then as
    /// near.
    #[test]
    fn far() {
        check(
            &TripView {
                station: complex_for_stop("626"),
                ..view(&six_near("Astor Pl", AT))
            },
            80,
            "
 6   Parkchester                                                updated 20:25:15
16 min to 86 St · at Astor Pl

  ┊   3 stops not shown
  ○   Bleecker St
  │
  6   Astor Pl                             train is here
  │
  ●   14 St-Union Sq               2
  ┊   8 stops not shown
  ◉   86 St                       16 min   your stop
  ●   96 St                       17
  ●   103 St                      19
  ●   110 St                      20
  ┊   13 stops not shown
  ●   Parkchester                 41       last stop
",
        );
    }

    /// At the rider's stop, then just gone from it, three stops past it and long gone: the
    /// stop stays, with the time the train left it, and so does all above it until the train
    /// is past the third.
    #[test]
    fn at_and_after_the_stop() {
        check(
            &view(&six_near("14 St-Union Sq", AT)),
            80,
            "
 6   Parkchester                                                updated 20:25:15
At 14 St-Union Sq now

  ○   Brooklyn Bridge-City Hall
  │
  ○   Canal St
  │
  ○   Spring St
  │
  ○   Bleecker St
  │
  ○   Astor Pl
  │
  6   14 St-Union Sq                       your stop · train is here
  ●   23 St-Baruch College         2 min
  ●   28 St                        4
  ●   33 St                        5
  ┊   22 stops not shown
  ●   Parkchester                 40       last stop
",
        );
        check(
            &view(&six_near("23 St-Baruch College", ON_THE_WAY)),
            80,
            "
 6   Parkchester                                                updated 20:25:15
Left 14 St-Union Sq just now, at 8:25 PM · next 23 St-Baruch College

  ○   Brooklyn Bridge-City Hall
  │
  ○   Canal St
  │
  ○   Spring St
  │
  ○   Bleecker St
  │
  ○   Astor Pl
  │
  ○   14 St-Union Sq                       your stop · left 8:25 PM
  6   on its way
  ●   23 St-Baruch College         1 min
  ●   28 St                        2
  ●   33 St                        4
  ┊   22 stops not shown
  ●   Parkchester                 38       last stop
",
        );
        check(
            &view(&six_near("33 St", AT)),
            80,
            "
 6   Parkchester                                                updated 20:25:15
Left 14 St-Union Sq 3 min ago, at 8:22 PM · at 33 St

  ○   Brooklyn Bridge-City Hall
  │
  ○   Canal St
  │
  ○   Spring St
  │
  ○   Bleecker St
  │
  ○   Astor Pl
  │
  ○   14 St-Union Sq                       your stop · left 8:22 PM
  │
  ○   23 St-Baruch College
  │
  ○   28 St
  │
  6   33 St                                train is here
  ●   Grand Central-42 St          2 min
  ┊   21 stops not shown
  ●   Parkchester                 35       last stop
",
        );
        check(
            &view(&six_near("103 St", AT)),
            80,
            "
 6   Parkchester                                                updated 20:25:15
Left 14 St-Union Sq 15 min ago, at 8:10 PM · at 103 St

  ┊   5 stops not shown
  ○   14 St-Union Sq                       your stop · left 8:10 PM
  ┊   9 stops not shown
  ○   96 St
  │
  6   103 St                               train is here
  │
  ●   110 St                       2 min
  ●   116 St                       4
  ●   125 St                       5
  ●   3 Av-138 St                  7
  ┊   10 stops not shown
  ●   Parkchester                 23       last stop
",
        );
    }

    /// Past the rider's stop, which it left at a time nobody saw.
    #[test]
    fn left_unseen() {
        let mut inferred = six_near("103 St", AT);
        for stop in &mut inferred.passed {
            stop.left_at = None;
        }
        let view = view(&inferred);
        assert_eq!(headline(&view), "Left 14 St-Union Sq · at 103 St");
        assert_eq!(
            track_rows(&view, 80)[1],
            "  ○   14 St-Union Sq                       your stop · left"
        );
    }

    /// The stops left that are known but not shown are counted above the first shown, in every
    /// view, as those ahead are; one alone is shown. None are where all are shown.
    #[test]
    fn stops_left_that_are_not_shown() {
        let top = |next: &str, position, station: Option<&str>, since: usize| {
            let followed = six(place_of(next), position, since);
            let view = TripView {
                station: station.and_then(complex_for_stop),
                ..view(&followed)
            };
            let mut rows = track_rows(&view, 80);
            rows.truncate(3);
            rows
        };
        for (station, first) in [
            // Near the rider's stop, farther away, and without one.
            (Some("631"), "  ○   14 St-Union Sq"),
            (Some("611"), "  ○   28 St"),
            (None, "  ○   23 St-Baruch College"),
        ] {
            let at = place_of(first.trim_start_matches("  ○   "));
            for position in [ON_THE_WAY, AT] {
                let top = |since| top("33 St", position, station, since);
                // It was found on its way to that one, so near the rider's stop, there's the
                // track it came by.
                let above = usize::from(station == Some("631"));
                assert_eq!(top(at)[..=above], ["  │", first][1 - above..]);
                assert_eq!(top(at - 1)[above], format!("  ○   {}", uptown()[at - 1].1));
                assert_eq!(top(at - 2)[..2], ["  ┊   2 stops not shown", first]);
                assert_eq!(
                    top(0)[..2],
                    [format!("  ┊   {at} stops not shown").as_str(), first]
                );
            }
        }
        // Past the rider's stop, above it.
        assert_eq!(
            top("103 St", AT, UNION, 0)[..2],
            [
                "  ┊   5 stops not shown",
                "  ○   14 St-Union Sq                       your stop · left 8:10 PM"
            ]
        );
        assert_eq!(top("103 St", AT, UNION, 4)[0], "  ○   Astor Pl");
        // One alone near the rider's stop has a piece of track after it, as the others.
        assert_eq!(
            top("Astor Pl", AT, UNION, 0),
            ["  ○   Brooklyn Bridge-City Hall", "  │", "  ○   Canal St"]
        );
    }

    /// Without a station, as with `--trip`: up to two stops left, the train, the next five
    /// and the last, and no stop is the rider's. The headline names each stop before its
    /// time, so that it can't be taken for the rider's.
    #[test]
    fn no_station() {
        let followed = six_near("68 St-Hunter College", ON_THE_WAY);
        check(
            &TripView {
                station: None,
                ..view(&followed)
            },
            80,
            "
 6   Parkchester                                                updated 20:25:15
Next stop 68 St-Hunter College in 1 min · last stop Parkchester in 29 min

  ┊   10 stops not shown
  ○   51 St
  │
  ○   59 St
  6   on its way
  ●   68 St-Hunter College         1 min
  │
  ●   77 St                        2
  ●   86 St                        4
  ●   96 St                        5
  ●   103 St                       7
  ┊   14 stops not shown
  ●   Parkchester                 29       last stop
",
        );
        check(
            &TripView {
                station: None,
                ..view(&six_near("59 St", AT))
            },
            80,
            "
 6   Parkchester                                                updated 20:25:15
At 59 St · last stop Parkchester in 31 min

  ┊   9 stops not shown
  ○   Grand Central-42 St
  │
  ○   51 St
  │
  6   59 St                                train is here
  │
  ●   68 St-Hunter College         2 min
  ●   77 St                        4
  ●   86 St                        5
  ●   96 St                        7
  ┊   15 stops not shown
  ●   Parkchester                 31       last stop
",
        );
    }

    /// A train that hasn't started is waiting to leave, however the feed says so: by its
    /// trip's first stop, as on the 1 to 7, or by its position, as on most lettered lines.
    #[test]
    fn trains_waiting_to_leave() {
        let mut by_stop = six(0, None, 0);
        by_stop.trip.at_first_stop = true;
        let by_position = six(0, Some(Position::NotStarted), 0);
        assert!(!by_position.trip.at_first_stop);
        for followed in [&by_stop, &by_position] {
            let lines = plain(&view(followed), 80);
            assert_eq!(
                lines[1],
                "8 min to 14 St-Union Sq · leaves Brooklyn Bridge-City Hall in 1 min"
            );
            assert!(
                lines.contains(
                    &"  6   Brooklyn Bridge-City Hall            waiting to leave".to_owned()
                ),
                "{lines:#?}"
            );
        }
    }

    /// A train still waiting to leave isn't due anywhere, though its times have passed: the
    /// stops have no minutes, rather than `due`. On its way, only the next would be.
    #[test]
    fn no_stop_is_due_before_the_train_leaves() {
        let rows = |position| {
            let mut followed = six(0, Some(position), 0);
            due(&mut followed);
            let rows = track_rows(&view(&followed), 80);
            rows.into_iter().filter(|row| !row.contains('│')).take(3)
        };
        assert!(rows(Position::NotStarted).eq([
            "  6   Brooklyn Bridge-City Hall            waiting to leave",
            "  ●   Canal St",
            "  ┊   3 stops not shown",
        ]));
        assert!(rows(Position::OnTheWay).eq([
            "  6   on its way",
            "  ●   Brooklyn Bridge-City Hall  due",
            "  ●   Canal St",
        ]));
    }

    /// A likely ghost waits at its first stop, and nothing on the screen promises it: the
    /// headline says maybe, over a warning why, and its minutes have `?`, dim, as on a board,
    /// the rider's stop's too. So for a trip no train is assigned to.
    #[test]
    fn trains_that_may_not_come() {
        let mut followed = six(0, Some(Position::NotStarted), 0);
        followed.trip.at_first_stop = true;
        let screen = |leaves: &str, waiting: &str, warning: &str| {
            format!(
                "
 6   Parkchester                                                updated 20:25:15
Maybe 8 min to 14 St-Union Sq · {leaves} in 1 min
⚠ {warning}, so it may not come

  6   Brooklyn Bridge-City Hall            {waiting}
  │
  ●   Canal St                     2?
  ┊   3 stops not shown
  ◉   14 St-Union Sq               8? min  your stop
  ●   23 St-Baruch College        10?
  ●   28 St                       11?
  ●   33 St                       13?
  ┊   22 stops not shown
  ●   Parkchester                 47?      last stop
"
            )
        };
        followed.trip.assigned = Some(false);
        let unassigned = screen(
            "scheduled to leave",
            "no train yet",
            "No train is assigned to this trip yet",
        );
        check(&view(&followed), 80, &unassigned);
        followed.trip.assigned = Some(true);
        followed.trip.likely_ghost = true;
        let view = view(&followed);
        let ghost = screen(
            "leaves Brooklyn Bridge-City Hall",
            "waiting to leave",
            "It should have left by now",
        );
        check(&view, 80, &ghost);
        let dim = Style::new().dimmed();
        for row in [6, 8] {
            let line = &view.draw(80)[row];
            let minutes = line.spans().iter().find(|span| span.text().contains('?'));
            assert_eq!(minutes.unwrap().style(), dim, "{}", line.plain());
        }
    }

    /// A trip no train is assigned to has no train on the track: the badge there is dim, and
    /// the words say that there's none, whatever position the feed gives it. A
    /// train's are its line's color, and never say that.
    #[test]
    fn no_train() {
        let badges = |followed: &Followed| {
            let view = view(followed);
            let row = view.track().draw(80).into_iter().find(|row| {
                let badge = badge("6", false);
                row.spans().iter().any(|span| span.text() == badge.text())
            });
            let row = row.unwrap();
            let plain = row.plain();
            let words = plain.rsplit("  ").next().unwrap().trim().to_owned();
            (row.spans()[1].style(), words)
        };
        let dim = Style::new().dimmed();
        for (next, position, at_first_stop) in [
            (0, None, true),
            (0, Some(Position::NotStarted), false),
            (3, AT, false),
            (3, ON_THE_WAY, false),
            (3, None, false),
        ] {
            let mut followed = six(next, position, next);
            followed.trip.at_first_stop = at_first_stop;
            let (style, words) = badges(&followed);
            assert_eq!(style, badge("6", false).style());
            assert!(!words.contains("no train"), "{words}");
            followed.trip.assigned = Some(false);
            assert_eq!(badges(&followed), (dim, "no train yet".to_owned()));
            let text = plain(&view(&followed), 80).concat();
            for claim in ["train is here", "on its way", "waiting to leave", "· at "] {
                assert!(!text.contains(claim), "{claim}: {text}");
            }
            followed.status = Status::Missing;
            assert_eq!(badges(&followed), (dim, "no train yet".to_owned()));
        }
        // Its first stop isn't in bold, as one with a train at it is.
        let mut followed = six(0, Some(Position::NotStarted), 0);
        let name = |followed: &Followed| {
            let row = view(followed).track().draw(80).remove(0);
            let span = row.spans().iter().find(|span| span.text().contains(FIRST));
            span.unwrap().style()
        };
        assert_eq!(name(&followed), Style::new().bold());
        followed.trip.assigned = Some(false);
        assert_eq!(name(&followed), Style::new());
    }

    /// Missing from the feed, the first thing said is that, in yellow, and that it may come
    /// back. The train stays where it was, with no minutes, which nothing updates: the
    /// rider's stop has the time it was expected, or when the train left it.
    #[test]
    fn missing_from_the_feed() {
        let mut followed = six_near("Astor Pl", ON_THE_WAY);
        followed.seen_at = now() - SignedDuration::from_secs(95);
        followed.status = Status::Missing;
        check(
            &view(&followed),
            80,
            "
 6   Parkchester                                                updated 20:25:15
⚠ Lost track of this train 1 min ago · expected at 14 St-Union Sq at 8:28 PM
It isn't in the MTA's data, but may come back.

  ○   Brooklyn Bridge-City Hall
  │
  ○   Canal St
  │
  ○   Spring St
  │
  ○   Bleecker St
  6   last seen here
  ●   Astor Pl
  │
  ◉   14 St-Union Sq                       your stop · expected 8:28 PM
  ●   23 St-Baruch College
  ●   28 St
  ●   33 St
  ┊   22 stops not shown
  ●   Parkchester                          last stop
",
        );
        let lines = view(&followed).draw(80);
        let styled = |style: Style| -> String {
            let spans = lines[1].spans().iter();
            spans
                .filter(|span| span.style() == style)
                .map(Span::text)
                .collect()
        };
        assert_eq!(
            styled(yellow().bold()),
            "⚠ Lost track of this train 1 min ago"
        );
        assert_eq!(styled(yellow()), " · expected at 14 St-Union Sq at 8:28 PM");
        assert_eq!(lines[2].spans()[0].style(), Style::new().dimmed());
        check(
            &view(&followed),
            40,
            "
 6   Parkchester        updated 20:25:15
⚠ Lost track of this train 1 min ago
  expected at 14 St-Union Sq at 8:28 PM
It isn't in the MTA's data, but may come
back.

  ○   Brooklyn Bridg…
  │
  ○   Canal St
  │
  ○   Spring St
  │
  ○   Bleecker St
  6   last seen here
  ●   Astor Pl
  │
  ◉   14 St-Union Sq           your stop
  ●   23 St-Baruch C…
  ●   28 St
  ●   33 St
  ┊   22 stops not shown
  ●   Parkchester
",
        );
    }

    /// What's beside the rider's stop when it's the next one: when a missing train was
    /// expected there; and nothing for one that's due or late, as its minutes say `due` and
    /// the headline says since when.
    #[test]
    fn the_next_stop_is_yours() {
        let row = |followed: &Followed| {
            let rows = track_rows(&view(followed), 80);
            rows.into_iter().find(|row| row.contains(YOUR)).unwrap()
        };
        for position in [ON_THE_WAY, None] {
            let mut followed = six_near("14 St-Union Sq", position);
            for change in [late_59, late_60] {
                change(&mut followed);
                assert_eq!(
                    row(&followed),
                    "  ◉   14 St-Union Sq             due       your stop"
                );
            }
            missing(&mut followed);
            assert_eq!(
                row(&followed),
                "  ◉   14 St-Union Sq                       your stop · was expected 8:24 PM"
            );
            let mut followed = six_near("14 St-Union Sq", position);
            missing(&mut followed);
            assert_eq!(
                row(&followed),
                "  ◉   14 St-Union Sq                       your stop · expected 8:26 PM"
            );
        }
        // There, it doesn't matter when it was due.
        let mut there = six_near("14 St-Union Sq", AT);
        held(&mut there);
        assert_eq!(
            row(&there),
            "  6   14 St-Union Sq                       your stop · train is here"
        );
        // From the stop before.
        for change in [held_59, held] {
            let mut followed = six_near("Astor Pl", AT);
            change(&mut followed);
            assert_eq!(
                row(&followed),
                "  ◉   14 St-Union Sq             due       your stop"
            );
        }
    }

    /// A missing train that had left the rider's stop says when. One last seen there isn't
    /// expected there; past the time one was expected, both places say so.
    #[test]
    fn missing_at_or_past_the_stop() {
        let mut left = six_near("103 St", AT);
        left.status = Status::Missing;
        check(
            &view(&left),
            80,
            "
 6   Parkchester                                                updated 20:25:15
⚠ Lost track of this train just now · it left 14 St-Union Sq at 8:10 PM
It isn't in the MTA's data, but may come back.

  ┊   5 stops not shown
  ○   14 St-Union Sq                       your stop · left 8:10 PM
  ┊   9 stops not shown
  ○   96 St
  │
  6   103 St                               last seen here
  │
  ●   110 St
  ●   116 St
  ●   125 St
  ●   3 Av-138 St
  ┊   10 stops not shown
  ●   Parkchester                          last stop
",
        );
        let mut there = six_near("14 St-Union Sq", AT);
        there.status = Status::Missing;
        assert_eq!(
            track_rows(&view(&there), 80)[10],
            "  6   14 St-Union Sq                       your stop · last seen here"
        );
        let mut followed = six_near("Astor Pl", ON_THE_WAY);
        missing(&mut followed);
        due(&mut followed);
        assert_eq!(
            track_rows(&view(&followed), 80)[10],
            "  ◉   14 St-Union Sq                       your stop · was expected 8:25 PM"
        );
        assert!(
            headline(&view(&followed)).ends_with(" · was expected at 14 St-Union Sq at 8:25 PM")
        );
    }

    /// A train sent past the rider's stop: once that has lasted two minutes, the first line
    /// says that it won't stop there, in yellow, in one line or two, and nothing says any more
    /// that it may not come. Until then, or without a station, the view is as it was.
    #[test]
    fn rerouted() {
        let mut followed = six_near("Astor Pl", ON_THE_WAY);
        let union = followed.trip.stops.remove(1);
        let gone = |seconds| now() - SignedDuration::from_secs(seconds);
        followed.dropped.insert(union.stop_id, gone(119));
        followed.trip.likely_ghost = true;
        assert!(!view(&followed).rerouted());
        assert_eq!(
            headline(&view(&followed)),
            "No longer due at 14 St-Union Sq · next Astor Pl"
        );
        assert!(view(&followed).doubt().is_some());

        followed.dropped.insert(union.stop_id, gone(120));
        let picked = view(&followed);
        assert!(picked.rerouted());
        assert_eq!(picked.doubt(), None);
        let line = &picked.draw(80)[1];
        assert_eq!(
            line.plain(),
            "⚠ Rerouted · this train won't stop at 14 St-Union Sq"
        );
        assert_eq!(line.spans()[0].style(), yellow().bold());
        assert_eq!(
            plain(&picked, 40)[1..4],
            [
                "⚠ Rerouted · this train won't stop at",
                "  14 St-Union Sq",
                ""
            ]
        );
        let narrow = plain(&picked, 30).join("\n");
        let wrapped = "\n⚠ Rerouted · this train won't\n  stop at 14 St-Union Sq\n\n";
        assert!(narrow.contains(wrapped), "{narrow}");
        let any = TripView {
            station: None,
            ..picked
        };
        assert!(!any.rerouted() && any.doubt().is_some());
        assert!(headline(&any).starts_with("Next stop Astor Pl"));
    }

    /// A train sent to another last stop than its trip normally goes to: a warning under the
    /// headline says so, under the one that it may not come, or the note that it's missing,
    /// if there is one. Once the trip is over, or it won't stop at the rider's station,
    /// that's all that's said. Nothing says so if where it's going isn't known.
    #[test]
    fn another_last_stop() {
        let mut followed = six_near("Astor Pl", ON_THE_WAY);
        followed.rerouted_from = Some("Pelham Bay Park");
        let warned = |followed: &Followed, width| -> Vec<String> {
            let lines = plain(&view(followed), width);
            let under = lines.iter().skip(1);
            let under = under.take_while(|line| !line.is_empty());
            under.cloned().collect()
        };
        let elsewhere = "⚠ Goes to Parkchester this time, not Pelham Bay Park";
        let first = "2 min to 14 St-Union Sq · left Bleecker St, next Astor Pl";
        assert_eq!(warned(&followed, 80), [first, elsewhere]);
        assert_eq!(
            view(&followed).draw(80)[2].spans()[0].style(),
            yellow(),
            "as the other warnings"
        );
        assert_eq!(
            warned(&followed, 40)[2..],
            ["⚠ Goes to Parkchester this time, not", "  Pelham Bay Park"]
        );

        let mut doubtful = followed.clone();
        ghost(&mut doubtful);
        let ghost = format!("⚠ {GHOST_WARNING}");
        assert_eq!(warned(&doubtful, 80)[1..], [ghost.as_str(), elsewhere]);
        let mut gone = followed.clone();
        missing(&mut gone);
        assert_eq!(warned(&gone, 80)[1..], [MISSING_NOTE, elsewhere]);
        for status in [Status::Ended, Status::Lost] {
            gone.status = status;
            assert_eq!(warned(&gone, 80).len(), 1, "{status:?}");
        }
        let mut unknown = followed.clone();
        unknown.trip.headsign = headsigns::UNKNOWN;
        assert_eq!(warned(&unknown, 80), [first]);
        let union = followed.trip.stops.remove(1);
        let ago = now() - REROUTED_AFTER;
        followed.dropped.insert(union.stop_id, now());
        assert_eq!(warned(&followed, 80)[1..], [elsewhere]);
        followed.dropped.insert(union.stop_id, ago);
        assert_eq!(
            warned(&followed, 80),
            ["⚠ Rerouted · this train won't stop at 14 St-Union Sq"]
        );
    }

    /// A train that stops at another platform of the rider's station than its line's gets a
    /// warning, until it has left it or its trip is over. Not one at its line's platform, nor
    /// where its line has none.
    #[test]
    fn another_platform() {
        let warned = |followed: &Followed| {
            let lines = view(followed).draw(80);
            let warning = lines
                .into_iter()
                .find(|line| line.plain().starts_with(WARNING));
            warning.map(|line| (line.plain(), line.spans()[1].style()))
        };
        let mut followed = six_near("Astor Pl", ON_THE_WAY);
        assert_eq!(warned(&followed), None);
        let (stop_id, name) = known_stop("R20N").unwrap();
        let union = &mut followed.trip.stops[1];
        (union.stop_id, union.name) = (stop_id, name);
        let expected = "⚠ At 14 St-Union Sq it stops on the N Q R W platform, not the 4 5 6 one";
        assert_eq!(warned(&followed), Some((expected.to_owned(), yellow())));
        // The N, at its own.
        let mut other = followed.clone();
        other.trip.route = "N".to_owned();
        assert_eq!(warned(&other), None);
        // A line that doesn't stop there otherwise.
        other.trip.route = "7".to_owned();
        assert_eq!(warned(&other), None);
        let mut left = followed.clone();
        left.trip.stops.drain(..2);
        left.passed.push(PassedStop::unseen(stop_id, name));
        assert_eq!(warned(&left), None);
        followed.status = Status::Ended;
        assert_eq!(warned(&followed), None);
    }

    /// Takes the time off the last stop, as the L's feed does with 8 Av at night.
    fn untimed_last(followed: &mut Followed) {
        let last = followed.trip.stops.pop().unwrap();
        followed.trip.untimed = vec![last.stop_id];
    }

    /// A last stop without a time is the last one all the same: on the track, without
    /// minutes, and in the first line, which has none for it either. If it's the rider's,
    /// the train isn't said not to go there.
    #[test]
    fn last_stop_without_a_time() {
        let mut followed = six_near("Morrison Av-Soundview", ON_THE_WAY);
        untimed_last(&mut followed);
        let any = |followed| TripView {
            station: None,
            ..view(followed)
        };
        check(
            &any(&followed),
            80,
            "
 6   Parkchester                                                updated 20:25:15
Next stop Morrison Av-Soundview in 1 min · last stop Parkchester

  ┊   27 stops not shown
  ○   Whitlock Av
  │
  ○   Elder Av
  6   on its way
  ●   Morrison Av-Soundview        1 min
  │
  ●   St Lawrence Av               2
  ●   Parkchester                          last stop
",
        );
        let parkchester = TripView {
            station: complex_for_stop("608"),
            ..view(&followed)
        };
        check(
            &parkchester,
            40,
            "
 6   Parkchester        updated 20:25:15
No time yet for Parkchester
next Morrison Av-Soundview

  ┊   27 stops not shown
  ○   Whitlock Av
  │
  ○   Elder Av
  6   on its way
  ●   Morrison Av-So…   1 min
  │
  ●   St Lawrence Av    2
  │
  ◉   Parkchester              your stop
",
        );

        let (elder, last) = ("St Lawrence Av", Some("608"));
        headlines(&[
            (
                "Elder Av",
                AT,
                None,
                &[untimed_last],
                "At Elder Av · last stop Parkchester",
            ),
            (
                elder,
                ON_THE_WAY,
                None,
                &[untimed_last],
                "Next stop St Lawrence Av in 1 min · last stop Parkchester",
            ),
            (
                elder,
                AT,
                None,
                &[untimed_last],
                "At St Lawrence Av · last stop Parkchester",
            ),
            (
                elder,
                AT,
                last,
                &[untimed_last],
                "No time yet for Parkchester · at St Lawrence Av",
            ),
            (
                elder,
                AT,
                last,
                &[untimed_last, missing],
                "⚠ Lost track of this train just now · it was still going to Parkchester",
            ),
        ]);
        // On two lines, the second isn't blank, at its first stop either.
        let mut waiting = six(0, Some(Position::NotStarted), 0);
        untimed_last(&mut waiting);
        let lines = plain(&any(&waiting), 40);
        assert_eq!(
            lines[1..4],
            ["Leaves in 1 min", "last stop Parkchester", ""]
        );
    }

    /// The last stop listed isn't called the last one if the train goes on to another, which
    /// the first line names, if it's known: neither there nor on the track, nor once the trip is
    /// over.
    #[test]
    fn last_stop_not_listed() {
        for (stops, due) in [
            (2, "St Lawrence Av at 8:28 PM"),
            (1, "Morrison Av-Soundview at 8:26 PM"),
        ] {
            for (headsign, end) in [
                ("Parkchester", " · last stop Parkchester"),
                (headsigns::UNKNOWN, ""),
            ] {
                let mut followed = six_near("Morrison Av-Soundview", ON_THE_WAY);
                followed.trip.stops.truncate(stops);
                followed.trip.headsign = headsign;
                let next = format!("Next stop Morrison Av-Soundview in 1 min{end}");
                let over = format!("This train's trip is over · it was due at {due}");
                for (status, first) in [(Status::Running, next), (Status::Ended, over)] {
                    followed.status = status;
                    let any = TripView {
                        station: None,
                        ..view(&followed)
                    };
                    assert_eq!(headline(&any), first);
                    let rows = track_rows(&any, 80);
                    assert!(!rows.concat().contains("last stop"), "{rows:#?}");
                }
                // The rider's stop is the last one listed.
                let picked = TripView {
                    station: complex_for_stop(if stops == 2 { "609" } else { "610" }),
                    ..view(&followed)
                };
                let rows = track_rows(&picked, 80);
                let (_, time) = due.split_once(" at ").unwrap();
                let yours = format!("your stop · was due {time}");
                assert!(rows.last().unwrap().ends_with(&yours), "{rows:#?}");
            }
        }
    }

    /// The first line takes as many lines whether the last stop has a time or not, as its feed
    /// says one now and the other then. It's the stop where the train's headsign says it goes,
    /// though it can have another name.
    #[test]
    fn last_stop_with_a_time_now_and_then() {
        let mut followed = six_near("St Lawrence Av", ON_THE_WAY);
        let (stop_id, name) = known_stop("G05N").unwrap();
        let last = followed.trip.stops.last_mut().unwrap();
        (last.stop_id, last.name) = (stop_id, name);
        followed.trip.headsign = "Jamaica Center-Parsons/Archer";
        let timed = view(&followed).longest_headline();
        untimed_last(&mut followed);
        assert_eq!(view(&followed).longest_headline(), timed);
        let rows = track_rows(&view(&followed), 80);
        assert!(rows.last().unwrap().contains(name), "{rows:#?}");
    }

    /// Once such a trip is over, the train is at that stop on the track, and only another
    /// that's the rider's was due when the first line says.
    #[test]
    fn over_at_a_last_stop_without_a_time() {
        let mut followed = six_near("St Lawrence Av", ON_THE_WAY);
        untimed_last(&mut followed);
        followed.status = Status::Ended;
        let at = |stop_id| TripView {
            station: complex_for_stop(stop_id),
            ..view(&followed)
        };
        for (stop_id, expected) in [
            ("608", "its last stop was Parkchester"),
            ("635", "its last stop was Parkchester"),
            ("609", "it was due at St Lawrence Av at 8:26 PM"),
        ] {
            assert_eq!(
                headline(&at(stop_id)),
                format!("This train's trip is over · {expected}")
            );
            let rows = track_rows(&at(stop_id), 80);
            assert!(rows.last().unwrap().starts_with("  6   Parkchester "));
            assert!(rows.last().unwrap().ends_with("last stop"), "{rows:#?}");
        }
    }

    /// A train last seen at the rider's stop has left it once its trip is over, though nothing
    /// says when: the first line is about the last stop. One last seen before that was due there.
    #[test]
    fn over_after_the_rider_s_stop() {
        let morrison = "Morrison Av-Soundview";
        for (next, position, left) in [
            ("St Lawrence Av", AT, true),
            ("St Lawrence Av", ON_THE_WAY, false),
            ("St Lawrence Av", None, false),
            (morrison, AT, false),
        ] {
            let mut timed = six_near(next, position);
            timed.status = Status::Ended;
            let mut untimed = timed.clone();
            untimed_last(&mut untimed);
            let at = if next == morrison { "8:28" } else { "8:26" };
            let due = format!("it was due at St Lawrence Av at {at} PM");
            for (followed, last) in [
                (
                    &timed,
                    "it was due at Parkchester, its last stop, at 8:28 PM",
                ),
                (&untimed, "its last stop was Parkchester"),
            ] {
                let picked = TripView {
                    station: complex_for_stop("609"),
                    ..view(followed)
                };
                let expected = if left { last } else { &due };
                assert_eq!(
                    headline(&picked),
                    format!("This train's trip is over · {expected}")
                );
                let note = if left {
                    "left"
                } else {
                    &format!("was due {at} PM")
                };
                let rows = track_rows(&picked, 80);
                let yours = rows.iter().find(|row| row.contains("St Lawrence Av"));
                assert!(
                    yours.unwrap().ends_with(&format!("your stop · {note}")),
                    "{rows:#?}"
                );
            }
        }
    }

    /// A lost train isn't expected anywhere: the view says not to count on it, and has the
    /// track as last known.
    #[test]
    fn lost() {
        let mut followed = six_near("Astor Pl", ON_THE_WAY);
        followed.seen_at = now() - SignedDuration::from_mins(6);
        followed.status = Status::Lost;
        check(
            &view(&followed),
            80,
            "
 6   Parkchester                                                updated 20:25:15
⚠ Don't count on this train · the MTA stopped reporting it at 8:19 PM

  ○   Brooklyn Bridge-City Hall
  │
  ○   Canal St
  │
  ○   Spring St
  │
  ○   Bleecker St
  6   last seen here
  ●   Astor Pl
  │
  ◉   14 St-Union Sq                       your stop
  ●   23 St-Baruch College
  ●   28 St
  ●   33 St
  ┊   22 stops not shown
  ●   Parkchester                          last stop
",
        );
        assert_eq!(
            view(&followed).draw(80)[1].spans()[0].style(),
            yellow().bold()
        );
    }

    /// A trip that has ended was due at its last stop when it left the feed, so its train is
    /// there, with every other stop behind it, whether it was last seen on its way or not
    /// reported. All that's said is that it was due, there or at the rider's stop, if it
    /// wasn't seen at that one or to leave it.
    #[test]
    fn ended() {
        let last = uptown().len() - 1;
        for (next, position) in [(last, ON_THE_WAY), (last, None), (last - 1, AT)] {
            let mut followed = six(next, position, 0);
            // 14 St-Union Sq, 25 stops before the last, was left a while ago in any case.
            let union = place_of("14 St-Union Sq");
            followed.passed[union].left_at = Some(now() - SignedDuration::from_mins(37));
            followed.trip.stops.last_mut().unwrap().time = now() + SignedDuration::from_secs(80);
            followed.status = Status::Ended;
            check(
                &view(&followed),
                80,
                "
 6   Parkchester                                                updated 20:25:15
This train's trip is over · it was due at Parkchester, its last stop, at 8:26 PM

  ┊   5 stops not shown
  ○   14 St-Union Sq                       your stop · left 7:48 PM
  ┊   24 stops not shown
  ○   St Lawrence Av
  │
  6   Parkchester                          last stop
",
            );
            // A trip that no train ran.
            let mut unassigned = followed.clone();
            unassigned.trip.assigned = Some(false);
            assert_eq!(
                headline(&view(&unassigned)),
                "This trip is over · no train was assigned to it"
            );
            // The rider's stop is the last, or the one the train was at.
            let rows = |stop, width| {
                let view = TripView {
                    station: complex_for_stop(stop),
                    ..view(&followed)
                };
                track_rows(&view, width)
            };
            assert_eq!(
                rows("608", 80).last().unwrap(),
                "  6   Parkchester                          your stop · last stop"
            );
            if next < last {
                let penultimate = TripView {
                    station: complex_for_stop("609"),
                    ..view(&followed)
                };
                assert_eq!(headline(&penultimate), headline(&view(&followed)));
                assert_eq!(
                    rows("609", 80)[9],
                    "  ○   St Lawrence Av                       your stop · left"
                );
            }
            // Even at 40 columns, the train's row says why it's there.
            assert_eq!(
                rows("635", 40).last().unwrap(),
                "  6   Parkchester              last stop"
            );
        }
    }

    /// A trip that has ended without a train ever being assigned to it made no stop: none is
    /// drawn as left, there's no train, at the last stop or anywhere, and the rider's stop has
    /// the time it was due. One found once its schedule was past its origin has the track
    /// before the first stop known.
    #[test]
    fn ended_without_a_train() {
        for (position, above) in [(Some(Position::NotStarted), ""), (None, "\n  │")] {
            let mut followed = six(0, position, 0);
            // Due at the last stop a minute ago.
            let last = i64::try_from(uptown().len()).unwrap() - 1;
            late(&mut followed, 90 * last + 60);
            unassigned(&mut followed);
            followed.status = Status::Ended;
            check(
                &view(&followed),
                80,
                &format!(
                    "
 6   Parkchester                                                updated 20:25:15
This trip is over · no train was assigned to it
{above}
  ●   Brooklyn Bridge-City Hall
  │
  ●   Canal St
  ┊   3 stops not shown
  ◉   14 St-Union Sq                       your stop · was due 7:45 PM
  ●   23 St-Baruch College
  ●   28 St
  ●   33 St
  ┊   22 stops not shown
  ●   Parkchester                          last stop
"
                ),
            );
            // Where the rows are fixed, the rider's stays on its line as the trip ends, but
            // for the line its warning took.
            let line = |status| {
                let mut followed = followed.clone();
                followed.status = status;
                let near = TripView {
                    station: complex_for_stop("637"),
                    ..view(&followed)
                };
                let lines = plain(&near, 80);
                lines.iter().position(|line| line.contains(YOUR)).unwrap()
            };
            assert_eq!(line(Status::Ended) + 1, line(Status::Running));
            // The rider's stop is the last.
            let last = TripView {
                station: complex_for_stop("608"),
                ..view(&followed)
            };
            assert_eq!(
                track_rows(&last, 80).pop().unwrap(),
                "  ◉   Parkchester                        your stop · was due 8:24 PM · last stop"
            );
            let every = TripView {
                all_stops: true,
                station: None,
                ..view(&followed)
            };
            let text = track_rows(&every, 80).concat();
            assert_eq!(text.matches('●').count(), uptown().len());
            assert!(!text.contains('○') && !text.contains(" 6 "), "{text}");
        }
    }

    /// At 40 columns: `last stop` goes and long names are cut, but the minutes, the train
    /// and `your stop` stay. What the first line says too goes from the rider's stop.
    #[test]
    fn forty_columns() {
        check(
            &view(&six_near("Astor Pl", ON_THE_WAY)),
            40,
            "
 6   Parkchester        updated 20:25:15
2 min to 14 St-Union Sq
left Bleecker St, next Astor Pl

  ○   Brooklyn Bridg…
  │
  ○   Canal St
  │
  ○   Spring St
  │
  ○   Bleecker St
  6   on its way
  ●   Astor Pl          1
  │
  ◉   14 St-Union Sq    2 min  your stop
  ●   23 St-Baruch C…   4
  ●   28 St             5
  ●   33 St             7
  ┊   22 stops not shown
  ●   Parkchester      41
",
        );
        let rows = |name, position| track_rows(&view(&six_near(name, position)), 40);
        assert_eq!(
            rows("14 St-Union Sq", AT)[10],
            "  6   14 St-Union Sq           your stop"
        );
        assert_eq!(
            rows("28 St", AT)[10..15],
            [
                "  ○   14 St-Union Sq           your stop",
                "  │",
                "  ○   23 St-Baruch C…",
                "  │",
                "  6   28 St                train is here",
            ]
        );
        // Without a station, names have more room; one the train is at gives some up.
        let mut followed = six(0, AT, 0);
        let any = |followed: &Followed| {
            let view = TripView {
                station: None,
                ..view(followed)
            };
            track_rows(&view, 40)
        };
        assert_eq!(
            any(&followed)[1],
            "  6   Brooklyn Bridge-Ci…  train is here"
        );
        followed = six(0, Some(Position::NotStarted), 0);
        assert_eq!(
            any(&followed)[0],
            "  6   Brooklyn Bridge…  waiting to leave"
        );
        assert_eq!(any(&followed)[2], "  ●   Canal St                    2 min");
        // A `?` takes a column.
        let mut doubtful = six_near("Astor Pl", None);
        doubtful.trip.assigned = Some(false);
        assert_eq!(
            track_rows(&view(&doubtful), 40)[10..12],
            [
                "  ◉   14 St-Union Sq   2? min  your stop",
                "  ●   23 St-Baruch …   4?",
            ]
        );
        // The gaps go first, then `last stop` and names.
        let followed = six(0, AT, 0);
        let last = |width| track_rows(&view(&followed), width).pop().unwrap();
        assert_eq!(
            last(52),
            "  ●   Parkchester                 47       last stop"
        );
        assert_eq!(
            last(50),
            "  ●   Parkchester                47      last stop"
        );
        assert_eq!(last(49), "  ●   Parkchester               47");
    }

    /// With `--all-stops`, every stop has a row, with no folds, and the track or the train is
    /// between each two.
    #[test]
    fn all_stops() {
        for (next, position) in [("Astor Pl", ON_THE_WAY), ("51 St", AT)] {
            for station in [Some("635"), Some("620"), None] {
                let followed = six_near(next, position);
                let rows = track_rows(
                    &TripView {
                        station: station.and_then(complex_for_stop),
                        all_stops: true,
                        ..view(&followed)
                    },
                    80,
                );
                let stops: Vec<_> = rows.iter().step_by(2).collect();
                assert_eq!(stops.len(), uptown().len());
                for (row, (_, name)) in stops.iter().zip(uptown()) {
                    assert_eq!(row[6..].trim_start().split("  ").next(), Some(name));
                }
                for (index, row) in rows.iter().skip(1).step_by(2).enumerate() {
                    if position == ON_THE_WAY && index + 1 == place_of(next) {
                        assert_eq!(row, "  6   on its way");
                    } else {
                        assert_eq!(row, "  │");
                    }
                }
            }
        }
    }

    /// The data's warnings come under the track, then the alerts, each after a blank line,
    /// so that they don't move it; the train's own comes above, one at most.
    #[test]
    fn warnings_and_alerts() {
        let alert = |kind: &str, header: &str| Alert {
            id: header.to_owned(),
            kind: kind.to_owned(),
            header: header.to_owned(),
            description: String::new(),
            when: String::new(),
            periods: Vec::new(),
            lead: SignedDuration::ZERO,
            scopes: Vec::new(),
        };
        let planned = alert("Planned - Stops Skipped", "Uptown [6] skips 28 St");
        let delays = alert("Delays", "Uptown [6] trains are delayed");
        let relevant = Relevant {
            here: vec![&planned],
            line: vec![&delays],
            elsewhere: vec![&planned],
            ..Relevant::default()
        };
        let failures = ["service alerts (timed out)".to_owned()];
        let mut followed = six_near("Astor Pl", ON_THE_WAY);
        followed.trip.assigned = Some(false);
        followed.trip.likely_ghost = true;
        let quiet = view(&followed);
        let all = TripView {
            stale_minutes: Some(5),
            retrying_every: Some(30),
            failures: &failures,
            alerts: Some(&relevant),
            hint: "subway alerts -l 6 -d up",
            ..quiet
        };
        let (before, lines) = (plain(&quiet, 80), plain(&all, 80));
        assert_eq!(lines[2], format!("⚠ {GHOST_WARNING}"));
        assert_eq!(lines[3], "");
        assert_eq!(lines[..before.len()], before);
        assert_eq!(
            lines[before.len()..],
            [
                "",
                "⚠ Data is 5 min old; times may be off",
                "⚠ Couldn't reach the MTA's realtime feeds; retrying every 30 s",
                "⚠ Couldn't load service alerts (timed out)",
                "",
                "⚠ Delays    Uptown  6  trains are delayed",
                "• Planned   Uptown  6  skips 28 St",
                "  + 1 more alert on these lines · subway alerts -l 6 -d up",
            ]
        );
        let stale = &all.draw(80)[before.len() + 1];
        assert!(stale.spans().iter().all(|span| span.style() == yellow()));
        // No alerts to list: no blank line for them.
        let nothing = Relevant::default();
        let none = TripView {
            alerts: Some(&nothing),
            ..quiet
        };
        assert_eq!(plain(&none, 80), before);
    }

    /// Why a train may not come: that it should have left its first stop, or else that no
    /// train is assigned to its trip; nothing when a train is, or the feed doesn't say, or
    /// once the trip is over. The view of one that's running says it under the headline; of
    /// one that isn't, there's nothing to count on anyway.
    #[test]
    fn doubts() {
        let doubt = |assigned, likely_ghost, status| {
            let mut followed = six_near("Astor Pl", ON_THE_WAY);
            followed.trip.assigned = assigned;
            followed.trip.likely_ghost = likely_ghost;
            followed.status = status;
            let view = view(&followed);
            let lines = plain(&view, 80);
            let warned = lines.iter().any(|line| line.contains("so it may not come"));
            assert_eq!(warned, view.doubtful(), "{lines:?}");
            assert_eq!(lines[1].starts_with("Maybe "), warned, "{lines:?}");
            assert_eq!(lines.concat().contains('?'), warned, "{lines:?}");
            (view.doubt(), warned)
        };
        let ghost = Some("It should have left by now, so it may not come");
        let unassigned = Some("No train is assigned to this trip yet, so it may not come");
        for (assigned, likely_ghost, expected) in [
            (Some(false), true, ghost),
            (Some(true), true, ghost),
            (Some(false), false, unassigned),
            (Some(true), false, None),
            (None, false, None),
        ] {
            assert_eq!(
                doubt(assigned, likely_ghost, Status::Running),
                (expected, expected.is_some())
            );
        }
        assert_eq!(doubt(None, true, Status::Missing), (ghost, false));
        assert_eq!(doubt(Some(false), true, Status::Ended), (None, false));
        assert_eq!(doubt(Some(false), true, Status::Lost), (None, false));
    }

    /// A change to the train [`headlines`] is about.
    type Change = fn(&mut Followed);

    /// A case for [`headlines`]: the next stop, the position, the stop ID of the station
    /// the train was picked at, the changes made and the line expected.
    type Case<'a> = (
        &'a str,
        Option<Position>,
        Option<&'a str>,
        &'a [Change],
        &'a str,
    );

    /// The stops it has left aren't known.
    fn forget(followed: &mut Followed) {
        followed.passed.clear();
    }

    /// Every stop is due.
    fn due(followed: &mut Followed) {
        for stop in &mut followed.trip.stops {
            stop.time = now();
        }
    }

    /// Every stop is due a minute before the one it comes after, the last in a minute.
    fn backwards(followed: &mut Followed) {
        for (minutes, stop) in (1..).zip(followed.trip.stops.iter_mut().rev()) {
            stop.time = now() + SignedDuration::from_mins(minutes);
        }
    }

    /// Every stop is due in a second.
    fn soon(followed: &mut Followed) {
        for stop in &mut followed.trip.stops {
            stop.time = now() + SignedDuration::from_secs(1);
        }
    }

    /// It should have left the stop it's at a second ago.
    fn leaves_late(followed: &mut Followed) {
        followed.trip.stops[0].time = now() - SignedDuration::from_secs(1);
    }

    /// The next stop's time was 59 s ago.
    fn late_59(followed: &mut Followed) {
        late(followed, 59);
    }

    /// The next stop's time was a minute ago.
    fn late_60(followed: &mut Followed) {
        late(followed, 60);
    }

    /// It's at the next stop, due to leave a while ago, and its time at the one after was a
    /// minute ago.
    fn held(followed: &mut Followed) {
        late(followed, 150);
    }

    /// The same, but its time at the one after was 59 s ago.
    fn held_59(followed: &mut Followed) {
        late(followed, 149);
    }

    /// It's to leave the stop it's at after it's due at the others.
    fn leaves_last(followed: &mut Followed) {
        followed.trip.stops[0].time = now() + SignedDuration::from_hours(1);
    }

    /// It hasn't left its first stop.
    fn waiting(followed: &mut Followed) {
        followed.trip.at_first_stop = true;
    }

    /// It should have left its first stop five minutes ago.
    fn ghost(followed: &mut Followed) {
        waiting(followed);
        followed.trip.likely_ghost = true;
        late(followed, 5 * 60);
    }

    /// The next stop's time was `seconds` ago, and the others' are as long after it as
    /// before: 90 s apart.
    fn late(followed: &mut Followed, seconds: i64) {
        for (index, stop) in (0..).zip(&mut followed.trip.stops) {
            stop.time = now() + SignedDuration::from_secs(90 * index - seconds);
        }
    }

    /// No train is assigned to the trip.
    fn unassigned(followed: &mut Followed) {
        followed.trip.assigned = Some(false);
    }

    /// It's missing from the feed.
    fn missing(followed: &mut Followed) {
        followed.status = Status::Missing;
    }

    /// Checks the first line under the header for each case.
    #[track_caller]
    fn headlines(cases: &[Case]) {
        for &(next, position, station, changes, expected) in cases {
            let mut followed = six_near(next, position);
            for change in changes {
                change(&mut followed);
            }
            let view = TripView {
                station: station.and_then(complex_for_stop),
                ..view(&followed)
            };
            assert_eq!(headline(&view), expected);
        }
    }

    /// The trip's first stop.
    const FIRST: &str = "Brooklyn Bridge-City Hall";

    /// 14 St-Union Sq, as the rider's stop.
    const UNION: Option<&str> = Some("635");

    /// The first line on the way to the rider's stop, by what the feed says of the train,
    /// and there: "now" only if it's reported there, and "due now" only if it's next there.
    #[test]
    fn headline_before_the_stop() {
        let union = "14 St-Union Sq";
        headlines(&[
            (
                "Astor Pl",
                ON_THE_WAY,
                UNION,
                &[],
                "2 min to 14 St-Union Sq · left Bleecker St, next Astor Pl",
            ),
            (
                "Astor Pl",
                ON_THE_WAY,
                UNION,
                &[forget],
                "2 min to 14 St-Union Sq · next Astor Pl",
            ),
            (
                "Astor Pl",
                AT,
                UNION,
                &[],
                "2 min to 14 St-Union Sq · at Astor Pl",
            ),
            (
                "Astor Pl",
                None,
                UNION,
                &[],
                "2 min to 14 St-Union Sq · next due at Astor Pl",
            ),
            (
                FIRST,
                None,
                UNION,
                &[waiting],
                "8 min to 14 St-Union Sq · leaves Brooklyn Bridge-City Hall in 1 min",
            ),
            (
                union,
                ON_THE_WAY,
                UNION,
                &[soon],
                "<1 min to 14 St-Union Sq · left Astor Pl",
            ),
            (
                union,
                ON_THE_WAY,
                UNION,
                &[forget],
                "1 min to 14 St-Union Sq · your stop is next",
            ),
            (
                union,
                None,
                UNION,
                &[],
                "1 min to 14 St-Union Sq · your stop is next",
            ),
            (union, AT, UNION, &[], "At 14 St-Union Sq now"),
            (
                union,
                ON_THE_WAY,
                UNION,
                &[due],
                "Due now at 14 St-Union Sq",
            ),
            (union, None, UNION, &[due], "Due now at 14 St-Union Sq"),
            (
                "Spring St",
                AT,
                UNION,
                &[due],
                "Was due at 14 St-Union Sq at 8:25 PM · at Spring St",
            ),
            (
                "Astor Pl",
                None,
                UNION,
                &[due],
                "Was due at 14 St-Union Sq at 8:25 PM · next due at Astor Pl",
            ),
        ]);
        // The first part is bold, and the rest isn't dim: where the train is matters too.
        let followed = six_near("Astor Pl", ON_THE_WAY);
        let line = &view(&followed).draw(80)[1];
        let spans: Vec<_> = line
            .spans()
            .iter()
            .map(|span| (span.text(), span.style()))
            .collect();
        assert_eq!(
            spans,
            [
                ("2 min", Style::new().bold()),
                (
                    " to 14 St-Union Sq · left Bleecker St, next Astor Pl",
                    Style::new()
                ),
            ]
        );
    }

    /// The first line for a train that hasn't left its trip's first stop.
    #[test]
    fn headline_before_it_leaves() {
        headlines(&[
            (
                FIRST,
                None,
                UNION,
                &[waiting, leaves_late],
                "8 min to 14 St-Union Sq · waiting to leave Brooklyn Bridge-City Hall",
            ),
            (
                FIRST,
                None,
                UNION,
                &[waiting, leaves_last],
                "8 min to 14 St-Union Sq · waiting to leave Brooklyn Bridge-City Hall",
            ),
            // It hasn't left, so it isn't due farther on now, whatever its times say.
            (
                FIRST,
                None,
                UNION,
                &[waiting, due],
                "Was due at 14 St-Union Sq at 8:25 PM · waiting to leave Brooklyn Bridge-City Hall",
            ),
            // At the trip's first stop, a rider waits for it to leave.
            (
                FIRST,
                None,
                Some("640"),
                &[waiting],
                "Leaves in 1 min from Brooklyn Bridge-City Hall",
            ),
            (
                FIRST,
                None,
                Some("640"),
                &[waiting, soon],
                "Leaves in <1 min from Brooklyn Bridge-City Hall",
            ),
            (
                FIRST,
                None,
                Some("640"),
                &[waiting, due],
                "Due to leave now from Brooklyn Bridge-City Hall",
            ),
            (
                FIRST,
                None,
                None,
                &[waiting, late_59],
                "Due to leave now from Brooklyn Bridge-City Hall · last stop Parkchester in 46 min",
            ),
            // A minute on, that would be wrong: it was to leave then, not now.
            (
                FIRST,
                None,
                Some("640"),
                &[waiting, late_60],
                "Was due to leave at 8:24 PM from Brooklyn Bridge-City Hall",
            ),
            (
                FIRST,
                None,
                None,
                &[waiting, late_60],
                "Was due to leave at 8:24 PM from Brooklyn Bridge-City Hall · last stop Parkchester in 46+ min",
            ),
        ]);
    }

    /// The first line for a train that's overdue for what it does next. The minutes to a stop
    /// after that count from now: 14 St-Union Sq is 90 s after Astor Pl, so it stays a
    /// minute away. From a minute late on, they're the least there can be, and the line says
    /// why; at the stop it's late for itself, it says when it was due.
    #[test]
    fn headline_when_late() {
        headlines(&[
            (
                "Astor Pl",
                ON_THE_WAY,
                UNION,
                &[late_59],
                "1 min to 14 St-Union Sq · left Bleecker St, next Astor Pl",
            ),
            (
                "Astor Pl",
                ON_THE_WAY,
                UNION,
                &[late_60],
                "1+ min to 14 St-Union Sq · late reaching Astor Pl",
            ),
            (
                "Astor Pl",
                None,
                UNION,
                &[late_60],
                "1+ min to 14 St-Union Sq · late reaching Astor Pl",
            ),
            (
                FIRST,
                None,
                UNION,
                &[waiting, late_59],
                "7 min to 14 St-Union Sq · waiting to leave Brooklyn Bridge-City Hall",
            ),
            (
                FIRST,
                None,
                UNION,
                &[waiting, late_60],
                "7+ min to 14 St-Union Sq · late leaving Brooklyn Bridge-City Hall",
            ),
            // At a stop, what comes next is reaching the one after it.
            (
                "Bleecker St",
                AT,
                UNION,
                &[held_59],
                "1 min to 14 St-Union Sq · at Bleecker St",
            ),
            (
                "Bleecker St",
                AT,
                UNION,
                &[held],
                "1+ min to 14 St-Union Sq · late leaving Bleecker St",
            ),
        ]);
    }

    /// A Staten Island Railway train with only its last stop to go isn't said to be late: its
    /// time there may be worked out, and its trip stays in the feed long after. With another
    /// stop to make, or on another line, it is.
    #[test]
    fn never_late_for_the_end_of_staten_island() {
        let headline = |route: &str, from| {
            let mut followed = six(from, ON_THE_WAY, 0);
            route.clone_into(&mut followed.trip.route);
            late(&mut followed, 5 * 60);
            headline(&view(&followed))
        };
        let last = uptown().len() - 1;
        let next = uptown()[last].1;
        assert!(!headline(STATEN_ISLAND_RAILWAY, last).contains("late"));
        assert!(headline(STATEN_ISLAND_RAILWAY, last).ends_with(&format!("next {next}")));
        assert!(headline(STATEN_ISLAND_RAILWAY, last - 1).contains("late reaching"));
        assert!(headline("6", last).ends_with(&format!("late reaching {next}")));
    }

    /// The same at the stop it's late for, once it's there or past it, and without a
    /// station; and where it doesn't matter that it's late.
    #[test]
    fn headline_when_late_at_or_without_the_stop() {
        headlines(&[
            // The rider's stop is the one it's late for.
            (
                "14 St-Union Sq",
                ON_THE_WAY,
                UNION,
                &[late_59],
                "Due now at 14 St-Union Sq",
            ),
            (
                "14 St-Union Sq",
                ON_THE_WAY,
                UNION,
                &[late_60],
                "Was due at 14 St-Union Sq at 8:24 PM · left Astor Pl",
            ),
            (
                "14 St-Union Sq",
                None,
                UNION,
                &[late_60],
                "Was due at 14 St-Union Sq at 8:24 PM · your stop is next",
            ),
            (
                "Astor Pl",
                AT,
                UNION,
                &[held_59],
                "Due now at 14 St-Union Sq · at Astor Pl",
            ),
            (
                "Astor Pl",
                AT,
                UNION,
                &[held],
                "Was due at 14 St-Union Sq at 8:24 PM · at Astor Pl",
            ),
            // It's there, or has left: being late again doesn't change that.
            (
                "14 St-Union Sq",
                AT,
                UNION,
                &[held],
                "At 14 St-Union Sq now",
            ),
            (
                "28 St",
                ON_THE_WAY,
                UNION,
                &[late_60],
                "Left 14 St-Union Sq 1 min ago, at 8:23 PM · late reaching 28 St",
            ),
            // Without a station.
            (
                "59 St",
                ON_THE_WAY,
                None,
                &[late_59],
                "Next stop 59 St, due now · last stop Parkchester in 30 min",
            ),
            (
                "59 St",
                ON_THE_WAY,
                None,
                &[late_60],
                "Next stop 59 St, was due at 8:24 PM · last stop Parkchester in 30+ min",
            ),
            (
                "59 St",
                AT,
                None,
                &[held_59],
                "At 59 St · last stop Parkchester in 28 min",
            ),
            (
                "59 St",
                AT,
                None,
                &[held],
                "At 59 St, late leaving · last stop Parkchester in 28+ min",
            ),
            // Once it's gone from the feed, its times are as they were.
            (
                "Astor Pl",
                ON_THE_WAY,
                UNION,
                &[late_60, missing],
                "⚠ Lost track of this train just now · expected at 14 St-Union Sq at 8:25 PM",
            ),
            // A trip without a train that hasn't left has all of the way to go too.
            (
                FIRST,
                None,
                UNION,
                &[waiting, unassigned, late_60],
                "Maybe 7+ min to 14 St-Union Sq · was due to leave Brooklyn Bridge-City Hall",
            ),
        ]);
    }

    /// The first line for a train that may not come never says that it will.
    #[test]
    fn headline_in_doubt() {
        headlines(&[
            (
                "Astor Pl",
                None,
                UNION,
                &[unassigned],
                "Maybe 2 min to 14 St-Union Sq · next scheduled at Astor Pl",
            ),
            (
                FIRST,
                None,
                UNION,
                &[waiting, unassigned, leaves_late],
                "Maybe 8 min to 14 St-Union Sq · was due to leave Brooklyn Bridge-City Hall",
            ),
            (
                FIRST,
                None,
                UNION,
                &[waiting, unassigned, leaves_last],
                "Maybe 8 min to 14 St-Union Sq · scheduled to leave Brooklyn Bridge-City Hall",
            ),
            (
                "14 St-Union Sq",
                None,
                UNION,
                &[unassigned, due],
                "Maybe due now at 14 St-Union Sq",
            ),
            (
                FIRST,
                None,
                Some("640"),
                &[waiting, unassigned],
                "Maybe leaves in 1 min from Brooklyn Bridge-City Hall",
            ),
            (
                FIRST,
                None,
                Some("640"),
                &[waiting, unassigned, due],
                "Was due to leave at 8:25 PM from Brooklyn Bridge-City Hall",
            ),
            (
                FIRST,
                None,
                Some("640"),
                &[ghost],
                "Was due to leave at 8:20 PM from Brooklyn Bridge-City Hall",
            ),
            (
                FIRST,
                None,
                UNION,
                &[ghost],
                "Maybe 7+ min to 14 St-Union Sq · late leaving Brooklyn Bridge-City Hall",
            ),
            (
                FIRST,
                None,
                None,
                &[ghost],
                "Was due to leave at 8:20 PM from Brooklyn Bridge-City Hall · last stop Parkchester, maybe in 46+ min",
            ),
        ]);
    }

    /// The first line for a trip with no train whose times have passed. Its schedule goes on
    /// without one, so the view doesn't say that anything is on its way, or left, or that the
    /// trip no longer stops at the rider's: it was due then, and there's no train.
    #[test]
    fn headline_without_a_train() {
        headlines(&[
            (
                FIRST,
                None,
                UNION,
                &[waiting, unassigned, due],
                "Was due at 14 St-Union Sq at 8:25 PM · no train yet",
            ),
            (
                "Astor Pl",
                None,
                UNION,
                &[unassigned, due],
                "Was due at 14 St-Union Sq at 8:25 PM · no train yet",
            ),
            (
                "Astor Pl",
                None,
                UNION,
                &[unassigned, late_59],
                "Maybe <1 min to 14 St-Union Sq · next scheduled at Astor Pl",
            ),
            (
                "Astor Pl",
                None,
                UNION,
                &[unassigned, late_60],
                "Maybe <1 min to 14 St-Union Sq · no train yet",
            ),
            (
                "14 St-Union Sq",
                None,
                UNION,
                &[unassigned, late_59],
                "Maybe due now at 14 St-Union Sq",
            ),
            (
                "14 St-Union Sq",
                None,
                UNION,
                &[unassigned, late_60],
                "Was due at 14 St-Union Sq at 8:24 PM · no train yet",
            ),
            // The stops its schedule has gone past stay, so this one was cut from the trip.
            (
                "28 St",
                None,
                UNION,
                &[unassigned, forget],
                "No longer due at 14 St-Union Sq · next scheduled at 28 St",
            ),
            (
                "28 St",
                None,
                UNION,
                &[unassigned, forget, missing],
                "⚠ Lost track of this trip just now · it was no longer due at 14 St-Union Sq",
            ),
            (
                "59 St",
                None,
                None,
                &[unassigned, late_60],
                "Next stop 59 St, was due at 8:24 PM · last stop Parkchester, maybe in 29 min",
            ),
        ]);
        let mut followed = six_near("68 St-Hunter College", None);
        unassigned(&mut followed);
        late_60(&mut followed);
        assert_eq!(
            above(&followed, None, 40)[..2],
            [
                "Next stop 68 St-Hunter College",
                "last stop, maybe in 27 min"
            ]
        );
    }

    /// The rider's stop has the name of the train's own platform also when the trip doesn't
    /// list it any more, and the station's if that has several names there, or none. In 640's
    /// station, the 6 stops at Brooklyn Bridge-City Hall, and the J at Chambers St.
    #[test]
    fn stop_that_is_gone_is_named_as_the_lines_own() {
        let line = |route: &str, station: &str, changes: &[Change]| {
            let mut followed = six_near("28 St", None);
            route.clone_into(&mut followed.trip.route);
            for change in changes {
                change(&mut followed);
            }
            let view = TripView {
                station: complex_for_stop(station),
                ..view(&followed)
            };
            headline(&view)
        };
        for (route, name) in [
            ("6", "Brooklyn Bridge-City Hall"),
            ("J", "Chambers St"),
            ("G", "Chambers St"),
        ] {
            let cases: [(&[Change], String); 3] = [
                (
                    &[forget],
                    format!("No longer due at {name} · next due at 28 St"),
                ),
                (
                    &[forget, unassigned],
                    format!("No longer due at {name} · next scheduled at 28 St"),
                ),
                (
                    &[forget, missing],
                    format!("⚠ Lost track of this train just now · it was no longer due at {name}"),
                ),
            ];
            for (changes, expected) in cases {
                assert_eq!(line(route, "640", changes), expected);
            }
        }
        // The E's platform there is called Court Sq-23 St.
        assert!(line("E", "719", &[forget]).starts_with("No longer due at Court Sq-23 St · "));
        assert!(line("G", "719", &[forget]).starts_with("No longer due at Court Sq · "));
    }

    /// The first line once the train has left the rider's stop, when it doesn't stop there
    /// any more, as far as is known, and without a station.
    #[test]
    fn headline_after_the_stop_or_without_one() {
        headlines(&[
            (
                "28 St",
                ON_THE_WAY,
                UNION,
                &[],
                "Left 14 St-Union Sq 1 min ago, at 8:23 PM · next 28 St",
            ),
            (
                "28 St",
                None,
                UNION,
                &[],
                "Left 14 St-Union Sq 1 min ago, at 8:23 PM · next due at 28 St",
            ),
            (
                "28 St",
                None,
                UNION,
                &[unassigned],
                "Maybe left 14 St-Union Sq 1 min ago, at 8:23 PM · next scheduled at 28 St",
            ),
            (
                "28 St",
                AT,
                UNION,
                &[forget],
                "No longer due at 14 St-Union Sq · at 28 St",
            ),
            (
                "59 St",
                AT,
                None,
                &[],
                "At 59 St · last stop Parkchester in 31 min",
            ),
            (
                "59 St",
                None,
                None,
                &[],
                "Next stop 59 St in 1 min · last stop Parkchester in 31 min",
            ),
            (
                "59 St",
                ON_THE_WAY,
                None,
                &[due],
                "Next stop 59 St, due now · last stop Parkchester, was due at 8:25 PM",
            ),
            (
                "Parkchester",
                ON_THE_WAY,
                None,
                &[],
                "Last stop Parkchester in 1 min",
            ),
            (
                "Parkchester",
                AT,
                None,
                &[],
                "At Parkchester · its last stop",
            ),
            (
                FIRST,
                None,
                None,
                &[waiting],
                "Leaves in 1 min from Brooklyn Bridge-City Hall · last stop Parkchester in 47 min",
            ),
            (
                "59 St",
                None,
                None,
                &[unassigned],
                "Next stop 59 St, maybe in 1 min · last stop Parkchester, maybe in 31 min",
            ),
            (
                "59 St",
                None,
                None,
                &[unassigned, due],
                "Next stop 59 St, maybe due now · last stop Parkchester, was due at 8:25 PM",
            ),
            (
                "59 St",
                None,
                None,
                &[backwards],
                "Next stop 59 St in 21 min · last stop Parkchester",
            ),
        ]);
    }

    /// The first line for a train missing from the feed says that first, then what was known
    /// that matters most to the rider, and never that it's anywhere now.
    #[test]
    fn headline_when_missing() {
        headlines(&[
            (
                "Astor Pl",
                AT,
                UNION,
                &[missing],
                "⚠ Lost track of this train just now · expected at 14 St-Union Sq at 8:28 PM",
            ),
            (
                "Astor Pl",
                None,
                UNION,
                &[missing, due],
                "⚠ Lost track of this train just now · was expected at 14 St-Union Sq at 8:25 PM",
            ),
            (
                "14 St-Union Sq",
                None,
                UNION,
                &[missing],
                "⚠ Lost track of this train just now · expected at 14 St-Union Sq at 8:26 PM",
            ),
            (
                "14 St-Union Sq",
                AT,
                UNION,
                &[missing],
                "⚠ Lost track of this train just now · last seen at 14 St-Union Sq",
            ),
            (
                "28 St",
                AT,
                UNION,
                &[missing],
                "⚠ Lost track of this train just now · it left 14 St-Union Sq at 8:23 PM",
            ),
            (
                "28 St",
                AT,
                UNION,
                &[missing, forget],
                "⚠ Lost track of this train just now · it was no longer due at 14 St-Union Sq",
            ),
            (
                "59 St",
                AT,
                None,
                &[missing],
                "⚠ Lost track of this train just now · last seen at 59 St",
            ),
            (
                "59 St",
                ON_THE_WAY,
                None,
                &[missing],
                "⚠ Lost track of this train just now · last seen between 51 St and 59 St",
            ),
            (
                "59 St",
                ON_THE_WAY,
                None,
                &[missing, forget],
                "⚠ Lost track of this train just now · last seen on its way to 59 St",
            ),
            (
                "59 St",
                None,
                None,
                &[missing],
                "⚠ Lost track of this train just now · it was next due at 59 St",
            ),
            (
                FIRST,
                None,
                None,
                &[missing, waiting],
                "⚠ Lost track of this train just now · last seen waiting to leave Brooklyn Bridge-City Hall",
            ),
            (
                FIRST,
                None,
                None,
                &[missing, waiting, unassigned],
                "⚠ Lost track of this trip just now · it was scheduled to leave Brooklyn Bridge-City Hall",
            ),
        ]);
        // How long ago counts whole minutes from when it was last in the feed.
        for (seconds, ago) in [(59, "just now"), (60, "1 min ago"), (299, "4 min ago")] {
            let mut followed = six_near("Astor Pl", AT);
            followed.status = Status::Missing;
            followed.seen_at = now() - SignedDuration::from_secs(seconds);
            let line = headline(&view(&followed));
            assert!(
                line.starts_with(&format!("⚠ Lost track of this train {ago} · ")),
                "{line}"
            );
        }
    }

    /// The next stop is `due` once its time has come, `<1` under a minute and otherwise whole
    /// minutes, rounded down; never `now`, which says the train is there. A train held with
    /// stale times stays where it's reported, with only the stop after it due, and the
    /// minutes to those after that as long as from there. Without a train, nothing is said
    /// of a stop whose time has passed, but at the rider's, when that was.
    #[test]
    fn minutes_on_the_track() {
        let mut followed = six_near("Bleecker St", AT);
        for (stop, seconds) in followed
            .trip
            .stops
            .iter_mut()
            .zip([-600, -1, 0, 1, 59, 60, 119])
        {
            stop.time = now() + SignedDuration::from_secs(seconds);
        }
        let all = TripView {
            all_stops: true,
            ..view(&followed)
        };
        let rows = track_rows(&all, 80);
        let row = |name: &str| rows.iter().find(|row| row.contains(name)).unwrap().clone();
        assert_eq!(
            [
                "Bleecker St",
                "Astor Pl",
                "14 St-Union Sq",
                "23 St-Baruch College",
                "28 St",
                "33 St",
                "Grand Central-42 St"
            ]
            .map(row),
            [
                "  6   Bleecker St                          train is here",
                "  ●   Astor Pl                   due",
                "  ◉   14 St-Union Sq              <1 min   your stop",
                "  ●   23 St-Baruch College        <1",
                "  ●   28 St                        1",
                "  ●   33 St                        1",
                "  ●   Grand Central-42 St          2",
            ]
        );
        assert!(!rows.concat().contains("now"));
        assert_eq!(all.minutes(&followed.trip.stops[0]), 0);
        assert_eq!(all.minutes(&followed.trip.stops[5]), 1);
        let mut unassigned = followed.clone();
        unassigned.trip.assigned = Some(false);
        let rows = track_rows(&view(&unassigned), 80);
        assert!(rows.contains(
            &"  ◉   14 St-Union Sq                       your stop · was due 8:25 PM".to_owned()
        ));
        // The rider's stop has no number, so the first that has one gets the unit, alone.
        assert!(rows.contains(&"  ●   33 St                        1? min".to_owned()));
        assert_eq!(rows.concat().matches(" min").count(), 1);
        // Minutes that only a broken feed gives widen their column.
        followed.trip.stops[1].time = now() + SignedDuration::from_mins(123_456);
        let rows = track_rows(&view(&followed), 80);
        assert!(rows.contains(&"  ●   Astor Pl                   123456 min".to_owned()));
        assert!(rows.contains(
            &"  ◉   14 St-Union Sq                          your stop · was due 8:25 PM".to_owned()
        ));
        for (stop, seconds) in followed.trip.stops.iter_mut().zip([0, 59, 60]) {
            stop.time = now() + SignedDuration::from_secs(seconds);
        }
        assert_eq!(
            track_rows(&view(&followed), 80)[8],
            "  ●   Astor Pl                    <1"
        );
    }

    /// The minutes shown for the first stops ahead of a train at Bleecker St, or on its way
    /// there, due `ahead` seconds from now each, with every stop shown: `5 min` where the
    /// unit is.
    fn shown(
        position: Option<Position>,
        assigned: bool,
        station: Option<&str>,
        ahead: [i64; 7],
    ) -> Vec<String> {
        let mut followed = six_near("Bleecker St", position);
        followed.trip.assigned = Some(assigned);
        followed.trip.stops.truncate(7);
        for (stop, seconds) in followed.trip.stops.iter_mut().zip(ahead) {
            stop.time = now() + SignedDuration::from_secs(seconds);
        }
        let view = TripView {
            station: station.and_then(complex_for_stop),
            all_stops: true,
            ..view(&followed)
        };
        let rows = track_rows(&view, 80);
        let rows = rows.iter().skip_while(|row| !row.contains("Bleecker St"));
        // Every other row is a piece of track.
        rows.step_by(2)
            .map(|row| {
                let minutes: String = row.chars().skip(33).take(8).collect();
                minutes.trim().to_owned()
            })
            .collect()
    }

    /// `minutes` in seconds.
    fn mins(minutes: [i64; 7]) -> [i64; 7] {
        minutes.map(|minutes| minutes * 60)
    }

    /// The minutes of the first stops ahead of a train whose times go down along its trip,
    /// `ahead` seconds from now each: those that can't be true with the rider's stop's, or
    /// without one with the next's, aren't shown.
    #[test]
    fn minutes_never_go_down_along_the_track() {
        let shown = |position, station, ahead| shown(position, true, station, ahead);
        // The rider's stop is the third.
        assert_eq!(
            shown(ON_THE_WAY, UNION, mins([1, 9, 5, 6, 3, 4, 8])),
            ["1", "", "5 min", "6", "", "", "8"]
        );
        assert_eq!(
            shown(ON_THE_WAY, UNION, mins([7, 2, 5, 5, 5, 4, 5])),
            ["", "2", "5 min", "5", "5", "", "5"]
        );
        // Less than a minute the wrong way doesn't show, so it doesn't matter.
        assert_eq!(
            shown(ON_THE_WAY, UNION, [60, 119, 100, 90, 60, 59, 120]),
            ["1", "1", "1 min", "1", "1", "", "2"]
        );
        // With no minutes at the rider's stop, or none picked, the next stop's count.
        assert_eq!(
            shown(ON_THE_WAY, UNION, mins([4, 3, -5, 4, 3, 5, 6])),
            ["4 min", "", "", "4", "", "5", "6"]
        );
        assert_eq!(
            shown(ON_THE_WAY, None, mins([4, 3, 5, 4, 6, 7, 8])),
            ["4 min", "", "5", "", "6", "7", "8"]
        );
        // The time of a stop the train is at says nothing of those after it.
        assert_eq!(
            shown(AT, UNION, mins([9, 1, 2, 3, 4, 5, 6])),
            ["", "1", "2 min", "3", "4", "5", "6"]
        );
        assert_eq!(
            shown(AT, None, mins([9, 1, 2, 3, 4, 5, 6])),
            ["", "1 min", "2", "3", "4", "5", "6"]
        );
    }

    /// Without a train, times stay the feed's, as it may never leave: only the next stop can
    /// be due, for a minute, and the trip isn't seconds from a stop beyond one it's late for,
    /// though the rider's stop keeps what the feed says.
    #[test]
    fn times_passed_without_a_train() {
        let shown = |ahead| {
            let shown = shown(None, false, UNION, ahead).join(",");
            shown.replace('?', "")
        };
        assert_eq!(shown([-59, -58, -57, 0, 60, 120, 180]), "due,,,,1 min,2,3");
        assert_eq!(shown([-50, -30, -10, 10, 59, 60, 90]), "due,,,,,1 min,1");
        assert_eq!(shown([-50, -30, 10, 20, 59, 60, 90]), "due,,<1 min,,,1,1");
        assert_eq!(
            shown([-50, 10, 20, 59, 60, 70, 90]),
            "due,<1,<1 min,<1,1,1,1"
        );
        assert_eq!(
            shown([-59, 60, 120, 180, 240, 300, 360]),
            "due,1,2 min,3,4,5,6"
        );
        assert_eq!(
            shown([-60, 60, 120, 180, 240, 300, 360]),
            ",1,2 min,3,4,5,6"
        );
        // At the rider's stop, when that was, instead.
        let mut followed = six_near("14 St-Union Sq", None);
        unassigned(&mut followed);
        for (change, expected) in [
            (late_59 as Change, "            due?      your stop"),
            (late_60, "                      your stop · was due 8:24 PM"),
        ] {
            change(&mut followed);
            let rows = track_rows(&view(&followed), 80);
            let row = rows.iter().find(|row| row.contains(YOUR)).unwrap();
            assert_eq!(*row, format!("  ◉   14 St-Union Sq {expected}"));
        }
    }

    /// Once a train is overdue for what it does next, the times after that count from now,
    /// so the minutes don't run down while it stands still. From a minute late on, each has
    /// a `+`, but for under a minute, where at least that says nothing.
    #[test]
    fn minutes_of_a_late_train() {
        let shown = |position, ahead: [i64; 7]| shown(position, true, UNION, ahead).join(",");
        // The same as when the next stop's time came, whatever has gone by since.
        assert_eq!(
            shown(ON_THE_WAY, mins([0, 1, 2, 3, 4, 5, 6])),
            "due,1,2 min,3,4,5,6"
        );
        assert_eq!(
            shown(ON_THE_WAY, [-59, 1, 61, 121, 181, 241, 301]),
            "due,1,2 min,3,4,5,6"
        );
        assert_eq!(
            shown(ON_THE_WAY, [-60, 0, 60, 120, 180, 240, 300]),
            "due,1+,2+ min,3+,4+,5+,6+"
        );
        assert_eq!(
            shown(None, mins([-9, -8, -7, -6, -5, -4, -3])),
            "due,1+,2+ min,3+,4+,5+,6+"
        );
        assert_eq!(
            shown(ON_THE_WAY, [-60, -30, -1, 0, 60, 120, 180]),
            "due,<1,<1 min,1+,2+,3+,4+"
        );
        // At a stop, what it does next is reach the one after.
        assert_eq!(shown(AT, mins([-9, 1, 2, 3, 4, 5, 6])), ",1,2 min,3,4,5,6");
        assert_eq!(
            shown(AT, mins([-9, -5, -4, -3, -2, -1, 0])),
            ",due,1+ min,2+,3+,4+,5+"
        );
        // Times that go down along the track still give nothing.
        assert_eq!(
            shown(ON_THE_WAY, mins([-2, 0, -3, -1, 1, 0, 2])),
            "due,2+ min,,,3+,,4+"
        );
    }

    /// While the feeds can't be reached, a train that was on time isn't taken for late, nor
    /// one that was late for standing still ever since: the times run on.
    #[test]
    fn lateness_is_as_last_seen() {
        let seen = |seconds, late_by| {
            let mut followed = six_near("Astor Pl", ON_THE_WAY);
            late(&mut followed, late_by + seconds);
            followed.seen_at = now() - SignedDuration::from_secs(seconds);
            headline(&view(&followed))
        };
        // Due in a second when last seen, 59 s ago, and an hour ago.
        assert_eq!(
            seen(59, -1),
            "1 min to 14 St-Union Sq · left Bleecker St, next Astor Pl"
        );
        assert_eq!(
            seen(3600, -1),
            "Was due at 14 St-Union Sq at 7:26 PM · left Bleecker St, next Astor Pl"
        );
        // Two minutes late then.
        assert_eq!(
            seen(30, 120),
            "1+ min to 14 St-Union Sq · late reaching Astor Pl"
        );
        assert_eq!(
            seen(90, 120),
            "1+ min to 14 St-Union Sq · late reaching Astor Pl"
        );
        assert_eq!(
            seen(120, 120),
            "<1 min to 14 St-Union Sq · late reaching Astor Pl"
        );
    }

    /// At its first stop, a late train's minutes have their `+`; those of one that may not
    /// come, their `?` alone.
    #[test]
    fn minutes_of_a_train_late_leaving() {
        let row = |changes: &[Change], width| {
            let mut followed = six(0, None, 0);
            for change in changes {
                change(&mut followed);
            }
            let rows = track_rows(&view(&followed), width);
            rows.into_iter().find(|row| row.contains(YOUR)).unwrap()
        };
        assert_eq!(
            row(&[waiting, late_59], 80),
            "  ◉   14 St-Union Sq               7 min   your stop"
        );
        assert_eq!(
            row(&[waiting, late_60], 80),
            "  ◉   14 St-Union Sq               7+ min  your stop"
        );
        assert_eq!(
            row(&[waiting, late_60], 40),
            "  ◉   14 St-Union Sq   7+ min  your stop"
        );
        // Once it's gone from the feed, there are none, and nothing makes room for a `+`.
        let mut on_time = six(0, Some(Position::NotStarted), 0);
        missing(&mut on_time);
        let mut gone = on_time.clone();
        late_60(&mut gone);
        let names = |followed: &Followed| {
            let rows = track_rows(&view(followed), 40);
            rows.iter().find(|row| row.contains("23 St")).cloned()
        };
        assert_eq!(names(&gone), names(&on_time));
        assert_eq!(
            row(&[ghost], 80),
            "  ◉   14 St-Union Sq               7? min  your stop"
        );
    }

    /// The badge of any width has the track under it, and the names line up.
    #[test]
    fn track_is_aligned_for_every_badge() {
        for (route, express, node, name) in [
            ("6", false, 2, 6),
            ("6", true, 2, 7),
            ("S", false, 2, 6),
            ("SIR", false, 3, 8),
            ("?", false, 2, 6),
            ("ABCD", false, 3, 9),
            ("ABCD", true, 4, 10),
        ] {
            for position in [AT, ON_THE_WAY] {
                let mut followed = six_near("Astor Pl", position);
                route.clone_into(&mut followed.trip.route);
                followed.trip.express = express;
                for row in track_rows(&view(&followed), 80) {
                    let at = |c: char| row.chars().position(|x| x == c);
                    let glyph = ['○', '●', '◉', '│', '┊'].into_iter().find_map(at);
                    let badge = badge(route, express);
                    if let Some(glyph) = glyph {
                        assert_eq!(glyph, node, "{row:?}");
                    } else {
                        assert!(row.starts_with(&format!(" {}  ", badge.text())), "{row:?}");
                    }
                    assert!((2..=1 + badge.width()).contains(&node));
                    if at('│').is_none() {
                        assert_ne!(row.chars().nth(name), Some(' '), "{row:?}");
                        assert_eq!(row.chars().nth(name - 1), Some(' '), "{row:?}");
                    }
                }
            }
        }
    }

    /// The colors, as escape codes: the badge as on a board, stops ahead and their track in
    /// its color, the rider's stop in bold, and what the train has left dim.
    #[test]
    fn colors() {
        let followed = six_near("Astor Pl", ON_THE_WAY);
        let lines = view(&followed).draw(80);
        let codes = |line: usize, mode| lines[line].render(mode).replace('\u{1b}', "^");
        for (line, expected) in [
            (
                1,
                "^[1m2 min^[0m to 14 St-Union Sq · left Bleecker St, next Astor Pl",
            ),
            (8, "  ^[2m│^[0m"),
            (9, "  ^[2m○^[0m   ^[2mBleecker St^[0m"),
            (
                10,
                " ^[1m^[38;2;255;255;255m^[48;2;0;147;60m 6 ^[0m  ^[2mon its way^[0m",
            ),
            (
                11,
                "  ^[38;2;0;147;60m●^[0m   Astor Pl                     1",
            ),
            (12, "  ^[38;2;0;147;60m│^[0m"),
            (
                13,
                "  ^[1m^[38;2;0;147;60m◉^[0m   ^[1m14 St-Union Sq^[0m             ^[1m  2 min^[0m   \
                 ^[1myour stop^[0m",
            ),
            (17, "  ^[2m┊^[0m   ^[2m22 stops not shown^[0m"),
            (
                18,
                "  ^[38;2;0;147;60m●^[0m   Parkchester                 41       ^[2mlast stop^[0m",
            ),
        ] {
            assert_eq!(codes(line, ColorMode::TrueColor), expected);
        }
        // In 256 colors, the track is the badge's green.
        assert_eq!(codes(12, ColorMode::Ansi256), "  ^[38;5;28m│^[0m");
        assert!(codes(10, ColorMode::Ansi256).contains("^[48;5;28m"));
        // At a stop, the train's is in bold; the rider's, once left, is dim like the others.
        let followed = six_near("23 St-Baruch College", AT);
        let lines = view(&followed).draw(80);
        assert_eq!(
            lines[13]
                .render(ColorMode::TrueColor)
                .replace('\u{1b}', "^"),
            "  ^[2m○^[0m   ^[2m14 St-Union Sq^[0m                       \
             ^[2myour stop · left 8:25 PM^[0m"
        );
        // The track up to the train is behind it, and dim; the track after it isn't.
        let rail = |line: usize| lines[line].spans()[1].style();
        assert_eq!(rail(14), Style::new().dimmed());
        let followed = six_near("Astor Pl", AT);
        let ahead = view(&followed).draw(80);
        assert_eq!(ahead[12].spans()[1].style(), line_style("6"));
        let name = &lines[15].spans()[3];
        assert_eq!(
            (name.text(), name.style()),
            ("23 St-Baruch College", Style::new().bold())
        );
    }

    /// `train is here` is the main thing its row says, so it isn't dim, at the rider's stop
    /// or another. What says less of where the train is now stays dim.
    #[test]
    fn train_is_here_is_not_dim() {
        let style = |followed: &Followed, words: &str| {
            let rows = view(followed).track().draw(80);
            let mut spans = rows.iter().flat_map(Text::spans);
            // What's before the words in the same style is in the same span.
            let span = spans.find(|span| span.text().ends_with(words));
            span.unwrap().style()
        };
        let (plain, dim) = (Style::new(), Style::new().dimmed());
        for name in ["Astor Pl", "14 St-Union Sq"] {
            let mut followed = six_near(name, AT);
            assert_eq!(style(&followed, "train is here"), plain);
            followed.status = Status::Missing;
            assert_eq!(style(&followed, "last seen here"), dim);
        }
        let on_the_way = six_near("Astor Pl", ON_THE_WAY);
        assert_eq!(style(&on_the_way, "on its way"), dim);
        let waiting = six(0, Some(Position::NotStarted), 0);
        assert_eq!(style(&waiting, "waiting to leave"), dim);
    }

    /// Where the train and each stop are on the screen, by line, as that's what a rider's
    /// eye keeps: the stops' names, and the folds' sizes.
    struct Drawn {
        /// The line of each stop shown.
        stops: Vec<(&'static str, usize)>,
        /// The line the train is on.
        train: usize,
        /// How many stops each fold stands for.
        folds: Vec<usize>,
    }

    impl Drawn {
        /// Reads `view` as drawn, `width` columns wide, checking that there's one train, and
        /// that there's one blank line above the track.
        fn of(view: &TripView, width: usize) -> Self {
            let mut drawn = Drawn {
                stops: Vec::new(),
                train: 0,
                folds: Vec::new(),
            };
            let mut trains = 0;
            let names = uptown();
            let (start, rows) = track_at(view, width);
            let lines = plain(view, width);
            assert_eq!(lines[start - 1], "");
            assert_ne!(lines[start - 2], "");
            assert_ne!(rows[0], "");
            for (row, text) in (start..).zip(&rows) {
                let text: Vec<char> = text.chars().collect();
                if text.len() < 6 {
                    continue;
                }
                let words: String = text[6..].iter().collect();
                let words = words.split("  ").next().unwrap();
                if text[2] == '6' {
                    drawn.train = row;
                    trains += 1;
                }
                if text[2] == '┊' {
                    let hidden = words.strip_suffix(" stops not shown").unwrap();
                    drawn.folds.push(hidden.parse().unwrap());
                } else if let Some((_, name)) =
                    names.iter().find(|stop| match words.strip_suffix('…') {
                        Some(cut) => stop.1.starts_with(cut),
                        None => stop.1 == words,
                    })
                {
                    drawn.stops.push((name, row));
                }
            }
            assert_eq!(trains, 1);
            drawn
        }

        /// The line of the stop called `name`.
        fn row(&self, name: &str) -> Option<usize> {
            self.stops
                .iter()
                .find(|(shown, _)| *shown == name)
                .map(|&(_, row)| row)
        }
    }

    /// The rule that rows hold still, over whole trips: on its way to a stop, at it, on its
    /// way to the next, for every stop the rider may be at and for a train first seen at
    /// its first stop or further along. From when it's at the 4th stop before the rider's
    /// to when it leaves the 3rd after, every stop from the 4th before to the rider's stays
    /// on its line of the screen, and the train moves down through them. Those after it
    /// move down one line each time the train leaves for the next, as it takes one itself,
    /// so not as it arrives; with every stop shown, nothing ever moves. Farther away, the
    /// rows change as it leaves a stop but not as it arrives, and once it has left two, so
    /// that those before the last are a stop or a fold, the rider's stays where it is. So it
    /// does once the train is past.
    /// The headline takes as many lines throughout, so all this is true of a narrow terminal
    /// too, where it takes two.
    #[test]
    fn rows_hold_still() {
        let count = uptown().len();
        for width in [40, 50, 56, 60, 80] {
            for since in [0, 3] {
                for picked in (since..count).map(Some).chain([None]) {
                    // It starts at the first stop, or is found on its way there.
                    for waits in [true, false] {
                        holds_still(width, since, waits, picked, false);
                        if width == 80 {
                            holds_still(width, since, waits, picked, true);
                        }
                    }
                }
            }
        }
    }

    /// Checks one trip for [`rows_hold_still`]: first seen on its way to the stop `since`
    /// of [`uptown`], or where it starts, waiting to leave it; followed from the stop
    /// `picked`.
    fn holds_still(
        width: usize,
        since: usize,
        waits: bool,
        picked: Option<usize>,
        all_stops: bool,
    ) {
        let stops = uptown();
        let mut near: Option<Drawn> = None;
        let mut far: Option<usize> = None;
        let mut past: Option<usize> = None;
        let mut before: Option<Drawn> = None;
        let mut first = None;
        for next in since..stops.len() {
            let starts = [Some(Position::NotStarted)];
            let positions: &[_] = if waits && next == since {
                &starts
            } else {
                &[ON_THE_WAY, AT]
            };
            for &position in positions {
                let context =
                    format!("{width} {since} {waits} {picked:?} {all_stops} {next} {position:?}");
                let mut followed = six(next, position, since);
                followed.started_earlier = !waits;
                let mut view = view(&followed);
                view.all_stops = all_stops;
                view.station = picked
                    .and_then(|picked| complex_for_stop(stops[picked].0.trim_end_matches('N')));
                let drawn = Drawn::of(&view, width);

                // The train is at the stop, or on the row before it.
                let row = drawn.row(stops[next].1).unwrap();
                let on_the_way = usize::from(position == ON_THE_WAY);
                assert_eq!(drawn.train + on_the_way, row, "{context}");
                // Every stop known is shown or counted, and none is folded alone.
                let folded: usize = drawn.folds.iter().sum();
                assert_eq!(since + drawn.stops.len() + folded, stops.len(), "{context}");
                assert!(drawn.folds.iter().all(|&hidden| hidden > 1), "{context}");
                assert!(!all_stops || folded == 0, "{context}");
                assert_eq!(drawn.stops.last().unwrap().0, stops.last().unwrap().1);

                // As it arrives, nothing moves.
                if position == AT && picked.is_none_or(|picked| next + 4 != picked) {
                    assert_eq!(before.as_ref().unwrap().stops, drawn.stops, "{context}");
                }
                if all_stops {
                    let first = first.get_or_insert_with(|| drawn.stops.clone());
                    assert_eq!(*first, drawn.stops, "{context}");
                }
                if let Some(picked) = picked {
                    let row = drawn.row(stops[picked].1).unwrap();
                    if next > picked + 3 {
                        assert_eq!(*past.get_or_insert(row), row, "{context}");
                    } else if next + 4 > picked || (next + 4 == picked && position != ON_THE_WAY) {
                        let near = near.get_or_insert_with(|| Drawn::of(&view, width));
                        let first = picked.saturating_sub(4).max(since);
                        let last = (picked + 3).min(stops.len() - 1);
                        for (stop, (_, name)) in stops.iter().enumerate().take(last + 1).skip(first)
                        {
                            // How many stops the train has left for, from the rider's to
                            // this one.
                            let moved = if all_stops {
                                0
                            } else {
                                stop.min(next).saturating_sub(picked)
                            };
                            assert_eq!(
                                drawn.row(name).unwrap(),
                                near.row(name).unwrap() + moved,
                                "{context} {name}"
                            );
                        }
                    } else if !all_stops && next > since + 1 {
                        assert_eq!(*far.get_or_insert(row), row, "{context}");
                    }
                }
                before = Some(drawn);
            }
        }
    }

    /// The rider's stop stays on its line from before the train leaves the first stop, at any
    /// width, also where the names are so short that what's said there is the longest: on the
    /// 42 St shuttle, whose first stop is the one before the rider's.
    #[test]
    fn rows_hold_still_as_the_train_starts() {
        let shuttle = |from: &str, to: &str, next: usize, position| {
            let mut followed = six(next, position, 0);
            followed.trip.stops.truncate(2 - next);
            let stops = [from, to].map(|stop| known_stop(stop).unwrap());
            for (stop, known) in followed.trip.stops.iter_mut().zip(&stops[next..]) {
                (stop.stop_id, stop.name) = *known;
            }
            for (stop, known) in followed.passed.iter_mut().zip(stops) {
                (stop.stop_id, stop.name) = known;
            }
            followed
        };
        let waiting = Some(Position::NotStarted);
        for (from, to) in [("901S", "902S"), ("902N", "901N")] {
            for width in NARROWEST..=80 {
                let mut rows = Vec::new();
                for (next, position, seconds) in [
                    (0, waiting, -600),
                    (0, waiting, 30),
                    (0, waiting, 600),
                    (1, ON_THE_WAY, -90),
                    (1, ON_THE_WAY, 90),
                    (1, AT, 0),
                ] {
                    let mut followed = shuttle(from, to, next, position);
                    late(&mut followed, seconds);
                    let view = TripView {
                        station: complex_for_stop(&to[..3]),
                        ..view(&followed)
                    };
                    let lines = plain(&view, width);
                    rows.push(lines.iter().rposition(|line| line.contains(YOUR)).unwrap());
                }
                assert!(
                    rows.iter().all(|row| *row == rows[0]),
                    "{to} {width} {rows:?}"
                );
            }
        }
    }

    /// What's above the first stop known, where it's the first shown: a blank line, always, and
    /// under it, for a train found on its way there, first the train and then the track it
    /// came by, so that the stop keeps its line. That stays once the train has left, near the
    /// rider's stop and with every stop shown. A trip that starts at that stop has no track
    /// before it.
    #[test]
    fn above_the_first_stop() {
        let top = |next, position, earlier, station: Option<&str>, all_stops| {
            let mut followed = six(next, position, 0);
            followed.started_earlier = earlier;
            let view = TripView {
                station: station.and_then(complex_for_stop),
                all_stops,
                ..view(&followed)
            };
            let lines = plain(&view, 80);
            assert_ne!(lines[1], "");
            let top = lines[2..5].iter().map(|line| {
                let words = line.split("   ").filter(|part| !part.trim().is_empty());
                words.take(2).map(str::trim).collect::<Vec<_>>().join(" ")
            });
            top.collect::<Vec<_>>().join("/")
        };
        // 86 St is far from the first stop, and Bleecker St near.
        for station in [Some("626"), Some("637"), None] {
            for all_stops in [false, true] {
                let top =
                    |next, position, earlier| top(next, position, earlier, station, all_stops);
                assert_eq!(
                    top(0, Some(Position::NotStarted), false),
                    "/6 Brooklyn Bridge-City Hall/│"
                );
                assert_eq!(
                    top(1, ON_THE_WAY, false),
                    "/○ Brooklyn Bridge-City Hall/6 on its way"
                );
                assert_eq!(
                    top(0, ON_THE_WAY, true),
                    "/6 on its way/● Brooklyn Bridge-City Hall"
                );
                assert_eq!(top(0, AT, true), "/│/6 Brooklyn Bridge-City Hall");
                let left = if station == Some("637") || all_stops {
                    "/│/○ Brooklyn Bridge-City Hall"
                } else {
                    "/○ Brooklyn Bridge-City Hall/6 on its way"
                };
                assert_eq!(top(1, ON_THE_WAY, true), left);
            }
        }
        // The train's own row isn't against the warning above it.
        let mut followed = six(3, None, 3);
        unassigned(&mut followed);
        assert_eq!(
            plain(&view(&followed), 80)[2..5],
            [
                format!("⚠ {UNASSIGNED_WARNING}").as_str(),
                "",
                "  6   no train yet"
            ]
        );
    }

    /// A train found with a few stops behind it, as one picked near the rider's stop
    /// usually is: the first of them is at the top, and the rows hold still from there as it
    /// moves on.
    #[test]
    fn found_past_the_first_stop() {
        let since = place_of("Spring St");
        let mut rows = Vec::new();
        for (name, position) in [
            ("Astor Pl", ON_THE_WAY),
            ("Astor Pl", AT),
            ("14 St-Union Sq", ON_THE_WAY),
            ("14 St-Union Sq", AT),
        ] {
            let mut followed = six(place_of(name), position, since);
            for stop in &mut followed.passed[..2] {
                stop.left_at = None;
            }
            followed.started_earlier = false;
            let view = view(&followed);
            assert_eq!(track_rows(&view, 80)[0], "  ○   Spring St");
            rows.push(Drawn::of(&view, 80).stops);
        }
        assert_eq!(rows[0].len(), 8, "{:?}", rows[0]);
        for later in &rows[1..] {
            assert_eq!(later, &rows[0]);
        }
    }

    /// Few stops left, down to none: each is shown, with no fold, and the last is marked.
    #[test]
    fn few_stops_left() {
        let followed = six(uptown().len() - 3, ON_THE_WAY, uptown().len() - 4);
        let station = |stop| TripView {
            station: stop,
            ..view(&followed)
        };
        assert_eq!(
            track_rows(&station(complex_for_stop("608")), 80),
            [
                "  │",
                "  ○   Elder Av",
                "  6   on its way",
                "  ●   Morrison Av-Soundview    1",
                "  │",
                "  ●   St Lawrence Av           2",
                "  │",
                "  ◉   Parkchester              4 min   your stop · last stop",
            ]
        );
        assert_eq!(
            track_rows(&station(None), 80)[2..],
            [
                "  ●   Morrison Av-Soundview    1 min",
                "  │",
                "  ●   St Lawrence Av           2",
                "  ●   Parkchester              4       last stop",
            ]
        );
        let two = six(uptown().len() - 2, AT, uptown().len() - 2);
        assert_eq!(
            track_rows(&view(&two), 80),
            [
                "  │",
                "  6   St Lawrence Av            train is here",
                "  │",
                "  ●   Parkchester       2 min   last stop",
            ]
        );
        let one = six(uptown().len() - 1, ON_THE_WAY, uptown().len());
        assert_eq!(
            track_rows(&view(&one), 80),
            ["  6   on its way", "  ●   Parkchester    1 min   last stop",]
        );
        // None: a trip whose stops the feed gives no times for.
        let mut none = six(5, None, 4);
        none.trip.stops.clear();
        let drawn = view(&none);
        assert_eq!(headline(&drawn), "No longer due at 14 St-Union Sq");
        assert_eq!(
            track_rows(&drawn, 80),
            ["  ○   Astor Pl", "  6   position unknown"]
        );
        none.passed.clear();
        let nothing = TripView {
            station: None,
            ..view(&none)
        };
        assert_eq!(
            headline(&nothing),
            "No stops ahead of this train in the MTA's data"
        );
        assert_eq!(track_rows(&nothing, 80), ["  6   position unknown"]);
        none.status = Status::Ended;
        assert_eq!(headline(&view(&none)), "This train's trip is over");
    }

    /// A position the feed doesn't give is never made up: the train is before its next stop
    /// with `position unknown`, whether or not the stops it left are known, and still once
    /// it's missing.
    #[test]
    fn position_unknown() {
        for since in [0, place_of("Astor Pl")] {
            let mut followed = six(place_of("Astor Pl"), None, since);
            let rows = track_rows(&view(&followed), 80);
            let train = rows
                .iter()
                .position(|row| row == "  6   position unknown")
                .unwrap();
            assert!(rows[train + 1].starts_with("  ●   Astor Pl"));
            assert_eq!(train == 0, since > 0);
            followed.status = Status::Missing;
            let lines = plain(&view(&followed), 80);
            assert!(!lines.concat().contains("last seen"), "{lines:?}");
            assert!(lines.contains(&"  6   position unknown".to_owned()));
        }
    }

    /// Of a stop served twice, one is the rider's: the next time it's ahead, or once
    /// there's none, the last time it was left.
    #[test]
    fn a_stop_served_twice() {
        let twice = |next: usize| {
            let mut followed = six(next, AT, 0);
            // Stops at 14 St-Union Sq again two stops later.
            let again = place_of("28 St");
            let (stop_id, name) = uptown()[place_of("14 St-Union Sq")];
            if let Some(stop) = followed.passed.get_mut(again) {
                (stop.stop_id, stop.name) = (stop_id, name);
            } else {
                let stop = &mut followed.trip.stops[again - next];
                (stop.stop_id, stop.name) = (stop_id, name);
            }
            let rows = track_rows(&view(&followed), 80);
            let named: Vec<String> = rows
                .into_iter()
                .filter(|row| row.contains("14 St-Union Sq"))
                .collect();
            (headline(&view(&followed)), named)
        };
        let first = place_of("14 St-Union Sq");
        assert_eq!(
            twice(first - 1),
            (
                "2 min to 14 St-Union Sq · at Astor Pl".to_owned(),
                vec![
                    "  ◉   14 St-Union Sq               2 min   your stop".to_owned(),
                    "  ●   14 St-Union Sq               5".to_owned(),
                ]
            )
        );
        assert_eq!(
            twice(first + 1),
            (
                "2 min to 14 St-Union Sq · at 23 St-Baruch College".to_owned(),
                vec![
                    "  ○   14 St-Union Sq".to_owned(),
                    "  ◉   14 St-Union Sq               2 min   your stop".to_owned(),
                ]
            )
        );
        assert_eq!(
            twice(first + 3),
            (
                "Left 14 St-Union Sq just now, at 8:25 PM · at 33 St".to_owned(),
                vec![
                    "  ○   14 St-Union Sq".to_owned(),
                    "  ○   14 St-Union Sq                       your stop · left 8:25 PM"
                        .to_owned()
                ]
            )
        );
    }

    /// The lines between the header and the track.
    fn above(followed: &Followed, station: Option<&str>, width: usize) -> Vec<String> {
        let view = TripView {
            station: station.and_then(complex_for_stop),
            ..view(followed)
        };
        let (start, _) = track_at(&view, width);
        plain(&view, width)[1..start].to_vec()
    }

    /// The headline takes one line where it always fits on one, and otherwise two: the train's
    /// place on the second, in full if it fits; and if a name is too long for that, cut at the
    /// end. A number, its unit and `ago` stay on
    /// one line, and so does a time of day.
    #[test]
    fn headline_lines() {
        let (near, there) = (six_near("Astor Pl", ON_THE_WAY), six_near("Astor Pl", AT));
        assert_eq!(
            above(&near, UNION, 66),
            [
                "2 min to 14 St-Union Sq · left Bleecker St, next Astor Pl",
                ""
            ]
        );
        assert_eq!(
            above(&six_near("Astor Pl", None), UNION, 66),
            ["2 min to 14 St-Union Sq", "next due at Astor Pl", ""]
        );
        assert_eq!(
            above(&near, UNION, 60),
            [
                "2 min to 14 St-Union Sq",
                "left Bleecker St, next Astor Pl",
                ""
            ]
        );
        assert_eq!(
            above(&there, Some("636"), 40),
            ["At Astor Pl now", "the train is at your stop", ""]
        );
        // Below 25 columns, there's no room for that.
        assert_eq!(
            above(&there, Some("636"), 24)[1..],
            ["At Astor Pl now", "", ""]
        );
        let mut left = six_near("23 St-Baruch College", ON_THE_WAY);
        assert_eq!(
            above(&left, UNION, 40),
            [
                "Left 14 St-Union Sq just now, at 8:25 PM",
                "next 23 St-Baruch College",
                ""
            ]
        );
        assert_eq!(
            above(&near, None, 50),
            [
                "Next stop Astor Pl in 1 min",
                "last stop Parkchester in 41 min",
                ""
            ]
        );
        let mut first = six(0, AT, 0);
        first.trip.at_first_stop = true;
        assert_eq!(
            above(&first, UNION, 40),
            [
                "8 min to 14 St-Union Sq",
                "leaves its first stop in 1 min",
                ""
            ]
        );
        unassigned(&mut first);
        assert_eq!(
            above(&first, UNION, 40)[..2],
            [
                "Maybe 8 min to 14 St-Union Sq",
                "scheduled to leave in 1 min"
            ]
        );
        // Names as long as a line, which only the next stop's gives way to.
        left.passed.last_mut().unwrap().name = "Jamaica Center-Parsons/Archer";
        left.trip.stops[0].name = "Sutphin Blvd-Archer Av-JFK Airport";
        assert_eq!(
            above(&left, UNION, 40),
            [
                "Left Jamaica Center-Parsons/Archer just",
                "now · next Sutphin Blvd-Archer Av-JFK…",
                ""
            ]
        );
    }

    /// Where the headline takes two lines, neither is blank when one says it all, or there
    /// would be two blank lines above the track: the second says where that is for the rider.
    #[test]
    fn headline_said_again() {
        let lines = |followed: &Followed, station, width| {
            let [first, second, blank] = above(followed, station, width).try_into().unwrap();
            assert_eq!(blank, "", "{first}");
            (first, second)
        };
        let astor = Some("636");
        let check = |followed: &Followed, station, first: &str, second: &str| {
            let expected = (first.to_owned(), second.to_owned());
            assert_eq!(lines(followed, station, 40), expected);
        };
        let mut coming = six_near("Astor Pl", ON_THE_WAY);
        due(&mut coming);
        check(&coming, astor, "Due now at Astor Pl", "left Bleecker St");
        coming.passed.clear();
        check(&coming, astor, "Due now at Astor Pl", "your stop is next");
        late(&mut coming, 60);
        check(
            &coming,
            astor,
            "Was due at Astor Pl at 8:24 PM",
            "your stop is next",
        );
        // Due where it's going while it's still at the stop before.
        let mut before = six_near("Bleecker St", AT);
        before.trip.stops[1].time = now();
        check(&before, astor, "Due now at Astor Pl", "at Bleecker St");

        let waiting = six(0, Some(Position::NotStarted), 0);
        let (first, second) = lines(&waiting, Some("640"), 50);
        assert_eq!(first, "Leaves in 1 min from Brooklyn Bridge-City Hall");
        assert_eq!(second, "your stop is its first");

        let last = six(uptown().len() - 1, AT, 0);
        check(&last, None, "At Parkchester", "its last stop");
        let last = six(uptown().len() - 1, ON_THE_WAY, 0);
        check(
            &last,
            None,
            "Last stop Parkchester in 1 min",
            "left St Lawrence Av",
        );
    }

    /// A late train's headline keeps its minutes and that it's late, on two lines or one:
    /// what doesn't fit is the names the track has too.
    #[test]
    fn headline_lines_when_late() {
        let lines = |next, position, station, changes: &[Change], width| {
            let mut followed = six_near(next, position);
            for change in changes {
                change(&mut followed);
            }
            let mut lines = above(&followed, station, width);
            assert_eq!(lines.pop().as_deref(), Some(""));
            lines
        };
        let far = Some("626");
        assert_eq!(
            lines("14 St-Union Sq", ON_THE_WAY, far, &[late_60], 40),
            ["13+ min to 86 St", "late reaching 14 St-Union Sq"]
        );
        assert_eq!(
            lines("Astor Pl", AT, far, &[held], 40),
            ["13+ min to 86 St", "late leaving Astor Pl"]
        );
        assert_eq!(
            lines(FIRST, None, far, &[waiting, late_60], 40),
            ["21+ min to 86 St", "late leaving Brooklyn Bridge-City Hall"]
        );
        // On the narrowest that has one line, what's said in full is a little too long.
        assert_eq!(
            lines("68 St-Hunter College", ON_THE_WAY, far, &[late_60], 54),
            ["3+ min to 86 St · late reaching 68 St-Hunter College"]
        );
        assert_eq!(
            lines(FIRST, None, far, &[waiting, late_60], 54),
            ["21+ min to 86 St · late leaving"]
        );
        let long: Change = |followed| {
            followed.trip.stops[0].name = "Jamaica Center-Parsons/Archer";
        };
        assert_eq!(
            lines("Astor Pl", ON_THE_WAY, far, &[late_60, long], 58),
            ["15+ min to 86 St · late to Jamaica Center-Parsons/Archer"]
        );
        // Once it has left the rider's stop, that says more than being late.
        assert_eq!(
            lines("23 St-Baruch College", ON_THE_WAY, UNION, &[late_60], 63),
            ["Left 14 St-Union Sq just now · next 23 St-Baruch College"]
        );
        // The rider's stop is the one it's late for.
        assert_eq!(
            lines("14 St-Union Sq", ON_THE_WAY, UNION, &[late_60], 40),
            ["Was due at 14 St-Union Sq at 8:24 PM", "left Astor Pl"]
        );
        // Without a station.
        assert_eq!(
            lines("68 St-Hunter College", ON_THE_WAY, None, &[late_60], 40),
            [
                "Next stop 68 St-Hunter College, late",
                "last stop in 28+ min"
            ]
        );
        assert_eq!(
            lines(FIRST, None, None, &[waiting, late_60], 40),
            ["Was due to leave at 8:24 PM", "last stop in 46+ min"]
        );
        assert_eq!(
            lines("59 St", AT, None, &[held], 40),
            ["At 59 St, late leaving", "last stop Parkchester in 28+ min"]
        );
    }

    /// The same without a station, once the trip is over, and once it's gone from the feed:
    /// each says less if that makes it fit.
    #[test]
    fn headline_lines_in_short() {
        let near = six_near("Astor Pl", ON_THE_WAY);
        let mut long = near.clone();
        long.trip.headsign = "Jamaica Center-Parsons/Archer";
        long.trip.stops.last_mut().unwrap().name = long.trip.headsign;
        // The header takes two lines.
        assert_eq!(
            above(&long, None, 40)[1..],
            ["Next stop Astor Pl in 1 min", "last stop in 41 min", ""]
        );
        long.status = Status::Ended;
        assert_eq!(
            above(&long, None, 40)[1..4],
            [
                "This train's trip is over · it was due",
                "at Jamaica Center-Parsons/Archer at",
                "9:07 PM"
            ]
        );
        let mut missing = near;
        missing.status = Status::Missing;
        assert_eq!(
            above(&missing, UNION, 33)[..4],
            [
                "⚠ Lost track of this train just",
                "  now · expected at your stop at",
                "  8:28 PM",
                "It isn't in the MTA's data, but"
            ]
        );
        assert_eq!(
            above(&missing, None, 40)[..2],
            [
                "⚠ Lost track of this train just now",
                "  last seen on its way to Astor Pl"
            ]
        );
        let mut lost = missing.clone();
        lost.status = Status::Lost;
        assert_eq!(
            above(&lost, UNION, 40)[..2],
            [
                "⚠ Don't count on this train",
                "  not reported since 8:25 PM"
            ]
        );
        // Where it's too long for a line that nothing else needs two of, the track says
        // which stop it is.
        missing.seen_at = now() - SignedDuration::from_mins(4);
        missing.trip.stops[1].time = now() + SignedDuration::from_hours(2);
        assert_eq!(
            above(&missing, UNION, 76)[0],
            "⚠ Lost track of this train 4 min ago · expected at your stop at 10:25 PM"
        );
    }

    /// Nothing is ever wider than the terminal, whatever the trip, and from 40 columns, every
    /// row still has its minutes, one its unit, the rider's stop its words and the train its
    /// badge.
    #[test]
    fn fits_every_width() {
        let failures = ["1 2 3 4 5 6 7 S (timed out)".to_owned()];
        let nothing = Relevant::default();
        let mut trips = Vec::new();
        for next in [0, 1, 4, 5, 6, 20, uptown().len() - 1] {
            for position in [AT, ON_THE_WAY, None] {
                trips.push(six(next, position, 5 * (trips.len() % 2)));
            }
        }
        for (index, followed) in trips.iter_mut().enumerate() {
            followed.trip.at_first_stop = index == 0;
            followed.trip.likely_ghost = index % 3 == 0;
            followed.trip.express = index % 4 == 0;
            if index % 5 == 0 {
                "SIR".clone_into(&mut followed.trip.route);
            }
            followed.status = [
                Status::Running,
                Status::Running,
                Status::Missing,
                Status::Lost,
                Status::Ended,
            ][index % 7 % 5];
        }
        let next = NextTrain {
            likely_ghost: true,
            ..next_six(125 * 60)
        };
        for (index, followed) in trips.iter().enumerate() {
            for station in [None, complex_for_stop("635"), complex_for_stop("640")] {
                let view = TripView {
                    station,
                    stale_minutes: Some(5),
                    failures: &failures,
                    alerts: Some(&nothing),
                    all_stops: followed.trip.express,
                    next: (index % 2 == 0).then_some(&next),
                    ..view(followed)
                };
                let wide = view.track().draw(200);
                // Where the wide view has the minutes: after the badge and the longest name.
                let names = 1 + badge(&followed.trip.route, followed.trip.express).width() + 2;
                let minutes_at = names + longest(followed) + 2;
                for width in 1..=200 {
                    for line in view.draw(width) {
                        assert!(line.width() <= width, "{width}: {:?}", line.plain());
                    }
                    if width < 40 {
                        continue;
                    }
                    let rows = view.track().draw(width);
                    assert_eq!(rows.len(), wide.len());
                    for (row, full) in rows.iter().zip(&wide) {
                        let (row, full) = (row.plain(), full.plain());
                        let minutes: String = full.chars().skip(minutes_at).take(4).collect();
                        let words: Vec<&str> = row.split_whitespace().collect();
                        let minutes = minutes.trim();
                        assert!(
                            minutes.is_empty() || words.contains(&minutes),
                            "{width}: {row:?}"
                        );
                        for words in [YOUR, " min"] {
                            let kept = row.contains(words) == full.contains(words);
                            assert!(kept, "{width}: {row:?}");
                        }
                        let badge = badge(&followed.trip.route, followed.trip.express);
                        assert_eq!(row.contains(badge.text()), full.contains(badge.text()));
                    }
                }
            }
        }
    }

    /// The width of the longest name on the trip.
    fn longest(followed: &Followed) -> usize {
        let left = followed.passed.iter().map(|stop| stop.name.len());
        let ahead = followed.trip.stops.iter().map(|stop| stop.name.len());
        left.chain(ahead).max().unwrap()
    }

    /// The next 6 at the rider's stop, due in `seconds`, on time and with a train.
    fn next_six(seconds: i64) -> NextTrain {
        let due = now() + SignedDuration::from_secs(seconds);
        NextTrain {
            trip_id: "122550_6..N01R".to_owned(),
            route: "6".to_owned(),
            time: due,
            due,
            overdue: None,
            likely_ghost: false,
            assigned: Some(true),
            command: Some(FollowCommand {
                full: "subway follow 635 --trip 122550_6..N01R".to_owned(),
                short: "635 --trip 122550_6..N01R".to_owned(),
            }),
        }
    }

    /// [`view`] of `followed`, with `next` as the next train.
    fn with_next<'a>(followed: &'a Followed, next: &'a NextTrain) -> TripView<'a> {
        TripView {
            next: Some(next),
            ..view(followed)
        }
    }

    /// While the train is coming, the next one is in a dim line of its own under the track,
    /// after a blank line, at every width; the track is where it is without it, and so is
    /// the headline.
    #[test]
    fn next_train_under_the_track() {
        let followed = six_near("Astor Pl", ON_THE_WAY);
        let next = next_six(7 * 60 + 10);
        let shown = with_next(&followed, &next);
        assert!(shown.is_coming());
        for width in [80, 40] {
            let lines = shown.draw(width);
            let (under, above) = lines.split_last().unwrap();
            assert_eq!(under.plain(), "Next 6 at your stop in 7 min");
            assert!(
                under
                    .spans()
                    .iter()
                    .all(|span| span.style() == Style::new().dimmed())
            );
            assert_eq!(above.last().unwrap().plain(), "");
            let without = view(&followed);
            assert_eq!(track_at(&shown, width), track_at(&without, width));
            assert_eq!(plain(&without, width)[..], {
                let lines: Vec<String> = above.iter().map(Text::plain).collect();
                lines[..lines.len() - 1].to_vec()
            });
        }
        // It's there too while the train is at the stop.
        let there = six_near("14 St-Union Sq", AT);
        let lines = plain(&with_next(&there, &next), 80);
        assert_eq!(lines[1], "At 14 St-Union Sq now");
        assert_eq!(lines.last().unwrap(), "Next 6 at your stop in 7 min");
        // Without a station, there's no next train to say.
        let any = TripView {
            station: None,
            ..with_next(&followed, &next)
        };
        assert!(!plain(&any, 80).join("\n").contains("Next 6"));
    }

    /// The first line under the header of `followed` with `next`, picked at Union Sq, and
    /// what's under the track.
    fn next_said(followed: &Followed, next: &NextTrain) -> (String, String) {
        let view = with_next(followed, next);
        let lines = plain(&view, 200);
        (lines[1].clone(), lines.last().unwrap().clone())
    }

    /// Once the train has left the rider's stop, may not come or won't stop there, the next
    /// one is the answer: it's in the headline, in place of where this one is, which the track
    /// has; `there` where the headline names the stop, `at your stop` where it doesn't. Nothing
    /// is under the track then.
    #[test]
    fn next_train_in_the_headline() {
        let next = next_six(5 * 60 + 10);
        let cases: [(&str, Option<Position>, &[Change], &str); 6] = [
            (
                "23 St-Baruch College",
                ON_THE_WAY,
                &[],
                "Left 14 St-Union Sq just now · next 6 there in 5 min",
            ),
            (
                "Astor Pl",
                ON_THE_WAY,
                &[unassigned],
                "Maybe 2 min to 14 St-Union Sq · next 6 there in 5 min",
            ),
            (
                FIRST,
                None,
                &[ghost],
                "Maybe 7+ min to 14 St-Union Sq · next 6 there in 5 min",
            ),
            (
                "Astor Pl",
                ON_THE_WAY,
                &[missing],
                "Lost track of this train just now · next 6 at your stop in 5 min",
            ),
            (
                "Astor Pl",
                ON_THE_WAY,
                &[is_lost],
                "Don't count on this train · next 6 at your stop in 5 min",
            ),
            (
                "33 St",
                ON_THE_WAY,
                &[is_over],
                "This train's trip is over · next 6 at your stop in 5 min",
            ),
        ];
        for (stop, position, changes, expected) in cases {
            let mut followed = six_near(stop, position);
            for change in changes {
                change(&mut followed);
            }
            let (headline, under) = next_said(&followed, &next);
            let headline = headline.trim_start_matches(WARNING);
            assert_eq!(headline, expected);
            assert!(!under.contains("Next 6"), "{under}");
        }
        // Gone from the train's stops, not yet for long, then for 2 minutes: rerouted.
        let mut followed = six_near("Astor Pl", ON_THE_WAY);
        let union = followed.trip.stops.remove(1);
        followed.dropped.insert(union.stop_id, now());
        assert_eq!(
            next_said(&followed, &next).0,
            "No longer due at 14 St-Union Sq · next 6 there in 5 min"
        );
        followed
            .dropped
            .insert(union.stop_id, now() - REROUTED_AFTER);
        let rerouted = with_next(&followed, &next);
        assert_eq!(
            plain(&rerouted, 80)[1],
            "⚠ Rerouted · won't stop at 14 St-Union Sq · next 6 there in 5 min"
        );
        assert_eq!(
            plain(&rerouted, 40)[1..4],
            [
                "⚠ Won't stop at 14 St-Union Sq",
                "  next 6 there in 5 min",
                ""
            ]
        );
    }

    /// The trip is over.
    fn is_over(followed: &mut Followed) {
        followed.status = Status::Ended;
    }

    /// It's lost.
    fn is_lost(followed: &mut Followed) {
        followed.status = Status::Lost;
    }

    /// A next train that may not come is `maybe` so, in words, though a sure one comes soon
    /// after it: that it hasn't left its first stop on time, or that no train is assigned to its
    /// trip. One that's a minute late for what it does next has a `+`, as its minutes are the
    /// least they can be, whether it may not come or not; not under a minute. One whose time has
    /// come is due now.
    #[test]
    fn next_train_marks() {
        let followed = six_near("23 St-Baruch College", ON_THE_WAY);
        let said = |change: fn(&mut NextTrain)| {
            let mut next = next_six(5 * 60 + 10);
            change(&mut next);
            next_said(&followed, &next).0
        };
        let left = "Left 14 St-Union Sq just now · next 6 there";
        for (change, expected) in [
            ((|_| {}) as fn(&mut NextTrain), format!("{left} in 5 min")),
            (
                |next| next.likely_ghost = true,
                format!("{left}, maybe in 5 min"),
            ),
            (
                |next| next.assigned = Some(false),
                format!("{left}, maybe in 5 min"),
            ),
            (
                |next| next.overdue = Some(SignedDuration::from_secs(60)),
                format!("{left} in 5+ min"),
            ),
            (
                |next| next.overdue = Some(SignedDuration::from_secs(59)),
                format!("{left} in 5 min"),
            ),
            (
                |next| {
                    next.overdue = Some(SignedDuration::from_mins(6));
                    next.likely_ghost = true;
                },
                format!("{left}, maybe in 5+ min"),
            ),
            (
                |next| {
                    next.due = now() + SignedDuration::from_secs(59);
                    next.overdue = Some(SignedDuration::from_mins(2));
                },
                format!("{left} in <1 min"),
            ),
            (
                |next| next.due = now(),
                "Left 14 St-Union Sq just now · next 6 due there now".to_owned(),
            ),
            (
                |next| {
                    next.due = now();
                    next.likely_ghost = true;
                },
                format!("{left}, maybe due now"),
            ),
        ] {
            assert_eq!(said(change), expected);
        }
    }

    /// Whether there's a next train or not, the track is on the same line, coming or gone,
    /// at every width from 40: one can come and go from the data between refreshes. Nor does
    /// the headline take another line as the train leaves the rider's stop, and the next train
    /// goes into it. At 40 columns, the headline is two lines, the next train whole on the
    /// second.
    #[test]
    fn next_train_keeps_the_track_still() {
        let next = next_six(15 * 60 + 10);
        // Where every other stop has a short name, the longest headline is the one with a next
        // train that may not come.
        let short = |followed: &mut Followed| {
            let names = ["Stop A", "Stop B", "Stop C", "Stop D", "Stop E", "Stop F"];
            let passed = followed.passed.iter_mut().map(|stop| &mut stop.name);
            let ahead = followed.trip.stops.iter_mut().map(|stop| &mut stop.name);
            for (index, name) in passed.chain(ahead).enumerate() {
                if *name != "14 St-Union Sq" {
                    *name = names[index % names.len()];
                }
            }
        };
        for stop in ["Astor Pl", "23 St-Baruch College"] {
            let mut followed = six_near(stop, ON_THE_WAY);
            short(&mut followed);
            let maybe = NextTrain {
                likely_ghost: true,
                ..next.clone()
            };
            for width in 40..=120 {
                let tracks = [None, Some(&next), Some(&maybe)].map(|next| {
                    track_at(
                        &TripView {
                            next,
                            ..view(&followed)
                        },
                        width,
                    )
                    .0
                });
                assert!(
                    tracks.iter().all(|&at| at == tracks[0]),
                    "{stop} {width}: {tracks:?}"
                );
            }
        }
        let cases: [(&str, Option<Position>, &[Change]); 6] = [
            ("Astor Pl", ON_THE_WAY, &[]),
            ("14 St-Union Sq", AT, &[]),
            ("23 St-Baruch College", ON_THE_WAY, &[]),
            ("33 St", AT, &[]),
            ("Astor Pl", ON_THE_WAY, &[unassigned]),
            (FIRST, None, &[ghost]),
        ];
        for (stop, position, changes) in cases {
            let mut followed = six_near(stop, position);
            for change in changes {
                change(&mut followed);
            }
            for width in 40..=120 {
                let without = track_at(&view(&followed), width).0;
                assert_eq!(
                    track_at(&with_next(&followed, &next), width).0,
                    without,
                    "{stop} {width}"
                );
            }
            let lines = above(&followed, UNION, 40);
            let shown = with_next(&followed, &next);
            // The same train, as sure or not, still coming.
            let mut coming = six_near("Astor Pl", ON_THE_WAY);
            for change in changes {
                change(&mut coming);
            }
            for width in 40..=120 {
                let count = |view: &TripView| view.first_lines(width).len();
                let before = count(&with_next(&coming, &next));
                assert_eq!(count(&shown), before, "{stop} {width}");
            }
            // Nor with a next train that may not come, said in more words.
            let maybe = NextTrain {
                likely_ghost: true,
                ..next.clone()
            };
            for width in 40..=120 {
                let doubtful = with_next(&followed, &maybe);
                assert_eq!(
                    track_at(&doubtful, width).0,
                    track_at(&shown, width).0,
                    "{stop} {width}"
                );
            }
            let headline: Vec<String> = shown.first_lines(40).iter().map(Text::plain).collect();
            assert_eq!(headline.len(), 2, "{lines:?}");
            if !shown.is_coming() {
                assert!(headline[1].starts_with("next 6 "), "{stop}: {headline:?}");
                assert!(headline[1].ends_with(" in 15 min"), "{stop}: {headline:?}");
            }
        }
    }

    /// Whenever the next train is in the headline, as the train has left the rider's stop,
    /// won't stop there, may not come, is missing or lost, or its trip is over with no train
    /// ever having run it, the command that follows it is under the track, dim: after what it's
    /// for where that fits, or under it, or where the command doesn't fit, `--trip` and the
    /// trip ID; nothing where even that doesn't fit, nor for a trip ID that isn't one to print.
    /// Not while the train is coming. The track is where it would be without it.
    #[test]
    fn command_to_follow_the_next_train() {
        let next = next_six(5 * 60 + 10);
        let command = "subway follow 635 --trip 122550_6..N01R";
        let label = "To follow the next one:";
        let under_with = |followed: &Followed, next: &NextTrain, width: usize| {
            let shown = with_next(followed, next);
            if width >= 40 {
                assert_eq!(track_at(&shown, width), track_at(&view(followed), width));
            }
            let lines = shown.draw(width);
            let last_blank = lines
                .iter()
                .rposition(|line| line.plain().is_empty())
                .unwrap();
            let under = &lines[last_blank + 1..];
            let said = |line: &Text| {
                let line = line.plain();
                ["subway", "--trip", "Next 6", "To follow"]
                    .iter()
                    .any(|words| line.contains(words))
            };
            if !under.iter().any(said) {
                return Vec::new();
            }
            under
                .iter()
                .map(|line| {
                    let dim = Style::new().dimmed();
                    assert!(line.spans().iter().all(|span| span.style() == dim));
                    assert!(line.width() <= width);
                    line.plain()
                })
                .collect::<Vec<String>>()
        };
        let under = |followed: &Followed, width| under_with(followed, &next, width);
        let left = six_near("23 St-Baruch College", ON_THE_WAY);
        assert_eq!(under(&left, 80), [format!("{label} {command}")]);
        assert_eq!(under(&left, 40), [label, command]);
        assert_eq!(under(&left, 30), [label, "635 --trip 122550_6..N01R"]);
        assert_eq!(under(&left, 25), [label, "635 --trip 122550_6..N01R"]);
        assert_eq!(under(&left, 24), [""; 0]);
        let mut gone = six_near("Astor Pl", ON_THE_WAY);
        let union = gone.trip.stops.remove(1);
        gone.dropped.insert(union.stop_id, now() - REROUTED_AFTER);
        assert_eq!(under(&gone, 40), [label, command]);
        let mut never = six_near("Astor Pl", None);
        never.trip.assigned = Some(false);
        never.status = Status::Ended;
        assert_eq!(under(&never, 40), [label, command]);
        assert_eq!(
            under(&six_near("Astor Pl", ON_THE_WAY), 40),
            ["Next 6 at your stop in 5 min"]
        );
        for change in [unassigned as Change, missing, is_lost, ghost] {
            let mut doubtful = six_near("Astor Pl", ON_THE_WAY);
            change(&mut doubtful);
            assert_eq!(under(&doubtful, 80), [format!("{label} {command}")]);
        }
        let unprintable = NextTrain {
            trip_id: "1&calc".to_owned(),
            command: None,
            ..next.clone()
        };
        assert_eq!(under_with(&left, &unprintable, 80), [""; 0]);
    }

    /// A headline with the next train that's longer than the view counts on, as once the trip
    /// is over, puts the next train on a line of its own, whole, rather than break it inside:
    /// `maybe in` and its minutes stay together.
    #[test]
    fn next_train_is_never_broken() {
        let next = NextTrain {
            likely_ghost: true,
            ..next_six(11 * 60 + 10)
        };
        let mut over = six_near("33 St", ON_THE_WAY);
        is_over(&mut over);
        let shown = with_next(&over, &next);
        for width in 40..=80 {
            let lines: Vec<String> = shown.first_lines(width).iter().map(Text::plain).collect();
            let whole = "next 6 at your stop, maybe in 11 min";
            assert!(
                lines.iter().any(|line| line.ends_with(whole)),
                "{width}: {lines:?}"
            );
            assert!(lines.len() <= 2, "{width}: {lines:?}");
        }
        // Narrower, where it must break, it's never between `in` and the minutes.
        for width in 20..40 {
            let lines: Vec<String> = shown.first_lines(width).iter().map(Text::plain).collect();
            assert!(
                !lines.iter().any(|line| line.ends_with(" in")),
                "{width}: {lines:?}"
            );
        }
    }

    /// At 40 columns, the headline about the next train takes two lines, with the next train
    /// whole, wherever the rider's stop is, whatever its name.
    #[test]
    fn next_train_in_two_lines_for_every_name() {
        let next = NextTrain {
            overdue: Some(SignedDuration::from_mins(5)),
            ..next_six(15 * 60 + 10)
        };
        let union = place_of("14 St-Union Sq");
        let mut names: Vec<&str> = crate::stations::complexes()
            .iter()
            .map(|station| station.name.as_str())
            .collect();
        names.sort_unstable();
        names.dedup();
        let mut checked = 0;
        for name in names {
            let cases: [(usize, &[Change]); 5] = [
                (union + 1, &[]),
                (union + 1, &[unassigned]),
                (union - 1, &[unassigned]),
                (union - 1, &[unassigned, late_60]),
                (0, &[ghost]),
            ];
            for (next_stop, changes) in cases {
                let mut followed = six(next_stop, ON_THE_WAY, 0);
                for change in changes {
                    change(&mut followed);
                }
                let stops = followed.passed.iter_mut().map(|stop| &mut stop.name);
                let ahead = followed.trip.stops.iter_mut().map(|stop| &mut stop.name);
                for stop in stops.chain(ahead).filter(|stop| **stop == "14 St-Union Sq") {
                    *stop = name;
                }
                let shown = with_next(&followed, &next);
                let lines: Vec<String> = shown.first_lines(40).iter().map(Text::plain).collect();
                assert!(lines.len() <= 2, "{name}: {lines:?}");
                let text = lines.join(" ");
                let whole = ["next 6 there in 15+ min"];
                assert!(
                    whole.iter().any(|whole| text.contains(whole)),
                    "{name}: {lines:?}"
                );
                checked += 1;
            }
        }
        assert!(checked > 1500, "{checked}");
    }

    /// What the rider's stop is called.
    const YOUR: &str = "your stop";
}
