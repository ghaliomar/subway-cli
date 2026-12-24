//! Where a train is going: its headsign, from bundled static schedule data (ARR-5).
//!
//! Realtime trip updates don't say where a train is headed. They list its stops, and the
//! name of the last one is what the board shows. Their trip IDs also carry a *shape*: the
//! route, direction and stopping pattern, such as `1..S03R` in the trip ID
//! `000600_1..S03R`, and the MTA's static schedule gives each shape a headsign ("South
//! Ferry"). The two nearly always agree. But when the MTA sends a train to another last
//! stop, its trip keeps its ID, so the shape only says where it would have gone
//! ([`rerouted_from`]). The shape's headsign is shown if the last stop isn't known; and if
//! the schedule doesn't know the shape either, which is common for trips added in real
//! time, `?`.
//!
//! A headsign is the name of the stop where its trains end, so another name means another
//! stop, but for one with two names: trains whose headsign is Jamaica Center-Parsons/Archer
//! end at what the static schedule calls Jamaica Center-York College. Here, the stop has the
//! first, as it does in the station list.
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

/// The stop table, parsed the first time it's needed. Each stop has the name that the
/// headsigns of the trains ending there say.
static STOP_NAMES: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| {
    let (jamaica_center, headsign) = JAMAICA_CENTER;
    let mut names = parse_table(STOPS_TSV);
    for name in names.values_mut().filter(|name| **name == jamaica_center) {
        *name = headsign;
    }
    names
});

/// The one stop whose name in the static schedule isn't what its trains' headsigns say: the
/// name, and what they say.
const JAMAICA_CENTER: (&str, &str) = (
    "Jamaica Center-York College",
    "Jamaica Center-Parsons/Archer",
);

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

/// Where a trip is going (ARR-5): the name of the stop where it ends; or if that isn't known,
/// the headsign of its shape; or without either, [`UNKNOWN`].
///
/// `last_stop_id` is the stop ID of the last stop of its trip update. It isn't known if it's
/// not in the stop table. A trip that ends where its shape does has its shape's headsign, as
/// every headsign is the name of a stop.
///
/// ```
/// use subway::headsigns::headsign;
///
/// assert_eq!(headsign("043250_A..S58R", Some("H11S")), "Far Rockaway-Mott Av");
/// assert_eq!(headsign("043250_A..S58R", Some("A65S")), "Ozone Park-Lefferts Blvd");
/// ```
#[must_use]
pub fn headsign(trip_id: &str, last_stop_id: Option<&str>) -> &'static str {
    last_stop_id
        .and_then(stop_name)
        .or_else(|| scheduled_headsign(trip_id))
        .unwrap_or(UNKNOWN)
}

/// Where the trip's ID says it goes, if that isn't where it's going ([`headsign`]).
///
/// ```
/// use subway::headsigns::rerouted_from;
///
/// assert_eq!(rerouted_from("043250_A..S58R", Some("H11S")), None);
/// assert_eq!(
///     rerouted_from("043250_A..S58R", Some("A65S")),
///     Some("Far Rockaway-Mott Av")
/// );
/// ```
#[must_use]
pub fn rerouted_from(trip_id: &str, last_stop_id: Option<&str>) -> Option<&'static str> {
    scheduled_headsign(trip_id).filter(|&scheduled| scheduled != headsign(trip_id, last_stop_id))
}

/// The headsign of the shape in a trip's ID, if the schedule knows it.
fn scheduled_headsign(trip_id: &str) -> Option<&'static str> {
    HEADSIGNS.get(shape_id(trip_id)?).copied()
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
    use std::collections::HashSet;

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

    /// A trip that ends at a stop of another name than its shape's headsign goes there; its
    /// last stop's name doesn't matter if the stop table doesn't have it.
    #[test]
    fn headsign_of_a_rerouted_trip() {
        let far_rockaway = Some("Far Rockaway-Mott Av");
        for (last_stop, going, from) in [
            (Some("A65S"), "Ozone Park-Lefferts Blvd", far_rockaway),
            (Some("H11S"), "Far Rockaway-Mott Av", None),
            (Some("XXXS"), "Far Rockaway-Mott Av", None),
            (None, "Far Rockaway-Mott Av", None),
        ] {
            assert_eq!(headsign("043250_A..S58R", last_stop), going);
            assert_eq!(rerouted_from("043250_A..S58R", last_stop), from);
        }
        assert_eq!(rerouted_from("065150_L..N", Some("L01N")), None);
        assert_eq!(rerouted_from("065150_L..N", None), None);
    }

    /// Jamaica Center has two names in the static schedule, and only the headsign's here: as
    /// a stop, and for trains scheduled there, those sent there, and those the schedule
    /// doesn't know. One sent elsewhere shows where.
    #[test]
    fn jamaica_center_has_one_name() {
        let center = "Jamaica Center-Parsons/Archer";
        assert_eq!(
            parse_table(STOPS_TSV)["G05N"],
            "Jamaica Center-York College"
        );
        for stop_id in ["G05", "G05N", "G05S"] {
            assert_eq!(stop_name(stop_id), Some(center));
            assert_eq!(known_stop(stop_id), Some((stop_id, center)));
        }
        for (trip_id, last_stop, going, from) in [
            ("055800_E..N66R", "G05N", center, None),
            ("055300_E..N55R", "G05N", center, Some("Jamaica-179 St")),
            ("047000_E..N", "G05N", center, None),
            ("055800_E..N66R", "F01N", "Jamaica-179 St", Some(center)),
        ] {
            assert_eq!(headsign(trip_id, Some(last_stop)), going, "{trip_id}");
            assert_eq!(rerouted_from(trip_id, Some(last_stop)), from, "{trip_id}");
        }
    }

    /// Every headsign in the table is a stop's name, so a trip that ends where its shape
    /// does shows its shape's headsign. If a refresh of the tables adds one that isn't, its
    /// trains would seem to go elsewhere: give the stop its headsign, as
    /// [`STOP_NAMES`] does Jamaica Center.
    #[test]
    fn headsigns_name_stops() {
        let stops: HashSet<&str> = STOP_NAMES.values().copied().collect();
        let unnamed: Vec<_> = HEADSIGNS
            .iter()
            .filter(|(_, headsign)| !stops.contains(*headsign))
            .collect();
        assert_eq!(unnamed, []);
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
