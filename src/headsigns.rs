//! Where a train is going: its headsign, from bundled static schedule data (ARR-5).
//!
//! Realtime trip updates don't say where a train is headed, but their trip IDs carry a
//! *shape*: the route, direction and stopping pattern, such as `1..S03R` in the trip ID
//! `000600_1..S03R`. The MTA's static schedule gives each shape a headsign ("South
//! Ferry"), and that's what the board shows. Trips on a shape the schedule doesn't know,
//! which is common for trips added in real time, fall back to the name of the last stop
//! in their update; failing that, the headsign is `?`.
//!
//! Both tables are generated from the MTA's static GTFS by `cargo xtask refresh-data`
//! and compiled into the binary.

use std::collections::HashMap;
use std::sync::LazyLock;

/// Shape ID → headsign, from the static schedule's `trips.txt`.
const HEADSIGNS_TSV: &str = include_str!("../data/headsigns.tsv");

/// Stop ID → stop name, from the static schedule's `stops.txt`. Includes directional
/// platform stops such as `635N`, which is what trip updates refer to.
const STOPS_TSV: &str = include_str!("../data/stops.tsv");

/// The headsign table, parsed the first time it's needed.
static HEADSIGNS: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| parse_table(HEADSIGNS_TSV));

/// The stop table, parsed the first time it's needed.
static STOP_NAMES: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| parse_table(STOPS_TSV));

/// What a train shows when nothing says where it's going.
pub const UNKNOWN: &str = "?";

/// The shape ID in a realtime trip ID: its second `_`-separated piece, ignoring any
/// after it (ARR-5). `None` without a `_`.
///
/// ```
/// use subway::headsigns::shape_id;
///
/// assert_eq!(shape_id("000600_1..S03R"), Some("1..S03R"));
/// assert_eq!(shape_id("000600_1..S03R_extra"), Some("1..S03R"));
/// assert_eq!(shape_id("000600"), None);
/// ```
#[must_use]
pub fn shape_id(trip_id: &str) -> Option<&str> {
    trip_id.split('_').nth(1)
}

/// The name of a stop, by its GTFS stop ID, directional platform stops included.
#[must_use]
pub fn stop_name(stop_id: &str) -> Option<&'static str> {
    STOP_NAMES.get(stop_id).copied()
}

/// A stop the bundled table knows, by its GTFS stop ID: the ID as the table has it, and
/// the stop's name. `None` for an ID the table doesn't have.
///
/// The ID given may come from a feed, which is untrusted; the one returned is the
/// table's own, so it can be shown as it is.
///
/// ```
/// use subway::headsigns::known_stop;
///
/// assert_eq!(known_stop("635S"), Some(("635S", "14 St-Union Sq")));
/// assert_eq!(known_stop("635S\u{1b}[2J"), None);
/// ```
#[must_use]
pub fn known_stop(stop_id: &str) -> Option<(&'static str, &'static str)> {
    STOP_NAMES
        .get_key_value(stop_id)
        .map(|(&id, &name)| (id, name))
}

/// Where a trip is going (ARR-5): the headsign of its shape, otherwise the name of its
/// last stop, otherwise [`UNKNOWN`].
///
/// `last_stop_id` is the stop ID of the trip update's last stop time update.
#[must_use]
pub fn headsign(trip_id: &str, last_stop_id: Option<&str>) -> &'static str {
    shape_id(trip_id)
        .and_then(|shape| HEADSIGNS.get(shape).copied())
        .or_else(|| last_stop_id.and_then(stop_name))
        .unwrap_or(UNKNOWN)
}

/// Parses a table file written by `cargo xtask refresh-data`: `#` comment lines, a
/// header row, then one tab-separated key and value per line.
fn parse_table(text: &'static str) -> HashMap<&'static str, &'static str> {
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .skip(1)
        .filter_map(|line| line.split_once('\t'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// DATA-1: the bundled tables load in full.
    #[test]
    fn tables_load() {
        assert_eq!(HEADSIGNS.len(), 261);
        assert_eq!(STOP_NAMES.len(), 1488);
        assert!(
            !HEADSIGNS.contains_key("shape_id"),
            "the header row isn't data"
        );
    }

    /// ARR-5: a known shape gives its headsign.
    #[test]
    fn headsign_from_shape() {
        assert_eq!(headsign("000600_1..S03R", Some("142S")), "South Ferry");
        assert_eq!(
            headsign("063100_1..N03R", None),
            "Van Cortlandt Park-242 St"
        );
    }

    /// ARR-5: an unknown shape falls back to the last stop's name, looked up with its
    /// direction suffix.
    #[test]
    fn headsign_from_last_stop() {
        assert_eq!(headsign("065150_L..N", Some("L01N")), "8 Av");
        assert_eq!(headsign("no-shape", Some("635S")), "14 St-Union Sq");
    }

    /// ARR-5: with neither, the headsign is `?`.
    #[test]
    fn unknown_headsign() {
        assert_eq!(headsign("065150_L..N", None), UNKNOWN);
        assert_eq!(headsign("065150_L..N", Some("XXXN")), UNKNOWN);
        assert_eq!(headsign("", None), UNKNOWN);
    }

    /// ARR-5: only the second piece of the trip ID is the shape.
    #[test]
    fn shape_ids() {
        assert_eq!(shape_id("a_b_c"), Some("b"));
        assert_eq!(shape_id("a_"), Some(""));
        assert_eq!(shape_id(""), None);
    }

    /// Platform stops are in the stop table, with their station's name.
    #[test]
    fn stop_names() {
        assert_eq!(stop_name("101"), Some("Van Cortlandt Park-242 St"));
        assert_eq!(stop_name("101N"), Some("Van Cortlandt Park-242 St"));
        assert_eq!(stop_name("nope"), None);
    }
}
