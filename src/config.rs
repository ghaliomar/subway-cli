//! The config file, which holds the user's favorite stations.
//!
//! # Location
//!
//! On macOS and Linux the file is `$XDG_CONFIG_HOME/subway/config.toml`, or
//! `~/.config/subway/config.toml` when `XDG_CONFIG_HOME` isn't set. That includes
//! macOS, where many tools use `~/Library/Application Support` instead: the Python
//! version of this tool used `~/.config`, and existing config files must keep working.
//! On Windows the file is `%APPDATA%\subway\config.toml`.
//!
//! [`config_path`] reads the environment; the rules themselves are pure functions of
//! the environment's values, so tests never depend on the real environment.
//!
//! # Favorites
//!
//! A favorite is a short name for a station, optionally limited to some lines and one
//! direction: `subway home` instead of `subway bedford av -l L -d up`. The file is
//! TOML, with one table per favorite:
//!
//! ```toml
//! [favorites."home"]
//! station = "L08"        # a stop ID or a station query, resolved when used
//! name = "Bedford Av"    # for people reading the file; not used for lookup
//! lines = ["L"]          # optional: only these lines
//! direction = "N"        # optional: N/up or S/down; both when missing
//! ```
//!
//! People edit the file by hand, so reading it is forgiving: names are lowercased, a
//! favorite without a `station` is skipped, an unknown direction means both, and other
//! values of the wrong type are ignored. Only a file that isn't TOML at all is an error
//! ([`ConfigError::Malformed`]), and it says where the problem is.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::direction::{self, Direction};

/// The config directory's name, inside the user's config directory.
const APP_DIR: &str = "subway";

/// The config file's name.
const FILE_NAME: &str = "config.toml";

/// Something went wrong finding, reading or writing the config file.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The environment doesn't say where the user's config directory is.
    #[error("can't find a config directory: set {variables}")]
    NoLocation {
        /// The environment variables that could say where it is, for the message.
        variables: &'static str,
    },

    /// The file exists but couldn't be read, for example for lack of permission.
    #[error("couldn't read {path}: {source}")]
    Read {
        /// The config file.
        path: PathBuf,
        /// What went wrong.
        source: std::io::Error,
    },

    /// The file or its directory couldn't be written.
    #[error("couldn't write {path}: {source}")]
    Write {
        /// The config file.
        path: PathBuf,
        /// What went wrong.
        source: std::io::Error,
    },

    /// The file isn't valid TOML, or isn't valid UTF-8 (CFG-3).
    #[error("{path} isn't valid TOML{}: {message}", at_position(*.position))]
    Malformed {
        /// The config file.
        path: PathBuf,
        /// Line and column of the problem, both counted from 1, with columns counted in
        /// characters. `None` if the parser didn't say.
        position: Option<(usize, usize)>,
        /// What's wrong, as the TOML parser put it.
        message: String,
    },
}

/// " at line L, column C", or nothing if the position isn't known.
fn at_position(position: Option<(usize, usize)>) -> String {
    position.map_or_else(String::new, |(line, column)| {
        format!(" at line {line}, column {column}")
    })
}

/// A saved station, with the lines and direction to show there (CFG-2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Favorite {
    /// A stop ID or a station query. The command line saves the first stop ID of the
    /// station; people editing the file may write a name.
    pub station: String,
    /// The station's name, for people reading the file. Empty if not given.
    pub name: String,
    /// Only show these routes, uppercased. Empty means all.
    pub lines: Vec<String>,
    /// Only show this direction. `None` means both.
    pub direction: Option<Direction>,
}

/// Favorites by name. Names are lowercase, and a `BTreeMap` keeps them sorted, which is
/// the order they're listed and written in.
pub type Favorites = BTreeMap<String, Favorite>;

/// Names a favorite can't have, because `subway <name>` runs a command instead (CFG-4).
pub const RESERVED_NAMES: [&str; 6] = ["show", "alerts", "search", "fav", "help", "completions"];

/// Whether `name` is [reserved](RESERVED_NAMES), in any case (CFG-4).
///
/// ```
/// use subway::config::is_reserved;
///
/// assert!(is_reserved("Alerts"));
/// assert!(!is_reserved("home"));
/// ```
#[must_use]
pub fn is_reserved(name: &str) -> bool {
    RESERVED_NAMES.contains(&name.to_lowercase().as_str())
}

