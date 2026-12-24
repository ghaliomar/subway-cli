//! Which trains watch mode rings the terminal bell for, with `--bell`: once for each
//! train, when it comes within reach.
//!
//! A train is within reach when the minutes the board shows for it are no more than
//! the bell's minutes, counted from when the rider has to leave: with a walking time
//! (`--walk`, or a favorite's), `--walk 6 --bell 2` rings for a train 8 minutes away.
//! A train the rider can no longer walk to in time, below the walking time, doesn't
//! ring, as the board dims it ([`Board::catchable`](crate::render::Board::catchable)).
//! A favorite of several stations counts each station's own walking time, and a train
//! rings once, at whichever station first has it within reach.
//!
//! [`should_ring`] is a pure function of the trains on the board, the time and what has
//! rung already ([`Rung`]), which it takes and gives back updated. A few rules keep it
//! to one ring per train:
//!
//! - **Once rung, never again.** A prediction that bounces across the threshold,
//!   5 minutes, then 6, then 5, rings the first time only.
//! - **Trains are known by their trip ID and its base.** The MTA renames a trip now
//!   and then by dropping what follows the direction letter, `105400_2..N14R`
//!   becoming `105400_2..N` ([`base_trip_id`]), so what has rung holds both, and a
//!   train matching either has rung. In a 24-hour recording of the feeds, this rang
//!   twice for a third to a half as many trains as a plain trip ID would (0.04%,
//!   0.11% and 0.14% of trains at 2, 5 and 10 minutes, against 0.07%, 0.26% and
//!   0.40%). A train without a trip ID can't be told from one refresh to the next, so
//!   it never rings.
//! - **A train that leaves the feeds for a while is still known.** The same trip ID can
//!   be missing for up to 84 minutes and come back, so what has rung is kept until it
//!   hasn't been seen on the board for [`FORGET_AFTER`]. It's also kept to at most
//!   [`MAX_REMEMBERED`] IDs, the least recently seen forgotten first, as the feeds are
//!   untrusted: one listing thousands of made-up trips, new ones on every refresh,
//!   can't make it grow without end.
//! - **Trains that may not come don't ring** ([`likely_ghost`]). One that's no
//!   longer marked, as when it finally leaves its first stop, rings then if it's
//!   within reach.
//!
//! A train that's already within reach the first time it's seen, as on the first
//! refresh, rings then: the rider would want to know it's time to go.
//!
//! # The status line
//!
//! A terminal may be muted, so the board also says where the bell stands ([`status`]):
//! counting down to the next train that will ring, "Bell in 4 min, for the 6 to Pelham
//! Bay Park"; set, with no such train yet, "Bell set for 5 min"; or rung, "Bell rang 2
//! min ago!", with the train it rang for, due in so many minutes, or gone, and the
//! countdown to the next bell, if there's a train for it. Trains that never ring, likely
//! ghosts and trains without a trip ID, never count.
//!
//! [`likely_ghost`]: crate::arrivals::likely_ghost

use std::collections::BTreeMap;

use jiff::{SignedDuration, Timestamp};

use crate::arrivals::{Arrival, GRACE, UNKNOWN_ROUTE, base_trip_id};
use crate::headsigns;

/// How long a train that has rung is remembered after it was last seen on the board.
/// The same trip ID can be missing from the feeds for up to 84 minutes, in a 24-hour
/// recording, and come back; a train is long gone two hours after it was last seen.
pub const FORGET_AFTER: SignedDuration = SignedDuration::from_hours(2);

/// The most IDs what has rung holds ([`Rung`]), trip IDs and base IDs alike. A board
/// rings for a few dozen trains an hour, two IDs each at most, so this is never reached
/// but by a feed listing thousands of made-up trips.
pub const MAX_REMEMBERED: usize = 10_000;

/// One station's trains on the board, for [`should_ring`], with the walking time to its
/// platform.
#[derive(Debug, Clone, Copy)]
pub struct Watched<'a> {
    /// The station's name, for the [`status`] line of a board of several.
    pub station: &'a str,
    /// The trains, as the board shows them.
    pub arrivals: &'a [Arrival],
    /// How many minutes it takes to reach the platform, if the rider said: the bell's
    /// minutes count from then, and trains due sooner don't ring. `None` and `Some(0)`
    /// are the same.
    pub walk: Option<u32>,
}

/// The trains that have rung, by trip ID and base ID ([`base_trip_id`]), each with
/// when it was last seen on the board.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rung {
    /// Each ID that has rung, with the last time a train with that ID, or that base ID,
    /// was on the board.
    seen: BTreeMap<String, Timestamp>,
    /// The latest ring, for the [`status`] line.
    last: Option<LastRing>,
}

/// The trains the bell last rang for, all on the same refresh, and when.
#[derive(Debug, Clone, PartialEq, Eq)]
struct LastRing {
    /// Each train's trip ID, with which of the stations it rang at, counting from 0.
    trains: Vec<(String, usize)>,
    /// When they rang.
    at: Timestamp,
}

impl Rung {
    /// Nothing has rung yet.
    #[must_use]
    pub fn new() -> Self {
        Rung::default()
    }

    /// Whether `id`, a trip ID or a base ID, has rung.
    #[must_use]
    pub fn contains(&self, id: &str) -> bool {
        self.seen.contains_key(id)
    }

    /// How many IDs are remembered, trip IDs and base IDs alike.
    #[must_use]
    pub fn len(&self) -> usize {
        self.seen.len()
    }

