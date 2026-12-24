//! Service alerts: delays, planned work and station notices from the MTA.
//!
//! # The feed
//!
//! The MTA publishes subway alerts as GTFS-realtime with its own extensions, which
//! carry the alert's type ("Delays", "Planned - Stops Skipped") and a human-readable
//! "when" for planned work. Those extensions aren't in the standard protobuf
//! definitions, so the JSON flavor of the feed is read instead ([`URL`], [`parse`]).
//!
//! Each [`Alert`] applies to one or more [scopes](Scope): a route, a stop, a direction,
//! or a combination, such as "the 6 at 86 St, downtown".
//!
//! # Kinds
//!
//! The type sorts alerts into three classes ([`Alert::urgent`],
//! [`Alert::affects_service`]):
//!
//! - **Urgent:** something is wrong right now: delays, suspensions, missing data.
//! - **Planned and informational:** planned work, reduced or extra service, station
//!   notices, boarding changes. Worth knowing, not alarming.
//! - **Not about service:** station notices, boarding changes and extra service don't
//!   change which trains a rider can catch.
//!
//! # When an alert shows
//!
//! An alert has active periods. It shows while one of them is under way, and also a
//! little before one starts, if the MTA asks for that lead time; planned weekend work,
//! say, can be announced on Friday afternoon ([`Alert::visible`]).
//!
//! # Groups
//!
//! For a station, [`relevant`] sorts the alerts on the lines a rider is looking at into
//! three groups ([`Relevant`]):
//!
//! - **here:** the alert names one of the station's stops;
//! - **line:** it covers a whole route, with no particular stop;
//! - **elsewhere:** it names other stops on those routes, such as planned work further
//!   down the line.
//!
//! When an alert here changes service and is under way, the board marks the affected
//! direction's heading with ⚠ ([`Relevant::flagged_directions`]), so a rider sees at a
//! glance that something is off for their train. A stair closure doesn't flag anything;
//! skipped stops do.
//!
//! For one train along its trip, [`relevant_to_train`] sorts them the same way, with the
//! stops still ahead of it as the station's, and with the service changes that make it
//! pass stops by, which name only stops it doesn't make.
//!
//! The system-wide view lists only what's urgent and happening now ([`disruptions`]).
//!
//! # Coming up
//!
//! For planning ahead, [`upcoming`] lists the alerts that start within the next days
//! but aren't under way yet, each at its next start ([`Alert::next_start`]), for the
//! whole system or for what [`relevant`] would group, in order of that start.
//!
//! # Untrusted text
//!
//! The feed's text ends up on the rider's terminal, and a compromised endpoint could
//! send anything, so [`parse`] doesn't trust it:
//!
//! - Control characters, bidi controls and invisible characters are removed from
//!   every piece of text ([`strip_controls`]), so an alert can't send the terminal
//!   escape sequences, nor look the same as another while differing.
//! - Route IDs must look like routes ([`feed_route`]); a scope whose route ID doesn't
//!   is dropped.
//! - Text is cut to [`MAX_HEADER_CHARS`], [`MAX_DESCRIPTION_CHARS`], [`MAX_WHEN_CHARS`]
//!   and [`MAX_KIND_CHARS`], ending in `…` if anything was cut. Each is about ten
//!   times the longest seen in real alerts, so only a feed gone wrong reaches them.
//! - Only the first [`MAX_SCOPES`] scopes of an alert are read, about a hundred times
//!   as many as a real alert has.
//!
//! # Refreshing
//!
//! Alerts change slowly. In watch mode the board refreshes every half minute or so,
//! but [`AlertCache`] refetches alerts at most every [`REFRESH_EVERY`], and keeps the
//! last good copy when a fetch fails.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use jiff::{SignedDuration, Timestamp};

use crate::arrivals::{Arrival, feed_route, line_route};
use crate::direction::Direction;
use crate::feeds::{self, FetchError};

/// The JSON flavor of the MTA's subway alerts feed (ALR-1). No API key is needed.
pub const URL: &str =
    "https://api-endpoint.mta.info/Dataservice/mtagtfsfeeds/camsys%2Fsubway-alerts.json";

/// One thing an alert applies to: a route, a stop, a direction, or a combination
/// (ALR-2). `None` means "any".
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Scope {
    /// The route, as riders name it ([`route_name`](crate::arrivals::route_name)): `6`,
    /// not `6X`. From the feed, only names of 1 to 4 ASCII letters and digits
    /// ([`feed_route`]).
    pub route: Option<String>,
    /// The stop ID of a platform, such as `626`.
    pub stop_id: Option<String>,
    /// The railroad direction.
    pub direction: Option<Direction>,
}

/// A time span when an alert applies (ALR-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Period {
    /// When it starts: [`Timestamp::MIN`] if the feed gives no start.
    pub start: Timestamp,
    /// When it ends, or `None` if it's open-ended.
    pub end: Option<Timestamp>,
}

/// A service alert (ALR-2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    /// The feed's ID for the alert.
    pub id: String,
    /// The MTA's alert type, such as "Delays" or "Planned - Stops Skipped".
    pub kind: String,
    /// The one-line summary.
    pub header: String,
    /// The details, as paragraphs separated by `\n`; often empty.
    pub description: String,
    /// When it applies, in words, such as "Weekends, 9:45 PM Fri to 5 AM Mon"; mostly
    /// for planned work, and often empty.
    pub when: String,
    /// When it applies. No periods means always.
    pub periods: Vec<Period>,
    /// How long before a period starts the MTA suggests showing the alert.
    pub lead: SignedDuration,
    /// What it applies to, without duplicates, in feed order.
    pub scopes: Vec<Scope>,
}

/// The longest kind label ([`Alert::label`]), in characters: the width of the label
/// column in alert lists.
pub const LABEL_WIDTH: usize = 9;

/// The longest header [`parse`] keeps, in characters (ALR-2); the longest in a day of
/// real alerts was 151.
pub const MAX_HEADER_CHARS: usize = 1_500;

/// The longest description [`parse`] keeps, in characters (ALR-2); the longest in a day
/// of real alerts was 1,323.
pub const MAX_DESCRIPTION_CHARS: usize = 15_000;

/// The longest "when" [`parse`] keeps, in characters (ALR-2); the longest in a day of
/// real alerts was 97.
pub const MAX_WHEN_CHARS: usize = 1_000;

/// The longest kind [`parse`] keeps, in characters (ALR-2); the longest in a day of
/// real alerts was 26.
pub const MAX_KIND_CHARS: usize = 250;

/// How many of an alert's `informed_entity` entries [`parse`] reads, each giving a
/// [`Scope`] (ALR-2); the rest are ignored. The most in a day of real alerts was 22.
pub const MAX_SCOPES: usize = 2_000;

/// `text` cut to at most `max` characters, the last of them `…`, if it's longer;
/// otherwise `text` as it is. `max` is at least 1.
fn cap(mut text: String, max: usize) -> String {
    if text.char_indices().nth(max).is_some() {
        let keep = text.char_indices().nth(max - 1).map_or(0, |(end, _)| end);
        text.truncate(keep);
        text.truncate(text.trim_end().len());
        text.push('…');
    }
    text
}

/// Kinds that are informational rather than "something is wrong", even though they
/// aren't planned work (ALR-3).
const INFO_KINDS: [&str; 4] = [
    "Station Notice",
    "Boarding Change",
    "Extra Service",
    "Reduced Service",
];

/// Kinds that don't change which trains a rider can catch (ALR-3), so they never flag
/// a direction with ⚠.
const NON_SERVICE_KINDS: [&str; 3] = ["Station Notice", "Boarding Change", "Extra Service"];

/// Short labels for kinds whose names don't fit the label column (ALR-3).
const SHORT_LABELS: [(&str, &str); 11] = [
    ("Delays", "Delays"),
    ("Expect Delays", "Delays"),
    ("Information Outage", "No data"),
    ("Station Notice", "Notice"),
    ("Boarding Change", "Boarding"),
    ("Reduced Service", "Reduced"),
    ("Extra Service", "Extra"),
    ("Suspended", "Suspended"),
    ("Part Suspended", "Suspended"),
    ("Stops Skipped", "Skipped"),
    ("Special Schedule", "Schedule"),
];

/// As many whole words of `text` as fit in `width` characters, or if not even the
/// first word fits, its first `width` characters (ALR-3).
fn whole_words(text: &str, width: usize) -> &str {
    // Where the first character that doesn't fit starts, if any.
    let Some((cut, _)) = text.char_indices().nth(width) else {
        return text;
    };
    let fits = &text[..cut];
    let words = if text[cut..].starts_with(char::is_whitespace) {
        fits
    } else {
        // Drop the word that was cut.
        fits.rfind(char::is_whitespace)
            .map_or("", |end| &fits[..end])
    };
    match words.trim_end() {
        "" => fits,
        words => words,
    }
}

impl Alert {
    /// Whether something is wrong right now, as opposed to planned work or information
    /// (ALR-3). Urgent alerts come first in every list.
    #[must_use]
    pub fn urgent(&self) -> bool {
        !self.kind.starts_with("Planned") && !INFO_KINDS.contains(&self.kind.as_str())
    }

    /// Whether the alert can change which trains a rider can catch (ALR-3). Station
    /// notices, boarding changes and extra service don't.
    #[must_use]
    pub fn affects_service(&self) -> bool {
        !NON_SERVICE_KINDS.contains(&self.kind.as_str())
    }

    /// A short label for the kind, at most [`LABEL_WIDTH`] characters (ALR-3): "Planned"
    /// for all planned work, "Delays", "No data", and so on. Any other kind that's too
    /// long keeps as many whole words as fit, so it's never cut mid-word, unless its
    /// first word alone is too long.
    ///
    /// ```
    /// # use subway::alerts::Alert;
    /// # let alert = |kind: &str| Alert {
    /// #     id: String::new(), kind: kind.to_owned(), header: String::new(),
    /// #     description: String::new(), when: String::new(), periods: Vec::new(),
    /// #     lead: jiff::SignedDuration::ZERO, scopes: Vec::new(),
    /// # };
    /// assert_eq!(alert("Planned - Stops Skipped").label(), "Planned");
    /// assert_eq!(alert("Information Outage").label(), "No data");
    /// assert_eq!(alert("Stops Skipped").label(), "Skipped");
    /// assert_eq!(alert("Station Reopening").label(), "Station");
    /// ```
    #[must_use]
    pub fn label(&self) -> &str {
        let label = if self.kind.starts_with("Planned") {
            "Planned"
        } else {
            SHORT_LABELS
                .iter()
                .find(|(kind, _)| *kind == self.kind)
                .map_or(self.kind.as_str(), |&(_, label)| label)
        };
        whole_words(label, LABEL_WIDTH)
    }

    /// The routes the alert names, without duplicates, in feed order.
    #[must_use]
    pub fn routes(&self) -> Vec<&str> {
        unique(self.scopes.iter().filter_map(|s| s.route.as_deref()))
    }

    /// Whether the alert applies at `now` (ALR-4): it has no periods, or `now` is within
    /// one of them, ends included.
    #[must_use]
    pub fn active(&self, now: Timestamp) -> bool {
        self.periods.is_empty()
            || self
                .periods
                .iter()
                .any(|p| p.start <= now && p.end.is_none_or(|end| now <= end))
    }

    /// When the alert starts, if it isn't under way at `now` but a period starts within
    /// its [lead time](Alert::lead) (ALR-4): the earliest such start.
    #[must_use]
    pub fn upcoming_start(&self, now: Timestamp) -> Option<Timestamp> {
        let horizon = now
            .checked_add(self.lead)
            .unwrap_or(if self.lead.is_negative() {
                Timestamp::MIN
            } else {
                Timestamp::MAX
            });
        self.periods
            .iter()
            .map(|p| p.start)
            .filter(|&start| now < start && start <= horizon)
            .min()
    }

    /// Whether to show the alert at `now` (ALR-4): it's [active](Alert::active), or
    /// [starts soon](Alert::upcoming_start).
    #[must_use]
    pub fn visible(&self, now: Timestamp) -> bool {
        self.active(now) || self.upcoming_start(now).is_some()
    }

    /// When the alert next starts, if it isn't under way at `now` and a period starts
    /// after `now` and at most at `until`: the earliest such start. Unlike
    /// [`upcoming_start`](Alert::upcoming_start), the lead time doesn't matter; an
    /// alert under way has none, even if another of its periods starts later.
    ///
    /// ```
    /// # use subway::alerts::{Alert, Period};
    /// # use subway::time::Timestamp;
    /// let at = |seconds| Timestamp::from_second(seconds).unwrap();
    /// # let alert = Alert {
    /// #     id: String::new(), kind: String::new(), header: String::new(),
    /// #     description: String::new(), when: String::new(), periods: Vec::new(),
    /// #     lead: jiff::SignedDuration::ZERO, scopes: Vec::new(),
    /// # };
    /// let weekends = Alert {
    ///     periods: vec![
    ///         Period { start: at(3_000), end: Some(at(4_000)) },
    ///         Period { start: at(2_000), end: Some(at(2_500)) },
    ///     ],
    ///     ..alert
    /// };
    /// assert_eq!(weekends.next_start(at(1_000), at(5_000)), Some(at(2_000)));
    /// assert_eq!(weekends.next_start(at(1_000), at(1_999)), None);
    /// assert_eq!(weekends.next_start(at(2_200), at(5_000)), None); // under way
    /// assert_eq!(weekends.next_start(at(2_600), at(5_000)), Some(at(3_000)));
    /// ```
    #[must_use]
    pub fn next_start(&self, now: Timestamp, until: Timestamp) -> Option<Timestamp> {
        if self.active(now) {
            return None;
        }
        self.periods
            .iter()
            .map(|p| p.start)
            .filter(|&start| now < start && start <= until)
            .min()
    }
}