/// Reads the favorites in the config file at `path` (CFG-2, CFG-3).
///
/// A missing file means no favorites yet.
///
/// # Errors
///
/// [`ConfigError::Read`] if the file can't be read, and [`ConfigError::Malformed`] if
/// it isn't valid TOML.
pub fn load_favorites(path: &Path) -> Result<Favorites, ConfigError> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Favorites::new());
        }
        Err(source) => {
            return Err(ConfigError::Read {
                path: path.to_owned(),
                source,
            });
        }
    };
    let text = String::from_utf8(bytes).map_err(|error| {
        let valid = &error.as_bytes()[..error.utf8_error().valid_up_to()];
        let valid = std::str::from_utf8(valid).unwrap_or_default();
        ConfigError::Malformed {
            path: path.to_owned(),
            position: Some(line_and_column(valid, valid.len())),
            message: "invalid UTF-8".to_owned(),
        }
    })?;
    parse_favorites(&text).map_err(|error| ConfigError::Malformed {
        path: path.to_owned(),
        position: error.span().map(|span| line_and_column(&text, span.start)),
        message: error.message().to_owned(),
    })
}

/// Reads favorites from the text of a config file. See the [module docs](self) for
/// what's accepted.
fn parse_favorites(text: &str) -> Result<Favorites, toml::de::Error> {
    let document: toml::Table = text.parse()?;
    let mut favorites = Favorites::new();
    let Some(toml::Value::Table(entries)) = document.get("favorites") else {
        return Ok(favorites);
    };
    // The TOML table iterates in sorted order, so if two names differ only in case,
    // the one that sorts last wins; that's usually the all-lowercase one.
    for (key, entry) in entries {
        let toml::Value::Table(entry) = entry else {
            continue;
        };
        let Some(toml::Value::String(station)) = entry.get("station") else {
            continue;
        };
        let lines = match entry.get("lines") {
            Some(toml::Value::Array(items)) => items.iter().filter_map(text_of).collect(),
            Some(value) => text_of(value).into_iter().collect(),
            None => Vec::new(),
        };
        let direction = match entry.get("direction") {
            // A typo shouldn't lose the favorite: show both directions instead.
            Some(toml::Value::String(word)) => direction::parse(word).unwrap_or(None),
            _ => None,
        };
        let favorite = Favorite {
            station: station.clone(),
            name: entry.get("name").and_then(text_of).unwrap_or_default(),
            lines: lines.iter().map(|line| line.to_uppercase()).collect(),
            direction,
        };
        favorites.insert(key.to_lowercase(), favorite);
    }
    Ok(favorites)
}

/// The comment at the top of a written config file (CFG-5).
const HEADER: &str = "# subway favorites — edit freely, or use `subway fav add/rm`.";

/// Writes `favorites` to the config file at `path`, creating its directory if needed
/// (CFG-5).
///
/// The whole file is rewritten, so comments added by hand are lost, as in the Python
/// version. The file is written in place rather than replaced, so a config file that
/// is a symbolic link, as in many dotfile setups, stays one.
///
/// # Errors
///
/// [`ConfigError::Write`] if the directory or the file can't be written.
pub fn save_favorites(path: &Path, favorites: &Favorites) -> Result<(), ConfigError> {
    let write_error = |source| ConfigError::Write {
        path: path.to_owned(),
        source,
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(write_error)?;
    }
    std::fs::write(path, favorites_to_toml(favorites)).map_err(write_error)
}