    /// Whether nothing is remembered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.seen.is_empty()
    }

    /// Whether the train with `trip_id` has rung: its trip ID or its base ID has.
    fn has(&self, trip_id: &str) -> bool {
        ids(trip_id).any(|id| self.contains(id))
    }

    /// Remembers the train with `trip_id`, which has just rung, by its trip ID and its
    /// base ID, as seen at `now`.
    fn ring(&mut self, trip_id: &str, now: Timestamp) {
        for id in ids(trip_id) {
            self.seen.insert(id.to_owned(), now);
        }
    }

    /// Notes that the train with `trip_id`, which has rung, was seen at `now`: under each
    /// of its IDs that's remembered, and under its base ID, which names the trip
    /// whatever follows the direction letter. Its trip ID isn't added if only its base
    /// ID matched: the base ID already finds it.
    fn see(&mut self, trip_id: &str, now: Timestamp) {
        for id in ids(trip_id) {
            if let Some(seen) = self.seen.get_mut(id) {
                *seen = now;
            }
        }
        if let Some(base) = base_trip_id(trip_id) {
            self.seen.insert(base.to_owned(), now);
        }
    }

    /// Forgets the IDs not seen at `now` or within [`FORGET_AFTER`] before it, then, if
    /// more than [`MAX_REMEMBERED`] are left, the least recently seen of them.
    fn forget(&mut self, now: Timestamp) {
        self.seen
            .retain(|_, seen| now.duration_since(*seen) <= FORGET_AFTER);
        let extra = self.seen.len().saturating_sub(MAX_REMEMBERED);
        if extra > 0 {
            let mut by_age: Vec<(Timestamp, String)> = self
                .seen
                .iter()
                .map(|(id, seen)| (*seen, id.clone()))
                .collect();
            by_age.sort_unstable();
            for (_, id) in by_age.into_iter().take(extra) {
                self.seen.remove(&id);
            }
        }
    }
}

/// The IDs a train with `trip_id` is known by: its trip ID, and its base ID if it has
/// one that's shorter ([`base_trip_id`]).
fn ids(trip_id: &str) -> impl Iterator<Item = &str> {
    let base = base_trip_id(trip_id).filter(|base| *base != trip_id);
    std::iter::once(trip_id).chain(base)
}

/// The trains at the `stations` on the board at `now` that ring the bell, set to ring
/// `bell` minutes before the rider has to leave, given the trains that have `rung`
/// already; and what has rung once they have.
///
/// A train rings if it has a trip ID, neither its trip ID nor its base ID has rung,
/// it isn't a [likely ghost](crate::arrivals::likely_ghost), and the minutes the
/// board shows for it ([`Arrival::minutes`]) are at least its station's walking time,
/// and no more than that plus `bell`. The stations are taken in order, and each
/// station's trains as given, soonest first on a board, so a train at several of the
/// stations rings at the first that has it within reach, and only there.
///
/// Every train on the board that has rung is seen again at `now`, under its IDs that
/// are remembered and its base ID, so a renamed trip stays known. An ID not seen for
/// longer than [`FORGET_AFTER`] is forgotten, and past [`MAX_REMEMBERED`] IDs, the
/// least recently seen. What has rung is taken and given back, rather than copied, as
/// it's kept from one refresh to the next.
///
/// ```
/// use subway::arrivals::Arrival;
/// use subway::bell::{Rung, Watched, should_ring};
/// use subway::direction::Direction;
/// use subway::time::Timestamp;
///
/// let now = Timestamp::from_second(1_794_673_435).unwrap();
/// let train = Arrival {
///     route: "L".to_owned(),
///     express: false,
///     direction: Direction::North,
///     headsign: "8 Av",
///     platform: "L08".to_owned(),
///     time: now + jiff::SignedDuration::from_mins(8),
///     trip_id: Some("065600_L..N".to_owned()),
///     likely_ghost: false,
/// };
/// let arrivals = [train];
/// let board = [Watched { station: "Bedford Av", arrivals: &arrivals, walk: Some(6) }];
/// // 8 minutes away, with 6 to walk: time to go with --bell 2, not yet with --bell 1.
/// assert!(should_ring(&board, 1, now, Rung::new()).0.is_empty());
/// let (ringing, rung) = should_ring(&board, 2, now, Rung::new());
/// assert_eq!(ringing.len(), 1);
/// // It has rung: it doesn't ring again.
/// assert!(should_ring(&board, 2, now, rung).0.is_empty());
/// ```
#[must_use]
pub fn should_ring<'a>(
    stations: &[Watched<'a>],
    bell: u32,
    now: Timestamp,
    rung: Rung,
) -> (Vec<&'a Arrival>, Rung) {
    let mut next = rung;
    let mut ringing = Vec::new();
    let mut latest = Vec::new();
    for (index, station) in stations.iter().enumerate() {
        let walk = i64::from(station.walk.unwrap_or(0));
        let reach = walk + i64::from(bell);
        for arrival in station.arrivals {
            let Some(trip_id) = arrival.trip_id.as_deref() else {
                continue;
            };
            if next.has(trip_id) {
                next.see(trip_id, now);
                continue;
            }
            let minutes = arrival.minutes(now);
            if !arrival.likely_ghost && (walk..=reach).contains(&minutes) {
                next.ring(trip_id, now);
                latest.push((trip_id.to_owned(), index));
                ringing.push(arrival);
            }
        }
    }
    if !latest.is_empty() {
        next.last = Some(LastRing {
            trains: latest,
            at: now,
        });
    }
    next.forget(now);
    (ringing, next)
}

/// A train the [`status`] line names: the `arrival`, and the name of its
/// station, if the board has several.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Named<'a> {
    /// The train.
    pub arrival: &'a Arrival,
    /// Its station's name, given only when the board has several stations.
    pub station: Option<&'a str>,
}

