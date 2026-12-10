//! Finding what a command is about: a favorite, or a station (CLI-8).
//!
//! `subway home` and `subway union sq` are typed the same way, so the words are first
//! looked up as a favorite's name, then as a station. A station name can fit several
//! stations (there are six 86 Sts); then the user is asked to choose, rather than
//! shown the wrong one (CLI-10).

use crate::arrivals::Filter;
use crate::cli::Filters;
use crate::config::{self, Favorites};
use crate::direction::Direction;
use crate::stations::{self, Complex, Resolution};

use super::CliError;

/// A station, with the lines and direction to show there: what `show` and `alerts`
/// work from.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// The station.
    pub station: &'static Complex,
    /// Only these routes, uppercased; empty for all.
    pub lines: Vec<String>,
    /// Only this direction; `None` for both.
    pub direction: Option<Direction>,
}

impl Target {
    /// The arrivals filter for the target's lines and direction.
    #[must_use]
    pub fn filter(&self) -> Filter {
        Filter {
            lines: self.lines.clone(),
            direction: self.direction,
        }
    }
}

/// The favorites in the user's config file (CFG-1, CFG-2). No file means none.
///
/// # Errors
///
/// [`CliError::Config`] if the file can't be found, read or parsed (CFG-3).
pub fn load_favorites() -> Result<Favorites, CliError> {
    Ok(config::load_favorites(&config::config_path()?)?)
}

/// The station `query` names, by stop ID or by name (STN-8).
///
/// # Errors
///
/// [`CliError::NoStation`] if nothing matches (CLI-9), and
/// [`CliError::AmbiguousStation`] if several stations match about equally well
/// (CLI-10). Both keep `query` as given, for the message.
pub fn resolve_station(query: &str) -> Result<&'static Complex, CliError> {
    match stations::resolve(query) {
        Resolution::Found(station) => Ok(station),
        Resolution::NotFound => Err(CliError::NoStation {
            query: query.to_owned(),
            favorite: None,
        }),
        Resolution::Ambiguous(stations) => Err(CliError::AmbiguousStation {
            query: query.to_owned(),
            stations,
        }),
    }
}