/// The text of a config file holding `favorites` (CFG-5).
///
/// The layout is the Python version's, byte for byte: a header comment and a blank
/// line, then a table per favorite, sorted by name, with fields in the order station,
/// name, lines, direction, leaving out empty ones, and a blank line after each.
///
/// ```
/// use subway::config::{favorites_to_toml, Favorite, Favorites};
///
/// let work = Favorite { station: "635".into(), ..Favorite::default() };
/// let favorites = Favorites::from([("work".to_owned(), work)]);
/// assert_eq!(
///     favorites_to_toml(&favorites),
///     "# subway favorites — edit freely, or use `subway fav add/rm`.\n\n\
///      [favorites.\"work\"]\nstation = \"635\"\n",
/// );
/// ```
#[must_use]
pub fn favorites_to_toml(favorites: &Favorites) -> String {
    let mut lines = vec![HEADER.to_owned(), String::new()];
    for (key, favorite) in favorites {
        lines.push(format!("[favorites.{}]", toml_string(key)));
        lines.push(format!("station = {}", toml_string(&favorite.station)));
        if !favorite.name.is_empty() {
            lines.push(format!("name = {}", toml_string(&favorite.name)));
        }
        if !favorite.lines.is_empty() {
            let items: Vec<String> = favorite.lines.iter().map(|l| toml_string(l)).collect();
            lines.push(format!("lines = [{}]", items.join(", ")));
        }
        if let Some(direction) = favorite.direction {
            lines.push(format!("direction = {}", toml_string(direction.letter())));
        }
        lines.push(String::new());
    }
    lines.join("\n")
}

/// `text` as a TOML basic string, in double quotes.
///
/// Escapes are those of the Python version, which used JSON's: `\"`, `\\`, `\b`, `\f`,
/// `\n`, `\r`, `\t`, and `\uXXXX` with lowercase hex for other control characters and
/// for everything outside ASCII, so the file stays plain ASCII. JSON writes characters
/// beyond `U+FFFF`, such as emoji, as two surrogate escapes, which TOML forbids; they
/// are written as TOML's `\UXXXXXXXX` instead.
fn toml_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ' '..='~' => out.push(c),
            c => {
                let code = u32::from(c);
                if code <= 0xFFFF {
                    write!(out, "\\u{code:04x}")
                } else {
                    write!(out, "\\U{code:08x}")
                }
                .expect("writing to a String can't fail");
            }
        }
    }
    out.push('"');
    out
}

/// A TOML value as text, if it's a string or an integer.
///
/// Integers are accepted because people write `lines = [7]` for the 7 train; the
/// Python version accepted them too. Other types are ignored.
fn text_of(value: &toml::Value) -> Option<String> {
    match value {
        toml::Value::String(text) => Some(text.clone()),
        toml::Value::Integer(number) => Some(number.to_string()),
        _ => None,
    }
}

/// The line and column of a byte offset in `text`, both counted from 1. Columns count
/// characters, as editors and the Python version do.
fn line_and_column(text: &str, offset: usize) -> (usize, usize) {
    let before = text.get(..offset).unwrap_or(text);
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
    (line, column)
}

/// Where the config file is, from the current environment (CFG-1).
///
/// # Errors
///
/// [`ConfigError::NoLocation`] if the environment has no config or home directory,
/// which only happens in unusual setups such as some service accounts.
pub fn config_path() -> Result<PathBuf, ConfigError> {
    #[cfg(not(windows))]
    let (path, variables) = (
        unix_config_path(std::env::var_os("XDG_CONFIG_HOME"), std::env::home_dir()),
        "XDG_CONFIG_HOME or HOME",
    );
    #[cfg(windows)]
    let (path, variables) = (windows_config_path(std::env::var_os("APPDATA")), "APPDATA");
    path.ok_or(ConfigError::NoLocation { variables })
}

/// The config file's path on macOS and Linux, given `$XDG_CONFIG_HOME` and the home
/// directory (CFG-1).
///
/// An empty `XDG_CONFIG_HOME` counts as unset. A relative one is used as it is, as the
/// Python version did. `None` if neither directory is known.
#[cfg(any(not(windows), test))]
fn unix_config_path(xdg_config_home: Option<OsString>, home: Option<PathBuf>) -> Option<PathBuf> {
    let base = match xdg_config_home {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => home
            .filter(|home| !home.as_os_str().is_empty())?
            .join(".config"),
    };
    Some(base.join(APP_DIR).join(FILE_NAME))
}

