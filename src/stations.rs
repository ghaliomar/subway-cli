//! Subway stations: the bundled station list, and finding a station from what a user
//! types.
//!
//! # Platforms and complexes
//!
//! The MTA publishes its stations as one row per **platform**: a GTFS stop ID such as
//! `635` or `L08`, the routes that normally stop there, and the text on the platform's
//! signs for each direction. Realtime arrivals are reported per platform, by stop ID.
//!
//! Riders don't think in platforms. 14 St-Union Sq is one place, but in the data it is
//! three platforms on three different lines: `635` (4 5 6), `L03` (L) and `R20`
//! (N Q R W). Platforms that riders can walk between without leaving the system share a
//! *Complex ID*, and a [`Complex`] groups them. "Station" in anything a user reads means
//! a complex.
//!
//! The data is the MTA's "Subway Stations" dataset, compiled into the binary from
//! `data/stations.csv`.
//!
//! # Finding a station
//!
//! Users type station names loosely: "14th street union sq", "bedfrod av", "86 st
//! lex". The MTA's names are abbreviated and punctuated ("14 St-Union Sq", "Bedford
//! Av"), and one name often belongs to several stations: there are six 86 Sts, on
//! different lines. So finding a station takes three steps:
//!
//! - [`normalize`] reduces queries and names to the same lowercase, abbreviated words,
//!   so that "14th Street" and "14 St" compare equal.
//! - [`search`] scores every complex by how well the query's words match the words of
//!   its name, and of its line names, routes and borough. It accepts prefixes ("lex")
//!   and tolerates typos.
//! - [`resolve`] decides what the user meant. A stop ID names its complex directly.
//!   Otherwise the best search results are either one clear match, or several
//!   near-equal ones for the user to choose between ([`Resolution`]).
//!   [`resolve_preferring`] does it for someone who has also said which line they
//!   mean, as with `-l`, which tells same-named stations apart.
//!
//! Scores are computed in a fixed order, down to the last bit
//! ([`fuzzy::ratio`](crate::fuzzy::ratio) and a compensated sum), because results
//! within one point of the best count as ties: a last-bit difference could change
//! which station a query finds.
//!
//! # Directions
//!
//! Each platform carries the sign text for both [railroad directions](crate::direction)
//! ([`Platform::label`]), such as "Manhattan" and "Canarsie - Rockaway Parkway" at
//! Bedford Av. That text is what riders recognize, so it's what the board shows.
//!
//! The MTA's own labels are often generic ("Uptown", "Outbound"), so the labels come
//! from a hand-maintained table, `data/direction-labels.tsv`, also compiled in
//! ([`parse_label_table`]). A platform the table doesn't list keeps the labels in the
//! station list.
//!
//! # Accessibility
//!
//! The MTA's data also says whether each platform is accessible to riders who need
//! step-free access, and in which railroad direction ([`Accessibility`]). Like the
//! labels, it's per platform, so a complex can be accessible on some lines and not
//! others ([`Complex::access`]). It says how the station was built: whether an
//! elevator is working today is another matter, which the data doesn't cover.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

use crate::direction::Direction;

/// The MTA "Subway Stations" dataset, one row per platform (STN-1).
const STATIONS_CSV: &str = include_str!("../data/stations.csv");

/// The hand-maintained direction labels, by stop ID (STN-1).
const DIRECTION_LABELS_TSV: &str = include_str!("../data/direction-labels.tsv");

/// All complexes, built from [`STATIONS_CSV`] and [`DIRECTION_LABELS_TSV`] the first
/// time they're needed.
static COMPLEXES: LazyLock<Vec<Complex>> = LazyLock::new(|| {
    let labels = parse_label_table(DIRECTION_LABELS_TSV)
        .unwrap_or_else(|error| panic!("data/direction-labels.tsv: {error}"));
    load_complexes(STATIONS_CSV, &labels)
});

/// One platform: a row of the station list, identified by its GTFS stop ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Platform {
    /// GTFS stop ID, such as `635` or `L08`. Realtime feeds report arrivals by this ID.
    pub stop_id: String,
    /// The platform's own stop name, such as "14 St-Union Sq".
    pub name: String,
    /// The MTA's name for the line the platform is on, such as "Lexington Av".
    pub line: String,
    /// Routes that normally stop here in the daytime, such as `["4", "5", "6"]`.
    pub routes: Vec<String>,
    /// Sign text for trains going railroad north. May be empty.
    pub north_label: String,
    /// Sign text for trains going railroad south. May be empty.
    pub south_label: String,
    /// Whether riders who need step-free access can use the platform.
    pub accessibility: Accessibility,
}

/// Whether a platform is accessible to riders who need step-free access, as the MTA's
/// station data says, in its `ADA`, `ADA Northbound`, `ADA Southbound` and `ADA Notes`
/// columns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accessibility {
    /// What the `ADA` column says, with the direction columns for a platform that's
    /// partly accessible; `None` if it isn't one of the values the MTA documents.
    pub access: Option<Access>,
    /// Whether it's accessible for trains going railroad north, from `ADA Northbound`,
    /// or `None` if that isn't 0 or 1.
    pub north: Option<bool>,
    /// Whether it's accessible for trains going railroad south, from `ADA Southbound`,
    /// or `None` if that isn't 0 or 1.
    pub south: Option<bool>,
    /// The MTA's notes, which say which way a platform accessible in one direction only
    /// is accessible, such as "Uptown local only"; empty if there are none.
    pub notes: String,
}

impl Accessibility {
    /// The accessibility given by the station list's `ADA`, `ADA Northbound` and `ADA
    /// Southbound` values, and its `notes`.
    ///
    /// The MTA's data dictionary says `ADA` is 0 if the station is not accessible, 1 if
    /// it's fully accessible and 2 if it's partially accessible, and the direction
    /// columns are 1 for a direction it's fully accessible in and 0 otherwise. `ADA`
    /// decides: the direction columns only say how a partly accessible platform is
    /// accessible, when exactly one of them is 1.
    ///
    /// ```
    /// use subway::stations::{Access, Accessibility};
    ///
    /// let access = |ada, north, south| Accessibility::new(ada, north, south, "").access;
    /// assert_eq!(access("1", "1", "1"), Some(Access::Accessible));
    /// assert_eq!(access("2", "0", "1"), Some(Access::SouthOnly));
    /// assert_eq!(access("2", "", ""), Some(Access::Partial));
    /// assert_eq!(access("0", "0", "0"), Some(Access::No));
    /// assert_eq!(access("", "", ""), None);
    /// ```
    #[must_use]
    pub fn new(ada: &str, north: &str, south: &str, notes: &str) -> Self {
        let direction = |value: &str| match value.trim() {
            "0" => Some(false),
            "1" => Some(true),
            _ => None,
        };
        let (north, south) = (direction(north), direction(south));
        let access = match ada.trim() {
            "0" => Some(Access::No),
            "1" => Some(Access::Accessible),
            "2" => Some(match (north, south) {
                (Some(true), Some(false)) => Access::NorthOnly,
                (Some(false), Some(true)) => Access::SouthOnly,
                _ => Access::Partial,
            }),
            _ => None,
        };
        Accessibility {
            access,
            north,
            south,
            notes: notes.trim().to_owned(),
        }
    }
}

/// How accessible a platform, or a whole complex, is to riders who need step-free
/// access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Accessible in both directions.
    Accessible,
    /// Accessible only for trains going railroad north (↑ on the board).
    NorthOnly,
    /// Accessible only for trains going railroad south (↓ on the board).
    SouthOnly,
    /// Partly accessible: for a platform, in a way the MTA's direction columns don't
    /// say; for a complex, accessible in different ways on different platforms.
    Partial,
    /// Not accessible.
    No,
}

impl Access {
    /// Whether some riders who need step-free access can use it: in at least one
    /// direction, or partly.
    #[must_use]
    pub fn is_accessible(self) -> bool {
        self != Access::No
    }
}

impl Platform {
    /// The sign text for trains leaving this platform in `direction` (STN-9).
    ///
    /// Empty when the platform has no such sign, which is usually the onward direction
    /// at the end of a line.
    #[must_use]
    pub fn label(&self, direction: Direction) -> &str {
        match direction {
            Direction::North => &self.north_label,
            Direction::South => &self.south_label,
        }
    }
}

/// A station complex: the platforms that share an MTA Complex ID (STN-2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Complex {
    /// The MTA's Complex ID. Not shown to users, who see a platform's stop ID instead.
    pub id: String,
    /// The most common stop name among the platforms; ties go to the first platform.
    pub name: String,
    /// Borough name, such as "Manhattan", taken from the first platform.
    pub borough: String,
    /// The platforms, in the data file's order. Never empty.
    pub platforms: Vec<Platform>,
    /// Every route that stops at any platform, without duplicates, in first-seen order.
    pub routes: Vec<String>,
}

impl Complex {
    /// The stop ID that stands for the whole complex in user-facing text: the first
    /// platform's. Typing it resolves back to this complex.
    #[must_use]
    pub fn first_stop_id(&self) -> &str {
        &self.platforms[0].stop_id
    }

    /// The GTFS stop IDs of all platforms in the complex.
    pub fn stop_ids(&self) -> impl Iterator<Item = &str> {
        self.platforms.iter().map(|p| p.stop_id.as_str())
    }

    /// Whether one of the complex's platforms has this exact stop ID.
    #[must_use]
    pub fn has_stop(&self, stop_id: &str) -> bool {
        self.stop_ids().any(|id| id == stop_id)
    }

    /// Whether `route`, as riders name it, normally stops at one of the platforms.
    #[must_use]
    pub fn has_route(&self, route: &str) -> bool {
        self.routes.iter().any(|r| r == route)
    }

