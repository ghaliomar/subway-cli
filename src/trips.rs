//! Following one trip from one refresh to the next, as `subway follow --watch` does.
//!
//! A train is followed by its trip ID, which a 24-hour recording of the feeds found
//! steady enough: a train picked from a board kept its ID until it reached the
//! station 92 to 99% of the time, depending on the line. When the ID does go missing,
//! [`Followed::next`] decides what became of the trip, from the state before and the
//! new snapshot of the trip's feed:
//!
//! - **It's there**, under its ID: it's running ([`Status::Running`]). A trip listed
//!   twice is the copy [`trip_stops`] takes. When only its schedule's copy is left there,
//!   still at its first stop with no train, though the train followed had left that
//!   stop, the train's trip has gone from the feed, and what follows applies: it was
//!   renamed or has ended, and the 1 to 7's feed has kept the copy.
//! - **It was renamed.** The usual change, 76 of the 80 mid-trip changes on the 1 to 7
//!   in the recording, drops what follows the direction letter, `105400_2..N14R`
//!   becoming `105400_2..N`. A trip with the same base ID ([`base_trip_id`]) is the
//!   same trip, so it's followed at once ([`Match::BaseId`]).
//! - **It has ended**: it had at most [`NEAR_END`] stops to go, and its last stop was due
//!   when it was last seen, so the train got there and its trip left the feed
//!   ([`Status::Ended`]); or it's due there now, if that's before it's lost: the L's feed
//!   drops most trips while the train is still at the stop before the last. With more
//!   stops to go, a train whose times are all past is one that's held, not one that got
//!   there. The A C E feed, among others, keeps most trips a few minutes more, without
//!   any stops, so a trip without stops counts as gone from it.
//! - **Something took over.** A trip on the same route, express or not alike, in the
//!   same direction, whose next stop is one of the missing trip's, due there within
//!   [`CONTINUITY`] of when the missing trip was, continues it ([`Match::Continuity`]):
//!   a train given a new trip, mid-trip or at a terminal, as the recording saw a 1 at
//!   Sat 03:26, renamed `008600_1..S03R` to `020700_1..S03R` between two refreshes.
//! - **It's missing for now.** Trips drop out of the feed and come back under the same
//!   ID, a median of 2½ minutes later in the recording. For up to [`MISSING_FOR`], it's
//!   missing ([`Status::Missing`]), and its last known stops stand, while each refresh
//!   looks for a trip that took over.
//! - **It's lost**: none did ([`Status::Lost`]).
//!
//! A trip that was in the feed at the same time as the followed trip, in the last
//! snapshot that had it ([`Followed::neighbors`]), is another train, so it doesn't
//! take over: the trip a schedule lists beside a train with the train's base ID, or
//! an express already ahead of a local. The recording saw a changed ID overlap the old
//! one in 5 of 97 changes. One overlap is allowed, as it's the usual rename: a trip
//! whose ID is the bare base, such as `124450_6..N`, takes over by its base ID from a
//! followed trip whose ID had more, such as `124450_6..N01R`, as the recording saw at
//! 20:39 on December 18, the two IDs side by side for a minute first. The reverse,
//! following the bare base with a suffixed twin beside it, is a schedule's copy.
//!
//! Times are the feed's own ([`feed_clock`]): how long a trip has been missing counts
//! from the snapshot it was last in to this one, so a feed that stops updating doesn't
//! make a trip look missing longer and longer.
//!
//! # The stops it has left
//!
//! A feed lists only the stops ahead of a train, so the ones it has left
//! ([`Followed::passed`]) are gathered here: a trip's list loses stops from the top as
//! its train leaves them, in 99.9% of the refreshes recorded, so from one refresh to the
//! next, a stop gone from the top has been left. When a trip is first found, there's no
//! earlier list, but the trains behind it on its route still list the stops it has left
//! ([`Followed::found`]).
//!
//! When the train left a stop is known only if it was watched: after more than
//! [`WATCHED_WITHIN`] without the trip, as when a laptop sleeps or the feeds can't be
//! reached, the stops it has left meanwhile have no time. Nor do those of a train found
//! more than [`LEFT_AT_ONCE`] stops further on: it can't have made them since the last
//! refresh, so its position was behind before.
//!
//! The first stop known, left or ahead, is the trip's origin if the train was still there
//! when it was found, as [`Position::NotStarted`] says. A train found further on has come
//! from stops that aren't known, unless trains behind it told some of them, as then the
//! first of those can be its origin or not ([`Followed::started_earlier`]).
//!
//! # The stops it won't make
//!
//! The MTA can send a train another way, or past some of its stops, while it runs. Those
//! then go from its trip's list without having been left ([`Followed::dropped`]). A stop
//! can also go by mistake and come back, so they count only if the train can't have made
//! them: they were after one it has still to make, or due in more than a minute. In two
//! recordings of the feeds, trains lost stops so 172 times. In 169, the stops never came
//! back; in two, they did within a minute, and in one, after six and a half. So a stop has
//! to be gone for [`REROUTED_AFTER`] before the train is said not to come ([`Followed::skips`]).
//!
//! # Where it goes instead
//!
//! A trip's list ends where its train goes now ([`Trip::headsign`]), and its ID says where it
//! goes normally ([`Trip::rerouted_from`]), but not on every line: the 7's IDs have no shape.
//! So a trip that goes elsewhere than it did when it was found was rerouted too
//! ([`Followed::rerouted_from`]). The last stop can also be one without a time, 8 Av for the
//! L at night ([`Followed::untimed_end`]).
//!
//! # A trip without a train
//!
//! A trip that no train is assigned to ([`Trip::assigned`]) has left no stops, though on
//! the lettered lines its list loses them too: that's its schedule going on without a
//! train, which then often comes, late, and makes them. So the stops that go stay on the
//! followed trip's list, with the times they had, and a trip that hasn't started still
//! hasn't ([`Followed::next`]). Once a train is assigned, the feed's list is taken as it
//! is, and the stops left are worked out as for a trip just found.

use std::collections::{HashMap, HashSet};

use jiff::{SignedDuration, Timestamp};

use crate::arrivals::{
    CUT_SHORT, PassedStop, Position, Trip, TripStop, UNASSIGNED_GHOST_AFTER, already_left,
    base_trip_id, feed_clock, feed_trips, has_last_time, trip_ids, trip_stops, trip_with_base,
};
use crate::gtfs_rt::FeedMessage;
use crate::headsigns;
use crate::stations::Complex;

/// How long a trip can be missing from its feed before it's taken for gone, unless
/// another trip continues it ([`Followed::next`]). Trips come back under the same ID
/// after a median of 2½ minutes, in a 24-hour recording; most gaps are shorter than
/// this, though some last an hour.
pub const MISSING_FOR: SignedDuration = SignedDuration::from_mins(5);

/// How close a trip's time at its next stop must be to the time a missing trip was
/// due there for it to continue the missing trip ([`Match::Continuity`]).
pub const CONTINUITY: SignedDuration = SignedDuration::from_mins(2);

/// How long before its last stop was due a trip that had almost got there ([`NEAR_END`])
/// can last be seen and count as ended at once ([`Status::Ended`]), as predictions run a
/// little late. One last seen earlier has ended once its last stop is due.
pub const ENDS_WITHIN: SignedDuration = SignedDuration::from_mins(2);

/// With how many stops to go, at most, a trip gone from its feed counts as ended when its
/// last stop is due ([`Status::Ended`]), rather than lost on the way. In a 24-hour
/// recording, the L's feed dropped over half of its trips with two stops to go, two to
/// five minutes before the last one was due. On the 1 to 7, 17 trains with more than
/// three to go were gone when their last stop was due or past: held trains, whose times
/// the feed had stopped moving.
pub const NEAR_END: usize = 2;

/// How long there can be between two snapshots with a trip for its train to count as
/// watched in between, so that a stop it left has a time ([`PassedStop::left_at`]): the
/// default refresh, 30 seconds, with one or two of them missed.
pub const WATCHED_WITHIN: SignedDuration = SignedDuration::from_secs(90);

/// How many stops a watched train can leave from one refresh to the next and have a time
/// for them ([`WATCHED_WITHIN`]).
pub const LEFT_AT_ONCE: usize = 2;

/// How long before it was due a stop can go from the top of a trip's list and the train still
/// have made it, as predictions run a little late. One that goes earlier was
/// [dropped](Followed::dropped).
pub const MADE_WITHIN: SignedDuration = SignedDuration::from_mins(1);

/// How far apart the times of stops in a row can be, at most, for them to be bunched up: the
/// feed's own guesses for stops that a train is late for, from a train whose position is stuck
/// ([`have_been_made`]).
const BUNCHED_WITHIN: SignedDuration = SignedDuration::from_secs(10);

/// How long a stop has to be [dropped](Followed::dropped) before the train is taken not to
/// stop there ([`Followed::skips`]): longer than two of the three times that stops came back
/// after more than a refresh, in two recordings of the feeds.
pub const REROUTED_AFTER: SignedDuration = SignedDuration::from_mins(2);

/// What became of a followed trip, as of the latest snapshot of its feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// It's in the snapshot.
    Running,
    /// It isn't, since it was last seen at [`Followed::seen_at`], for no longer than
    /// [`MISSING_FOR`]; its last known stops stand.
    Missing,
    /// It left the feed with at most [`NEAR_END`] stops to go, and its last stop was due
    /// within [`ENDS_WITHIN`] of when it was last seen, or since then and before it was
    /// lost: it got there.
    Ended,
    /// It left the feed longer than [`MISSING_FOR`] ago, and no trip continues it.
    Lost,
}

/// How a trip under another ID was found to continue the one followed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Match {
    /// The same base ID ([`base_trip_id`]): the same trip, renamed.
    BaseId,
    /// The same route and direction, its next stop one of the followed trip's, due
    /// there about when the followed trip was ([`CONTINUITY`]).
    Continuity,
}

/// The trip that the followed trip continues, when it was found under another ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Successor {
    /// The ID it had before.
    pub trip_id: String,
    /// How it was found.
    pub by: Match,
}

/// A trip being followed, as of the latest snapshot of its feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Followed {
    /// The trip as last seen, with its stops then. While no train is assigned to it, also
    /// with those that its schedule has gone past since it was found, ahead of the others.
    pub trip: Trip,
    /// The time of the snapshot it was last seen in ([`feed_clock`]).
    pub seen_at: Timestamp,
    /// The time of the newest snapshot of its feed since it was found, with the trip or not.
    /// It's later than [`seen_at`](Followed::seen_at) if the trip is missing, or if the
    /// feed has gone back to an older snapshot.
    pub newest: Timestamp,
    /// What became of it.
    pub status: Status,
    /// The trip it continues, if it was last found under another ID than before.
    pub successor_of: Option<Successor>,
    /// The trip IDs in the last snapshot that had the trip: other trains, which never
    /// take over from it.
    pub neighbors: HashSet<String>,
    /// The stops the train has left, as far as they're known, in the order it left
    /// them. Each is there once: if it's left again, that's the time that counts, so
    /// however long a trip is followed, it's no longer than the bundled stop table.
    /// Empty while no train is assigned to the trip.
    pub passed: Vec<PassedStop>,
    /// The IDs of the stops that the train was to make and won't, as far as that's sure,
    /// each with the time of the first snapshot without it: those gone from the trip's list
    /// though the train can't have made them. One that comes back is no longer among them,
    /// so like [`passed`](Followed::passed), there are never more than bundled stops.
    pub dropped: HashMap<&'static str, Timestamp>,
    /// Where the trip normally goes, as a [headsign](Trip::headsign): where the ID it was found
    /// under says, or if that says nothing, where it was going then. `None` until that's known.
    pub normally_to: Option<&'static str>,
    /// Where the trip [normally goes](Followed::normally_to), if its train is going somewhere
    /// else: the MTA rerouted it.
    pub rerouted_from: Option<&'static str>,
    /// Whether the trip is known to have started before the first of its stops that are
    /// known, those in [`passed`](Followed::passed) or else in [`trip`](Followed::trip), as
    /// that of a train found further on. Not if it was found at its origin, which that stop
    /// then is, or if that can't be told, as when the stops left were worked out.
    pub started_earlier: bool,
}

impl Followed {
    /// The trip `trip`, just found in a snapshot of time `seen_at`, with no trips
    /// known beside it, nor any stop it has left.
    #[must_use]
    pub fn new(trip: Trip, seen_at: Timestamp) -> Self {
        let (normally_to, rerouted_from) = rerouted(&trip, None, None);
        Followed {
            started_earlier: has_left_origin(&trip),
            normally_to,
            rerouted_from,
            trip,
            seen_at,
            newest: seen_at,
            status: Status::Running,
            successor_of: None,
            neighbors: HashSet::new(),
            passed: Vec::new(),
            dropped: HashMap::new(),
        }
    }

    /// The trip `trip`, just found in `snapshot` at `now`, beside the trips in it.
    ///
    /// The last stops it has left are worked out from the snapshot, as far as it
    /// confirms them: they're those that the nearest train behind it on its route has
    /// still to make before the trip's own. That's a train on the same route, express or
    /// not alike, in the same direction, whose list ends with all of the trip's. A stop
    /// counts only if every such train agrees, if the last ones are those the feed says
    /// it has left ([`already_left`]), and if the train has made that many; otherwise
    /// it's left out, as showing no stop is better than showing a wrong one.
    #[must_use]
    pub fn found(trip: Trip, snapshot: &FeedMessage, now: Timestamp) -> Self {
        let passed = each_once(left_before(&trip, snapshot, now));
        Followed {
            neighbors: trip_ids(snapshot),
            started_earlier: passed.is_empty() && has_left_origin(&trip),
            passed,
            ..Followed::new(trip, feed_clock(snapshot, now))
        }
    }

    /// The trip followed from now on: `trip`, found in `snapshot` at `now`, which
    /// continues this one as `successor_of` says.
    fn seen(
        &self,
        mut trip: Trip,
        snapshot: &FeedMessage,
        now: Timestamp,
        successor_of: Option<Successor>,
    ) -> Followed {
        let seen_at = feed_clock(snapshot, now);
        if self.is_still_there(&trip, seen_at) {
            trip.position = Some(Position::AtStop);
        }
        let passed = if trip.assigned == Some(false) {
            self.keep_stops(&mut trip, seen_at);
            Vec::new()
        } else if self.trip.assigned == Some(false) {
            // The list so far was the schedule's.
            each_once(left_before(&trip, snapshot, now))
        } else {
            self.passed_by(&trip, snapshot, seen_at)
        };
        if !has_last_time(snapshot, &trip.trip_id, now) {
            self.keep_last_time(&mut trip);
        }
        let (normally_to, rerouted_from) = rerouted(&trip, self.normally_to, self.rerouted_from);
        Followed {
            neighbors: trip_ids(snapshot),
            normally_to,
            rerouted_from,
            started_earlier: self.has_started_earlier(&trip, &passed),
            newest: self.newest.max(seen_at),
            dropped: self.dropped_by(&trip, &passed, seen_at),
            passed,
            successor_of,
            ..Followed::new(trip, seen_at)
        }
    }

    /// Whether the train, now of `trip`, is still at the stop it was at, though as of `at`
    /// it's reported on its way there. The 1 to 7's feed says so for a refresh as the train
    /// leaves, before it drops the stop: in a 24-hour recording, for most 7 trains to Flushing
    /// at 46 St-Bliss St. The feed can also have had the train at the stop too soon, and
    /// that's so if it isn't due there yet: it was up to 6 minutes away.
    fn is_still_there(&self, trip: &Trip, at: Timestamp) -> bool {
        let (Some(before), Some(next)) = (self.trip.stops.first(), trip.stops.first()) else {
            return false;
        };
        self.trip.position == Some(Position::AtStop)
            && trip.position == Some(Position::OnTheWay)
            && before.stop_id == next.stop_id
            && next.time <= at
    }

    /// Whether the trip, now `trip`, started before the first stop known now, with `passed`
    /// the stops left ([`Followed::started_earlier`]).
    ///
    /// Most often, that's the same stop as before, and so is the answer: a trip found at its
    /// origin has started there, whatever becomes of it, a new ID or a late train included. If
    /// it's one further on, the stops before it are no longer known, as when a train is
    /// assigned to a trip and which ones it made can't be told. If it's a new one, it's as
    /// for a trip just found.
    fn has_started_earlier(&self, trip: &Trip, passed: &[PassedStop]) -> bool {
        if passed.is_empty() && !has_left_origin(trip) {
            return false;
        }
        let first = stops_known(passed, trip).next();
        match stops_known(&self.passed, &self.trip).position(|stop| Some(stop) == first) {
            Some(0) => self.started_earlier,
            Some(_) => true,
            None => passed.is_empty(),
        }
    }

    /// Puts back the stops gone from the top of the list of `trip`, which no train is
    /// assigned to, as of `at`: no train has made them. If there are any, the trip is
    /// where it was, at its first stop if it hadn't started.
    ///
    /// Only the stops that were due by then: its schedule drops each half a minute or more
    /// after that, in two recordings of the feeds. One that goes earlier isn't on the
    /// schedule any more, as when a trip is changed to start further on.
    fn keep_stops(&self, trip: &mut Trip, at: Timestamp) {
        let old = &self.trip.stops;
        let gone = start_on(old, &trip.stops).unwrap_or(0);
        let mut stops: Vec<TripStop> = old[..gone]
            .iter()
            .filter(|stop| stop.time <= at)
            .cloned()
            .collect();
        let Some(first) = stops.first() else {
            return;
        };
        // The board's rule for a trip still at its first stop, without a train.
        trip.at_first_stop = self.trip.at_first_stop;
        trip.likely_ghost =
            trip.at_first_stop && at.duration_since(first.time) >= UNASSIGNED_GHOST_AFTER;
        trip.position = self
            .trip
            .position
            .filter(|position| *position == Position::NotStarted);
        stops.append(&mut trip.stops);
        trip.stops = stops;
    }

    /// Keeps the time a Staten Island Railway train was due at its last stop before, if
    /// that's the only stop `trip` has left and the time was sooner. For a `trip` whose
    /// feed doesn't say ([`has_last_time`]): the time worked out from there is later at
    /// each refresh; the one from when the train was due at the stop before isn't.
    fn keep_last_time(&self, trip: &mut Trip) {
        if let ([last], Some(before)) = (trip.stops.as_mut_slice(), self.trip.stops.last())
            && last.stop_id == before.stop_id
        {
            last.time = last.time.min(before.time);
        }
    }

