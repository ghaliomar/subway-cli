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
//! # Directions
//!
//! Every subway track has a **railroad direction**, north or south ([`Direction`]).
//! It is a convention, not a compass bearing: in Brooklyn and Queens, "north" usually
//! means "towards Manhattan", whatever way the train actually faces. Each platform
//! carries the sign text for both directions ([`Platform::label`]), such as
//! "Manhattan" and "Canarsie - Rockaway Pkwy" at Bedford Av, and that text is what
//! riders recognize.

use std::collections::HashMap;
use std::sync::LazyLock;

/// The MTA "Subway Stations" dataset, one row per platform (STN-1).
const STATIONS_CSV: &str = include_str!("../data/stations.csv");

/// All complexes, built from [`STATIONS_CSV`] the first time they're needed.
static COMPLEXES: LazyLock<Vec<Complex>> = LazyLock::new(|| load_complexes(STATIONS_CSV));

/// A railroad direction: the MTA's north or south for a track.
///
/// This often differs from compass direction (see the [module docs](self)), so show
/// riders the platform's [label](Platform::label) rather than "north" or "south".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Railroad north, `N` in GTFS stop IDs. Usually towards Manhattan or uptown.
    North,
    /// Railroad south, `S` in GTFS stop IDs. Usually away from Manhattan or downtown.
    South,
}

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
}

/// Every station complex, in the order they first appear in the data.
#[must_use]
pub fn complexes() -> &'static [Complex] {
    &COMPLEXES
}

/// The complex with a platform whose stop ID is `stop_id`, ignoring case.
#[must_use]
pub fn complex_for_stop(stop_id: &str) -> Option<&'static Complex> {
    let stop_id = stop_id.to_uppercase();
    complexes().iter().find(|c| c.has_stop(&stop_id))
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

/// Builds the complexes from the station list's CSV text (STN-1, STN-2).
///
/// # Panics
///
/// If the CSV lacks a column the code needs, or a row has fewer fields than the header.
/// The data is compiled in and loaded by the tests, so this can't happen in a release.
fn load_complexes(csv: &str) -> Vec<Complex> {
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

    // Group platforms by Complex ID, keeping the order in which IDs first appear.
    // Each group keeps its first row's borough code.
    let mut groups: Vec<(String, String, Vec<Platform>)> = Vec::new();
    let mut group_of: HashMap<String, usize> = HashMap::new();
    for row in records {
        let platform = Platform {
            stop_id: row[stop_id].clone(),
            name: row[stop_name].clone(),
            line: row[line].clone(),
            routes: row[routes].split_whitespace().map(String::from).collect(),
            north_label: row[north].trim().to_owned(),
            south_label: row[south].trim().to_owned(),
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
/// skipped. A quoted field can't span lines; the MTA data has none, and the Python
/// version couldn't read them either.
fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    text.lines()
        .filter(|line| !line.is_empty())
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
    /// every platform's routes. Ported from `test_complex_groups_platforms`, which
    /// reached the complex through `resolve("union square")`; that lookup is tested
    /// with resolve's other cases.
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

    /// STN-2: borough codes become names; unknown codes are kept as they are.
    #[test]
    fn borough_names() {
        assert_eq!(borough_name("Bk"), "Brooklyn");
        assert_eq!(borough_name("SI"), "Staten Island");
        assert_eq!(borough_name("Nj"), "Nj");
        assert_eq!(complex_for_stop("L08").unwrap().borough, "Brooklyn");
    }

    /// STN-3: the description lists routes, distinct lines and the borough. Expected
    /// strings come from the Python version.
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

    /// STN-9: each platform has a sign label per direction. Ported from
    /// `test_direction_labels`.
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

    /// STN-4: the cases from the Python `test_normalize`.
    #[test]
    fn normalize_python_cases() {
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

    /// STN-1: a byte order mark, CRLF endings and blank lines don't change the result,
    /// and labels are trimmed.
    #[test]
    fn csv_format_tolerance() {
        let csv = "\u{feff}Complex ID,GTFS Stop ID,Line,Stop Name,Borough,Daytime Routes,\
                   North Direction Label,South Direction Label\r\n\
                   \r\n\
                   1,X01,Test Line,A St,Q,A B, Up ,\r\n";
        let complexes = load_complexes(csv);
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
}