    /// What the complex is called where `routes`, as riders name them, normally stop: the
    /// name of their platforms there, or the whole complex's if those have several names, or
    /// none of `routes` stops there. A complex can join platforms of different names, and a
    /// rider who asks for the 6 at Brooklyn Bridge wouldn't know the J's Chambers St.
    #[must_use]
    pub fn name_for(&self, routes: &[&str]) -> &str {
        let theirs = |platform: &&Platform| {
            let mut stopping = platform.routes.iter();
            stopping.any(|route| routes.contains(&route.as_str()))
        };
        let platforms = self.platforms.iter().filter(theirs);
        let mut names = platforms.map(|platform| platform.name.as_str());
        match names.next() {
            Some(first) if names.all(|name| name == first) => first,
            _ => &self.name,
        }
    }

    /// A one-line description that tells same-named stations apart (STN-3): the name,
    /// routes, lines and borough.
    ///
    /// For example: `14 St-Union Sq [N Q R W L 4 5 6] — Broadway - Brighton, Canarsie,
    /// Lexington Av, Manhattan`.
    #[must_use]
    pub fn describe(&self) -> String {
        let mut lines: Vec<&str> = Vec::new();
        for p in &self.platforms {
            if !lines.contains(&p.line.as_str()) {
                lines.push(&p.line);
            }
        }
        format!(
            "{} [{}] — {}, {}",
            self.name,
            self.routes.join(" "),
            lines.join(", "),
            self.borough
        )
    }

    /// How accessible the complex is as a whole: its platforms' [`Access`] if they all
    /// have the same, [`Access::Partial`] if they differ, or `None` if they differ and
    /// one of them is unknown.
    #[must_use]
    pub fn access(&self) -> Option<Access> {
        let accesses: Vec<Option<Access>> = self
            .platforms
            .iter()
            .map(|p| p.accessibility.access)
            .collect();
        if accesses.iter().all(|&access| access == accesses[0]) {
            accesses[0]
        } else if accesses.contains(&None) {
            None
        } else {
            Some(Access::Partial)
        }
    }

    /// Whether riders who need step-free access can use at least one of its platforms,
    /// in at least one direction ([`Access::is_accessible`]).
    #[must_use]
    pub fn is_accessible(&self) -> bool {
        self.platforms
            .iter()
            .any(|p| p.accessibility.access.is_some_and(Access::is_accessible))
    }
}

/// Every station complex, in the order they first appear in the data.
#[must_use]
pub fn complexes() -> &'static [Complex] {
    &COMPLEXES
}

/// Every route that stops at some station, as riders name them, in the order riders
/// list them: numbers, then letters, then the SIR.
///
/// ```
/// use subway::stations::routes;
///
/// assert_eq!(routes().first(), Some(&"1"));
/// assert_eq!(routes().last(), Some(&"SIR"));
/// assert!(routes().contains(&"S"));
/// ```
#[must_use]
pub fn routes() -> &'static [&'static str] {
    &ROUTES
}

/// [`routes`], gathered from the stations the first time they're needed.
static ROUTES: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let mut routes: Vec<&'static str> = complexes()
        .iter()
        .flat_map(|complex| complex.routes.iter().map(String::as_str))
        .collect();
    routes.sort_by_key(|route| (route.len(), *route));
    routes.dedup();
    routes
});

/// The complex with a platform whose stop ID is `stop_id`, ignoring case.
#[must_use]
pub fn complex_for_stop(stop_id: &str) -> Option<&'static Complex> {
    let stop_id = stop_id.to_uppercase();
    complexes().iter().find(|c| c.has_stop(&stop_id))
}

/// Whether the line ends, for trains that way, at the stop of a realtime stop ID, with its
/// direction letter: whether its platform has no sign for that direction
/// ([`Platform::label`]).
///
/// ```
/// use subway::stations::is_line_end;
///
/// assert!(is_line_end("L01N"));
/// assert!(!is_line_end("L01S"));
/// assert!(!is_line_end("L02N"));
/// assert!(!is_line_end("nope"));
/// ```
#[must_use]
pub fn is_line_end(stop_id: &str) -> bool {
    LINE_ENDS.contains(stop_id)
}

/// The stop IDs for which [`is_line_end`] holds, gathered the first time they're needed.
static LINE_ENDS: LazyLock<HashSet<String>> = LazyLock::new(|| {
    let platforms = complexes().iter().flat_map(|complex| &complex.platforms);
    platforms
        .flat_map(|platform| {
            [Direction::North, Direction::South]
                .into_iter()
                .filter(|&way| platform.label(way).is_empty())
                .map(|way| format!("{}{}", platform.stop_id, way.letter()))
        })
        .collect()
});

/// The longest station query, in characters, including the spaces between words.
/// No station name comes close, and a longer query would be compared with every
/// station's words.
pub const MAX_QUERY: usize = 200;

/// Whether a query is too long to look up, before trimming or normalizing it.
pub(crate) fn query_too_long(query: &str) -> bool {
    query.chars().take(MAX_QUERY + 1).count() > MAX_QUERY
}

/// The most results [`search`] returns (STN-7).
pub const MAX_RESULTS: usize = 10;

/// The lowest score [`search`] keeps (STN-7). Below this, matches are mostly noise:
/// a single shared word such as "st", or a loose fuzzy match.
pub const MIN_SCORE: f64 = 70.0;

/// Bonus for a query that is exactly one of a complex's stop names, once normalized
/// (STN-7). Without it, "14 st" would tie the stations named 14 St with 14 St-Union
/// Sq, whose name contains the same words; with it, Union Sq drops out of the tie.
const EXACT_NAME_BONUS: f64 = 5.0;

/// A complex found by [`search`], with its score.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Match {
    /// The complex that matched.
    pub complex: &'static Complex,
    /// How well it matched, from 0 to 105: the mean word score (see [`search`]) plus
    /// a bonus for an exact name.
    pub score: f64,
}

/// What [`search`] compares a query with, for one complex (STN-5). All of it is
/// normalized.
#[derive(Debug)]
struct IndexEntry {
    /// The complex this entry describes.
    complex: &'static Complex,
    /// The platforms' stop names, for the exact-name bonus.
    names: BTreeSet<String>,
    /// The words of those names.
    name_words: BTreeSet<String>,
    /// The name words plus context: the words of the line names, the routes and the
    /// borough. Context lets "86 st lex" pick the 86 St on the Lexington Av line.
    all_words: BTreeSet<String>,
}

/// The search index, built from [`complexes`] the first time it's needed.
static INDEX: LazyLock<Vec<IndexEntry>> = LazyLock::new(|| {
    complexes()
        .iter()
        .map(|complex| {
            let names: BTreeSet<String> = complex
                .platforms
                .iter()
                .map(|p| normalize(&p.name))
                .collect();
            let name_words: BTreeSet<String> = names
                .iter()
                .flat_map(|n| n.split(' ').map(String::from))
                .collect();
            let lines = complex.platforms.iter().map(|p| normalize(&p.line));
            let routes = complex.routes.iter().map(|r| r.to_lowercase());
            let context: Vec<String> = lines
                .chain(routes)
                .chain([normalize(&complex.borough)])
                .collect();
            let mut all_words = name_words.clone();
            all_words.extend(
                context
                    .iter()
                    .flat_map(|c| c.split_whitespace().map(String::from)),
            );
            IndexEntry {
                complex,
                names,
                name_words,
                all_words,
            }
        })
        .collect()
});

/// Ranks station complexes against free text, best first (STN-7).
///
/// The query is [normalized](normalize) and split into words. Each word gets a score
/// from 0 to 100 against a complex's words (see below), and the complex's score is
/// the mean over the query's words, taken twice and averaged:
///
/// - against the words of its stop names, and
/// - against those plus its context: line names, routes and borough.
///
/// So name words count double, and context words like "lex", "6" or "queens" help to
/// tell same-named stations apart without outweighing the name. A query that equals
/// one of the complex's stop names gets a bonus of 5.
///
/// A query word scores against a set of words (STN-6):
///
/// - 100 if it is one of them;
/// - 0 if it's a number that isn't: "62" is no near miss for "86";
/// - 95 if it has two or more characters and starts one of them ("lex" for
///   "lexington");
/// - otherwise its best [`ratio`](crate::fuzzy::ratio) against any of them, which
///   forgives typos.
///
/// Results are sorted by score, ties in data order. At most [`MAX_RESULTS`] are kept,
/// then any under [`MIN_SCORE`] are dropped. An empty query or one longer than
/// [`MAX_QUERY`] characters finds nothing.
#[must_use]
pub fn search(query: &str) -> Vec<Match> {
    search_where(query, |_| true)
}

/// [`search`] among only the complexes that `keep` keeps: the others are left out
/// before the results are limited, so they don't take the places of those kept.
///
/// ```
/// use subway::stations::{Complex, search_where};
///
/// let accessible = search_where("86 st", Complex::is_accessible);
/// assert!(!accessible.is_empty());
/// assert!(accessible.iter().all(|found| found.complex.is_accessible()));
/// ```
#[must_use]
pub fn search_where(query: &str, keep: impl Fn(&Complex) -> bool) -> Vec<Match> {
    if query_too_long(query) {
        return Vec::new();
    }
    let query = normalize(query);
    if query.is_empty() {
        return Vec::new();
    }
    let words: Vec<&str> = query.split(' ').collect();
    let mut matches: Vec<Match> = INDEX
        .iter()
        .filter(|entry| keep(entry.complex))
        .map(|entry| {
            let mut score = 0.5 * mean_word_score(&words, &entry.name_words)
                + 0.5 * mean_word_score(&words, &entry.all_words);
            if entry.names.contains(&query) {
                score += EXACT_NAME_BONUS;
            }
            Match {
                complex: entry.complex,
                score,
            }
        })
        .collect();
    // A stable sort, so equal scores keep the data's order.
    matches.sort_by(|a, b| b.score.total_cmp(&a.score));
    matches.truncate(MAX_RESULTS);
    matches.retain(|m| m.score >= MIN_SCORE);
    matches
}