    /// The stops the train has left ([`Followed::passed`]), as of `snapshot`, of time
    /// `at`, in which the trip is `trip`: the ones known before, without any that came
    /// back, and those now gone from the top of the trip's list, with that time if the
    /// train was watched until then ([`WATCHED_WITHIN`], [`LEFT_AT_ONCE`]).
    ///
    /// A stop can also go from the list without the train having made it, as when a train
    /// starts to run express. So if the feed names the last stop it has left
    /// ([`already_left`]), those listed after that one haven't been left. But not if they were
    /// due by then, or about to be: the train has made them, and its position is stuck
    /// ([`have_been_made`]).
    ///
    /// If the list now starts at a stop that wasn't on it, the train was rerouted, and
    /// which of the old stops it made can't be told, but for the one it was at, if it's
    /// no longer listed.
    fn passed_by(&self, trip: &Trip, snapshot: &FeedMessage, at: Timestamp) -> Vec<PassedStop> {
        let ahead = &trip.stops;
        let old = &self.trip.stops;
        let listed: HashSet<&str> = ahead.iter().map(|stop| stop.stop_id).collect();
        let next = start_on(old, ahead);
        let start = next.unwrap_or_else(|| {
            let there = self.trip.position == Some(Position::AtStop);
            let left = there
                && !self.trip.at_first_stop
                && old
                    .first()
                    .is_some_and(|stop| !listed.contains(stop.stop_id));
            usize::from(left)
        });
        let made = next.is_some() && have_been_made(old, ahead, start, at);
        let gone = match already_left(snapshot, &trip.trip_id).stops.last() {
            _ if made => &old[..start],
            Some(last) => match old[..start]
                .iter()
                .rposition(|stop| stop.stop_id == last.stop_id)
            {
                Some(index) => &old[..=index],
                None if self.passed.iter().any(|stop| stop.stop_id == last.stop_id) => &[],
                None => &old[..start],
            },
            None => &old[..start],
        };
        let watched =
            at.duration_since(self.seen_at) <= WATCHED_WITHIN && gone.len() <= LEFT_AT_ONCE;
        let gone = gone.iter().map(|stop| PassedStop {
            left_at: watched.then_some(at),
            ..PassedStop::unseen(stop.stop_id, stop.name)
        });
        let mut back = listed;
        for stop in old {
            back.remove(stop.stop_id);
        }
        let still = self
            .passed
            .iter()
            .filter(|stop| !back.contains(stop.stop_id))
            .cloned();
        each_once(still.chain(gone).collect())
    }

    /// The stops the train won't make ([`Followed::dropped`]), as of a snapshot of time
    /// `at`, in which the trip is `trip` and has left `passed`: the ones known before, and
    /// those now gone from the trip's list that were after one it has still to make, or due
    /// in more than [`MADE_WITHIN`], so that the train can't have made them; without any
    /// that's ahead or left after all. A stop whose time is all that went ([`Trip::untimed`])
    /// isn't gone.
    ///
    /// But one that's listed again without a time hasn't come back. The L's feed lists a stop
    /// so for a moment as a train passes through it: in two recordings, five L trains dropped
    /// stops, and each then took less time from the stop before them to the one after than any
    /// of the 70 to 190 trains that made them.
    ///
    /// Without a train, before or now, nothing is sure: the list is the schedule's, and once
    /// a train is assigned, it can start further on.
    ///
    /// A snapshot can be older than one before it. A stop gone from it counts as gone since the
    /// time of the [newest](Followed::newest), so that the next doesn't find it gone for longer
    /// than it was.
    fn dropped_by(
        &self,
        trip: &Trip,
        passed: &[PassedStop],
        at: Timestamp,
    ) -> HashMap<&'static str, Timestamp> {
        let ahead: HashSet<&str> = trip.stops.iter().map(|stop| stop.stop_id).collect();
        let untimed: HashSet<&str> = trip.untimed.iter().copied().collect();
        let since = at.max(self.newest);
        let mut dropped = self.dropped.clone();
        if self.trip.assigned != Some(false) && trip.assigned != Some(false) {
            let mut after_one_ahead = false;
            for stop in &self.trip.stops {
                if ahead.contains(stop.stop_id) {
                    after_one_ahead = true;
                } else if !untimed.contains(stop.stop_id)
                    && (after_one_ahead || stop.time.duration_since(at) > MADE_WITHIN)
                {
                    dropped.insert(stop.stop_id, since);
                }
            }
        }
        let known = passed.iter().map(|stop| stop.stop_id);
        for stop_id in ahead.into_iter().chain(known) {
            dropped.remove(stop_id);
        }
        dropped
    }

    /// Whether the train won't stop at `station` any more, though it was to: the MTA sent it
    /// another way, or past it. That's so once every stop it was to make there has been
    /// [dropped](Followed::dropped) for [`REROUTED_AFTER`], by the feed's clock, while it's
    /// in the feed, and it makes no other stop there and has left none, as on another
    /// platform of the same station.
    ///
    /// For a rider there, the trip is then as good as over.
    #[must_use]
    pub fn skips(&self, station: &Complex) -> bool {
        let here = |stop_id: &str| station.has_stop(platform(stop_id));
        let mut known = stops_known(&self.passed, &self.trip);
        let gone = self.dropped.iter().filter(|(stop_id, _)| here(stop_id));
        self.status == Status::Running
            && !known.any(here)
            && !self.is_untimed_at(station)
            && gone
                .map(|(_, since)| *since)
                .max()
                .is_some_and(|since| self.seen_at.duration_since(since) >= REROUTED_AFTER)
    }

    /// Whether the train still makes a stop at `station` for which the feed has no time
    /// ([`Trip::untimed`]), one that it hasn't [dropped](Followed::dropped).
    #[must_use]
    pub fn is_untimed_at(&self, station: &Complex) -> bool {
        self.trip.untimed.iter().any(|stop_id| {
            station.has_stop(platform(stop_id)) && !self.dropped.contains_key(stop_id)
        })
    }

    /// The last stop of the trip, as its ID and name, if the feed has no time for it, so that
    /// it isn't among its [stops](Trip::stops). At night, 8 Av is, on the L to Manhattan.
    #[must_use]
    pub fn untimed_end(&self) -> Option<(&'static str, &'static str)> {
        untimed_end(&self.trip)
    }

    /// Whether the last of the trip's [stops](Trip::stops) is where it ends, by its
    /// [headsign](Trip::headsign). Not if the feed has no time for its last stop
    /// ([`Followed::untimed_end`]), if riders don't know that stop, or if the feed has cut the
    /// list short, as it does for some trips that haven't left their first stop.
    #[must_use]
    pub fn ends_listed(&self) -> bool {
        let last = self.trip.stops.last();
        last.is_some_and(|stop| stop.name == self.trip.headsign)
    }

    /// Whether there's nothing more to follow: the trip has ended, or it's lost.
    #[must_use]
    pub fn is_over(&self) -> bool {
        matches!(self.status, Status::Ended | Status::Lost)
    }

    /// What became of the trip, as of `snapshot`, a newer snapshot of its feed, at
    /// `now` (see the [module docs](self)): under its ID, the trip as it is there;
    /// otherwise a new trip with its base ID, or the bare base if the trip's ID had
    /// more, new or not; otherwise ended if it had almost got to its last stop
    /// ([`NEAR_END`]) and was due there when it was last seen, or is now; otherwise a new trip that
    /// continues it; otherwise missing for up to [`MISSING_FOR`], or lost. A new trip is
    /// one that wasn't beside it before ([`Followed::neighbors`]).
    ///
    /// A trip that has ended or is lost stays so.
    #[must_use]
    pub fn next(&self, snapshot: &FeedMessage, now: Timestamp) -> Followed {
        if self.is_over() {
            return self.clone();
        }
        let at = feed_clock(snapshot, now);
        let trip_id = self.trip.trip_id.as_str();
        // A trip that lists no more stops is as good as gone, and so is one that's only
        // the schedule's copy of the train's.
        let goes_on = |trip: &Trip| !trip.stops.is_empty() && !self.is_only_scheduled(trip);
        if let Some((_, trip)) =
            trip_stops([snapshot], trip_id, now).filter(|(_, trip)| goes_on(trip))
        {
            return self.seen(trip, snapshot, now, self.successor_of.clone());
        }
        let new = |candidate: &str| candidate != trip_id && !self.neighbors.contains(candidate);
        // By its base ID, a new trip takes over; so does the bare base beside it, the
        // MTA's usual rename, which can overlap the old ID briefly.
        let renamed = base_trip_id(trip_id).and_then(|base| {
            trip_with_base(snapshot, base, now, |candidate| {
                !(new(candidate) || (candidate == base && candidate != trip_id))
            })
        });
        if let Some(trip) = renamed.filter(goes_on) {
            return self.continued_by(trip, snapshot, now, Match::BaseId);
        }
        if self.at_its_end(at) {
            return Followed {
                status: Status::Ended,
                ..self.clone()
            };
        }
        let candidates = feed_trips(snapshot, now)
            .into_iter()
            .filter(|trip| new(&trip.trip_id));
        if let Some(trip) = self.continuation(candidates) {
            return self.continued_by(trip, snapshot, now, Match::Continuity);
        }
        let status = if at.duration_since(self.seen_at) <= MISSING_FOR {
            Status::Missing
        } else {
            Status::Lost
        };
        Followed {
            status,
            newest: self.newest.max(at),
            ..self.clone()
        }
    }

    /// Whether `trip` can't be the followed one, though its ID may say so, as it's still at
    /// its first stop with no train, and the followed one has a train that had left its
    /// own. The 1 to 7's feed can list a trip twice, for its train and as its schedule's
    /// copy, and keep only the copy: in a 24-hour recording, for 16 trains.
    fn is_only_scheduled(&self, trip: &Trip) -> bool {
        self.has_a_train_on_its_way() && trip.assigned == Some(false) && trip.at_first_stop
    }

    /// Whether the trip has a train, and it had left its first stop.
    fn has_a_train_on_its_way(&self) -> bool {
        let trip = &self.trip;
        trip.assigned == Some(true)
            && !trip.at_first_stop
            && trip.position != Some(Position::NotStarted)
    }

    /// The trip followed from now on: `trip`, found in `snapshot` at `now` to continue
    /// this one `by` a match of IDs or of where and when it stops.
    fn continued_by(
        &self,
        trip: Trip,
        snapshot: &FeedMessage,
        now: Timestamp,
        by: Match,
    ) -> Followed {
        let successor = Successor {
            trip_id: self.trip.trip_id.clone(),
            by,
        };
        self.seen(trip, snapshot, now, Some(successor))
    }

    /// Whether the trip, gone from its feed as of `at`, has ended: it had no stops left,
    /// or at most [`NEAR_END`], and the last one was due by [`ENDS_WITHIN`] after it was
    /// last seen, or is by now.
    ///
    /// By now counts only if it was due within [`MISSING_FOR`] of when the trip was last
    /// seen, as otherwise the trip was lost first. So whether it ended or was lost doesn't
    /// depend on how often the feed is read.
    ///
    /// Without a train, the stops to go are those its schedule had yet to get to: the list
    /// has the others too.
    fn at_its_end(&self, at: Timestamp) -> bool {
        let stops = &self.trip.stops;
        let Some(last) = stops.last() else {
            return true;
        };
        let to_go = if self.trip.assigned == Some(false) {
            stops.iter().filter(|stop| stop.time > self.seen_at).count()
        } else {
            stops.len() + usize::from(self.untimed_end().is_some())
        };
        let due_in = last.time.duration_since(self.seen_at);
        to_go <= NEAR_END && (due_in <= ENDS_WITHIN || (due_in <= MISSING_FOR && last.time <= at))
    }

    /// Of `trips`, the one that continues the trip ([`Match::Continuity`]): on the same
    /// route, express or not alike, in the same direction, its first stop one of the
    /// trip's, due there within [`CONTINUITY`] of the trip's time there; the closest in
    /// time if several are.
    ///
    /// If the trip's train was on its way, only one with a train does. The MTA can give a
    /// running train a new ID and assign the train to it only a minute or two later, as for
    /// 6 of 13 D trains in a morning: until then, the trip is missing.
    fn continuation(&self, trips: impl Iterator<Item = Trip>) -> Option<Trip> {
        let old = &self.trip;
        old.direction?;
        // When the trip was due at each of its stops, the first time if it stops twice.
        let mut due: HashMap<&str, Timestamp> = HashMap::new();
        for stop in &old.stops {
            due.entry(stop.stop_id).or_insert(stop.time);
        }
        trips
            .filter(|trip| trip.trip_id != old.trip_id && same_service(trip, old))
            .filter(|trip| trip.assigned != Some(false) || !self.has_a_train_on_its_way())
            .filter_map(|trip| {
                let next = trip.stops.first()?;
                let then = due.get(next.stop_id)?;
                let apart = next.time.duration_since(*then).abs();
                (apart <= CONTINUITY).then_some((apart, trip))
            })
            .min_by_key(|(apart, _)| *apart)
            .map(|(_, trip)| trip)
    }
}

/// Whether `trip` has left its origin, as far as its feed says.
fn has_left_origin(trip: &Trip) -> bool {
    trip.position != Some(Position::NotStarted)
}

/// Where `trip` normally goes ([`Followed::normally_to`]), and that again if its train is going
/// somewhere else ([`Followed::rerouted_from`]), from what they were before, if it was
/// followed. The first doesn't change once it's known: a train can get the ID of a trip that
/// goes elsewhere, and what the rider was told is where it was going.
///
/// A list with only one stop doesn't say where the train goes. In the recordings, 7 trips that
/// ran as scheduled listed only the stop where the train was, for a refresh or two before they
/// emptied, or for up to half an hour. Nor does one of [two](CUT_SHORT) without a train. So
/// nothing changes with such a list, unless it's where the trip normally goes.
fn rerouted(
    trip: &Trip,
    normally_to: Option<&'static str>,
    rerouted_from: Option<&'static str>,
) -> (Option<&'static str>, Option<&'static str>) {
    let too_short = if trip.assigned == Some(false) {
        CUT_SHORT
    } else {
        1
    };
    let goes_on = trip.stops.len() > too_short || untimed_end(trip).is_some();
    let to = Some(trip.headsign).filter(|&to| goes_on && to != headsigns::UNKNOWN);
    let normally_to = normally_to.or(trip.rerouted_from).or(to);
    let from = if to.is_some() {
        normally_to
    } else {
        rerouted_from
    };
    (normally_to, from.filter(|&from| from != trip.headsign))
}

/// The last stop of `trip`, as its ID and name, if the feed lists it without a time
/// ([`Trip::untimed`]), and so it isn't among the stops ahead: 8 Av, for the L to Manhattan
/// at night.
fn untimed_end(trip: &Trip) -> Option<(&'static str, &'static str)> {
    let ends_at = |stop_id| headsigns::headsign("", Some(stop_id)) == trip.headsign;
    if trip.stops.last().is_some_and(|stop| ends_at(stop.stop_id)) {
        return None;
    }
    let end = trip.untimed.iter().find(|stop_id| ends_at(stop_id))?;
    headsigns::known_stop(end)
}

/// The IDs of the stops known of `trip`, in order: those in `passed`, which it has left, and
/// those ahead.
fn stops_known<'a>(passed: &'a [PassedStop], trip: &'a Trip) -> impl Iterator<Item = &'a str> {
    let ahead = trip.stops.iter().map(|stop| stop.stop_id);
    passed.iter().map(|stop| stop.stop_id).chain(ahead)
}

/// The platform of a stop ID, as a station's are named: `635`, of `635S`.
pub(crate) fn platform(stop_id: &str) -> &str {
    stop_id.strip_suffix(['N', 'S']).unwrap_or(stop_id)
}

/// Whether two trips are on the same route, express or not alike, in the same direction.
fn same_service(a: &Trip, b: &Trip) -> bool {
    a.route == b.route && a.express == b.express && a.direction == b.direction
}

/// The last stops `trip` had left when it was first found, in `snapshot` at `now`, in
/// the order it left them, as far as the snapshot confirms them ([`Followed::found`]).
///
/// Working them out for every running train at every refresh of the 24-hour recording,
/// and comparing them with the stops the train had been seen to leave, one or more were
/// wrong 0.2% of the time on the 1 to 7, 0.1% on the L and 0.7% on the A C E, and none
/// could be told 1.4%, 0.5% and 3.5% of the time.
///
/// Each stop of the feed is looked at a few times at most, so it takes time in
/// proportion to the feed's size: feeds are untrusted. One stop can be there more than
/// once ([`each_once`]).
fn left_before(trip: &Trip, snapshot: &FeedMessage, now: Timestamp) -> Vec<PassedStop> {
    let known = already_left(snapshot, &trip.trip_id);
    if known.at_most <= known.stops.len() {
        return known.stops;
    }
    let trips = feed_trips(snapshot, now);
    // For each train behind, the stops it makes before the trip's. (The trip itself
    // makes none.)
    let behind: Vec<&[TripStop]> = trips
        .iter()
        .filter(|other| same_service(other, trip))
        .filter_map(|other| {
            let before = other.stops.len().checked_sub(trip.stops.len())?;
            let (before, rest) = other.stops.split_at(before);
            (!before.is_empty() && same_stops(rest, &trip.stops)).then_some(before)
        })
        .collect();
    let Some(&nearest) = behind.iter().min_by_key(|stops| stops.len()) else {
        return known.stops;
    };
    let agreed = nearest
        .iter()
        .rev()
        .take(known.at_most)
        .enumerate()
        .take_while(|(back, stop)| {
            behind
                .iter()
                .all(|stops| same_stop(&stops[stops.len() - 1 - back], stop))
        })
        .count();
    let left: Vec<PassedStop> = nearest[nearest.len() - agreed..]
        .iter()
        .map(|stop| PassedStop::unseen(stop.stop_id, stop.name))
        .collect();
    if left.ends_with(&known.stops) {
        left
    } else {
        known.stops
    }
}

/// `stops` in the same order, but each only at its last place, if it's there more than
/// once.
fn each_once(mut stops: Vec<PassedStop>) -> Vec<PassedStop> {
    let mut seen = HashSet::new();
    stops.reverse();
    stops.retain(|stop| seen.insert(stop.stop_id));
    stops.reverse();
    stops
}

