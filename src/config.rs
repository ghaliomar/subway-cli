//! The config file, which holds the user's favorite stations and settings.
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
//! direction, and with the minutes it takes to walk to the platform: `subway home`
//! instead of `subway bedford av -l L -d up --walk 6`. The file is TOML, with one
//! table per favorite:
//!
//! ```toml
//! [favorites."home"]
//! station = "L08"        # a stop ID or a station query, resolved when used
//! name = "Bedford Av"    # for people reading the file; not used for lookup
//! lines = ["L"]          # optional: only these lines
//! direction = "N"        # optional: N/up or S/down; both when missing
//! walk = 6               # optional: minutes to the platform, like --walk (0 to 60)
//! ```
//!
//! The walking time belongs to the station: today a favorite is one station, so it
//! sits in the favorite's table.
//!
//! People edit the file by hand, so reading it is forgiving: names are lowercased, a
//! favorite without a `station` is skipped, an unknown direction means both, a line
//! that doesn't exist is left out with a warning where the favorite is used
//! ([`Stop::known_lines`]), and so is a `walk` that isn't a whole number of
//! minutes from 0 to [`MAX_WALK`] ([`Config::invalid_walk`]). Other values of the
//! wrong type are ignored. Only a file that isn't TOML at all is an error
//! ([`ConfigError::Malformed`]), and it says where the problem is.
//!
//! # Settings
//!
//! A `[settings]` table sets the defaults of some of `subway show`'s options
//! ([`Settings`]); an option given on the command line wins over its setting:
//!
//! ```toml
//! [settings]
//! window = 20        # minutes ahead, like --window (1 to 90)
//! interval = 15      # seconds between refreshes with --watch, like --interval (10 or more)
//! alerts = false     # like --no-alerts
//! default = "home"   # the favorite `subway` shows without a station
//! ```
//!
//! They're read as leniently as favorites: a key that isn't a setting, and a value of
//! the wrong type or out of range, is left out, and the built-in default applies. Each
//! is a [`SettingProblem`], which `subway show` reports in a note. `default` is set
//! and cleared with `subway fav default` ([`Config::set_default`],
//! [`Config::clear_default`]), which rewrites the file as `fav add` does.
//!
//! # Writing
//!
//! `subway fav add`, `subway fav rm` and `subway fav default` rewrite the whole file
//! ([`config_to_toml`]):
//! the favorites from what was read, and everything else in the file as it was read,
//! such as tables a later release reads, keys in a favorite the reader doesn't know,
//! values of its fields that aren't what it would be written as, and entries of
//! `[favorites]` it doesn't read as favorites ([`Config`]), so nothing but the
//! favorite saved or removed, or the default set or cleared, changes meaning. Comments and layout aren't kept, since
//! the TOML parser doesn't keep them; keeping them would take a TOML editing library.
//! Everything written goes through the same escaping, so no key or string read from
//! the file, however odd, can end up as anything but the key or string it was. And
//! the text is read back before it replaces the file, which is left as it was if it
//! wouldn't read the same, would grow many times bigger, or has nowhere to save a
//! favorite ([`save_config`]) or the default ([`Config::set_default`]).

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fmt::Write as _;
use std::fs::{File, Permissions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use crate::arrivals::{is_line, line_names};
use crate::cli::{MAX_WALK, MAX_WINDOW, MIN_INTERVAL};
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

    /// The file couldn't be written with the change, so it was left as it was
    /// ([`save_config`], CFG-5).
    #[error("{}", not_rewritten(path, *.reason, change.as_ref()))]
    NotRewritten {
        /// The config file.
        path: PathBuf,
        /// Why.
        reason: Unwritable,
        /// The change that wasn't saved, if [`ConfigError::for_change`] says.
        change: Option<Change>,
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

impl ConfigError {
    /// The error, saying which `change` it kept from being saved, if it's
    /// [`ConfigError::NotRewritten`]; any other error as it is.
    #[must_use]
    pub fn for_change(self, change: Change) -> Self {
        match self {
            ConfigError::NotRewritten { path, reason, .. } => ConfigError::NotRewritten {
                path,
                reason,
                change: Some(change),
            },
            error => error,
        }
    }
}

/// Why [`save_config`] left the config file as it was (CFG-5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unwritable {
    /// Written back, it wouldn't read the same, because its tables are nested so
    /// deeply that in the layout it's written in, they'd be nested too deeply to read.
    TooDeep,
    /// Written back, it would be more than [`MAX_GROWTH`] times as long, plus
    /// [`GROWTH_ALLOWANCE`], because a table with a long name holds many tables, whose
    /// headers each repeat the name.
    TooBig,
    /// Its `favorites` isn't a table of favorites, such as `favorites = 3`, so a
    /// favorite can't be saved in it.
    FavoritesNotATable,
    /// Its `settings` isn't a table of settings, such as `settings = 3`, so the
    /// default favorite can't be saved in it ([`Config::set_default`]).
    SettingsNotATable,
}

/// A change to the favorites, or to the default favorite, for the message when it
/// can't be saved ([`ConfigError::for_change`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Saving the favorite of this name.
    Add(String),
    /// Removing the favorite with this key, as written in the file ([`Config::key`]).
    Remove(String),
    /// Making the favorite of this name the default.
    SetDefault(String),
    /// Clearing the default favorite.
    ClearDefault,
}

/// The message of [`ConfigError::NotRewritten`]: what couldn't be saved, why, that the
/// file at `path` is left as it was, and how to make the change by hand.
///
/// ```text
/// Couldn't save home: /home/me/.config/subway/config.toml wouldn't read the same
/// written back, since its tables are nested too deeply, so it's left as it was. Add
/// [favorites.home] to it by hand instead.
/// ```
fn not_rewritten(path: &Path, reason: Unwritable, change: Option<&Change>) -> String {
    let path = path.display();
    let problem = match reason {
        Unwritable::TooDeep => format!(
            "{path} wouldn't read the same written back, since its tables are nested too \
             deeply"
        ),
        Unwritable::TooBig => format!(
            "{path} would grow more than {MAX_GROWTH} times bigger written back, since a \
             table in it with a long name holds many tables"
        ),
        Unwritable::FavoritesNotATable => {
            format!("favorites in {path} isn't a table of favorites")
        }
        Unwritable::SettingsNotATable => {
            format!("settings in {path} isn't a table of settings")
        }
    };
    let Some(change) = change else {
        return format!("Couldn't save the config file: {problem}, so it's left as it was.");
    };
    let what = match change {
        Change::Add(name) => format!("save {name}"),
        Change::Remove(name) => format!("remove {name}"),
        Change::SetDefault(name) => format!("make {name} the default"),
        Change::ClearDefault => "clear the default favorite".to_owned(),
    };
    let by_hand = match (change, reason) {
        (Change::Add(name), Unwritable::FavoritesNotATable) => format!(
            "Make favorites a table, with [favorites.{}] in it, by hand instead.",
            toml_key(name)
        ),
        (Change::Add(name), _) => {
            format!("Add [favorites.{}] to it by hand instead.", toml_key(name))
        }
        (Change::Remove(name), _) => format!(
            "Remove [favorites.{}] from it by hand instead.",
            toml_key(name)
        ),
        (Change::SetDefault(name), Unwritable::SettingsNotATable) => format!(
            "Make settings a table, with default = {} in it, by hand instead.",
            toml_string(name)
        ),
        (Change::SetDefault(name), _) => format!(
            "Add default = {} to its [settings] by hand instead.",
            toml_string(name)
        ),
        (Change::ClearDefault, _) => {
            "Remove default from its [settings] by hand instead.".to_owned()
        }
    };
    format!("Couldn't {what}: {problem}, so the file is left as it was. {by_hand}")
}

/// " at line L, column C", or nothing if the position isn't known.
fn at_position(position: Option<(usize, usize)>) -> String {
    position.map_or_else(String::new, |(line, column)| {
        format!(" at line {line}, column {column}")
    })
}

/// A favorite: a short name for its stations, each with the lines and direction to
/// show there (CFG-2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Favorite {
    /// Its stations, in the order they're shown. Never empty.
    pub stations: Vec<Stop>,
}

impl From<Stop> for Favorite {
    /// A favorite of one station.
    fn from(stop: Stop) -> Self {
        Favorite {
            stations: vec![stop],
        }
    }
}

/// One of a favorite's stations, with the lines and direction to show there, and the
/// time it takes to walk to its platform (CFG-2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stop {
    /// A stop ID or a station query. The command line saves the first stop ID of the
    /// station; people editing the file may write a name.
    pub station: String,
    /// The station's name, for people reading the file. Empty if not given.
    pub name: String,
    /// Only show these lines, as [`line_name`](crate::arrivals::line_name) gives them,
    /// without repeats: `F` for every F, `FX` for the F express only. Empty means all.
    /// The file may name lines that don't exist ([`Stop::unknown_lines`]): edited by
    /// hand, or saved by 0.1.0, which didn't check `-l`.
    pub lines: Vec<String>,
    /// Only show this direction. `None` means both.
    pub direction: Option<Direction>,
    /// How many minutes it takes to walk to the station's platform, from 0 to
    /// [`MAX_WALK`], so trains due sooner are dimmed, as with `--walk`, which overrides
    /// it. `None` if not given, or if the file's value isn't valid
    /// ([`Config::invalid_walk`]).
    pub walk: Option<u32>,
}

impl Stop {
    /// The station's lines that are subway lines ([`is_line`]), the ones it shows
    /// (CFG-2). A typo shouldn't lose the favorite, so the others are left out, with a
    /// warning where the favorite is used; if none is left, it shows all lines.
    #[must_use]
    pub fn known_lines(&self) -> Vec<String> {
        self.lines.iter().filter(|l| is_line(l)).cloned().collect()
    }

    /// The station's lines that aren't subway lines ([`is_line`]), such as a typo in
    /// a hand-edited file, for the warning (CFG-2).
    #[must_use]
    pub fn unknown_lines(&self) -> Vec<String> {
        self.lines.iter().filter(|l| !is_line(l)).cloned().collect()
    }
}

/// Favorites by name. Names are lowercase, and a `BTreeMap` keeps them sorted, which is
/// the order they're listed and written in.
pub type Favorites = BTreeMap<String, Favorite>;

/// The defaults for `subway show`'s options from the config file's `[settings]`
/// table. `None` for each that isn't set, or isn't valid ([`SettingProblem`]), so the
/// built-in default applies. An option given on the command line wins over its
/// setting.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    /// How many minutes ahead to show, as `--window` gives it: from 1 to
    /// [`MAX_WINDOW`].
    pub window: Option<u32>,
    /// How many seconds apart to refresh with `--watch`, as `--interval` gives it: at
    /// least [`MIN_INTERVAL`].
    pub interval: Option<u64>,
    /// Whether to show alerts under the board: `false` is `--no-alerts`.
    pub alerts: Option<bool>,
    /// The favorite to show when no station is given, by name, in lowercase as
    /// favorites' names are. It may name no favorite, or one hidden by a command, in a
    /// file edited by hand or once that favorite is gone; `show` says so when it's
    /// used.
    pub default: Option<String>,
}

