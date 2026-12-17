//! The config file, which holds the user's favorite stations.
//!
//! # Location
//!
//! On macOS and Linux the file is `$XDG_CONFIG_HOME/subway/config.toml`, or
//! `~/.config/subway/config.toml` when `XDG_CONFIG_HOME` isn't set. That includes
//! macOS, where many tools use `~/Library/Application Support` instead: `subway` has
//! kept the file in `~/.config` since 0.1.0, and existing config files must keep
//! working.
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
//! favorite without a `station` is skipped, an unknown direction means both, a line
//! that doesn't exist is left out with a warning where the favorite is used
//! ([`Favorite::known_lines`]), and other values of the wrong type are ignored. Only a
//! file that isn't TOML at all is an error ([`ConfigError::Malformed`]), and it says
//! where the problem is.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::fs::{File, Permissions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use crate::arrivals::{is_line, line_names};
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

    /// The lock file that keeps two changes from overlapping couldn't be created or
    /// locked ([`lock`]).
    #[error("couldn't lock {path}: {source}")]
    Lock {
        /// The lock file.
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
    /// Only show these lines, as [`line_name`](crate::arrivals::line_name) gives them,
    /// without repeats: `F` for every F, `FX` for the F express only. Empty means all.
    /// The file may name lines that don't exist ([`Favorite::unknown_lines`]): edited
    /// by hand, or saved by 0.1.0, which didn't check `-l`.
    pub lines: Vec<String>,
    /// Only show this direction. `None` means both.
    pub direction: Option<Direction>,
}

impl Favorite {
    /// The favorite's lines that are subway lines ([`is_line`]), the ones it shows
    /// (CFG-2). A typo shouldn't lose the favorite, so the others are left out, with a
    /// warning where the favorite is used; if none is left, it shows all lines.
    #[must_use]
    pub fn known_lines(&self) -> Vec<String> {
        self.lines.iter().filter(|l| is_line(l)).cloned().collect()
    }

    /// The favorite's lines that aren't subway lines ([`is_line`]), such as a typo in
    /// a hand-edited file, for the warning (CFG-2).
    #[must_use]
    pub fn unknown_lines(&self) -> Vec<String> {
        self.lines.iter().filter(|l| !is_line(l)).cloned().collect()
    }
}

/// Favorites by name. Names are lowercase, and a `BTreeMap` keeps them sorted, which is
/// the order they're listed and written in.
pub type Favorites = BTreeMap<String, Favorite>;

/// What the config file holds ([`load_config`]), and what [`save_config`] writes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config {
    /// The favorites.
    pub favorites: Favorites,
}

impl From<Favorites> for Config {
    /// A config file holding only `favorites`.
    fn from(favorites: Favorites) -> Self {
        Config { favorites }
    }
}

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

/// Reads the config file at `path` (CFG-2, CFG-3).
///
/// A missing file means no favorites yet.
///
/// # Errors
///
/// [`ConfigError::Read`] if the file can't be read, and [`ConfigError::Malformed`] if
/// it isn't valid TOML.
pub fn load_config(path: &Path) -> Result<Config, ConfigError> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Config::default());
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
    let favorites = parse_favorites(&text).map_err(|error| ConfigError::Malformed {
        path: path.to_owned(),
        position: error.span().map(|span| line_and_column(&text, span.start)),
        message: error.message().to_owned(),
    })?;
    Ok(Config { favorites })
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
            lines: line_names(lines.iter().map(String::as_str)),
            direction,
        };
        favorites.insert(key.to_lowercase(), favorite);
    }
    Ok(favorites)
}

/// An exclusive lock on the config file at a path, from [`lock`]. It's released when
/// dropped.
#[derive(Debug)]
#[must_use = "the lock is released as soon as it's dropped"]
pub struct ConfigLock {
    /// The open lock file, which holds the lock until it's closed.
    _file: File,
}