/// Whether the train has made the first `gone` stops of its `old` list, which aren't on the
/// `new` one of time `at`, wherever the feed says it is. In a recording of a morning, the B D F
/// M feed had 15 D trains at Bedford Park Blvd for up to an hour after they left it, while their
/// lists lost each stop as they made it. So that's so once all of them were due.
///
/// Seven of those then had the next stops a second apart, always a minute from then, until
/// four went at once. So it's also so for stops [bunched up](BUNCHED_WITHIN) with the one
/// that's now next, all due within [`MADE_WITHIN`], if the rest of the list is as it was: a train
/// sent another way loses stops further on too, or gets new ones.
fn have_been_made(old: &[TripStop], new: &[TripStop], gone: usize, at: Timestamp) -> bool {
    let (left, rest) = old.split_at(gone);
    let apart = |stops: &[TripStop]| stops[1].time.duration_since(stops[0].time).abs();
    left.iter().all(|stop| stop.time <= at)
        || (left
            .iter()
            .all(|stop| stop.time.duration_since(at) <= MADE_WITHIN)
            && same_stops(rest, new)
            && old
                .windows(2)
                .take(gone)
                .all(|stops| apart(stops) <= BUNCHED_WITHIN))
}

/// Where the list `new` starts on the `old` one, if its first stop is on it. Usually, it's
/// the end of it; if a stop is on it twice, that tells which of the two is next.
fn start_on(old: &[TripStop], new: &[TripStop]) -> Option<usize> {
    match old.len().checked_sub(new.len()) {
        Some(gone) if same_stops(&old[gone..], new) => Some(gone),
        _ => {
            let next = new.first()?;
            old.iter().position(|stop| same_stop(stop, next))
        }
    }
}

/// Whether `a` and `b` are the same stops, in the same order.
fn same_stops(a: &[TripStop], b: &[TripStop]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_stop(a, b))
}

/// Whether `a` and `b` are the same stop, whenever the trains are due there.
fn same_stop(a: &TripStop, b: &TripStop) -> bool {
    #[cfg(test)]
    COMPARED.with(|compared| compared.set(compared.get() + 1));
    a.stop_id == b.stop_id
}