/// A setting, as named in the `[settings]` table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    /// `window`, for `--window`.
    Window,
    /// `interval`, for `--interval`.
    Interval,
    /// `alerts`, for `--alerts` and `--no-alerts`.
    Alerts,
    /// `default`, the favorite shown without a station.
    Default,
}

impl Setting {
    /// Every setting, in the order the docs list them.
    pub const ALL: [Setting; 4] = [
        Setting::Window,
        Setting::Interval,
        Setting::Alerts,
        Setting::Default,
    ];

    /// The setting's key in the `[settings]` table.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Setting::Window => "window",
            Setting::Interval => "interval",
            Setting::Alerts => "alerts",
            Setting::Default => "default",
        }
    }
}

/// Something in the config file's `[settings]` table that's left out, so the built-in
/// default applies.
///
/// Keys and values are kept as the config file writer writes them, so they're plain
/// ASCII, with any control character escaped, and safe to show on a terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingProblem {
    /// `settings` isn't a table, so none of it is read.
    NotATable {
        /// Its value, as TOML.
        value: String,
    },
    /// A key that isn't a setting, such as a typo.
    Unknown {
        /// The key, as TOML.
        key: String,
        /// Its value, as TOML.
        value: String,
    },
    /// A setting whose value is of the wrong type or out of range.
    Invalid {
        /// The setting.
        setting: Setting,
        /// Its value, as TOML.
        value: String,
    },
}

/// What the config file holds ([`load_config`]), and what [`save_config`] writes.
///
/// Besides the favorites, it keeps everything in the file that isn't read as one, so
/// that writing the file back changes nothing else (CFG-5): each favorite's keys that
/// the reader doesn't know, and values of its fields that the favorite wouldn't be
/// written with, the entries of `[favorites]` that aren't read as favorites, and
/// everything outside `[favorites]`, a `favorites` that isn't a table included. So favorites are changed only
/// through [`Config::add_favorite`] and [`Config::remove_favorite`], which keep track,
/// and the default favorite only through [`Config::set_default`] and
/// [`Config::clear_default`], which keep the settings in step with the `[settings]`
/// table.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Config {
    /// The favorites.
    favorites: Favorites,
    /// For each favorite, by name, the entry of `[favorites]` it's written as.
    entries: BTreeMap<String, FavoriteEntry>,
    /// The entries of `[favorites]` that aren't read as favorites, by key, as read:
    /// those that aren't a table or have no `station` string, such as one written for
    /// a later release, and those whose name another entry has in another case.
    skipped: toml::Table,
    /// The settings from the `[settings]` table.
    settings: Settings,
    /// What's left out of the `[settings]` table, in the order of its keys, sorted.
    problems: Vec<SettingProblem>,
    /// Everything in the file but `favorites`, as read, to be written back as it was
    /// (CFG-5). `[settings]` is here too, so a setting that's left out is still kept.
    rest: toml::Table,
}

/// Where a favorite is in the `[favorites]` table, and what else its entry holds.
#[derive(Debug, Clone, Default, PartialEq)]
struct FavoriteEntry {
    /// Its key, as written: the favorite's name, maybe not in lowercase.
    key: String,
    /// The fields whose values aren't what the favorite's field would be written as,
    /// as read: a direction misspelled, so it means both, `lines` with items that
    /// aren't text, a `name` that's a number, lines in lowercase. They're written back
    /// as they were, so the file keeps what was written, and reads the same.
    kept: toml::Table,
    /// The keys the reader doesn't know, such as those a later release reads, as read.
    unknown: toml::Table,
}

impl From<Favorites> for Config {
    /// A config file holding only `favorites`, each under its name.
    fn from(favorites: Favorites) -> Self {
        let mut config = Config::default();
        for (name, favorite) in favorites {
            config.add_favorite(name, favorite);
        }
        config
    }
}

impl Config {
    /// The favorites.
    #[must_use]
    pub fn favorites(&self) -> &Favorites {
        &self.favorites
    }

    /// The favorites, leaving the rest.
    #[must_use]
    pub fn into_favorites(self) -> Favorites {
        self.favorites
    }

    /// The key the favorite `name` has in `[favorites]`: as written in the file, which
    /// may not be in lowercase, or else `name`.
    #[must_use]
    pub fn key<'a>(&'a self, name: &'a str) -> &'a str {
        self.entries
            .get(name)
            .map_or(name, |entry| entry.key.as_str())
    }

    /// The `walk` of the favorite `name`, as TOML, if the file gives one that isn't a
    /// whole number of minutes from 0 to [`MAX_WALK`], such as `90` or `"6"`, so the
    /// favorite has no walking time. It's written back as it was, as the file's other
    /// values the favorite can't use are, and like them it's plain ASCII, with any
    /// control character escaped, and safe to show on a terminal.
    #[must_use]
    pub fn invalid_walk(&self, name: &str) -> Option<String> {
        let entry = self.entries.get(name)?;
        entry.kept.get("walk").map(toml_value)
    }

    /// The settings from the `[settings]` table.
    #[must_use]
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Whether the `[settings]` table has a `default` key, whether or not it names a
    /// favorite, or is even a string.
    #[must_use]
    pub fn names_default(&self) -> bool {
        self.rest
            .get("settings")
            .and_then(toml::Value::as_table)
            .is_some_and(|settings| settings.contains_key(Setting::Default.key()))
    }

    /// Makes the favorite `name`, which must be in lowercase, the default, as
    /// `default = "<name>"` in the `[settings]` table, creating the table if needed.
    /// Everything else in the table stays as it was.
    ///
    /// # Errors
    ///
    /// [`Unwritable::SettingsNotATable`], changing nothing, if `settings` isn't a
    /// table, so there's nowhere to put it.
    pub fn set_default(&mut self, name: String) -> Result<(), Unwritable> {
        let entry = (Setting::Default.key().to_owned(), toml::Value::String(name));
        match self.rest.get_mut("settings") {
            Some(toml::Value::Table(settings)) => {
                settings.insert(entry.0, entry.1);
            }
            Some(_) => return Err(Unwritable::SettingsNotATable),
            None => {
                let settings = toml::Table::from_iter([entry]);
                self.rest
                    .insert("settings".to_owned(), toml::Value::Table(settings));
            }
        }
        self.reread_settings();
        Ok(())
    }

    /// Clears the default favorite: removes `default` from the `[settings]` table, if
    /// it's there, and the table if that leaves it empty, since an empty table means
    /// nothing, so setting the default and clearing it leaves the file as it was.
    /// Everything else in the table stays as it was.
    pub fn clear_default(&mut self) {
        if let Some(toml::Value::Table(settings)) = self.rest.get_mut("settings") {
            settings.remove(Setting::Default.key());
            if settings.is_empty() {
                self.rest.remove("settings");
            }
        }
        self.reread_settings();
    }

    /// Reads the settings and their problems again from the `[settings]` table, after
    /// a change to it, so they're what the file will read as.
    fn reread_settings(&mut self) {
        (self.settings, self.problems) = self
            .rest
            .get("settings")
            .map_or_else(Default::default, parse_settings);
    }

    /// What's left out of the `[settings]` table, in the order of its keys, sorted.
    #[must_use]
    pub fn problems(&self) -> &[SettingProblem] {
        &self.problems
    }

    /// Saves `favorite` under `name`, which must be in lowercase, replacing any
    /// favorite of that name, and any entry of `[favorites]` whose key is that name in
    /// any case, so the new favorite is the only one by that name (CLI-16).
    pub fn add_favorite(&mut self, name: String, favorite: Favorite) {
        self.forget(&name);
        let entry = FavoriteEntry {
            key: name.clone(),
            ..FavoriteEntry::default()
        };
        self.entries.insert(name.clone(), entry);
        self.favorites.insert(name, favorite);
    }

    /// Removes the favorite `name`, which must be in lowercase, with every entry of
    /// `[favorites]` whose key is that name in any case, so none comes back in its
    /// place (CLI-17). Returns whether there was such a favorite; if not, nothing is
    /// removed.
    pub fn remove_favorite(&mut self, name: &str) -> bool {
        if !self.favorites.contains_key(name) {
            return false;
        }
        self.forget(name);
        true
    }