/// What `query` and the `-l` and `-d` options ask for (CLI-8).
///
/// If `query`, lowercased, is the name of one of `favorites`, it's that favorite's
/// station. Its saved lines apply unless `-l` gave some, and its saved direction
/// unless `-d` gave one; `-d both` overrides a saved direction. Otherwise `query` is
/// [resolved as a station](resolve_station), with the options as given.
///
/// # Errors
///
/// [`resolve_station`]'s, for `query` or for the favorite's saved station. For a
/// favorite, [`CliError::NoStation`] names it, so the user knows which favorite to
/// fix.
pub fn resolve_target(
    query: &str,
    filters: &Filters,
    favorites: &Favorites,
) -> Result<Target, CliError> {
    let lines = filters.lines();
    let direction = filters.direction.as_ref().map(|given| given.direction);
    let key = query.to_lowercase();
    let Some(favorite) = favorites.get(&key) else {
        return Ok(Target {
            station: resolve_station(query)?,
            lines,
            direction: direction.flatten(),
        });
    };
    let station = resolve_station(&favorite.station).map_err(|error| match error {
        CliError::NoStation { query, .. } => CliError::NoStation {
            query,
            favorite: Some(key),
        },
        error => error,
    })?;
    Ok(Target {
        station,
        lines: if lines.is_empty() {
            favorite.lines.clone()
        } else {
            lines
        },
        direction: direction.unwrap_or(favorite.direction),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::parse_direction;
    use crate::config::Favorite;

    /// Filters as `-l` and `-d` would give them.
    fn filters(lines: &[&str], direction: Option<&str>) -> Filters {
        Filters {
            lines: lines.iter().map(|&line| line.to_owned()).collect(),
            direction: direction.map(|word| parse_direction(word).unwrap()),
        }
    }

    /// No `-l` or `-d`.
    fn none() -> Filters {
        filters(&[], None)
    }

    /// A favorite `work` at Union Sq's L platform, for the L, going south; and `home`
    /// at Bedford Av, saved as a name rather than a stop ID, as a hand edit might.
    fn favorites() -> Favorites {
        let work = Favorite {
            station: "L03".to_owned(),
            name: "14 St-Union Sq".to_owned(),
            lines: vec!["L".to_owned()],
            direction: Some(Direction::South),
        };
        let home = Favorite {
            station: "bedford av".to_owned(),
            ..Favorite::default()
        };
        Favorites::from([("work".to_owned(), work), ("home".to_owned(), home)])
    }

    /// CLI-4, CLI-8: station words resolve as a station, with no filters unless given.
    #[test]
    fn station_without_quotes() {
        let target = resolve_target("union sq", &none(), &Favorites::new()).unwrap();
        assert_eq!(target.station.name, "14 St-Union Sq");
        assert_eq!(target.lines, Vec::<String>::new());
        assert_eq!(target.direction, None);
    }

    /// CLI-5, CLI-6, CLI-8: a station's filters are the options given.
    #[test]
    fn direction_and_line_filters() {
        let given = filters(&["l"], Some("down"));
        let target = resolve_target("union sq", &given, &Favorites::new()).unwrap();
        assert_eq!(target.station.name, "14 St-Union Sq");
        assert_eq!(target.lines, ["L"]);
        assert_eq!(target.direction, Some(Direction::South));
        assert_eq!(
            target.filter(),
            Filter {
                lines: vec!["L".to_owned()],
                direction: Some(Direction::South)
            }
        );
        let both = filters(&[], Some("both"));
        let target = resolve_target("union sq", &both, &Favorites::new()).unwrap();
        assert_eq!(target.direction, None);
    }

    /// CLI-8: a favorite's name, in any case, gives its station, lines and direction.
    #[test]
    fn favorite() {
        let target = resolve_target("Work", &none(), &favorites()).unwrap();
        assert_eq!(target.station.first_stop_id(), "R20");
        assert!(target.station.has_stop("L03"));
        assert_eq!(target.lines, ["L"]);
        assert_eq!(target.direction, Some(Direction::South));
    }

    /// CLI-8: `-l` and `-d` override a favorite's lines and direction, and `-d both`
    /// overrides a saved direction.
    #[test]
    fn options_override_a_favorite() {
        let target = resolve_target("work", &filters(&["4"], None), &favorites()).unwrap();
        assert_eq!(target.lines, ["4"]);
        assert_eq!(target.direction, Some(Direction::South));

        let target = resolve_target("work", &filters(&[], Some("up")), &favorites()).unwrap();
        assert_eq!(target.lines, ["L"]);
        assert_eq!(target.direction, Some(Direction::North));

        let target = resolve_target("work", &filters(&[], Some("both")), &favorites()).unwrap();
        assert_eq!(target.direction, None);

        // `-l ,` names no lines, so the favorite's apply.
        let target = resolve_target("work", &filters(&[","], None), &favorites()).unwrap();
        assert_eq!(target.lines, ["L"]);
    }

    /// CLI-8, CFG-2: a favorite saved with a station name resolves that name.
    #[test]
    fn favorite_saved_as_a_name() {
        let target = resolve_target("home", &none(), &favorites()).unwrap();
        assert_eq!(target.station.name, "Bedford Av");
        assert_eq!(target.direction, None);
    }

    /// CLI-8: a favorite's name only counts as a whole; anything else is a station
    /// name, even if it contains one.
    #[test]
    fn not_a_favorite() {
        // "work work" happens to look most like York St.
        let target = resolve_target("work work", &none(), &favorites()).unwrap();
        assert_eq!(target.station.name, "York St");
        assert_eq!(target.lines, Vec::<String>::new());
    }

    /// CLI-9: nothing matches.
    #[test]
    fn unknown_station() {
        let error = resolve_station("xyzzy").unwrap_err();
        assert!(matches!(
            error,
            CliError::NoStation { query, favorite: None } if query == "xyzzy"
        ));
    }

    /// CLI-9: a favorite whose saved station matches nothing is named, in lowercase.
    #[test]
    fn favorite_station_gone() {
        let gone = Favorite {
            station: "Z99".to_owned(),
            ..Favorite::default()
        };
        let favorites = Favorites::from([("gone".to_owned(), gone)]);
        let error = resolve_target("Gone", &none(), &favorites).unwrap_err();
        assert!(
            matches!(
                &error,
                CliError::NoStation { query, favorite: Some(name) }
                    if query == "Z99" && name == "gone"
            ),
            "{error:?}"
        );
    }

    /// CLI-10: several stations match, best first.
    #[test]
    fn ambiguous_station() {
        let CliError::AmbiguousStation { query, stations } = resolve_station("86 st").unwrap_err()
        else {
            panic!("not ambiguous");
        };
        assert_eq!(query, "86 st");
        let ids: Vec<&str> = stations.iter().map(|s| s.first_stop_id()).collect();
        assert_eq!(ids, ["R44", "N10", "A20", "121", "626", "Q04"]);
    }
}