impl Named<'_> {
    /// The train as the status line names it: "the 6 to Pelham Bay Park", or "the 6
    /// express …", "… at 14 St-Union Sq" on a board of several stations, "the train …"
    /// for one whose route isn't known, without "to" for one whose destination isn't.
    #[must_use]
    pub fn describe(&self) -> String {
        let mut text = self.train();
        if let Some(station) = self.station {
            text.push_str(" at ");
            text.push_str(station);
        }
        text
    }

    /// The train as [`describe`](Named::describe) names it, without its station.
    #[must_use]
    pub fn train(&self) -> String {
        let arrival = self.arrival;
        let mut text = if arrival.route == UNKNOWN_ROUTE {
            "the train".to_owned()
        } else if arrival.express {
            format!("the {} express", arrival.route)
        } else {
            format!("the {}", arrival.route)
        };
        if arrival.headsign != headsigns::UNKNOWN && !arrival.headsign.is_empty() {
            text.push_str(" to ");
            text.push_str(arrival.headsign);
        }
        text
    }
}

/// The walking time the bell counts from, for "Bell set for 5 min, counting your 6 min
/// walk".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Walking<'a> {
    /// None: no station has one.
    None,
    /// The same at every station, in minutes.
    Same(u32),
    /// Only one of several stations has one: `minutes` to the station named `station`.
    One {
        /// The walking time, in minutes.
        minutes: u32,
        /// The station's name.
        station: &'a str,
    },
    /// Several stations have one, not all the same.
    Several,
}

/// Where the bell stands, for the board's status line ([`status`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status<'a> {
    /// It hasn't rung, and `train` will ring it in `minutes`, when the minutes the board
    /// shows for it come down to its reach. Never 0: a train within reach rings.
    Countdown {
        /// How many minutes until it rings.
        minutes: i64,
        /// The train.
        train: Named<'a>,
    },
    /// It hasn't rung, and no train on the board will ring it, as far as the bell looks.
    Set {
        /// The bell's minutes (`--bell`).
        minutes: u32,
        /// The walking time it counts from.
        walking: Walking<'a>,
    },
    /// It rang `ago` minutes ago, and `train`, the soonest of the trains it rang for
    /// then that the board still shows, is due in `due`.
    Rang {
        /// How many minutes ago, rounded down; 0 for just now.
        ago: i64,
        /// How many minutes until the train is due, as the board shows them; 0 for now.
        due: i64,
        /// The train.
        train: Named<'a>,
    },
    /// It rang `ago` minutes ago for trains that have all left: each is gone from the
    /// board, or more than [`GRACE`] past its time.
    Left {
        /// How many minutes ago, rounded down; 0 for just now.
        ago: i64,
        /// Whether it rang for several trains at once.
        several: bool,
        /// How many minutes until the next train rings it, if one on the board will.
        next: Option<i64>,
    },
}

/// Where the bell, set to ring `bell` minutes before the rider has to leave, stands at
/// `now`, given the trains at the `stations` it can ring for and what has `rung`, as
/// [`should_ring`] gave it back for the same refresh.
///
/// After it has rung, it's about the latest ring: the soonest of the trains it rang for
/// then that are still coming, each looked for at the station it rang at, under its
/// trip ID or base ID ([`Status::Rang`]), or that they've all left ([`Status::Left`]),
/// with the countdown to the next bell. A train is still coming while the board shows
/// it, up to [`GRACE`] past its time, as "now". Before, it's the countdown
/// ([`Status::Countdown`]), or that it's set ([`Status::Set`]). The countdown is for the
/// train that will come within reach first: one that hasn't rung, isn't a likely ghost
/// and has a trip ID, so that it can ring, beyond its station's reach, in minutes from
/// the minutes the board shows for it down to the reach. Of two as soon, the first, in
/// the stations' order.
#[must_use]
pub fn status<'a>(stations: &[Watched<'a>], bell: u32, now: Timestamp, rung: &Rung) -> Status<'a> {
    let several = stations.len() > 1;
    let named = |index: usize, arrival: &'a Arrival| Named {
        arrival,
        station: several.then(|| stations[index].station),
    };
    let countdown = stations
        .iter()
        .enumerate()
        .flat_map(|(index, station)| {
            let reach = i64::from(station.walk.unwrap_or(0)) + i64::from(bell);
            station.arrivals.iter().filter_map(move |arrival| {
                let trip_id = arrival.trip_id.as_deref()?;
                if arrival.likely_ghost || rung.has(trip_id) {
                    return None;
                }
                let wait = arrival.minutes(now) - reach;
                (wait > 0).then_some((wait, index, arrival))
            })
        })
        .min_by_key(|(wait, _, _)| *wait);
    if let Some(last) = &rung.last {
        let ago = (now.duration_since(last.at).as_secs() / 60).max(0);
        // Each train of the latest ring still on the board, at the station it rang at:
        // still coming while the board shows it, as "now" too, up to GRACE past its time.
        // One that's missing from a refresh counts as gone, though it may come back:
        // saying it's due would mean keeping a copy of it, and showing a time the feeds
        // no longer give.
        let coming = last
            .trains
            .iter()
            .filter_map(|(rung_id, index)| {
                let station = stations.get(*index)?;
                let arrival = station.arrivals.iter().find(|arrival| {
                    arrival.time.duration_since(now) >= -GRACE
                        && arrival
                            .trip_id
                            .as_deref()
                            .is_some_and(|trip_id| same_train(trip_id, rung_id))
                })?;
                Some((*index, arrival))
            })
            .min_by_key(|(_, arrival)| arrival.time);
        return match coming {
            Some((index, arrival)) => Status::Rang {
                ago,
                due: arrival.minutes(now),
                train: named(index, arrival),
            },
            None => Status::Left {
                ago,
                several: last.trains.len() > 1,
                next: countdown.map(|(wait, _, _)| wait),
            },
        };
    }
    match countdown {
        Some((minutes, index, arrival)) => Status::Countdown {
            minutes,
            train: named(index, arrival),
        },
        None => Status::Set {
            minutes: bell,
            walking: walking(stations),
        },
    }
}

/// Whether trip IDs `a` and `b` name the same train: the same ID, or the same base ID
/// ([`base_trip_id`]).
fn same_train(a: &str, b: &str) -> bool {
    ids(a).any(|id| ids(b).any(|other| other == id))
}