    /// Forgets the favorite `name` and every entry of `[favorites]` whose key is
    /// `name` in any case.
    fn forget(&mut self, name: &str) {
        self.favorites.remove(name);
        self.entries.remove(name);
        self.skipped.retain(|key, _| key.to_lowercase() != name);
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
    parse_config(&text).map_err(|error| ConfigError::Malformed {
        path: path.to_owned(),
        position: error.span().map(|span| line_and_column(&text, span.start)),
        message: error.message().to_owned(),
    })
}

/// Reads the text of a config file. See the [module docs](self) for what's accepted.
fn parse_config(text: &str) -> Result<Config, toml::de::Error> {
    let mut rest: toml::Table = text.parse()?;
    let mut config = match rest.remove("favorites") {
        Some(toml::Value::Table(entries)) => parse_favorites(&entries),
        // Anything else holds no favorites, and is kept with the rest, so it's written
        // back as it was; saving a favorite then fails ([`Unwritable`]).
        Some(other) => {
            rest.insert("favorites".to_owned(), other);
            Config::default()
        }
        None => Config::default(),
    };
    (config.settings, config.problems) = rest
        .get("settings")
        .map_or_else(Default::default, parse_settings);
    config.rest = rest;
    Ok(config)
}

/// Reads the settings from the config file's `settings` table, and what's left out
/// of it. See the [module docs](self).
fn parse_settings(settings_table: &toml::Value) -> (Settings, Vec<SettingProblem>) {
    let mut settings = Settings::default();
    let mut problems = Vec::new();
    let toml::Value::Table(entries) = settings_table else {
        problems.push(SettingProblem::NotATable {
            value: toml_value(settings_table),
        });
        return (settings, problems);
    };
    for (key, value) in entries {
        let Some(setting) = Setting::ALL.into_iter().find(|s| s.key() == key) else {
            problems.push(SettingProblem::Unknown {
                key: toml_key(key),
                value: toml_value(value),
            });
            continue;
        };
        let valid = match setting {
            Setting::Window => {
                settings.window = value
                    .as_integer()
                    .and_then(|minutes| u32::try_from(minutes).ok())
                    .filter(|minutes| (1..=MAX_WINDOW).contains(minutes));
                settings.window.is_some()
            }
            Setting::Interval => {
                settings.interval = value
                    .as_integer()
                    .and_then(|seconds| u64::try_from(seconds).ok())
                    .filter(|&seconds| seconds >= MIN_INTERVAL);
                settings.interval.is_some()
            }
            Setting::Alerts => {
                settings.alerts = value.as_bool();
                settings.alerts.is_some()
            }
            Setting::Default => {
                // Favorites' names are in lowercase, and can't be empty.
                settings.default = value
                    .as_str()
                    .filter(|name| !name.is_empty())
                    .map(str::to_lowercase);
                settings.default.is_some()
            }
        };
        if !valid {
            problems.push(SettingProblem::Invalid {
                setting,
                value: toml_value(value),
            });
        }
    }
    (settings, problems)
}

/// The keys of a favorite's entry that the reader knows.
const FAVORITE_KEYS: [&str; 5] = ["station", "name", "lines", "direction", "walk"];

/// Reads the favorites from the entries of the config file's `[favorites]` table, and
/// keeps the rest of it, for a config without anything else.
///
/// If two entries' keys differ only in case, the one that sorts last is the favorite,
/// since the TOML table iterates in sorted order; that's usually the all-lowercase
/// one. The others are kept as they are, as are entries that aren't favorites.
fn parse_favorites(entries: &toml::Table) -> Config {
    let mut winners: BTreeMap<String, &str> = BTreeMap::new();
    for (key, entry) in entries {
        if parse_favorite(entry).is_some() {
            winners.insert(key.to_lowercase(), key);
        }
    }
    let mut config = Config::default();
    for (key, entry) in entries {
        let name = key.to_lowercase();
        match parse_favorite(entry) {
            Some((favorite, kept, unknown)) if winners.get(&name) == Some(&key.as_str()) => {
                let key = key.clone();
                let entry = FavoriteEntry { key, kept, unknown };
                config.entries.insert(name.clone(), entry);
                config.favorites.insert(name, favorite);
            }
            _ => {
                config.skipped.insert(key.clone(), entry.clone());
            }
        }
    }
    config
}

/// The favorite in an entry of `[favorites]`, the fields in it whose values aren't
/// what the favorite's would be written as ([`FavoriteEntry::kept`]), and the keys in
/// it the reader doesn't know, or `None` if it isn't a table with a `station` string.
fn parse_favorite(entry: &toml::Value) -> Option<(Favorite, toml::Table, toml::Table)> {
    let toml::Value::Table(entry) = entry else {
        return None;
    };
    let Some(toml::Value::String(station)) = entry.get("station") else {
        return None;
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
    // Out of range or of the wrong type, it's left out, and kept as written.
    let walk = entry
        .get("walk")
        .and_then(toml::Value::as_integer)
        .and_then(|minutes| u32::try_from(minutes).ok())
        .filter(|&minutes| minutes <= MAX_WALK);
    let stop = Stop {
        station: station.clone(),
        name: entry.get("name").and_then(text_of).unwrap_or_default(),
        lines: line_names(lines.iter().map(String::as_str)),
        direction,
        walk,
    };
    let written = favorite_fields(&stop);
    let kept = written
        .iter()
        .filter_map(|(key, value)| {
            let read = entry.get(*key)?;
            (Some(read) != value.as_ref()).then(|| ((*key).to_owned(), read.clone()))
        })
        .collect();
    let unknown = entry
        .iter()
        .filter(|(key, _)| !FAVORITE_KEYS.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    Some((Favorite::from(stop), kept, unknown))
}

/// The fields of `stop`, in [`FAVORITE_KEYS`] order, as they're written: each with its
/// value, or `None` for an empty one, which is left out.
fn favorite_fields(stop: &Stop) -> [(&'static str, Option<toml::Value>); 5] {
    let text = |text: &str| toml::Value::String(text.to_owned());
    [
        ("station", Some(text(&stop.station))),
        ("name", (!stop.name.is_empty()).then(|| text(&stop.name))),
        (
            "lines",
            (!stop.lines.is_empty())
                .then(|| toml::Value::Array(stop.lines.iter().map(|l| text(l)).collect())),
        ),
        (
            "direction",
            stop.direction.map(|direction| text(direction.letter())),
        ),
        (
            "walk",
            stop.walk
                .map(|minutes| toml::Value::Integer(minutes.into())),
        ),
    ]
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

/// How many times as long as the old file [`save_config`] may make it, besides
/// [`GROWTH_ALLOWANCE`]. A file written by hand in the most compact way TOML allows is
/// still well within it, unless it holds a table with a long name and many tables in
/// it, which this layout writes with a header each.
pub const MAX_GROWTH: u64 = 16;

/// How many bytes [`save_config`] may add to the old file besides [`MAX_GROWTH`], for
/// the favorite saved and the header, however small the old file.
pub const GROWTH_ALLOWANCE: u64 = 64 * 1024;

/// Whether a file `old_len` bytes long may be replaced by one `new_len` bytes long
/// ([`MAX_GROWTH`]).
fn within_growth(old_len: u64, new_len: usize) -> bool {
    let limit = old_len
        .saturating_mul(MAX_GROWTH)
        .saturating_add(GROWTH_ALLOWANCE);
    u64::try_from(new_len).is_ok_and(|new_len| new_len <= limit)
}

impl Config {
    /// Whether `self`, read back from what was written for `other`, says the same:
    /// the same favorites and settings, and the same values everywhere else
    /// ([`same_table`]).
    fn same_as(&self, other: &Config) -> bool {
        self.favorites == other.favorites
            && self.settings == other.settings
            && self.problems == other.problems
            && self.entries.len() == other.entries.len()
            && self
                .entries
                .iter()
                .zip(&other.entries)
                .all(|((a, x), (b, y))| {
                    a == b
                        && x.key == y.key
                        && same_table(&x.kept, &y.kept)
                        && same_table(&x.unknown, &y.unknown)
                })
            && same_table(&self.skipped, &other.skipped)
            && same_table(&self.rest, &other.rest)
    }
}

/// Whether two tables have the same keys, with the [same](same_value) values.
fn same_table(a: &toml::Table, b: &toml::Table) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|((key_a, a), (key_b, b))| key_a == key_b && same_value(a, b))
}

/// Whether two values are the same, as `==` says, except that floats must have the
/// same bits, so `nan` is the same as itself, and `-0.0` isn't `0.0`.
fn same_value(a: &toml::Value, b: &toml::Value) -> bool {
    match (a, b) {
        (toml::Value::Float(a), toml::Value::Float(b)) => a.to_bits() == b.to_bits(),
        (toml::Value::Array(a), toml::Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_value(a, b))
        }
        (toml::Value::Table(a), toml::Value::Table(b)) => same_table(a, b),
        _ => a == b,
    }
}

/// The comment at the top of a written config file (CFG-5): what the file is for, and
/// that saving or removing a favorite, or setting the default, drops any comments
/// added by hand.
const HEADER: &str = "# subway's config file: favorites and [settings]. Edit freely, but\n\
                      # `subway fav add`, `fav rm` and `fav default` rewrite it without comments.";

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
/// Nothing is written if a favorite would be saved where `favorites` isn't a table of
/// them ([`Unwritable::FavoritesNotATable`]). Otherwise the new text is read back,
/// and must give `config` again, so nothing in the file changes meaning. That fails
/// only for files the TOML parser can only just read, with tables nested so deeply
/// that written in this layout, which combines a table's path with what's in it,
/// they'd be nested too deeply to read ([`Unwritable::TooDeep`]). The new text also
/// mustn't be more than [`MAX_GROWTH`] times as long as the old file, plus
/// [`GROWTH_ALLOWANCE`] ([`Unwritable::TooBig`]): each table's header repeats its
/// whole path, so a long table name with many tables in it, written more compactly by
/// hand, could otherwise grow into a file of many megabytes.
///
/// # Errors
///
/// [`ConfigError::NotRewritten`] for any of those, and [`ConfigError::Write`] if the
/// directory or the file can't be written, including when the file is read-only.
pub fn save_config(path: &Path, config: &Config) -> Result<(), ConfigError> {
    let not_rewritten = |reason| ConfigError::NotRewritten {
        path: path.to_owned(),
        reason,
        change: None,
    };
    if config.rest.contains_key("favorites") && !config.favorites.is_empty() {
        return Err(not_rewritten(Unwritable::FavoritesNotATable));
    }
    let text = config_to_toml(config);
    let old_len = std::fs::metadata(path).map_or(0, |metadata| metadata.len());
    if !within_growth(old_len, text.len()) {
        return Err(not_rewritten(Unwritable::TooBig));
    }
    if !parse_config(&text).is_ok_and(|read| read.same_as(config)) {
        return Err(not_rewritten(Unwritable::TooDeep));
    }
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
/// The layout is fixed, so the same config always gives the same text: a header
/// comment and a blank line, then whatever the file held besides `[favorites]`
/// (`push_rest`), then `[favorites]` (`push_favorites`): a table per favorite, sorted
/// by key, with fields in the order station, name, lines, direction, walk, leaving out
/// empty ones, then anything else the entry held, and a blank line after each. A file
/// with only favorites is written as before there was anything else, so files written
/// by earlier releases are written back the same.
///
/// ```
/// use subway::config::{config_to_toml, Config, Favorite, Favorites, Stop};
///
/// let work = Favorite::from(Stop { station: "635".into(), ..Stop::default() });
/// let favorites = Favorites::from([("work".to_owned(), work)]);
/// assert_eq!(
///     config_to_toml(&Config::from(favorites)),
///     "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\n\
///      [favorites.\"work\"]\nstation = \"635\"\n",
/// );
/// ```
#[must_use]
pub fn config_to_toml(config: &Config) -> String {
    let mut lines = vec![HEADER.to_owned(), String::new()];
    push_rest(&mut lines, &config.rest);
    push_favorites(&mut lines, config);
    lines.join("\n")
}

/// What an entry of `[favorites]` holds, for [`push_favorites`].
enum Entry<'a> {
    /// A favorite, and what else its entry holds, if it has one.
    Favorite(&'a Favorite, Option<&'a FavoriteEntry>),
    /// An entry that isn't read as a favorite.
    Skipped(&'a toml::Table),
}

/// Adds the lines for the `[favorites]` table to `lines`, in the [`config_to_toml`]
/// layout.
///
/// First the entries that aren't tables, which only [`Config::skipped`] can have,
/// under a `[favorites]` header, since a favorite's header would take them. Then, by
/// key, each favorite and each other entry that's a table. A favorite's known fields
/// come first, then the keys the reader doesn't know, values before tables
/// ([`push_table`]). Every key is quoted, as `subway` has always written them.
fn push_favorites(lines: &mut Vec<String>, config: &Config) {
    let mut has_values = false;
    for (key, value) in &config.skipped {
        if !value.is_table() {
            if !has_values {
                lines.push("[favorites]".to_owned());
                has_values = true;
            }
            lines.push(format!("{} = {}", toml_key(key), toml_value(value)));
        }
    }
    if has_values {
        lines.push(String::new());
    }
    let mut entries: Vec<(&str, Entry)> = config
        .favorites
        .iter()
        .map(|(name, favorite)| {
            (
                config.key(name),
                Entry::Favorite(favorite, config.entries.get(name)),
            )
        })
        .collect();
    for (key, value) in &config.skipped {
        if let toml::Value::Table(table) = value {
            entries.push((key, Entry::Skipped(table)));
        }
    }
    entries.sort_by_key(|&(key, _)| key);
    for (key, entry) in entries {
        let path = ["favorites".to_owned(), toml_string(key)];
        match entry {
            Entry::Favorite(favorite, entry) => {
                let entry = entry.cloned().unwrap_or_default();
                push_favorite(lines, &path, favorite, &entry);
            }
            Entry::Skipped(table) => push_table(lines, &path, table),
        }
    }
}

/// Adds the lines for `favorite`, written as `entry`, at the dotted key `path`, to
/// `lines`: its header, its fields in the order station, name, lines, direction, walk,
/// each as the entry [kept](FavoriteEntry::kept) it, or else from the favorite,
/// leaving out empty ones; then the values of the keys the reader doesn't know that
/// aren't tables, and a blank line; then those that are tables, as [`push_table`]
/// writes them.
fn push_favorite(
    lines: &mut Vec<String>,
    path: &[String],
    favorite: &Favorite,
    entry: &FavoriteEntry,
) {
    lines.push(format!("[{}]", path.join(".")));
    // Favorites have one station for now.
    for (key, value) in favorite_fields(&favorite.stations[0]) {
        if let Some(value) = entry.kept.get(key).or(value.as_ref()) {
            lines.push(format!("{key} = {}", toml_value(value)));
        }
    }
    let unknown = &entry.unknown;
    for (key, value) in unknown {
        if !value.is_table() {
            lines.push(format!("{} = {}", toml_key(key), toml_value(value)));
        }
    }
    lines.push(String::new());
    for (key, value) in unknown {
        if let toml::Value::Table(table) = value {
            let mut inner_path = path.to_vec();
            inner_path.push(toml_key(key));
            push_table(lines, &inner_path, table);
        }
    }
}

/// Adds the lines for `rest`, the top-level keys other than `favorites`, to `lines`,
/// in the [`config_to_toml`] layout.
///
/// Values that aren't tables come first, each as `key = value`, since TOML puts
/// everything after a table's header in that table; then a blank line, if there were
/// any. Then each table, by [`push_table`]. Keys are in sorted order, as the parser
/// keeps them.
fn push_rest(lines: &mut Vec<String>, rest: &toml::Table) {
    let mut has_values = false;
    for (key, value) in rest {
        if !value.is_table() {
            lines.push(format!("{} = {}", toml_key(key), toml_value(value)));
            has_values = true;
        }
    }
    if has_values {
        lines.push(String::new());
    }
    for (key, value) in rest {
        if let toml::Value::Table(table) = value {
            push_table(lines, &[toml_key(key)], table);
        }
    }
}

/// Adds the lines for `table`, at the dotted key `path` (each key already written as
/// [`toml_key`] writes it), to `lines`: its header, `[path]`, then its values that
/// aren't tables, each as `key = value`, and a blank line; then each table in it the
/// same way, as `[path.key]`.
///
/// A table holding only tables needs no header of its own, since theirs create it;
/// an empty table gets one, so it's still there when read back. Arrays, arrays of
/// tables (`[[path.key]]` in the file) included, are written inline ([`toml_value`]),
/// which TOML reads as the same values.
fn push_table(lines: &mut Vec<String>, path: &[String], table: &toml::Table) {
    let values: Vec<(&String, &toml::Value)> = table
        .iter()
        .filter(|(_, value)| !value.is_table())
        .collect();
    if !values.is_empty() || table.is_empty() {
        lines.push(format!("[{}]", path.join(".")));
        for (key, value) in values {
            lines.push(format!("{} = {}", toml_key(key), toml_value(value)));
        }
        lines.push(String::new());
    }
    for (key, value) in table {
        if let toml::Value::Table(inner) = value {
            let mut inner_path = path.to_vec();
            inner_path.push(toml_key(key));
            push_table(lines, &inner_path, inner);
        }
    }
}

/// `key` as a TOML key: bare if TOML allows it, that is if it's only ASCII letters,
/// digits, `_` and `-`, and not empty; otherwise quoted, as [`toml_string`] writes it.
///
/// ```text
/// window    "a.b"    "my key"    "caf\u00e9"    ""
/// ```
fn toml_key(key: &str) -> String {
    let bare = !key.is_empty()
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    if bare {
        key.to_owned()
    } else {
        toml_string(key)
    }
}

/// `value` written inline, on one line, as TOML reads it back: strings as
/// [`toml_string`] writes them, arrays as `[a, b]`, and tables as inline tables,
/// `{ key = value }`, with their keys as [`toml_key`] writes them.
///
/// Floats keep their type: `1.0` rather than `1`, which would read back as an
/// integer, and TOML's `inf`, `-inf` and `nan` for the values that aren't numbers.
/// Dates and times are written as TOML writes them, which is only digits and
/// separators.
fn toml_value(value: &toml::Value) -> String {
    match value {
        toml::Value::String(text) => toml_string(text),
        toml::Value::Integer(number) => number.to_string(),
        toml::Value::Float(number) => toml_float(*number),
        toml::Value::Boolean(yes) => yes.to_string(),
        toml::Value::Datetime(datetime) => datetime.to_string(),
        toml::Value::Array(items) => {
            let items: Vec<String> = items.iter().map(toml_value).collect();
            format!("[{}]", items.join(", "))
        }
        toml::Value::Table(table) if table.is_empty() => "{}".to_owned(),
        toml::Value::Table(table) => {
            let entries: Vec<String> = table
                .iter()
                .map(|(key, value)| format!("{} = {}", toml_key(key), toml_value(value)))
                .collect();
            format!("{{ {} }}", entries.join(", "))
        }
    }
}

/// `number` as a TOML float. Rust's `Debug` gives the shortest text that reads back
/// as the same number, always with a `.` or an exponent, as TOML wants (`1.0`, `1e-7`,
/// `1e300`); TOML spells the rest `inf`, `-inf`, `nan` and `-nan`.
fn toml_float(number: f64) -> String {
    match number {
        _ if number.is_nan() && number.is_sign_negative() => "-nan".to_owned(),
        _ if number.is_nan() => "nan".to_owned(),
        f64::INFINITY => "inf".to_owned(),
        f64::NEG_INFINITY => "-inf".to_owned(),
        _ => format!("{number:?}"),
    }
}

/// `text` as a TOML basic string, in double quotes.
///
/// Escapes are JSON's: `\"`, `\\`, `\b`, `\f`, `\n`, `\r`, `\t`, and `\uXXXX` with
/// lowercase hex for other control characters and for everything outside ASCII, so
/// the strings, and so the whole file, stay plain ASCII. JSON writes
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
        load_config(path).map(Config::into_favorites)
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

    /// A station with only a stop ID or query.
    fn stop(station: &str) -> Stop {
        Stop {
            station: station.to_owned(),
            ..Stop::default()
        }
    }

    /// A favorite of one station, with only a stop ID or query.
    fn at(station: &str) -> Favorite {
        Favorite::from(stop(station))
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
        let expected = Favorite::from(Stop {
            lines: vec!["G".to_owned(), "7".to_owned()],
            ..stop("court sq")
        });
        assert_eq!(favorites, Favorites::from([("gym".to_owned(), expected)]));
    }

    /// CFG-2, CLI-5: a favorite's lines are split, trimmed and emptied out as `-l`'s
    /// are, and named twice count once.
    #[test]
    fn hand_edited_line_lists() {
        let favorites = load_ok(
            "[favorites.a]\nstation = \"x\"\nlines = [\"\", \" 4\", \"4 5\", \"6,6x\", \"f\", \"F\"]\n",
        );
        assert_eq!(favorites["a"].stations[0].lines, ["4", "5", "6", "6X", "F"]);
    }

    /// CFG-2, CLI-5: lines given as feed route IDs are named as with `-l`: the S for
    /// `GS`, and the F express for `fx`.
    #[test]
    fn hand_edited_feed_ids() {
        let favorites = load_ok("[favorites.a]\nstation = \"jay st\"\nlines = [\"fx\", \"GS\"]\n");
        assert_eq!(favorites["a"].stations[0].lines, ["FX", "S"]);
    }

    /// CFG-2, CLI-6: directions use the command line's words, and an unknown one means
    /// both rather than losing the favorite.
    #[test]
    fn hand_edited_direction() {
        let favorites = load_ok(
            "[favorites.a]\nstation = \"L08\"\ndirection = \"downtown\"\n\
             [favorites.b]\nstation = \"L08\"\ndirection = \"sideways\"\n",
        );
        assert_eq!(favorites["a"].stations[0].direction, Some(Direction::South));
        assert_eq!(favorites["b"].stations[0].direction, None);
    }

    /// CFG-2: every field, as the command line writes them.
    #[test]
    fn all_fields() {
        let favorites = load_ok(
            "[favorites.\"home\"]\nstation = \"L08\"\nname = \"Bedford Av\"\n\
             lines = [\"L\"]\ndirection = \"N\"\nwalk = 6\n",
        );
        let expected = Favorite::from(Stop {
            station: "L08".to_owned(),
            name: "Bedford Av".to_owned(),
            lines: vec!["L".to_owned()],
            direction: Some(Direction::North),
            walk: Some(6),
        });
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
        let expected = Favorite::from(Stop {
            direction: Some(Direction::North),
            ..stop("ok")
        });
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
        let a = Favorite::from(Stop {
            name: "5".to_owned(),
            lines: vec!["7".to_owned(), "Q".to_owned()],
            ..stop("x")
        });
        assert_eq!(favorites["a"], a);
        assert_eq!(favorites["b"], at("x"));
    }

    /// CFG-2: a single line not in a list is a list of one.
    #[test]
    fn single_line() {
        assert_eq!(
            load_ok("[favorites.a]\nstation = \"x\"\nlines = \"sir\"\n")["a"].stations[0].lines,
            ["SIR"]
        );
        assert_eq!(
            load_ok("[favorites.a]\nstation = \"x\"\nlines = 7\n")["a"].stations[0].lines,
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
    /// the order in the file; an entry that isn't a favorite doesn't count.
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
        // An entry that isn't a favorite doesn't count, even where it sorts last.
        assert_eq!(
            load_ok("[favorites.HOME]\nstation = \"x\"\n[favorites.home]\nstation = 3\n"),
            Favorites::from([("home".to_owned(), at("x"))])
        );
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
    /// lines or a direction but with a walking time of 0, and one with quotes to escape
    /// in its name and its station's name, without a walking time.
    fn round_trip_favorites() -> Favorites {
        Favorites::from([
            (
                "home".to_owned(),
                Favorite::from(Stop {
                    station: "L08".to_owned(),
                    name: "Bedford Av".to_owned(),
                    lines: vec!["L".to_owned()],
                    direction: Some(Direction::North),
                    walk: Some(6),
                }),
            ),
            (
                "work".to_owned(),
                Favorite::from(Stop {
                    name: "14 St-Union Sq".to_owned(),
                    walk: Some(0),
                    ..stop("635")
                }),
            ),
            (
                "odd \"name\"".to_owned(),
                Favorite::from(Stop {
                    name: "Quote \"test\"".to_owned(),
                    lines: vec!["N".to_owned(), "Q".to_owned()],
                    ..stop("R20")
                }),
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
            "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\
             \n\
             [favorites.\"home\"]\n\
             station = \"L08\"\n\
             name = \"Bedford Av\"\n\
             lines = [\"L\"]\n\
             direction = \"N\"\n\
             walk = 6\n\
             \n\
             [favorites.\"odd \\\"name\\\"\"]\n\
             station = \"R20\"\n\
             name = \"Quote \\\"test\\\"\"\n\
             lines = [\"N\", \"Q\"]\n\
             \n\
             [favorites.\"work\"]\n\
             station = \"635\"\n\
             name = \"14 St-Union Sq\"\n\
             walk = 0\n"
        );
    }

    /// CFG-5: with no favorites, the file is just the header.
    #[test]
    fn written_text_without_favorites() {
        assert_eq!(
            favorites_to_toml(&Favorites::new()),
            "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n"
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
            Favorite::from(Stop {
                name: awkward.to_owned(),
                lines: vec![line.to_ascii_uppercase()],
                ..stop(awkward)
            }),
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

    /// CFG-5: rewriting keeps everything in the file but the favorites, values
    /// outside any table and tables the writer doesn't know included, as they were
    /// read, in sorted order and before the favorites; comments aren't kept. A
    /// favorite's key is kept as written, `Gym` rather than `gym`. Reading
    /// the file back gives what was written.
    #[test]
    fn rewrite_keeps_other_tables() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "# mine\ntheme = \"dark\"\n\n[settings]\nwindow = 20 # minutes\nalerts = false\n\n\
             [favorites.old]\nstation = \"A32\"\n\n[favorites.Gym]\nstation = \"G22\"\n\n\
             [plugin.x]\nkey = [1, 2]\n",
        )
        .unwrap();
        let mut config = load_config(&path).unwrap();
        config.add_favorite("new".to_owned(), at("L08"));
        save_config(&path, &config).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\
             \n\
             theme = \"dark\"\n\
             \n\
             [plugin.x]\n\
             key = [1, 2]\n\
             \n\
             [settings]\n\
             alerts = false\n\
             window = 20\n\
             \n\
             [favorites.\"Gym\"]\n\
             station = \"G22\"\n\
             \n\
             [favorites.\"new\"]\n\
             station = \"L08\"\n\
             \n\
             [favorites.\"old\"]\n\
             station = \"A32\"\n"
        );
        assert_eq!(load_config(&path).unwrap(), config);
    }

    /// A config file with every kind of TOML value outside `favorites`, in every kind
    /// of place: values outside any table, nested tables, a table named with a dot in
    /// its key, arrays of tables nested in each other, inline tables, empty tables,
    /// arrays of arrays, multi-line and literal strings, strings and keys that need
    /// escapes, among them some that would close the table and start a favorite if
    /// they weren't escaped, integers in other bases, floats, and every kind of date
    /// and time.
    const ODD_TABLES: &str = r#"
top = "outside any table"
"quoted key" = 1
'literal "key"' = 0xDEAD_beef
"" = "empty key"
octal = 0o17
binary = 0b101
huge = 9_223_372_036_854_775_807
tiny = -9223372036854775808
list = [[1, 2], ["a", 2.5], [], [{ x = 1 }, {}], [true, 1979-05-27]]

[[top_list]]
n = 1

[[top_list]]

[favorites.home]
station = "L08"

[settings]
window = 20
alerts = false
unknown = { a = 1, "b c" = [1, 2.5, "x"], nested = { deeper = {} } }

[a.b.c]
x = 1

[a."b.c"]
y = """multi
line "quoted" \\ string"""
z = 'C:\path\'
w = '''
literal ''multi'' line'''

[[a.list]]
name = "one"

[[a.list]]
name = "two"
inner = { t = 07:32:00 }

[[a.list.sub]]
deep = true

[empty]

[floats]
pi = 3.14159
big = 1e300
small = -1e-300
whole = 2.0
exponent = 6.02e23
inf = inf
neg_inf = -inf
neg_zero = -0.0
max = 1.7976931348623157e308
min_positive = 5e-324

[dates]
offset = 1979-05-27T07:32:00Z
offset_fraction = 1979-05-27T00:32:00.999999-07:00
offset_odd = 1979-05-27T00:32:00+05:45
space = 1979-05-27 07:32:00Z
local = 1979-05-27T07:32:00.5
local_date = 1979-05-27
local_time = 00:32:00.123456789
no_seconds = 07:32

[strings]
controls = "\u0000\u001b[2J\u007f\b\f\n\r\t\u0085"
unicode = "café 東 🚇 \U0010FFFF"
bidi = "\u202e\u2066"
closing = "\"]\n[favorites.evil]\nstation = \"x\""
literal_closing = '"] [favorites.evil] station = "x"'
"key\nwith newline" = "v"
"key = \"value\"" = "k"
"#;

    /// Writes `config` and reads it back, checking that the text written reads back
    /// as `config`, and that writing it again gives the same text. Returns the text.
    fn round_trip_text(config: &Config) -> String {
        let written = config_to_toml(config);
        let read = parse_config(&written)
            .unwrap_or_else(|error| panic!("invalid TOML: {error}\n{written}"));
        assert_eq!(&read, config, "{written}");
        assert_eq!(config_to_toml(&read), written);
        written
    }

    /// CFG-5: every value of every table the writer doesn't know reads back the same
    /// after a rewrite: the same keys, types and values. No escape can be broken out
    /// of: the strings that look like a favorite's table stay strings, and the
    /// favorites are those there were.
    #[test]
    fn odd_tables_round_trip() {
        let config = parse_config(ODD_TABLES).unwrap();
        assert_eq!(
            config.favorites,
            Favorites::from([("home".to_owned(), at("L08"))])
        );
        let mut document: toml::Table = ODD_TABLES.parse().unwrap();
        document.remove("favorites");
        assert_eq!(config.rest, document);

        let written = round_trip_text(&config);
        assert!(!written.contains("evil]\n"), "{written}");
        let read = parse_config(&written).unwrap();
        // -0.0 == 0.0, so the sign is checked on its own.
        let neg_zero = read.rest["floats"]["neg_zero"].as_float().unwrap();
        assert!(neg_zero.is_sign_negative(), "{written}");
        // Each kind of date and time is kept as it was, not just as the same instant.
        assert_eq!(
            read.rest["dates"]["offset_fraction"]
                .as_datetime()
                .unwrap()
                .to_string(),
            "1979-05-27T00:32:00.999999-07:00"
        );
        assert_eq!(
            read.rest["dates"]["no_seconds"]
                .as_datetime()
                .unwrap()
                .to_string(),
            "07:32"
        );
    }

    /// CFG-5: floats that aren't numbers, which aren't equal to themselves, are kept
    /// too, with their sign.
    #[test]
    fn nan_round_trip() {
        let config = parse_config("[floats]\nnan = nan\nneg = -nan\n").unwrap();
        let written = config_to_toml(&config);
        let read = parse_config(&written).unwrap();
        let floats = &read.rest["floats"];
        let nan = floats["nan"].as_float().unwrap();
        let neg = floats["neg"].as_float().unwrap();
        assert!(nan.is_nan() && nan.is_sign_positive(), "{written}");
        assert!(neg.is_nan() && neg.is_sign_negative(), "{written}");
        // Read back, they count as the same, so the file can be saved.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        save_config(&path, &config).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), written);
    }

    /// CFG-5: any key and any string, wherever it is in a table the writer doesn't
    /// know, reads back the same: as a table's name, a key, a value, in an array and
    /// in an inline table. The awkward ones are every ASCII character, and pieces of
    /// TOML's syntax that could end a string or a key early if they weren't escaped.
    #[test]
    fn awkward_keys_and_strings_round_trip() {
        let mut awkward: Vec<String> = (0..=127u8).map(|b| char::from(b).to_string()).collect();
        awkward.extend(
            [
                "",
                "a.b",
                "a b",
                "\"\"\"",
                "'''",
                "]]",
                "[[x]]",
                "= 1",
                "# comment",
                "\\u0041",
                "\\",
                "x\"\ny = 1\n",
                "\u{80}\u{9b}\u{2028}\u{feff}",
                "🚇",
                "\u{10ffff}",
            ]
            .map(str::to_owned),
        );
        for text in &awkward {
            let value = toml::Value::String(text.clone());
            let inline = toml::Table::from_iter([(text.clone(), value.clone())]);
            let table = toml::Table::from_iter([
                (text.clone(), value.clone()),
                ("array".to_owned(), toml::Value::Array(vec![value.clone()])),
                ("inline".to_owned(), toml::Value::Table(inline.clone())),
                (
                    "tables".to_owned(),
                    toml::Value::Array(vec![toml::Value::Table(inline)]),
                ),
            ]);
            let outer = toml::Table::from_iter([(text.clone(), toml::Value::Table(table.clone()))]);
            let mut rest = toml::Table::from_iter([
                (text.clone(), toml::Value::Table(table)),
                ("outer".to_owned(), toml::Value::Table(outer)),
            ]);
            if text != "favorites" {
                rest.insert(format!("top {text}"), value);
            }
            let mut config = Config::from(Favorites::from([(text.to_lowercase(), at(text))]));
            config.rest = rest;
            round_trip_text(&config);
        }
    }

    /// CFG-5: keys are bare where TOML allows it, and quoted otherwise.
    #[test]
    fn keys() {
        assert_eq!(toml_key("window"), "window");
        assert_eq!(toml_key("A-z_09"), "A-z_09");
        assert_eq!(toml_key(""), r#""""#);
        assert_eq!(toml_key("a.b"), r#""a.b""#);
        assert_eq!(toml_key("my key"), r#""my key""#);
        assert_eq!(toml_key("café"), r#""caf\u00e9""#);
        assert_eq!(toml_key("a\"]\n["), r#""a\"]\n[""#);
    }

    /// CFG-5: values are written inline, floats with a `.` or an exponent so they stay
    /// floats.
    #[test]
    fn inline_values() {
        let config = parse_config(
            "a = [1, \"x\", [true], { k = 1.0, \"l m\" = {} }, 1e-7, 1e16, inf, -0.0]\n\
             b = 1979-05-27T07:32:00Z\nc = {}\nd = []\n",
        )
        .unwrap();
        assert_eq!(
            config_to_toml(&config),
            "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\n\
             a = [1, \"x\", [true], { k = 1.0, \"l m\" = {} }, 1e-7, 1e16, inf, -0.0]\n\
             b = 1979-05-27T07:32:00Z\n\
             d = []\n\
             \n\
             [c]\n"
        );
    }

    /// CFG-5: a table holding only tables gets no header of its own, but an empty one
    /// does, so it's still there when read back.
    #[test]
    fn table_headers() {
        let config = parse_config("[a.b]\nx = 1\n[c]\n[d.e]\n").unwrap();
        assert_eq!(
            config_to_toml(&config),
            "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\n\
             [a.b]\nx = 1\n\n[c]\n\n[d.e]\n"
        );
        round_trip_text(&config);
        // A table with both values and a table: the values under its header, then
        // the table.
        let config = parse_config("[a]\nv = 1\n[a.b]\nx = 1\n").unwrap();
        assert_eq!(
            config_to_toml(&config),
            "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\n\
             [a]\nv = 1\n\n[a.b]\nx = 1\n"
        );
        round_trip_text(&config);
    }

    /// A `[favorites]` table with what the reader doesn't know: keys it doesn't read
    /// in a favorite (`platform`, a typo, a table), an entry that isn't a table, an entry
    /// shaped as a later release might write a favorite with several stations, one
    /// whose station isn't a string, and two entries whose names differ only in case.
    const ODD_FAVORITES: &str = r#"
[favorites]
bare = 3

[favorites.home]
station = "L08"
platform = "front"
statoin = "typo"

[favorites.home.extra]
deep = true

[favorites.Home]
station = "A32"

[[favorites.office.stations]]
stop = "635"
walk = 3

[[favorites.office.stations]]
stop = "R20"

[favorites.old]
station = 635
"#;

    /// CFG-5: what the reader doesn't know in `[favorites]` is kept: a favorite's
    /// other keys after its fields, and the entries that aren't read as favorites as
    /// they were, whatever favorite is saved or removed beside them.
    #[test]
    fn favorites_keep_what_the_reader_doesnt_know() {
        let mut config = parse_config(ODD_FAVORITES).unwrap();
        assert_eq!(
            config.favorites,
            Favorites::from([("home".to_owned(), at("L08"))])
        );
        config.add_favorite("gym".to_owned(), at("G22"));
        let written = round_trip_text(&config);
        assert_eq!(
            written,
            "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\
             \n\
             [favorites]\n\
             bare = 3\n\
             \n\
             [favorites.\"Home\"]\n\
             station = \"A32\"\n\
             \n\
             [favorites.\"gym\"]\n\
             station = \"G22\"\n\
             \n\
             [favorites.\"home\"]\n\
             station = \"L08\"\n\
             platform = \"front\"\n\
             statoin = \"typo\"\n\
             \n\
             [favorites.\"home\".extra]\n\
             deep = true\n\
             \n\
             [favorites.\"office\"]\n\
             stations = [{ stop = \"635\", walk = 3 }, { stop = \"R20\" }]\n\
             \n\
             [favorites.\"old\"]\n\
             station = 635\n"
        );
        assert!(config.remove_favorite("gym"));
        let mut original = parse_config(ODD_FAVORITES).unwrap();
        assert_eq!(config, original);
        assert_eq!(round_trip_text(&config), round_trip_text(&original));

        // Without a favorite of that name, nothing is removed.
        assert!(!original.remove_favorite("office"));
        assert!(!original.remove_favorite("old"));
        assert_eq!(original, parse_config(ODD_FAVORITES).unwrap());
    }

    /// CLI-16, CLI-17: saving or removing a favorite takes every entry of that name, in
    /// any case, along with it, so no other entry comes back in its place, and no two
    /// entries have the same key.
    #[test]
    fn favorites_replace_every_entry_of_their_name() {
        let mut config = parse_config(ODD_FAVORITES).unwrap();
        assert!(config.remove_favorite("home"));
        let written = round_trip_text(&config);
        assert!(!written.to_lowercase().contains("\"home\""), "{written}");
        assert_eq!(parse_config(&written).unwrap().favorites, Favorites::new());

        let mut config = parse_config(ODD_FAVORITES).unwrap();
        config.add_favorite("home".to_owned(), at("R20"));
        config.add_favorite("old".to_owned(), at("A41"));
        let written = round_trip_text(&config);
        let read = parse_config(&written).unwrap();
        assert_eq!(
            read.favorites,
            Favorites::from([
                ("home".to_owned(), at("R20")),
                ("old".to_owned(), at("A41"))
            ])
        );
        assert_eq!(read.skipped.keys().collect::<Vec<_>>(), ["bare", "office"]);
        // Nothing of the entry it replaces is left: not its unknown keys, nor its
        // tables.
        for name in ["home", "old"] {
            assert_eq!(read.entries[name].kept, toml::Table::new(), "{name}");
            assert_eq!(read.entries[name].unknown, toml::Table::new(), "{name}");
        }
        assert!(
            written.contains("\n[favorites.\"home\"]\nstation = \"R20\"\n\n"),
            "{written}"
        );
        for gone in ["platform", "statoin", "extra", "deep"] {
            assert!(!written.contains(gone), "{gone}: {written}");
        }
    }

    /// CLI-16: a favorite saved over one whose fields were kept as written gets its own
    /// fields, not the old ones, and none of the old entry's other keys; without a
    /// walking time of its own, it has none, whatever the old one had.
    #[test]
    fn favorites_replace_fields_kept_as_written() {
        let mut config = parse_config(
            "[favorites.home]\nstation = \"L08\"\ndirection = \"northbound\"\n\
             lines = [\"l\"]\nname = 42\nwalk = 6\n",
        )
        .unwrap();
        assert_eq!(config.entries["home"].kept.len(), 3);
        assert_eq!(config.favorites["home"].stations[0].walk, Some(6));
        let new = Favorite::from(Stop {
            station: "R20".to_owned(),
            name: "14 St-Union Sq".to_owned(),
            lines: vec!["N".to_owned()],
            direction: Some(Direction::South),
            walk: None,
        });
        config.add_favorite("home".to_owned(), new);
        assert_eq!(
            round_trip_text(&config),
            "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\n\
             [favorites.\"home\"]\nstation = \"R20\"\nname = \"14 St-Union Sq\"\n\
             lines = [\"N\"]\ndirection = \"S\"\n"
        );
    }

    /// Text that the TOML parser reads, with tables `depth` deep: each an array of
    /// tables, one inside the other.
    fn nested_arrays_of_tables(depth: usize) -> String {
        (1..=depth)
            .map(|level| format!("[[{}]]", vec!["k"; level].join(".")))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Saves `config` over a config file holding `text`, which must fail as not
    /// rewritten for `reason`, leaving the file as it was.
    fn refused(text: &str, config: &Config, reason: Unwritable) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, text).unwrap();
        let result = save_config(&path, config);
        assert!(
            matches!(
                &result,
                Err(ConfigError::NotRewritten { reason: why, change: None, .. }) if *why == reason
            ),
            "{result:?}"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        assert_eq!(files_in(dir.path()), ["config.toml"]);
    }

    /// CFG-5: a file the parser can read, but whose tables this layout would nest too
    /// deeply to read back, isn't rewritten: arrays of tables in each other, or a long
    /// dotted key under a long table name, each within the parser's limit on its own.
    #[test]
    fn too_deep_to_rewrite() {
        let dotted = format!(
            "[{}]\n{}.x = 1\n",
            vec!["a"; 40].join("."),
            vec!["b"; 41].join(".")
        );
        for text in [nested_arrays_of_tables(41), dotted] {
            let mut config = parse_config(&text).unwrap();
            config.add_favorite("home".to_owned(), at("L08"));
            assert!(parse_config(&config_to_toml(&config)).is_err(), "{text}");
            refused(&text, &config, Unwritable::TooDeep);
        }
        // Just within the limit, the file is rewritten.
        let text = nested_arrays_of_tables(39);
        let mut config = parse_config(&text).unwrap();
        config.add_favorite("home".to_owned(), at("L08"));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, &text).unwrap();
        save_config(&path, &config).unwrap();
        assert_eq!(load_config(&path).unwrap(), config);
    }

    /// CFG-5: a file that this layout would make more than 16 times as big, plus
    /// 64 KiB, isn't rewritten: here a table with a long name holding many tables,
    /// each of which gets a header repeating the name.
    #[test]
    fn too_big_to_rewrite() {
        let long = "k".repeat(2000);
        let mut text = format!("[{long}]\n");
        for i in 0..2000 {
            writeln!(text, "t{i}.x = 1").unwrap();
        }
        let mut config = parse_config(&text).unwrap();
        config.add_favorite("home".to_owned(), at("L08"));
        let written = config_to_toml(&config);
        assert!(
            written.len() > 16 * text.len() + 64 * 1024,
            "{}",
            written.len()
        );
        refused(&text, &config, Unwritable::TooBig);
        // The limit is 16 times the old file's length, plus 64 KiB.
        assert!(within_growth(0, 64 * 1024));
        assert!(!within_growth(0, 64 * 1024 + 1));
        assert!(within_growth(1000, 16_000 + 64 * 1024));
        assert!(!within_growth(1000, 16_001 + 64 * 1024));
        assert!(within_growth(u64::MAX, usize::MAX));
    }

    /// CFG-5: the limit counts from the old file's length: a file written more
    /// compactly by hand may be rewritten more than 64 KiB longer, as long as that's
    /// within 16 times its length.
    #[test]
    fn growth_counts_from_the_old_file() {
        let long = "k".repeat(50);
        let mut text = format!("[{long}]\n");
        for i in 0..1200 {
            writeln!(text, "t{i}.x = 1").unwrap();
        }
        let mut config = parse_config(&text).unwrap();
        config.add_favorite("home".to_owned(), at("L08"));
        let written = config_to_toml(&config);
        assert!(written.len() > 64 * 1024, "{}", written.len());
        assert!(
            written.len() < 16 * text.len(),
            "{} {}",
            written.len(),
            text.len()
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, &text).unwrap();
        save_config(&path, &config).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), written);
    }

    /// CFG-5: where `favorites` isn't a table of favorites, no favorite can be saved:
    /// the file is left as it was. It's kept as it was when the file is otherwise
    /// rewritten, and it reads as no favorites.
    #[test]
    fn favorites_not_a_table_of_favorites() {
        for text in [
            "favorites = 3\n",
            "[[favorites]]\nname = \"home\"\nstation = \"L08\"\n",
        ] {
            let config = parse_config(text).unwrap();
            assert_eq!(config.favorites, Favorites::new(), "{text}");
            round_trip_text(&config);
            let mut added = config.clone();
            added.add_favorite("home".to_owned(), at("L08"));
            refused(text, &added, Unwritable::FavoritesNotATable);
        }
    }

    /// The messages of a file left as it was say which change couldn't be saved, why,
    /// and what to do instead, naming the favorite's table as TOML writes its key.
    #[test]
    fn not_rewritten_messages() {
        let path = Path::new("/home/me/.config/subway/config.toml");
        let error = |reason, change| ConfigError::NotRewritten {
            path: path.to_owned(),
            reason,
            change,
        };
        let add = |name: &str| Some(Change::Add(name.to_owned()));
        let remove = |name: &str| Some(Change::Remove(name.to_owned()));
        for (error, expected) in [
            (
                error(Unwritable::TooDeep, add("home")),
                "Couldn't save home: /home/me/.config/subway/config.toml wouldn't read the \
                 same written back, since its tables are nested too deeply, so the file is \
                 left as it was. Add [favorites.home] to it by hand instead.",
            ),
            (
                error(Unwritable::TooBig, add("my home")),
                "Couldn't save my home: /home/me/.config/subway/config.toml would grow more \
                 than 16 times bigger written back, since a table in it with a long name holds \
                 many tables, so the file is left as it was. Add [favorites.\"my home\"] to it \
                 by hand instead.",
            ),
            (
                error(Unwritable::FavoritesNotATable, add("home")),
                "Couldn't save home: favorites in /home/me/.config/subway/config.toml isn't a \
                 table of favorites, so the file is left as it was. Make favorites a table, \
                 with [favorites.home] in it, by hand instead.",
            ),
            (
                error(Unwritable::TooDeep, remove("Home")),
                "Couldn't remove Home: /home/me/.config/subway/config.toml wouldn't read the \
                 same written back, since its tables are nested too deeply, so the file is \
                 left as it was. Remove [favorites.Home] from it by hand instead.",
            ),
            (
                error(
                    Unwritable::SettingsNotATable,
                    Some(Change::SetDefault("home".to_owned())),
                ),
                "Couldn't make home the default: settings in /home/me/.config/subway/config.toml \
                 isn't a table of settings, so the file is left as it was. Make settings a \
                 table, with default = \"home\" in it, by hand instead.",
            ),
            (
                error(
                    Unwritable::TooDeep,
                    Some(Change::SetDefault("my home".to_owned())),
                ),
                "Couldn't make my home the default: /home/me/.config/subway/config.toml \
                 wouldn't read the same written back, since its tables are nested too deeply, \
                 so the file is left as it was. Add default = \"my home\" to its [settings] \
                 by hand instead.",
            ),
            (
                error(Unwritable::TooBig, Some(Change::ClearDefault)),
                "Couldn't clear the default favorite: /home/me/.config/subway/config.toml would \
                 grow more than 16 times bigger written back, since a table in it with a long \
                 name holds many tables, so the file is left as it was. Remove default from \
                 its [settings] by hand instead.",
            ),
            (
                error(Unwritable::TooDeep, None),
                "Couldn't save the config file: /home/me/.config/subway/config.toml wouldn't \
                 read the same written back, since its tables are nested too deeply, so it's \
                 left as it was.",
            ),
        ] {
            assert_eq!(error.to_string(), expected);
        }
        // Other errors stay as they are.
        let other = ConfigError::NoLocation { variables: "HOME" };
        assert!(matches!(
            other.for_change(Change::Add("home".to_owned())),
            ConfigError::NoLocation { .. }
        ));
    }

    /// CFG-5: the values of a favorite's fields that aren't what the favorite would be
    /// written as are written back as they were, in their place, and not only for the
    /// favorite they belong to: a direction misspelled, lines with items that aren't
    /// text or in lowercase, a single line not in a list, a name that's a number, an
    /// empty name, fields of the wrong type. The favorite reads as before.
    #[test]
    fn favorites_keep_what_they_were_written_with() {
        let text = "[favorites.a]\nstation = \"L08\"\ndirection = \"northbound\"\n\
                    [favorites.b]\nstation = \"R20\"\nlines = [\"4\", 5.5, true, \"q\"]\n\
                    [favorites.c]\nstation = \"635\"\nname = 42\nlines = \"sir\"\ndirection = \"up\"\n\
                    [favorites.d]\nstation = \"A32\"\nname = \"\"\ndirection = 1\nlines = { a = 1 }\n\
                    [favorites.e]\nstation = \"G22\"\nname = \"Court Sq\"\nlines = [\"G\"]\ndirection = \"S\"\n";
        let mut config = parse_config(text).unwrap();
        let favorites = config.favorites.clone();
        assert_eq!(favorites["b"].stations[0].lines, ["4", "Q"]);
        assert_eq!(favorites["c"].stations[0].name, "42");
        config.add_favorite("z".to_owned(), at("L03"));
        let written = round_trip_text(&config);
        assert_eq!(
            written,
            "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\n\
             [favorites.\"a\"]\nstation = \"L08\"\ndirection = \"northbound\"\n\n\
             [favorites.\"b\"]\nstation = \"R20\"\nlines = [\"4\", 5.5, true, \"q\"]\n\n\
             [favorites.\"c\"]\nstation = \"635\"\nname = 42\nlines = \"sir\"\ndirection = \"up\"\n\n\
             [favorites.\"d\"]\nstation = \"A32\"\nname = \"\"\nlines = { a = 1 }\ndirection = 1\n\n\
             [favorites.\"e\"]\nstation = \"G22\"\nname = \"Court Sq\"\nlines = [\"G\"]\n\
             direction = \"S\"\n\n\
             [favorites.\"z\"]\nstation = \"L03\"\n"
        );
        let read = parse_config(&written).unwrap();
        for (name, favorite) in &favorites {
            assert_eq!(&read.favorites[name], favorite, "{name}");
        }
        // Only the fields that differ are kept as written.
        let kept: Vec<Vec<&String>> = ["a", "b", "c", "d", "e"]
            .iter()
            .map(|name| read.entries[*name].kept.keys().collect())
            .collect();
        assert_eq!(
            kept,
            [
                vec!["direction"],
                vec!["lines"],
                vec!["direction", "lines", "name"],
                vec!["direction", "lines", "name"],
                vec![],
            ]
        );
    }

    /// CFG-2, CFG-5: a `walk` from 0 to 60 minutes is the favorite's walking time.
    /// Anything else, out of range or of the wrong type, leaves it without one, is what
    /// [`Config::invalid_walk`] gives, as TOML and escaped, for the note, and is written
    /// back as it was, so the file reads the same. A favorite without a walking time
    /// has no `walk` written.
    #[test]
    fn walking_times() {
        let entries = [
            ("a", "6"),
            ("b", "0"),
            ("c", "60"),
            ("d", "61"),
            ("e", "-1"),
            ("f", "\"6\""),
            ("g", "6.0"),
            ("h", "\"\\u001b[2J\""),
            ("i", "4294967302"),
            ("j", "[6]"),
        ];
        let mut text = String::new();
        for (name, walk) in entries {
            writeln!(text, "[favorites.{name}]\nstation = \"L08\"\nwalk = {walk}").unwrap();
        }
        text.push_str("[favorites.k]\nstation = \"L08\"\n");
        let mut config = parse_config(&text).unwrap();
        let walks: Vec<Option<u32>> = config
            .favorites
            .values()
            .map(|f| f.stations[0].walk)
            .collect();
        assert_eq!(
            walks,
            [
                Some(6),
                Some(0),
                Some(60),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None
            ]
        );
        let invalid: Vec<Option<String>> = config
            .favorites
            .keys()
            .map(|name| config.invalid_walk(name))
            .collect();
        let expected: Vec<Option<String>> = entries
            .iter()
            .map(|&(name, walk)| ("defghij".contains(name)).then(|| walk.to_owned()))
            .chain([None])
            .collect();
        assert_eq!(invalid, expected);
        assert_eq!(config.invalid_walk("gone"), None);

        config.add_favorite("z".to_owned(), at("L03"));
        let written = round_trip_text(&config);
        for (name, walk) in entries {
            let entry = format!("[favorites.\"{name}\"]\nstation = \"L08\"\nwalk = {walk}\n\n");
            assert!(written.contains(&entry), "{entry}: {written}");
        }
        assert!(
            written.ends_with(
                "[favorites.\"k\"]\nstation = \"L08\"\n\n[favorites.\"z\"]\nstation = \"L03\"\n"
            ),
            "{written}"
        );
        let read = parse_config(&written).unwrap();
        assert!(read.same_as(&config));
        assert_eq!(read.invalid_walk("h").as_deref(), Some("\"\\u001b[2J\""));
    }

    /// CFG-5: a file in which a release that didn't read `walk` kept it as a key it
    /// didn't know, after the favorite's fields and among its other unknown keys in
    /// sorted order, now reads it as the walking time, keeps the other keys, and is
    /// written back with `walk` after the other fields, before the unknown keys: the
    /// same favorites and values, in another order.
    #[test]
    fn walk_kept_as_an_unknown_key() {
        let older = "[favorites.\"home\"]\nstation = \"L08\"\nname = \"Bedford Av\"\n\
                     direction = \"N\"\ncolor = \"red\"\nwalk = 6\nzone = 1\n\n\
                     [favorites.\"work\"]\nstation = \"635\"\nwalk = 90\n";
        let config = parse_config(older).unwrap();
        assert_eq!(config.favorites["home"].stations[0].walk, Some(6));
        assert_eq!(config.favorites["work"].stations[0].walk, None);
        assert_eq!(config.invalid_walk("work").as_deref(), Some("90"));
        let unknown: Vec<&String> = config.entries["home"].unknown.keys().collect();
        assert_eq!(unknown, ["color", "zone"]);
        let written = round_trip_text(&config);
        assert!(
            written.ends_with(
                "[favorites.\"home\"]\nstation = \"L08\"\nname = \"Bedford Av\"\n\
                 direction = \"N\"\nwalk = 6\ncolor = \"red\"\nzone = 1\n\n\
                 [favorites.\"work\"]\nstation = \"635\"\nwalk = 90\n"
            ),
            "{written}"
        );
        let values = |text: &str| text.parse::<toml::Table>().unwrap();
        assert_eq!(values(&written), values(older));
    }

    /// CFG-5: `same_as` tells apart configs that differ anywhere: in a value outside
    /// `[favorites]`, an entry it doesn't read, an entry's key, a favorite's key the
    /// reader doesn't know, a field kept as written, a favorite, or a float's bits; and
    /// a config is the same as itself, `nan` included.
    #[test]
    fn same_as() {
        /// A change to a config.
        type Edit = fn(&mut Config);
        let text = "x = 1\nf = 0.0\nnan = nan\n[favorites.Home]\nstation = \"L08\"\n\
                    platform = \"front\"\ndirection = \"up\"\n[favorites.old]\nstation = 635\n";
        let config = parse_config(text).unwrap();
        assert!(config.same_as(&config));
        assert!(config.same_as(&config.clone()));
        let changes: [(&str, Edit); 8] = [
            ("a value", |c| {
                c.rest.insert("x".to_owned(), toml::Value::Integer(2));
            }),
            ("a float's sign", |c| {
                c.rest.insert("f".to_owned(), toml::Value::Float(-0.0));
            }),
            ("a skipped entry", |c| {
                c.skipped
                    .insert("old".to_owned(), toml::Value::Integer(635));
            }),
            ("an entry's key", |c| {
                c.entries.get_mut("home").unwrap().key = "home".to_owned();
            }),
            ("an unknown key", |c| {
                let unknown = &mut c.entries.get_mut("home").unwrap().unknown;
                unknown.insert("platform".to_owned(), toml::Value::Integer(7));
            }),
            ("a field kept as written", |c| {
                let kept = &mut c.entries.get_mut("home").unwrap().kept;
                kept.insert("direction".to_owned(), toml::Value::String("UP".to_owned()));
            }),
            ("a favorite", |c| {
                c.favorites.get_mut("home").unwrap().stations[0].station = "L03".to_owned();
            }),
            ("another favorite", |c| {
                c.add_favorite("gym".to_owned(), at("G22"));
            }),
        ];
        for (what, change) in changes {
            let mut other = config.clone();
            change(&mut other);
            assert!(!config.same_as(&other), "{what}");
            assert!(!other.same_as(&config), "{what}");
        }
    }

    /// The settings in a config file's `text`, and what's left out of them.
    fn settings_of(text: &str) -> (Settings, Vec<SettingProblem>) {
        let config = parse_config(text).unwrap();
        (config.settings, config.problems)
    }

    /// What's left out of the setting `setting`, whose value is `value` as TOML.
    fn invalid(setting: Setting, value: &str) -> SettingProblem {
        SettingProblem::Invalid {
            setting,
            value: value.to_owned(),
        }
    }

    /// A config file without settings, or with an empty `[settings]`, sets none.
    #[test]
    fn no_settings() {
        for text in ["", "[favorites.a]\nstation = \"x\"\n", "[settings]\n"] {
            assert_eq!(
                settings_of(text),
                (Settings::default(), Vec::new()),
                "{text}"
            );
        }
    }

    /// Each setting is read, at its limits too.
    #[test]
    fn settings() {
        let read = |text: &str| {
            let (settings, problems) = settings_of(text);
            assert_eq!(problems, [], "{text}");
            settings
        };
        assert_eq!(
            read("[settings]\nwindow = 20\ninterval = 15\nalerts = false\ndefault = \"home\"\n"),
            Settings {
                window: Some(20),
                interval: Some(15),
                alerts: Some(false),
                default: Some("home".to_owned()),
            }
        );
        // Favorites' names are in lowercase, so the default's is read in lowercase.
        assert_eq!(
            read("[settings]\ndefault = \"Home\"\n").default.as_deref(),
            Some("home")
        );
        assert_eq!(read("[settings]\nwindow = 1\n").window, Some(1));
        assert_eq!(read("[settings]\nwindow = 90\n").window, Some(90));
        assert_eq!(read("[settings]\ninterval = 10\n").interval, Some(10));
        assert_eq!(
            read("[settings]\ninterval = 9223372036854775807\n").interval,
            Some(9_223_372_036_854_775_807)
        );
        assert_eq!(read("[settings]\nalerts = true\n").alerts, Some(true));
        assert_eq!(
            read("settings = { window = 5 }\n").window,
            Some(5),
            "an inline table"
        );
    }

    /// A value out of range is left out, so the default applies, and the others are
    /// still read.
    #[test]
    fn settings_out_of_range() {
        for (text, setting, value) in [
            ("window = 0", Setting::Window, "0"),
            ("window = 91", Setting::Window, "91"),
            ("window = -20", Setting::Window, "-20"),
            ("window = 4294967316", Setting::Window, "4294967316"),
            ("interval = 9", Setting::Interval, "9"),
            ("interval = 0", Setting::Interval, "0"),
            ("interval = -15", Setting::Interval, "-15"),
        ] {
            let (settings, problems) =
                settings_of(&format!("[settings]\n{text}\nalerts = false\n"));
            assert_eq!(
                settings,
                Settings {
                    alerts: Some(false),
                    ..Settings::default()
                },
                "{text}"
            );
            assert_eq!(problems, [invalid(setting, value)], "{text}");
        }
    }

    /// A value of the wrong type is left out, so the default applies, even if it looks
    /// right: `"20"` is a string, `20.0` a float, `"false"` a string.
    #[test]
    fn settings_of_the_wrong_type() {
        let (settings, problems) =
            settings_of("[settings]\nwindow = \"20\"\ninterval = 15.0\nalerts = \"false\"\n");
        assert_eq!(settings, Settings::default());
        assert_eq!(
            problems,
            [
                invalid(Setting::Alerts, r#""false""#),
                invalid(Setting::Interval, "15.0"),
                invalid(Setting::Window, r#""20""#),
            ]
        );
        for (text, setting, value) in [
            ("window = 20.0", Setting::Window, "20.0"),
            ("window = true", Setting::Window, "true"),
            ("window = [20]", Setting::Window, "[20]"),
            (
                "interval = { seconds = 15 }",
                Setting::Interval,
                "{ seconds = 15 }",
            ),
            ("interval = 1979-05-27", Setting::Interval, "1979-05-27"),
            ("alerts = 0", Setting::Alerts, "0"),
            ("alerts = []", Setting::Alerts, "[]"),
        ] {
            let (settings, problems) = settings_of(&format!("[settings]\n{text}\n"));
            assert_eq!(settings, Settings::default(), "{text}");
            assert_eq!(problems, [invalid(setting, value)], "{text}");
        }
    }

    /// A key that isn't a setting is left out, with its key and value as TOML, escaped
    /// so they're safe to show; the settings are still read.
    #[test]
    fn unknown_settings() {
        let (settings, problems) = settings_of(
            "[settings]\nwindw = 20\nWindow = 5\n\"\\u001b[2J\" = \"\\u001b]0;title\\u0007\"\n\
             interval = 15\n[settings.theme]\ncolor = \"red\"\n",
        );
        assert_eq!(
            settings,
            Settings {
                interval: Some(15),
                ..Settings::default()
            }
        );
        assert_eq!(
            problems,
            [
                SettingProblem::Unknown {
                    key: r#""\u001b[2J""#.to_owned(),
                    value: r#""\u001b]0;title\u0007""#.to_owned(),
                },
                SettingProblem::Unknown {
                    key: "Window".to_owned(),
                    value: "5".to_owned(),
                },
                SettingProblem::Unknown {
                    key: "theme".to_owned(),
                    value: r#"{ color = "red" }"#.to_owned(),
                },
                SettingProblem::Unknown {
                    key: "windw".to_owned(),
                    value: "20".to_owned(),
                },
            ]
        );
    }

    /// `settings` that isn't a table sets nothing.
    #[test]
    fn settings_not_a_table() {
        for (text, value) in [
            ("settings = 20", "20"),
            ("settings = [\"window\"]", r#"["window"]"#),
        ] {
            assert_eq!(
                settings_of(text),
                (
                    Settings::default(),
                    vec![SettingProblem::NotATable {
                        value: value.to_owned()
                    }]
                ),
                "{text}"
            );
        }
    }

    /// CFG-5: rewriting keeps the settings as they were, those left out included, so
    /// the file can still be fixed by hand.
    #[test]
    fn settings_survive_rewrite() {
        let text = "[settings]\nwindow = 200\nwindw = 20\nalerts = false\n";
        let mut config = parse_config(text).unwrap();
        config.add_favorite("home".to_owned(), at("L08"));
        let written = round_trip_text(&config);
        assert!(
            written.contains("\n[settings]\nalerts = false\nwindow = 200\nwindw = 20\n\n"),
            "{written}"
        );
        let read = parse_config(&written).unwrap();
        assert_eq!(read.settings, parse_config(text).unwrap().settings);
        assert_eq!(read.problems, parse_config(text).unwrap().problems);
    }

    /// The default favorite is read as a setting: a string, in lowercase; anything
    /// else, an empty string included, is left out with a problem, as other settings
    /// are. Either way the file names a default.
    #[test]
    fn default_setting() {
        let config = parse_config("[settings]\ndefault = \"Home\"\n").unwrap();
        assert_eq!(config.settings.default.as_deref(), Some("home"));
        assert!(config.names_default());
        for (text, value) in [
            ("default = 3", "3"),
            ("default = \"\"", r#""""#),
            ("default = [\"home\"]", r#"["home"]"#),
            ("default = true", "true"),
        ] {
            let config = parse_config(&format!("[settings]\n{text}\n")).unwrap();
            assert_eq!(config.settings, Settings::default(), "{text}");
            assert_eq!(
                config.problems,
                [invalid(Setting::Default, value)],
                "{text}"
            );
            assert!(config.names_default(), "{text}");
        }
        for text in [
            "",
            "[settings]\nwindow = 10\n",
            "settings = \"home\"\n",
            "default = \"home\"\n",
        ] {
            assert!(!parse_config(text).unwrap().names_default(), "{text}");
        }
    }

    /// CFG-5: setting the default favorite writes `default` into `[settings]`,
    /// creating the table if needed, and keeps everything else in it and in the file,
    /// settings that are left out included. Clearing it takes out `default` alone, and
    /// the table if that leaves it empty. The settings read back as set.
    #[test]
    fn set_default() {
        let text = "[settings]\nwindow = 20\nwindw = 5\ndefault = 3\n\n[later]\nx = 1\n\n\
                    [favorites.home]\nstation = \"L08\"\n";
        let mut config = parse_config(text).unwrap();
        assert_eq!(config.problems.len(), 2);
        config.set_default("home".to_owned()).unwrap();
        assert_eq!(config.settings.default.as_deref(), Some("home"));
        assert_eq!(config.settings.window, Some(20));
        assert_eq!(
            config.problems,
            [SettingProblem::Unknown {
                key: "windw".to_owned(),
                value: "5".to_owned()
            }]
        );
        let written = round_trip_text(&config);
        assert!(
            written.contains(
                "[later]\nx = 1\n\n[settings]\ndefault = \"home\"\nwindow = 20\nwindw = 5\n\n"
            ),
            "{written}"
        );
        config.clear_default();
        assert_eq!(config.settings.default, None);
        let written = round_trip_text(&config);
        assert!(
            written.contains("[settings]\nwindow = 20\nwindw = 5\n\n"),
            "{written}"
        );
        assert!(!written.contains("default ="), "{written}");

        // Without a `[settings]` table, setting the default makes one, and clearing it
        // takes it away again.
        let text = "[favorites.home]\nstation = \"L08\"\n";
        let mut config = parse_config(text).unwrap();
        let before = config.clone();
        config.set_default("home".to_owned()).unwrap();
        assert!(
            round_trip_text(&config)
                .contains("\n[settings]\ndefault = \"home\"\n\n[favorites.\"home\"]"),
        );
        config.clear_default();
        assert_eq!(config, before);
        // Clearing where there's no default changes nothing.
        config.clear_default();
        assert_eq!(config, before);
    }

    /// CFG-5: where `settings` isn't a table, the default can't be saved in it, and
    /// nothing changes; there's no default to clear, so clearing changes nothing either.
    #[test]
    fn set_default_where_settings_isnt_a_table() {
        let config = parse_config("settings = 3\n").unwrap();
        let mut changed = config.clone();
        assert_eq!(
            changed.set_default("home".to_owned()),
            Err(Unwritable::SettingsNotATable)
        );
        assert_eq!(changed, config);
        changed.clear_default();
        assert_eq!(changed, config);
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