/// The config file's path on Windows, given `%APPDATA%` (CFG-1). `None` if it's unset
/// or empty.
#[cfg(any(windows, test))]
fn windows_config_path(appdata: Option<OsString>) -> Option<PathBuf> {
    let appdata = appdata.filter(|dir| !dir.is_empty())?;
    Some(PathBuf::from(appdata).join(APP_DIR).join(FILE_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes `text` to a config file in a new temporary directory and loads it. The
    /// directory is returned too, so it lives as long as the caller needs the path.
    fn load_text(text: impl AsRef<[u8]>) -> (tempfile::TempDir, Result<Favorites, ConfigError>) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, text).unwrap();
        let result = load_favorites(&path);
        (dir, result)
    }

    /// Loads `text`, which must be valid.
    fn load_ok(text: &str) -> Favorites {
        load_text(text).1.unwrap()
    }

    /// A favorite with only a station.
    fn at(station: &str) -> Favorite {
        Favorite {
            station: station.to_owned(),
            ..Favorite::default()
        }
    }

    /// CFG-2: a missing file means no favorites. Ported from `test_missing_file`.
    #[test]
    fn missing_file() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            load_favorites(&dir.path().join("nope.toml")).unwrap(),
            Favorites::new()
        );
    }

    /// CFG-2: names are lowercased, lines uppercased, and missing keys take their
    /// defaults. Ported from `test_hand_edited_file`.
    #[test]
    fn hand_edited_file() {
        let favorites =
            load_ok("[favorites.Gym]\nstation = \"court sq\"\nlines = [\"g\", \"7\"]\n");
        let expected = Favorite {
            lines: vec!["G".to_owned(), "7".to_owned()],
            ..at("court sq")
        };
        assert_eq!(favorites, Favorites::from([("gym".to_owned(), expected)]));
    }

    /// CFG-2, CLI-6: directions use the command line's words, and an unknown one means
    /// both rather than losing the favorite. Ported from `test_hand_edited_direction`.
    #[test]
    fn hand_edited_direction() {
        let favorites = load_ok(
            "[favorites.a]\nstation = \"L08\"\ndirection = \"downtown\"\n\
             [favorites.b]\nstation = \"L08\"\ndirection = \"sideways\"\n",
        );
        assert_eq!(favorites["a"].direction, Some(Direction::South));
        assert_eq!(favorites["b"].direction, None);
    }

    /// CFG-2: every field, as the command line writes them.
    #[test]
    fn all_fields() {
        let favorites = load_ok(
            "[favorites.\"home\"]\nstation = \"L08\"\nname = \"Bedford Av\"\n\
             lines = [\"L\"]\ndirection = \"N\"\n",
        );
        let expected = Favorite {
            station: "L08".to_owned(),
            name: "Bedford Av".to_owned(),
            lines: vec!["L".to_owned()],
            direction: Some(Direction::North),
        };
        assert_eq!(favorites, Favorites::from([("home".to_owned(), expected)]));
    }

    /// CFG-2: a file with no favorites, or an empty one, has none.
    #[test]
    fn no_favorites() {
        assert_eq!(load_ok(""), Favorites::new());
        assert_eq!(
            load_ok("# nothing yet\n[other]\nkey = 1\n"),
            Favorites::new()
        );
        assert_eq!(load_ok("[favorites]\n"), Favorites::new());
    }

    /// CFG-2: entries that aren't tables, or have no string station, are skipped
    /// without losing the others.
    #[test]
    fn entries_without_station_are_skipped() {
        let favorites = load_ok(
            "[favorites]\na = 3\nb = { station = 4 }\nc = { name = \"x\" }\n\
             d = { station = \"ok\", direction = \" UP \" }\n",
        );
        let expected = Favorite {
            direction: Some(Direction::North),
            ..at("ok")
        };
        assert_eq!(favorites, Favorites::from([("d".to_owned(), expected)]));
    }

    /// CFG-2: values of the wrong type are ignored, except integers, which are read as
    /// text the way the Python version read them.
    #[test]
    fn wrong_types() {
        let favorites = load_ok(
            "[favorites.a]\nstation = \"x\"\nname = 5\nlines = [7, \"q\", true, 1.5]\n\
             direction = 1\n\
             [favorites.b]\nstation = \"x\"\nname = true\nlines = { a = 1 }\n",
        );
        let a = Favorite {
            name: "5".to_owned(),
            lines: vec!["7".to_owned(), "Q".to_owned()],
            ..at("x")
        };
        assert_eq!(favorites["a"], a);
        assert_eq!(favorites["b"], at("x"));
    }

    /// CFG-2: a single line not in a list is a list of one.
    #[test]
    fn single_line() {
        assert_eq!(
            load_ok("[favorites.a]\nstation = \"x\"\nlines = \"sir\"\n")["a"].lines,
            ["SIR"]
        );
        assert_eq!(
            load_ok("[favorites.a]\nstation = \"x\"\nlines = 7\n")["a"].lines,
            ["7"]
        );
    }

    /// CFG-2: `favorites` that isn't a table means no favorites.
    #[test]
    fn favorites_not_a_table() {
        assert_eq!(load_ok("favorites = 3\n"), Favorites::new());
        assert_eq!(load_ok("favorites = [\"a\"]\n"), Favorites::new());
    }

    /// CFG-2: if two names differ only in case, the all-lowercase one wins, whatever
    /// the order in the file.
    #[test]
    fn names_differing_in_case() {
        for text in [
            "[favorites.Home]\nstation = \"a\"\n[favorites.home]\nstation = \"b\"\n",
            "[favorites.home]\nstation = \"b\"\n[favorites.Home]\nstation = \"a\"\n",
        ] {
            assert_eq!(
                load_ok(text),
                Favorites::from([("home".to_owned(), at("b"))])
            );
        }
    }

    /// CFG-3: malformed TOML is an error naming the file and the position, which is the
    /// same position the Python version's parser reports.
    #[test]
    fn malformed_toml() {
        let (dir, result) = load_text("[favorites.a\nstation = 1\n");
        let Err(ConfigError::Malformed {
            path,
            position,
            message,
        }) = result
        else {
            panic!("expected a malformed-file error, got {result:?}");
        };
        assert_eq!(path, dir.path().join("config.toml"));
        assert_eq!(position, Some((1, 13)));
        assert_ne!(message, "");
    }

    /// CFG-3: the position is found on later lines too, and duplicate keys are errors.
    #[test]
    fn malformed_position_on_later_line() {
        let (_dir, result) = load_text("[favorites.a]\nstation = \"x\"\nstation = \"y\"\n");
        assert!(
            matches!(
                result,
                Err(ConfigError::Malformed {
                    position: Some((3, 1)),
                    ..
                })
            ),
            "{result:?}"
        );
    }

    /// CFG-3: the message names the file, the position and the problem.
    #[test]
    fn malformed_message() {
        let error = ConfigError::Malformed {
            path: PathBuf::from("config.toml"),
            position: Some((1, 13)),
            message: "unclosed table, expected `]`".to_owned(),
        };
        assert_eq!(
            error.to_string(),
            "config.toml isn't valid TOML at line 1, column 13: unclosed table, expected `]`"
        );
        let error = ConfigError::Malformed {
            path: PathBuf::from("config.toml"),
            position: None,
            message: "unclosed table, expected `]`".to_owned(),
        };
        assert_eq!(
            error.to_string(),
            "config.toml isn't valid TOML: unclosed table, expected `]`"
        );
    }

    /// CFG-3: bytes that aren't UTF-8 are reported like a TOML error, with the
    /// position of the first bad byte. Columns count characters, not bytes.
    #[test]
    fn invalid_utf8() {
        let (_dir, result) = load_text(b"[favorites.a]\nname = \"caf\xc3\xa9 \xff\"\n");
        let Err(ConfigError::Malformed {
            position, message, ..
        }) = result
        else {
            panic!("expected a malformed-file error, got {result:?}");
        };
        assert_eq!(position, Some((2, 14)));
        assert_eq!(message, "invalid UTF-8");
    }

    /// A file that exists but can't be read is an error, not "no favorites".
    #[test]
    fn unreadable_file() {
        let dir = tempfile::tempdir().unwrap();
        let result = load_favorites(dir.path());
        assert!(
            matches!(result, Err(ConfigError::Read { .. })),
            "{result:?}"
        );
    }

    /// CFG-4: every subcommand name is reserved, in any case, and nothing else is.
    #[test]
    fn reserved_names() {
        for name in [
            "show",
            "alerts",
            "search",
            "fav",
            "help",
            "completions",
            "FAV",
            "Help",
        ] {
            assert!(is_reserved(name), "{name:?}");
        }
        for name in ["home", "work", "favs", "show me", "", "completion"] {
            assert!(!is_reserved(name), "{name:?}");
        }
    }

    /// The test favorites of the Python `test_round_trip`.
    fn python_round_trip_favorites() -> Favorites {
        Favorites::from([
            (
                "home".to_owned(),
                Favorite {
                    station: "L08".to_owned(),
                    name: "Bedford Av".to_owned(),
                    lines: vec!["L".to_owned()],
                    direction: Some(Direction::North),
                },
            ),
            (
                "work".to_owned(),
                Favorite {
                    name: "14 St-Union Sq".to_owned(),
                    ..at("635")
                },
            ),
            (
                "odd \"name\"".to_owned(),
                Favorite {
                    name: "Quote \"test\"".to_owned(),
                    lines: vec!["N".to_owned(), "Q".to_owned()],
                    ..at("R20")
                },
            ),
        ])
    }

    /// CFG-2, CFG-5: favorites written and read back are the same, quotes included.
    /// Ported from `test_round_trip`.
    #[test]
    fn round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let favorites = python_round_trip_favorites();
        save_favorites(&path, &favorites).unwrap();
        assert_eq!(load_favorites(&path).unwrap(), favorites);
    }

    /// CFG-5: the exact layout, as the Python version writes it.
    #[test]
    fn written_text() {
        assert_eq!(
            favorites_to_toml(&python_round_trip_favorites()),
            "# subway favorites — edit freely, or use `subway fav add/rm`.\n\
             \n\
             [favorites.\"home\"]\n\
             station = \"L08\"\n\
             name = \"Bedford Av\"\n\
             lines = [\"L\"]\n\
             direction = \"N\"\n\
             \n\
             [favorites.\"odd \\\"name\\\"\"]\n\
             station = \"R20\"\n\
             name = \"Quote \\\"test\\\"\"\n\
             lines = [\"N\", \"Q\"]\n\
             \n\
             [favorites.\"work\"]\n\
             station = \"635\"\n\
             name = \"14 St-Union Sq\"\n"
        );
    }

    /// CFG-5: with no favorites, the file is just the header.
    #[test]
    fn written_text_without_favorites() {
        assert_eq!(
            favorites_to_toml(&Favorites::new()),
            "# subway favorites — edit freely, or use `subway fav add/rm`.\n"
        );
    }

    /// CFG-5: strings are escaped like the Python version's JSON escapes, except that
    /// characters beyond U+FFFF use TOML's 8-digit escape.
    #[test]
    fn string_escapes() {
        assert_eq!(toml_string("plain ~"), r#""plain ~""#);
        assert_eq!(toml_string(r#"a "b" \c"#), r#""a \"b\" \\c""#);
        assert_eq!(toml_string("\u{8}\u{c}\n\r\t"), r#""\b\f\n\r\t""#);
        assert_eq!(
            toml_string("\u{0}\u{1}\u{1f}\u{7f}"),
            r#""\u0000\u0001\u001f\u007f""#
        );
        assert_eq!(toml_string("Café — 東"), r#""Caf\u00e9 \u2014 \u6771""#);
        assert_eq!(toml_string("🚇"), r#""\U0001f687""#);
    }

    /// CFG-2, CFG-5: any string survives writing and reading back.
    #[test]
    fn escapes_round_trip() {
        let awkward = "q\"b\\ \u{0}\u{1}\u{7f}\u{8}\u{c}\n\r\t é — 東 🚇 \u{10ffff}";
        let favorites = Favorites::from([(
            awkward.to_lowercase(),
            Favorite {
                name: awkward.to_owned(),
                lines: vec![awkward.to_uppercase()],
                ..at(awkward)
            },
        )]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        save_favorites(&path, &favorites).unwrap();
        assert_eq!(load_favorites(&path).unwrap(), favorites);
    }

    /// CFG-5: missing directories are created.
    #[test]
    fn creates_directories() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a").join("subway").join("config.toml");
        let favorites = Favorites::from([("home".to_owned(), at("L08"))]);
        save_favorites(&path, &favorites).unwrap();
        assert_eq!(load_favorites(&path).unwrap(), favorites);
    }

    /// CFG-5: rewriting replaces the whole file, hand-written comments included.
    #[test]
    fn rewrite_replaces_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "# mine\n[favorites.old]\nstation = \"A32\"\n").unwrap();
        let favorites = Favorites::from([("new".to_owned(), at("L08"))]);
        save_favorites(&path, &favorites).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            favorites_to_toml(&favorites)
        );
    }

    /// A file that can't be written is an error naming it.
    #[test]
    fn unwritable_file() {
        let dir = tempfile::tempdir().unwrap();
        let result = save_favorites(dir.path(), &Favorites::new());
        let Err(ConfigError::Write { path, .. }) = result else {
            panic!("expected a write error, got {result:?}");
        };
        assert_eq!(path, dir.path());
    }

    /// Positions count lines and characters from 1.
    #[test]
    fn positions() {
        assert_eq!(line_and_column("", 0), (1, 1));
        assert_eq!(line_and_column("ab\ncd", 4), (2, 2));
        assert_eq!(line_and_column("é\nxé!", 6), (2, 3));
    }

    /// `dir/subway/config.toml`, joined the way the platform joins paths.
    fn in_dir(dir: &str) -> PathBuf {
        PathBuf::from(dir).join("subway").join("config.toml")
    }

    /// CFG-1: `XDG_CONFIG_HOME` wins over the home directory.
    #[test]
    fn unix_xdg_config_home() {
        let path = unix_config_path(Some("/xdg".into()), Some("/home/me".into()));
        assert_eq!(path, Some(in_dir("/xdg")));
    }

    /// CFG-1: without `XDG_CONFIG_HOME`, or with an empty one, the file is under
    /// `~/.config`.
    #[test]
    fn unix_home_config() {
        let expected = Some(in_dir("/home/me/.config"));
        assert_eq!(unix_config_path(None, Some("/home/me".into())), expected);
        assert_eq!(
            unix_config_path(Some("".into()), Some("/home/me".into())),
            expected
        );
    }

    /// CFG-1: a relative `XDG_CONFIG_HOME` is used as it is, like the Python version.
    #[test]
    fn unix_relative_xdg_config_home() {
        assert_eq!(
            unix_config_path(Some("cfg".into()), None),
            Some(in_dir("cfg"))
        );
    }

    /// CFG-1: no usable directory at all means no path.
    #[test]
    fn unix_no_directory() {
        assert_eq!(unix_config_path(None, None), None);
        assert_eq!(unix_config_path(Some("".into()), Some("".into())), None);
    }

    /// CFG-1: on Windows the file is under `%APPDATA%`.
    #[test]
    fn windows_appdata() {
        let appdata = r"C:\Users\me\AppData\Roaming";
        assert_eq!(
            windows_config_path(Some(appdata.into())),
            Some(in_dir(appdata))
        );
        assert_eq!(windows_config_path(Some("".into())), None);
        assert_eq!(windows_config_path(None), None);
    }

    /// CFG-1: the Windows path, spelled out with backslashes. Runs only on Windows,
    /// where paths are joined with them.
    #[cfg(windows)]
    #[test]
    fn windows_path_text() {
        let path = windows_config_path(Some(r"C:\Users\me\AppData\Roaming".into())).unwrap();
        assert_eq!(
            path.to_str(),
            Some(r"C:\Users\me\AppData\Roaming\subway\config.toml")
        );
    }

    /// CFG-1: the macOS and Linux path, spelled out. Not `~/Library` on macOS.
    #[cfg(not(windows))]
    #[test]
    fn unix_path_text() {
        let path = unix_config_path(None, Some("/Users/me".into())).unwrap();
        assert_eq!(path.to_str(), Some("/Users/me/.config/subway/config.toml"));
    }

    /// The message for a missing config directory names what to set.
    #[test]
    fn no_location_message() {
        let error = ConfigError::NoLocation {
            variables: "XDG_CONFIG_HOME or HOME",
        };
        assert_eq!(
            error.to_string(),
            "can't find a config directory: set XDG_CONFIG_HOME or HOME"
        );
    }

    /// CFG-1: the real environment gives a path in a `subway` directory. This only
    /// reads environment variables; it doesn't touch the file.
    #[test]
    fn config_path_from_environment() {
        let path = config_path().unwrap();
        assert!(path.ends_with("subway/config.toml"), "{}", path.display());
        assert!(path.is_absolute(), "{}", path.display());
    }
}