/// Removes control characters and icon placeholders such as `[shuttle bus icon]`, and
/// collapses runs of whitespace, line breaks included, into single spaces (ALR-2).
///
/// The MTA's text marks routes as `[6]`, which is kept, and pictures as `[… icon]`,
/// which can't be shown in a terminal. Control characters could do worse than not
/// show: the feed is untrusted, and an escape sequence in it could retitle the
/// terminal, write to the clipboard or clear the screen ([`strip_controls`]).
///
/// ```
/// use subway::alerts::clean;
///
/// assert_eq!(clean("[shuttle bus icon] Free  shuttle\nbuses"), "Free shuttle buses");
/// assert_eq!(clean("Take the [4][5][6]"), "Take the [4][5][6]");
/// assert_eq!(clean("Delays\u{1b}[2J\tahead"), "Delays[2J ahead");
/// ```
#[must_use]
pub fn clean(text: &str) -> String {
    collapse(&strip_icons(&strip_controls(text)))
}

/// Like [`clean`], but keeps each non-empty line as a paragraph, separated by `\n`
/// (ALR-2). For descriptions.
///
/// ```
/// use subway::alerts::clean_paragraphs;
///
/// assert_eq!(
///     clean_paragraphs("Take the [shuttle bus icon] bus.\n\n  Then walk."),
///     "Take the bus.\nThen walk."
/// );
/// ```
#[must_use]
pub fn clean_paragraphs(text: &str) -> String {
    strip_icons(&strip_controls(text))
        .split('\n')
        .map(collapse)
        .filter(|paragraph| !paragraph.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Joins the words of `text` with single spaces.
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Removes the characters of `text` that could control the terminal rather than show
/// as text (ALR-2): every control character (C0, DEL and C1, including U+009B, the
/// one-character escape sequence introducer) and the bidirectional embedding, override
/// and isolate controls (U+202A to U+202E, U+2066 to U+2069), which can make text
/// display in another order than it reads. It also removes the invisible characters
/// [`is_invisible`] finds, which show nothing but let two texts that look the same
/// differ.
///
/// Line breaks become `\n` and tabs become spaces, so they still separate paragraphs
/// and words; so does U+001F, the unit separator, which Unicode classes as a segment
/// separator, as it does the tab.
/// Everything else listed is dropped, so what's left of an escape sequence (`]0;title`,
/// `[2J`) shows as harmless text.
///
/// ```
/// use subway::alerts::strip_controls;
///
/// assert_eq!(strip_controls("a\u{1b}]0;x\u{7}b\r\nc\td"), "a]0;xb\n\nc d");
/// assert_eq!(strip_controls("\u{9b}31m\u{202e}red"), "31mred");
/// assert_eq!(strip_controls("\u{feff}Del\u{200b}ays\u{200f}"), "Delays");
/// ```
#[must_use]
pub fn strip_controls(text: &str) -> String {
    text.chars()
        .filter_map(|c| match c {
            c if is_line_break(c) => Some('\n'),
            '\t' | '\u{1f}' => Some(' '),
            c if c.is_control() || is_bidi_control(c) || is_invisible(c) => None,
            c => Some(c),
        })
        .collect()
}

/// Whether `c` is a bidirectional embedding, override or isolate control: LRE, RLE,
/// PDF, LRO, RLO, LRI, RLI, FSI or PDI. `cargo xtask refresh-data` refuses station
/// data with one, as the feeds' text has them removed.
///
/// ```
/// use subway::alerts::is_bidi_control;
///
/// assert!(is_bidi_control('\u{202e}'));
/// assert!(!is_bidi_control('a'));
/// ```
#[must_use]
pub fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Whether `c` is an invisible formatting character: one of the bidi marks LRM, RLM
/// and ALM (U+200E, U+200F, U+061C); a zero-width character, the zero-width space,
/// non-joiner and joiner (U+200B to U+200D), the word joiner (U+2060) or the
/// zero-width no-break space, also known as the byte order mark (U+FEFF); one of the
/// invisible math operators, function application, invisible times, separator and
/// plus (U+2061 to U+2064); or the Mongolian vowel separator (U+180E), zero-width
/// since Unicode 6.3.
///
/// None of them shows, and a mark can't reorder text the way a bidi control can, but
/// they let two alerts that look the same differ, can confuse a terminal or a screen
/// reader, and have no place on a transit board. So they're removed from the feeds'
/// text wherever bidi controls are ([`strip_controls`]), the JSON escapes any left in
/// a string, and `cargo xtask refresh-data` refuses station data with one, as it does
/// a bidi control. Taking out the zero-width joiner splits an emoji sequence joined
/// with it, such as a family, into the emoji it's made of, which still show; other
/// emoji, accents and scripts are left alone. Text someone typed, such as a
/// favorite's name, isn't cleaned this way: the terminal output keeps its non-joiners
/// and joiners, which shape Persian and Indic words and join emoji
/// ([`Span`](crate::render::Span)).
///
/// Two kinds of invisible characters are left out on purpose. The tag characters
/// (U+E0020 to U+E007F) spell the flags of England, Scotland and Wales, which would
/// show as a plain black flag without them. The soft hyphen (U+00AD) shows as a hyphen
/// on many terminals, so taking it out could change what shows.
///
/// ```
/// use subway::alerts::is_invisible;
///
/// assert!(is_invisible('\u{200b}'));
/// assert!(is_invisible('\u{feff}'));
/// assert!(is_invisible('\u{2062}'));
/// assert!(!is_invisible('a'));
/// assert!(!is_invisible('\u{202e}'));
/// assert!(!is_invisible('\u{ad}'));
/// ```
#[must_use]
pub fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{2064}' | '\u{feff}'
    )
}

/// Whether `c` ends a line: the line feed and carriage return, the vertical tab and
/// form feed, the file, group and record separators, and Unicode's next line, line
/// separator and paragraph separator. Any of them separates paragraphs in an alert
/// ([`strip_controls`]). All but the last two are control characters; `cargo xtask
/// refresh-data` refuses station data with any of them, since a name or a label is
/// one line.
///
/// ```
/// use subway::alerts::is_line_break;
///
/// assert!(is_line_break('\n'));
/// assert!(is_line_break('\u{2028}'));
/// assert!(!is_line_break(' '));
/// ```
#[must_use]
pub fn is_line_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r'
            | '\u{0b}'
            | '\u{0c}'
            | '\u{1c}'
            | '\u{1d}'
            | '\u{1e}'
            | '\u{85}'
            | '\u{2028}'
            | '\u{2029}'
    )
}

/// Removes every `[…]` whose text ends with the word "icon", in any case.
///
/// The text inside the brackets runs to the first `]`, and "icon" must be a whole word:
/// `[accessibility icon]` and `[ICON]` go, `[lexicon]` stays.
fn strip_icons(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let Some(close) = rest[open..].find(']').map(|offset| open + offset) else {
            break;
        };
        kept.push_str(&rest[..open]);
        // Starting at a later `[` before `close` would give the same answer: the
        // placeholder's end, and the character before "icon", are the same.
        if !is_icon(&rest[open + 1..close]) {
            kept.push_str(&rest[open..=close]);
        }
        rest = &rest[close + 1..];
    }
    kept.push_str(rest);
    kept
}

/// Whether the text inside brackets ends with the whole word "icon".
fn is_icon(inside: &str) -> bool {
    let Some(start) = inside.len().checked_sub(4) else {
        return false;
    };
    inside.is_char_boundary(start)
        && inside[start..].eq_ignore_ascii_case("icon")
        && inside[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
}

/// Parses the alerts feed's JSON (ALR-2).
///
/// Parsing is forgiving: missing fields take defaults (kind "Alert", no periods, empty
/// text), and entities without an alert are skipped. The text is cleaned and cut to
/// length (see [Untrusted text](self#untrusted-text)).
///
/// # Errors
///
/// [`FetchError::BadData`] if the bytes aren't JSON in the feed's shape.
pub fn parse(json: &[u8]) -> Result<Vec<Alert>, FetchError> {
    let feed: raw::Feed = serde_json::from_slice(json).map_err(|_| FetchError::BadData)?;
    let mut alerts = Vec::new();
    for entity in feed.entity.unwrap_or_default() {
        // An empty alert object has nothing to show, so it counts as none.
        let Some(alert) = entity.alert.filter(|alert| !alert.is_empty()) else {
            continue;
        };
        let alert: raw::Alert = serde_json::from_value(serde_json::Value::Object(alert))
            .map_err(|_| FetchError::BadData)?;
        alerts.push(alert.into_alert(entity.id.unwrap_or_default()));
    }
    Ok(alerts)
}

/// Alerts sorted by how they relate to the station and lines on screen (ALR-5).
///
/// Each group is in display order: urgent first, then those under way before those
/// starting soon, then by kind and header.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Relevant<'a> {
    /// Alerts that name one of the station's stops.
    pub here: Vec<&'a Alert>,
    /// Alerts that cover a whole route the rider is looking at.
    pub line: Vec<&'a Alert>,
    /// Alerts about other stops on those routes.
    pub elsewhere: Vec<&'a Alert>,
    /// The directions with a service change at the station now, which the board marks
    /// with ⚠.
    pub flagged_directions: HashSet<Direction>,
}

impl<'a> Relevant<'a> {
    /// The alerts of several stations, `parts`, as one, as for a favorite's boards,
    /// which show them once (ALR-5): each alert once, in the first group it's in for
    /// any of the stations, [here](Relevant::here) before [line-wide](Relevant::line)
    /// before [elsewhere](Relevant::elsewhere), so an alert at one station is shown
    /// under the boards even if it's about other stops on another's lines. Each group
    /// is sorted for display at `now` again. Alerts are told apart by identity, so the
    /// parts must come from the same alerts. No direction is flagged: each board flags
    /// its own.
    #[must_use]
    pub fn merge(parts: &[Relevant<'a>], now: Timestamp) -> Relevant<'a> {
        let mut seen: HashSet<*const Alert> = HashSet::new();
        let mut group = |alerts: &mut dyn Iterator<Item = &&'a Alert>| {
            let mut group: Vec<&'a Alert> = alerts
                .copied()
                .filter(|&alert| seen.insert(std::ptr::from_ref(alert)))
                .collect();
            sort(&mut group, now);
            group
        };
        Relevant {
            here: group(&mut parts.iter().flat_map(|part| &part.here)),
            line: group(&mut parts.iter().flat_map(|part| &part.line)),
            elsewhere: group(&mut parts.iter().flat_map(|part| &part.elsewhere)),
            flagged_directions: HashSet::new(),
        }
    }

    /// The alerts for the board under the trains: those [here](Relevant::here) and
    /// [line-wide](Relevant::line), urgent ones first, otherwise in that order.
    #[must_use]
    pub fn board_alerts(&self) -> Vec<&'a Alert> {
        let both = || self.here.iter().chain(&self.line).copied();
        both()
            .filter(|a| a.urgent())
            .chain(both().filter(|a| !a.urgent()))
            .collect()
    }
}

/// Sorts alerts for display (ALR-5): urgent first, then those under way before those
/// starting soon, then by kind, then by header. The sort is stable.
fn sort(alerts: &mut [&Alert], now: Timestamp) {
    alerts.sort_by(|a, b| {
        (!a.urgent(), !a.active(now), &a.kind, &a.header).cmp(&(
            !b.urgent(),
            !b.active(now),
            &b.kind,
            &b.header,
        ))
    });
}

/// Sorts the alerts visible at `now` into groups for a station or for lines (ALR-5).
///
/// - `routes`: the routes the rider is looking at, as riders name them, in any case.
/// - `stop_ids`: the station's platforms, such as all of a complex's; empty when
///   looking at lines rather than a station.
/// - `direction`: only this direction, or `None` for both.
///
/// A scope matches when its route is unset or one of `routes`, and its direction is
/// unset or the one asked for. An alert goes to the first group that fits: **here** if
/// a matching scope names one of `stop_ids`; **line** if a matching scope names a route
/// and no stop; **elsewhere** if a matching scope names a route. Alerts that fit none
/// are left out.
///
/// An alert here that [affects service](Alert::affects_service) and is
/// [active](Alert::active) flags the directions of its matching scopes at the station,
/// or every direction asked for when a scope has none.
#[must_use]
pub fn relevant<'a>(
    alerts: impl IntoIterator<Item = &'a Alert>,
    now: Timestamp,
    routes: &[&str],
    stop_ids: &[&str],
    direction: Option<Direction>,
) -> Relevant<'a> {
    let interest = Interest::new(routes, stop_ids, direction);
    let mut result = Relevant::default();
    for alert in alerts {
        if !alert.visible(now) {
            continue;
        }
        match interest.fit(alert) {
            Some(Fit::Here(here)) => {
                result.here.push(alert);
                if alert.affects_service() && alert.active(now) {
                    for scope in here {
                        match scope.direction {
                            Some(d) => {
                                result.flagged_directions.insert(d);
                            }
                            None => result.flagged_directions.extend(interest.directions),
                        }
                    }
                }
            }
            Some(Fit::Line) => result.line.push(alert),
            Some(Fit::Elsewhere) => result.elsewhere.push(alert),
            None => {}
        }
    }
    for group in [&mut result.here, &mut result.line, &mut result.elsewhere] {
        sort(group, now);
    }
    result
}

