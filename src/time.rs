//! New York time, for every clock time the tool shows.
//!
//! The subway runs on New York time, so the board shows New York time wherever the
//! user's computer is set (TIME-1): "updated 11:23:55", "from 9:05 PM", "from Sat
//! 9:05 PM". Arithmetic, such as minutes until a train, uses absolute instants
//! ([`Timestamp`]), so daylight-saving changes can't skew it; the time zone matters only
//! when a time is shown or compared by calendar day.
//!
//! The time zone database is compiled into the binary rather than read from the
//! system, so this works the same on Windows and in minimal containers, which often
//! have no `/usr/share/zoneinfo`.

use std::sync::LazyLock;

pub use jiff::Timestamp;
use jiff::tz::TimeZone;

/// The IANA name of New York's time zone.
const NEW_YORK_NAME: &str = "America/New_York";

/// New York's time zone, from the bundled database.
static NEW_YORK: LazyLock<TimeZone> = LazyLock::new(|| {
    jiff::tz::db()
        .get(NEW_YORK_NAME)
        .expect("the bundled time zone database has America/New_York")
});

/// New York's time zone (TIME-1).
#[must_use]
pub fn new_york() -> &'static TimeZone {
    &NEW_YORK
}

/// The New York clock time, as `HH:MM:SS` on a 24-hour clock: when the board was last
/// updated.
///
/// ```
/// use subway::time::{clock, Timestamp};
///
/// let now = Timestamp::from_second(1_794_673_435).unwrap(); // 2026-11-14 16:23:55 UTC
/// assert_eq!(clock(now), "11:23:55");
/// ```
#[must_use]
pub fn clock(time: Timestamp) -> String {
    time.to_zoned_datetime(new_york().clone())
        .strftime("%H:%M:%S")
        .to_string()
}

/// The New York time of day, as `h:MM AM` on a 12-hour clock: when an alert starts
/// later today.
///
/// ```
/// use subway::time::{time_of_day, Timestamp};
///
/// let start = Timestamp::from_second(1_794_603_600).unwrap(); // 2026-11-13 21:00 UTC
/// assert_eq!(time_of_day(start), "4:00 PM");
/// ```
#[must_use]
pub fn time_of_day(time: Timestamp) -> String {
    time.to_zoned_datetime(new_york().clone())
        .strftime("%-I:%M %p")
        .to_string()
}

/// The New York weekday and time of day, as `Sat 9:05 PM`: when an alert starts on
/// another day.
///
/// ```
/// use subway::time::{weekday_time, Timestamp};
///
/// let start = Timestamp::from_second(1_794_603_600).unwrap(); // 2026-11-13 21:00 UTC
/// assert_eq!(weekday_time(start), "Fri 4:00 PM");
/// ```
#[must_use]
pub fn weekday_time(time: Timestamp) -> String {
    time.to_zoned_datetime(new_york().clone())
        .strftime("%a %-I:%M %p")
        .to_string()
}

/// The New York date and time as RFC 3339, to the second, with New York's offset at
/// that time: `2026-11-14T11:23:55-05:00`, for JSON output. A fraction of a second is
/// dropped, as [`clock`] drops it.
///
/// ```
/// use subway::time::{rfc3339, Timestamp};
///
/// let now = Timestamp::from_second(1_794_673_435).unwrap(); // 2026-11-14 16:23:55 UTC
/// assert_eq!(rfc3339(now), "2026-11-14T11:23:55-05:00");
/// ```
#[must_use]
pub fn rfc3339(time: Timestamp) -> String {
    time.to_zoned_datetime(new_york().clone())
        .strftime("%Y-%m-%dT%H:%M:%S%:z")
        .to_string()
}

/// The New York date, as `Sat Nov 14`: the heading of a day's alerts in the list of
/// alerts coming up.
///
/// ```
/// use subway::time::{day, Timestamp};
///
/// let late = Timestamp::from_second(1_794_632_340).unwrap(); // 2026-11-14 04:59 UTC
/// assert_eq!(day(late), "Fri Nov 13");
/// ```
#[must_use]
pub fn day(time: Timestamp) -> String {
    time.to_zoned_datetime(new_york().clone())
        .strftime("%a %b %-d")
        .to_string()
}

/// The same New York clock time `days` days after `time`: the end of the list of
/// alerts coming up. Days are calendar days, so across a change to or from daylight
/// saving time, one of them is 23 or 25 hours long. A clock time the change skips
/// moves forward by the change's length, as `jiff` does by default. Saturates at
/// [`Timestamp::MAX`].
///
/// ```
/// use subway::time::{days_later, Timestamp};
///
/// let now = Timestamp::from_second(1_794_673_435).unwrap(); // 2026-11-14 16:23:55 UTC
/// assert_eq!(days_later(now, 7).as_second(), 1_794_673_435 + 7 * 24 * 3600);
/// ```
#[must_use]
pub fn days_later(time: Timestamp, days: u32) -> Timestamp {
    time.to_zoned_datetime(new_york().clone())
        .checked_add(jiff::Span::new().days(i64::from(days)))
        .map_or(Timestamp::MAX, |later| later.timestamp())
}

