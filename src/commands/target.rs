//! Finding what a command is about: a favorite, or a station (CLI-8).
//!
//! `subway home` and `subway union sq` are typed the same way, so the words are first
//! looked up as a favorite's name, then as a station. A station name can fit several
//! stations (there are six 86 Sts); then the user is asked to choose, rather than
//! shown the wrong one (CLI-10).
//!
//! A config file that can't be read doesn't stop `show` or `alerts`: they say so and
//! go on without favorites ([`find_target`], CFG-3).

use crate::arrivals::Filter;
use crate::cli::Filters;
use crate::config::{self, ConfigError, Favorite, Favorites};
use crate::direction::Direction;
use crate::render::{Style, Text};
use crate::stations::{self, Complex, Resolution};

use super::output::{note, note_message};
use super::{CliError, Sink};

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
    /// The notes written to stderr while finding the target ([`find_target`]), as
    /// plain text without their "Note:", for output that repeats them, such as JSON.
    pub notes: Vec<String>,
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

/// What `query` and the `-l` and `-d` options ask for in `show` and `alerts`, looked up
/// among the favorites in the user's config file first (CLI-8, CFG-1, CFG-2). No file
/// means no favorites.
///
/// If the config file can't be found, read or parsed, a note on `stderr` says why and
/// that favorites are skipped, and `query` is looked up as a station only (CFG-3):
/// a broken config file shouldn't keep anyone from a station's trains. If `query` is
/// a favorite whose lines are used (no `-l` lines) and some aren't subway lines, a
/// note says so (CFG-2). Either note comes before anything else, and only once, since
/// this runs once even in watch mode, and the target keeps it ([`Target::notes`]).
/// `subway fav` stops instead, since it would overwrite a file it couldn't read.
///
/// # Errors
///
/// [`resolve_target`]'s.
pub fn find_target(query: &str, filters: &Filters, stderr: &mut Sink) -> Result<Target, CliError> {
    let favorites = config::config_path()
        .and_then(|path| config::load_config(&path))
        .map(config::Config::into_favorites);
    target_among(query, filters, favorites, stderr)
}

/// [`find_target`], with the `favorites` read from the config file, or why they
/// couldn't be.
///
/// When favorites were skipped and no station matches, the error says `query` may
/// have been meant as a favorite, rather than only suggesting a stop ID or a search.
fn target_among(
    query: &str,
    filters: &Filters,
    favorites: Result<Favorites, ConfigError>,
    stderr: &mut Sink,
) -> Result<Target, CliError> {
    let mut notes = Vec::new();
    let (favorites, skipped) = match favorites {
        Ok(favorites) => (favorites, false),
        Err(error) => {
            let note = skipping_favorites(&error);
            // Not wrapped, so the path can be copied whole. Nothing more can be done
            // if stderr is broken, and the board can still be shown.
            let _ = stderr.line(&note);
            notes.push(note_message(&note));
            (Favorites::new(), true)
        }
    };
    let mut result = resolve_target(query, filters, &favorites);
    // The favorite's lines apply only without -l, and so does the warning about them.
    let key = query.to_lowercase();
    if let Some(favorite) = favorites.get(&key)
        && result.is_ok()
        && filters.lines().is_empty()
        && let Some(warning) = unknown_lines_note(&key, favorite, PathShown::Elsewhere)
    {
        // Nothing more can be done if stderr is broken, and the board can still be
        // shown.
        let _ = stderr.wrapped(&warning);
        notes.push(note_message(&warning));
    }
    match &mut result {
        Ok(target) => target.notes = notes,
        Err(CliError::NoStation {
            favorites_skipped, ..
        }) => *favorites_skipped = skipped,
        Err(_) => {}
    }
    result
}

/// Where the config file's path is, for a note that asks to fix the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PathShown {
    /// Nowhere in the output: `subway fav list` shows it.
    Elsewhere,
    /// Above the note, as `subway fav list` prints it.
    Above,
    /// In the JSON's `config_file`, as `subway fav list --json` prints it.
    InJson,
}