/// Sorts the alerts visible at `now` into groups for one train: on `route`, as riders
/// name it, going `direction`, or `None` if its stops don't say, with the platforms
/// `ahead` of it, in the order it stops there, and those it has `passed`, as far as
/// they're known.
///
/// They're [`relevant`]'s groups for its route and direction at the stops ahead, but for
/// one thing: an alert that [affects service](Alert::affects_service) and is
/// [active](Alert::active) on that route in that direction, but names no stop ahead, is
/// **here** rather than **elsewhere** if it names a stop that the train doesn't make,
/// unless that's behind it. That's what the MTA says of trains running express or
/// rerouted, "Coney Island-bound F skips 4 Av-9 St and 15 St-Prospect Park": the realtime
/// feeds just leave the stops out of the train's list, so the alert is all there is to
/// tell a rider bound for one of them.
///
/// Of the stops an alert names, some may be on lines that the trip shows nothing of, as
/// those of the F's closure around York St are for an F in Queens. Such an alert is
/// behind the train if any of its stops is known to be, and none is known not to be.
///
/// No direction's flag means anything for one train, so none is set.
#[must_use]
pub fn relevant_to_train<'a>(
    alerts: impl IntoIterator<Item = &'a Alert>,
    now: Timestamp,
    route: &str,
    direction: Option<Direction>,
    ahead: &[&str],
    passed: &[&str],
) -> Relevant<'a> {
    let along = Along::new(ahead, passed);
    // Each platform once, however often an untrusted feed lists it: matching compares
    // every scope of the alerts with every platform.
    let ahead = unique(ahead.iter().copied());
    let routes = [route];
    let mut result = relevant(alerts, now, &routes, &ahead, direction);
    result.flagged_directions.clear();
    let interest = Interest::new(&routes, &ahead, direction);
    let passed_by = |alert: &&Alert| {
        if !(alert.affects_service() && alert.active(now)) {
            return false;
        }
        let stops: Vec<Option<bool>> = alert
            .scopes
            .iter()
            .filter(|scope| scope.route.is_some() && interest.matches(scope))
            .filter_map(|scope| scope.stop_id.as_deref())
            .map(|stop_id| along.is_behind(stop_id))
            .collect();
        stops.contains(&Some(false)) || (stops.contains(&None) && !stops.contains(&Some(true)))
    };
    let (here, elsewhere): (Vec<_>, Vec<_>) = result.elsewhere.into_iter().partition(passed_by);
    result.here.extend(here);
    result.elsewhere = elsewhere;
    sort(&mut result.here, now);
    result
}

/// What a train's stops tell about where other stops are along its trip.
struct Along<'a> {
    /// The platforms it has passed.
    passed: HashSet<&'a str>,
    /// For each line of which the train's stops show an order, by its letter or digit:
    /// whether the stops' numbers go up along the trip, and that of the last stop passed
    /// or, if none is known, the next one ahead.
    lines: HashMap<char, (bool, u32)>,
}

impl<'a> Along<'a> {
    /// What the platforms `ahead` of a train and those it has `passed`, each in the
    /// order it stops there, tell.
    fn new(ahead: &[&'a str], passed: &[&'a str]) -> Self {
        // For each line, the numbers of the stops passed, then of those ahead.
        let mut numbers: HashMap<char, (Vec<u32>, Vec<u32>)> = HashMap::new();
        for (line, number) in passed.iter().filter_map(|stop| line_and_number(stop)) {
            numbers.entry(line).or_default().0.push(number);
        }
        for (line, number) in ahead.iter().filter_map(|stop| line_and_number(stop)) {
            numbers.entry(line).or_default().1.push(number);
        }
        let lines = numbers.into_iter().filter_map(|(line, (passed, ahead))| {
            let limit = *passed.last().or(ahead.first())?;
            let trip = [passed, ahead].concat();
            let up = trip.is_sorted_by(|a, b| a < b);
            let shown = trip.len() > 1 && (up || trip.is_sorted_by(|a, b| a > b));
            shown.then_some((line, (up, limit)))
        });
        Along {
            passed: passed.iter().copied().collect(),
            lines: lines.collect(),
        }
    }

    /// Whether the platform `stop_id`, which isn't one of those ahead of the train, is
    /// behind it: one it has passed, or, since a stop it skipped was never on its list,
    /// and those it made before it was first seen may not be known, one that comes before
    /// them along the line. `None` if that can't be told.
    ///
    /// Stop IDs tell the order: a letter or digit for the line, then two digits that run
    /// along it, up or down. In a 24-hour recording of the feeds, the numbers of a trip's
    /// stops on one line ran one way in all but 13 of the 1.1 million lists of two or
    /// more. So the stop is behind the train if, the way those numbers run, it comes
    /// before the last one passed on its line, or if none is known, the next one ahead.
    /// Where the trip's stops don't show a way, with fewer than two on that line, or out
    /// of order, as when it makes one twice, it can't be told.
    fn is_behind(&self, stop_id: &str) -> Option<bool> {
        if self.passed.contains(stop_id) {
            return Some(true);
        }
        let (line, number) = line_and_number(stop_id)?;
        let &(up, limit) = self.lines.get(&line)?;
        Some(if up { number < limit } else { number > limit })
    }
}

/// The line and number of a platform's stop ID: `F` and 23 for `F23`.
fn line_and_number(stop_id: &str) -> Option<(char, u32)> {
    let mut chars = stop_id.chars();
    let line = chars.next()?;
    Some((line, chars.as_str().parse().ok()?))
}

/// What a rider is looking at, to match alerts' scopes against (ALR-5): the
/// arguments of [`relevant`].
struct Interest<'r> {
    /// The routes, as riders name them, in any case.
    routes: &'r [&'r str],
    /// The station's platforms; empty for lines alone.
    stop_ids: &'r [&'r str],
    /// The directions asked for: one, or both.
    directions: &'static [Direction],
}

/// Which of [`Relevant`]'s groups an alert fits first.
enum Fit<'a> {
    /// It names one of the station's stops, in these matching scopes.
    Here(Vec<&'a Scope>),
    /// It covers a whole route.
    Line,
    /// It names other stops on the routes.
    Elsewhere,
}

impl<'r> Interest<'r> {
    /// The interest in `routes` at `stop_ids`, in `direction`, or both directions if
    /// `None`.
    fn new(routes: &'r [&'r str], stop_ids: &'r [&'r str], direction: Option<Direction>) -> Self {
        let directions: &[Direction] = match direction {
            Some(Direction::North) => &[Direction::North],
            Some(Direction::South) => &[Direction::South],
            None => &[Direction::North, Direction::South],
        };
        Interest {
            routes,
            stop_ids,
            directions,
        }
    }

    /// Whether `scope` matches: its route is unset or one of the routes, and its
    /// direction is unset or one asked for.
    fn matches(&self, scope: &Scope) -> bool {
        scope
            .route
            .as_deref()
            .is_none_or(|route| self.routes.iter().any(|r| r.eq_ignore_ascii_case(route)))
            && scope.direction.is_none_or(|d| self.directions.contains(&d))
    }

    /// Whether `stop_id` is one of the station's platforms.
    fn is_here(&self, stop_id: &str) -> bool {
        self.stop_ids.iter().any(|&platform| {
            #[cfg(test)]
            COMPARED.with(|compared| compared.set(compared.get() + 1));
            platform == stop_id
        })
    }

    /// The first group `alert` fits, as [`relevant`] describes them, or `None` if it
    /// fits none.
    fn fit<'a>(&self, alert: &'a Alert) -> Option<Fit<'a>> {
        let scopes: Vec<&Scope> = alert.scopes.iter().filter(|s| self.matches(s)).collect();
        let here: Vec<&Scope> = scopes
            .iter()
            .copied()
            .filter(|s| s.stop_id.as_deref().is_some_and(|id| self.is_here(id)))
            .collect();
        if !here.is_empty() {
            Some(Fit::Here(here))
        } else if scopes
            .iter()
            .any(|s| s.stop_id.is_none() && s.route.is_some())
        {
            Some(Fit::Line)
        } else if scopes.iter().any(|s| s.route.is_some()) {
            Some(Fit::Elsewhere)
        } else {
            None
        }
    }
}

#[cfg(test)]
thread_local! {
    /// How many times [`Interest::is_here`] has compared two platforms on this thread,
    /// for the test that a train's alerts are matched against each of its stops once.
    static COMPARED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The routes of `lines`, as [`line_name`](crate::arrivals::line_name) gives them,
/// without duplicates, in their first places (ALR-5): the F for both `F` and `FX`.
/// Alerts don't tell a route's express from its local, so an express line's alerts
/// are its route's.
///
/// ```
/// use subway::alerts::line_routes;
///
/// let lines = ["FX".to_owned(), "F".to_owned(), "6X".to_owned()];
/// assert_eq!(line_routes(&lines), ["F", "6"]);
/// ```
#[must_use]
pub fn line_routes(lines: &[String]) -> Vec<&str> {
    unique(lines.iter().map(|line| line_route(line)))
}

/// The routes whose alerts the board shows (ALR-6): those of the lines asked for, if
/// any ([`line_routes`]). Otherwise the station's routes plus the route of every train
/// on the board, so a service rerouted through the station brings its alerts along.
/// No duplicates.
#[must_use]
pub fn board_routes<'a>(
    lines: &'a [String],
    station_routes: &'a [String],
    arrivals: &'a [Arrival],
) -> Vec<&'a str> {
    if !lines.is_empty() {
        return line_routes(lines);
    }
    unique(
        station_routes
            .iter()
            .map(String::as_str)
            .chain(arrivals.iter().map(|a| a.route.as_str())),
    )
}

/// The items of `items` without duplicates, in their first places, in linear time.
fn unique<T: Eq + std::hash::Hash + Clone>(items: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut seen = HashSet::new();
    items
        .into_iter()
        .filter(|item| seen.insert(item.clone()))
        .collect()
}

/// Everything urgent that's under way at `now`, system-wide, in display order (ALR-7).
#[must_use]
pub fn disruptions<'a>(
    alerts: impl IntoIterator<Item = &'a Alert>,
    now: Timestamp,
) -> Vec<&'a Alert> {
    let mut found: Vec<&Alert> = alerts
        .into_iter()
        .filter(|a| a.urgent() && a.active(now))
        .collect();
    sort(&mut found, now);
    found
}

/// An alert coming up, and when it next starts: an item of [`upcoming`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Upcoming<'a> {
    /// When it next starts ([`Alert::next_start`]).
    pub start: Timestamp,
    /// The alert.
    pub alert: &'a Alert,
}

/// The alerts that start after `now` and by `until` but aren't under way at `now`,
/// each with its [next start](Alert::next_start), in order of that start; alerts
/// starting at the same time are in [`relevant`]'s order: urgent first, then by kind
/// and header. An alert with several periods in that time is listed once.
///
/// `routes` limits them to the alerts that concern those routes, at `stop_ids` and in
/// `direction`, which are [`relevant`]'s arguments: those it would put in any of its
/// groups, whether they're visible now or not. `None` lists them for the whole system,
/// and `stop_ids` and `direction` are then ignored.
#[must_use]
pub fn upcoming<'a>(
    alerts: impl IntoIterator<Item = &'a Alert>,
    now: Timestamp,
    until: Timestamp,
    routes: Option<&[&str]>,
    stop_ids: &[&str],
    direction: Option<Direction>,
) -> Vec<Upcoming<'a>> {
    let interest = routes.map(|routes| Interest::new(routes, stop_ids, direction));
    let mut found: Vec<Upcoming> = alerts
        .into_iter()
        .filter(|alert| {
            interest
                .as_ref()
                .is_none_or(|interest| interest.fit(alert).is_some())
        })
        .filter_map(|alert| {
            alert
                .next_start(now, until)
                .map(|start| Upcoming { start, alert })
        })
        .collect();
    sort_upcoming(&mut found);
    found
}

/// The alerts coming up for several stations, `parts`, each as [`upcoming`] gives
/// them, as one, as for a favorite of several stations: each alert once, in the order
/// [`upcoming`] gives. Alerts are told apart by identity, so the parts must come from
/// the same alerts, over the same time; an alert's next start is then the same in
/// each.
#[must_use]
pub fn merge_upcoming<'a>(parts: impl IntoIterator<Item = Vec<Upcoming<'a>>>) -> Vec<Upcoming<'a>> {
    let mut seen: HashSet<*const Alert> = HashSet::new();
    let mut merged: Vec<Upcoming> = parts
        .into_iter()
        .flatten()
        .filter(|item| seen.insert(std::ptr::from_ref(item.alert)))
        .collect();
    sort_upcoming(&mut merged);
    merged
}

/// Sorts alerts coming up in the order [`upcoming`] gives them: by their next start,
/// then urgent first, then by kind and header. The sort is stable.
fn sort_upcoming(items: &mut [Upcoming]) {
    items.sort_by(|a, b| {
        (a.start, !a.alert.urgent(), &a.alert.kind, &a.alert.header).cmp(&(
            b.start,
            !b.alert.urgent(),
            &b.alert.kind,
            &b.alert.header,
        ))
    });
}

/// Downloads and parses the alerts feed (ALR-1), with the trip feeds' 10 second
/// timeout ([`feeds::TIMEOUT`]).
///
/// # Errors
///
/// The reason the feed couldn't be loaded (OUT-6).
pub fn fetch() -> Result<Vec<Alert>, FetchError> {
    let json = feeds::fetch_bytes(&feeds::agent(), URL, feeds::MAX_ALERTS_BYTES)?;
    parse(&json)
}

/// How long the [`AlertCache`] keeps alerts before fetching them again (ALR-8). Alerts
/// change slowly, so watch mode needn't download them on every refresh.
pub const REFRESH_EVERY: Duration = Duration::from_secs(150);

/// The alerts for watch mode: fetched at most every [`REFRESH_EVERY`], with the last
/// good copy kept when a fetch fails (ALR-8).
///
/// The clock and the fetching are passed in to [`get`](AlertCache::get), so the cache
/// works without the network in tests:
///
/// ```
/// use std::time::{Duration, Instant};
/// use subway::alerts::AlertCache;
/// use subway::feeds::FetchError;
///
/// let mut cache = AlertCache::new();
/// let start = Instant::now();
/// assert_eq!(cache.get(start, || Ok(Vec::new())), Some(&[][..]));
/// // Within the refresh interval, nothing is fetched.
/// let later = start + Duration::from_secs(60);
/// assert!(cache.get(later, || unreachable!()).is_some());
/// // After it, a failure keeps the last good copy.
/// let much_later = start + Duration::from_secs(600);
/// assert!(cache.get(much_later, || Err(FetchError::TimedOut)).is_some());
/// assert_eq!(cache.error(), Some(&FetchError::TimedOut));
/// ```
#[derive(Debug, Clone, Default)]
pub struct AlertCache {
    /// The last good copy, if there has been one.
    alerts: Option<Vec<Alert>>,
    /// Why the latest fetch failed, if it did.
    error: Option<FetchError>,
    /// When the last good copy was fetched.
    fetched_at: Option<Instant>,
}