/// How far under the best score a result can be and still count as a tie in
/// [`resolve`] (STN-8). Scores this close mean the query doesn't really prefer one
/// station, so the user is asked to choose rather than shown the wrong board.
const TIE_MARGIN: f64 = 1.0;

/// What a query names: one complex, several, or none (STN-8).
#[derive(Debug, Clone, PartialEq)]
pub enum Resolution {
    /// Nothing matched.
    NotFound,
    /// The query names this complex.
    Found(&'static Complex),
    /// The query fits several complexes about equally well, such as "86 st", which
    /// is a station on six different lines. Best match first.
    Ambiguous(Vec<&'static Complex>),
}

/// Finds the complex a user means: by stop ID ("635", "l08") or by name ("union sq",
/// "86 st lex") (STN-8).
///
/// A query that is a platform's stop ID, ignoring case and surrounding spaces, names
/// that platform's complex. Otherwise the query is [searched](search) for, and every
/// result within one point of the best score is a candidate.
#[must_use]
pub fn resolve(query: &str) -> Resolution {
    if query_too_long(query) {
        return Resolution::NotFound;
    }
    if let Some(complex) = complex_for_stop(query.trim()) {
        return Resolution::Found(complex);
    }
    let results = search(query);
    let best = results.first().map_or(MIN_SCORE, |m| m.score);
    resolution(tied(&results, best))
}

/// [`resolve`] for a query that comes with more to tell stations apart, such as the lines
/// asked for: of the stations it could mean, those that `prefer` prefers. If it could
/// mean none of those, it's as [`resolve`] has it.
///
/// A stop ID still names its own station, preferred or not. Otherwise, the query could
/// mean:
///
/// - any station that [`resolve`] would choose or ask about, which come first, so a
///   station it would choose stays chosen if it's preferred; or failing those,
/// - any with a stop name that begins with the query's words, or has a part that does,
///   after a `-`, `/` or `(`. `atlantic av` names the L's Atlantic Av exactly, so that's
///   all [`resolve`] finds, but Atlantic Av-Barclays Ctr is called that too. Words that
///   are only somewhere in the name aren't enough: `court st` isn't Court Sq-23 St, and
///   `116 st` isn't Rockaway Park-Beach 116 St. The A stops there and, late at night, at
///   the B and C's 116 St too, which the station list doesn't say, so taking the first
///   for it could show the wrong board.
///
/// Nor is one chosen that fits as well as those [`resolve`] would ask about but is left
/// out of its list, which has room for [`MAX_RESULTS`], unless its name begins that way
/// too: a typo such as `park pace` fits dozens of stations a little. It can only be
/// listed, with other preferred ones.
///
/// ```
/// use subway::stations::{Resolution, resolve_preferring};
///
/// let on = |query, route| match resolve_preferring(query, |station| station.has_route(route)) {
///     Resolution::Found(station) => station.first_stop_id(),
///     other => panic!("{other:?}"),
/// };
/// assert_eq!(on("bergen st", "F"), "F20");
/// assert_eq!(on("atlantic av", "L"), "L24");
/// assert_eq!(on("atlantic av", "Q"), "R31");
/// assert_eq!(on("L24", "Q"), "L24");
/// assert!(matches!(
///     resolve_preferring("116 st", |station| station.has_route("A")),
///     Resolution::Ambiguous(_)
/// ));
/// ```
#[must_use]
pub fn resolve_preferring(query: &str, prefer: impl Fn(&Complex) -> bool) -> Resolution {
    if query_too_long(query) {
        return Resolution::NotFound;
    }
    if let Some(complex) = complex_for_stop(query.trim()) {
        return Resolution::Found(complex);
    }
    let results = search(query);
    let best = results.first().map_or(MIN_SCORE, |m| m.score);
    let offered = tied(&results, best);
    // Searched for among the preferred ones, rather than picked from `results`, which
    // can leave some out of a long tie, as of `st`.
    let preferred = tied(&search_where(query, &prefer), best);
    match preferred[..] {
        [] => {}
        [only] if !offered.contains(&only) => {}
        _ => return resolution(preferred),
    }
    let words = normalize(query);
    let named = search_where(query, |complex| {
        let mut platforms = complex.platforms.iter();
        prefer(complex) && platforms.any(|platform| begins_a_part(&words, &platform.name))
    });
    if named.is_empty() {
        return resolution(offered);
    }
    resolution(named.iter().map(|m| m.complex).collect())
}

/// The stations that `keep` keeps, of all that a name could mean as well as any: those
/// that [`resolve`] would choose or ask about, and those as good that it has no room to
/// list, as of `st`. Best first, and at most [`MAX_RESULTS`].
#[must_use]
pub fn best_where(query: &str, keep: impl Fn(&Complex) -> bool) -> Vec<&'static Complex> {
    let best = search(query).first().map_or(MIN_SCORE, |m| m.score);
    tied(&search_where(query, keep), best)
}

/// Whether `words`, [normalized](normalize), begin the stop name `name` or a part of it,
/// as whole words: `atlantic av` begins Atlantic Av-Barclays Ctr, and `53 st` the second
/// part of Lexington Av/53 St, but `116 st` only ends Rockaway Park-Beach 116 St. The
/// words can go on into the next part, as `3 av 149 st` does. The parts are what `-`, `/`
/// and `(` separate, and a compass letter before one can be left out, as riders do:
/// `tremont av` begins the second part of Westchester Sq-E Tremont Av.
fn begins_a_part(words: &str, name: &str) -> bool {
    let begins = |text: &str| {
        let text = normalize(text);
        let rest = text.strip_prefix(words);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
    };
    let after_separators = name
        .match_indices(['-', '/', '('])
        .map(|(at, separator)| &name[at + separator.len()..]);
    std::iter::once(name).chain(after_separators).any(|part| {
        let mut compass = ["N ", "S ", "E ", "W "].iter();
        begins(part) || compass.any(|letter| part.strip_prefix(letter).is_some_and(begins))
    })
}

/// The complexes of the `results` within [`TIE_MARGIN`] of the `best` score, best first.
fn tied(results: &[Match], best: f64) -> Vec<&'static Complex> {
    results
        .iter()
        .filter(|m| m.score >= best - TIE_MARGIN)
        .map(|m| m.complex)
        .collect()
}

/// What a query that fits `candidates` equally well names.
fn resolution(candidates: Vec<&'static Complex>) -> Resolution {
    match candidates[..] {
        [] => Resolution::NotFound,
        [complex] => Resolution::Found(complex),
        _ => Resolution::Ambiguous(candidates),
    }
}

/// The stations `query` names in full: those with a stop name that's `query`, once
/// both are [normalized](normalize), as `search` compares them, or a part of one
/// between `-` or `/` of two words or more. So `union sq` and `union square` name
/// 14 St-Union Sq, and so do `14 st union sq` and `14 st`, which names the stations
/// called 14 St too; `86th street` names all six 86 Sts. A query that only resembles
/// a name, as `work` resembles York St, a word of one, as `union` or `times`, a
/// one-word part, as `bedford` of Bedford-Nostrand Avs, or a stop ID names none.
///
/// `subway fav add` uses it to say that a favorite's name takes the place of a
/// station's, so a name only loosely like a station's gets no note.
///
/// ```
/// use subway::stations::named_exactly;
///
/// let names = |query| -> Vec<String> {
///     named_exactly(query).iter().map(|c| c.name.clone()).collect()
/// };
/// assert_eq!(names("union sq"), ["14 St-Union Sq"]);
/// assert_eq!(names("86th street").len(), 6);
/// assert!(names("union").is_empty());
/// assert!(names("work").is_empty());
/// assert!(names("L08").is_empty());
/// ```
#[must_use]
pub fn named_exactly(query: &str) -> Vec<&'static Complex> {
    if query_too_long(query) || complex_for_stop(query.trim()).is_some() {
        return Vec::new();
    }
    let query = normalize(query);
    if query.is_empty() {
        return Vec::new();
    }
    complexes()
        .iter()
        .filter(|complex| {
            complex
                .platforms
                .iter()
                .any(|platform| full_names(&platform.name).any(|name| name == query))
        })
        .collect()
}

/// The names a stop name gives its station in full, [normalized](normalize): the
/// whole name, and each part of it between `-` or `/` of two words or more, as `14 st`
/// and `union sq` of 14 St-Union Sq. A one-word part, as `Bedford` of
/// Bedford-Nostrand Avs, is a piece of a name rather than one.
fn full_names(name: &str) -> impl Iterator<Item = String> + '_ {
    let parts = name
        .split(['-', '/'])
        .map(normalize)
        .filter(|part| part.contains(' '));
    std::iter::once(normalize(name)).chain(parts)
}

/// The mean of [`word_score`] over the query's words.
fn mean_word_score(words: &[&str], candidates: &BTreeSet<String>) -> f64 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "a query has far fewer than 2^52 words"
    )]
    let count = words.len() as f64;
    neumaier_sum(words.iter().map(|w| word_score(w, candidates))) / count
}

/// Adds floats with Neumaier's compensated summation.
///
/// Plain left-to-right addition can differ from it in the last bit, and that can
/// change a result: ties, and the one-point margin used to resolve a query, compare
/// scores exactly.
fn neumaier_sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let mut sum = 0.0_f64;
    let mut compensation = 0.0_f64;
    for x in values {
        let t = sum + x;
        compensation += if sum.abs() >= x.abs() {
            (sum - t) + x
        } else {
            (x - t) + sum
        };
        sum = t;
    }
    // Adding the compensation unconditionally is safe: scores are always finite, and
    // adding a zero changes nothing.
    sum + compensation
}

