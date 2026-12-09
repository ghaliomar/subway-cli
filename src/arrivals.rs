//! Upcoming trains at a station, from realtime trip updates.
//!
//! # Routes
//!
//! Feeds identify routes by IDs that aren't always what riders call them: the 42 St
//! shuttle is `GS`, and the 6 express is `6X`. [`route_name`] maps them to the names
//! on signs and maps (ARR-3).

/// Feed route IDs that riders know by another name (ARR-3): the three shuttles are all
/// "S", and the Staten Island Railway is "SIR".
const ROUTE_ALIASES: [(&str, &str); 5] = [
    ("GS", "S"),
    ("FS", "S"),
    ("H", "S"),
    ("SS", "SIR"),
    ("SI", "SIR"),
];

/// The route riders know for a feed route ID, and whether it's that route's express
/// (ARR-3).
///
/// ```
/// use subway::arrivals::route_name;
///
/// assert_eq!(route_name("6"), ("6", false));
/// assert_eq!(route_name("6X"), ("6", true));
/// assert_eq!(route_name("GS"), ("S", false));
/// assert_eq!(route_name("SI"), ("SIR", false));
/// ```
#[must_use]
pub fn route_name(route_id: &str) -> (&str, bool) {
    if let Some(&(_, name)) = ROUTE_ALIASES.iter().find(|(id, _)| *id == route_id) {
        return (name, false);
    }
    // A two-character ID ending in X is an express: 6X, 7X, FX.
    match route_id.strip_suffix('X') {
        Some(route) if route.chars().count() == 1 => (route, true),
        _ => (route_id, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ARR-3: the cases from the Python `test_display_route`.
    #[test]
    fn route_names_python_cases() {
        for (route_id, expected) in [
            ("6", ("6", false)),
            ("6X", ("6", true)),
            ("GS", ("S", false)),
            ("FS", ("S", false)),
            ("SI", ("SIR", false)),
        ] {
            assert_eq!(route_name(route_id), expected, "{route_id:?}");
        }
    }

    /// ARR-3: every alias, and IDs that only look like expresses.
    #[test]
    fn route_names_edge_cases() {
        assert_eq!(route_name("H"), ("S", false));
        assert_eq!(route_name("SS"), ("SIR", false));
        assert_eq!(route_name("7X"), ("7", true));
        assert_eq!(route_name("FX"), ("F", true));
        assert_eq!(
            route_name("X"),
            ("X", false),
            "one character isn't an express"
        );
        assert_eq!(
            route_name("ABX"),
            ("ABX", false),
            "three characters aren't either"
        );
        assert_eq!(route_name("SIR"), ("SIR", false));
        assert_eq!(route_name(""), ("", false));
    }
}