/// Takes an exclusive lock on the config file at `path`, waiting for any other
/// process that holds it, so that changes made by reading the favorites and writing
/// them back can't overlap (CFG-5). Without it, two `subway fav add` run at the same
/// time could each read the file before the other wrote it, and one favorite would be
/// lost. Hold the lock from reading the file until it's saved.
///
/// The lock is taken on a file of its own next to the config file, `config.toml.lock`,
/// since the config file itself is replaced on every save. The lock file is created if
/// needed, with the directory, and left in place afterwards: removing it could let two
/// processes lock different files. Only writers lock; readers don't need to, since a
/// save replaces the file all at once. Where the system can't lock files at all, the
/// change goes ahead unlocked, as before locking was added.
///
/// # Errors
///
/// [`ConfigError::Lock`] if the lock file can't be created or locked.
pub fn lock(path: &Path) -> Result<ConfigLock, ConfigError> {
    let name = path.file_name().unwrap_or(OsStr::new(FILE_NAME)).display();
    let lock_path = path.with_file_name(format!("{name}.lock"));
    let lock_error = |source| ConfigError::Lock {
        path: lock_path.clone(),
        source,
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(lock_error)?;
    }
    let file = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(lock_error)?;
    match file.lock() {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::Unsupported => {}
        Err(error) => return Err(lock_error(error)),
    }
    Ok(ConfigLock { _file: file })
}

/// The comment at the top of a written config file (CFG-5).
const HEADER: &str = "# subway favorites — edit freely, or use `subway fav add/rm`.";

/// Writes `config` to the config file at `path`, creating its directory if needed
/// (CFG-5).
///
/// The whole file is rewritten from `config` alone ([`config_to_toml`]), so comments
/// added by hand are lost. The new file is written next to the old one and
/// replaces it only once it's complete, so a write that fails partway, on a full disk
/// say, leaves the old file as it was rather than a truncated one that every command
/// would then fail to read. A config file that's a symbolic link, as in many dotfile
/// setups, stays one: the file it points to is replaced. The new file keeps the old
/// one's permissions.
///
/// # Errors
///
/// [`ConfigError::Write`] if the directory or the file can't be written, including
/// when the file is read-only.
pub fn save_config(path: &Path, config: &Config) -> Result<(), ConfigError> {
    let text = config_to_toml(config);
    write_atomically(path, |file| file.write_all(text.as_bytes())).map_err(|source| {
        ConfigError::Write {
            path: path.to_owned(),
            source,
        }
    })
}

/// Writes the file at `path` with `write`, replacing it all at once: the new contents
/// go to a temporary file in the same directory, which is flushed to disk and then
/// renamed over the old file. Either the old file or the whole new one is there, even
/// if writing fails or the process is killed partway.
///
/// - If `path` is a symbolic link, as in many dotfile setups, the file it points to is
///   replaced, so the link stays a link. The temporary file goes next to that file,
///   since a rename can't cross file systems.
/// - The new file gets the old one's permissions, so a config made private stays
///   private. A new file gets the usual permissions for a new file (`0666` less the
///   umask on Unix).
/// - A read-only file isn't replaced, though the rename would allow it: writing to it
///   failed before files were replaced, and read-only says not to change it.
/// - The temporary file is removed if anything fails.
///
/// # Errors
///
/// Any error creating the directory, writing, flushing or renaming, and
/// [`PermissionDenied`](io::ErrorKind::PermissionDenied) for a read-only file.
fn write_atomically(
    path: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let target = match std::fs::canonicalize(path) {
        Ok(target) => target,
        Err(error) if error.kind() == io::ErrorKind::NotFound => path.to_owned(),
        Err(error) => return Err(error),
    };
    let permissions = match std::fs::metadata(&target) {
        Ok(metadata) => Some(metadata.permissions()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    if permissions.as_ref().is_some_and(Permissions::readonly) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the file is read-only",
        ));
    }
    let (temp_path, mut file) = create_temp_file(&target)?;
    let written = (|| {
        write(&mut file)?;
        if let Some(permissions) = permissions {
            file.set_permissions(permissions)?;
        }
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp_path, &target)
    })();
    if written.is_err() {
        // The error being returned matters more than a leftover temporary file.
        let _ = std::fs::remove_file(&temp_path);
    }
    written?;
    sync_parent(&target);
    Ok(())
}