/// How well one normalized query word matches a set of words, from 0 to 100 (STN-6).
/// The rules are listed under [`search`].
fn word_score(word: &str, candidates: &BTreeSet<String>) -> f64 {
    if candidates.contains(word) {
        return 100.0;
    }
    if word.bytes().all(|b| b.is_ascii_digit()) {
        return 0.0;
    }
    if word.len() >= 2 && candidates.iter().any(|c| c.starts_with(word)) {
        return 95.0;
    }
    candidates
        .iter()
        .map(|c| crate::fuzzy::ratio(word, c))
        .fold(0.0, f64::max)
}

/// Normalizes a station name or a query so that different spellings compare equal
/// (STN-4).
///
/// People type "14th Street", "14 st" or "W 4th St & Washington Square"; the data says
/// "14 St" and "W 4 St-Wash Sq". Normalizing both sides lets search compare words:
///
/// 1. Lowercase, and `&` becomes "and".
/// 2. Anything other than `a`–`z` and `0`–`9` separates words.
/// 3. Ordinal suffixes are dropped: "14th" becomes "14".
/// 4. Common words are abbreviated as the MTA does ("street" becomes "st", "avenue"
///    becomes "av"), and ordinal words become numbers ("second" becomes "2").
/// 5. Words are joined with single spaces.
///
/// ```
/// use subway::stations::normalize;
///
/// assert_eq!(normalize("14th Street"), "14 st");
/// assert_eq!(normalize("Bedford-Nostrand Avs"), "bedford nostrand avs");
/// assert_eq!(normalize("Second Avenue"), "2 av");
/// assert_eq!(normalize("Jay St-MetroTech"), "jay st metrotech");
/// ```
#[must_use]
pub fn normalize(text: &str) -> String {
    let text = text.to_lowercase().replace('&', " and ");
    let text: String = text
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                c
            } else {
                ' '
            }
        })
        .collect();
    text.split_whitespace()
        .map(|word| abbreviate(strip_ordinal_suffix(word)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// "14th" becomes "14": a word of digits followed by `st`, `nd`, `rd` or `th` loses the
/// suffix. Other words are returned unchanged.
fn strip_ordinal_suffix(word: &str) -> &str {
    for suffix in ["st", "nd", "rd", "th"] {
        if let Some(number) = word.strip_suffix(suffix)
            && !number.is_empty()
            && number.bytes().all(|b| b.is_ascii_digit())
        {
            return number;
        }
    }
    word
}

/// The MTA's abbreviation of a normalized word, or the word itself (STN-4).
///
/// Station names use the abbreviations ("Bedford Av", "Union Sq"), so full words in a
/// query are shortened to match. Ordinal words become numbers because line names say
/// "Second Av" where station names say "2 Av".
fn abbreviate(word: &str) -> &str {
    match word {
        "street" => "st",
        "streets" => "sts",
        "avenue" | "ave" => "av",
        "avenues" => "avs",
        "square" => "sq",
        "boulevard" => "blvd",
        "parkway" => "pkwy",
        "place" => "pl",
        "road" => "rd",
        "heights" => "hts",
        "center" => "ctr",
        "junction" => "jct",
        "terminal" => "term",
        "plaza" => "plz",
        "north" => "n",
        "south" => "s",
        "east" => "e",
        "west" => "w",
        "first" => "1",
        "second" => "2",
        "third" => "3",
        "fourth" => "4",
        "fifth" => "5",
        "sixth" => "6",
        "seventh" => "7",
        "eighth" => "8",
        "ninth" => "9",
        "tenth" => "10",
        other => other,
    }
}

/// The full borough name for a code in the data (STN-2). Unknown codes are returned as
/// they are, so a new code in a data refresh still shows up as something.
fn borough_name(code: &str) -> &str {
    match code {
        "M" => "Manhattan",
        "Bk" => "Brooklyn",
        "Q" => "Queens",
        "Bx" => "Bronx",
        "SI" => "Staten Island",
        other => other,
    }
}

/// One platform's sign labels, from the direction label table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Labels {
    /// Sign text for trains going railroad north. May be empty.
    pub north: String,
    /// Sign text for trains going railroad south. May be empty.
    pub south: String,
}

/// The direction label table: each listed platform's [`Labels`], by GTFS stop ID.
pub type LabelTable = BTreeMap<String, Labels>;

/// The column names on the direction label table's header row.
pub const LABEL_TABLE_COLUMNS: [&str; 3] = ["stop_id", "north_label", "south_label"];

/// A line of the direction label table that couldn't be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("line {line}: {reason}")]
pub struct LabelTableError {
    /// The line number, counting from 1.
    pub line: usize,
    /// What's wrong with it.
    pub reason: String,
}

/// Reads the direction label table, `data/direction-labels.tsv` (STN-1).
///
/// The table is maintained by hand, because the MTA's own labels are often generic.
/// It's tab-separated text:
///
/// - Lines starting with `#` are comments; blank lines are skipped.
/// - The first other line is the header, [`LABEL_TABLE_COLUMNS`].
/// - Then one line per platform: stop ID, north label, south label. A label may be
///   empty, but each line has all three fields. Labels are trimmed.
///
/// ```
/// use subway::stations::parse_label_table;
///
/// let table = parse_label_table(
///     "# Comment\nstop_id\tnorth_label\tsouth_label\nL08\tManhattan\tCanarsie\nR01\t\tManhattan\n",
/// )
/// .unwrap();
/// assert_eq!(table["L08"].north, "Manhattan");
/// assert_eq!(table["R01"].north, "");
/// ```
///
/// # Errors
///
/// If the header is missing or wrong, a line doesn't have three fields, a stop ID is
/// empty or has spaces around it, or a stop ID is listed twice.
pub fn parse_label_table(text: &str) -> Result<LabelTable, LabelTableError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text
        .lines()
        .enumerate()
        .map(|(i, line)| (i + 1, line))
        .filter(|(_, line)| !line.starts_with('#') && !line.trim().is_empty());
    let error = |line: usize, reason: String| LabelTableError { line, reason };

    let expected = LABEL_TABLE_COLUMNS.join("\t");
    match lines.next() {
        Some((_, header)) if header == expected => {}
        Some((n, header)) => {
            return Err(error(
                n,
                format!("expected the header {expected:?}, found {header:?}"),
            ));
        }
        None => return Err(error(1, format!("there's no header {expected:?}"))),
    }

    let mut table = LabelTable::new();
    for (n, line) in lines {
        let fields: Vec<&str> = line.split('\t').collect();
        let [stop_id, north, south] = fields[..] else {
            return Err(error(
                n,
                format!(
                    "expected 3 tab-separated fields, found {}: {line:?}",
                    fields.len()
                ),
            ));
        };
        if stop_id.is_empty() || stop_id.trim() != stop_id {
            return Err(error(n, format!("bad stop ID {stop_id:?}")));
        }
        let labels = Labels {
            north: north.trim().to_owned(),
            south: south.trim().to_owned(),
        };
        if table.insert(stop_id.to_owned(), labels).is_some() {
            return Err(error(n, format!("stop {stop_id} is listed twice")));
        }
    }
    Ok(table)
}

/// A direction label as the board uses it (STN-9): trimmed, and empty if it's
/// `Last Stop`, in any case.
///
/// `Last Stop` is how the MTA's data.ny.gov station data labels a terminal's onward
/// direction, where no train goes. Read as no label, it leaves that direction off the
/// board, as an empty label does.
///
/// ```
/// use subway::stations::clean_label;
///
/// assert_eq!(clean_label(" Manhattan "), "Manhattan");
/// assert_eq!(clean_label("LAST STOP"), "");
/// ```
#[must_use]
pub fn clean_label(label: &str) -> &str {
    let label = label.trim();
    if label.eq_ignore_ascii_case("last stop") {
        ""
    } else {
        label
    }
}

/// Builds the complexes from the station list's CSV text (STN-1, STN-2). A platform's
/// labels come from `labels` if it lists the platform, and from the CSV otherwise;
/// either way they're [cleaned](clean_label) (STN-9). Its [`Accessibility`] comes from
/// the CSV.
///
/// # Panics
///
/// If the CSV lacks a column the code needs, or a row has fewer fields than the header.
/// The data is compiled in and loaded by the tests, so this can't happen in a release.
pub(crate) fn load_complexes(csv: &str, labels: &LabelTable) -> Vec<Complex> {
    let mut records = parse_csv(csv).into_iter();
    let header = records.next().expect("stations.csv has a header row");
    let column = |name: &str| {
        header
            .iter()
            .position(|h| h == name)
            .unwrap_or_else(|| panic!("stations.csv has no {name:?} column"))
    };
    let (complex_id, stop_id, line, stop_name, borough, routes, north, south) = (
        column("Complex ID"),
        column("GTFS Stop ID"),
        column("Line"),
        column("Stop Name"),
        column("Borough"),
        column("Daytime Routes"),
        column("North Direction Label"),
        column("South Direction Label"),
    );
    let (ada, ada_north, ada_south, ada_notes) = (
        column("ADA"),
        column("ADA Northbound"),
        column("ADA Southbound"),
        column("ADA Notes"),
    );

    // Group platforms by Complex ID, keeping the order in which IDs first appear.
    // Each group keeps its first row's borough code.
    let mut groups: Vec<(String, String, Vec<Platform>)> = Vec::new();
    let mut group_of: HashMap<String, usize> = HashMap::new();
    for row in records {
        let (north_label, south_label) = match labels.get(&row[stop_id]) {
            Some(listed) => (
                clean_label(&listed.north).to_owned(),
                clean_label(&listed.south).to_owned(),
            ),
            None => (
                clean_label(&row[north]).to_owned(),
                clean_label(&row[south]).to_owned(),
            ),
        };
        let platform = Platform {
            stop_id: row[stop_id].clone(),
            name: row[stop_name].clone(),
            line: row[line].clone(),
            routes: row[routes].split_whitespace().map(String::from).collect(),
            north_label,
            south_label,
            accessibility: Accessibility::new(
                &row[ada],
                &row[ada_north],
                &row[ada_south],
                &row[ada_notes],
            ),
        };
        let index = *group_of.entry(row[complex_id].clone()).or_insert_with(|| {
            groups.push((row[complex_id].clone(), row[borough].clone(), Vec::new()));
            groups.len() - 1
        });
        groups[index].2.push(platform);
    }

    groups
        .into_iter()
        .map(|(id, borough_code, platforms)| Complex {
            name: most_common_name(&platforms).to_owned(),
            borough: borough_name(&borough_code).to_owned(),
            routes: distinct_routes(&platforms),
            id,
            platforms,
        })
        .collect()
}