/// Whether two instants fall on the same calendar day in New York.
#[must_use]
pub fn same_day(a: Timestamp, b: Timestamp) -> bool {
    a.to_zoned_datetime(new_york().clone()).date() == b.to_zoned_datetime(new_york().clone()).date()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An instant from Unix seconds.
    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_second(seconds).unwrap()
    }

    /// TIME-1: around the spring change (2026-03-08), clocks jump from 1:59:59 EST to
    /// 3:00 EDT. Expected strings are New York clock times from the tz database.
    #[test]
    fn spring_forward() {
        assert_eq!(clock(at(1_772_953_199)), "01:59:59");
        assert_eq!(clock(at(1_772_953_200)), "03:00:00");
        assert_eq!(time_of_day(at(1_772_953_200)), "3:00 AM");
        assert_eq!(weekday_time(at(1_772_956_800)), "Sun 4:00 AM");
    }

    /// TIME-1: around the fall change (2026-11-01), 1:30 AM happens twice, first in
    /// EDT, then an hour later in EST. Expected strings are New York clock times from
    /// the tz database.
    #[test]
    fn fall_back() {
        let (first, second) = (at(1_793_511_000), at(1_793_514_600));
        assert_eq!(second.as_second() - first.as_second(), 3600);
        assert_eq!(clock(first), "01:30:00");
        assert_eq!(clock(second), "01:30:00");
        assert_eq!(time_of_day(second), "1:30 AM");
        assert_eq!(clock(at(1_793_516_400)), "02:00:00");
    }

    /// TIME-1: RFC 3339 times carry the offset New York has at that time, before and
    /// after each change, and drop fractions of a second.
    #[test]
    fn rfc3339_offsets() {
        assert_eq!(rfc3339(at(1_772_953_199)), "2026-03-08T01:59:59-05:00");
        assert_eq!(rfc3339(at(1_772_953_200)), "2026-03-08T03:00:00-04:00");
        assert_eq!(rfc3339(at(1_793_511_000)), "2026-11-01T01:30:00-04:00");
        assert_eq!(rfc3339(at(1_793_514_600)), "2026-11-01T01:30:00-05:00");
        let later = at(1_794_673_435) + jiff::SignedDuration::from_millis(999);
        assert_eq!(rfc3339(later), "2026-11-14T11:23:55-05:00");
    }

    /// TIME-1: 12-hour times have no leading zero, and midnight is 12 AM.
    #[test]
    fn twelve_hour_clock() {
        assert_eq!(time_of_day(at(1_794_632_400)), "12:00 AM");
        assert_eq!(weekday_time(at(1_794_632_400)), "Sat 12:00 AM");
        assert_eq!(time_of_day(at(1_794_673_435)), "11:23 AM");
        assert_eq!(weekday_time(at(1_794_603_600)), "Fri 4:00 PM");
    }

    /// TIME-1: calendar days are New York's: 11:59 PM on Friday in New York is already
    /// Saturday in UTC, and still the same day as Friday afternoon.
    #[test]
    fn same_day_in_new_york() {
        let friday_afternoon = at(1_794_603_600); // Fri 4:00 PM EST, 21:00 UTC
        let friday_late = at(1_794_632_340); // Fri 11:59 PM EST, Sat 04:59 UTC
        let saturday_midnight = at(1_794_632_400); // Sat 12:00 AM EST
        assert!(same_day(friday_afternoon, friday_late));
        assert!(!same_day(friday_late, saturday_midnight));
    }

    /// TIME-1: a day's heading is New York's date, and the day after the evening
    /// before a change of clocks is still the next day.
    #[test]
    fn day_headings() {
        assert_eq!(day(at(1_794_603_600)), "Fri Nov 13");
        assert_eq!(day(at(1_794_632_400)), "Sat Nov 14");
        assert_eq!(day(at(1_772_953_200)), "Sun Mar 8");
        assert_eq!(day(at(1_793_514_600)), "Sun Nov 1");
    }

    /// TIME-1: days later keeps New York's clock time, so the day of a change of clocks
    /// is 23 or 25 hours long; a time the spring change skips moves forward an hour,
    /// and a far-off time saturates.
    #[test]
    fn days_later_keeps_clock_time() {
        let hours = |a: Timestamp, b: Timestamp| (b.as_second() - a.as_second()) / 3600;
        // Sat 2026-03-07 12:00 PM EST, then Sun 12:00 PM EDT.
        let before_spring = at(1_772_902_800);
        assert_eq!(hours(before_spring, days_later(before_spring, 1)), 23);
        assert_eq!(clock(days_later(before_spring, 1)), "12:00:00");
        // Sat 2026-10-31 12:00 PM EDT, then Sun 12:00 PM EST.
        let before_fall = at(1_793_462_400);
        assert_eq!(hours(before_fall, days_later(before_fall, 1)), 25);
        assert_eq!(clock(days_later(before_fall, 1)), "12:00:00");
        // Sat 2026-03-07 2:30 AM EST: there's no 2:30 AM on Sunday.
        let skipped = at(1_772_868_600);
        assert_eq!(clock(days_later(skipped, 1)), "03:30:00");
        assert_eq!(days_later(at(1_794_673_435), 0), at(1_794_673_435));
        assert_eq!(days_later(Timestamp::MAX, 1), Timestamp::MAX);
    }

    /// TIME-1: the zone comes from the bundled database, not the system's.
    #[test]
    fn bundled_zone() {
        assert_eq!(new_york().iana_name(), Some("America/New_York"));
    }
}