#[cfg(test)]
thread_local! {
    /// How many times [`same_stop`] has compared two stops on this thread, for the test
    /// that finding a trip takes time in proportion to its feed.
    static COMPARED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use prost::Message as _;

    use super::*;
    use crate::gtfs_rt::{
        FeedEntity, FeedHeader, NyctTripDescriptor, StopTimeEvent, StopTimeUpdate, TripDescriptor,
        TripUpdate, VehiclePosition, VehicleStopStatus,
    };

    /// The time of the first snapshot in these tests: 2026-12-19 04:28:38 New York
    /// time, as in the recording.
    const START: i64 = 1_797_672_518;

    /// An instant `offset` seconds after [`START`].
    fn at(offset: i64) -> Timestamp {
        Timestamp::from_second(START + offset).unwrap()
    }

    /// A stop time update at `stop_id`, `offset` seconds after [`START`].
    fn stop(stop_id: &str, offset: i64) -> StopTimeUpdate {
        StopTimeUpdate {
            stop_id: Some(stop_id.to_owned()),
            arrival: Some(StopTimeEvent {
                time: Some(START + offset),
            }),
            departure: None,
        }
    }

    /// A trip update.
    fn trip(trip_id: &str, route_id: &str, stops: Vec<StopTimeUpdate>) -> TripUpdate {
        TripUpdate {
            trip: TripDescriptor {
                trip_id: Some(trip_id.to_owned()),
                route_id: Some(route_id.to_owned()),
                nyct: None,
            },
            stop_time_update: stops,
        }
    }

    /// A snapshot generated `offset` seconds after [`START`], holding `trips`.
    fn snapshot(offset: i64, trips: Vec<TripUpdate>) -> FeedMessage {
        FeedMessage {
            header: FeedHeader {
                gtfs_realtime_version: "1.0".to_owned(),
                timestamp: Some((START + offset).unsigned_abs()),
            },
            entity: trips
                .into_iter()
                .enumerate()
                .map(|(i, trip)| FeedEntity {
                    id: i.to_string(),
                    trip_update: Some(trip),
                    vehicle: None,
                })
                .collect(),
        }
    }

    /// A downtown 6 at 125 St in `first` seconds and on down the line to Brooklyn
    /// Bridge, under `trip_id`.
    fn six(trip_id: &str, first: i64) -> TripUpdate {
        trip(
            trip_id,
            "6",
            vec![
                stop("621S", first),
                stop("622S", first + 90),
                stop("623S", first + 180),
                stop("635S", first + 1200),
                stop("640S", first + 1740),
            ],
        )
    }

    /// The downtown 6 `023950_6..S01R`, followed from the snapshot at [`START`].
    fn followed() -> Followed {
        let first = snapshot(0, vec![six("023950_6..S01R", 100)]);
        let (_, trip) = trip_stops([&first], "023950_6..S01R", at(0)).unwrap();
        Followed::new(trip, at(0))
    }

    /// The stop IDs of `followed`'s trip.
    fn stop_ids(followed: &Followed) -> Vec<&str> {
        followed
            .trip
            .stops
            .iter()
            .map(|stop| stop.stop_id)
            .collect()
    }

    /// Under its ID, the trip is running, with its stops as they are now, seen at the
    /// snapshot's time.
    #[test]
    fn still_there() {
        let mut moved = six("023950_6..S01R", 40);
        moved.stop_time_update.remove(0);
        let next = followed().next(&snapshot(30, vec![moved]), at(31));
        assert_eq!(next.status, Status::Running);
        assert_eq!(next.seen_at, at(30));
        assert_eq!(next.trip.trip_id, "023950_6..S01R");
        assert_eq!(stop_ids(&next), ["622S", "623S", "635S", "640S"]);
        assert_eq!(next.successor_of, None);
    }

    /// Renamed to its base ID, as the recording saw this very trip at 04:29:08, it's
    /// followed at once under its new ID; and back from it, as the base matches too.
    /// Another trip with another base isn't taken for it.
    #[test]
    fn renamed() {
        let next = followed().next(
            &snapshot(30, vec![six("024000_6..S01R", 400), six("023950_6..S", 36)]),
            at(30),
        );
        assert_eq!(next.status, Status::Running);
        assert_eq!(next.trip.trip_id, "023950_6..S");
        assert_eq!(
            next.successor_of,
            Some(Successor {
                trip_id: "023950_6..S01R".to_owned(),
                by: Match::BaseId,
            })
        );
        assert_eq!(next.trip.stops[0].time, at(36));
        // It stays the trip it continues until another change.
        let later = next.next(&snapshot(60, vec![six("023950_6..S", 10)]), at(60));
        assert_eq!(later.successor_of, next.successor_of);
        let back = next.next(&snapshot(90, vec![six("023950_6..S01R", 0)]), at(90));
        assert_eq!(back.trip.trip_id, "023950_6..S01R");
        assert_eq!(back.successor_of.unwrap().trip_id, "023950_6..S");
    }

    /// Gone for up to five minutes, by the feed's clock, it's missing, with its last
    /// known stops and the time it was last seen; then lost, if nothing continues it.
    /// Back within the five minutes, it's running again.
    #[test]
    fn missing_then_lost() {
        let start = followed();
        let other = || vec![six("024500_6..S01R", 300)];
        let missing = start.next(&snapshot(30, other()), at(30));
        assert_eq!(missing.status, Status::Missing);
        assert_eq!(
            (missing.seen_at, &missing.trip),
            (start.seen_at, &start.trip)
        );
        let still = missing.next(&snapshot(300, other()), at(300));
        assert_eq!(still.status, Status::Missing, "five minutes exactly");
        // The wall clock doesn't count: a feed that stopped updating keeps it missing.
        let stale = missing.next(&snapshot(30, other()), at(3600));
        assert_eq!(stale.status, Status::Missing);
        let lost = still.next(&snapshot(301, other()), at(301));
        assert_eq!(lost.status, Status::Lost);
        assert!(lost.is_over());
        assert_eq!(lost.seen_at, start.seen_at);
        // A lost trip stays lost, even if it comes back.
        let again = lost.next(&snapshot(330, vec![six("023950_6..S01R", 0)]), at(330));
        assert_eq!(again.status, Status::Lost);

        let back = missing.next(&snapshot(120, vec![six("023950_6..S01R", 0)]), at(120));
        assert_eq!((back.status, back.seen_at), (Status::Running, at(120)));
    }

    /// A trip with one or two stops to go that leaves its feed when its last stop is due, or
    /// was last seen up to two minutes before, has ended, however long after that the next
    /// snapshot is. With three to go, it's missing, then lost, though all its stops are
    /// long due: its train is held somewhere.
    #[test]
    fn ended() {
        for left in [120, 30, -30, -600] {
            for gone in [30, 300, 1800] {
                for stops in [1, 2] {
                    let seen = near_its_end(stops, left);
                    let ended = seen.next(&snapshot(gone, Vec::new()), at(gone));
                    assert_eq!(ended.status, Status::Ended, "{stops} {left} {gone}");
                    assert!(ended.is_over());
                }
            }
            let held = near_its_end(3, left);
            let missing = held.next(&snapshot(300, Vec::new()), at(300));
            assert_eq!(missing.status, Status::Missing, "{left}");
            let lost = missing.next(&snapshot(301, Vec::new()), at(301));
            assert_eq!(lost.status, Status::Lost, "{left}");
        }
        // A trip with no stops left has ended once it's gone.
        let mut empty = followed();
        empty.trip.stops.clear();
        assert_eq!(
            empty.next(&snapshot(30, Vec::new()), at(30)).status,
            Status::Ended
        );
    }

    /// The followed 6, last seen at [`START`] with its last `stops` stops to go, of three,
    /// a minute apart, the last one due `left` seconds later.
    fn near_its_end(stops: usize, left: i64) -> Followed {
        let list = [("623S", left - 120), ("635S", left - 60), ("640S", left)];
        let list = list[3 - stops..].iter();
        let list = list.map(|(id, time)| stop(id, *time)).collect();
        let next = followed().next(&snapshot(0, vec![trip("023950_6..S01R", "6", list)]), at(0));
        assert_eq!(
            (next.status, next.trip.stops.len()),
            (Status::Running, stops)
        );
        next
    }

    /// A trip last seen with one or two stops to go is missing until its last stop is due
    /// by the feed's clock, and has then ended, if that's within the five minutes it can
    /// be missing; if not, it's lost, and stays so. With three to go, it's lost either
    /// way. Whether the feed was read in between makes no difference.
    #[test]
    fn ended_near_the_end() {
        let gone = |followed: &Followed, offset| {
            let next = followed.next(&snapshot(offset, Vec::new()), at(offset));
            (next.status, next)
        };
        for stops in [1, 2] {
            for left in [121, 240, 300] {
                let case = format!("{stops} stops, {left} seconds");
                let seen = near_its_end(stops, left);
                let (status, missing) = gone(&seen, left - 1);
                assert_eq!(status, Status::Missing, "{case}");
                // It isn't due by the feed's clock yet, however late it is here.
                let stale = missing.next(&snapshot(left - 1, Vec::new()), at(left + 60));
                assert_eq!(stale.status, Status::Missing, "{case}");
                assert_eq!(gone(&missing, left).0, Status::Ended, "{case}");
                assert_eq!(gone(&seen, left).0, Status::Ended, "{case}");
                assert_eq!(gone(&seen, 1800).0, Status::Ended, "{case}");
            }
            let seen = near_its_end(stops, 301);
            let (status, missing) = gone(&seen, 300);
            assert_eq!(status, Status::Missing);
            let (status, lost) = gone(&missing, 301);
            assert_eq!(status, Status::Lost, "lost as its last stop is due");
            assert_eq!(gone(&lost, 330).0, Status::Lost);
            assert_eq!(gone(&seen, 1800).0, Status::Lost);
        }
        let seen = near_its_end(3, 240);
        let (status, missing) = gone(&seen, 240);
        assert_eq!(status, Status::Missing);
        assert_eq!(gone(&missing, 301).0, Status::Lost);
        assert_eq!(gone(&seen, 1800).0, Status::Lost);
    }

    /// While a trip near its end is missing, until its last stop is due, another trip can
    /// take over from it, by where and when it stops or by its base ID.
    #[test]
    fn continued_near_the_end() {
        let missing = near_its_end(2, 240).next(&snapshot(60, Vec::new()), at(60));
        assert_eq!(missing.status, Status::Missing);
        for (trip_id, by) in [
            ("030000_6..S", Match::Continuity),
            ("023950_6..S", Match::BaseId),
        ] {
            let stops = vec![stop("635S", 200), stop("640S", 260)];
            let new = snapshot(239, vec![trip(trip_id, "6", stops)]);
            let next = missing.next(&new, at(239));
            assert_eq!(next.status, Status::Running);
            assert_eq!(next.trip.trip_id, trip_id);
            assert_eq!(next.successor_of.unwrap().by, by);
        }
    }

    /// The snapshots under `tests/fixtures/follow/` with names, cut from the recordings of
    /// December 18 to 19 and December 23, 2026 to the trips on one route in one direction,
    /// each entity as the feed had it:
    ///
    /// - `unassigned/`: uptown Qs on December 23 at 01:23:29, 01:24:29, 01:24:59 and
    ///   01:26:29. `007450_Q..N39X002` has no train, and its schedule plays through Neck
    ///   Rd; in the third, it has one, stopped at Coney Island, which leaves there.
    /// - `lost/`: Es to Jamaica on December 18 at 19:51:00, 19:54:32 and 19:55:02.
    ///   `114200_E..N72R` is gone from the last two; it was back later, short of its end.
    /// - `ending/`: Ls to 8 Av on December 23 at 00:28:27, 00:32:57 and 00:33:27.
    ///   `143450_L..N`, at 6 Av in the first, is gone from the others. It was due at 8 Av
    ///   four seconds after the second.
    /// - `skipping/`: uptown As on December 23 at 01:06:58, 01:07:28 and 01:08:28, as
    ///   `141800_A..N04R`, gone from 125 St, changes to run express past 135 St.
    /// - `staten-island/`: Staten Island Railway trains to Tottenville on December 23 at
    ///   01:46:53, 01:47:23, 01:48:23 and 01:48:53. `006600_SI.S03R` is at Arthur Kill, the
    ///   stop before the last, in the first, has left it in the next two, and is gone from
    ///   the fourth. And at 05:49:35, once the feed gives real times: `030600_SI.S03R` has
    ///   left Arthur Kill, and is due at Tottenville in a minute.
    /// - `copy/`: uptown 1s on December 18 at 19:52:27 and 19:52:57. `116300_1..N15R`, at
    ///   96 St in the first, is `116300_1..N` in the second, where the old ID has only the
    ///   schedule's copy, at South Ferry.
    /// - `copy-end/`: uptown 6s on December 18 at 21:51:03 and 21:52:03. `124450_6..N` is at
    ///   its last stop, Pelham Bay Park, in the first, and only the schedule's copy of it,
    ///   which was already there, is in the second.
    /// - `stuck/`: uptown 2s on December 19 at 02:39:37 and 02:40:07. `149350_2..N04R` is
    ///   held at 219 St in the first, overdue at every stop, and gone from the second.
    /// - `waiting/`: downtown Rs on December 23 at 04:55:25, 05:00:56 and 05:02:56.
    ///   `029500_R..S27R` has no train at Whitehall St, its first stop, in the first; its
    ///   schedule is past three stops in the second; and it has one, at Jay St, in the third.
    /// - `unrun/`: Franklin Av shuttles to Prospect Park on December 23 at 01:40:20,
    ///   01:42:51, 01:43:51 and 01:46:51. `010000_FS.S01R` never has a train: its schedule
    ///   starts, goes past two of its four stops, and is gone from the last two.
    /// - `unmoved/`: a D to Coney Island, `031500_D..S05R`, on December 23 at 05:28:03 and
    ///   05:28:33. It has left stop after stop, but is still reported at Bedford Park Blvd.
    /// - `bunched/`: a D, `053625_D..S14R`, on December 23 at 09:38:11 and 09:38:41, whose
    ///   list lost its first four stops in the second.
    /// - `rerouted/`: an F to Kings Hwy, `042100_F..S55R`, on December 23 at 07:45:06,
    ///   07:45:40, 07:47:37 and 07:48:05. From the second on, its list ends at 2 Av.
    /// - `other-tracks/`: a C to Euclid Av, `033000_C..S05R`, on December 23 at 06:04:59,
    ///   06:05:29 and 06:07:59, sent down the F's tracks to Jay St from the second on.
    /// - `garbled/`: an R sent to 96 St, `043150_R..N93R`, on December 23 at 07:51:05,
    ///   07:51:35, 07:52:05 and 07:54:05. In the second, its list is a normal R's.
    /// - `passing/`: an L to Canarsie, `052200_L..S`, on December 23 at 08:49:32, 08:50:02,
    ///   08:51:02 and 08:52:02, which skips 3 Av and 1 Av from the second on.
    /// - `night/`: an L to 8 Av, `006300_L..N`, on December 23 at 01:43:27 and 01:43:57,
    ///   without a time there in the first and with one in the second.
    /// - `elsewhere/`: an A, `043250_A..S58R`, on December 23 at 07:10:32 and 07:11:03, to
    ///   Far Rockaway in the first and to Lefferts Blvd in the second.
    /// - `shortened/`: a 7, `054600_7..N`, on December 23 at 09:05:07 and 09:06:07, to
    ///   Flushing in the first and to 111 St in the second, beside its schedule's copy.
    /// - `cut/`: a J to Broad St, `129900_J..S12R`, on December 23 at 00:20:22, at Marcy Av,
    ///   the last stop it lists.
    fn recorded(bytes: &[u8]) -> (FeedMessage, Timestamp) {
        let feed = FeedMessage::decode(bytes).unwrap();
        let clock = feed_clock(&feed, Timestamp::MAX);
        (feed, clock)
    }

    /// A real E gone from its feed at Briarwood, with three more stops to go, isn't taken
    /// to have reached them once its last stop is due.
    #[test]
    fn real_trip_lost_on_the_way() {
        let (first, now) = recorded(include_bytes!(
            "../tests/fixtures/follow/lost/1/gtfs-ace.pb"
        ));
        let (_, trip) = trip_stops([&first], "114200_E..N72R", now).unwrap();
        let mut followed = Followed::found(trip, &first, now);
        assert_eq!(stop_ids(&followed), ["F05N", "G07N", "G06N", "G05N"]);
        let left = followed.passed.clone();
        let mut clock = now;
        for bytes in [
            &include_bytes!("../tests/fixtures/follow/lost/2/gtfs-ace.pb")[..],
            include_bytes!("../tests/fixtures/follow/lost/3/gtfs-ace.pb"),
        ] {
            let (feed, now) = recorded(bytes);
            followed = followed.next(&feed, now);
            assert_eq!(followed.status, Status::Missing);
            assert_eq!(followed.passed, left);
            // Due there by now, or soon, but not when it was last seen.
            clock = now;
        }
        let last = followed.trip.stops[3].time;
        assert!(last.duration_since(clock) <= ENDS_WITHIN);
    }

    /// A real L gone from its feed at 6 Av, the stop before its last, as most are: it's
    /// missing until it's due at 8 Av, and has then ended.
    #[test]
    fn real_trip_near_its_end() {
        let (first, now) = recorded(include_bytes!(
            "../tests/fixtures/follow/ending/1/gtfs-l.pb"
        ));
        let (_, trip) = trip_stops([&first], "143450_L..N", now).unwrap();
        let seen = Followed::found(trip, &first, now);
        assert_eq!(seen.trip.position, Some(Position::AtStop));
        assert_eq!(stop_ids(&seen), ["L02N", "L01N"]);
        let (before, now) = recorded(include_bytes!(
            "../tests/fixtures/follow/ending/2/gtfs-l.pb"
        ));
        assert_eq!(seen.trip.stops[1].time.duration_since(now).as_secs(), 4);
        let missing = seen.next(&before, now);
        assert_eq!(missing.status, Status::Missing);
        let (after, now) = recorded(include_bytes!(
            "../tests/fixtures/follow/ending/3/gtfs-l.pb"
        ));
        let ended = missing.next(&after, now);
        assert_eq!(ended.status, Status::Ended);
        assert_eq!(ended.passed, seen.passed);
    }

    /// A train's trip isn't followed to the schedule's copy of it that's left under its ID,
    /// waiting at the first stop without a train: it's missing, or goes on under another
    /// ID. That goes for one that has left its first stop: before that, a train taken off
    /// a trip leaves its schedule, and so does a trip that never had one.
    #[test]
    fn copies_left_behind() {
        let id = "023950_6..S01R";
        let listed = |trip_id: &str, from: usize, assigned: Option<bool>, waiting: bool| {
            let mut trip = six(trip_id, 100);
            trip.stop_time_update.drain(..from);
            if waiting {
                let first = &mut trip.stop_time_update[0];
                first.departure = first.arrival.take();
            }
            let nyct = NyctTripDescriptor {
                is_assigned: assigned,
            };
            trip.trip.nyct = Some(nyct.encode_to_vec());
            trip
        };
        let copy = || listed(id, 0, None, true);
        let start = |trip| found(&snapshot(0, vec![trip]), id);
        let gone = start(listed(id, 1, Some(true), false));
        let missing = gone.next(&snapshot(30, vec![copy()]), at(30));
        assert_eq!(missing.status, Status::Missing);
        assert_eq!((missing.seen_at, &missing.trip), (at(0), &gone.trip));
        let lost = missing.next(&snapshot(301, vec![copy()]), at(301));
        assert_eq!(lost.status, Status::Lost);
        let train = listed(id, 2, Some(true), false);
        let back = missing.next(&snapshot(60, vec![train]), at(60));
        assert_eq!((back.status, stop_ids(&back)[0]), (Status::Running, "623S"));

        // Nor is it taken for the train by its base ID.
        let bare = listed("023950_6..S", 0, None, true);
        let next = missing.next(&snapshot(60, vec![copy(), bare]), at(60));
        assert_eq!(next.status, Status::Missing);
        let renamed = listed("023950_6..S", 1, Some(true), false);
        let next = missing.next(&snapshot(60, vec![copy(), renamed]), at(60));
        assert_eq!(next.trip.trip_id, "023950_6..S");

        // Without its train, a trip on its way, or one waiting that has one, is itself.
        for (assigned, from, waiting) in [(None, 1, false), (Some(true), 0, true)] {
            let trip = listed(id, from, assigned, waiting);
            let next = gone.next(&snapshot(30, vec![trip]), at(30));
            assert_eq!(next.status, Status::Running, "{assigned:?}");
        }
        for (assigned, from, waiting) in [(Some(true), 0, true), (None, 0, true), (None, 1, false)]
        {
            let start = start(listed(id, from, assigned, waiting));
            let next = start.next(&snapshot(30, vec![copy()]), at(30));
            assert_eq!(next.status, Status::Running, "{assigned:?} {from}");
        }
        // Nor has a train left that's reported at its first stop, before any other, though
        // it's listed as on its way, or that waits at a stop riders don't know.
        let mut early = snapshot(0, vec![listed(id, 0, Some(true), false)]);
        let there = VehicleStopStatus::StoppedAt;
        early.entity.push(vehicle(id, there, "621S", 0));
        let mut yard = listed(id, 0, Some(true), true);
        yard.stop_time_update[0].stop_id = Some("XXXS".to_owned());
        for first in [early, snapshot(0, vec![yard])] {
            let next = found(&first, id).next(&snapshot(30, vec![copy()]), at(30));
            assert_eq!(next.status, Status::Running);
        }
    }

    /// A real 1 at 96 St that's renamed, and a real 6 at the end of its trip, whose
    /// schedules' copies stay in the feed under their old IDs: the 1 is followed under its
    /// new ID, and the 6's trip has ended.
    #[test]
    fn real_copies_left_behind() {
        let (first, now) = recorded(include_bytes!("../tests/fixtures/follow/copy/1/gtfs.pb"));
        let (_, trip) = trip_stops([&first], "116300_1..N15R", now).unwrap();
        let train = Followed::found(trip, &first, now);
        assert_eq!(train.trip.stops[0].name, "96 St");
        let (second, now) = recorded(include_bytes!("../tests/fixtures/follow/copy/2/gtfs.pb"));
        let (_, copy) = trip_stops([&second], "116300_1..N15R", now).unwrap();
        assert_eq!(
            (copy.assigned, copy.stops[0].name),
            (Some(false), "South Ferry")
        );
        let next = train.next(&second, now);
        assert_eq!(next.trip.trip_id, "116300_1..N");
        assert_eq!(next.trip.position, Some(Position::AtStop));
        assert_eq!(next.trip.stops[0].name, "96 St");
        assert_eq!(next.passed, train.passed);

        let (first, now) = recorded(include_bytes!(
            "../tests/fixtures/follow/copy-end/1/gtfs.pb"
        ));
        let (_, trip) = trip_stops([&first], "124450_6..N", now).unwrap();
        let train = Followed::found(trip, &first, now);
        assert_eq!(stop_ids(&train), ["601N"]);
        let (second, now) = recorded(include_bytes!(
            "../tests/fixtures/follow/copy-end/2/gtfs.pb"
        ));
        assert!(trip_stops([&second], "124450_6..N", now).is_some());
        let ended = train.next(&second, now);
        assert_eq!(ended.status, Status::Ended);
        assert_eq!(ended.trip, train.trip);
    }

    /// A real 2 held at 219 St, with five stops to go, until its times had all run
    /// out, isn't taken to have got to the last once it's gone from its feed.
    #[test]
    fn real_trip_held() {
        let (first, now) = recorded(include_bytes!("../tests/fixtures/follow/stuck/1/gtfs.pb"));
        let (_, trip) = trip_stops([&first], "149350_2..N04R", now).unwrap();
        let held = Followed::found(trip, &first, now);
        assert_eq!(held.trip.position, Some(Position::AtStop));
        assert_eq!(stop_ids(&held), ["207N", "206N", "205N", "204N", "201N"]);
        assert!(held.trip.stops.iter().all(|stop| stop.time < now));
        let (gone, now) = recorded(include_bytes!("../tests/fixtures/follow/stuck/2/gtfs.pb"));
        assert_eq!(held.next(&gone, now).status, Status::Missing);
    }

    /// The Q `1_Q..N` through `stops`, two minutes apart, with a train or not as `assigned`
    /// says, as its schedule plays it from START + 60: `offset` seconds after [`START`],
    /// without the first `gone` of them. The feed has a position for it even without a
    /// train.
    fn played(offset: i64, assigned: Option<bool>, stops: &[&str], gone: usize) -> FeedMessage {
        let mut trip = through("1_Q..N", "Q", stops);
        trip.stop_time_update.drain(..gone);
        let nyct = NyctTripDescriptor {
            is_assigned: assigned,
        };
        trip.trip.nyct = Some(nyct.encode_to_vec());
        let mut feed = snapshot(offset, vec![trip]);
        let sequence = gone.saturating_sub(1);
        let there = stops[sequence];
        feed.entity.push(vehicle(
            "1_Q..N",
            VehicleStopStatus::StoppedAt,
            there,
            u32::try_from(sequence).unwrap(),
        ));
        feed
    }

    /// The stops of the trip played by [`played`]: the first ones of the uptown Q.
    const Q: [&str; 5] = ["D43N", "D42N", "D41N", "D40N", "D39N"];

    /// While no train is assigned, a trip that waits at its first stop goes on doing so:
    /// the stops its schedule goes past stay, with the times they had, and none is left.
    #[test]
    fn stops_stay_without_a_train() {
        let start = found(&played(0, None, &Q, 0), "1_Q..N");
        let mut now = start.clone();
        for (offset, gone) in [(30, 0), (90, 1), (210, 2), (220, 2), (450, 4)] {
            now = now.next(&played(offset, None, &Q, gone), at(offset));
            assert_eq!(now.status, Status::Running);
            assert_eq!(now.trip, start.trip, "{offset}");
            assert_eq!((now.seen_at, passed(&now)), (at(offset), vec![]));
        }
        // All at once, as after a gap.
        let missing = start.next(&snapshot(60, Vec::new()), at(60));
        let back = missing.next(&played(450, None, &Q, 4), at(450));
        assert_eq!(back.trip, start.trip);

        // A trip found on its way, by its schedule, is nowhere known, and stays so.
        let start = found(&played(90, None, &Q, 1), "1_Q..N");
        assert_eq!(start.trip.position, None);
        let next = start.next(&played(210, None, &Q, 2), at(210));
        assert_eq!(next.trip, start.trip);

        // The times of the stops still listed are the feed's.
        let mut late = played(210, None, &Q, 2);
        let list = late.entity[0].trip_update.as_mut().unwrap();
        list.stop_time_update[0] = stop("D41N", 400);
        let next = start.next(&late, at(210));
        assert_eq!(stop_ids(&next), Q[1..]);
        let times: Vec<_> = next.trip.stops.iter().map(|stop| stop.time).collect();
        assert_eq!(times, [at(180), at(400), at(420), at(540)]);
    }

    /// Only the stops that were due stay: one gone before is one the trip isn't to make any
    /// more, as when it's changed to start or end elsewhere.
    #[test]
    fn stops_off_the_schedule_go() {
        let start = found(&played(0, None, &Q, 0), "1_Q..N");
        let changed = start.next(&played(59, None, &Q, 1), at(59));
        assert_eq!(stop_ids(&changed), Q[1..]);
        assert_eq!(changed.trip.position, None);
        let due = start.next(&played(60, None, &Q, 1), at(60));
        assert_eq!(stop_ids(&due), Q);
        let shorter = start.next(&played(60, None, &Q[..3], 1), at(60));
        assert_eq!(stop_ids(&shorter), Q[..3]);
        // Now by another way altogether.
        let elsewhere = start.next(&played(90, None, &["R42N", "R41N"], 0), at(90));
        assert_eq!(stop_ids(&elsewhere), ["R42N", "R41N"]);
    }

    /// Once a train is assigned, the trip is where that train is: its stops are the feed's,
    /// and those left are that train's, from then on. Taken off again, it leaves only the
    /// schedule.
    #[test]
    fn a_train_is_assigned() {
        let start = found(&played(0, None, &Q, 0), "1_Q..N");
        let waited = start.next(&played(330, None, &Q, 3), at(330));
        assert_eq!(stop_ids(&waited), Q);

        // Its train is behind the schedule, or ahead of it.
        let behind = waited.next(&played(360, Some(true), &Q, 1), at(360));
        assert_eq!(behind.trip.position, Some(Position::OnTheWay));
        assert_eq!(stop_ids(&behind), Q[1..]);
        assert_eq!(passed(&behind), [("D43N", None)]);
        let later = behind.next(&played(390, Some(true), &Q, 2), at(390));
        assert_eq!(passed(&later), [("D43N", None), ("D42N", Some(390))]);
        let ahead = waited.next(&played(360, Some(true), &Q, 4), at(360));
        assert_eq!(stop_ids(&ahead), ["D39N"]);
        assert_eq!(passed(&ahead), [("D40N", None)]);

        // What the schedule goes past from then on stays, but the train isn't anywhere.
        let gone = later.next(&played(420, None, &Q, 3), at(420));
        assert_eq!((gone.trip.position, passed(&gone)), (None, vec![]));
        assert_eq!(stop_ids(&gone), Q[2..]);
    }

    /// A trip found at its origin has started there from then on: as its train leaves, while
    /// it's missing, under a new ID, and with a train that comes late, unless the first stop
    /// known to be left is one further on.
    #[test]
    fn found_at_its_origin() {
        let train = found(&played(0, Some(true), &Q, 0), "1_Q..N");
        let plan = found(&played(0, None, &Q, 0), "1_Q..N");
        for start in [&train, &plan] {
            assert_eq!(start.trip.position, Some(Position::NotStarted));
            assert!(!start.started_earlier);
        }
        let left = train.next(&played(90, Some(true), &Q, 1), at(90));
        assert_eq!(passed(&left), [("D43N", Some(90))]);
        let missing = left.next(&snapshot(120, Vec::new()), at(120));
        assert_eq!(missing.status, Status::Missing);
        let back = missing.next(&played(210, Some(true), &Q, 3), at(210));
        assert_eq!(passed(&back).len(), 3);
        // Taken back, as a feed does now and then, or in the feed without its position.
        let returned = left.next(&played(120, Some(true), &Q, 0), at(120));
        assert_eq!(passed(&returned), []);
        let mut unknown = played(120, Some(true), &Q, 0);
        unknown.entity.truncate(1);
        let unknown = left.next(&unknown, at(120));
        assert_eq!((unknown.trip.position, passed(&unknown)), (None, vec![]));
        for followed in [&left, &missing, &back, &returned, &unknown] {
            assert!(!followed.started_earlier);
        }
        for new in ["1_Q..N01R", "2_Q..N"] {
            let mut feed = played(90, Some(true), &Q, 1);
            feed.entity.truncate(1);
            let trip = feed.entity[0].trip_update.as_mut().unwrap();
            trip.trip.trip_id = Some(new.to_owned());
            for start in [&left, &missing] {
                let next = start.next(&feed, at(120));
                assert_eq!(next.trip.trip_id, new);
                assert_eq!(passed(&next), [("D43N", Some(90))]);
                assert!(!next.started_earlier, "{new}");
            }
        }

        let waited = plan.next(&played(330, None, &Q, 3), at(330));
        assert!(!waited.started_earlier);
        let late = waited.next(&played(360, Some(true), &Q, 1), at(360));
        assert_eq!(
            (inferred(&late), late.started_earlier),
            (vec!["D43N"], false)
        );
        let ahead = waited.next(&played(360, Some(true), &Q, 4), at(360));
        assert_eq!(
            (inferred(&ahead), ahead.started_earlier),
            (vec!["D40N"], true)
        );
    }

    /// A trip found further on has started earlier, and so it has once the stop it was then
    /// on its way to is left; unless it's then at an origin after all. If trains behind it
    /// tell some of the stops it has left, whether the first is its origin isn't known.
    #[test]
    fn found_past_its_origin() {
        let start = followed();
        assert_eq!((start.trip.position, passed(&start)), (None, vec![]));
        assert!(start.started_earlier);
        let mut list = six("023950_6..S", 100);
        list.stop_time_update.remove(0);
        let left = start.next(&snapshot(30, vec![list]), at(30));
        assert_eq!(left.successor_of.as_ref().unwrap().by, Match::BaseId);
        assert_eq!(passed(&left), [("621S", Some(30))]);
        assert!(left.started_earlier);
        assert!(!found(&played(0, Some(true), &Q, 2), "1_Q..N").started_earlier);
        // Its trip goes on as a new one, which starts at the next stop.
        let mut turned = six("030000_6..S", 190);
        turned.stop_time_update.drain(..1);
        let next = &mut turned.stop_time_update[0];
        next.departure = next.arrival.take();
        let turned = left.next(&snapshot(60, vec![turned]), at(60));
        assert_eq!(turned.trip.position, Some(Position::NotStarted));
        assert_eq!(passed(&turned), [("621S", Some(30))]);
        assert!(turned.started_earlier);

        let schedule = found(&played(90, None, &Q, 1), "1_Q..N");
        assert!(schedule.started_earlier);
        let waits = schedule.next(&played(120, Some(true), &Q, 0), at(120));
        assert_eq!(waits.trip.position, Some(Position::NotStarted));
        assert!(!waits.started_earlier);
        let late = schedule.next(&played(120, Some(true), &Q, 1), at(120));
        assert_eq!(
            (inferred(&late), late.started_earlier),
            (vec!["D43N"], false)
        );
        // Sent another way, it's found again.
        let waiting = found(&played(0, None, &Q, 0), "1_Q..N");
        let elsewhere = waiting.next(&played(90, None, &["R42N", "R41N"], 0), at(90));
        assert!(!elsewhere.started_earlier);
        let mut elsewhere = played(90, Some(true), &["R42N", "R41N"], 0);
        elsewhere.entity.truncate(1);
        let elsewhere = waiting.next(&elsewhere, at(90));
        assert_eq!(
            (elsewhere.trip.position, passed(&elsewhere)),
            (None, vec![])
        );
        assert!(elsewhere.started_earlier);
    }

    /// A trip that takes over from one without a train, by its ID or by where and when it
    /// stops, keeps the stops that no train has made as long as it has no train either; and
    /// it can be matched at one of those, as a late train is.
    #[test]
    fn continued_without_a_train() {
        let id = |mut feed: FeedMessage, new: &str| {
            let trip = feed.entity[0].trip_update.as_mut().unwrap();
            trip.trip.trip_id = Some(new.to_owned());
            feed.entity.truncate(1);
            feed
        };
        let start = found(&id(played(0, None, &Q, 0), "1_Q..N01R"), "1_Q..N01R");
        let waited = start.next(&id(played(210, None, &Q, 2), "1_Q..N01R"), at(210));
        assert_eq!(stop_ids(&waited), Q);
        for (new, by) in [("1_Q..N", Match::BaseId), ("2_Q..N", Match::Continuity)] {
            let plan = waited.next(&id(played(240, None, &Q, 2), new), at(240));
            assert_eq!(plan.trip.trip_id, new);
            assert_eq!(plan.successor_of.as_ref().unwrap().by, by);
            assert_eq!(stop_ids(&plan), Q);
            assert_eq!(passed(&plan), []);
        }
        // Due at the second stop two minutes after the schedule was, with a train.
        let mut late = played(240, Some(true), &Q, 1);
        for stop in &mut late.entity[0]
            .trip_update
            .as_mut()
            .unwrap()
            .stop_time_update
        {
            let arrival = stop.arrival.as_mut().unwrap();
            arrival.time = arrival.time.map(|time| time + 120);
        }
        let late = waited.next(&id(late, "2_Q..N"), at(240));
        assert_eq!(late.successor_of.as_ref().unwrap().by, Match::Continuity);
        assert_eq!(stop_ids(&late), Q[1..]);
    }

    /// A train at a stop that's then reported on its way there hasn't gone back, once it's due
    /// there: it's still at it, until the feed drops the stop. One that isn't due there yet was
    /// never there.
    #[test]
    fn never_back_on_the_way_to_its_stop() {
        use VehicleStopStatus::{InTransitTo, StoppedAt};
        let refresh = |offset, gone: usize, status, stop: &str| {
            let mut feed = played(offset, Some(true), &Q, gone);
            feed.entity.pop();
            feed.entity.push(vehicle("1_Q..N", status, stop, 3));
            feed
        };
        let position = |followed: &Followed| followed.trip.position.unwrap();
        let there = found(&refresh(0, 2, StoppedAt, Q[2]), "1_Q..N");
        let due = there.trip.stops[0].time.as_second() - START;
        assert_eq!(position(&there), Position::AtStop);
        for (offset, expected) in [
            (due - 1, Position::OnTheWay),
            (due, Position::AtStop),
            (due + 30, Position::AtStop),
        ] {
            let next = there.next(&refresh(offset, 2, InTransitTo, Q[2]), at(offset));
            assert_eq!(position(&next), expected, "{offset}");
        }
        let held = there.next(&refresh(due, 2, InTransitTo, Q[2]), at(due));
        let left = held.next(&refresh(due + 30, 3, InTransitTo, Q[3]), at(due + 30));
        assert_eq!(position(&left), Position::OnTheWay);
        assert_eq!(passed(&left), [(Q[2], Some(due + 30))]);
        let found = found(&refresh(due, 2, InTransitTo, Q[2]), "1_Q..N");
        assert_eq!(position(&found), Position::OnTheWay);
    }

    /// A trip with no train doesn't continue one whose train was on its way, though it's due
    /// at the same stop at the same time: once a train is assigned to it, it does. One that
    /// hadn't left, or never had a train, can be continued by it.
    #[test]
    fn only_a_train_continues_a_train() {
        let new = |offset, assigned| {
            let mut feed = played(offset, assigned, &Q, 2);
            for entity in &mut feed.entity {
                if let Some(trip) = &mut entity.trip_update {
                    trip.trip.trip_id = Some("2_Q..N".to_owned());
                }
            }
            feed.entity.pop();
            feed
        };
        let train = found(&played(0, Some(true), &Q, 2), "1_Q..N");
        let missing = train.next(&new(30, None), at(30));
        assert_eq!(missing.status, Status::Missing);
        let on = missing.next(&new(60, Some(true)), at(60));
        assert_eq!(
            (on.status, on.trip.trip_id.as_str()),
            (Status::Running, "2_Q..N")
        );

        let schedule = found(&played(0, None, &Q, 2), "1_Q..N");
        let on = schedule.next(&new(30, None), at(30));
        assert_eq!(
            (on.status, on.trip.trip_id.as_str()),
            (Status::Running, "2_Q..N")
        );
    }

    /// Whether a trip without a train has ended goes by the stops its schedule had yet to
    /// get to, though the ones before are still on its list; with a train, by those it lists.
    #[test]
    fn ended_without_a_train() {
        let start = found(&played(0, None, &Q, 0), "1_Q..N");
        // The last stop, due at START + 540, is over two minutes off.
        for (offset, gone, ends) in [(410, 3, true), (300, 3, true), (290, 2, false)] {
            let seen = start.next(&played(offset, None, &Q, gone), at(offset));
            assert_eq!(stop_ids(&seen), Q);
            let missing = seen.next(&snapshot(539, Vec::new()), at(539));
            assert_eq!(missing.status, Status::Missing, "{offset}");
            let over = missing.next(&snapshot(540, Vec::new()), at(540));
            assert_eq!(over.status == Status::Ended, ends, "{offset}");
            assert_eq!(stop_ids(&over), Q);
        }
    }

    /// A trip whose feed says that it's at its first stop, as the 1 to 7 does, is a likely
    /// ghost by the board's rule, five minutes after it was due to leave, even once its
    /// schedule has gone past that stop.
    #[test]
    fn likely_ghost_without_a_train() {
        let start = |feed: &mut FeedMessage| {
            let trip = feed.entity[0].trip_update.as_mut().unwrap();
            let first = &mut trip.stop_time_update[0];
            first.departure = first.arrival.take();
        };
        let mut first = played(0, None, &Q, 0);
        start(&mut first);
        let first = found(&first, "1_Q..N");
        assert!(first.trip.at_first_stop);
        for (offset, ghost) in [(359, false), (360, true)] {
            let next = first.next(&played(offset, None, &Q, 3), at(offset));
            assert_eq!(stop_ids(&next), Q);
            assert!(next.trip.at_first_stop);
            assert_eq!(next.trip.likely_ghost, ghost, "{offset}");
        }
        // The lettered lines' feeds don't say so, and their trips aren't, as on a board.
        let first = found(&played(0, None, &Q, 0), "1_Q..N");
        let next = first.next(&played(450, None, &Q, 4), at(450));
        assert_eq!(next.trip.position, Some(Position::NotStarted));
        assert!(!next.trip.at_first_stop && !next.trip.likely_ghost);
    }

    /// A real Q whose schedule went on past five stops without a train: it was never at
    /// any of them, the one it then went past stayed, and the train then assigned to it
    /// starts from Coney Island.
    #[test]
    fn real_trip_without_a_train() {
        let id = "007450_Q..N39X002";
        let snapshots = [
            &include_bytes!("../tests/fixtures/follow/unassigned/1/gtfs-nqrw.pb")[..],
            include_bytes!("../tests/fixtures/follow/unassigned/2/gtfs-nqrw.pb"),
            include_bytes!("../tests/fixtures/follow/unassigned/3/gtfs-nqrw.pb"),
            include_bytes!("../tests/fixtures/follow/unassigned/4/gtfs-nqrw.pb"),
        ]
        .map(recorded);
        let (first, now) = &snapshots[0];
        let (_, trip) = trip_stops([first], id, *now).unwrap();
        let mut followed = Followed::found(trip, first, *now);
        let mut seen = vec![followed.clone()];
        for (feed, now) in &snapshots[1..] {
            followed = followed.next(feed, *now);
            seen.push(followed.clone());
        }
        let states: Vec<_> = seen
            .iter()
            .map(|followed| {
                let left: Vec<&str> = followed.passed.iter().map(|stop| stop.stop_id).collect();
                let trip = &followed.trip;
                (
                    trip.assigned,
                    trip.position,
                    trip.stops[0].name,
                    left.join(" "),
                )
            })
            .collect();
        let earlier: Vec<bool> = seen.iter().map(|seen| seen.started_earlier).collect();
        assert_eq!(earlier, [true, true, false, false]);
        let state = |assigned, position, next, left: &str| {
            (Some(assigned), position, next, left.to_owned())
        };
        assert_eq!(
            states,
            [
                state(false, None, "Neck Rd", ""),
                state(false, None, "Neck Rd", ""),
                state(
                    true,
                    Some(Position::NotStarted),
                    "Coney Island-Stillwell Av",
                    ""
                ),
                state(true, Some(Position::AtStop), "W 8 St-NY Aquarium", "D43N"),
            ]
        );
        assert_eq!(seen[3].passed[0].left_at, Some(seen[3].seen_at));
    }

    /// A real R whose schedule went on past three stops without a train, from Whitehall St:
    /// it stayed there, due at Jay St when it was before, and the train then assigned to it
    /// comes to Jay St five minutes late.
    #[test]
    fn real_trip_waiting_for_a_train() {
        let id = "029500_R..S27R";
        let (first, now) = recorded(include_bytes!(
            "../tests/fixtures/follow/waiting/1/gtfs-nqrw.pb"
        ));
        let (_, trip) = trip_stops([&first], id, now).unwrap();
        let start = Followed::found(trip, &first, now);
        assert_eq!(start.trip.position, Some(Position::NotStarted));
        assert_eq!(stop_ids(&start)[..3], ["R27S", "R28S", "R29S"]);
        let (later, now) = recorded(include_bytes!(
            "../tests/fixtures/follow/waiting/2/gtfs-nqrw.pb"
        ));
        let (_, listed) = trip_stops([&later], id, now).unwrap();
        assert_eq!(listed.stops[0].stop_id, "R30S");
        let waiting = start.next(&later, now);
        assert_eq!(waiting.trip, start.trip);
        assert_eq!(passed(&waiting), []);
        let (after, now) = recorded(include_bytes!(
            "../tests/fixtures/follow/waiting/3/gtfs-nqrw.pb"
        ));
        let comes = waiting.next(&after, now);
        assert_eq!(comes.trip.assigned, Some(true));
        assert_eq!(comes.trip.position, Some(Position::AtStop));
        assert_eq!(comes.trip.stops[0].stop_id, "R28S");
        let late = comes.trip.stops[0]
            .time
            .duration_since(start.trip.stops[1].time);
        assert_eq!(late.as_secs(), 291);
        assert_eq!(
            (inferred(&comes), comes.started_earlier),
            (vec!["R27S"], false)
        );
    }

    /// A real Franklin Av shuttle that never had a train, gone from its feed with two of its
    /// four stops to go: it's missing until it's due at the last one, and has then ended.
    #[test]
    fn real_trip_never_run() {
        let id = "010000_FS.S01R";
        let mut followed: Option<Followed> = None;
        for (bytes, listed, status) in [
            (
                &include_bytes!("../tests/fixtures/follow/unrun/1/gtfs-bdfm.pb")[..],
                Some(4),
                Status::Running,
            ),
            (
                include_bytes!("../tests/fixtures/follow/unrun/2/gtfs-bdfm.pb"),
                Some(2),
                Status::Running,
            ),
            (
                include_bytes!("../tests/fixtures/follow/unrun/3/gtfs-bdfm.pb"),
                None,
                Status::Missing,
            ),
            (
                include_bytes!("../tests/fixtures/follow/unrun/4/gtfs-bdfm.pb"),
                None,
                Status::Ended,
            ),
        ] {
            let (feed, now) = recorded(bytes);
            let trip = trip_stops([&feed], id, now).map(|(_, trip)| trip);
            assert_eq!(trip.as_ref().map(|trip| trip.stops.len()), listed);
            let next = match (followed, trip) {
                (Some(before), _) => before.next(&feed, now),
                (None, Some(trip)) => Followed::found(trip, &feed, now),
                (None, None) => panic!("{id} isn't in the first"),
            };
            assert_eq!(next.status, status);
            assert_eq!(next.trip.position, Some(Position::NotStarted));
            assert_eq!(stop_ids(&next), ["S01S", "S03S", "S04S", "D26S"]);
            followed = Some(next);
        }
    }

    /// A real Staten Island Railway train to Tottenville is due there three minutes after
    /// it was last seen at Arthur Kill, though the feed says 42 minutes at every refresh; and
    /// its trip has ended once it's gone from there. Found with only that stop to go, it's
    /// due three minutes after it was found.
    #[test]
    fn real_trip_on_staten_island() {
        let id = "006600_SI.S03R";
        let snapshots = [
            &include_bytes!("../tests/fixtures/follow/staten-island/1/gtfs-si.pb")[..],
            include_bytes!("../tests/fixtures/follow/staten-island/2/gtfs-si.pb"),
            include_bytes!("../tests/fixtures/follow/staten-island/3/gtfs-si.pb"),
            include_bytes!("../tests/fixtures/follow/staten-island/4/gtfs-si.pb"),
        ]
        .map(recorded);
        let follow = |(feed, now): &(FeedMessage, Timestamp)| {
            let (_, trip) = trip_stops([feed], id, *now).unwrap();
            Followed::found(trip, feed, *now)
        };
        let last = |followed: &Followed| followed.trip.stops.last().unwrap().time;
        let minutes = SignedDuration::from_mins;
        for (feed, now) in &snapshots[..3] {
            let listed = feed.entity.iter().filter_map(|e| e.trip_update.as_ref());
            let mut listed = listed.filter(|trip| trip.trip.trip_id() == id);
            let updates = &listed.next().unwrap().stop_time_update;
            let given = updates.last().unwrap().arrival.unwrap().time.unwrap();
            assert_eq!(given - now.as_second(), 42 * 60);
        }
        let start = follow(&snapshots[0]);
        assert_eq!(stop_ids(&start), ["S11S", "S09S"]);
        // It was due at Arthur Kill a little before, and is still there.
        let due = snapshots[0].1 + minutes(3);
        assert_eq!(last(&start), due);
        let mut followed = start;
        for (feed, now) in &snapshots[1..3] {
            followed = followed.next(feed, *now);
            assert_eq!(stop_ids(&followed), ["S09S"]);
            assert_eq!(last(&followed), due);
        }
        let (feed, now) = &snapshots[3];
        assert_eq!(followed.next(feed, *now).status, Status::Ended);

        let found = follow(&snapshots[1]);
        assert_eq!(last(&found), snapshots[1].1 + minutes(3));
        let next = found.next(&snapshots[2].0, snapshots[2].1);
        assert_eq!(last(&next), last(&found));

        let day = include_bytes!("../tests/fixtures/follow/staten-island/5/gtfs-si.pb");
        let (feed, now) = recorded(&day[..]);
        let (_, trip) = trip_stops([&feed], "030600_SI.S03R", now).unwrap();
        assert_eq!(trip.stops.len(), 1);
        assert_eq!(trip.stops[0].time, now + minutes(1));
    }

    /// So it is for the last express of the morning to St George, which the feed says is 36
    /// minutes away, the length of its run: 13 minutes from New Dorp, though no such trip
    /// is left to start.
    #[test]
    fn real_express_on_staten_island() {
        let id = "048000_SI.N28R";
        let snapshots = [
            &include_bytes!("../tests/fixtures/follow/staten-island/6/gtfs-si.pb")[..],
            include_bytes!("../tests/fixtures/follow/staten-island/7/gtfs-si.pb"),
        ]
        .map(recorded);
        let minutes = SignedDuration::from_mins;
        for (feed, now) in &snapshots {
            let listed = feed.entity.iter().filter_map(|e| e.trip_update.as_ref());
            let mut listed = listed.filter(|trip| trip.trip.trip_id() == id);
            let updates = &listed.next().unwrap().stop_time_update;
            let given = updates.last().unwrap().arrival.unwrap().time.unwrap();
            assert_eq!(given - now.as_second(), 36 * 60);
        }
        let [(feed, now), (next_feed, next_now)] = &snapshots;
        let (_, trip) = trip_stops([feed], id, *now).unwrap();
        let start = Followed::found(trip, feed, *now);
        assert_eq!(stop_ids(&start), ["S22N", "S31N"]);
        let due = start.trip.stops[0].time.max(*now) + minutes(13);
        assert_eq!(start.trip.stops[1].time, due);
        let next = start.next(next_feed, *next_now);
        assert_eq!(stop_ids(&next), ["S31N"]);
        assert_eq!(next.trip.stops[0].time, due);
    }

    /// Only the Staten Island Railway's times at a last stop are kept, and only if its feed
    /// doesn't say, if they're sooner, and for the same stop.
    #[test]
    fn last_time_kept() {
        let follow = |route: &str, time: i64, last: &str, later: i64| {
            let first = snapshot(
                0,
                vec![trip("1", route, vec![stop("S11S", 0), stop("S09S", time)])],
            );
            let next = snapshot(30, vec![trip("1", route, vec![stop(last, later)])]);
            let next = found(&first, "1").next(&next, at(30));
            next.trip.stops[0].time.as_second() - START
        };
        // 42 minutes from the second snapshot.
        let unknown = 30 + 42 * 60;
        assert_eq!(follow("SI", 180, "S09S", unknown), 180);
        assert_eq!(follow("SI", 180, "S09S", 210), 210);
        assert_eq!(follow("SI", 180, "S09S", 90), 90);
        assert_eq!(follow("SI", 9000, "S09S", unknown), unknown);
        assert_eq!(follow("SI", 180, "S13S", unknown), unknown);
        assert_eq!(follow("1", 180, "S09S", unknown), unknown);
    }

    /// Only a train that was watched has times for the stops it has left: not after more
    /// than 90 seconds unseen, whether the feed was or not, nor when it's found more than
    /// two stops further on.
    #[test]
    fn unwatched_stops_have_no_time() {
        let id = "023950_6..S01R";
        let list = |from: usize| {
            let mut trip = six(id, 100);
            trip.stop_time_update.drain(..from);
            trip
        };
        let start = followed();
        let left = |offset, from| start.next(&snapshot(offset, vec![list(from)]), at(offset));
        assert_eq!(passed(&left(90, 1)), [("621S", Some(90))]);
        assert_eq!(passed(&left(91, 1)), [("621S", None)]);
        assert_eq!(
            passed(&left(90, 2)),
            [("621S", Some(90)), ("622S", Some(90))]
        );
        assert_eq!(
            passed(&left(30, 3)),
            [("621S", None), ("622S", None), ("623S", None)]
        );
        // Missing in between, it isn't watched either.
        let missing = start.next(&snapshot(60, Vec::new()), at(60));
        let back = missing.next(&snapshot(120, vec![list(1)]), at(120));
        assert_eq!(passed(&back), [("621S", None)]);
        // Watched again, the next one has a time, and the first still doesn't.
        let next = back.next(&snapshot(150, vec![list(2)]), at(150));
        assert_eq!(passed(&next), [("621S", None), ("622S", Some(150))]);
    }

    /// A stop gone from the list before it was due, while the train is still reported at the
    /// one before it, or just gone from there, hasn't been left: the train won't stop there.
    #[test]
    fn stops_skipped_are_not_left() {
        use VehicleStopStatus::StoppedAt;
        let id = "1_A..N";
        let refresh = |followed: &Followed, offset, stops: &[&str], at_stop: &str| {
            let mut feed = snapshot(offset, vec![through(id, "A", stops)]);
            feed.entity.push(vehicle(id, StoppedAt, at_stop, 20));
            followed.next(&feed, at(offset))
        };
        let listed = ["A17N", "A15N", "A14N", "A12N"];
        let first = snapshot(0, vec![through(id, "A", &listed)]);
        let there = refresh(&found(&first, id), 10, &listed[1..], "A15N");
        assert_eq!(passed(&there), [("A17N", Some(10))]);
        // It leaves 125 St as 135 St goes, or 135 St goes after that.
        let both = refresh(&there, 20, &["A12N"], "A15N");
        let left = [("A17N", Some(10)), ("A15N", Some(20))];
        assert_eq!(passed(&both), left);
        let gone = refresh(&there, 20, &["A14N", "A12N"], "A15N");
        assert_eq!(passed(&gone), left);
        let skips = refresh(&gone, 30, &["A12N"], "A15N");
        assert_eq!(passed(&skips), left);
        // Reported further on, it did stop there; and a stop that's not on the lists says
        // nothing.
        let made = refresh(&gone, 30, &["A12N"], "A14N");
        assert_eq!(passed(&made)[2..], [("A14N", Some(30))]);
        let elsewhere = refresh(&gone, 30, &["A12N"], "A16N");
        assert_eq!(passed(&elsewhere)[2..], [("A14N", Some(30))]);

        let id = "141800_A..N04R";
        let (first, now) = recorded(include_bytes!(
            "../tests/fixtures/follow/skipping/1/gtfs-ace.pb"
        ));
        let (_, trip) = trip_stops([&first], id, now).unwrap();
        let mut followed = Followed::found(trip, &first, now);
        assert_eq!(stop_ids(&followed)[..2], ["A14N", "A12N"]);
        for bytes in [
            &include_bytes!("../tests/fixtures/follow/skipping/2/gtfs-ace.pb")[..],
            include_bytes!("../tests/fixtures/follow/skipping/3/gtfs-ace.pb"),
        ] {
            let (feed, now) = recorded(bytes);
            followed = followed.next(&feed, now);
            assert_eq!(stop_ids(&followed)[..2], ["A12N", "A09N"]);
            assert_eq!(followed.passed.last().unwrap().stop_id, "A15N");
        }
        assert_eq!(followed.trip.position, Some(Position::AtStop));
    }

    /// Stops gone from the top of the list that were all due have been left, wherever the
    /// train is still reported, as when its position is stuck. If one wasn't due yet, the
    /// position says which were. A real D was reported at Bedford Park Blvd for 20
    /// minutes, as it left each stop, 174-175 Sts here.
    #[test]
    fn stops_due_are_left_wherever_the_train_is_reported() {
        let id = "1_D..S";
        // Due 60, 180, 300 and 420 seconds in.
        let listed = ["D04S", "D05S", "D06S", "D07S"];
        let refresh = |offset, stops: &[&str]| {
            let mut trip = through(id, "D", &listed);
            trip.stop_time_update
                .retain(|stop| stops.contains(&stop.stop_id.as_deref().unwrap()));
            let mut feed = snapshot(offset, vec![trip]);
            feed.entity
                .push(vehicle(id, VehicleStopStatus::StoppedAt, "D03S", 1));
            feed
        };
        let first = found(&refresh(0, &listed), id);
        assert_eq!(passed(&first), [("D03S", None)]);
        let next = |offset, stops| first.next(&refresh(offset, stops), at(offset));
        assert_eq!(passed(&next(59, &listed[1..])), [("D03S", None)]);
        assert_eq!(passed(&next(60, &listed[1..]))[1..], [("D04S", Some(60))]);
        assert_eq!(passed(&next(179, &listed[2..])), [("D03S", None)]);
        assert_eq!(passed(&next(180, &listed[2..])).len(), 3);
        // Sent another way from the stop it was at, it's taken to have left that one, but not
        // if it's reported back at the one before, as a real C sent down the F's tracks was.
        let mut there = refresh(60, &listed);
        there.entity[1] = vehicle(id, VehicleStopStatus::StoppedAt, "D04S", 2);
        let there = first.next(&there, at(60));
        assert_eq!(there.trip.position, Some(Position::AtStop));
        let mut elsewhere = refresh(90, &[]);
        elsewhere.entity[0].trip_update = Some(through(id, "D", &["A14S", "D12S"]));
        assert_eq!(passed(&there.next(&elsewhere, at(90))), [("D03S", None)]);

        let id = "031500_D..S05R";
        let (before, now) = recorded(include_bytes!(
            "../tests/fixtures/follow/unmoved/1/gtfs-bdfm.pb"
        ));
        let (_, trip) = trip_stops([&before], id, now).unwrap();
        let train = Followed::found(trip, &before, now);
        assert_eq!(train.trip.stops[0].stop_id, "D08S");
        assert_eq!(train.passed.last().unwrap().stop_id, "D03S");
        let (after, now) = recorded(include_bytes!(
            "../tests/fixtures/follow/unmoved/2/gtfs-bdfm.pb"
        ));
        let train = train.next(&after, now);
        assert_eq!(train.trip.stops[0].stop_id, "D09S");
        let last = train.passed.last().unwrap();
        assert_eq!((last.stop_id, last.left_at), ("D08S", Some(now)));
    }

    /// Stops that went at once, due within a minute and a second apart, have been left if the
    /// rest of the list is as it was: the D trains whose position is stuck lose them so, as the
    /// real one here does four from 34 St on. If they're further apart or off, or if another
    /// went or came further on, the train may have been sent another way.
    #[test]
    fn stops_bunched_up_are_left() {
        let id = "1_D..S";
        let names = ["D04S", "D05S", "D06S", "D07S", "D08S"];
        let list = |offset, stops: &[(usize, i64)]| {
            let update = |&(index, time): &(usize, i64)| stop(names[index], time);
            let trip = trip(id, "D", stops.iter().map(update).collect());
            let mut feed = snapshot(offset, vec![trip]);
            feed.entity
                .push(vehicle(id, VehicleStopStatus::StoppedAt, "D03S", 1));
            feed
        };
        for (before, after, left) in [
            (
                &[(0, 88), (1, 89), (2, 90), (4, 400)][..],
                &[(2, 90), (4, 400)][..],
                true,
            ),
            (
                &[(0, 70), (1, 80), (2, 90), (4, 400)],
                &[(2, 95), (4, 400)],
                true,
            ),
            (
                &[(0, 89), (1, 90), (2, 91), (4, 400)],
                &[(2, 91), (4, 400)],
                true,
            ),
            // One is due in more than a minute.
            (
                &[(0, 90), (1, 91), (2, 92), (4, 400)],
                &[(2, 92), (4, 400)],
                false,
            ),
            // The next one, or one of them, is further off.
            (
                &[(0, 88), (1, 89), (2, 100), (4, 400)],
                &[(2, 100), (4, 400)],
                false,
            ),
            (
                &[(0, 70), (1, 81), (2, 82), (4, 400)],
                &[(2, 82), (4, 400)],
                false,
            ),
            (&[(0, 70), (2, 100), (4, 400)], &[(2, 100), (4, 400)], false),
            // One further on went, or came.
            (
                &[(0, 88), (1, 89), (2, 90), (3, 300), (4, 400)],
                &[(2, 90), (4, 400)],
                false,
            ),
            (
                &[(0, 88), (1, 89), (2, 90), (4, 400)],
                &[(2, 90), (3, 300), (4, 400)],
                false,
            ),
        ] {
            let first = found(&list(0, before), id);
            let train = first.next(&list(30, after), at(30));
            let expected = if left { before.len() - after.len() } else { 0 };
            assert_eq!(passed(&train).len(), 1 + expected, "{before:?} {after:?}");
        }

        let id = "053625_D..S14R";
        let (before, now) = recorded(include_bytes!(
            "../tests/fixtures/follow/bunched/1/gtfs-bdfm.pb"
        ));
        let (_, trip) = trip_stops([&before], id, now).unwrap();
        let train = Followed::found(trip, &before, now);
        assert_eq!(train.passed.last().unwrap().stop_id, "D03S");
        let (after, now) = recorded(include_bytes!(
            "../tests/fixtures/follow/bunched/2/gtfs-bdfm.pb"
        ));
        let train = train.next(&after, now);
        assert_eq!(train.trip.stops[0].stop_id, "D21S");
        let left: Vec<&str> = train.passed.iter().map(|stop| stop.stop_id).collect();
        assert_eq!(
            left[left.len() - 5..],
            ["D03S", "D15S", "D16S", "D17S", "D20S"]
        );
    }

    /// A snapshot of time `offset` with only the A train `trip_id`, a train assigned to it or
    /// not as `assigned` says, through `stops`, each with when it's due, if the feed says.
    /// It's between 42 St and 34 St, as far as its position says.
    fn a_train(
        offset: i64,
        trip_id: &str,
        assigned: Option<bool>,
        stops: &[(&str, Option<i64>)],
    ) -> FeedMessage {
        let update = |&(id, time): &(&str, Option<i64>)| match time {
            Some(time) => stop(id, time),
            None => StopTimeUpdate {
                stop_id: Some(id.to_owned()),
                arrival: None,
                departure: None,
            },
        };
        let mut trip = trip(trip_id, "A", stops.iter().map(update).collect());
        trip.trip.nyct = Some(
            NyctTripDescriptor {
                is_assigned: assigned,
            }
            .encode_to_vec(),
        );
        let mut feed = snapshot(offset, vec![trip]);
        feed.entity
            .push(vehicle(trip_id, VehicleStopStatus::StoppedAt, "A27S", 9));
        feed
    }

    /// The stops `followed` won't make, each with when it went, in seconds after [`START`].
    fn dropped(followed: &Followed) -> Vec<(&str, i64)> {
        let mut dropped: Vec<_> = followed
            .dropped
            .iter()
            .map(|(&stop_id, since)| (stop_id, since.as_second() - START))
            .collect();
        dropped.sort_unstable();
        dropped
    }

    /// The A down to Lefferts Blvd from 34 St, due there 70 seconds after [`START`], and at
    /// the stops after it.
    const DOWN: [(&str, Option<i64>); 5] = [
        ("A28S", Some(70)),
        ("A31S", Some(160)),
        ("A32S", Some(250)),
        ("A34S", Some(400)),
        ("A65S", Some(3000)),
    ];

    /// A stop gone from the list that the train can't have made is one it won't make: one
    /// after a stop it has still to make, or one due in more than a minute. Not one at the top
    /// that's due sooner, nor one that has only lost its time, nor any where there's no train,
    /// or was none.
    #[test]
    fn stops_the_train_wont_make() {
        let train = Some(true);
        let start = found(&a_train(0, "1_A..S", train, &DOWN), "1_A..S");
        assert_eq!(dropped(&start), []);
        let next = |offset, stops: &[_]| {
            dropped(&start.next(&a_train(offset, "1_A..S", train, stops), at(offset)))
                .into_iter()
                .map(|(stop_id, _)| stop_id.to_owned())
                .collect::<Vec<_>>()
        };
        // After one still to make, even past its time.
        let without = |stop: usize| [&DOWN[..stop], &DOWN[stop + 1..]].concat();
        assert_eq!(next(30, &without(1)), ["A31S"]);
        assert_eq!(next(200, &without(1)), ["A31S"]);
        // At the top.
        assert_eq!(next(9, &DOWN[1..]), ["A28S"]);
        assert_eq!(next(10, &DOWN[1..]), [""; 0]);
        assert_eq!(next(99, &DOWN[2..]), ["A31S"]);
        assert_eq!(next(100, &DOWN[2..]), [""; 0]);
        // Left early.
        let mut early = a_train(5, "1_A..S", train, &DOWN[1..]);
        early.entity[1] = vehicle("1_A..S", VehicleStopStatus::StoppedAt, "A28S", 10);
        let early = start.next(&early, at(5));
        assert_eq!((passed(&early)[1].0, dropped(&early)), ("A28S", vec![]));
        // All of them, for others.
        assert_eq!(
            next(30, &[("D14S", Some(90)), ("D15S", Some(200))]),
            ["A31S", "A32S", "A34S", "A65S"]
        );
        // Still listed.
        let mut untimed = DOWN;
        untimed[2].1 = None;
        assert_eq!(next(30, &untimed), [""; 0]);

        for (before, now) in [(None, train), (train, None)] {
            let start = found(&a_train(0, "1_A..S", before, &DOWN), "1_A..S");
            let next = start.next(&a_train(30, "1_A..S", now, &without(1)), at(30));
            assert_eq!(dropped(&next), [], "{before:?} {now:?}");
        }
    }

    /// The stops a train won't make are kept, each with when it first went, while its trip is
    /// missing and under another ID, until they're listed again or it has left them. Listed
    /// again without a time, as the L's feed does a stop as a train passes through it, they
    /// aren't back.
    #[test]
    fn stops_it_wont_make_are_kept() {
        let refresh = |followed: &Followed, offset, id: &str, stops: &[_]| {
            followed.next(&a_train(offset, id, Some(true), stops), at(offset))
        };
        let id = "1_A..S02R";
        let start = found(&a_train(0, id, Some(true), &DOWN), id);
        let one = refresh(&start, 30, id, &[DOWN[0], DOWN[2], DOWN[3], DOWN[4]]);
        assert_eq!(dropped(&one), [("A31S", 30)]);
        let two = refresh(&one, 60, id, &[DOWN[0], DOWN[3], DOWN[4]]);
        let gone = [("A31S", 30), ("A32S", 60)];
        assert_eq!(dropped(&two), gone);
        let missing = two.next(&snapshot(90, Vec::new()), at(90));
        assert_eq!(missing.status, Status::Missing);
        assert_eq!(dropped(&missing), gone);
        let renamed = refresh(&missing, 120, "1_A..S", &DOWN[3..]);
        assert_eq!(renamed.successor_of.as_ref().unwrap().by, Match::BaseId);
        assert_eq!(dropped(&renamed), gone);
        let on = refresh(&renamed, 150, "2_A..S", &DOWN[3..]);
        assert_eq!(on.successor_of.as_ref().unwrap().by, Match::Continuity);
        assert_eq!(dropped(&on), gone);

        let back = refresh(&on, 180, "2_A..S", &DOWN[2..]);
        assert_eq!(dropped(&back), [("A31S", 30)]);
        let again = refresh(&back, 185, "2_A..S", &DOWN[3..]);
        assert_eq!(dropped(&again), [("A31S", 30), ("A32S", 185)]);
        let through = [&[("A31S", None)], &DOWN[3..]].concat();
        let passing = refresh(&again, 215, "2_A..S", &through);
        assert_eq!(passing.trip.untimed, ["A31S"]);
        assert_eq!(dropped(&passing), dropped(&again));
        // The feed says it's at the next one after all.
        let mut there = a_train(245, "2_A..S", Some(true), &DOWN[2..]);
        there.entity[1] = vehicle("2_A..S", VehicleStopStatus::StoppedAt, "A34S", 13);
        let there = again.next(&there, at(245));
        assert_eq!(dropped(&there), dropped(&again));
        assert_eq!(stop_ids(&there), ["A34S", "A65S"]);
    }

    /// Once a stop has been gone for two minutes by the feed's clock, the train won't stop at
    /// its station: while it's in the feed, and unless it makes another stop there, or has
    /// made one.
    #[test]
    fn skipping_a_station() {
        let id = "1_A..S";
        let w4 = crate::stations::complex_for_stop("A32").unwrap();
        let spring = crate::stations::complex_for_stop("A33").unwrap();
        let refresh = |followed: &Followed, offset, stops: &[_]| {
            followed.next(&a_train(offset, id, Some(true), stops), at(offset))
        };
        let start = found(&a_train(0, id, Some(true), &DOWN), id);
        let without = [DOWN[0], DOWN[1], DOWN[3], DOWN[4]];
        let gone = refresh(&start, 30, &without);
        assert!(!gone.skips(w4));
        // The feed stops updating: nothing more is known.
        let stale = a_train(30, id, Some(true), &without);
        assert!(!gone.next(&stale, at(500)).skips(w4));
        let still = refresh(&gone, 60, &without);
        assert!(!refresh(&still, 149, &without).skips(w4));
        let skips = refresh(&still, 150, &without);
        assert!(skips.skips(w4));
        assert!(!skips.skips(spring), "it was never to stop there");
        let missing = skips.next(&snapshot(180, Vec::new()), at(180));
        assert!(!missing.skips(w4));
        // Gone from a snapshot older than the one it was in.
        let older = refresh(&start, -300, &without);
        assert_eq!(dropped(&older), [("A32S", 0)]);
        assert!(!refresh(&older, 30, &without).skips(w4));
        assert!(refresh(&older, 120, &without).skips(w4));
        // The same after one more as old, or while the trip was missing.
        let back = refresh(&refresh(&start, -300, &DOWN), -290, &without);
        assert_eq!(dropped(&back), [("A32S", 0)]);
        assert!(!refresh(&back, 30, &without).skips(w4));
        let missing = start.next(&snapshot(200, Vec::new()), at(200));
        let back = refresh(&missing, 100, &without);
        assert_eq!(dropped(&back), [("A32S", 200)]);
        assert!(!refresh(&back, 230, &without).skips(w4));
        assert!(refresh(&back, 320, &without).skips(w4));
        let passing = [&[("A32S", None)], &without[..]].concat();
        let passing = refresh(&still, 150, &passing);
        assert!(passing.skips(w4) && !passing.is_untimed_at(w4));

        // On the other platform, dropped too, but later.
        let lower = [DOWN[0], DOWN[1], ("D20S", Some(260)), DOWN[3], DOWN[4]];
        let moved = refresh(&start, 30, &lower);
        assert_eq!(dropped(&moved), [("A32S", 30)]);
        assert!(!refresh(&moved, 150, &lower).skips(w4));
        let gone = refresh(&moved, 60, &without);
        assert_eq!(dropped(&gone), [("A32S", 30), ("D20S", 60)]);
        assert!(!refresh(&gone, 179, &without).skips(w4));
        assert!(refresh(&gone, 180, &without).skips(w4));
        // It makes that one.
        let left = refresh(&moved, 270, &DOWN[3..]);
        assert_eq!(passed(&left).last().unwrap().0, "D20S");
        assert!(!refresh(&left, 300, &DOWN[3..]).skips(w4));
        // Listed there, without a time.
        let mut untimed = lower;
        untimed[2].1 = None;
        let untimed = refresh(&moved, 150, &untimed);
        assert!(!untimed.skips(w4) && untimed.is_untimed_at(w4));
    }

    /// The followed train of `id` in each of the recorded snapshots `bytes`, in turn.
    fn followed_through(id: &str, bytes: &[&[u8]]) -> Vec<Followed> {
        let mut all: Vec<Followed> = Vec::new();
        for bytes in bytes {
            let (feed, now) = recorded(bytes);
            all.push(match all.last() {
                Some(last) => last.next(&feed, now),
                None => Followed::found(trip_stops([&feed], id, now).unwrap().1, &feed, now),
            });
        }
        all
    }

    /// Where the trip normally goes is what its ID said when it was found, or where it went
    /// then, and it's said once the train goes elsewhere, until it goes back. A list with one
    /// stop says neither, but what was known stays.
    #[test]
    fn where_a_trip_normally_goes() {
        // Where the trip goes, how many stops it lists, where its ID says it goes if that's
        // elsewhere, and then where it normally goes and whether that's elsewhere.
        type Refresh = (
            &'static str,
            usize,
            Option<&'static str>,
            Option<&'static str>,
            bool,
        );
        let (far, lefferts) = ("Far Rockaway-Mott Av", "Ozone Park-Lefferts Blvd");
        let w4 = "W 4 St-Washington Sq";
        let cases: [&[Refresh]; 7] = [
            // The ID says.
            &[
                (far, 3, None, Some(far), false),
                (lefferts, 3, Some(far), Some(far), true),
                (lefferts, 1, Some(far), Some(far), true),
                (far, 2, None, Some(far), false),
            ],
            // It doesn't.
            &[
                (far, 3, None, Some(far), false),
                (lefferts, 2, None, Some(far), true),
                (w4, 1, None, Some(far), true),
                (lefferts, 3, None, Some(far), true),
                (far, 1, None, Some(far), false),
            ],
            // Found with the ID saying so.
            &[(lefferts, 2, Some(far), Some(far), true)],
            // Cut to the stop the train is at: when found, or for a refresh.
            &[
                (w4, 1, Some(far), Some(far), false),
                (far, 2, None, Some(far), false),
            ],
            &[(w4, 1, None, None, false), (far, 2, None, Some(far), false)],
            &[
                (far, 3, None, Some(far), false),
                (w4, 1, Some(far), Some(far), false),
                (far, 2, None, Some(far), false),
            ],
            // Under another ID from the second on, and with a list of unknown stops.
            &[
                (far, 3, None, Some(far), false),
                (lefferts, 3, None, Some(far), true),
                (far, 3, Some(lefferts), Some(far), false),
                (headsigns::UNKNOWN, 3, None, Some(far), false),
            ],
        ];
        for case in cases {
            let mut known = (None, None);
            for (step, &(to, stops, id_says, normally_to, elsewhere)) in case.iter().enumerate() {
                let mut trip = found(&a_train(0, "1_A..S", Some(true), &DOWN), "1_A..S").trip;
                trip.stops.truncate(stops);
                trip.headsign = to;
                trip.rerouted_from = id_says;
                known = rerouted(&trip, known.0, known.1);
                let from = normally_to.filter(|_| elsewhere);
                assert_eq!(known, (normally_to, from), "{case:?}, {step}");
            }
        }

        // Without a train, one with two stops doesn't say either.
        let trip = |train, stops: &[_]| found(&a_train(0, "1_A..S", train, stops), "1_A..S").trip;
        let normally_to = |train, stops| rerouted(&trip(train, stops), None, None).0;
        for (train, stops, known) in [
            (None, 2, false),
            (None, 3, true),
            (Some(true), 1, false),
            (Some(true), 2, true),
        ] {
            let to = normally_to(train, &DOWN[..stops]);
            assert_eq!(to.is_some(), known, "{train:?} {stops}");
        }
    }

    /// Real trains sent to another last stop than they were going to, or that seem to be:
    ///
    /// - an A to Far Rockaway, sent to Lefferts Blvd under the same ID;
    /// - a 7 to Flushing, which ends at 111 St from then on. Its ID says nothing, and the
    ///   schedule's copy of its trip, listed too, still goes to Flushing;
    /// - an F that ends at 2 Av, and an R sent up the Q's tracks to 96 St, whose list was a
    ///   normal R's for a refresh;
    /// - a J listed only at the stops up to Marcy Av, where it was for half an hour, though it
    ///   goes on to Broad St;
    /// - an L at night, whose feed has 8 Av without a time and then with one.
    #[test]
    fn real_trains_that_end_elsewhere() {
        let from = |id: &str, bytes: &[&[u8]]| -> Vec<_> {
            let trains = followed_through(id, bytes);
            trains.iter().map(|train| train.rerouted_from).collect()
        };
        let to_lefferts = from(
            "043250_A..S58R",
            &[
                include_bytes!("../tests/fixtures/follow/elsewhere/1/gtfs-ace.pb"),
                include_bytes!("../tests/fixtures/follow/elsewhere/2/gtfs-ace.pb"),
            ],
        );
        assert_eq!(to_lefferts, [None, Some("Far Rockaway-Mott Av")]);
        let to_111 = from(
            "054600_7..N",
            &[
                include_bytes!("../tests/fixtures/follow/shortened/1/gtfs.pb"),
                include_bytes!("../tests/fixtures/follow/shortened/2/gtfs.pb"),
            ],
        );
        assert_eq!(to_111, [None, Some("Flushing-Main St")]);
        let to_2_av = from(
            "042100_F..S55R",
            &[
                include_bytes!("../tests/fixtures/follow/rerouted/1/gtfs-bdfm.pb"),
                include_bytes!("../tests/fixtures/follow/rerouted/2/gtfs-bdfm.pb"),
                include_bytes!("../tests/fixtures/follow/rerouted/4/gtfs-bdfm.pb"),
            ],
        );
        assert_eq!(to_2_av, [None, Some("Kings Hwy"), Some("Kings Hwy")]);
        let to_96 = from(
            "043150_R..N93R",
            &[
                include_bytes!("../tests/fixtures/follow/garbled/1/gtfs-nqrw.pb"),
                include_bytes!("../tests/fixtures/follow/garbled/2/gtfs-nqrw.pb"),
                include_bytes!("../tests/fixtures/follow/garbled/3/gtfs-nqrw.pb"),
                include_bytes!("../tests/fixtures/follow/garbled/4/gtfs-nqrw.pb"),
            ],
        );
        let queens = Some("Forest Hills-71 Av");
        assert_eq!(to_96, [queens, None, queens, queens]);
        let cut = followed_through(
            "129900_J..S12R",
            &[include_bytes!("../tests/fixtures/follow/cut/gtfs-jz.pb")],
        );
        assert_eq!(cut[0].trip.rerouted_from, Some("Broad St"));
        assert_eq!(
            (stop_ids(&cut[0]), cut[0].rerouted_from),
            (vec!["M16S"], None)
        );
        let night = followed_through(
            "006300_L..N",
            &[
                include_bytes!("../tests/fixtures/follow/night/1/gtfs-l.pb"),
                include_bytes!("../tests/fixtures/follow/night/2/gtfs-l.pb"),
            ],
        );
        let ends: Vec<_> = night.iter().map(Followed::untimed_end).collect();
        assert_eq!(ends, [Some(("L01N", "8 Av")), None]);
        assert!(night.iter().all(|train| train.rerouted_from.is_none()));
    }

    /// A last stop without a time is one more stop to go for a trip gone from its feed, and
    /// makes a list of one stop one that says where the train goes; and the train still stops
    /// at its station.
    #[test]
    fn ending_at_a_stop_without_a_time() {
        let id = "1_L..N";
        let list = |offset, stops: &[(&str, Option<i64>)]| {
            let mut feed = a_train(offset, id, Some(true), stops);
            feed.entity.truncate(1);
            feed
        };
        let end = ("L01N", None);
        let station = |stop_id| crate::stations::complex_for_stop(stop_id).unwrap();
        for (stops, status) in [
            (&[end, ("L02N", Some(60))][..], Status::Ended),
            (&[("L03N", Some(0)), ("L02N", Some(60))], Status::Ended),
            (
                &[end, ("L03N", Some(0)), ("L02N", Some(60))],
                Status::Missing,
            ),
        ] {
            let train = found(&list(0, stops), id);
            assert_eq!(train.untimed_end().is_some(), stops[0] == end);
            assert_eq!(train.is_untimed_at(station("L01")), stops[0] == end);
            assert!(!train.is_untimed_at(station("L02")));
            assert!(train.normally_to.is_some());
            let gone = train.next(&snapshot(90, Vec::new()), at(90));
            assert_eq!(gone.status, status, "{stops:?}");
        }
        // Listed both ways, it's there once.
        let twice = found(
            &list(0, &[end, ("L02N", Some(60)), ("L01N", Some(120))]),
            id,
        );
        assert_eq!((stop_ids(&twice).len(), twice.untimed_end()), (2, None));
    }

    /// Real trains the MTA sent elsewhere:
    ///
    /// - an F to Kings Hwy, cut short at 2 Av while at 34 St. It's said not to stop at the
    ///   stops after 2 Av once they've been gone for two minutes, and not to have been
    ///   taken off the others;
    /// - a C sent down the F's tracks from 14 St: it still stops at W 4 St, on the F's
    ///   platform, but not at Spring St;
    /// - an R sent up the D's and then the Q's: for one refresh, its list was a normal R's,
    ///   without 72 St, where it was back in the next, and stayed; 47-50 Sts was gone for
    ///   good;
    /// - an L sent past 3 Av and 1 Av, listed at 3 Av without a time as it went through.
    #[test]
    fn real_trains_sent_elsewhere() {
        let station = |stop_id| crate::stations::complex_for_stop(stop_id).unwrap();
        let skips = |trains: &[Followed], stop_id| -> Vec<bool> {
            let station = station(stop_id);
            trains.iter().map(|train| train.skips(station)).collect()
        };
        let f = followed_through(
            "042100_F..S55R",
            &[
                include_bytes!("../tests/fixtures/follow/rerouted/1/gtfs-bdfm.pb"),
                include_bytes!("../tests/fixtures/follow/rerouted/2/gtfs-bdfm.pb"),
                include_bytes!("../tests/fixtures/follow/rerouted/3/gtfs-bdfm.pb"),
                include_bytes!("../tests/fixtures/follow/rerouted/4/gtfs-bdfm.pb"),
            ],
        );
        assert_eq!(f[1].dropped.len(), 19);
        assert_eq!(skips(&f, "F18"), [false, false, false, true]);
        assert_eq!(skips(&f, "F14"), [false; 4]);

        let c = followed_through(
            "033000_C..S05R",
            &[
                include_bytes!("../tests/fixtures/follow/other-tracks/1/gtfs-ace.pb"),
                include_bytes!("../tests/fixtures/follow/other-tracks/2/gtfs-ace.pb"),
                include_bytes!("../tests/fixtures/follow/other-tracks/3/gtfs-ace.pb"),
            ],
        );
        assert!(c[2].dropped.contains_key("A32S"));
        assert_eq!(skips(&c, "A32"), [false; 3]);
        assert_eq!(skips(&c, "A33"), [false, false, true]);

        let r = followed_through(
            "043150_R..N93R",
            &[
                include_bytes!("../tests/fixtures/follow/garbled/1/gtfs-nqrw.pb"),
                include_bytes!("../tests/fixtures/follow/garbled/2/gtfs-nqrw.pb"),
                include_bytes!("../tests/fixtures/follow/garbled/3/gtfs-nqrw.pb"),
                include_bytes!("../tests/fixtures/follow/garbled/4/gtfs-nqrw.pb"),
            ],
        );
        assert!(r[1].dropped.contains_key("Q03N"));
        assert!(!r[2].dropped.contains_key("Q03N"));
        assert_eq!(skips(&r, "Q03"), [false; 4]);
        assert_eq!(skips(&r, "D15"), [false, false, false, true]);

        let l = followed_through(
            "052200_L..S",
            &[
                include_bytes!("../tests/fixtures/follow/passing/1/gtfs-l.pb"),
                include_bytes!("../tests/fixtures/follow/passing/2/gtfs-l.pb"),
                include_bytes!("../tests/fixtures/follow/passing/3/gtfs-l.pb"),
                include_bytes!("../tests/fixtures/follow/passing/4/gtfs-l.pb"),
            ],
        );
        assert_eq!(l[2].trip.untimed, ["L05S"]);
        for stop_id in ["L05", "L06"] {
            assert_eq!(skips(&l, stop_id), [false, false, false, true]);
        }
        assert_eq!(skips(&l, "L03"), [false; 4]);
    }

    /// A trip on the same route and direction, express or not alike, whose next
    /// stop is one of the missing trip's, due there within two minutes of it,
    /// continues it, the closest in time if several do, from the first refresh it's
    /// missing on and through the five minutes. One on another route, in the other
    /// direction, the express of the local followed, at a stop the trip doesn't make,
    /// or further off in time, doesn't. Two minutes exactly is close enough.
    #[test]
    fn continued() {
        let start = followed();
        // The trip was due at Union Sq (635S) at START + 1300.
        let at_union_sq = |trip_id: &str, route: &str, stop_id: &str, offset: i64| {
            trip(
                trip_id,
                route,
                vec![stop(stop_id, offset), stop("640S", offset + 540)],
            )
        };
        let candidates = vec![
            at_union_sq("a_6..S", "6", "635S", 1300 + 121),
            at_union_sq("b_4..S", "4", "635S", 1300),
            at_union_sq("c_6..N", "6", "635N", 1300),
            at_union_sq("d_6..S", "6", "636S", 1300),
            at_union_sq("x_6X..S", "6X", "635S", 1300),
            at_union_sq("e_6..S", "6", "635S", 1300 - 100),
            at_union_sq("f_6..S", "6", "635S", 1300 + 60),
        ];
        for offset in [30, 290, 400] {
            let next = start.next(&snapshot(offset, candidates.clone()), at(offset));
            assert_eq!(next.status, Status::Running, "{offset}");
            assert_eq!(next.trip.trip_id, "f_6..S", "{offset}");
            assert_eq!(next.seen_at, at(offset));
            assert_eq!(
                next.successor_of,
                Some(Successor {
                    trip_id: "023950_6..S01R".to_owned(),
                    by: Match::Continuity,
                })
            );
        }
        let none = start.next(&snapshot(30, candidates[..5].to_vec()), at(30));
        assert_eq!(none.status, Status::Missing);
        let none = start.next(&snapshot(400, candidates[..5].to_vec()), at(400));
        assert_eq!(none.status, Status::Lost);
        // Missing on one refresh, taken over on a later one, still within the five
        // minutes: continuity is tried on every refresh it's missing on.
        let missing = start.next(&snapshot(30, candidates[..5].to_vec()), at(30));
        assert_eq!(missing.status, Status::Missing);
        let later = missing.next(&snapshot(290, candidates.clone()), at(290));
        assert_eq!(
            (later.status, later.trip.trip_id.as_str()),
            (Status::Running, "f_6..S")
        );
        assert_eq!(later.successor_of.unwrap().by, Match::Continuity);
        let boundary = vec![at_union_sq("g_6..S", "6", "635S", 1300 + 120)];
        let next = start.next(&snapshot(30, boundary), at(30));
        assert_eq!(next.trip.trip_id, "g_6..S");
    }

    /// A trip that was beside the followed trip in the last snapshot that had it is
    /// another train, and never takes over, by its base ID or by where and when it
    /// stops; once the followed trip is seen again, those beside it then count.
    #[test]
    fn neighbors_never_take_over() {
        let twin = || six("023950_6..S03R", 110);
        let close = || six("024100_6..S01R", 150);
        let first = snapshot(0, vec![six("023950_6..S01R", 100), twin(), close()]);
        let (_, trip) = trip_stops([&first], "023950_6..S01R", at(0)).unwrap();
        let start = Followed::found(trip, &first, at(0));
        assert!(start.neighbors.contains("023950_6..S03R"));
        assert_eq!(start.seen_at, at(0));
        let gap = start.next(&snapshot(30, vec![twin(), close()]), at(30));
        assert_eq!(gap.status, Status::Missing);
        assert_eq!(gap.trip.trip_id, "023950_6..S01R");
        // Back, and the twin is still a neighbor.
        let back = gap.next(
            &snapshot(60, vec![six("023950_6..S01R", 40), twin()]),
            at(60),
        );
        assert_eq!(
            (back.status, back.successor_of.clone()),
            (Status::Running, None)
        );
        let gap = back.next(&snapshot(90, vec![twin()]), at(90));
        assert_eq!(gap.status, Status::Missing);
        // A new trip with its base takes over.
        let renamed = gap.next(
            &snapshot(120, vec![twin(), six("023950_6..S", 10)]),
            at(120),
        );
        assert_eq!(renamed.trip.trip_id, "023950_6..S");
        assert!(renamed.neighbors.contains("023950_6..S03R"));
    }

    /// Several new trips with the base ID: the one that has left its first stop, as
    /// for copies of one trip.
    #[test]
    fn renamed_to_the_running_one() {
        let mut waiting = six("023950_6..S02R", 600);
        waiting.stop_time_update[0].departure = waiting.stop_time_update[0].arrival.take();
        let next = followed().next(&snapshot(30, vec![waiting, six("023950_6..S", 36)]), at(30));
        assert_eq!(next.trip.trip_id, "023950_6..S");
    }

    /// The usual rename can overlap: following `124450_6..N01R`, its bare base
    /// `124450_6..N`, beside it before, takes over once it's gone; a suffixed trip
    /// with that base beside it doesn't, nor does the bare base for a trip that is the
    /// bare base.
    #[test]
    fn the_bare_base_takes_over() {
        let first = snapshot(
            0,
            vec![
                six("124450_6..N01R", 100),
                six("124450_6..N", 100),
                six("124450_6..N03R", 160),
            ],
        );
        let (_, trip) = trip_stops([&first], "124450_6..N01R", at(0)).unwrap();
        let followed = Followed::found(trip, &first, at(0));
        let next = followed.next(
            &snapshot(30, vec![six("124450_6..N", 70), six("124450_6..N03R", 130)]),
            at(30),
        );
        assert_eq!(next.trip.trip_id, "124450_6..N");
        assert_eq!(next.successor_of.unwrap().by, Match::BaseId);
        let suffixed = followed.next(&snapshot(30, vec![six("124450_6..N03R", 130)]), at(30));
        assert_eq!(suffixed.status, Status::Missing);

        let (_, bare) = trip_stops([&first], "124450_6..N", at(0)).unwrap();
        let bare = Followed::found(bare, &first, at(0));
        let next = bare.next(&snapshot(30, vec![six("124450_6..N01R", 70)]), at(30));
        assert_eq!(
            (next.status, next.trip.trip_id.as_str()),
            (Status::Missing, "124450_6..N")
        );
    }

    /// The position of the train of `trip_id`: `status` at `stop_id`, `sequence` stops
    /// into its run.
    fn vehicle(
        trip_id: &str,
        status: VehicleStopStatus,
        stop_id: &str,
        sequence: u32,
    ) -> FeedEntity {
        let vehicle = VehiclePosition {
            trip: Some(TripDescriptor {
                trip_id: Some(trip_id.to_owned()),
                route_id: None,
                nyct: None,
            }),
            current_stop_sequence: Some(sequence),
            current_status: Some(status.into()),
            stop_id: Some(stop_id.to_owned()),
        };
        FeedEntity {
            id: format!("{trip_id} vehicle"),
            trip_update: None,
            vehicle: Some(vehicle.encode_to_vec()),
        }
    }

    /// `trip_id` on `route_id` through `stops`, two minutes apart from START + 60.
    fn through(trip_id: &str, route_id: &str, stops: &[&str]) -> TripUpdate {
        let times = (60..).step_by(120);
        let stops = stops.iter().zip(times).map(|(id, time)| stop(id, time));
        trip(trip_id, route_id, stops.collect())
    }

    /// The trip `trip_id`, just found in `snapshot` at [`START`].
    fn found(snapshot: &FeedMessage, trip_id: &str) -> Followed {
        let (_, trip) = trip_stops([snapshot], trip_id, at(0)).unwrap();
        Followed::found(trip, snapshot, at(0))
    }

    /// The stops `followed` has left, each with when, in seconds after [`START`].
    fn passed(followed: &Followed) -> Vec<(&str, Option<i64>)> {
        followed
            .passed
            .iter()
            .map(|stop| {
                let left_at = stop.left_at.map(|time| time.as_second() - START);
                (stop.stop_id, left_at)
            })
            .collect()
    }

    /// The IDs of the stops `followed` has left, none of which it was seen to leave.
    fn inferred(followed: &Followed) -> Vec<&str> {
        assert!(followed.passed.iter().all(|stop| stop.left_at.is_none()));
        followed.passed.iter().map(|stop| stop.stop_id).collect()
    }

    /// Stops gone from the top of the trip's list from one refresh to the next have been
    /// left, at the time of the snapshot by the feed's clock, in order; and they stay
    /// so while the trip is missing, through a change of ID, and once it's over.
    #[test]
    fn stops_left_are_kept() {
        let list = |from: usize| {
            let mut trip = six("023950_6..S01R", 100);
            trip.stop_time_update.drain(..from);
            trip
        };
        let start = followed();
        let same = start.next(&snapshot(30, vec![list(0)]), at(35));
        assert_eq!(passed(&same), []);
        let one = same.next(&snapshot(60, vec![list(1)]), at(65));
        assert_eq!(passed(&one), [("621S", Some(60))]);
        assert_eq!(one.passed[0].name, "125 St");
        let missing = one.next(&snapshot(90, Vec::new()), at(95));
        assert_eq!(missing.status, Status::Missing);
        assert_eq!(missing.passed, one.passed);
        // Back, two stops further on.
        let back = missing.next(&snapshot(120, vec![list(3)]), at(125));
        let left = [("621S", Some(60)), ("622S", Some(120)), ("623S", Some(120))];
        assert_eq!(passed(&back), left);
        let mut renamed = list(4);
        renamed.trip.trip_id = Some("023950_6..S".to_owned());
        let renamed = back.next(&snapshot(150, vec![renamed]), at(155));
        assert_eq!(renamed.trip.trip_id, "023950_6..S");
        assert_eq!(passed(&renamed)[..3], left);
        assert_eq!(passed(&renamed)[3..], [("635S", Some(150))]);
        let over = renamed.next(&snapshot(1800, Vec::new()), at(1800));
        assert_eq!(over.status, Status::Lost);
        assert_eq!(over.passed, renamed.passed);
    }

    /// A stop that comes back to the top of the list hasn't been left after all; left
    /// again, it's the later time that counts.
    #[test]
    fn stops_that_come_back() {
        let refresh = |followed: &Followed, offset, stops: &[&str]| {
            let trip = through("023950_6..S01R", "6", stops);
            followed.next(&snapshot(offset, vec![trip]), at(offset))
        };
        let first = refresh(&followed(), 30, &["623S", "635S", "640S"]);
        let left = refresh(&first, 45, &["635S", "640S"]);
        assert_eq!(passed(&left)[2], ("623S", Some(45)));
        let back = refresh(&left, 60, &["623S", "635S", "640S"]);
        assert_eq!(passed(&back), [("621S", Some(30)), ("622S", Some(30))]);
        let again = refresh(&back, 90, &["635S", "640S"]);
        assert_eq!(passed(&again)[2], ("623S", Some(90)));
        assert_eq!(passed(&again).len(), 3);
    }

    /// A stop that's on the list twice is left once the train has made its first stop
    /// there, though it's still ahead, and is listed once, by the last time it's left.
    #[test]
    fn a_stop_made_twice() {
        let refresh = |followed: &Followed, offset, stops: &[&str]| {
            let trip = through("1_6..S", "6", stops);
            followed.next(&snapshot(offset, vec![trip]), at(offset))
        };
        let first = snapshot(
            0,
            vec![through("1_6..S", "6", &["635S", "636S", "635S", "640S"])],
        );
        let start = found(&first, "1_6..S");
        let one = refresh(&start, 30, &["636S", "635S", "640S"]);
        assert_eq!(passed(&one), [("635S", Some(30))]);
        let two = refresh(&one, 60, &["635S", "640S"]);
        assert_eq!(passed(&two), [("635S", Some(30)), ("636S", Some(60))]);
        let three = refresh(&two, 90, &["640S"]);
        assert_eq!(passed(&three), [("636S", Some(60)), ("635S", Some(90))]);
        // Its first stop there and the next, at once.
        let past = refresh(&start, 30, &["635S", "640S"]);
        assert_eq!(passed(&past), [("635S", Some(30)), ("636S", Some(30))]);
        // All of them, too many at once to have times.
        let jump = refresh(&start, 30, &["640S"]);
        assert_eq!(passed(&jump), [("636S", None), ("635S", None)]);
    }

    /// A list that changes otherwise keeps the stops left before, and adds those before
    /// the one it now starts at; if that one wasn't on the list, only the stop the train
    /// was reported at, unless it was waiting at its first stop.
    #[test]
    fn reroutes_keep_the_stops_left() {
        let id = "1_6..S";
        let refresh = |followed: &Followed, offset, stops: &[&str]| {
            let trip = through(id, "6", stops);
            followed.next(&snapshot(offset, vec![trip]), at(offset))
        };
        let first = snapshot(0, vec![through(id, "6", &["621S", "622S", "623S", "635S"])]);
        let left = refresh(&found(&first, id), 30, &["622S", "623S", "635S", "640S"]);
        assert_eq!(passed(&left), [("621S", Some(30))]);
        let moved = refresh(&left, 60, &["623S", "631S", "640S"]);
        assert_eq!(passed(&moved), [("621S", Some(30)), ("622S", Some(60))]);
        let elsewhere = refresh(&left, 60, &["629S", "631S", "640S"]);
        assert_eq!(passed(&elsewhere), passed(&left));

        let mut there = left.clone();
        there.trip.position = Some(Position::AtStop);
        let gone = refresh(&there, 60, &["629S", "631S", "640S"]);
        assert_eq!(passed(&gone), [("621S", Some(30)), ("622S", Some(60))]);
        // A stop added before the one it's at.
        let added = refresh(&there, 60, &["629S", "622S", "623S", "635S"]);
        assert_eq!(passed(&added), passed(&left));
        there.trip.at_first_stop = true;
        let gone = refresh(&there, 60, &["629S", "631S", "640S"]);
        assert_eq!(passed(&gone), passed(&left));
    }

    /// The stops a trip still lists before the one its train is reported at have been
    /// left, and a trip that takes over is matched by where its train is, not by the
    /// stops it's past. The old trip's stops before that one have been left too.
    #[test]
    fn stops_the_train_is_past() {
        use VehicleStopStatus::StoppedAt;
        let mut later = snapshot(30, vec![six("023950_6..S01R", 100)]);
        later
            .entity
            .push(vehicle("023950_6..S01R", StoppedAt, "623S", 21));
        let next = followed().next(&later, at(30));
        assert_eq!(stop_ids(&next), ["623S", "635S", "640S"]);
        assert_eq!(passed(&next), [("621S", Some(30)), ("622S", Some(30))]);

        // Due at Union Sq when the trip was, but listed at 86 St ten minutes late.
        let takes_over = trip(
            "b_6..S",
            "6",
            vec![stop("623S", 880), stop("635S", 1300), stop("640S", 1840)],
        );
        let mut other = snapshot(60, vec![takes_over]);
        assert_eq!(next.next(&other, at(60)).status, Status::Missing);
        other.entity.push(vehicle("b_6..S", StoppedAt, "635S", 27));
        let continued = next.next(&other, at(60));
        assert_eq!(continued.trip.trip_id, "b_6..S");
        assert_eq!(continued.trip.position, Some(Position::AtStop));
        assert_eq!(passed(&continued)[2..], [("623S", Some(60))]);
        assert_eq!(passed(&continued)[..2], passed(&next));
    }

    /// A trip still in the feed that lists no stops any more is as good as gone: it has
    /// ended if its last stop was due, with the stops and the train as last known. The
    /// recording saw the A C E feed keep most trips so, and once a train went on under
    /// its bare base ID, `112200_E..N66R` as `112200_E..N`.
    #[test]
    fn no_stops_left() {
        let empty = || trip("112200_E..N66R", "E", Vec::new());
        let first = snapshot(0, vec![through("112200_E..N66R", "E", &["F06N"])]);
        let start = found(&first, "112200_E..N66R");
        let ended = start.next(&snapshot(30, vec![empty()]), at(30));
        assert_eq!(ended.status, Status::Ended);
        assert_eq!((stop_ids(&ended), passed(&ended)), (vec!["F06N"], vec![]));

        let done = trip("112200_E..N", "E", Vec::new());
        let ended = start.next(&snapshot(30, vec![empty(), done]), at(30));
        assert_eq!(ended.status, Status::Ended);

        let onward = through("112200_E..N", "E", &["F03N", "F01N"]);
        let next = start.next(&snapshot(30, vec![empty(), onward]), at(30));
        assert_eq!(next.status, Status::Running);
        assert_eq!(next.trip.trip_id, "112200_E..N");

        // Emptied well before its last stop was due: missing. Its own ID, the bare
        // base, doesn't take over from it.
        let long = snapshot(0, vec![six("1_6..S", 100)]);
        let start = found(&long, "1_6..S");
        let emptied = trip("1_6..S", "6", Vec::new());
        let missing = start.next(&snapshot(30, vec![emptied]), at(30));
        assert_eq!(missing.status, Status::Missing);
        assert_eq!(missing.trip, start.trip);
    }

    /// When a trip is first found, the stops it has left are the ones the nearest train
    /// behind it on its route has still to make before the trip's own, as far as every
    /// such train agrees, and no more than the train has made.
    #[test]
    fn stops_left_before_it_was_found() {
        use VehicleStopStatus::{InTransitTo, StoppedAt};
        let ahead = ["631S", "635S", "640S"];
        let first = |sequence, others: Vec<TripUpdate>| {
            let mut trips = vec![through("1_6..S", "6", &ahead)];
            trips.extend(others);
            let mut first = snapshot(0, trips);
            let train = vehicle("1_6..S", InTransitTo, "631S", sequence);
            first.entity.push(train);
            first
        };
        let behind = |id: &str, before: &[&str]| through(id, "6", &[before, &ahead].concat());
        let left = |feed: &FeedMessage| {
            let found = found(feed, "1_6..S");
            inferred(&found).join(" ")
        };
        let near = || behind("2_6..S", &["628S", "629S", "630S"]);
        let far = || behind("3_6..S", &["626S", "627S", "628S", "629S", "630S"]);
        assert_eq!(left(&first(20, vec![far(), near()])), "628S 629S 630S");
        assert_eq!(left(&first(20, vec![far()])), "626S 627S 628S 629S 630S");
        // One that skips 59 St: it can't be told whether this one did.
        let express = behind("4_6..S", &["626S", "628S", "630S"]);
        assert_eq!(left(&first(20, vec![near(), express])), "630S");
        let elsewhere = behind("5_6..S", &["R11S"]);
        assert_eq!(left(&first(20, vec![near(), elsewhere])), "");
        // It has made one stop before, two, or none.
        assert_eq!(left(&first(2, vec![near()])), "630S");
        assert_eq!(left(&first(3, vec![near()])), "629S 630S");
        assert_eq!(left(&first(1, vec![near()])), "");

        // Trains that say nothing about it: the one ahead, and those on another route,
        // on its express, in the other direction, or going elsewhere in the end.
        let all = ["629S", "630S", "631S", "635S", "640S"];
        for (id, route, stops) in [
            ("6_6..S", "6", &all[3..]),
            ("6_6..S", "6", &all[2..]),
            ("6_4..S", "4", &all),
            ("6_6X..S", "6X", &all),
            ("6_6..N", "6", &["630N", "631N", "635N", "640N"]),
            ("6_6..S", "6", &all[..4]),
            ("6_6..S", "6", &["630S", "631S", "635S", "639S", "640S"]),
        ] {
            let feed = first(20, vec![through(id, route, stops)]);
            assert_eq!(left(&feed), "", "{id} {stops:?}");
        }

        // Without a train's position, the trip may not have started; at its first stop,
        // it hasn't.
        let mut parked = first(20, vec![near()]);
        parked.entity.pop();
        assert_eq!(left(&parked), "");
        let mut waiting = first(20, vec![near()]);
        let origin = &mut waiting.entity[0]
            .trip_update
            .as_mut()
            .unwrap()
            .stop_time_update[0];
        origin.departure = origin.arrival.take();
        assert_eq!(left(&waiting), "");

        // Reported at a stop it no longer lists, 51 St, it left that one for certain:
        // the trains behind must agree, or it's the only one.
        let reported = |stop_id: &str, others| {
            let mut feed = first(20, others);
            feed.entity.pop();
            feed.entity.push(vehicle("1_6..S", StoppedAt, stop_id, 20));
            left(&feed)
        };
        assert_eq!(reported("630S", vec![near()]), "628S 629S 630S");
        assert_eq!(reported("629S", vec![near()]), "629S");
        assert_eq!(reported("630S", Vec::new()), "630S");
        // At one further down its list, so are those before it.
        assert_eq!(reported("635S", vec![near()]), "628S 629S 630S 631S");
        assert_eq!(reported("635S", Vec::new()), "631S");
    }

    /// In a real snapshot of the A C E, an A just gone from Columbus Circle has left the
    /// five stops before it that the A behind has yet to make, from Canal St; its
    /// position alone gives only Columbus Circle. On the 1 to 7, a 6 on its way to 125 St
    /// has left every stop back to the 6 behind it, and keeps them as it's renamed, and
    /// as it leaves 125 St; and a 1 whose trip another takes over keeps them too.
    #[test]
    fn real_stops_left() {
        let decode = |bytes: &[u8]| FeedMessage::decode(bytes).unwrap();
        let follow = |feed: &FeedMessage, trip_id: &str| found(feed, trip_id);
        let ace = decode(include_bytes!("../tests/fixtures/ghosts/gtfs-ace.pb"));
        assert_eq!(
            inferred(&follow(&ace, "125450_A..N54R")),
            ["A34N", "A32N", "A31N", "A28N", "A27N", "A24N"]
        );
        assert_eq!(
            inferred(&follow(&ace, "121700_A..S58R")),
            ["H03S", "H04S", "H06S"]
        );
        // No train behind confirms any before Broadway Junction.
        assert_eq!(inferred(&follow(&ace, "124700_A..S57R")), ["A51S"]);

        let refresh = |followed: &Followed, feed: &FeedMessage| {
            let clock = i64::try_from(feed.header.timestamp.unwrap()).unwrap();
            followed.next(feed, Timestamp::from_second(clock).unwrap())
        };
        let first = decode(include_bytes!("../tests/fixtures/follow/1/gtfs.pb"));
        let mut second = decode(include_bytes!("../tests/fixtures/follow/2/gtfs.pb"));
        let start = follow(&first, "023950_6..S01R");
        let left = inferred(&start).join(" ");
        assert_eq!(
            left,
            "608S 609S 610S 611S 612S 613S 614S 615S 616S 617S 618S 619S"
        );
        let renamed = refresh(&start, &second);
        assert_eq!(renamed.trip.trip_id, "023950_6..S");
        assert_eq!(renamed.passed, start.passed);
        for trip in second
            .entity
            .iter_mut()
            .filter_map(|e| e.trip_update.as_mut())
        {
            if trip.trip.trip_id() == "023950_6..S" {
                trip.stop_time_update.remove(0);
            }
        }
        let gone = refresh(&renamed, &second);
        assert_eq!(gone.passed[..12], start.passed);
        assert_eq!(gone.passed[12].stop_id, "621S");
        assert_eq!(gone.passed[12].left_at, Some(gone.seen_at));

        let before = decode(include_bytes!("../tests/fixtures/follow/4/gtfs.pb"));
        let after = decode(include_bytes!("../tests/fixtures/follow/5/gtfs.pb"));
        let start = follow(&before, "008600_1..S03R");
        assert_eq!(inferred(&start), ["115S", "116S", "117S", "118S", "119S"]);
        let taken_over = refresh(&start, &after);
        assert_eq!(taken_over.trip.trip_id, "020700_1..S03R");
        assert_eq!(taken_over.passed, start.passed);
    }

    /// Finding a trip compares each stop in the feed a few times at most, however many
    /// trains are behind it and however long their lists are, so a feed made to be slow
    /// can't be: feeds are untrusted.
    #[test]
    fn finding_a_trip_is_linear() {
        let ahead = vec!["635S"; 300];
        let behind = vec!["635S"; 600];
        let mut trips = vec![through("0_6..S", "6", &ahead)];
        trips.extend((1..=300).map(|i| through(&format!("{i}_6..S"), "6", &behind)));
        // Many trains whose lists are no longer than the trip's.
        trips.extend((301..=600).map(|i| through(&format!("{i}_6..S"), "6", &ahead)));
        let stops: usize = trips.iter().map(|trip| trip.stop_time_update.len()).sum();
        let mut feed = snapshot(0, trips);
        let train = VehicleStopStatus::InTransitTo;
        feed.entity.push(vehicle("0_6..S", train, "635S", u32::MAX));
        COMPARED.with(|compared| compared.set(0));
        let followed = found(&feed, "0_6..S");
        assert_eq!(inferred(&followed), ["635S"], "each stop once");
        let compared = COMPARED.with(std::cell::Cell::get);
        assert!(
            (100_000..=stops).contains(&compared),
            "{compared} for {stops}"
        );
    }
}