/// The stop name used by the most platforms; ties go to the earliest platform.
///
/// The platforms of a complex sometimes have different names ("Court St" and "Borough
/// Hall"); the majority name is the one riders most likely know.
fn most_common_name(platforms: &[Platform]) -> &str {
    let mut best = (&platforms[0].name, 0);
    for p in platforms {
        let count = platforms.iter().filter(|q| q.name == p.name).count();
        // Strictly greater, so an earlier name keeps a tie.
        if count > best.1 {
            best = (&p.name, count);
        }
    }
    best.0
}

/// All routes of the platforms, without duplicates, in first-seen order.
fn distinct_routes(platforms: &[Platform]) -> Vec<String> {
    let mut routes: Vec<String> = Vec::new();
    for route in platforms.iter().flat_map(|p| &p.routes) {
        if !routes.contains(route) {
            routes.push(route.clone());
        }
    }
    routes
}

/// Splits CSV text into records of fields.
///
/// Handles what the MTA's file can contain: an optional UTF-8 byte order mark, `\r\n`
/// or `\n` line endings, and double-quoted fields with `""` escapes. Blank lines are
/// skipped, and so are lines starting with `#`, which name the data's source. A quoted
/// field can't span lines; the MTA data has none.
fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    text.lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(parse_csv_line)
        .collect()
}