/// The walking time of the `stations`, for [`Status::Set`].
fn walking<'a>(stations: &[Watched<'a>]) -> Walking<'a> {
    let walks: Vec<u32> = stations
        .iter()
        .map(|station| station.walk.unwrap_or(0))
        .collect();
    let with: Vec<&Watched> = stations
        .iter()
        .filter(|station| station.walk.unwrap_or(0) > 0)
        .collect();
    match (walks.split_first(), with.as_slice()) {
        (Some((&first, rest)), _) if first > 0 && rest.iter().all(|&walk| walk == first) => {
            Walking::Same(first)
        }
        (_, []) => Walking::None,
        (_, [one]) => Walking::One {
            minutes: one.walk.unwrap_or(0),
            station: one.station,
        },
        _ => Walking::Several,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::direction::Direction;

    /// "Now" for the tests: 11:23:55 in New York on November 14, 2026.
    fn now() -> Timestamp {
        Timestamp::from_second(1_794_673_435).unwrap()
    }

    /// `seconds` after [`now`].
    fn at(seconds: i64) -> Timestamp {
        now() + SignedDuration::from_secs(seconds)
    }

    /// A train with `trip_id`, due `seconds` after `when`.
    fn train(trip_id: &str, when: Timestamp, seconds: i64) -> Arrival {
        Arrival {
            route: "2".to_owned(),
            express: false,
            direction: Direction::North,
            headsign: "Wakefield-241 St",
            platform: "227".to_owned(),
            time: when + SignedDuration::from_secs(seconds),
            trip_id: Some(trip_id.to_owned()),
            likely_ghost: false,
        }
    }

    /// The trip IDs of the trains that ring at one station with `walk`, with the bell
    /// at `bell` minutes, at `when`, after `rung`; and what has rung then.
    fn ring(
        arrivals: &[Arrival],
        walk: Option<u32>,
        bell: u32,
        when: Timestamp,
        rung: &Rung,
    ) -> (Vec<String>, Rung) {
        let stations = [Watched {
            station: "Bedford Av",
            arrivals,
            walk,
        }];
        let (ringing, rung) = should_ring(&stations, bell, when, rung.clone());
        let ids = ringing
            .iter()
            .map(|arrival| arrival.trip_id.clone().unwrap())
            .collect();
        (ids, rung)
    }

    /// Without a walking time, a train rings when the minutes the board shows, rounded
    /// down, come to the bell's: with `--bell 5`, at 5 min 59 s, not at 6 min.
    #[test]
    fn rings_at_the_threshold() {
        for (seconds, rings) in [
            (6 * 60 + 1, false),
            (6 * 60, false),
            (5 * 60 + 59, true),
            (5 * 60, true),
            (60, true),
            (0, true),
        ] {
            let trains = [train("100000_2..N", now(), seconds)];
            let (ids, _) = ring(&trains, None, 5, now(), &Rung::new());
            assert_eq!(!ids.is_empty(), rings, "{seconds} s");
        }
    }

    /// With a walking time, the bell's minutes count from when the rider has to leave:
    /// `--walk 6 --bell 2` rings for a train 8 minutes away, and not for one they can
    /// no longer reach, below 6; a walking time of 0 is none.
    #[test]
    fn counts_from_leaving() {
        let trains = |minutes: i64| [train("100000_2..N", now(), minutes * 60 + 10)];
        for (minutes, rings) in [(9, false), (8, true), (7, true), (6, true), (5, false)] {
            let (ids, _) = ring(&trains(minutes), Some(6), 2, now(), &Rung::new());
            assert_eq!(!ids.is_empty(), rings, "{minutes} min");
        }
        for walk in [None, Some(0)] {
            let (ids, _) = ring(&trains(0), walk, 2, now(), &Rung::new());
            assert_eq!(ids, ["100000_2..N"], "{walk:?}");
            let (ids, _) = ring(&trains(3), walk, 2, now(), &Rung::new());
            assert_eq!(ids, [""; 0], "{walk:?}");
        }
    }

    /// A train first seen already within reach, as on the first refresh, rings once,
    /// and so does each of several: all on the board at the time.
    #[test]
    fn first_frame() {
        let trains = [
            train("100000_2..N", now(), 60),
            train("101000_2..N", now(), 150),
            train("102000_2..N", now(), 400),
        ];
        let (ids, rung) = ring(&trains, None, 5, now(), &Rung::new());
        assert_eq!(ids, ["100000_2..N", "101000_2..N"]);
        let (ids, _) = ring(&trains, None, 5, at(30), &rung);
        assert_eq!(ids, [""; 0]);
    }

    /// A prediction that bounces back across the threshold doesn't ring again, and the
    /// next train still rings when it gets there.
    #[test]
    fn bounce_across_the_threshold() {
        let mut rung = Rung::new();
        let mut rings = Vec::new();
        // The first train at 5, 6, 5 and 4 minutes, the next at 9, 9, 7 and 5.
        for (step, (first, second)) in [(5, 9), (6, 9), (5, 7), (4, 5)].into_iter().enumerate() {
            let when = at(i64::try_from(step).unwrap() * 30);
            let trains = [
                train("100000_2..N", when, first * 60 + 10),
                train("101000_2..N", when, second * 60 + 10),
            ];
            let (ids, next) = ring(&trains, None, 5, when, &rung);
            rings.push(ids);
            rung = next;
        }
        assert_eq!(
            rings,
            [
                vec!["100000_2..N".to_owned()],
                Vec::new(),
                Vec::new(),
                vec!["101000_2..N".to_owned()],
            ]
        );
    }

    /// A trip the MTA renames after it rang, by dropping what follows its direction
    /// letter, doesn't ring again; nor does the reverse, a trip ringing under its base
    /// ID that gains a suffix, which the base ID finds, so the new ID isn't added. A
    /// train whose ID only starts the same, with another base, is another train.
    #[test]
    fn renamed_trip() {
        let (ids, rung) = ring(
            &[train("105400_2..N14R", now(), 120)],
            None,
            5,
            now(),
            &Rung::new(),
        );
        assert_eq!(ids, ["105400_2..N14R"]);
        assert!(rung.contains("105400_2..N14R") && rung.contains("105400_2..N"));
        assert_eq!(rung.len(), 2);

        let (ids, rung) = ring(&[train("105400_2..N", at(30), 90)], None, 5, at(30), &rung);
        assert_eq!(ids, [""; 0]);
        let (ids, rung) = ring(
            &[train("105400_2..N01R", at(60), 60)],
            None,
            5,
            at(60),
            &rung,
        );
        assert_eq!(ids, [""; 0]);
        assert!(!rung.contains("105400_2..N01R"));
        assert_eq!(rung.len(), 2);

        let (ids, rung) = ring(
            &[train("105400_2..N", now(), 60)],
            None,
            5,
            now(),
            &Rung::new(),
        );
        assert_eq!(ids, ["105400_2..N"]);
        assert_eq!(rung.len(), 1);
        let (ids, _) = ring(
            &[train("105400_2..N14R", at(30), 30)],
            None,
            5,
            at(30),
            &rung,
        );
        assert_eq!(ids, [""; 0]);

        let (ids, _) = ring(&[train("105400_2..S", at(30), 30)], None, 5, at(30), &rung);
        assert_eq!(ids, ["105400_2..S"]);
    }

    /// A train that leaves the board after ringing and comes back under the same ID
    /// before [`FORGET_AFTER`], as the same trip ID can after up to 84 minutes, doesn't
    /// ring again; what has rung is forgotten once it hasn't been seen for longer than
    /// that, and an ID seen in the meantime is kept.
    #[test]
    fn gaps_and_forgetting() {
        let (ids, rung) = ring(
            &[train("100000_2..N", now(), 120)],
            None,
            5,
            now(),
            &Rung::new(),
        );
        assert_eq!(ids, ["100000_2..N"]);
        // Gone from the board for 84 minutes, then back.
        let gap = now() + SignedDuration::from_mins(84);
        let (ids, rung) = ring(&[], None, 5, gap - SignedDuration::from_mins(1), &rung);
        assert_eq!(ids, [""; 0]);
        assert!(rung.contains("100000_2..N"));
        let (ids, rung) = ring(&[train("100000_2..N", gap, 60)], None, 5, gap, &rung);
        assert_eq!(ids, [""; 0]);

        // Seen at `gap`, so kept until two hours after it, then forgotten.
        let two_hours = SignedDuration::from_hours(2);
        let (_, kept) = ring(&[], None, 5, gap + two_hours, &rung);
        assert!(kept.contains("100000_2..N"));
        let forgotten = gap + two_hours + SignedDuration::from_secs(1);
        let (_, gone) = ring(&[], None, 5, forgotten, &rung);
        assert!(gone.is_empty());
        // After which it would ring again, though it's long gone by then.
        let (ids, _) = ring(
            &[train("100000_2..N", forgotten, 60)],
            None,
            5,
            forgotten,
            &gone,
        );
        assert_eq!(ids, ["100000_2..N"]);

        // Of two trains, only the one not seen is forgotten.
        let (_, both) = ring(
            &[
                train("100000_2..N", now(), 60),
                train("101000_2..N", now(), 90),
            ],
            None,
            5,
            now(),
            &Rung::new(),
        );
        let later = now() + SignedDuration::from_mins(90);
        let (_, both) = ring(&[train("101000_2..N", later, 60)], None, 5, later, &both);
        let end = now() + SignedDuration::from_mins(121);
        let (_, one) = ring(&[], None, 5, end, &both);
        assert!(!one.contains("100000_2..N"));
        assert!(one.contains("101000_2..N"));
    }

    /// A train that has rung and stays on the board is seen again under both its IDs,
    /// so neither is forgotten while it's there: here one seen under its suffixed ID
    /// only, 90 minutes after it rang, is still known by its base ID, which a rename
    /// would leave, two hours after that sighting less a minute.
    #[test]
    fn seen_again_under_both_ids() {
        let (_, rung) = ring(
            &[train("105400_2..N14R", now(), 120)],
            None,
            5,
            now(),
            &Rung::new(),
        );
        let later = now() + SignedDuration::from_mins(90);
        let (_, rung) = ring(&[train("105400_2..N14R", later, 60)], None, 5, later, &rung);
        let end = later + SignedDuration::from_mins(119);
        let (_, rung) = ring(&[], None, 5, end, &rung);
        assert!(rung.contains("105400_2..N"));
        assert!(rung.contains("105400_2..N14R"));
        let (ids, _) = ring(&[train("105400_2..N", end, 60)], None, 5, end, &rung);
        assert_eq!(ids, [""; 0]);
    }

    /// What has rung holds at most [`MAX_REMEMBERED`] IDs, forgetting the least
    /// recently seen first: a feed listing thousands of made-up trips, all within
    /// reach, can't grow it without end, and what rang just now stays.
    #[test]
    fn remembers_a_bounded_number() {
        let many = |prefix: &str, count: usize, when: Timestamp| -> Vec<Arrival> {
            (0..count)
                .map(|n| train(&format!("{prefix}{n:05}_2..N"), when, 60))
                .collect()
        };
        let early = many("1", 10, now());
        let (ids, rung) = ring(&early, None, 5, now(), &Rung::new());
        assert_eq!(ids.len(), 10);
        assert_eq!(rung.len(), 10);
        let flood = many("2", MAX_REMEMBERED + 5, at(30));
        let (ids, rung) = ring(&flood, None, 5, at(30), &rung);
        assert_eq!(ids.len(), MAX_REMEMBERED + 5);
        assert_eq!(rung.len(), MAX_REMEMBERED);
        assert!(
            !rung.contains("100000_2..N"),
            "the oldest is forgotten first"
        );
        let latest = format!("2{:05}_2..N", MAX_REMEMBERED + 4);
        assert!(rung.contains(&latest));
    }

    /// A likely ghost doesn't ring, and isn't remembered; once it's no longer marked,
    /// it rings if it's within reach, once.
    #[test]
    fn ghosts_ring_once_unmarked() {
        let ghost = |when: Timestamp, seconds: i64, marked: bool| Arrival {
            likely_ghost: marked,
            ..train("124450_6..N", when, seconds)
        };
        let (ids, rung) = ring(&[ghost(now(), 120, true)], None, 5, now(), &Rung::new());
        assert_eq!(ids, [""; 0]);
        assert!(rung.is_empty());
        let (ids, rung) = ring(&[ghost(at(30), 90, true)], None, 5, at(30), &rung);
        assert_eq!(ids, [""; 0]);
        let (ids, rung) = ring(&[ghost(at(60), 240, false)], None, 5, at(60), &rung);
        assert_eq!(ids, ["124450_6..N"]);
        let (ids, _) = ring(&[ghost(at(90), 200, false)], None, 5, at(90), &rung);
        assert_eq!(ids, [""; 0]);
        // Marked again after ringing, nothing changes: it has rung.
        let (ids, rung) = ring(&[ghost(at(90), 200, true)], None, 5, at(90), &rung);
        assert_eq!(ids, [""; 0]);
        assert!(rung.contains("124450_6..N"));
    }

    /// The same trip listed twice in one snapshot, a train and its schedule's copy,
    /// rings once; a copy that's a likely ghost doesn't stop the train from ringing.
    #[test]
    fn trip_listed_twice() {
        let copy = Arrival {
            likely_ghost: true,
            ..train("124450_6..N", now(), 60)
        };
        let trains = [
            copy,
            train("124450_6..N", now(), 120),
            train("124450_6..N", now(), 180),
        ];
        let (ids, _) = ring(&trains, None, 5, now(), &Rung::new());
        assert_eq!(ids, ["124450_6..N"]);
    }

    /// A train without a trip ID can't be told from one refresh to the next, so it
    /// never rings.
    #[test]
    fn no_trip_id() {
        let anonymous = Arrival {
            trip_id: None,
            ..train("x", now(), 60)
        };
        let (ids, rung) = ring(&[anonymous], None, 5, now(), &Rung::new());
        assert_eq!(ids, [""; 0]);
        assert!(rung.is_empty());
    }

    /// With several stations, each counts its own walking time, and a train rings once,
    /// at whichever station first has it within reach: here the same uptown 2 at two
    /// stations, 3 and 6 minutes' walk away, with `--bell 2`.
    #[test]
    fn several_stations() {
        let walks = [Some(3), Some(6)];
        let mut rung = Rung::new();
        let mut rings = Vec::new();
        // The train 11 minutes from the first station and 9 from the second, which it
        // reaches first, then a minute closer each minute: within reach of the second
        // (6 to 8 minutes) at 8, a minute on, and of the first (3 to 5) at 5, six
        // minutes on, when it has rung already.
        for step in 0..8 {
            let when = at(step * 60);
            let first = [train("100000_2..N", when, (11 - step) * 60 + 10)];
            let second = [Arrival {
                platform: "120".to_owned(),
                ..train("100000_2..N", when, (9 - step) * 60 + 10)
            }];
            let stations = [
                Watched {
                    station: "first",
                    arrivals: &first,
                    walk: walks[0],
                },
                Watched {
                    station: "second",
                    arrivals: &second,
                    walk: walks[1],
                },
            ];
            let (ringing, next) = should_ring(&stations, 2, when, rung);
            rings.push(
                ringing
                    .iter()
                    .map(|arrival| arrival.platform.clone())
                    .collect::<Vec<_>>(),
            );
            rung = next;
        }
        let none = Vec::<String>::new;
        assert_eq!(
            rings,
            [
                none(),
                vec!["120".to_owned()],
                none(),
                none(),
                none(),
                none(),
                none(),
                none(),
            ]
        );

        // Within reach of both at once: it rings for the first station, once.
        let first = [train("200000_2..N", now(), 4 * 60)];
        let second = [Arrival {
            platform: "120".to_owned(),
            ..train("200000_2..N", now(), 7 * 60)
        }];
        let stations = [
            Watched {
                station: "first",
                arrivals: &first,
                walk: walks[0],
            },
            Watched {
                station: "second",
                arrivals: &second,
                walk: walks[1],
            },
        ];
        let (ringing, _) = should_ring(&stations, 2, now(), Rung::new());
        assert_eq!(ringing.len(), 1);
        assert_eq!(ringing[0].platform, "227");

        // A train out of reach at the first station, below its walking time, and in
        // reach at the second, rings for the second.
        let first = [train("300000_2..N", now(), 2 * 60)];
        let second = [Arrival {
            platform: "120".to_owned(),
            ..train("300000_2..N", now(), 6 * 60)
        }];
        let stations = [
            Watched {
                station: "first",
                arrivals: &first,
                walk: walks[0],
            },
            Watched {
                station: "second",
                arrivals: &second,
                walk: walks[1],
            },
        ];
        let (ringing, _) = should_ring(&stations, 2, now(), Rung::new());
        assert_eq!(ringing.len(), 1);
        assert_eq!(ringing[0].platform, "120");
    }

    /// Where the bell stands at one station with `walk`, at `bell` minutes, at `when`,
    /// after `rung`.
    fn status_at<'a>(
        arrivals: &'a [Arrival],
        walk: Option<u32>,
        bell: u32,
        when: Timestamp,
        rung: &Rung,
    ) -> Status<'a> {
        let stations = [Watched {
            station: "Bedford Av",
            arrivals,
            walk,
        }];
        status(&stations, bell, when, rung)
    }

    /// Before it rings, the status counts down to the train that will ring first, in
    /// minutes from those the board shows down to the reach, skipping likely ghosts,
    /// trains without a trip ID and trains that can't be reached in time; with none, the
    /// bell is set, counting the walking time if there's one.
    #[test]
    fn status_before_ringing() {
        let ghost = Arrival {
            likely_ghost: true,
            ..train("100000_2..N", now(), 6 * 60 + 10)
        };
        let anonymous = Arrival {
            trip_id: None,
            ..train("x", now(), 7 * 60 + 10)
        };
        let late = train("101000_2..N", now(), 60);
        let next = train("102000_2..N", now(), 9 * 60 + 10);
        let after = train("103000_2..N", now(), 12 * 60 + 10);
        let trains = [late.clone(), ghost, anonymous, next, after];
        // With 2 minutes' walk and --bell 3, the reach is 5: the train 9 minutes away
        // rings in 4. The one a minute away can't be reached.
        assert_eq!(
            status_at(&trains, Some(2), 3, now(), &Rung::new()),
            Status::Countdown {
                minutes: 4,
                train: Named {
                    arrival: &trains[3],
                    station: None,
                },
            }
        );
        for (walk, walking) in [
            (None, Walking::None),
            (Some(0), Walking::None),
            (Some(6), Walking::Same(6)),
        ] {
            assert_eq!(
                status_at(std::slice::from_ref(&late), walk, 5, now(), &Rung::new()),
                Status::Set {
                    minutes: 5,
                    walking,
                },
                "{walk:?}"
            );
        }
        assert_eq!(
            status_at(&[], None, 5, now(), &Rung::new()),
            Status::Set {
                minutes: 5,
                walking: Walking::None,
            }
        );
    }

    /// After it rings, the status is about that train: rung just now, then minutes ago,
    /// while it's still coming, under its trip ID or, renamed, its base ID; then gone,
    /// once its time has passed or it's left the board, with the countdown to the next
    /// bell if a train will ring it. A later ring takes over.
    #[test]
    fn status_after_ringing() {
        let first = |when: Timestamp, seconds: i64| train("105400_2..N14R", when, seconds);
        let second = |when: Timestamp, seconds: i64| train("106000_2..N", when, seconds);
        let trains = [first(now(), 4 * 60 + 10), second(now(), 12 * 60 + 10)];
        let (ids, rung) = ring(&trains, None, 5, now(), &Rung::new());
        assert_eq!(ids, ["105400_2..N14R"]);
        let status = status_at(&trains, None, 5, now(), &rung);
        assert_eq!(
            status,
            Status::Rang {
                ago: 0,
                due: 4,
                train: Named {
                    arrival: &trains[0],
                    station: None,
                },
            }
        );

        // Two and a half minutes on, renamed.
        let later = at(150);
        let renamed = [train("105400_2..N", later, 100), second(later, 9 * 60 + 40)];
        let (ids, rung) = ring(&renamed, None, 5, later, &rung);
        assert_eq!(ids, [""; 0]);
        assert!(matches!(
            status_at(&renamed, None, 5, later, &rung),
            Status::Rang { ago: 2, due: 1, train } if train.arrival == &renamed[0]
        ));

        // Ten seconds past its time, the board still shows it, as now: still coming.
        let gone = at(300);
        let now_due = [train("105400_2..N", gone, -10), second(gone, 7 * 60 + 10)];
        let (_, rung) = ring(&now_due, None, 5, gone, &rung);
        assert!(matches!(
            status_at(&now_due, None, 5, gone, &rung),
            Status::Rang { ago: 5, due: 0, train } if train.arrival == &now_due[0]
        ));
        // Exactly GRACE past it, still shown, still coming.
        let edge = [train("105400_2..N", gone, -30), second(gone, 7 * 60 + 10)];
        let (_, rung) = ring(&edge, None, 5, gone, &rung);
        assert!(matches!(
            status_at(&edge, None, 5, gone, &rung),
            Status::Rang { due: 0, train, .. } if train.arrival == &edge[0]
        ));
        // Past that, gone, though still listed, with the next bell 2 minutes off.
        let passed = [train("105400_2..N", gone, -31), second(gone, 7 * 60 + 10)];
        let (_, rung) = ring(&passed, None, 5, gone, &rung);
        assert_eq!(
            status_at(&passed, None, 5, gone, &rung),
            Status::Left {
                ago: 5,
                several: false,
                next: Some(2),
            }
        );
        // Off the board, with no train to ring next.
        assert_eq!(
            status_at(&[], None, 5, gone, &rung),
            Status::Left {
                ago: 5,
                several: false,
                next: None
            }
        );
        // The next train rings: the status is about it.
        let next = at(420);
        let coming = [second(next, 5 * 60 + 10)];
        let (ids, rung) = ring(&coming, None, 5, next, &rung);
        assert_eq!(ids, ["106000_2..N"]);
        assert!(matches!(
            status_at(&coming, None, 5, next, &rung),
            Status::Rang { ago: 0, due: 5, train } if train.arrival == &coming[0]
        ));
        // A clock that goes back, as in a test, says just now rather than less.
        assert!(matches!(
            status_at(&coming, None, 5, at(400), &rung),
            Status::Rang { ago: 0, .. }
        ));
    }

    /// Several trains ringing on the same refresh are all kept: the status names the
    /// soonest still coming, and says they've left only when none is.
    #[test]
    fn several_trains_ring_at_once() {
        let first = |when: Timestamp, seconds: i64| train("100000_2..N", when, seconds);
        let second = |when: Timestamp, seconds: i64| train("101000_2..N", when, seconds);
        let both = [first(now(), 2 * 60 + 10), second(now(), 4 * 60 + 10)];
        let (ids, rung) = ring(&both, None, 5, now(), &Rung::new());
        assert_eq!(ids, ["100000_2..N", "101000_2..N"]);
        assert!(matches!(
            status_at(&both, None, 5, now(), &rung),
            Status::Rang { ago: 0, due: 2, train } if train.arrival == &both[0]
        ));
        // Three minutes on, the first has gone; the second, which rang with it, is due.
        let later = at(180);
        let one = [second(later, 70)];
        let (ids, rung) = ring(&one, None, 5, later, &rung);
        assert_eq!(ids, [""; 0]);
        assert!(matches!(
            status_at(&one, None, 5, later, &rung),
            Status::Rang { ago: 3, due: 1, train } if train.arrival == &one[0]
        ));
        // Listed in the other order, the soonest is still the one named.
        let reversed = [second(now(), 4 * 60 + 10), first(now(), 2 * 60 + 10)];
        let (_, rung) = ring(&reversed, None, 5, now(), &Rung::new());
        assert!(matches!(
            status_at(&reversed, None, 5, now(), &rung),
            Status::Rang { due: 2, train, .. } if train.arrival == &reversed[1]
        ));
        // Both gone: left.
        let (_, rung) = ring(&[], None, 5, at(400), &rung);
        assert_eq!(
            status_at(&[], None, 5, at(400), &rung),
            Status::Left {
                ago: 6,
                several: true,
                next: None
            }
        );
    }

    /// On a board of several stations, the status names the station, and the train it
    /// rang for is looked for at the station it rang at; the walking time it's set with
    /// is each station's when they differ.
    #[test]
    fn status_for_several_stations() {
        let here = [train("100000_2..N", now(), 9 * 60 + 10)];
        let there = [Arrival {
            platform: "120".to_owned(),
            ..train("100000_2..N", now(), 4 * 60 + 10)
        }];
        let stations = |walks: [Option<u32>; 2]| {
            [
                Watched {
                    station: "Here",
                    arrivals: &here,
                    walk: walks[0],
                },
                Watched {
                    station: "There",
                    arrivals: &there,
                    walk: walks[1],
                },
            ]
        };
        let watched = stations([None, Some(6)]);
        // Here, it's 9 minutes from a reach of 3; there, 4 from a reach of 9.
        assert_eq!(
            status(&watched, 3, now(), &Rung::new()),
            Status::Countdown {
                minutes: 6,
                train: Named {
                    arrival: &here[0],
                    station: Some("Here"),
                },
            }
        );
        let watched = stations([Some(2), Some(1)]);
        let (ringing, rung) = should_ring(&watched, 3, now(), Rung::new());
        assert_eq!(ringing, [&there[0]]);
        assert_eq!(
            status(&watched, 3, now(), &rung),
            Status::Rang {
                ago: 0,
                due: 4,
                train: Named {
                    arrival: &there[0],
                    station: Some("There"),
                },
            }
        );
        for (walks, walking) in [
            ([Some(6), Some(6)], Walking::Same(6)),
            ([Some(6), Some(2)], Walking::Several),
            (
                [None, Some(2)],
                Walking::One {
                    minutes: 2,
                    station: "There",
                },
            ),
            ([None, Some(0)], Walking::None),
        ] {
            let watched = [
                Watched {
                    station: "Here",
                    arrivals: &[],
                    walk: walks[0],
                },
                Watched {
                    station: "There",
                    arrivals: &[],
                    walk: walks[1],
                },
            ];
            assert_eq!(
                status(&watched, 3, now(), &Rung::new()),
                Status::Set {
                    minutes: 3,
                    walking,
                },
                "{walks:?}"
            );
        }
    }

    /// A train that rang at the first of several stations, gone from it five minutes
    /// on and 7 minutes from the second, is the train that left: it doesn't count down
    /// to a next bell there, as it won't ring again.
    #[test]
    fn rung_trains_dont_count_down() {
        let there = [Arrival {
            platform: "120".to_owned(),
            ..train("100000_2..N", now(), 9 * 60 + 10)
        }];
        let gone: [Arrival; 0] = [];
        let later = at(300);
        let still_there = [Arrival {
            platform: "120".to_owned(),
            ..train("100000_2..N", later, 7 * 60 + 10)
        }];
        let watched = [
            Watched {
                station: "Here",
                arrivals: &gone,
                walk: None,
            },
            Watched {
                station: "There",
                arrivals: &still_there,
                walk: None,
            },
        ];
        let near = [train("100000_2..N", now(), 2 * 60 + 10)];
        let (ringing, rung) = should_ring(
            &[
                Watched {
                    station: "Here",
                    arrivals: &near,
                    walk: None,
                },
                Watched {
                    station: "There",
                    arrivals: &there,
                    walk: None,
                },
            ],
            3,
            now(),
            Rung::new(),
        );
        assert_eq!(ringing, [&near[0]]);
        let (_, rung) = should_ring(&watched, 3, later, rung);
        assert_eq!(
            status(&watched, 3, later, &rung),
            Status::Left {
                ago: 5,
                several: false,
                next: None
            }
        );
    }

    /// The status line names a train by its route, "express" for an express, where
    /// it's going if that's known, and its station on a board of several.
    #[test]
    fn trains_named() {
        let local = train("100000_2..N", now(), 60);
        let name = |arrival: &Arrival, station| Named { arrival, station }.describe();
        assert_eq!(name(&local, None), "the 2 to Wakefield-241 St");
        assert_eq!(
            name(&local, Some("14 St-Union Sq")),
            "the 2 to Wakefield-241 St at 14 St-Union Sq"
        );
        let express = Arrival {
            route: "6".to_owned(),
            express: true,
            headsign: "Pelham Bay Park",
            ..local.clone()
        };
        assert_eq!(name(&express, None), "the 6 express to Pelham Bay Park");
        let unknown = Arrival {
            route: UNKNOWN_ROUTE.to_owned(),
            headsign: headsigns::UNKNOWN,
            ..local
        };
        assert_eq!(name(&unknown, None), "the train");
    }
}