/// Creates a new, empty temporary file next to `target`, named after it and this
/// process (`.config.toml.1234.0.tmp`) so it's easy to place if it's ever left
/// behind. Returns its path and the file, open for writing.
///
/// # Errors
///
/// Any error creating the file.
fn create_temp_file(target: &Path) -> io::Result<(PathBuf, File)> {
    /// Tells apart the temporary files of one process.
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let name = target
        .file_name()
        .unwrap_or(OsStr::new(FILE_NAME))
        .display();
    let process = std::process::id();
    loop {
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        let temp_path = target.with_file_name(format!(".{name}.{process}.{count}.tmp"));
        match File::options()
            .write(true)
            .create_new(true)
            .open(&temp_path)
        {
            Ok(file) => return Ok((temp_path, file)),
            // Left behind by an earlier process with the same ID: try the next name.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
}

/// Flushes the directory holding `path` to disk, so the rename that replaced the file
/// is saved too. Unix only, and on a best-effort basis: the file is complete either
/// way, and failing here would report an error after the change was made.
fn sync_parent(path: &Path) {
    #[cfg(unix)]
    if let Some(dir) = path.parent()
        && let Ok(dir) = File::open(dir)
    {
        let _ = dir.sync_all();
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// The text of the config file for `config` (CFG-5).
///
/// The layout is fixed, so the same favorites always give the same text: a header
/// comment and a blank line, then a table per favorite, sorted by name, with fields in
/// the order station, name, lines, direction, leaving out empty ones, and a blank line
/// after each.
///
/// ```
/// use subway::config::{config_to_toml, Config, Favorite, Favorites};
///
/// let work = Favorite { station: "635".into(), ..Favorite::default() };
/// let favorites = Favorites::from([("work".to_owned(), work)]);
/// assert_eq!(
///     config_to_toml(&Config::from(favorites)),
///     "# subway favorites — edit freely, or use `subway fav add/rm`.\n\n\
///      [favorites.\"work\"]\nstation = \"635\"\n",
/// );
/// ```
#[must_use]
pub fn config_to_toml(config: &Config) -> String {
    let mut lines = vec![HEADER.to_owned(), String::new()];
    for (key, favorite) in &config.favorites {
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
/// Escapes are JSON's: `\"`, `\\`, `\b`, `\f`, `\n`, `\r`, `\t`, and `\uXXXX` with
/// lowercase hex for other control characters and for everything outside ASCII, so
/// the strings stay plain ASCII (only the header comment isn't). JSON writes
/// characters beyond `U+FFFF`, such as emoji, as two surrogate escapes, which TOML
/// forbids; they are written as TOML's `\UXXXXXXXX` instead.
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
/// Integers are accepted because people write `lines = [7]` for the 7 train. Other
/// types are ignored.
fn text_of(value: &toml::Value) -> Option<String> {
    match value {
        toml::Value::String(text) => Some(text.clone()),
        toml::Value::Integer(number) => Some(number.to_string()),
        _ => None,
    }
}

/// The line and column of a byte offset in `text`, both counted from 1. Columns count
/// characters, as editors do.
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
/// An empty `XDG_CONFIG_HOME` counts as unset. A relative one is used as it is,
/// relative to the current directory. `None` if neither directory is known.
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

    /// The favorites in the config file at `path`.
    fn load_favorites(path: &Path) -> Result<Favorites, ConfigError> {
        load_config(path).map(|config| config.favorites)
    }

    /// Writes a config file holding only `favorites` at `path`.
    fn save_favorites(path: &Path, favorites: &Favorites) -> Result<(), ConfigError> {
        save_config(path, &Config::from(favorites.clone()))
    }

    /// The text of a config file holding only `favorites`.
    fn favorites_to_toml(favorites: &Favorites) -> String {
        config_to_toml(&Config::from(favorites.clone()))
    }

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

    /// CFG-2: a missing file means no favorites.
    #[test]
    fn missing_file() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            load_favorites(&dir.path().join("nope.toml")).unwrap(),
            Favorites::new()
        );
    }

    /// CFG-2: names are lowercased, lines uppercased, and missing keys take their
    /// defaults.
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

    /// CFG-2, CLI-5: a favorite's lines are split, trimmed and emptied out as `-l`'s
    /// are, and named twice count once.
    #[test]
    fn hand_edited_line_lists() {
        let favorites = load_ok(
            "[favorites.a]\nstation = \"x\"\nlines = [\"\", \" 4\", \"4 5\", \"6,6x\", \"f\", \"F\"]\n",
        );
        assert_eq!(favorites["a"].lines, ["4", "5", "6", "6X", "F"]);
    }

    /// CFG-2, CLI-5: lines given as feed route IDs are named as with `-l`: the S for
    /// `GS`, and the F express for `fx`.
    #[test]
    fn hand_edited_feed_ids() {
        let favorites = load_ok("[favorites.a]\nstation = \"jay st\"\nlines = [\"fx\", \"GS\"]\n");
        assert_eq!(favorites["a"].lines, ["FX", "S"]);
    }

    /// CFG-2, CLI-6: directions use the command line's words, and an unknown one means
    /// both rather than losing the favorite.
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
    /// text: `7` is the 7 train.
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

    /// CFG-3: malformed TOML is an error naming the file and the position of the
    /// problem.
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

    /// Favorites for the round-trip and layout tests: one with every field, one without
    /// lines or a direction, and one with quotes to escape in its name and its
    /// station's name.
    fn round_trip_favorites() -> Favorites {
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
    #[test]
    fn round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let favorites = round_trip_favorites();
        save_favorites(&path, &favorites).unwrap();
        assert_eq!(load_favorites(&path).unwrap(), favorites);
    }

    /// CFG-5: the exact layout.
    #[test]
    fn written_text() {
        assert_eq!(
            favorites_to_toml(&round_trip_favorites()),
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

    /// CFG-5: strings are escaped as JSON escapes them, except that characters beyond
    /// U+FFFF use TOML's 8-digit escape.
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

    /// CFG-2, CFG-5: any string survives writing and reading back. A line can't hold
    /// whitespace or commas, which separate lines (CLI-5), so its awkward string is
    /// the rest.
    #[test]
    fn escapes_round_trip() {
        let awkward = "q\"b\\ \u{0}\u{1}\u{7f}\u{8}\u{c}\n\r\t é — 東 🚇 \u{10ffff}";
        let line: String = awkward
            .chars()
            .filter(|&c| !c.is_whitespace() && c != ',')
            .collect();
        let favorites = Favorites::from([(
            awkward.to_lowercase(),
            Favorite {
                name: awkward.to_owned(),
                lines: vec![line.to_ascii_uppercase()],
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

    /// A file that can't be written is an error naming it, and leaves nothing behind.
    #[test]
    fn unwritable_file() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("config.toml");
        std::fs::create_dir(&config).unwrap();
        let result = save_favorites(&config, &Favorites::new());
        let Err(ConfigError::Write { path, .. }) = result else {
            panic!("expected a write error, got {result:?}");
        };
        assert_eq!(path, config);
        assert_eq!(files_in(dir.path()), ["config.toml"]);
    }

    /// The names of the files in `dir`, sorted.
    fn files_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// CFG-5: a write that fails partway, as on a full disk, leaves the old file as it
    /// was, and no temporary file behind.
    #[test]
    fn failed_write_keeps_old_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let old = "[favorites.home]\nstation = \"L08\"\n";
        std::fs::write(&path, old).unwrap();
        let result = write_atomically(&path, |file| {
            file.write_all(b"# subway fav")?;
            Err(io::Error::other("disk full"))
        });
        assert_eq!(result.unwrap_err().to_string(), "disk full");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
        assert_eq!(files_in(dir.path()), ["config.toml"]);
    }

    /// CFG-5: when the temporary file can't be created, here because the directory is
    /// read-only, saving fails and the old file is left as it was. Writing in place
    /// would have succeeded here; what matters is that the old file is only ever
    /// replaced whole.
    #[cfg(unix)]
    #[test]
    fn unwritable_directory_keeps_old_file() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().unwrap();
        let config_dir = dir.path().join("subway");
        std::fs::create_dir(&config_dir).unwrap();
        let path = config_dir.join("config.toml");
        let old = "[favorites.home]\nstation = \"L08\"\n";
        std::fs::write(&path, old).unwrap();
        std::fs::set_permissions(&config_dir, Permissions::from_mode(0o555)).unwrap();
        // Root can write to a read-only directory anyway; then there's nothing to test.
        let can_create = File::create_new(config_dir.join("probe")).is_ok();
        let result = save_favorites(&path, &Favorites::from([("new".to_owned(), at("635"))]));
        std::fs::set_permissions(&config_dir, Permissions::from_mode(0o755)).unwrap();
        if can_create {
            return;
        }
        assert!(
            matches!(result, Err(ConfigError::Write { .. })),
            "{result:?}"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
        assert_eq!(files_in(&config_dir), ["config.toml"]);
    }

    /// CFG-5: a config file that's a symbolic link stays one, and the file it points
    /// to gets the new favorites.
    #[cfg(unix)]
    #[test]
    fn symbolic_link_stays_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let dotfiles = dir.path().join("dotfiles");
        std::fs::create_dir(&dotfiles).unwrap();
        let real = dotfiles.join("subway.toml");
        std::fs::write(&real, "").unwrap();
        let path = dir.path().join("config.toml");
        std::os::unix::fs::symlink("dotfiles/subway.toml", &path).unwrap();
        let favorites = Favorites::from([("home".to_owned(), at("L08"))]);
        save_favorites(&path, &favorites).unwrap();
        assert!(std::fs::symlink_metadata(&path).unwrap().is_symlink());
        assert_eq!(
            std::fs::read_to_string(&real).unwrap(),
            favorites_to_toml(&favorites)
        );
        assert_eq!(files_in(&dotfiles), ["subway.toml"]);
    }

    /// CFG-5: the new file keeps the old one's permissions.
    #[cfg(unix)]
    #[test]
    fn keeps_permissions() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "").unwrap();
        std::fs::set_permissions(&path, Permissions::from_mode(0o600)).unwrap();
        save_favorites(&path, &Favorites::from([("home".to_owned(), at("L08"))])).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    /// CFG-5: changes made under the lock at the same time all survive: each waits
    /// for the last to be saved before reading the file.
    #[test]
    fn locked_changes_dont_overlap() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("subway").join("config.toml");
        let names: Vec<String> = (0..8).map(|i| format!("fav{i}")).collect();
        std::thread::scope(|scope| {
            for name in &names {
                let path = &path;
                scope.spawn(move || {
                    let _lock = lock(path).unwrap();
                    let mut favorites = load_favorites(path).unwrap();
                    // Give the others every chance to read the file meanwhile.
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    favorites.insert(name.clone(), at("635"));
                    save_favorites(path, &favorites).unwrap();
                });
            }
        });
        let saved: Vec<String> = load_favorites(&path).unwrap().into_keys().collect();
        assert_eq!(saved, names);
        assert_eq!(
            files_in(path.parent().unwrap()),
            ["config.toml", "config.toml.lock"]
        );
    }

    /// The lock file is next to the config file, and an error locking names it.
    #[test]
    fn lock_errors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::create_dir(dir.path().join("config.toml.lock")).unwrap();
        let result = lock(&path);
        let Err(error @ ConfigError::Lock { .. }) = result else {
            panic!("expected a lock error, got {result:?}");
        };
        let lock_path = dir.path().join("config.toml.lock");
        assert!(
            error
                .to_string()
                .starts_with(&format!("couldn't lock {}: ", lock_path.display())),
            "{error}"
        );
    }

    /// CFG-5: a read-only file isn't replaced.
    #[test]
    fn read_only_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let old = "[favorites.home]\nstation = \"L08\"\n";
        std::fs::write(&path, old).unwrap();
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&path, permissions.clone()).unwrap();
        let result = save_favorites(&path, &Favorites::new());
        #[expect(clippy::permissions_set_readonly_false, reason = "to clean up")]
        permissions.set_readonly(false);
        std::fs::set_permissions(&path, permissions).unwrap();
        let Err(ConfigError::Write { source, .. }) = result else {
            panic!("expected a write error, got {result:?}");
        };
        assert_eq!(source.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
        assert_eq!(files_in(dir.path()), ["config.toml"]);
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

    /// CFG-1: a relative `XDG_CONFIG_HOME` is used as it is.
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