impl AlertCache {
    /// An empty cache, which fetches on first use.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The alerts, fetched with `fetch` if the last good copy is older than
    /// [`REFRESH_EVERY`] at `now`, or there's none. On failure, the last good copy is
    /// kept and the reason is available from [`error`](AlertCache::error).
    ///
    /// `None` only while no fetch has ever succeeded; the board then says why
    /// ("Couldn't load service alerts (timed out)") and shows the trains anyway. A
    /// failure doesn't restart the interval, so the next call tries again rather than
    /// leaving the board without fresh alerts for another interval.
    ///
    /// In the binary, `now` is [`Instant::now()`] and `fetch` is [`fetch`]:
    /// `cache.get(Instant::now(), alerts::fetch)`.
    pub fn get(
        &mut self,
        now: Instant,
        fetch: impl FnOnce() -> Result<Vec<Alert>, FetchError>,
    ) -> Option<&[Alert]> {
        let due = self
            .fetched_at
            .is_none_or(|at| now.saturating_duration_since(at) >= REFRESH_EVERY);
        if due {
            match fetch() {
                Ok(alerts) => {
                    self.alerts = Some(alerts);
                    self.fetched_at = Some(now);
                    self.error = None;
                }
                Err(error) => self.error = Some(error),
            }
        }
        self.alerts.as_deref()
    }

    /// Why the latest fetch failed, or `None` if it succeeded or there hasn't been one.
    #[must_use]
    pub fn error(&self) -> Option<&FetchError> {
        self.error.as_ref()
    }
}

/// The feed's JSON, as far as it's read. Every field is optional; [`parse`] supplies
/// the defaults.
mod raw {
    use serde::Deserialize;

    use super::{
        MAX_DESCRIPTION_CHARS, MAX_HEADER_CHARS, MAX_KIND_CHARS, MAX_SCOPES, MAX_WHEN_CHARS,
        Period, Scope, Timestamp, cap, clean, clean_paragraphs, feed_route, strip_controls, unique,
    };
    use crate::direction::Direction;

    /// The whole feed.
    #[derive(Deserialize)]
    pub(super) struct Feed {
        /// The alerts, and possibly other entities.
        pub(super) entity: Option<Vec<Entity>>,
    }

    /// One entity of the feed.
    #[derive(Deserialize)]
    pub(super) struct Entity {
        /// Its ID.
        pub(super) id: Option<String>,
        /// The alert, if it is one. Kept as JSON at first, to skip empty ones.
        pub(super) alert: Option<serde_json::Map<String, serde_json::Value>>,
    }

    /// An alert.
    #[derive(Deserialize)]
    pub(super) struct Alert {
        /// When it applies.
        active_period: Option<Vec<RawPeriod>>,
        /// What it applies to.
        informed_entity: Option<Vec<EntitySelector>>,
        /// The summary.
        header_text: Option<Translated>,
        /// The details.
        description_text: Option<Translated>,
        /// The MTA's extension.
        #[serde(rename = "transit_realtime.mercury_alert")]
        mercury: Option<Mercury>,
    }

    /// The MTA's extension to an alert.
    #[derive(Deserialize)]
    struct Mercury {
        /// The kind, such as "Delays".
        alert_type: Option<String>,
        /// The lead time, in seconds.
        display_before_active: Option<Int>,
        /// When it applies, in words.
        human_readable_active_period: Option<Translated>,
    }

    /// An active period, in Unix seconds.
    #[derive(Deserialize)]
    struct RawPeriod {
        /// The start.
        start: Option<Int>,
        /// The end.
        end: Option<Int>,
    }

    /// One of the things an alert applies to.
    #[derive(Deserialize)]
    struct EntitySelector {
        /// The feed's route ID, such as `6X`.
        #[serde(rename = "route_id")]
        route: Option<String>,
        /// The stop ID.
        #[serde(rename = "stop_id")]
        stop: Option<String>,
        /// 0 for north, 1 for south, written as an [`Int`] is. Anything else, even a
        /// value that isn't an integer, means no direction (ALR-2).
        #[serde(rename = "direction_id")]
        direction: Option<serde_json::Value>,
    }

    impl EntitySelector {
        /// The scope it describes (ALR-2), or `None` if it names a route ID that isn't a
        /// route name ([`feed_route`], ARR-3).
        ///
        /// Such a scope is dropped whole: keeping its stop and direction without the
        /// route would widen it to every line, showing the alert where the MTA didn't
        /// aim it. A selector with no route ID, or an empty one, is a scope for every
        /// route, as before.
        fn into_scope(self) -> Option<Scope> {
            let route = match self.route.as_deref() {
                None | Some("") => None,
                Some(id) => Some(feed_route(id)?.0.to_owned()),
            };
            Some(Scope {
                route,
                stop_id: self.stop,
                direction: match self.direction.as_ref().and_then(integer) {
                    Some(0) => Some(Direction::North),
                    Some(1) => Some(Direction::South),
                    _ => None,
                },
            })
        }
    }

    /// Text in one or more languages.
    #[derive(Deserialize)]
    struct Translated {
        /// The translations.
        translation: Option<Vec<Translation>>,
    }

    /// Text in one language.
    #[derive(Deserialize)]
    struct Translation {
        /// The text.
        text: Option<String>,
        /// Its language, such as `en` or `en-html`.
        language: Option<String>,
    }

    /// An integer, however the feed writes it: a JSON integer, a float with nothing
    /// after the point (`1000000000.0`) or a string of digits, with an optional sign
    /// and surrounding whitespace. Values beyond the range of `i64` are clamped to it.
    /// An empty string says nothing, so it counts as missing (`None`).
    ///
    /// Anything else (a fraction, a boolean, a string that isn't a number, an array)
    /// fails, which makes the whole feed bad data (ALR-2), rather than counting as
    /// missing: a garbled end time read as "open-ended" would keep an alert that has
    /// ended on the board forever.
    struct Int(Option<i64>);

    impl<'de> Deserialize<'de> for Int {
        fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            use serde::de::Error as _;