/// Splits one CSV line into fields. See [`parse_csv`].
fn parse_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, in_quotes) {
            ('"', true) if chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            ('"', _) => in_quotes = !in_quotes,
            (',', false) => fields.push(std::mem::take(&mut field)),
            _ => field.push(c),
        }
    }
    fields.push(field);
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    /// STN-1, STN-2: every row is loaded, and grouped into complexes.
    #[test]
    fn loads_every_platform() {
        let platforms: usize = complexes().iter().map(|c| c.platforms.len()).sum();
        assert_eq!(platforms, 496);
        assert_eq!(complexes().len(), 445);
    }

    /// STN-2: platforms sharing a Complex ID form one complex, and its routes are
    /// every platform's routes. The complex is found by stop ID here; resolving
    /// "union square" to it is tested with resolve's other cases.
    #[test]
    fn complex_groups_platforms() {
        let union_sq = complex_for_stop("635").unwrap();
        let mut stops: Vec<&str> = union_sq.stop_ids().collect();
        stops.sort_unstable();
        assert_eq!(stops, ["635", "L03", "R20"]);
        let mut routes = union_sq.routes.clone();
        routes.sort();
        assert_eq!(routes, ["4", "5", "6", "L", "N", "Q", "R", "W"]);
    }

    /// STN-2: routes keep first-seen order and have no duplicates.
    #[test]
    fn routes_in_first_seen_order() {
        let union_sq = complex_for_stop("635").unwrap();
        assert_eq!(union_sq.routes, ["N", "Q", "R", "W", "L", "4", "5", "6"]);
    }

    /// STN-2: the most common stop name wins, even when it isn't the first row's.
    #[test]
    fn name_is_most_common() {
        let c = complexes().iter().find(|c| c.id == "620").unwrap();
        assert_eq!(c.platforms[0].name, "Court St");
        assert_eq!(c.name, "Borough Hall");
    }

    /// STN-2: a tie between stop names goes to the first row.
    #[test]
    fn name_tie_goes_to_first_row() {
        let c = complexes().iter().find(|c| c.id == "613").unwrap();
        let names: Vec<&str> = c.platforms.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Lexington Av/59 St", "59 St"]);
        assert_eq!(c.name, "Lexington Av/59 St");
    }

    /// A station is called what the platforms of the routes asked for are: the 6's stop there is
    /// Brooklyn Bridge-City Hall, not the J's Chambers St. Routes whose platforms have several
    /// names, or that don't stop there, or none have the whole station's name.
    #[test]
    fn named_for_routes() {
        let name = |stop: &str, routes: &[&str]| complex_for_stop(stop).unwrap().name_for(routes);
        assert_eq!(name("640", &["6"]), "Brooklyn Bridge-City Hall");
        assert_eq!(name("640", &["6", "4"]), "Brooklyn Bridge-City Hall");
        assert_eq!(name("640", &["J"]), "Chambers St");
        for routes in [&["6", "J"][..], &["J", "6"], &["G"], &[]] {
            assert_eq!(name("640", routes), "Chambers St", "{routes:?}");
        }
        // The E's platform, the first listed, isn't called what the station is.
        assert_eq!(name("719", &["E"]), "Court Sq-23 St");
        assert_eq!(name("719", &["E", "G"]), "Court Sq");
        assert_eq!(name("719", &["G"]), "Court Sq");
    }

    /// STN-2: borough codes become names; unknown codes are kept as they are.
    #[test]
    fn borough_names() {
        assert_eq!(borough_name("Bk"), "Brooklyn");
        assert_eq!(borough_name("SI"), "Staten Island");
        assert_eq!(borough_name("Nj"), "Nj");
        assert_eq!(complex_for_stop("L08").unwrap().borough, "Brooklyn");
    }

    /// STN-3: the description lists routes, distinct lines and the borough.
    #[test]
    fn describe() {
        assert_eq!(
            complex_for_stop("635").unwrap().describe(),
            "14 St-Union Sq [N Q R W L 4 5 6] — Broadway - Brighton, Canarsie, Lexington Av, Manhattan"
        );
        assert_eq!(
            complex_for_stop("A32").unwrap().describe(),
            "W 4 St-Wash Sq [A C E B D F M] — 8th Av - Fulton St, 6th Av - Culver, Manhattan"
        );
    }

    /// Stop IDs are matched without regard to case.
    #[test]
    fn complex_for_stop_ignores_case() {
        assert_eq!(complex_for_stop("l08").unwrap().first_stop_id(), "L08");
        assert!(complex_for_stop("XYZ").is_none());
    }

    /// STN-9: each platform has a sign label per direction.
    #[test]
    fn direction_labels() {
        let bedford = &complex_for_stop("L08").unwrap().platforms[0];
        assert_eq!(bedford.label(Direction::North), "Manhattan");
        assert!(bedford.label(Direction::South).starts_with("Canarsie"));
    }

    /// STN-9: a label can be empty, as at the end of a line.
    #[test]
    fn terminal_label_is_empty() {
        let ditmars = &complex_for_stop("R01").unwrap().platforms[0];
        assert_eq!(ditmars.label(Direction::North), "");
        assert_eq!(ditmars.label(Direction::South), "Manhattan");
    }

    /// The station list's header row.
    const HEADER: &str = "Complex ID,GTFS Stop ID,Line,Stop Name,Borough,Daytime Routes,\
                          North Direction Label,South Direction Label,ADA,ADA Northbound,\
                          ADA Southbound,ADA Notes\n";

    /// The complexes of a station list with [`HEADER`] and these rows, without a label
    /// table.
    fn station_list(rows: &str) -> Vec<Complex> {
        load_complexes(&format!("{HEADER}{rows}"), &LabelTable::new())
    }

    /// A platform's accessibility comes from the `ADA` columns: `ADA` decides, and the
    /// direction columns say which way a partly accessible platform is accessible when
    /// exactly one of them is 1. Values the MTA doesn't document are unknown.
    #[test]
    fn accessibility_from_the_columns() {
        let complexes = station_list(
            "1,X01,L,A,M,A,Up,Down,1,1,1,\n\
             2,X02,L,B,M,A,Up,Down,0,0,0,\n\
             3,X03,L,C,M,A,Up,Down,2,1,0,Uptown only\n\
             4,X04,L,D,M,A,Up,Down,2,0,1,\"Downtown, local only\"\n\
             5,X05,L,E,M,A,Up,Down,2,1,1,\n\
             6,X06,L,F,M,A,Up,Down,2,,,\n\
             7,X07,L,G,M,A,Up,Down,1,0,0,\n\
             8,X08,L,H,M,A,Up,Down,3,1,1,\n\
             9,X09,L,I,M,A,Up,Down,,,x,\n",
        );
        let found: Vec<&Accessibility> = complexes
            .iter()
            .map(|c| &c.platforms[0].accessibility)
            .collect();
        let expected = |access, north, south, notes: &str| Accessibility {
            access,
            north,
            south,
            notes: notes.to_owned(),
        };
        let (yes, no) = (Some(true), Some(false));
        assert_eq!(
            found,
            [
                &expected(Some(Access::Accessible), yes, yes, ""),
                &expected(Some(Access::No), no, no, ""),
                &expected(Some(Access::NorthOnly), yes, no, "Uptown only"),
                &expected(Some(Access::SouthOnly), no, yes, "Downtown, local only"),
                &expected(Some(Access::Partial), yes, yes, ""),
                &expected(Some(Access::Partial), None, None, ""),
                &expected(Some(Access::Accessible), no, no, ""),
                &expected(None, yes, yes, ""),
                &expected(None, None, None, ""),
            ]
        );
    }

    /// A complex is as accessible as its platforms when they agree, partly accessible
    /// when they don't, and unknown when they don't and one is unknown. It's accessible
    /// if any platform is, in either direction.
    #[test]
    fn complex_access() {
        let complexes = station_list(
            "1,A1,L,A,M,A,Up,Down,1,1,1,\n\
             1,A2,L,A,M,B,Up,Down,1,1,1,\n\
             2,B1,L,B,M,A,Up,Down,2,1,0,\n\
             2,B2,L,B,M,B,Up,Down,2,1,0,\n\
             3,C1,L,C,M,A,Up,Down,1,1,1,\n\
             3,C2,L,C,M,B,Up,Down,0,0,0,\n\
             4,D1,L,D,M,A,Up,Down,0,0,0,\n\
             4,D2,L,D,M,B,Up,Down,2,0,1,\n\
             5,E1,L,E,M,A,Up,Down,0,0,0,\n\
             5,E2,L,E,M,B,Up,Down,0,0,0,\n\
             6,F1,L,F,M,A,Up,Down,1,1,1,\n\
             6,F2,L,F,M,B,Up,Down,,,,\n\
             7,G1,L,G,M,A,Up,Down,,,,\n\
             7,G2,L,G,M,B,Up,Down,,,,\n",
        );
        let found: Vec<(Option<Access>, bool)> = complexes
            .iter()
            .map(|c| (c.access(), c.is_accessible()))
            .collect();
        assert_eq!(
            found,
            [
                (Some(Access::Accessible), true),
                (Some(Access::NorthOnly), true),
                (Some(Access::Partial), true),
                (Some(Access::Partial), true),
                (Some(Access::No), false),
                (None, true),
                (None, false),
            ]
        );
    }

    /// The bundled data knows every platform's accessibility: fully accessible at
    /// Astoria Blvd, not at Astoria-Ditmars Blvd, one way only at Wilson Av and 50 St,
    /// and on some lines but not others at 14 St-Union Sq.
    #[test]
    fn bundled_accessibility() {
        for complex in complexes() {
            for platform in &complex.platforms {
                assert!(platform.accessibility.access.is_some(), "{platform:?}");
            }
        }
        let access = |stop_id| complex_for_stop(stop_id).unwrap().access();
        assert_eq!(access("R03"), Some(Access::Accessible));
        assert_eq!(access("R01"), Some(Access::No));
        assert_eq!(access("L20"), Some(Access::NorthOnly));
        assert_eq!(access("A25"), Some(Access::SouthOnly));
        assert_eq!(access("635"), Some(Access::Partial));
        let wilson = &complex_for_stop("L20").unwrap().platforms[0];
        assert_eq!(wilson.accessibility.notes, "Manhattan-bound only");
        assert!(complex_for_stop("635").unwrap().is_accessible());
        assert!(!complex_for_stop("R01").unwrap().is_accessible());
    }

    /// Stop IDs and scores of a search's results.
    fn search_results(query: &str) -> Vec<(&'static str, f64)> {
        search(query)
            .iter()
            .map(|m| (m.complex.first_stop_id(), m.score))
            .collect()
    }

    /// STN-5: the index holds names, name words, and name words plus context.
    #[test]
    fn index_entry() {
        let entry = INDEX
            .iter()
            .find(|e| e.complex.first_stop_id() == "L08")
            .unwrap();
        assert_eq!(entry.names, BTreeSet::from(["bedford av".to_owned()]));
        assert_eq!(
            entry.name_words,
            BTreeSet::from(["av", "bedford"].map(String::from))
        );
        assert_eq!(
            entry.all_words,
            BTreeSet::from(["av", "bedford", "brooklyn", "canarsie", "l"].map(String::from))
        );
    }

    /// STN-6: exact, number, prefix and fuzzy word scores.
    #[test]
    fn word_scores() {
        let words = BTreeSet::from(["86", "st", "lexington", "av"].map(String::from));
        assert_eq!(word_score("lexington", &words), 100.0);
        assert_eq!(word_score("86", &words), 100.0);
        assert_eq!(word_score("62", &words), 0.0, "numbers never fuzzy-match");
        assert_eq!(
            word_score("8", &words),
            0.0,
            "numbers aren't prefixes either"
        );
        assert_eq!(word_score("lex", &words), 95.0);
        assert_eq!(
            word_score("a", &words),
            66.666_666_666_666_67,
            "too short for a prefix"
        );
        assert_eq!(
            word_score("lexingtn", &words),
            crate::fuzzy::ratio("lexingtn", "lexington")
        );
        assert_eq!(word_score("lex", &BTreeSet::new()), 0.0);
    }

    /// STN-7: scores are summed with compensation: 0.1, 0.2 and 0.3 add up to exactly
    /// 0.6, where plain addition gives 0.6000000000000001.
    #[test]
    fn sum_is_compensated() {
        assert_eq!(neumaier_sum([0.1, 0.2, 0.3]), 0.6);
        assert_eq!(
            neumaier_sum([100.0, 95.0, 85.714_285_714_285_72]),
            280.714_285_714_285_7
        );
        assert_eq!(neumaier_sum([]), 0.0);
    }

    /// STN-7: a complex's word score is the mean over the query's words.
    #[test]
    fn mean_word_scores() {
        let words = BTreeSet::from(["bedford", "av"].map(String::from));
        assert_eq!(mean_word_score(&["bedford", "62"], &words), 50.0);
        assert_eq!(mean_word_score(&["bed", "av"], &words), 97.5);
    }

    /// STN-7: results and scores for a few queries, to the last bit.
    #[test]
    fn search_scores() {
        assert_eq!(
            search_results("union sq"),
            [
                ("R20", 100.0),
                ("R32", 75.0),
                ("R16", 70.779_220_779_220_76)
            ]
        );
        assert_eq!(
            search_results("86 st lex"),
            [
                ("626", 82.5),
                ("N10", 72.222_222_222_222_23),
                ("A20", 70.370_370_370_370_38)
            ]
        );
    }

    /// STN-7: equal scores keep the data's order.
    #[test]
    fn search_ties_keep_data_order() {
        assert_eq!(
            search_results("bedford"),
            [
                ("L08", 100.0),
                ("D03", 100.0),
                ("G33", 100.0),
                ("405", 100.0)
            ]
        );
    }

    /// STN-7: an exact stop name gets a bonus of 5.
    #[test]
    fn search_exact_name_bonus() {
        let results = search_results("bedford av");
        assert_eq!(results[0], ("L08", 105.0));
        assert!(results[1].1 < 100.0);
    }

    /// STN-7: a search among some complexes keeps the others out before it limits the
    /// results, so it finds as many as it can of those kept, in the same order.
    #[test]
    fn search_among_some() {
        let all = search("st");
        let accessible = search_where("st", Complex::is_accessible);
        assert_eq!(accessible.len(), MAX_RESULTS);
        assert!(accessible.iter().all(|m| m.complex.is_accessible()));
        assert!(all.iter().any(|m| !m.complex.is_accessible()));
        let kept: Vec<&str> = all
            .iter()
            .filter(|m| m.complex.is_accessible())
            .map(|m| m.complex.first_stop_id())
            .collect();
        let found: Vec<&str> = accessible
            .iter()
            .map(|m| m.complex.first_stop_id())
            .collect();
        assert_eq!(found[..kept.len()], kept[..]);
        assert_eq!(search_where("bedford", |_| false), []);
    }

    /// STN-7: an empty query, even after normalization, finds nothing.
    #[test]
    fn search_empty_query() {
        assert_eq!(search(""), []);
        assert_eq!(search(" -/ "), []);
    }

    /// STN-7: a long query never reaches a complex, so there's no fuzzy scoring.
    /// Count visits before scoring, keeping just one station even if this regresses.
    #[test]
    fn long_station_queries_do_no_scoring() {
        let visits = std::cell::Cell::new(0);
        let keep = |station: &Complex| {
            visits.set(visits.get() + 1);
            station.has_stop("L08")
        };
        let query = format!("bedfrod av{}", "é".repeat(190));
        assert_eq!(search_where(&query, keep).len(), 1);
        assert!(visits.replace(0) > 0);
        assert_eq!(search_where(&"x".repeat(50_000), keep), []);
        assert_eq!(visits.get(), 0);
    }

    /// STN-8: trimming a stop ID or normalizing a name can't bring an overlong
    /// query back within the limit.
    #[test]
    fn long_station_queries_before_normalizing() {
        let id = format!("L08{}", " ".repeat(198));
        assert_eq!(resolve(&id), Resolution::NotFound);
        assert_eq!(resolve_preferring(&id, |_| true), Resolution::NotFound);
        let name = format!("bedford av{}", ".".repeat(191));
        assert_eq!(named_exactly(&name), Vec::<&Complex>::new());
        assert_eq!(search(&name), []);
        assert_eq!(best_where(&name, |_| true), Vec::<&Complex>::new());
    }

    /// STN-7: at most 10 results, none under 70.
    #[test]
    fn search_limits() {
        for query in ["st", "av", "86 st", "a", "queens"] {
            let results = search(query);
            assert!(results.len() <= MAX_RESULTS, "{query}");
            assert!(results.iter().all(|m| m.score >= MIN_SCORE), "{query}");
        }
        assert_eq!(search("st").len(), MAX_RESULTS);
    }

    /// The complex a query resolves to, failing the test unless there's exactly one.
    fn only(query: &str) -> &'static Complex {
        match resolve(query) {
            Resolution::Found(complex) => complex,
            other => panic!("{query:?} resolved to {other:?}"),
        }
    }

    /// The number of complexes an ambiguous query fits.
    fn ambiguous_count(query: &str) -> usize {
        match resolve(query) {
            Resolution::Ambiguous(complexes) => complexes.len(),
            other => panic!("{query:?} resolved to {other:?}"),
        }
    }

    /// STN-8: names (with typos, ordinals, abbreviations and line or route hints) and
    /// stop IDs that name exactly one complex.
    #[test]
    fn resolves_to_one() {
        for (query, stop_id) in [
            ("union square", "635"),
            ("14th street union sq", "635"),
            ("bedford av", "L08"),
            ("bedfrod av", "L08"),
            ("L08", "L08"),
            ("l08", "L08"),
            ("86 st lex", "626"),
            ("86 st 6", "626"),
            ("86 st second av", "Q04"),
            ("times square", "127"),
            ("smith 9", "F22"),
        ] {
            assert!(only(query).has_stop(stop_id), "{query:?}");
        }
    }

    /// STN-4, STN-8: a query names stations in full when, normalized, it's one of
    /// their stop names, or a part of one between `-` or `/` of two words or more; a
    /// word of a name, a one-word part, a typo, a beginning of a word, a context word
    /// such as a route, a bare number or a stop ID doesn't.
    #[test]
    fn names_in_full() {
        let stop_ids = |query| -> Vec<&str> {
            named_exactly(query)
                .iter()
                .map(|complex| complex.first_stop_id())
                .collect()
        };
        for query in [
            "union sq",
            "Union Square",
            "14 st union sq",
            "14th Street-Union Square",
            "  union   sq ",
        ] {
            assert_eq!(stop_ids(query), ["R20"], "{query:?}");
        }
        assert_eq!(stop_ids("bedford av"), ["L08"]);
        assert_eq!(stop_ids("york st"), ["F18"]);
        assert_eq!(stop_ids("86 st").len(), 6);
        assert_eq!(stop_ids("86th street").len(), 6);
        let fourteenth = stop_ids("14 st");
        assert!(
            fourteenth.len() > 1 && fourteenth.contains(&"R20"),
            "{fourteenth:?}"
        );
        for query in ["times sq", "grand central", "court sq", "103 st", "w 4 st"] {
            assert!(!stop_ids(query).is_empty(), "{query:?}");
        }
        // Three called 103 St, and 103 St-Corona Plaza.
        assert_eq!(stop_ids("103 st").len(), 4);
        for query in [
            "union",
            "court",
            "st",
            "av",
            "86",
            "6",
            "times",
            "queens",
            "w 4",
            "bedford",
            "work",
            "unoin sq",
            "uni",
            "lex",
            "86 st lex",
            "home",
            "",
            "  ",
        ] {
            assert_eq!(stop_ids(query), Vec::<&str>::new(), "{query:?}");
        }
    }

    /// STN-8: a stop ID names no station in full, as it always means its own station:
    /// `103` is 238 St's, `l08` Bedford Av's, though a station is called 103 St. No
    /// stop ID is a station's name in full, without the check either.
    #[test]
    fn stop_ids_name_nothing_in_full() {
        for query in ["103", "l08", " 635 ", "R20"] {
            assert!(named_exactly(query).is_empty(), "{query:?}");
        }
        for complex in complexes() {
            for stop_id in complex.stop_ids() {
                let query = normalize(stop_id);
                assert!(
                    !complexes().iter().any(|other| other
                        .platforms
                        .iter()
                        .any(|platform| full_names(&platform.name).any(|name| name == query))),
                    "{stop_id}"
                );
            }
        }
    }

    /// STN-8: a stop ID is trimmed before it's looked up.
    #[test]
    fn stop_id_is_trimmed() {
        assert_eq!(only("  r20 ").first_stop_id(), "R20");
    }

    /// STN-8: names shared by several stations are ambiguous.
    #[test]
    fn ambiguous() {
        assert_eq!(ambiguous_count("86 st"), 6);
        assert_eq!(ambiguous_count("7 av"), 3);
        assert_eq!(ambiguous_count("bedford"), 4);
    }

    /// STN-8: ambiguous candidates are within one point of the best score, best first.
    #[test]
    fn ambiguous_within_one_point() {
        // "14 st": two complexes have a platform named 14 St and score 105 (one is
        // called 8 Av after its other platform); 14 St-Union Sq scores only 100.
        let Resolution::Ambiguous(complexes) = resolve("14 st") else {
            panic!("14 st should be ambiguous");
        };
        let names: Vec<&str> = complexes.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["8 Av", "14 St"]);
    }

    /// STN-8: with a route to tell stations apart, for every name they share: the
    /// station that the name alone finds is kept if the route stops there; otherwise,
    /// whenever the route stops at any station of that name, or whose name or a part of
    /// it begins with it, those are found; and otherwise, it's as the name alone.
    #[test]
    fn a_route_tells_every_name_apart() {
        let names: BTreeSet<&str> = complexes()
            .iter()
            .flat_map(|complex| complex.platforms.iter().map(|p| p.name.as_str()))
            .collect();
        let found = |resolution: Resolution| match resolution {
            Resolution::NotFound => Vec::new(),
            Resolution::Found(complex) => vec![complex],
            Resolution::Ambiguous(complexes) => complexes,
        };
        let (mut changed, mut alone) = (0, 0);
        for name in names {
            let words = normalize(name);
            let called: Vec<&Complex> = complexes()
                .iter()
                .filter(|complex| {
                    let mut platforms = complex.platforms.iter();
                    platforms.any(|platform| begins_a_part(&words, &platform.name))
                })
                .collect();
            // A name of one station only: a few of them do.
            if called.len() == 1 {
                alone += 1;
                if alone > 20 {
                    continue;
                }
            }
            let plain = found(resolve(name));
            // A route that stops at none of them is as good as another.
            let (stopping, elsewhere): (Vec<&str>, Vec<&str>) = routes()
                .iter()
                .partition(|route| called.iter().any(|complex| complex.has_route(route)));
            for route in stopping.into_iter().chain(elsewhere.into_iter().take(1)) {
                let on = |complexes: &[&'static Complex]| -> Vec<&'static Complex> {
                    let stops = complexes.iter().filter(|complex| complex.has_route(route));
                    stops.copied().collect()
                };
                let with = found(resolve_preferring(name, |complex| complex.has_route(route)));
                if called.iter().any(|complex| complex.has_route(route)) {
                    assert!(!with.is_empty(), "{name} {route}");
                    assert_eq!(on(&with), with, "{name} {route}");
                } else if on(&plain).is_empty() {
                    assert_eq!(with, plain, "{name} {route}");
                }
                if !on(&plain).is_empty() {
                    assert_eq!(with, on(&plain), "{name} {route}");
                }
                changed += usize::from(with != plain);
            }
        }
        assert!(changed > 200, "{changed}");
    }

    /// STN-8: a preferred station counts only if its name has the query's words whole:
    /// 168 St, on the 1, isn't an `8 st`, nor 14 St-Union Sq, on the L, a `4 st`, though
    /// their names have those in them.
    #[test]
    fn preferred_by_whole_words() {
        for (query, route) in [("8 st", "1"), ("4 st", "L")] {
            let preferred = resolve_preferring(query, |complex| complex.has_route(route));
            assert_eq!(preferred, resolve(query), "{query} {route}");
        }
    }

    /// STN-8: words begin a part of a name if they start at one, whatever separates the
    /// parts, and with or without a compass letter before it, but not after any other
    /// word, `East` included, nor partway through a word.
    #[test]
    fn beginning_a_part() {
        for (words, name) in [
            ("atlantic av", "Atlantic Av"),
            ("atlantic av", "Atlantic Av-Barclays Ctr"),
            ("barclays ctr", "Atlantic Av-Barclays Ctr"),
            ("53 st", "Lexington Av/53 St"),
            ("110 st", "Cathedral Pkwy (110 St)"),
            ("broadway", "Broadway Junction"),
            ("3 av 149 st", "3 Av-149 St"),
            ("tremont av", "Westchester Sq-E Tremont Av"),
            ("e tremont av", "Westchester Sq-E Tremont Av"),
            ("conduit av", "Aqueduct-N Conduit Av"),
            ("4 st", "W 4 St-Wash Sq"),
        ] {
            assert!(begins_a_part(words, name), "{words}: {name}");
        }
        for (words, name) in [
            ("116 st", "Rockaway Park-Beach 116 St"),
            ("25 st", "Beach 25 St"),
            ("broadway", "East Broadway"),
            ("av", "Atlantic Av-Barclays Ctr"),
            ("4 st", "14 St-Union Sq"),
            ("bay p", "Bay Pkwy"),
            ("tremont av", "Westchester Sq-E Tremont"),
        ] {
            assert!(!begins_a_part(words, name), "{words}: {name}");
        }
    }

    /// STN-8: a preferred station whose name only ends in the query, or that a typo fits
    /// no better than the ones that [`resolve`] lists, doesn't take the place of those:
    /// they're as [`resolve`] has them.
    #[test]
    fn not_preferred_by_the_end_of_a_name() {
        for (query, route) in [
            ("116 st", "A"),
            ("116 st", "S"),
            ("25 st", "A"),
            ("36 st", "A"),
            ("park pace", "4"),
            ("parkpl", "4"),
            ("baypkwy", "4"),
            ("avenue", "1"),
            ("blv", "E"),
        ] {
            let preferred = resolve_preferring(query, |complex| complex.has_route(route));
            assert_eq!(preferred, resolve(query), "{query} {route}");
        }
    }

    /// STN-8: where the query fits more stations than the search gives, preferred ones that
    /// it leaves out are listed too, and one is chosen only if the query begins a part of
    /// its name.
    #[test]
    fn preferred_in_a_long_tie() {
        for (query, route, stop_ids) in [
            // St George, which the first ten `st`s leave out.
            ("st", "SIR", &["S31"][..]),
            // The first ten have only the first of these.
            ("blv", "J", &["J15", "G06"]),
            // And neither of these.
            ("blvd", "7", &["707", "721"]),
        ] {
            assert_eq!(ambiguous_count(query), MAX_RESULTS, "{query}");
            let expected = stop_ids.iter().map(|id| complex_for_stop(id).unwrap());
            assert_eq!(
                resolve_preferring(query, |complex| complex.has_route(route)),
                resolution(expected.collect()),
                "{query} {route}"
            );
        }
    }

    /// STN-8: the preferred one of the stations that a typo fits best is chosen, though
    /// the typo begins no name.
    #[test]
    fn preferred_despite_a_typo() {
        for (query, route, stop_id) in [("bergn st", "F", "F20"), ("bay pkwyy", "N", "N07")] {
            assert!(ambiguous_count(query) > 1, "{query}");
            assert_eq!(
                resolve_preferring(query, |complex| complex.has_route(route)),
                Resolution::Found(complex_for_stop(stop_id).unwrap()),
                "{query} {route}"
            );
        }
    }

    /// STN-8: no search results means no match.
    #[test]
    fn no_match() {
        assert_eq!(resolve("xyzzy"), Resolution::NotFound);
        assert_eq!(resolve(""), Resolution::NotFound);
    }

    /// STN-4: ordinals and street types are abbreviated, and hyphens become spaces.
    #[test]
    fn normalize_examples() {
        for (raw, expected) in [
            ("14th Street", "14 st"),
            ("Union Square", "union sq"),
            ("Bedford-Nostrand Avs", "bedford nostrand avs"),
            ("Second Avenue", "2 av"),
            ("Jay St-MetroTech", "jay st metrotech"),
        ] {
            assert_eq!(normalize(raw), expected, "{raw:?}");
        }
    }

    /// STN-4: `&` becomes "and", and punctuation runs collapse to one space.
    #[test]
    fn normalize_ampersand_and_punctuation() {
        assert_eq!(
            normalize("Court St & Borough Hall"),
            "court st and borough hall"
        );
        assert_eq!(normalize("  Times Sq--42 St!! "), "times sq 42 st");
        assert_eq!(normalize("Lexington Av/59 St"), "lexington av 59 st");
        assert_eq!(normalize("&"), "and");
        assert_eq!(normalize(" -/ "), "");
    }

    /// STN-4: only a whole word of digits plus a suffix loses the suffix.
    #[test]
    fn normalize_ordinals() {
        assert_eq!(normalize("1st 2nd 3rd 4th 21st 111th"), "1 2 3 4 21 111");
        assert_eq!(normalize("st 1stst a1st 1 1th"), "st 1stst a1st 1 1");
        assert_eq!(normalize("First Fifth Tenth"), "1 5 10");
    }

    /// STN-4: letters outside a-z separate words, like any punctuation.
    #[test]
    fn normalize_non_ascii() {
        assert_eq!(normalize("Café Ñ 14"), "caf 14");
    }

    /// STN-1: a byte order mark, comment lines, CRLF endings and blank lines don't
    /// change the result, and labels are trimmed.
    #[test]
    fn csv_format_tolerance() {
        let csv = "\u{feff}# Source: somewhere\r\n\
                   Complex ID,GTFS Stop ID,Line,Stop Name,Borough,Daytime Routes,\
                   North Direction Label,South Direction Label,ADA,ADA Northbound,\
                   ADA Southbound,ADA Notes\r\n\
                   \r\n\
                   # Another comment\n\
                   1,X01,Test Line,A St,Q,A B, Up ,,0,0,0,\r\n";
        let complexes = load_complexes(csv, &LabelTable::new());
        assert_eq!(complexes.len(), 1);
        let p = &complexes[0].platforms[0];
        assert_eq!(p.stop_id, "X01");
        assert_eq!(p.routes, ["A", "B"]);
        assert_eq!(p.north_label, "Up");
        assert_eq!(p.south_label, "");
    }

    /// Quoted fields may contain commas and escaped quotes.
    #[test]
    fn csv_quoted_fields() {
        assert_eq!(
            parse_csv_line(r#"a,"b, c","say ""hi""",,"#),
            ["a", "b, c", r#"say "hi""#, "", ""]
        );
    }

    /// A label table with these lines after its header.
    fn label_table(rows: &str) -> Result<LabelTable, LabelTableError> {
        parse_label_table(&format!(
            "# A comment\nstop_id\tnorth_label\tsouth_label\n{rows}"
        ))
    }

    /// STN-1: the label table skips comments and blank lines, keeps empty labels, trims
    /// labels, and accepts CRLF endings.
    #[test]
    fn label_table_format() {
        let table =
            label_table("L08\tManhattan\t Canarsie \r\n\n# Another\nR01\t\tManhattan\n").unwrap();
        assert_eq!(table.len(), 2);
        assert_eq!(
            table["L08"],
            Labels {
                north: "Manhattan".to_owned(),
                south: "Canarsie".to_owned()
            }
        );
        assert_eq!(table["R01"].north, "");
        assert_eq!(table["R01"].south, "Manhattan");
        assert_eq!(label_table("").unwrap(), LabelTable::new());
    }

    /// STN-1: a malformed label table is an error that names the line.
    #[test]
    fn label_table_errors() {
        let reason = |result: Result<LabelTable, LabelTableError>| result.unwrap_err().to_string();
        assert_eq!(
            reason(label_table("L08\tManhattan\n")),
            "line 3: expected 3 tab-separated fields, found 2: \"L08\\tManhattan\""
        );
        assert_eq!(
            reason(label_table("L08\ta\tb\tc\n")),
            "line 3: expected 3 tab-separated fields, found 4: \"L08\\ta\\tb\\tc\""
        );
        assert_eq!(
            reason(label_table("L08\ta\tb\nL08\ta\tb\n")),
            "line 4: stop L08 is listed twice"
        );
        assert_eq!(reason(label_table("\ta\tb\n")), "line 3: bad stop ID \"\"");
        assert_eq!(
            reason(label_table(" L08\ta\tb\n")),
            "line 3: bad stop ID \" L08\""
        );
        assert!(
            reason(parse_label_table("# Only a comment\nL08\ta\tb\n"))
                .starts_with("line 2: expected the header")
        );
        assert!(reason(parse_label_table("")).starts_with("line 1: there's no header"));
    }

    /// STN-1: the bundled label table reads, and lists every platform.
    #[test]
    fn bundled_label_table_covers_every_platform() {
        let table = parse_label_table(DIRECTION_LABELS_TSV).unwrap();
        for complex in complexes() {
            for stop_id in complex.stop_ids() {
                assert!(table.contains_key(stop_id), "{stop_id}");
            }
        }
        assert_eq!(table.len(), 496);
    }

    /// STN-9: `Last Stop`, in any case and with spaces around it, is no label. Other
    /// labels are only trimmed.
    #[test]
    fn last_stop_is_no_label() {
        for label in ["Last Stop", "last stop", " LAST STOP ", "Last stop\t", ""] {
            assert_eq!(clean_label(label), "", "{label:?}");
        }
        for (label, cleaned) in [
            (" Manhattan ", "Manhattan"),
            ("Last Stop Av", "Last Stop Av"),
            ("Last  Stop", "Last  Stop"),
        ] {
            assert_eq!(clean_label(label), cleaned, "{label:?}");
        }
    }

    /// STN-9: `Last Stop` counts as no label whether it's in the station list or the
    /// label table.
    #[test]
    fn last_stop_from_either_source() {
        let csv = "Complex ID,GTFS Stop ID,Line,Stop Name,Borough,Daytime Routes,\
                   North Direction Label,South Direction Label,ADA,ADA Northbound,\
                   ADA Southbound,ADA Notes\n\
                   1,X01,Test Line,A St,Q,A,Inbound,Last Stop,0,0,0,\n\
                   2,X02,Test Line,B St,Q,A,Inbound,Outbound,0,0,0,\n";
        let table = label_table("X02\tlast stop\tCanarsie\n").unwrap();
        let complexes = load_complexes(csv, &table);
        let labels: Vec<(&str, &str)> = complexes
            .iter()
            .map(|c| {
                let p = &c.platforms[0];
                (p.label(Direction::North), p.label(Direction::South))
            })
            .collect();
        assert_eq!(labels, [("Inbound", ""), ("", "Canarsie")]);
    }

    /// STN-1: a platform's labels come from the label table; a platform it doesn't list
    /// keeps the labels in the station list.
    #[test]
    fn labels_from_table() {
        let csv = "Complex ID,GTFS Stop ID,Line,Stop Name,Borough,Daytime Routes,\
                   North Direction Label,South Direction Label,ADA,ADA Northbound,\
                   ADA Southbound,ADA Notes\n\
                   1,X01,Test Line,A St,Q,A,Uptown,Downtown,0,0,0,\n\
                   1,X02,Test Line,A St,Q,B,Uptown,Downtown,0,0,0,\n";
        let table = label_table("X01\t\tCanarsie\n").unwrap();
        let complexes = load_complexes(csv, &table);
        let [listed, unlisted] = &complexes[0].platforms[..] else {
            panic!("two platforms");
        };
        assert_eq!(
            (
                listed.label(Direction::North),
                listed.label(Direction::South)
            ),
            ("", "Canarsie")
        );
        assert_eq!(
            (
                unlisted.label(Direction::North),
                unlisted.label(Direction::South)
            ),
            ("Uptown", "Downtown")
        );
    }
}