/// The [note] that the favorite `name` names lines that aren't subway lines, if it
/// does (CFG-2), what's shown instead (its other lines, [`Favorite::known_lines`], or
/// every line if it has none) and how to fix it, in the config file whose path is
/// where `path` says.
///
/// ```text
/// Note: Favorite "home" names ZZ, which isn't a subway line; it's left out. Fix the
/// favorite in the config file (subway fav list shows where), or save it again with
/// subway fav add.
/// ```
pub(crate) fn unknown_lines_note(name: &str, favorite: &Favorite, path: PathShown) -> Option<Text> {
    let unknown = favorite.unknown_lines();
    let (last, rest) = unknown.split_last()?;
    let names = if rest.is_empty() {
        last.clone()
    } else {
        format!("{} and {last}", rest.join(", "))
    };
    let what = if rest.is_empty() {
        "which isn't a subway line"
    } else {
        "which aren't subway lines"
    };
    let instead = match (favorite.known_lines().is_empty(), rest.is_empty()) {
        (true, _) => ", so the favorite shows every line",
        (false, true) => "; it's left out",
        (false, false) => "; they're left out",
    };
    let (plain, bold) = (Style::new(), Style::new().bold());
    let mut text = note(&format!(
        "Favorite \"{name}\" names {names}, {what}{instead}. Fix the favorite in the \
         config file"
    ));
    match path {
        PathShown::Elsewhere => {
            text.push(" (", plain)
                .push("subway fav list", bold)
                .push(" shows where)", plain);
        }
        PathShown::Above => {
            text.push(" above", plain);
        }
        PathShown::InJson => {
            text.push(" (its path is in the JSON's config_file)", plain);
        }
    }
    text.push(", or save it again with ", plain)
        .push("subway fav add", bold)
        .push(".", plain);
    Some(text)
}