            let value = serde_json::Value::deserialize(deserializer)?;
            if value.as_str() == Some("") {
                return Ok(Int(None));
            }
            integer(&value)
                .map(|n| Int(Some(n)))
                .ok_or_else(|| D::Error::custom(format!("not an integer: {value}")))
        }
    }

    /// The integer `value` holds, as an [`Int`] reads it, or `None` if it isn't one.
    /// An empty string isn't one either: only an [`Int`] counts it as missing.
    fn integer(value: &serde_json::Value) -> Option<i64> {
        use serde_json::Value;

        match value {
            Value::Number(n) => n.as_i64().or_else(|| match n.as_u64() {
                Some(_) => Some(i64::MAX),
                None => n.as_f64().and_then(whole_number),
            }),
            Value::String(s) => digits(s),
            _ => None,
        }
    }

    /// `float` as an integer, clamped to the range of `i64`, if it has nothing after
    /// the point.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a float without a fraction converts exactly, or saturates when out of range"
    )]
    fn whole_number(float: f64) -> Option<i64> {
        (float.fract() == 0.0).then_some(float as i64)
    }

    /// The integer `text` writes in decimal digits, with an optional sign and
    /// surrounding whitespace, clamped to the range of `i64`; `None` if it isn't one.
    fn digits(text: &str) -> Option<i64> {
        use std::num::IntErrorKind;

        match text.trim().parse::<i64>() {
            Ok(n) => Some(n),
            Err(error) => match error.kind() {
                IntErrorKind::PosOverflow => Some(i64::MAX),
                IntErrorKind::NegOverflow => Some(i64::MIN),
                _ => None,
            },
        }
    }

    /// The value of an optional [`Int`], with 0 counting as missing: a time of 0, the
    /// Unix epoch, can only mean that none was given.
    fn nonzero(value: Option<&Int>) -> Option<i64> {
        value.and_then(|int| int.0).filter(|&n| n != 0)
    }

    /// An instant from Unix seconds, clamped to the range [`Timestamp`] supports.
    fn timestamp(seconds: i64) -> Timestamp {
        Timestamp::from_second(seconds).unwrap_or(if seconds < 0 {
            Timestamp::MIN
        } else {
            Timestamp::MAX
        })
    }

    /// The alert type without control characters ([`strip_controls`]), on one line
    /// (ALR-2). It isn't otherwise cleaned: the classification compares it with the
    /// kinds it knows (ALR-3).
    fn clean_kind(kind: &str) -> String {
        strip_controls(kind).replace('\n', " ")
    }

    /// The English text, or the first translation's if there's no English (ALR-2).
    fn english(translated: Option<&Translated>) -> &str {
        let translations = translated
            .and_then(|t| t.translation.as_deref())
            .unwrap_or_default();
        translations
            .iter()
            .find(|t| t.language.as_deref() == Some("en"))
            .or(translations.first())
            .and_then(|t| t.text.as_deref())
            .unwrap_or_default()
    }

    impl Alert {
        /// The alert, with defaults for whatever is missing (ALR-2).
        pub(super) fn into_alert(self, id: String) -> super::Alert {
            let mercury = self.mercury.as_ref();
            let periods = self
                .active_period
                .unwrap_or_default()
                .iter()
                .map(|p| Period {
                    start: nonzero(p.start.as_ref()).map_or(Timestamp::MIN, timestamp),
                    end: nonzero(p.end.as_ref()).map(timestamp),
                })
                .collect();
            let selectors = self.informed_entity.unwrap_or_default();
            let scopes = unique(
                selectors
                    .into_iter()
                    .take(MAX_SCOPES)
                    .filter_map(EntitySelector::into_scope),
            );
            super::Alert {
                id,
                kind: mercury.and_then(|m| m.alert_type.as_deref()).map_or_else(
                    || "Alert".to_owned(),
                    |kind| cap(clean_kind(kind), MAX_KIND_CHARS),
                ),
                header: cap(clean(english(self.header_text.as_ref())), MAX_HEADER_CHARS),
                description: cap(
                    clean_paragraphs(english(self.description_text.as_ref())),
                    MAX_DESCRIPTION_CHARS,
                ),
                when: cap(
                    clean(english(
                        mercury.and_then(|m| m.human_readable_active_period.as_ref()),
                    )),
                    MAX_WHEN_CHARS,
                ),
                periods,
                lead: super::SignedDuration::from_secs(
                    mercury
                        .and_then(|m| m.display_before_active.as_ref())
                        .and_then(|int| int.0)
                        .unwrap_or(0),
                ),
                scopes,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Now" in these tests: 2026-11-14 12:00 New York time.
    fn now() -> Timestamp {
        "2026-11-14T17:00:00Z".parse().unwrap()
    }

    /// One hour.
    const HOUR: SignedDuration = SignedDuration::from_hours(1);

    /// A scope.
    fn scope(route: Option<&str>, stop_id: Option<&str>, direction: Option<Direction>) -> Scope {
        Scope {
            route: route.map(str::to_owned),
            stop_id: stop_id.map(str::to_owned),
            direction,
        }
    }

    /// A route-wide scope.
    fn route(route: &str) -> Scope {
        scope(Some(route), None, None)
    }

    /// A period from `start` to `end`.
    fn period(start: Timestamp, end: Option<Timestamp>) -> Period {
        Period { start, end }
    }

    /// An alert of `kind` with `header`, under way from an hour ago to an hour from now,
    /// with an hour's lead.
    fn make(kind: &str, header: &str, scopes: &[Scope]) -> Alert {
        Alert {
            id: format!("{kind}:{header}"),
            kind: kind.to_owned(),
            header: header.to_owned(),
            description: String::new(),
            when: String::new(),
            periods: vec![period(now() - HOUR, Some(now() + HOUR))],
            lead: HOUR,
            scopes: scopes.to_vec(),
        }
    }

    /// An alert like [`make`]'s, with other periods.
    fn make_at(kind: &str, scopes: &[Scope], periods: Vec<Period>) -> Alert {
        Alert {
            periods,
            ..make(kind, "text", scopes)
        }
    }

    /// The only alert in a one-entity feed.
    fn parse_one(alert: &serde_json::Value) -> Alert {
        let feed = serde_json::json!({ "entity": [{ "id": "x", "alert": alert }] });
        let mut alerts = parse(feed.to_string().as_bytes()).unwrap();
        assert_eq!(alerts.len(), 1);
        alerts.pop().unwrap()
    }

    /// The instant `seconds` after the Unix epoch.
    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_second(seconds).unwrap()
    }

    // --- parsing (ALR-2) -----------------------------------------------------------

    /// ALR-2, ALR-3, ARR-3: every field, with English preferred over `en-html`, text
    /// cleaned, feed route IDs mapped and direction IDs read.
    #[test]
    fn parse_fields() {
        let alert = parse_one(&serde_json::json!({
            "active_period": [{"start": 1_794_600_000, "end": 1_794_700_000}, {"start": 1_794_800_000}],
            "informed_entity": [
                {"route_id": "6X", "stop_id": "626", "direction_id": 1},
                {"route_id": "GS", "direction_id": 0},
            ],
            "header_text": {"translation": [
                {"text": "<p>html</p>", "language": "en-html"},
                {"text": "Downtown [6]  skip\n86 St", "language": "en"},
            ]},
            "description_text": {"translation": [
                {"text": "Take the [shuttle bus icon] bus.\n\nThen walk.", "language": "en"},
            ]},
            "transit_realtime.mercury_alert": {
                "alert_type": "Planned - Stops Skipped",
                "display_before_active": 3600,
                "human_readable_active_period": {"translation": [{"text": "Weekends", "language": "en"}]},
            },
        }));
        assert_eq!(alert.id, "x");
        assert_eq!(alert.kind, "Planned - Stops Skipped");
        assert_eq!(alert.label(), "Planned");
        assert_eq!(alert.header, "Downtown [6] skip 86 St");
        assert_eq!(alert.description, "Take the bus.\nThen walk.");
        assert_eq!(alert.when, "Weekends");
        assert_eq!(alert.lead, HOUR);
        assert_eq!(
            alert.scopes,
            [
                scope(Some("6"), Some("626"), Some(Direction::South)),
                scope(Some("S"), None, Some(Direction::North)),
            ]
        );
        assert_eq!(
            alert.periods,
            [
                period(at(1_794_600_000), Some(at(1_794_700_000))),
                period(at(1_794_800_000), None), // open-ended
            ]
        );
    }

    /// ALR-2: placeholders for pictures go, route tokens stay, whitespace collapses.
    #[test]
    fn clean_examples() {
        let cases = [
            (
                "[shuttle bus icon] Free shuttle buses",
                "Free shuttle buses",
            ),
            (
                "Use 62 St [accessibility icon] and  transfer",
                "Use 62 St and transfer",
            ),
            ("[4][5][6] keep route tokens", "[4][5][6] keep route tokens"),
        ];
        for (raw, expected) in cases {
            assert_eq!(clean(raw), expected, "{raw:?}");
        }
    }

    /// ALR-2: "icon" in any case, as a whole word at the end of the brackets; brackets
    /// that don't close are kept.
    #[test]
    fn icon_placeholders() {
        let cases = [
            ("a [ICON] b", "a b"),
            ("a [Elevator Icon] b", "a b"),
            ("a [icon] b", "a b"),
            ("a [lexicon] b", "a [lexicon] b"),
            ("a [icons] b", "a [icons] b"),
            ("a [bus icon b", "a [bus icon b"),
            ("a [[bus icon] b", "a b"),
            ("a [x] [bus\nicon] b", "a [x] b"),
            ("[é icon][É]", "[É]"),
            ("a [_icon] b", "a [_icon] b"),
        ];
        for (raw, expected) in cases {
            assert_eq!(clean(raw), expected, "{raw:?}");
        }
    }

    /// ALR-2: descriptions keep their non-empty lines as paragraphs, whatever the line
    /// breaks.
    #[test]
    fn paragraphs() {
        assert_eq!(
            clean_paragraphs("One  two\r\n\r\n [bus icon] \nthree\u{2028}four"),
            "One two\nthree\nfour"
        );
        assert_eq!(clean_paragraphs(" \n "), "");
    }

    /// Escape sequences and other control characters a hostile feed could send: OSC 0
    /// (window title), OSC 52 (clipboard), OSC 8 (hyperlink), CSI 2J (clear screen),
    /// BEL, backspace, DEL, the one-character CSI U+009B, bidi overrides, and the
    /// invisible bidi marks and zero-width characters.
    const HOSTILE: &str = "\u{1b}]0;pwned\u{7}\u{1b}]52;c;cm0gLXJm\u{1b}\\\
        \u{1b}]8;;https://evil.example\u{1b}\\link\u{1b}]8;;\u{1b}\\\
        \u{1b}[2J\u{7}x\u{8}\u{7f}\u{9b}31m\u{202e}\u{2066}\u{0}\
        \u{200e}\u{200f}\u{61c}\u{200b}\u{200c}\u{200d}\u{2060}\u{feff}\
        \u{2061}\u{2062}\u{2063}\u{2064}\u{180e}";

    /// Whether `text` has a character that could control the terminal, or an
    /// invisible one.
    fn has_controls(text: &str) -> bool {
        text.chars()
            .any(|c| (c.is_control() && c != '\n') || is_bidi_control(c) || is_invisible(c))
    }

    /// ALR-2: control characters, bidi controls and invisible characters are dropped
    /// from all the text, whatever their kind; line breaks and tabs still separate
    /// paragraphs and words.
    #[test]
    fn strip_control_characters() {
        assert_eq!(
            strip_controls(HOSTILE),
            "]0;pwned]52;c;cm0gLXJm\\]8;;https://evil.example\\link]8;;\\[2Jx31m"
        );
        for c in ('\0'..='\u{10ffff}')
            .filter(|&c| c.is_control() || is_bidi_control(c) || is_invisible(c))
        {
            let stripped = strip_controls(&format!("a{c}b"));
            assert!(
                ["ab", "a b", "a\nb"].contains(&stripped.as_str()),
                "{c:?} gave {stripped:?}"
            );
        }
        assert_eq!(strip_controls("a\tb\u{1f}c\u{b}d\u{85}e"), "a b c\nd\ne");
        assert_eq!(clean("a\u{1c}b\u{1f}c"), "a b c");
        assert_eq!(clean_paragraphs("one\u{1e}two\r\nthree"), "one\ntwo\nthree");
        // Ordinary text is left alone.
        let text = "Délais [6] · 東京 — e\u{301} Москва القطار רכבת हिन्दी";
        assert_eq!(strip_controls(text), text);
    }

    /// ALR-2: the invisible characters are exactly the thirteen listed, and each is
    /// dropped from the text, leaving what shows as it was. The tag characters and the
    /// soft hyphen aren't among them.
    #[test]
    fn strip_invisible_characters() {
        let invisible: Vec<char> = ('\0'..='\u{10ffff}').filter(|&c| is_invisible(c)).collect();
        assert_eq!(
            invisible,
            [
                '\u{61c}', '\u{180e}', '\u{200b}', '\u{200c}', '\u{200d}', '\u{200e}', '\u{200f}',
                '\u{2060}', '\u{2061}', '\u{2062}', '\u{2063}', '\u{2064}', '\u{feff}'
            ]
        );
        // A flag of tag characters, and the soft hyphen, are left alone.
        let kept = "🏴\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f} co\u{ad}op";
        assert_eq!(strip_controls(kept), kept);
        for c in invisible {
            assert_eq!(strip_controls(&format!("a{c}b")), "ab", "{c:?}");
            assert_eq!(clean(&format!("a {c} b{c}")), "a b", "{c:?}");
        }
        assert_eq!(
            clean("\u{feff}Del\u{200b}ays on\u{200e} the [6]\u{2060} \u{200f}"),
            "Delays on the [6]"
        );
        assert_eq!(
            clean_paragraphs("First\u{200d}\n\u{200b}\nSecond"),
            "First\nSecond"
        );
    }

    /// ALR-2: emoji are left alone, with their skin tones, variation selectors and
    /// flags, but a sequence joined with the zero-width joiner, which is invisible,
    /// comes apart into the emoji it joins, each still there.
    #[test]
    fn emoji_are_kept() {
        let emoji = "🚇 👍🏽 ⚠\u{fe0f} 🇺🇸 1\u{fe0f}\u{20e3}";
        assert_eq!(strip_controls(emoji), emoji);
        assert_eq!(
            strip_controls("👨\u{200d}👩\u{200d}👧 🏳\u{fe0f}\u{200d}🌈"),
            "👨👩👧 🏳\u{fe0f}🌈"
        );
    }

    /// ALR-2, ALR-3: a hostile feed's header, description, "when" and kind come out
    /// without control characters, and the kind is stripped before it's shortened to a
    /// label, so no sequence is cut in half.
    #[test]
    fn parse_strips_control_characters() {
        let translated =
            |text: &str| serde_json::json!({"translation": [{"text": text, "language": "en"}]});
        let alert = parse_one(&serde_json::json!({
            "header_text": translated(&format!("Delays {HOSTILE} on the [6]")),
            "description_text": translated(&format!("First{HOSTILE}\nSecond\tline")),
            "transit_realtime.mercury_alert": {
                "alert_type": "\u{1b}[31mDe\u{9b}lays\u{202e}",
                "human_readable_active_period": translated(&format!("Weekends{HOSTILE}")),
            },
        }));
        for text in [&alert.header, &alert.description, &alert.when, &alert.kind] {
            assert!(!has_controls(text), "{text:?}");
        }
        assert!(
            alert.header.ends_with("x31m on the [6]"),
            "{}",
            alert.header
        );
        assert!(
            alert.description.ends_with("31m\nSecond line"),
            "{}",
            alert.description
        );
        assert_eq!(alert.kind, "[31mDelays");
        assert_eq!(alert.label(), "[31mDelay");

        let alert = parse_one(&serde_json::json!({
            "transit_realtime.mercury_alert": { "alert_type": "Station\tNotice\u{7}" },
        }));
        assert_eq!(alert.kind, "Station Notice");
        assert_eq!(alert.label(), "Notice");
    }

    /// ALR-2: text longer than its cap is cut to the cap, ending in `…` without a space
    /// before it; text that fits is left alone.
    #[test]
    fn cap_text() {
        assert_eq!(cap("abcdef".to_owned(), 6), "abcdef");
        assert_eq!(cap("abcdefg".to_owned(), 6), "abcde…");
        assert_eq!(cap("abcd fg".to_owned(), 6), "abcd…");
        assert_eq!(cap("東京東京東京東".to_owned(), 3), "東京…");
        assert_eq!(cap("ab".to_owned(), 1), "…");
        assert_eq!(cap(String::new(), 1), "");
    }

    /// ALR-2: a hostile feed's huge header, description, "when" and kind are cut to
    /// their caps when they're parsed.
    #[test]
    fn parse_caps_text() {
        let translated = |text: String| serde_json::json!({"translation": [{"text": text}]});
        let long = |max: usize| "word ".repeat(max);
        let alert = parse_one(&serde_json::json!({
            "header_text": translated(long(MAX_HEADER_CHARS)),
            "description_text": translated(format!("{}\n", long(MAX_DESCRIPTION_CHARS)).repeat(3)),
            "transit_realtime.mercury_alert": {
                "alert_type": long(MAX_KIND_CHARS),
                "human_readable_active_period": translated(long(MAX_WHEN_CHARS)),
            },
        }));
        for (text, max) in [
            (&alert.header, MAX_HEADER_CHARS),
            (&alert.description, MAX_DESCRIPTION_CHARS),
            (&alert.when, MAX_WHEN_CHARS),
            (&alert.kind, MAX_KIND_CHARS),
        ] {
            assert!(
                text.chars().count() <= max,
                "{} > {max}",
                text.chars().count()
            );
            assert!(
                text.chars().count() > max - 6,
                "{} cut too far",
                text.chars().count()
            );
            assert!(text.ends_with("word…"), "{:?}", &text[text.len() - 10..]);
        }
        assert!(!alert.description.contains('\n'));

        let fits = "x".repeat(MAX_HEADER_CHARS);
        let alert = parse_one(&serde_json::json!({ "header_text": translated(fits.clone()) }));
        assert_eq!(alert.header, fits);
    }

    /// ALR-2: missing fields take their defaults.
    #[test]
    fn parse_defaults() {
        let alert = parse_one(&serde_json::json!({ "informed_entity": [{}] }));
        assert_eq!(alert.kind, "Alert");
        assert_eq!(alert.header, "");
        assert_eq!(alert.description, "");
        assert_eq!(alert.when, "");
        assert_eq!(alert.periods, []);
        assert_eq!(alert.lead, SignedDuration::ZERO);
        assert_eq!(alert.scopes, [scope(None, None, None)]);

        let alert = parse_one(&serde_json::json!({
            "header_text": null,
            "transit_realtime.mercury_alert": { "alert_type": null, "display_before_active": null },
        }));
        assert_eq!(
            (alert.kind.as_str(), alert.lead),
            ("Alert", SignedDuration::ZERO)
        );
    }

    /// ALR-2: entities without an alert, or with an empty one, are skipped; a missing ID
    /// is empty.
    #[test]
    fn parse_skips_entities_without_alerts() {
        let feed = br#"{"entity": [
            {"id": "trip", "trip_update": {}},
            {"id": "empty", "alert": {}},
            {"id": "null", "alert": null},
            {"alert": {"header_text": {"translation": [{"text": "kept"}]}}}
        ]}"#;
        let alerts = parse(feed).unwrap();
        assert_eq!(alerts.len(), 1);
        assert_eq!(
            (alerts[0].id.as_str(), alerts[0].header.as_str()),
            ("", "kept")
        );
        assert_eq!(parse(b"{}").unwrap(), []);
        assert_eq!(parse(br#"{"entity": null}"#).unwrap(), []);
    }

    /// ALR-2: without an English translation, the first one is used.
    #[test]
    fn parse_first_translation() {
        let alert = parse_one(&serde_json::json!({
            "header_text": {"translation": [
                {"text": "<b>Retrasos</b>", "language": "es-html"},
                {"text": "Retrasos", "language": "es"},
            ]},
        }));
        assert_eq!(alert.header, "<b>Retrasos</b>");
    }

    /// ALR-2: a missing or zero start is the beginning of time and a missing or zero end
    /// is open-ended; times may be written as strings of digits, or as floats with
    /// nothing after the point. An empty string is missing.
    #[test]
    fn parse_periods() {
        let alert = parse_one(&serde_json::json!({
            "active_period": [
                {"end": 1_794_700_000},
                {"start": 0, "end": 0},
                {"start": "1794600000", "end": " +1794700000\n"},
                {"start": 1_794_600_000.0, "end": 1.7947e9},
                {"start": "", "end": null},
                {"start": -0.0},
            ],
        }));
        assert_eq!(
            alert.periods,
            [
                period(Timestamp::MIN, Some(at(1_794_700_000))),
                period(Timestamp::MIN, None),
                period(at(1_794_600_000), Some(at(1_794_700_000))),
                period(at(1_794_600_000), Some(at(1_794_700_000))),
                period(Timestamp::MIN, None),
                period(Timestamp::MIN, None),
            ]
        );
    }

    /// ALR-2: times beyond what a timestamp can hold are clamped: a start long ago is
    /// the beginning of time, and an end far off never comes, however they're written,
    /// even beyond the range of a 64-bit integer.
    #[test]
    fn parse_out_of_range_times() {
        let alert = parse_one(&serde_json::json!({
            "active_period": [
                {"start": -99_999_999_999_999_999_i64, "end": 99_999_999_999_999_999_i64},
                {"start": "-99999999999999999999", "end": "99999999999999999999"},
                {"start": -1e300, "end": 1e300},
                {"end": u64::MAX},
            ],
        }));
        let forever = period(Timestamp::MIN, Some(Timestamp::MAX));
        assert_eq!(alert.periods, [forever; 4]);
        assert!(alert.active(now()));
    }

    /// ALR-2: the lead time and direction ID are written like times, but a direction ID
    /// that isn't 0 or 1, even one that isn't an integer, means no direction.
    #[test]
    fn parse_other_integers() {
        let alert = parse_one(&serde_json::json!({
            "informed_entity": [
                {"route_id": "6", "direction_id": 1.0},
                {"route_id": "L", "direction_id": "0"},
                {"route_id": "A", "direction_id": "north"},
                {"route_id": "A", "direction_id": 0.5},
                {"route_id": "A", "direction_id": true},
                {"route_id": "A", "direction_id": [0]},
                {"route_id": "A", "direction_id": ""},
            ],
            "transit_realtime.mercury_alert": { "display_before_active": 3600.0 },
        }));
        assert_eq!(alert.lead, HOUR);
        assert_eq!(
            alert.scopes,
            [
                scope(Some("6"), None, Some(Direction::South)),
                scope(Some("L"), None, Some(Direction::North)),
                route("A"),
            ]
        );
        let alert = parse_one(&serde_json::json!({
            "transit_realtime.mercury_alert": { "display_before_active": "3600" },
        }));
        assert_eq!(alert.lead, HOUR);
    }

    /// ALR-2: a time or lead time that isn't an integer, such as a fraction, a boolean
    /// or a word, makes the feed bad data rather than counting as missing, which would
    /// make an end time open-ended.
    #[test]
    fn parse_bad_integers() {
        for bad in [
            serde_json::json!({"active_period": [{"start": 1.5}]}),
            serde_json::json!({"active_period": [{"end": 1_794_700_000.5}]}),
            serde_json::json!({"active_period": [{"end": true}]}),
            serde_json::json!({"active_period": [{"end": false}]}),
            serde_json::json!({"active_period": [{"end": "soon"}]}),
            serde_json::json!({"active_period": [{"end": "1794700000.0"}]}),
            serde_json::json!({"active_period": [{"end": " "}]}),
            serde_json::json!({"active_period": [{"end": [1]}]}),
            serde_json::json!({"active_period": [{"start": {}}]}),
            serde_json::json!({"transit_realtime.mercury_alert": {"display_before_active": "1h"}}),
        ] {
            let feed = serde_json::json!({ "entity": [{ "id": "x", "alert": bad }] });
            assert_eq!(
                parse(feed.to_string().as_bytes()),
                Err(FetchError::BadData),
                "{bad}"
            );
        }
    }

    /// ALR-2, ARR-3: direction IDs 0 and 1 are north and south, anything else none;
    /// route IDs are mapped, and duplicate scopes dropped, in feed order.
    #[test]
    fn parse_scopes() {
        let alert = parse_one(&serde_json::json!({
            "informed_entity": [
                {"route_id": "SI", "direction_id": 1},
                {"route_id": "6X", "stop_id": "626"},
                {"route_id": "6", "stop_id": "626"},
                {"route_id": "", "stop_id": "L08", "direction_id": 2},
                {"route_id": "SS", "direction_id": 1},
            ],
        }));
        assert_eq!(
            alert.scopes,
            [
                scope(Some("SIR"), None, Some(Direction::South)),
                scope(Some("6"), Some("626"), None),
                scope(None, Some("L08"), None),
            ]
        );
        assert_eq!(alert.routes(), ["SIR", "6"]);
    }

    /// ALR-2: only the first [`MAX_SCOPES`] entries of `informed_entity` are read,
    /// duplicates included.
    #[test]
    fn parse_caps_scopes() {
        let stops = |range: std::ops::Range<usize>| {
            range
                .map(|i| serde_json::json!({"stop_id": i.to_string()}))
                .collect::<Vec<_>>()
        };
        let alert = parse_one(&serde_json::json!({ "informed_entity": stops(0..5_000) }));
        assert_eq!(alert.scopes.len(), MAX_SCOPES);
        assert_eq!(
            alert.scopes.last(),
            Some(&scope(None, Some(&(MAX_SCOPES - 1).to_string()), None))
        );
        let mut repeated = stops(0..10);
        repeated.extend(stops(0..MAX_SCOPES));
        repeated.extend(stops(MAX_SCOPES..MAX_SCOPES + 10));
        let alert = parse_one(&serde_json::json!({ "informed_entity": repeated }));
        assert_eq!(alert.scopes.len(), MAX_SCOPES - 10);
    }

    /// ALR-2, ARR-3: a scope whose route ID isn't 1 to 4 ASCII letters and digits
    /// after mapping is dropped whole, stop and direction included, so it can't widen
    /// into a scope for every line. A scope without a route ID stays.
    #[test]
    fn parse_scopes_drop_hostile_routes() {
        let alert = parse_one(&serde_json::json!({
            "informed_entity": [
                {"route_id": "6\u{1b}[2J", "stop_id": "626"},
                {"route_id": "\u{1b}]0;x\u{7}", "direction_id": 1},
                {"route_id": "ABCDE"},
                {"route_id": "\u{202e}L"},
                {"route_id": "L"},
                {"stop_id": "L08"},
                {"route_id": "", "stop_id": "L03"},
            ],
        }));
        assert_eq!(
            alert.scopes,
            [
                route("L"),
                scope(None, Some("L08"), None),
                scope(None, Some("L03"), None),
            ]
        );
        assert_eq!(alert.routes(), ["L"]);

        // An alert left with no scopes matches no station or line.
        let alert = parse_one(&serde_json::json!({
            "informed_entity": [{"route_id": "6\u{1b}[2J", "stop_id": "626"}],
        }));
        assert_eq!(alert.scopes, []);
        let alerts = [alert];
        let rel = relevant(&alerts, now(), &["4", "5", "6"], &["626"], None);
        assert!(rel.here.is_empty() && rel.line.is_empty() && rel.elsewhere.is_empty());
    }

    /// ALR-2, OUT-6: anything that isn't the feed's JSON is bad data.
    #[test]
    fn parse_bad_data() {
        for bad in [
            &b"<html>busy</html>"[..],
            b"",
            b"[]",
            br#"{"entity": {}}"#,
            br#"{"entity": [{"alert": {"active_period": 3}}]}"#,
        ] {
            assert_eq!(parse(bad), Err(FetchError::BadData), "{bad:?}");
        }
    }

    // --- classification (ALR-3) ----------------------------------------------------

    /// ALR-3: urgency and labels.
    #[test]
    fn kinds() {
        let cases = [
            ("Delays", true, "Delays"),
            ("Information Outage", true, "No data"),
            ("Planned - Part Suspended", false, "Planned"),
            ("Station Notice", false, "Notice"),
            ("Reduced Service", false, "Reduced"),
        ];
        for (kind, urgent, label) in cases {
            let alert = make(kind, "text", &[route("6")]);
            assert_eq!((alert.urgent(), alert.label()), (urgent, label), "{kind}");
        }
    }

    /// ALR-3: which kinds are urgent and which affect service.
    #[test]
    fn urgency_and_service() {
        let cases = [
            ("Delays", true, true),
            ("Suspended", true, true),
            ("Alert", true, true),
            ("Planned - Reroute", false, true),
            ("Planned", false, true),
            ("Reduced Service", false, true),
            ("Station Notice", false, false),
            ("Boarding Change", false, false),
            ("Extra Service", false, false),
        ];
        for (kind, urgent, affects_service) in cases {
            let alert = make(kind, "text", &[]);
            assert_eq!(
                (alert.urgent(), alert.affects_service()),
                (urgent, affects_service),
                "{kind}"
            );
        }
    }

    /// ALR-3: every short label, and other kinds cut to 9 characters, at a word
    /// boundary where there is one.
    #[test]
    fn labels() {
        let cases = [
            ("Delays", "Delays"),
            ("Expect Delays", "Delays"),
            ("Information Outage", "No data"),
            ("Station Notice", "Notice"),
            ("Boarding Change", "Boarding"),
            ("Reduced Service", "Reduced"),
            ("Extra Service", "Extra"),
            ("Suspended", "Suspended"),
            ("Part Suspended", "Suspended"),
            ("Stops Skipped", "Skipped"),
            ("Special Schedule", "Schedule"),
            ("Planned - Trains Rerouted", "Planned"),
            ("Slow Speeds", "Slow"),
            ("Weekender", "Weekender"),
            ("Ünterbrüche", "Ünterbrüc"),
            ("", ""),
        ];
        for (kind, label) in cases {
            assert_eq!(make(kind, "text", &[]).label(), label, "{kind:?}");
            assert!(label.chars().count() <= LABEL_WIDTH);
        }
    }

    /// ALR-3: a kind that's too long keeps the whole words that fit in 9 characters,
    /// and is cut mid-word only when its first word alone is longer.
    #[test]
    fn long_labels_keep_whole_words() {
        let cases = [
            ("Station Reopening", "Station"),
            ("New Bus Shuttle", "New Bus"),
            ("Track Work Ahead", "Track"),
            ("Two Words", "Two Words"),
            ("Shuttle Bus", "Shuttle"),
            ("Some Long  Spaces", "Some Long"),
            ("Accessibility Notice", "Accessibi"),
            ("Weekend Construction", "Weekend"),
            ("Late Night Changes", "Late"),
            ("Lift Out of Service", "Lift Out"),
        ];
        for (kind, label) in cases {
            assert_eq!(make(kind, "text", &[]).label(), label, "{kind:?}");
        }
        assert_eq!(whole_words("abc def", 3), "abc");
        assert_eq!(whole_words("  abcdef", 3), "  a");
        assert_eq!(whole_words("short", 9), "short");
    }

    // --- timing (ALR-4) ------------------------------------------------------------

    /// ALR-4: active, upcoming within the lead time, and visible.
    #[test]
    fn active_and_upcoming() {
        let now = now();
        let minutes = SignedDuration::from_mins;
        let current = make("Delays", "text", &[route("6")]);
        let soon = make_at(
            "Delays",
            &[route("6")],
            vec![period(now + minutes(30), Some(now + 2 * HOUR))],
        );
        let later = make_at(
            "Delays",
            &[route("6")],
            vec![period(now + 3 * HOUR, Some(now + 4 * HOUR))],
        );
        let over = make_at(
            "Delays",
            &[route("6")],
            vec![period(now - 3 * HOUR, Some(now - HOUR))],
        );
        let open_ended = make_at("Delays", &[route("6")], vec![period(now - HOUR, None)]);

        assert!(current.active(now) && current.visible(now));
        assert!(!soon.active(now));
        assert_eq!(soon.upcoming_start(now), Some(now + minutes(30)));
        assert!(soon.visible(now));
        assert!(!later.visible(now));
        assert!(!over.visible(now));
        assert!(open_ended.active(now));
    }

    /// ALR-4: periods include both ends; an alert without periods is always active.
    #[test]
    fn period_bounds() {
        let now = now();
        let exactly = |start, end| make_at("Delays", &[], vec![period(start, Some(end))]);
        assert!(exactly(now, now + HOUR).active(now));
        assert!(exactly(now - HOUR, now).active(now));
        assert!(!exactly(now - HOUR, now - SignedDuration::from_secs(1)).active(now));
        assert!(make_at("Delays", &[], Vec::new()).active(now));
        assert!(make_at("Delays", &[], vec![period(Timestamp::MIN, None)]).active(now));
    }

    /// ALR-4: an upcoming start is after now and at most the lead time away; the
    /// earliest one counts, and an alert with no lead time is never upcoming.
    #[test]
    fn upcoming_bounds() {
        let now = now();
        let starts = |starts: &[Timestamp]| {
            make_at(
                "Planned - Reroute",
                &[],
                starts.iter().map(|&start| period(start, None)).collect(),
            )
        };
        let second = SignedDuration::from_secs(1);
        assert_eq!(starts(&[now + HOUR]).upcoming_start(now), Some(now + HOUR));
        assert_eq!(starts(&[now + HOUR + second]).upcoming_start(now), None);
        assert_eq!(
            starts(&[now + HOUR, now + second, now + 2 * HOUR]).upcoming_start(now),
            Some(now + second)
        );
        let already = starts(&[now]);
        assert_eq!(already.upcoming_start(now), None);
        assert!(already.active(now));
        let no_lead = Alert {
            lead: SignedDuration::ZERO,
            ..starts(&[now + second])
        };
        assert!(!no_lead.visible(now));
        let huge_lead = Alert {
            lead: SignedDuration::MAX,
            ..starts(&[now + 100 * HOUR])
        };
        assert!(huge_lead.visible(now));
    }

    // --- coming up ------------------------------------------------------------------

    /// One day.
    const DAY: SignedDuration = SignedDuration::from_hours(24);

    /// A planned alert on `scopes` with a period of an hour at each of `starts`.
    fn starting(header: &str, scopes: &[Scope], starts: &[Timestamp]) -> Alert {
        Alert {
            header: header.to_owned(),
            ..make_at(
                "Planned - Reroute",
                scopes,
                starts.iter().map(|&s| period(s, Some(s + HOUR))).collect(),
            )
        }
    }

    /// The next start is after now and at most at the end of the horizon, both ends
    /// exact to the second, whatever the lead time.
    #[test]
    fn next_start_bounds() {
        let now = now();
        let until = now + 7 * DAY;
        let second = SignedDuration::from_secs(1);
        let next = |start: Timestamp| starting("x", &[], &[start]).next_start(now, until);
        assert_eq!(next(until), Some(until));
        assert_eq!(next(until - second), Some(until - second));
        assert_eq!(next(until + second), None);
        assert_eq!(next(now + second), Some(now + second));
        // Starting right now, it's under way.
        assert_eq!(next(now), None);
        let no_lead = Alert {
            lead: SignedDuration::ZERO,
            ..starting("x", &[], &[now + 3 * DAY])
        };
        assert_eq!(no_lead.next_start(now, until), Some(now + 3 * DAY));
    }

    /// An alert under way isn't coming up, even if another of its periods starts
    /// within the horizon; one whose period has ended is, at its next period. An alert
    /// without periods is always under way.
    #[test]
    fn next_start_skips_alerts_under_way() {
        let now = now();
        let until = now + 7 * DAY;
        let under_way = make_at(
            "Planned - Reroute",
            &[],
            vec![
                period(now - HOUR, Some(now + HOUR)),
                period(now + DAY, None),
            ],
        );
        assert_eq!(under_way.next_start(now, until), None);
        let open_ended = make_at("Planned - Reroute", &[], vec![period(now - DAY, None)]);
        assert_eq!(open_ended.next_start(now, until), None);
        let ended = make_at(
            "Planned - Reroute",
            &[],
            vec![period(now - DAY, Some(now - HOUR)), period(now + DAY, None)],
        );
        assert_eq!(ended.next_start(now, until), Some(now + DAY));
        assert_eq!(
            make_at("Delays", &[], Vec::new()).next_start(now, until),
            None
        );
    }

    /// A recurring alert, here every day for a year in an order the feed may give, is
    /// listed once, at its next start.
    #[test]
    fn recurring_alert_listed_once() {
        let now = now();
        let starts: Vec<Timestamp> = (1..=365_i32).rev().map(|n| now + n * DAY - HOUR).collect();
        let nightly = starting("nightly", &[route("7")], &starts);
        let all = [nightly];
        let found = upcoming(&all, now, now + 7 * DAY, None, &[], None);
        assert_eq!(
            found,
            [Upcoming {
                start: now + DAY - HOUR,
                alert: &all[0]
            }]
        );
    }

    /// Alerts coming up are in order of their next start; at the same start, urgent
    /// ones come first, then the others by kind, then by header. Each tie-break is one
    /// the order of the others wouldn't give: the urgent kind sorts after "Planned",
    /// and the reduced service's header sorts before the planned work's.
    #[test]
    fn upcoming_order() {
        let now = now();
        let at = |days: i32| now + days * DAY;
        let of_kind = |kind: &str, header: &str| Alert {
            kind: kind.to_owned(),
            ..starting(header, &[route("6")], &[at(2)])
        };
        let all = [
            starting("n later", &[route("6")], &[at(3)]),
            of_kind("Reduced Service", "c reduced"),
            starting("n planned", &[route("6")], &[at(2)]),
            starting("m planned", &[route("6")], &[at(2)]),
            of_kind("Suspended", "z suspended"),
            starting("first", &[route("6")], &[at(5), at(1)]),
        ];
        assert!(all[4].urgent() && !all[1].urgent() && !all[2].urgent());
        let found = upcoming(&all, now, at(7), None, &[], None);
        let headers: Vec<&str> = found.iter().map(|u| u.alert.header.as_str()).collect();
        assert_eq!(
            headers,
            [
                "first",
                "z suspended",
                "m planned",
                "n planned",
                "c reduced",
                "n later"
            ]
        );
        assert_eq!(found[0].start, at(1));
    }

    /// For a station or lines, the alerts coming up are those [`relevant`] would
    /// group, at the station, line-wide or elsewhere, in the directions asked for; for
    /// the whole system, all of them, whatever their scope.
    #[test]
    fn upcoming_scope() {
        let now = now();
        let soon = [now + DAY];
        let south = Some(Direction::South);
        let all = [
            starting("here", &[scope(Some("6"), Some("626"), None)], &soon),
            starting("here, any route", &[scope(None, Some("626"), None)], &soon),
            starting("line", &[route("6")], &soon),
            starting("elsewhere", &[scope(Some("6"), Some("621"), south)], &soon),
            starting("other line", &[route("A")], &soon),
            starting("stop only", &[scope(None, Some("A20"), None)], &soon),
            starting(
                "north",
                &[scope(Some("6"), None, Some(Direction::North))],
                &soon,
            ),
        ];
        let headers = |routes: Option<&[&str]>, stop_ids: &[&str], direction| {
            upcoming(&all, now, now + 7 * DAY, routes, stop_ids, direction)
                .iter()
                .map(|u| u.alert.header.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            headers(Some(&["4", "6"]), &["626"], None),
            ["elsewhere", "here", "here, any route", "line", "north"]
        );
        assert_eq!(
            headers(Some(&["6"]), &["626"], south),
            ["elsewhere", "here", "here, any route", "line"]
        );
        assert_eq!(
            headers(Some(&["6"]), &[], None),
            ["elsewhere", "here", "line", "north"]
        );
        assert_eq!(headers(None, &["626"], south).len(), all.len());

        // Merged for several stations, each alert comes once, in the same order.
        let at = |routes: &[&str], stop_ids: &[&str], direction| {
            upcoming(&all, now, now + 7 * DAY, Some(routes), stop_ids, direction)
        };
        let merged = merge_upcoming([
            at(&["6"], &["626"], south),
            at(&["A"], &["A20"], None),
            at(&["6"], &["621"], Some(Direction::North)),
        ]);
        let headers: Vec<&str> = merged.iter().map(|u| u.alert.header.as_str()).collect();
        assert_eq!(
            headers,
            [
                "elsewhere",
                "here",
                "here, any route",
                "line",
                "north",
                "other line",
                "stop only"
            ]
        );
        assert_eq!(
            merge_upcoming([at(&["6"], &["626"], south)]),
            at(&["6"], &["626"], south)
        );
    }

    // --- relevance (ALR-5) ---------------------------------------------------------

    /// Index of skipped stops downtown at 86 St, in [`all`].
    const SKIP_HERE_DOWNTOWN: usize = 0;
    /// Index of a stair closure at 86 St, in [`all`].
    const STAIRS_HERE: usize = 1;
    /// Index of delays on the whole 6, in [`all`].
    const LINE_DELAY: usize = 2;
    /// Index of skipped stops at another 6 station, in [`all`].
    const SKIP_ELSEWHERE: usize = 3;
    /// Index of delays on the A, in [`all`].
    const OTHER_LINE: usize = 4;
    /// Index of a reroute at 86 St in five hours, in [`all`].
    const FUTURE_HERE: usize = 5;

    /// The alerts the relevance tests choose from, indexed by the constants above.
    fn all() -> Vec<Alert> {
        let south = Some(Direction::South);
        vec![
            make(
                "Planned - Stops Skipped",
                "skip here",
                &[scope(Some("6"), Some("626"), south)],
            ),
            make(
                "Station Notice",
                "stairs",
                &[scope(Some("6"), Some("626"), None)],
            ),
            make("Delays", "line delay", &[route("6")]),
            make(
                "Planned - Stops Skipped",
                "elsewhere",
                &[scope(Some("6"), Some("621"), south)],
            ),
            make("Delays", "A delay", &[route("A")]),
            make_at(
                "Planned - Reroute",
                &[scope(Some("6"), Some("626"), None)],
                vec![period(now() + 5 * HOUR, None)],
            ),
        ]
    }

    /// ALR-5: the three groups, flags only for service changes, and urgent alerts first
    /// on the board.
    #[test]
    fn relevant_groups() {
        let all = all();
        let rel = relevant(&all, now(), &["4", "5", "6"], &["626"], None);
        assert_eq!(rel.here, [&all[SKIP_HERE_DOWNTOWN], &all[STAIRS_HERE]]);
        assert_eq!(rel.line, [&all[LINE_DELAY]]);
        assert_eq!(rel.elsewhere, [&all[SKIP_ELSEWHERE]]);
        // Only service changes flag a direction; a stair closure doesn't.
        assert_eq!(rel.flagged_directions, HashSet::from([Direction::South]));
        // Urgent first on the board.
        assert_eq!(
            rel.board_alerts(),
            [
                &all[LINE_DELAY],
                &all[SKIP_HERE_DOWNTOWN],
                &all[STAIRS_HERE]
            ]
        );
        assert!(!rel.here.contains(&&all[FUTURE_HERE]));
    }

    /// ALR-5: the alerts of several stations, merged, have each alert once, in the
    /// first group it's in for any of them, each group in display order, and no
    /// direction flagged; one station's, merged alone, are as they were but for flags.
    #[test]
    fn merged_alerts() {
        let all = all();
        let lex = relevant(&all, now(), &["4", "5", "6"], &["626"], None);
        // At 68 St, the 6's stops skipped there are here; those at 86 St elsewhere.
        let hunter = relevant(&all, now(), &["6", "A"], &["621"], None);
        assert_eq!(hunter.here, [&all[SKIP_ELSEWHERE]]);
        assert!(hunter.elsewhere.contains(&&all[SKIP_HERE_DOWNTOWN]));
        let merged = Relevant::merge(&[lex.clone(), hunter], now());
        assert_eq!(
            merged.here,
            [
                &all[SKIP_ELSEWHERE],
                &all[SKIP_HERE_DOWNTOWN],
                &all[STAIRS_HERE]
            ]
        );
        assert_eq!(merged.line, [&all[OTHER_LINE], &all[LINE_DELAY]]);
        assert!(merged.elsewhere.is_empty(), "{:?}", merged.elsewhere);
        assert!(merged.flagged_directions.is_empty());
        let mut alone = Relevant::merge(std::slice::from_ref(&lex), now());
        alone.flagged_directions.clone_from(&lex.flagged_directions);
        assert_eq!(alone, lex);
        assert_eq!(Relevant::merge(&[], now()), Relevant::default());
    }

    /// The headers of `alerts`, in order.
    fn headers<'a>(alerts: &[&'a Alert]) -> Vec<&'a str> {
        alerts.iter().map(|alert| alert.header.as_str()).collect()
    }

    /// For a train: alerts at the stops ahead of it are here, as at a station, and so is
    /// a service change under way at a stop it passes by, wherever along the trip; not
    /// one that hasn't started, or doesn't change service there, or only names stops
    /// behind it, all of which are elsewhere. Another direction's are left out.
    #[test]
    fn relevant_to_a_train() {
        let south = Some(Direction::South);
        let at = |stop_id: &str| scope(Some("F"), Some(stop_id), south);
        let skipped = "Planned - Stops Skipped";
        let alerts = [
            make(skipped, "past stops skipped", &[at("F23"), at("F25")]),
            make("Station Notice", "stairs ahead", &[at("F24")]),
            make("Station Notice", "stairs at a skipped stop", &[at("F25")]),
            make(skipped, "made and skipped", &[at("F18"), at("F27")]),
            make(skipped, "behind and skipped", &[at("F14"), at("F26")]),
            make(skipped, "passed", &[at("F18")]),
            make(skipped, "skipped behind it", &[at("F12"), at("F16")]),
            make(
                skipped,
                "uptown",
                &[scope(Some("F"), Some("F23"), Some(Direction::North))],
            ),
            make(
                skipped,
                "another line",
                &[scope(Some("G"), Some("F23"), south)],
            ),
            make("Delays", "whole line", &[route("F")]),
            Alert {
                header: "soon".to_owned(),
                ..make_at(
                    skipped,
                    &[at("F23")],
                    vec![period(now() + SignedDuration::from_mins(5), None)],
                )
            },
            // What matches is behind the train; the stop it skips is another line's, the
            // other direction's, or any line's.
            make(
                skipped,
                "a stop of another line, uptown",
                &[
                    at("F18"),
                    scope(Some("G"), Some("F23"), south),
                    scope(Some("F"), Some("F23"), Some(Direction::North)),
                ],
            ),
            make(
                skipped,
                "a stop of no route",
                &[at("F18"), scope(None, Some("F23"), south)],
            ),
        ];
        let ahead = ["F20", "F21", "F24", "F27", "D43"];
        let train = |passed: &[&str]| {
            let rel = relevant_to_train(&alerts, now(), "F", south, &ahead, passed);
            assert!(rel.flagged_directions.is_empty());
            assert_eq!(headers(&rel.line), ["whole line"]);
            (headers(&rel.here), headers(&rel.elsewhere))
        };
        let here = [
            "behind and skipped",
            "made and skipped",
            "past stops skipped",
            "stairs ahead",
        ];
        let elsewhere = [
            "a stop of another line, uptown",
            "a stop of no route",
            "passed",
            "skipped behind it",
            "stairs at a skipped stop",
            "soon",
        ];
        assert_eq!(train(&["F15", "F18"]), (here.to_vec(), elsewhere.to_vec()));
        // The same with no passed stops known, as when the train was just picked.
        assert_eq!(train(&[]), (here.to_vec(), elsewhere.to_vec()));
    }

    /// Which stops are behind a train, told by the trip's stop IDs on the same line:
    /// up or down, whichever way they run; between the last stop passed and the next
    /// one, it's being passed by now. On a line the trip shows no order on, or with an ID
    /// that isn't like the MTA's, it can't be told.
    #[test]
    fn stops_behind_a_train() {
        for (stop_id, ahead, passed, behind) in [
            ("F16", &["F20", "F21"][..], &["F15", "F18"][..], Some(true)),
            ("F15", &["F20", "F21"], &["F15", "F18"], Some(true)),
            ("F19", &["F20", "F21"], &["F15", "F18"], Some(false)),
            ("F23", &["F20", "F24"], &["F15", "F18"], Some(false)),
            ("F39", &["F20", "F24"], &[], Some(false)),
            ("F18", &["F20", "F24"], &[], Some(true)),
            // Uptown, and the M, whose IDs run the other way.
            ("F23", &["F20", "F18"], &[], Some(true)),
            ("F16", &["F20", "F18"], &[], Some(false)),
            ("M18", &["M16", "M14"], &[], Some(true)),
            ("M12", &["M16", "M14"], &[], Some(false)),
            // On to another line, and back, as an A by way of the F.
            ("A24", &["D15", "A41", "A42"], &["A15"], Some(false)),
            ("A12", &["D15", "A41", "A42"], &["A15"], Some(true)),
            ("A12", &["D15", "D16"], &["A14", "A15"], Some(true)),
            ("A24", &["D15", "D16"], &["A14", "A15"], Some(false)),
            // One stop on the line, none, or out of order: no telling.
            ("A12", &["A41"], &[], None),
            ("B04", &["F20", "F24"], &["F18"], None),
            ("H02", &["H04", "H12", "H11"], &[], None),
            ("F18", &["F20", "F21", "F20"], &[], None),
            ("F18", &["F20", "F21"], &["F20"], None),
            ("626", &["627", "628"], &[], Some(true)),
            ("626", &["", "é", "627"], &["6é"], None),
            ("", &["F20", "F24"], &["F18"], None),
            ("é1", &["é2", "é3"], &[], Some(true)),
        ] {
            assert_eq!(
                Along::new(ahead, passed).is_behind(stop_id),
                behind,
                "{stop_id}, ahead {ahead:?}, passed {passed:?}"
            );
        }
    }

    /// An alert whose stops are behind the train, but for some on a line that the trip
    /// shows nothing of, is behind it, as in the MTA's of December 23, 2026: the F's
    /// closure around York St, for an F in Queens, on its way from Woodhaven Blvd. With a
    /// stop skipped ahead or just now, it isn't; and with nothing but stops that can't be
    /// told, it's shown, as it may be ahead.
    #[test]
    fn alerts_wholly_behind_a_train() {
        let north = Some(Direction::North);
        let ahead = ["G09", "G08", "F07", "F06", "F05", "F02", "F01"];
        let york_st = ["A41", "F18", "F16", "F15", "F14", "D21", "D20"];
        for (stops, passed, here) in [
            (&york_st[..], &[][..], false),
            (&york_st[..], &["F12", "F11", "G10"], false),
            (&["A41", "D21"], &[], true),
            (&["A41", "D21"], &["A41", "D21"], false),
            (&["A41", "D21"], &["D21"], false),
            // 169 St (`F03`), which this train skips.
            (&["F18", "A41", "F03"], &[], true),
            (&["F18", "F03"], &[], true),
            (&["F18"], &[], false),
        ] {
            let scopes: Vec<Scope> = stops
                .iter()
                .map(|stop| scope(Some("F"), Some(stop), north))
                .collect();
            let alerts = [make("Planned - Reroute", "closure", &scopes)];
            let rel = relevant_to_train(&alerts, now(), "F", north, &ahead, passed);
            let case = format!("{stops:?}, passed {passed:?}");
            assert_eq!(rel.here.len(), usize::from(here), "{case}");
            assert_eq!(rel.elsewhere.len(), usize::from(!here), "{case}");
        }
    }

    /// A trip that lists one stop over and over, as an untrusted feed can, is matched
    /// against each scope of the alerts once for each platform, not for each time it's
    /// listed.
    #[test]
    fn repeated_stops_are_matched_once() {
        let scopes: Vec<Scope> = (0..500)
            .map(|i| scope(Some("F"), Some(&format!("X{i}")), None))
            .collect();
        let alerts = [make("Planned - Stops Skipped", "long", &scopes)];
        let ahead: Vec<&str> = ["F20", "F21"].into_iter().cycle().take(20_000).collect();
        COMPARED.with(|compared| compared.set(0));
        let rel = relevant_to_train(&alerts, now(), "F", None, &ahead, &ahead);
        assert_eq!(rel.here.len(), 1);
        assert_eq!(COMPARED.with(std::cell::Cell::get), 2 * 500);
    }

    /// ALR-5: alerts for the other direction are left out.
    #[test]
    fn relevant_respects_direction() {
        let all = all();
        let rel = relevant(&all, now(), &["6"], &["626"], Some(Direction::North));
        assert!(!rel.here.contains(&&all[SKIP_HERE_DOWNTOWN]));
        assert!(!rel.elsewhere.contains(&&all[SKIP_ELSEWHERE]));
        assert!(rel.flagged_directions.is_empty());
    }

    /// ALR-5: alerts for other lines are left out, even at the station.
    #[test]
    fn relevant_respects_lines() {
        let all = all();
        let rel = relevant(&all, now(), &["L"], &["626"], None);
        assert!(rel.here.is_empty() && rel.line.is_empty() && rel.elsewhere.is_empty());
    }

    /// ALR-5: a service change at the station with no direction flags both.
    #[test]
    fn station_wide_service_change_flags_both_directions() {
        let suspended = [make(
            "Planned - Part Suspended",
            "text",
            &[scope(Some("7"), Some("701"), None)],
        )];
        let rel = relevant(&suspended, now(), &["7"], &["701"], None);
        assert_eq!(
            rel.flagged_directions,
            HashSet::from([Direction::North, Direction::South])
        );
        // With one direction asked for, only that one.
        let rel = relevant(&suspended, now(), &["7"], &["701"], Some(Direction::South));
        assert_eq!(rel.flagged_directions, HashSet::from([Direction::South]));
    }

    /// ALR-5: an alert here that hasn't started yet is listed but flags nothing.
    #[test]
    fn upcoming_alert_here_flags_nothing() {
        let soon = [make_at(
            "Planned - Part Suspended",
            &[scope(Some("7"), Some("701"), None)],
            vec![period(now() + SignedDuration::from_mins(30), None)],
        )];
        let rel = relevant(&soon, now(), &["7"], &["701"], None);
        assert_eq!(rel.here.len(), 1);
        assert!(rel.flagged_directions.is_empty());
    }

    /// ALR-5: only the matching scopes count: the stop of another route's scope doesn't
    /// make an alert "here", and a scope with no route matches every line.
    #[test]
    fn matching_scopes() {
        let alerts = [
            make(
                "Delays",
                "other route here",
                &[scope(Some("Q"), Some("626"), None), route("6")],
            ),
            make(
                "Station Notice",
                "no route",
                &[scope(None, Some("626"), None)],
            ),
            make(
                "Delays",
                "stop only elsewhere",
                &[scope(None, Some("101"), None)],
            ),
            make("Delays", "nothing", &[scope(None, None, None)]),
        ];
        let rel = relevant(&alerts, now(), &["6"], &["626"], None);
        assert_eq!(rel.here, [&alerts[1]]);
        assert_eq!(rel.line, [&alerts[0]]);
        assert_eq!(rel.elsewhere, Vec::<&Alert>::new());
    }

    /// ALR-5: without a station, alerts at stops are "elsewhere"; routes match in any
    /// case.
    #[test]
    fn lines_without_station() {
        let all = all();
        let rel = relevant(&all, now(), &["6"], &[], None);
        assert_eq!(rel.here, Vec::<&Alert>::new());
        assert_eq!(rel.line, [&all[LINE_DELAY]]);
        assert_eq!(
            rel.elsewhere,
            [
                &all[SKIP_ELSEWHERE],
                &all[SKIP_HERE_DOWNTOWN],
                &all[STAIRS_HERE]
            ]
        );
        assert_eq!(
            relevant(&all, now(), &["a"], &[], None).line,
            [&all[OTHER_LINE]]
        );
    }

    /// ALR-5: groups are sorted urgent first, then active before upcoming, then by kind,
    /// then by header.
    #[test]
    fn sort_order() {
        let soon = vec![period(now() + SignedDuration::from_mins(5), None)];
        let alerts = [
            make("Planned - Reroute", "b", &[route("6")]),
            make_at("Delays", &[route("6")], soon.clone()),
            make("Planned - Reroute", "a", &[route("6")]),
            make_at("Planned - Express to Local", &[route("6")], soon),
            make("Delays", "z", &[route("6")]),
            make("Planned - Express to Local", "c", &[route("6")]),
        ];
        let rel = relevant(&alerts, now(), &["6"], &[], None);
        let order: Vec<(&str, &str, bool)> = rel
            .line
            .iter()
            .map(|a| (a.kind.as_str(), a.header.as_str(), a.active(now())))
            .collect();
        assert_eq!(
            order,
            [
                ("Delays", "z", true),
                ("Delays", "text", false),
                ("Planned - Express to Local", "c", true),
                ("Planned - Reroute", "a", true),
                ("Planned - Reroute", "b", true),
                ("Planned - Express to Local", "text", false),
            ]
        );
    }

    // --- board routes (ALR-6) ------------------------------------------------------

    /// An arrival of `route`.
    fn arrival(route: &str) -> Arrival {
        Arrival {
            route: route.to_owned(),
            express: false,
            direction: Direction::North,
            headsign: "?",
            platform: "635".to_owned(),
            time: now(),
            trip_id: None,
            likely_ghost: false,
        }
    }

    /// ALR-6: the lines asked for, or the station's routes plus those of the trains on
    /// the board.
    #[test]
    fn board_routes_rule() {
        let strings = |routes: &[&str]| routes.iter().map(|&r| r.to_owned()).collect::<Vec<_>>();
        let station = strings(&["4", "5", "6"]);
        let arrivals = [arrival("6"), arrival("Q"), arrival("4"), arrival("Q")];
        assert_eq!(board_routes(&[], &station, &arrivals), ["4", "5", "6", "Q"]);
        assert_eq!(
            board_routes(&strings(&["6", "6"]), &station, &arrivals),
            ["6"]
        );
        assert_eq!(board_routes(&[], &station, &[]), ["4", "5", "6"]);
    }

    /// ALR-6: duplicates are removed in linear time, so a hostile feed with a great
    /// many trains at the station can't stall the board.
    #[test]
    fn board_routes_in_linear_time() {
        let arrivals: Vec<Arrival> = (0..100_000).map(|i| arrival(&i.to_string())).collect();
        let start = Instant::now();
        let routes = board_routes(&[], &[], &arrivals);
        assert_eq!(routes.len(), 100_000);
        assert_eq!(routes[99_999], "99999");
        let elapsed = start.elapsed();
        assert!(elapsed < Duration::from_secs(5), "took {elapsed:?}");
    }

    // --- disruptions (ALR-7) -------------------------------------------------------

    /// ALR-7: only urgent alerts under way.
    #[test]
    fn disruptions_rule() {
        let all = all();
        assert_eq!(
            disruptions(&all, now()),
            [&all[OTHER_LINE], &all[LINE_DELAY]]
        );
        let soon = [make_at(
            "Delays",
            &[route("6")],
            vec![period(now() + SignedDuration::from_mins(5), None)],
        )];
        assert_eq!(disruptions(&soon, now()), Vec::<&Alert>::new());
    }

    // --- caching (ALR-8) -----------------------------------------------------------

    /// Delays on the 6, as fetched.
    fn fetched() -> Vec<Alert> {
        vec![make("Delays", "line delay", &[route("6")])]
    }

    /// ALR-8: a second call within the interval doesn't fetch again.
    #[test]
    fn cache_caches() {
        let start = Instant::now();
        let mut cache = AlertCache::new();
        let mut calls = 0;
        let mut fetch = || {
            calls += 1;
            Ok(fetched())
        };
        assert_eq!(cache.get(start, &mut fetch), Some(&fetched()[..]));
        let almost = start + REFRESH_EVERY.checked_sub(Duration::from_millis(1)).unwrap();
        assert_eq!(cache.get(almost, &mut fetch), Some(&fetched()[..]));
        assert_eq!(calls, 1);
        assert_eq!(cache.error(), None);
    }

    /// ALR-8: after the interval, alerts are fetched again.
    #[test]
    fn cache_refetches_after_interval() {
        let start = Instant::now();
        let mut cache = AlertCache::new();
        cache.get(start, || Ok(Vec::new()));
        assert_eq!(
            cache.get(start + REFRESH_EVERY, || Ok(fetched())),
            Some(&fetched()[..])
        );
    }

    /// ALR-8: a failed fetch keeps the last good copy and says why.
    #[test]
    fn cache_keeps_last_good_copy() {
        let start = Instant::now();
        let mut cache = AlertCache::new();
        cache.get(start, || Ok(fetched()));
        let later = start + REFRESH_EVERY;
        assert_eq!(
            cache.get(later, || Err(FetchError::NoConnection)),
            Some(&fetched()[..])
        );
        assert_eq!(cache.error(), Some(&FetchError::NoConnection));
        // The failure didn't restart the interval: the next call tries again, and a
        // success clears the error.
        let mut calls = 0;
        cache.get(later + Duration::from_secs(1), || {
            calls += 1;
            Ok(Vec::new())
        });
        assert_eq!(calls, 1);
        assert_eq!(cache.error(), None);
    }

    /// ALR-8: when no fetch has ever succeeded, there are no alerts, only the reason.
    #[test]
    fn cache_first_failure() {
        let mut cache = AlertCache::new();
        assert_eq!(
            cache.get(Instant::now(), || Err(FetchError::TimedOut)),
            None
        );
        assert_eq!(cache.error(), Some(&FetchError::TimedOut));
        assert_eq!(cache.error().unwrap().to_string(), "timed out");
    }

    /// ALR-1: the feed's address.
    #[test]
    fn url() {
        assert_eq!(
            URL,
            "https://api-endpoint.mta.info/Dataservice/mtagtfsfeeds/camsys%2Fsubway-alerts.json"
        );
    }
}