/// The [note] that favorites are skipped because of `error` (CFG-3), in the words
/// `subway fav` stops with, which say what's wrong and with which file.
fn skipping_favorites(error: &ConfigError) -> Text {
    note(&format!("{error}. Skipping favorites."))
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
            favorites_skipped: false,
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
/// station. Its saved lines that are subway lines ([`Favorite::known_lines`]) apply
/// unless `-l` gave some, and its saved direction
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
            notes: Vec::new(),
        });
    };
    let station = resolve_station(&favorite.station).map_err(|error| match error {
        CliError::NoStation { query, .. } => CliError::NoStation {
            query,
            favorite: Some(key),
            favorites_skipped: false,
        },
        error => error,
    })?;
    Ok(Target {
        station,
        lines: if lines.is_empty() {
            favorite.known_lines()
        } else {
            lines
        },
        direction: direction.unwrap_or(favorite.direction),
        notes: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::path::PathBuf;

    use super::*;
    use crate::cli::parse_direction;
    use crate::config::Favorite;
    use crate::render::ColorMode;

    /// CFG-2: the note about a favorite's unknown lines names them all, says what's
    /// shown instead, and how to fix it, pointing to the config file's path wherever
    /// the output has it; there's none without unknown lines.
    #[test]
    fn unknown_lines_notes() {
        let with = |lines: &[&str]| Favorite {
            station: "A41".to_owned(),
            name: String::new(),
            lines: lines.iter().map(|&line| line.to_owned()).collect(),
            direction: None,
        };
        let note = |lines: &[&str], path| {
            unknown_lines_note("home", &with(lines), path).map(|text| text.plain())
        };
        let fix = "Fix the favorite in the config file (subway fav list shows where), or \
                   save it again with subway fav add.";
        for (lines, says) in [
            (
                &["F", "ZZ"][..],
                "names ZZ, which isn't a subway line; it's left out.",
            ),
            (
                &["ZZ", "F", "QQ"],
                "names ZZ and QQ, which aren't subway lines; they're left out.",
            ),
            (
                &["F", "ZZ", "QQ", "XX"],
                "names ZZ, QQ and XX, which aren't subway lines; they're left out.",
            ),
            (
                &["ZZ"],
                "names ZZ, which isn't a subway line, so the favorite shows every line.",
            ),
            (
                &["ZZ", "QQ"],
                "names ZZ and QQ, which aren't subway lines, so the favorite shows every \
                 line.",
            ),
        ] {
            assert_eq!(
                note(lines, PathShown::Elsewhere).as_deref(),
                Some(format!("Note: Favorite \"home\" {says} {fix}").as_str()),
                "{lines:?}"
            );
        }
        assert_eq!(
            note(&["ZZ"], PathShown::Above).as_deref(),
            Some(
                "Note: Favorite \"home\" names ZZ, which isn't a subway line, so the favorite \
                 shows every line. Fix the favorite in the config file above, or save it \
                 again with subway fav add."
            )
        );
        assert_eq!(
            note(&["ZZ"], PathShown::InJson).as_deref(),
            Some(
                "Note: Favorite \"home\" names ZZ, which isn't a subway line, so the favorite \
                 shows every line. Fix the favorite in the config file (its path is in the \
                 JSON's config_file), or save it again with subway fav add."
            )
        );
        assert_eq!(note(&["F", "FX"], PathShown::Elsewhere), None);
        assert_eq!(note(&[], PathShown::Elsewhere), None);

        // The commands are bold, as in other hints; the rest isn't.
        let text = unknown_lines_note("home", &with(&["ZZ"]), PathShown::Elsewhere).unwrap();
        let bold: Vec<&str> = text
            .spans()
            .iter()
            .filter(|span| span.style().get_effects().contains(anstyle::Effects::BOLD))
            .map(crate::render::Span::text)
            .collect();
        assert_eq!(bold, ["subway fav list", "subway fav add"]);
    }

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
            CliError::NoStation { query, favorite: None, favorites_skipped: false } if query == "xyzzy"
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
                CliError::NoStation { query, favorite: Some(name), .. }
                    if query == "Z99" && name == "gone"
            ),
            "{error:?}"
        );
    }

    /// Finds the target for `query`, with no `-l` or `-d`, among `favorites` as read
    /// from the config file, returning it and what was written to stderr.
    fn among(
        query: &str,
        favorites: Result<Favorites, ConfigError>,
    ) -> (Result<Target, CliError>, String) {
        let mut stderr = Vec::new();
        let mut sink = Sink::new(&mut stderr, ColorMode::Off, 80);
        let result = target_among(query, &none(), favorites, &mut sink);
        drop(sink);
        (result, String::from_utf8(stderr).unwrap())
    }

    /// CFG-3, OUT-1: a config file that can't be found, read or parsed is skipped,
    /// after a note on stderr that says why, on one line however long, so the path can
    /// be copied whole. The query is then looked up as a station.
    #[test]
    fn unreadable_config() {
        let path = PathBuf::from("/home/me/.config/subway/config.toml");
        for (error, expected) in [
            (
                ConfigError::NoLocation {
                    variables: "XDG_CONFIG_HOME or HOME",
                },
                "Note: can't find a config directory: set XDG_CONFIG_HOME or HOME. Skipping \
                 favorites.\n",
            ),
            (
                ConfigError::Read {
                    path: path.clone(),
                    source: io::Error::from(io::ErrorKind::PermissionDenied),
                },
                "Note: couldn't read /home/me/.config/subway/config.toml: permission denied. \
                 Skipping favorites.\n",
            ),
            (
                ConfigError::Malformed {
                    path: path.clone(),
                    position: Some((1, 16)),
                    message: "unclosed table, expected `]`".to_owned(),
                },
                "Note: /home/me/.config/subway/config.toml isn't valid TOML at line 1, column \
                 16: unclosed table, expected `]`. Skipping favorites.\n",
            ),
        ] {
            let (target, stderr) = among("bedford av", Err(error));
            let target = target.unwrap();
            assert_eq!(target.station.name, "Bedford Av");
            assert_eq!(stderr, expected);
            let note = expected.strip_prefix("Note: ").unwrap().trim_end();
            assert_eq!(target.notes, [note]);
        }
    }

    /// CLI-9, CFG-3: when favorites were skipped, a query that matches no station may
    /// have been meant as one, and the error says so; otherwise it doesn't.
    #[test]
    fn unknown_station_without_favorites() {
        let error = ConfigError::NoLocation { variables: "HOME" };
        let (result, _) = among("home", Err(error));
        assert!(
            matches!(
                &result,
                Err(CliError::NoStation { query, favorite: None, favorites_skipped: true })
                    if query == "home"
            ),
            "{result:?}"
        );
        let (result, _) = among("home", Ok(Favorites::new()));
        assert!(
            matches!(
                &result,
                Err(CliError::NoStation {
                    favorites_skipped: false,
                    ..
                })
            ),
            "{result:?}"
        );
    }

    /// CLI-8: favorites that were read are used, without a note.
    #[test]
    fn readable_config() {
        let (target, stderr) = among("work", Ok(favorites()));
        let target = target.unwrap();
        assert_eq!(target.lines, ["L"]);
        assert_eq!(target.notes, Vec::<String>::new());
        assert_eq!(stderr, "");
    }

    /// CFG-2: a favorite with lines that aren't subway lines is used after a note on
    /// stderr, which the target keeps, without "Note:"; with `-l`, its lines aren't
    /// used, so there's no note.
    #[test]
    fn favorite_with_unknown_lines() {
        let home = Favorite {
            station: "L08".to_owned(),
            lines: vec!["L".to_owned(), "ZZ".to_owned()],
            ..Favorite::default()
        };
        let favorites = || Ok(Favorites::from([("home".to_owned(), home.clone())]));
        let (target, stderr) = among("home", favorites());
        let target = target.unwrap();
        assert_eq!(target.lines, ["L"]);
        let message = "Favorite \"home\" names ZZ, which isn't a subway line; it's left out. \
                       Fix the favorite in the config file (subway fav list shows where), or \
                       save it again with subway fav add.";
        assert_eq!(target.notes, [message]);
        assert_eq!(stderr.replace('\n', " "), format!("Note: {message} "));

        let mut stderr = Vec::new();
        let mut sink = Sink::new(&mut stderr, ColorMode::Off, 80);
        let given = filters(&["4"], None);
        let target = target_among("home", &given, favorites(), &mut sink).unwrap();
        drop(sink);
        assert_eq!(target.notes, Vec::<String>::new());
        assert_eq!(stderr, b"");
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
