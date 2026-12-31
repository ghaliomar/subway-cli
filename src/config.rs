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
//! A favorite can also show several stations, such as two a rider can choose between
//! on the way to work. Then it lists them in `stations`, an array of tables, each with
//! the same keys, in the order they're shown, and as many as it likes:
//!
//! ```toml
//! [[favorites."commute".stations]]
//! station = "L08"
//! name = "Bedford Av"
//! lines = ["L"]
//! walk = 6
//!
//! [[favorites."commute".stations]]
//! station = "G28"
//! name = "Nassau Av"
//! lines = ["G"]
//! ```
//!
//! The walking time belongs to the station, so each station of a favorite has its
//! own. A favorite of one station is written in its own table, the first form, as
//! favorites always were; one that lists its stations keeps the list when it's
//! written back, even of one station.
//!
//! People edit the file by hand, so reading it is forgiving: names are lowercased, a
//! favorite without a `station` is skipped, a line that doesn't exist is left out
//! with a warning where the favorite is used ([`Stop::known_lines`]), and so is a
//! `walk` that isn't a whole number of minutes from 0 to [`MAX_WALK`]
//! ([`FavoriteProblems::invalid_walks`]); a `direction` that isn't one
//! [`direction::parse`] reads means both, with a warning too
//! ([`FavoriteProblems::invalid_directions`]). Other values of the wrong type are
//! ignored. A `favorites` that isn't a table, such as `[[favorites]]`, has no
//! favorites the reader can read, which is noted wherever favorites are read
//! ([`Config::favorites_not_a_table`]). Only a file that isn't TOML at all is an error
//! ([`ConfigError::Malformed`]), and it says where the problem is.
//!
//! A `station` longer than [`crate::stations::MAX_QUERY`] characters is skipped with
//! a warning, in a favorite's own table or in its `stations` list. In `stations`, an
//! entry without a `station` string is left out too, with a warning
//! ([`FavoriteProblems::skipped_stations`]); a favorite whose `stations` has no
//! station at all, such as `stations = []`, is skipped, as one without a `station`
//! is, with a warning too ([`Config::stationless`]), and so is one whose own `station`
//! isn't text, such as `station = 5`. A favorite with both forms, a
//! `stations` list and a `station` (or `name`, `lines`, `direction` or `walk`) in its
//! own table, shows the stations in the list, with a warning that the others are
//! ignored ([`FavoriteProblems::ignored`]).
//!
//! # Settings
//!
//! A `[settings]` table sets the defaults of some of `subway show`'s options, and
//! `interval` and `alerts` those of `subway follow`'s too ([`Settings`]); an option given
//! on the command line wins over its setting:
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
//! is a [`SettingProblem`], which both report in a note. `default` is set
//! and cleared with `subway fav default` ([`Config::set_default`],
//! [`Config::clear_default`]), which rewrites the file as `fav add` does.
//!
//! # Writing
//!
//! `subway fav add`, `subway fav rm` and `subway fav default` rewrite the whole file
//! ([`config_to_toml`]):
//! the favorites from what was read, and everything else in the file as it was read,
//! such as tables a later release reads, keys in a favorite or one of its stations
//! the reader doesn't know, values of their fields that aren't what they would be
//! written as or that it ignores, entries of `stations` without a station, and entries
//! of `[favorites]` it doesn't read as favorites ([`Config`]), so nothing but the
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
use crate::stations::query_too_long;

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
    /// Saving a station in the favorite of this name, beside its others
    /// ([`Config::put_station`]).
    AddStation(String),
    /// Removing the favorite with this key, as written in the file ([`Config::key`]).
    Remove(String),
    /// Removing a station from a favorite ([`Config::remove_station`]).
    RemoveStation {
        /// The favorite's key, as written in the file ([`Config::key`]).
        key: String,
        /// The station's name.
        station: String,
    },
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
        Change::AddStation(name) => format!("save the station in {name}"),
        Change::Remove(name) => format!("remove {name}"),
        Change::RemoveStation { key, station } => format!("remove {station} from {key}"),
        Change::SetDefault(name) => format!("make {name} the default"),
        Change::ClearDefault => "clear the default favorite".to_owned(),
    };
    let by_hand = match (change, reason) {
        (Change::Add(name) | Change::AddStation(name), Unwritable::FavoritesNotATable) => {
            format!(
                "Make favorites a table, with [favorites.{}] in it, by hand instead.",
                toml_key(name)
            )
        }
        (Change::Add(name), _) => {
            format!("Add [favorites.{}] to it by hand instead.", toml_key(name))
        }
        (Change::AddStation(name), _) => {
            format!("Add it to [favorites.{}] by hand instead.", toml_key(name))
        }
        (Change::Remove(name), _) => format!(
            "Remove [favorites.{}] from it by hand instead.",
            toml_key(name)
        ),
        (Change::RemoveStation { key, .. }, _) => format!(
            "Remove it from [favorites.{}] by hand instead.",
            toml_key(key)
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
    /// Only show this direction. `None` means both, as when the file's value isn't
    /// one [`direction::parse`] reads ([`FavoriteProblems::invalid_directions`]).
    pub direction: Option<Direction>,
    /// How many minutes it takes to walk to the station's platform, from 0 to
    /// [`MAX_WALK`], so trains due sooner are dimmed, as with `--walk`, which overrides
    /// it. `None` if not given, or if the file's value isn't valid
    /// ([`FavoriteProblems::invalid_walks`]).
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
    /// Whether to show alerts under the board, or the train followed: `false` is
    /// `--no-alerts`.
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

/// What the reader left out or ignored of a favorite as the file gives it, for the
/// warnings where the favorite is used and in `subway fav list` (CFG-2). Values are
/// as TOML, plain ASCII with any control character escaped, so they're safe to show
/// on a terminal; everything here is written back as it was.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FavoriteProblems {
    /// For a favorite that lists its stations in `stations`, the keys of a station in
    /// its own table that it has too, in the order station, name, lines, direction,
    /// walk: the list wins, so they're ignored.
    pub ignored: Vec<&'static str>,
    /// How many entries of its `stations` aren't a table with a `station` string, so
    /// they're left out.
    pub skipped_stations: usize,
    /// How many entries of its `stations` have a `station` longer than
    /// [`crate::stations::MAX_QUERY`] characters, so they're left out.
    pub long_stations: usize,
    /// Each `walk` that isn't a whole number of minutes from 0 to [`MAX_WALK`], such
    /// as `90` or `"6"`, so that station has no walking time: the station's index in
    /// [`Favorite::stations`], and the value, as TOML.
    pub invalid_walks: Vec<(usize, String)>,
    /// Each `direction` that isn't one [`direction::parse`] reads, such as `"nroth"`,
    /// `""` or `1`, so that station shows both directions: the station's index in
    /// [`Favorite::stations`], and the value, as TOML.
    pub invalid_directions: Vec<(usize, String)>,
}

impl FavoriteProblems {
    /// Whether there's nothing to warn about.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ignored.is_empty()
            && self.skipped_stations == 0
            && self.long_stations == 0
            && self.invalid_walks.is_empty()
            && self.invalid_directions.is_empty()
    }
}

/// Why an entry of `[favorites]` that's meant as a favorite has no station, so it's
/// skipped ([`Config::stationless`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stationless {
    /// It has a `station` too long to look up, and no other station it can show.
    TooLong,
    /// Its `stations` has no station in it, as when it's empty or isn't a list.
    EmptyList,
    /// Its `station` is a list, as in `station = ["L08"]`: the value, as TOML, plain ASCII
    /// with any control character escaped.
    List(String),
    /// Its `station` is neither text nor a list, as in `station = 5`: the value, as TOML,
    /// like a list's.
    NotText(String),
    /// It has neither `station` nor `stations`, as with only `lines`, or a slip such as
    /// `Station = "L08"`. It may be something a later release reads, so it's only among
    /// them if it's the default favorite.
    Missing,
    /// It isn't a table, as in `home = "L08"`: the value, as TOML, like a list's. Like
    /// [`Stationless::Missing`], it's only among them if it's the default favorite.
    NotATable(String),
}

/// What the config file holds ([`load_config`]), and what [`save_config`] writes.
///
/// Besides the favorites, it keeps everything in the file that isn't read as one, so
/// that writing the file back changes nothing else (CFG-5): the keys that the reader
/// doesn't know in each favorite and in each of its stations, values of their fields
/// that the favorite wouldn't be written with or ignores, entries of `stations` that
/// aren't read as stations, the entries of `[favorites]` that aren't read as
/// favorites, and everything outside `[favorites]`, a `favorites` that isn't a table
/// included. So favorites are changed only through [`Config::add_favorite`] and
/// [`Config::remove_favorite`], which keep track, and the default favorite only
/// through [`Config::set_default`] and [`Config::clear_default`], which keep the
/// settings in step with the `[settings]` table.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Config {
    /// The favorites.
    favorites: Favorites,
    /// For each favorite, by name, the entry of `[favorites]` it's written as.
    entries: BTreeMap<String, FavoriteEntry>,
    /// The entries of `[favorites]` that aren't read as favorites, by key, as read:
    /// those that aren't a table, have no `station` string, or a `stations` without a
    /// station, such as one written for a later release, and those whose name
    /// another entry has in another case.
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
    /// Whether its stations are in a `stations` list, rather than its own table.
    listed: bool,
    /// For a favorite whose station is in its own table, the fields whose values
    /// aren't what the station's field would be written as, as read: a direction
    /// misspelled, so it means both, `lines` with items that aren't text, a `name`
    /// that's a number, lines in lowercase. They're written back as they were, so the
    /// file keeps what was written, and reads the same. For a favorite that lists its
    /// stations, the fields of a station in its own table, as read, which are ignored
    /// ([`FavoriteProblems::ignored`]).
    kept: toml::Table,
    /// The keys of its own table the reader doesn't know, such as those a later
    /// release reads, as read.
    unknown: toml::Table,
    /// For a favorite that lists its stations, each entry of `stations`, in order: one
    /// for each of its stations, in their order, among those without a station.
    stations: Vec<StationEntry>,
}

/// An entry of a favorite's `stations` list ([`FavoriteEntry::stations`]).
#[derive(Debug, Clone, PartialEq)]
enum StationEntry {
    /// The favorite's next station, with its fields kept as written and its keys the
    /// reader doesn't know, as for a favorite's own table
    /// ([`FavoriteEntry::kept`], [`FavoriteEntry::unknown`]).
    Station {
        /// The fields whose values aren't what they'd be written as, as read.
        kept: toml::Table,
        /// The keys the reader doesn't know, as read.
        unknown: toml::Table,
    },
    /// An entry without a `station` string or with one too long to look up, as read.
    Skipped(toml::Value),
}

impl FavoriteEntry {
    /// The entry for `favorite`, saved under `key`, with nothing else in it: in its
    /// own table if it has one station, or else listing them.
    fn new(key: String, favorite: &Favorite) -> Self {
        let listed = favorite.stations.len() > 1;
        let station = || StationEntry::Station {
            kept: toml::Table::new(),
            unknown: toml::Table::new(),
        };
        FavoriteEntry {
            key,
            listed,
            stations: if listed {
                favorite.stations.iter().map(|_| station()).collect()
            } else {
                Vec::new()
            },
            ..FavoriteEntry::default()
        }
    }

    /// Makes a favorite whose station is in its own table list it instead, with its
    /// fields kept as written, as the list's only entry. The keys of its own table the
    /// reader doesn't know stay there: they may be about the favorite rather than its
    /// station. A favorite that lists its stations already is left as it is.
    fn list(&mut self) {
        if self.listed {
            return;
        }
        self.listed = true;
        self.stations = vec![StationEntry::Station {
            kept: std::mem::take(&mut self.kept),
            unknown: toml::Table::new(),
        }];
    }

    /// Makes a favorite that lists one station have it in its own table instead, as a
    /// favorite of one station is written, if nothing is lost or changes meaning that
    /// way: if its own table has no station fields the list overrides, the list has no
    /// entry without a station, and none of the station's keys the reader doesn't know
    /// is a key of the favorite's own table too, or `stations`, which would make it a
    /// list again. Otherwise it's left as it is.
    fn unlist(&mut self) {
        let [StationEntry::Station { kept, unknown }] = &self.stations[..] else {
            return;
        };
        if !self.listed
            || !self.kept.is_empty()
            || unknown
                .keys()
                .any(|key| key == STATIONS_KEY || self.unknown.contains_key(key))
        {
            return;
        }
        let (kept, unknown) = (kept.clone(), unknown.clone());
        self.listed = false;
        self.kept = kept;
        self.unknown.extend(unknown);
        self.stations.clear();
    }

    /// The entry of the favorite's station `index`, counted among its stations, not
    /// the list's entries without one, for a favorite that lists them.
    fn station_mut(&mut self, index: usize) -> &mut StationEntry {
        self.stations
            .iter_mut()
            .filter(|entry| matches!(entry, StationEntry::Station { .. }))
            .nth(index)
            .expect("an entry for each station")
    }

    /// Removes the entry of the favorite's station `index`, counted among its
    /// stations, for a favorite that lists them.
    fn remove_station(&mut self, index: usize) {
        let position = self
            .stations
            .iter()
            .enumerate()
            .filter(|(_, entry)| matches!(entry, StationEntry::Station { .. }))
            .nth(index)
            .map(|(position, _)| position)
            .expect("an entry for each station");
        self.stations.remove(position);
    }

    /// The fields kept as written and the unknown keys of each of the favorite's
    /// stations, in order: its own table's, or those of the entries of `stations`
    /// that are stations.
    fn station_parts(&self) -> Vec<(&toml::Table, &toml::Table)> {
        if !self.listed {
            return vec![(&self.kept, &self.unknown)];
        }
        self.stations
            .iter()
            .filter_map(|entry| match entry {
                StationEntry::Station { kept, unknown } => Some((kept, unknown)),
                StationEntry::Skipped(_) => None,
            })
            .collect()
    }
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

    /// What the reader left out or ignored of the favorite `name`, for the warnings;
    /// nothing if there's no such favorite.
    #[must_use]
    pub fn favorite_problems(&self, name: &str) -> FavoriteProblems {
        let Some(entry) = self.entries.get(name) else {
            return FavoriteProblems::default();
        };
        let parts = entry.station_parts();
        let invalid_walks = parts
            .iter()
            .enumerate()
            .filter_map(|(index, (kept, _))| Some((index, toml_value(kept.get("walk")?))))
            .collect();
        // A direction is kept as written whenever it isn't `N` or `S`, so `up` and
        // `both` are kept too, though they read.
        let invalid_directions = parts
            .iter()
            .enumerate()
            .filter_map(|(index, (kept, _))| {
                let value = kept.get("direction")?;
                let reads = value
                    .as_str()
                    .is_some_and(|word| direction::parse(word).is_ok());
                (!reads).then(|| (index, toml_value(value)))
            })
            .collect();
        if !entry.listed {
            return FavoriteProblems {
                invalid_walks,
                invalid_directions,
                ..FavoriteProblems::default()
            };
        }
        let mut skipped_stations = 0;
        let mut long_stations = 0;
        for item in &entry.stations {
            match item {
                StationEntry::Skipped(value) if has_long_station(value) => long_stations += 1,
                StationEntry::Skipped(_) => skipped_stations += 1,
                StationEntry::Station { .. } => {}
            }
        }
        FavoriteProblems {
            ignored: FAVORITE_KEYS
                .into_iter()
                .filter(|key| entry.kept.contains_key(*key))
                .collect(),
            skipped_stations,
            long_stations,
            invalid_walks,
            invalid_directions,
        }
    }

    /// The keys of the entries of `[favorites]` skipped because they list `stations`
    /// without a station in it, such as `stations = []`, or have a `station` that isn't
    /// text or is too long, in sorted order, each with which it is: favorites
    /// someone meant to have, which get a warning (CFG-2). Any other entry without a
    /// station is skipped without a word, as a later release may read it, but for one
    /// that the settings name as the default, in any case, where none of the favorites
    /// has its name: that one's meant as a favorite too.
    #[must_use]
    pub fn stationless(&self) -> Vec<(&str, Stationless)> {
        let default = self.settings.default.as_ref();
        let default = default.filter(|name| !self.favorites.contains_key(*name));
        let is_default = |key: &str| default.is_some_and(|name| key.to_lowercase() == *name);
        self.skipped
            .iter()
            .filter(|(_, entry)| parse_favorite(entry).is_none())
            .filter_map(|(key, entry)| {
                let has = |field| entry.as_table().and_then(|entry| entry.get(field));
                let why = match (has(STATIONS_KEY), has("station")) {
                    (Some(toml::Value::Array(items)), _) if items.iter().any(has_long_station) => {
                        Stationless::TooLong
                    }
                    (Some(_), _) => Stationless::EmptyList,
                    (None, Some(toml::Value::String(_))) => Stationless::TooLong,
                    (None, Some(list @ toml::Value::Array(_))) => {
                        Stationless::List(toml_value(list))
                    }
                    (None, Some(value)) => Stationless::NotText(toml_value(value)),
                    (None, None) if is_default(key) && entry.is_table() => Stationless::Missing,
                    (None, None) if is_default(key) => Stationless::NotATable(toml_value(entry)),
                    (None, None) => return None,
                };
                Some((key.as_str(), why))
            })
            .collect()
    }

    /// Whether the file has a `favorites` that isn't a table, such as `favorites = 3`,
    /// `favorites = ["home"]` or `[[favorites]]`, so none of its favorites can be read:
    /// there may well be some in it, written the wrong way, which gets a note wherever
    /// favorites are read. It's kept with the rest, as read, and saving a favorite
    /// fails ([`Unwritable::FavoritesNotATable`]).
    #[must_use]
    pub fn favorites_not_a_table(&self) -> bool {
        self.rest.contains_key("favorites")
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
    /// any case, so the new favorite is the only one by that name (CLI-16). It's
    /// written in its own table if it has one station, or else as a list of them.
    pub fn add_favorite(&mut self, name: String, favorite: Favorite) {
        self.forget(&name);
        let entry = FavoriteEntry::new(name.clone(), &favorite);
        self.entries.insert(name.clone(), entry);
        self.favorites.insert(name, favorite);
    }

    /// Puts `stop` among the stations of the favorite `name`, which must be in
    /// lowercase (CLI-16): in place of the first of them that `same` says it updates,
    /// dropping any others that it does, or else after the last. A station it replaces
    /// goes whole, with what its entry held besides; everything else in the favorite's
    /// entry stays. Without a favorite of that name, it's saved as a favorite of
    /// `stop` alone, as [`Config::add_favorite`] saves one.
    ///
    /// A favorite of one station in its own table moves it into a list, with its
    /// fields kept as written, while the keys of its own table the reader doesn't know
    /// stay there; if it's left with one station, it's written in its own table again
    /// where nothing would be lost that way.
    pub fn put_station(&mut self, name: String, stop: Stop, same: impl Fn(&Stop) -> bool) -> Put {
        let (Some(favorite), Some(entry)) =
            (self.favorites.get_mut(&name), self.entries.get_mut(&name))
        else {
            self.add_favorite(name, Favorite::from(stop));
            return Put::New;
        };
        entry.list();
        let matching: Vec<usize> = (0..favorite.stations.len())
            .filter(|&index| same(&favorite.stations[index]))
            .collect();
        let fresh = StationEntry::Station {
            kept: toml::Table::new(),
            unknown: toml::Table::new(),
        };
        let put = if let Some((&first, others)) = matching.split_first() {
            for &other in others.iter().rev() {
                favorite.stations.remove(other);
                entry.remove_station(other);
            }
            favorite.stations[first] = stop;
            *entry.station_mut(first) = fresh;
            Put::Replaced {
                index: first,
                count: favorite.stations.len(),
            }
        } else {
            favorite.stations.push(stop);
            entry.stations.push(fresh);
            Put::Added {
                index: favorite.stations.len() - 1,
                count: favorite.stations.len(),
            }
        };
        entry.unlist();
        put
    }

    /// Removes the stations of the favorite `name`, which must be in lowercase, that
    /// are the `same` station, with what their entries held, unless that would leave
    /// it none (CLI-17). Everything else in the favorite's entry stays, entries of its
    /// list without a station included. A favorite left with one station is written
    /// in its own table again where nothing would be lost that way.
    ///
    /// Returns how many stations were removed: none if there's no such favorite, it
    /// has no such station, or no other.
    pub fn remove_station(&mut self, name: &str, same: impl Fn(&Stop) -> bool) -> usize {
        let (Some(favorite), Some(entry)) =
            (self.favorites.get_mut(name), self.entries.get_mut(name))
        else {
            return 0;
        };
        let matching: Vec<usize> = (0..favorite.stations.len())
            .filter(|&index| same(&favorite.stations[index]))
            .collect();
        if matching.is_empty() || matching.len() == favorite.stations.len() {
            return 0;
        }
        entry.list();
        for &index in matching.iter().rev() {
            favorite.stations.remove(index);
            entry.remove_station(index);
        }
        entry.unlist();
        matching.len()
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

/// What [`Config::put_station`] did with a station.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Put {
    /// There was no favorite of that name, so it saved one of the station alone.
    New,
    /// It added the station after the favorite's others.
    Added {
        /// Where it is among the favorite's stations, counted from 0.
        index: usize,
        /// How many stations the favorite has.
        count: usize,
    },
    /// It replaced a station of the favorite with it.
    Replaced {
        /// Where it is among the favorite's stations, counted from 0.
        index: usize,
        /// How many stations the favorite has.
        count: usize,
    },
}

/// Names a favorite can't have, because `subway <name>` runs a command instead (CFG-4).
pub const RESERVED_NAMES: [&str; 7] = [
    "show",
    "alerts",
    "follow",
    "search",
    "fav",
    "help",
    "completions",
];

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

/// The keys of a station's fields, in a favorite's own table or an entry of its
/// `stations`.
const FAVORITE_KEYS: [&str; 5] = ["station", "name", "lines", "direction", "walk"];

/// The key of a favorite's list of stations.
const STATIONS_KEY: &str = "stations";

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
            Some((favorite, mut parts)) if winners.get(&name) == Some(&key.as_str()) => {
                parts.key.clone_from(key);
                config.entries.insert(name.clone(), parts);
                config.favorites.insert(name, favorite);
            }
            _ => {
                config.skipped.insert(key.clone(), entry.clone());
            }
        }
    }
    config
}

/// The favorite in an entry of `[favorites]`, and what else the entry holds
/// ([`FavoriteEntry`], without its key), or `None` if it isn't a favorite: not a
/// table, or with neither a `station` string nor a `stations` list with a station in
/// it.
///
/// With a `stations` key, the favorite's stations are those of its entries that are
/// tables with a `station` string, and a station in the favorite's own table is
/// ignored; without one, the favorite is the station in its own table.
fn parse_favorite(entry: &toml::Value) -> Option<(Favorite, FavoriteEntry)> {
    let toml::Value::Table(entry) = entry else {
        return None;
    };
    let unknown = entry
        .iter()
        .filter(|(key, _)| !FAVORITE_KEYS.contains(&key.as_str()) && *key != STATIONS_KEY)
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let Some(list) = entry.get(STATIONS_KEY) else {
        let (stop, kept) = parse_stop(entry)?;
        let parts = FavoriteEntry {
            kept,
            unknown,
            ..FavoriteEntry::default()
        };
        return Some((Favorite::from(stop), parts));
    };
    let items = list.as_array().map_or(&[][..], Vec::as_slice);
    let mut stops = Vec::new();
    let mut stations = Vec::new();
    for item in items {
        let station = item.as_table().and_then(|table| {
            let (stop, kept) = parse_stop(table)?;
            let unknown = table
                .iter()
                .filter(|(key, _)| !FAVORITE_KEYS.contains(&key.as_str()))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            Some((stop, StationEntry::Station { kept, unknown }))
        });
        match station {
            Some((stop, station)) => {
                stops.push(stop);
                stations.push(station);
            }
            None => stations.push(StationEntry::Skipped(item.clone())),
        }
    }
    if stops.is_empty() {
        return None;
    }
    // The list wins, so a station in the favorite's own table is ignored, and kept as
    // it was.
    let kept = entry
        .iter()
        .filter(|(key, _)| FAVORITE_KEYS.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let parts = FavoriteEntry {
        key: String::new(),
        listed: true,
        kept,
        unknown,
        stations,
    };
    Some((Favorite { stations: stops }, parts))
}

/// Whether an entry left out of a `stations` list has a station too long to look up.
fn has_long_station(entry: &toml::Value) -> bool {
    entry
        .get("station")
        .and_then(toml::Value::as_str)
        .is_some_and(query_too_long)
}

/// The station in a favorite's own table, or an entry of its `stations`, and the
/// fields in it whose values aren't what the station's would be written as
/// ([`FavoriteEntry::kept`]), or `None` if it has no `station` string or it's too long.
fn parse_stop(entry: &toml::Table) -> Option<(Stop, toml::Table)> {
    let Some(toml::Value::String(station)) = entry.get("station") else {
        return None;
    };
    if query_too_long(station) {
        return None;
    }
    let lines = match entry.get("lines") {
        Some(toml::Value::Array(items)) => items.iter().filter_map(text_of).collect(),
        Some(value) => text_of(value).into_iter().collect(),
        None => Vec::new(),
    };
    let direction = match entry.get("direction") {
        // A typo shouldn't lose the favorite: show both directions instead, with a
        // warning ([`FavoriteProblems::invalid_directions`]).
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
    Some((stop, kept))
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

/// How many bytes long the file that replaces one `old_len` bytes long may be
/// ([`MAX_GROWTH`]).
fn growth_limit(old_len: u64) -> usize {
    let limit = old_len
        .saturating_mul(MAX_GROWTH)
        .saturating_add(GROWTH_ALLOWANCE);
    usize::try_from(limit).unwrap_or(usize::MAX)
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
                .all(|((a, x), (b, y))| a == b && x.same_as(y))
            && same_table(&self.skipped, &other.skipped)
            && same_table(&self.rest, &other.rest)
    }
}

impl FavoriteEntry {
    /// Whether `self` and `other` say the same: the same key and form, and the same
    /// values kept, unknown keys and entries of `stations` ([`same_table`]).
    fn same_as(&self, other: &FavoriteEntry) -> bool {
        self.key == other.key
            && self.listed == other.listed
            && same_table(&self.kept, &other.kept)
            && same_table(&self.unknown, &other.unknown)
            && self.stations.len() == other.stations.len()
            && self
                .stations
                .iter()
                .zip(&other.stations)
                .all(|pair| match pair {
                    (
                        StationEntry::Station { kept, unknown },
                        StationEntry::Station {
                            kept: other_kept,
                            unknown: other_unknown,
                        },
                    ) => same_table(kept, other_kept) && same_table(unknown, other_unknown),
                    (StationEntry::Skipped(a), StationEntry::Skipped(b)) => same_value(a, b),
                    _ => false,
                })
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
    let old_len = std::fs::metadata(path).map_or(0, |metadata| metadata.len());
    let Some(text) = toml_within(config, growth_limit(old_len)) else {
        return Err(not_rewritten(Unwritable::TooBig));
    };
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
/// empty ones, then anything else the entry held, and a blank line after each; or for
/// a favorite that lists its stations, a `[[favorites."name".stations]]` table for
/// each, written the same way (`push_favorite`). A file with only favorites of one
/// station is written as before there was anything else, so files written by earlier
/// releases are written back the same.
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
    // No text is longer than the longest there can be.
    toml_within(config, usize::MAX).unwrap_or_default()
}

/// The text of the config file for `config`, as [`config_to_toml`] writes it, if it's
/// at most `limit` bytes long; `None` otherwise. It stops writing as soon as the text
/// is too long, so a file whose tables would make it many times longer, since each
/// header repeats its table's whole path, never takes more memory than `limit`.
fn toml_within(config: &Config, limit: usize) -> Option<String> {
    let mut lines = Writing {
        lines: Vec::new(),
        // The text has a newline between lines, so one more than the lines.
        len: 0,
        limit: limit.saturating_add(1),
    };
    lines.push(HEADER.to_owned());
    lines.push(String::new());
    push_rest(&mut lines, &config.rest);
    push_favorites(&mut lines, config);
    (!lines.full()).then(|| lines.lines.join("\n"))
}

/// The config file being written ([`toml_within`]): its lines, and how long they are,
/// up to a limit.
struct Writing {
    /// The lines so far, without their newlines; none are added once they're too
    /// long.
    lines: Vec<String>,
    /// How many bytes the lines added take, each with its newline, whether they were
    /// kept or not.
    len: usize,
    /// How many bytes they may take, newlines included.
    limit: usize,
}

impl Writing {
    /// Adds `line`, unless the lines are too long, now or with it.
    fn push(&mut self, line: String) {
        self.len = self.len.saturating_add(line.len() + 1);
        if !self.full() {
            self.lines.push(line);
        }
    }

    /// Adds each of `lines`, as [`Writing::push`] does.
    fn extend(&mut self, lines: impl IntoIterator<Item = String>) {
        for line in lines {
            self.push(line);
        }
    }

    /// Whether the lines are longer than the limit, so the rest needn't be written.
    fn full(&self) -> bool {
        self.len > self.limit
    }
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
fn push_favorites(lines: &mut Writing, config: &Config) {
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
                let entry = entry
                    .cloned()
                    .unwrap_or_else(|| FavoriteEntry::new(key.to_owned(), favorite));
                push_favorite(lines, &path, favorite, &entry);
            }
            Entry::Skipped(table) => push_table(lines, &path, table),
        }
    }
}

/// Adds the lines for `favorite`, written as `entry`, at the dotted key `path`, to
/// `lines`.
///
/// A favorite whose station is in its own table gets its header, then its fields
/// ([`push_fields`]), then the values of the keys the reader doesn't know that aren't
/// tables, and a blank line; then those that are tables, as [`push_table`] writes
/// them.
///
/// A favorite that lists its stations gets the same for its own table, with the
/// fields it ignores as they were read, but only if there's anything in it, since the
/// list's headers create it. Then each entry of the list, as an array of tables, each
/// under its own `[[path.stations]]` header, written as a favorite's own table is, or
/// as read if it isn't a station. If an entry isn't a table at all, an array of tables
/// can't hold it, so the whole list is written inline in the favorite's own table
/// instead, `stations = [...]`, which reads as the same values.
fn push_favorite(lines: &mut Writing, path: &[String], favorite: &Favorite, entry: &FavoriteEntry) {
    if lines.full() {
        return;
    }
    let unknown = &entry.unknown;
    if !entry.listed {
        lines.push(format!("[{}]", path.join(".")));
        push_fields(lines, &favorite.stations[0], &entry.kept, unknown);
        lines.push(String::new());
        push_inner_tables(lines, path, unknown);
        return;
    }
    let mut own = Vec::new();
    for key in FAVORITE_KEYS {
        if let Some(value) = entry.kept.get(key) {
            own.push(format!("{key} = {}", toml_value(value)));
        }
    }
    let inline = entry
        .stations
        .iter()
        .any(|station| matches!(station, StationEntry::Skipped(value) if !value.is_table()));
    let mut stops = favorite.stations.iter();
    if inline {
        let items = entry
            .stations
            .iter()
            .map(|station| match station {
                StationEntry::Station { kept, unknown } => {
                    let stop = stops.next().expect("a station for each station entry");
                    toml::Value::Table(station_table(stop, kept, unknown))
                }
                StationEntry::Skipped(value) => value.clone(),
            })
            .collect();
        own.push(format!(
            "{STATIONS_KEY} = {}",
            toml_value(&toml::Value::Array(items))
        ));
    }
    for (key, value) in unknown {
        if !value.is_table() {
            own.push(format!("{} = {}", toml_key(key), toml_value(value)));
        }
    }
    if !own.is_empty() {
        lines.push(format!("[{}]", path.join(".")));
        lines.extend(own);
        lines.push(String::new());
    }
    push_inner_tables(lines, path, unknown);
    if inline {
        return;
    }
    let mut list_path = path.to_vec();
    list_path.push(STATIONS_KEY.to_owned());
    for station in &entry.stations {
        if lines.full() {
            return;
        }
        lines.push(format!("[[{}]]", list_path.join(".")));
        match station {
            StationEntry::Station { kept, unknown } => {
                let stop = stops.next().expect("a station for each station entry");
                push_fields(lines, stop, kept, unknown);
                lines.push(String::new());
                push_inner_tables(lines, &list_path, unknown);
            }
            StationEntry::Skipped(value) => {
                let table = value.as_table().expect("only tables when not inline");
                for (key, value) in table {
                    if !value.is_table() {
                        lines.push(format!("{} = {}", toml_key(key), toml_value(value)));
                    }
                }
                lines.push(String::new());
                push_inner_tables(lines, &list_path, table);
            }
        }
    }
}

/// Adds the lines for the fields of a favorite's station, `stop`, to `lines`, in the
/// order station, name, lines, direction, walk, each as [kept](FavoriteEntry::kept)
/// in `kept`, or else from `stop`, leaving out empty ones; then the values of the
/// keys in `unknown` that aren't tables.
fn push_fields(lines: &mut Writing, stop: &Stop, kept: &toml::Table, unknown: &toml::Table) {
    for (key, value) in favorite_fields(stop) {
        if let Some(value) = kept.get(key).or(value.as_ref()) {
            lines.push(format!("{key} = {}", toml_value(value)));
        }
    }
    for (key, value) in unknown {
        if !value.is_table() {
            lines.push(format!("{} = {}", toml_key(key), toml_value(value)));
        }
    }
}

/// Adds the lines for the values in `table` that are tables to `lines`, each at the
/// dotted key `path` and its key, as [`push_table`] writes them.
fn push_inner_tables(lines: &mut Writing, path: &[String], table: &toml::Table) {
    for (key, value) in table {
        if let toml::Value::Table(inner) = value {
            let mut inner_path = path.to_vec();
            inner_path.push(toml_key(key));
            push_table(lines, &inner_path, inner);
        }
    }
}

/// A favorite's station, `stop`, as the table [`push_fields`] writes for it, with the
/// fields `kept` as written and the `unknown` keys.
fn station_table(stop: &Stop, kept: &toml::Table, unknown: &toml::Table) -> toml::Table {
    let mut table = unknown.clone();
    for (key, value) in favorite_fields(stop) {
        if let Some(value) = kept.get(key).cloned().or(value) {
            table.insert(key.to_owned(), value);
        }
    }
    table
}

/// Adds the lines for `rest`, the top-level keys other than `favorites`, to `lines`,
/// in the [`config_to_toml`] layout.
///
/// Values that aren't tables come first, each as `key = value`, since TOML puts
/// everything after a table's header in that table; then a blank line, if there were
/// any. Then each table, by [`push_table`]. Keys are in sorted order, as the parser
/// keeps them.
fn push_rest(lines: &mut Writing, rest: &toml::Table) {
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
fn push_table(lines: &mut Writing, path: &[String], table: &toml::Table) {
    if lines.full() {
        return;
    }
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

    /// The `walk` of the favorite `name` in `config` that isn't valid, as TOML, if its
    /// first station has one.
    fn invalid_walk(config: &Config, name: &str) -> Option<String> {
        let problems = config.favorite_problems(name);
        let (station, value) = problems.invalid_walks.into_iter().next()?;
        assert_eq!(station, 0, "{name}");
        Some(value)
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
            "follow",
            "search",
            "fav",
            "help",
            "completions",
            "Follow",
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
    /// with a list of stations none of which has a `station`, one whose station isn't a
    /// string, and two entries whose names differ only in case.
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
        assert_eq!(growth_limit(0), 64 * 1024);
        assert_eq!(growth_limit(1000), 16_000 + 64 * 1024);
        assert_eq!(growth_limit(u64::MAX), usize::MAX);
    }

    /// CFG-5: a favorite with a long name listing many stations, which this layout
    /// writes with a header each repeating the name, isn't rewritten either, and the
    /// text is never built past the limit: the writing stops as soon as it's too long,
    /// keeping no more than the limit allows. Exactly at the limit, it's written.
    #[test]
    fn too_big_stops_writing() {
        let long = "k".repeat(1000);
        let stations = vec!["{ station = \"L08\" }"; 2000].join(", ");
        let text = format!("[favorites.\"{long}\"]\nstations = [{stations}]\n");
        let config = parse_config(&text).unwrap();
        assert_eq!(config.favorites.len(), 1);
        refused(&text, &config, Unwritable::TooBig);

        let full = config_to_toml(&config);
        assert!(full.len() > 16 * text.len() + 64 * 1024, "{}", full.len());
        assert_eq!(
            toml_within(&config, full.len()).as_deref(),
            Some(full.as_str())
        );
        assert_eq!(toml_within(&config, full.len() - 1), None);
        // It stops at the first header past the limit, whatever comes after.
        let mut lines = Writing {
            lines: Vec::new(),
            len: 0,
            limit: 100,
        };
        push_favorites(&mut lines, &config);
        assert!(lines.full());
        assert!(lines.lines.iter().map(|line| line.len() + 1).sum::<usize>() <= 100);
        assert!(lines.len < 100 + 2 * (long.len() + 30), "{}", lines.len);
    }

    /// CFG-5: tables outside `[favorites]` stop being written as soon as the text is
    /// too long too: a table with a long name holding many tables, each of whose
    /// headers repeats it, adds no more than the first header past the limit.
    #[test]
    fn too_big_stops_writing_tables() {
        let long = "k".repeat(1000);
        let mut text = format!("[{long}]\n");
        for i in 0..2000 {
            writeln!(text, "t{i}.x = 1").unwrap();
        }
        let config = parse_config(&text).unwrap();
        let mut writing = Writing {
            lines: Vec::new(),
            len: 0,
            limit: 100,
        };
        push_rest(&mut writing, &config.rest);
        assert!(writing.full());
        assert!(writing.lines.len() < 3, "{:?}", writing.lines);
        assert!(writing.len < 100 + 2 * (long.len() + 30), "{}", writing.len);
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

    /// CFG-2: a `favorites` that isn't a table, whatever it is instead, is told apart
    /// from one that's missing or empty, which only means no favorites yet, so the
    /// commands can say why there are none. The settings still read.
    #[test]
    fn favorites_that_arent_a_table() {
        for text in [
            "favorites = 3\n",
            "favorites = [\"home\"]\n",
            "favorites = \"home\"\n",
            "[[favorites]]\nname = \"home\"\nstation = \"L08\"\n",
            "[settings]\nwindow = 20\n\n[[favorites]]\nstation = \"L08\"\n",
        ] {
            let config = parse_config(text).unwrap();
            assert!(config.favorites_not_a_table(), "{text}");
            assert_eq!(config.favorites, Favorites::new(), "{text}");
        }
        let config = parse_config("favorites = 3\n\n[settings]\nwindow = 20\n").unwrap();
        assert!(config.favorites_not_a_table());
        assert_eq!(config.settings().window, Some(20));
        for text in [
            "",
            "[favorites]\n",
            "favorites = {}\n",
            "[settings]\nwindow = 20\n",
            "[favorites.home]\nstation = \"L08\"\n",
            "[favorites]\nhome = 3\n",
        ] {
            let config = parse_config(text).unwrap();
            assert!(!config.favorites_not_a_table(), "{text}");
        }
        assert!(!Config::default().favorites_not_a_table());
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

    /// The messages of a file left as it was when a station couldn't be saved in a
    /// favorite or removed from it say so, and to change the favorite's table by hand.
    #[test]
    fn not_rewritten_station_messages() {
        let path = Path::new("/home/me/.config/subway/config.toml");
        let error = |reason, change| ConfigError::NotRewritten {
            path: path.to_owned(),
            reason,
            change,
        };
        for (error, expected) in [
            (
                error(
                    Unwritable::TooDeep,
                    Some(Change::AddStation("commute".to_owned())),
                ),
                "Couldn't save the station in commute: /home/me/.config/subway/config.toml \
                 wouldn't read the same written back, since its tables are nested too deeply, \
                 so the file is left as it was. Add it to [favorites.commute] by hand instead.",
            ),
            (
                error(
                    Unwritable::FavoritesNotATable,
                    Some(Change::AddStation("commute".to_owned())),
                ),
                "Couldn't save the station in commute: favorites in \
                 /home/me/.config/subway/config.toml isn't a table of favorites, so the file \
                 is left as it was. Make favorites a table, with [favorites.commute] in it, by \
                 hand instead.",
            ),
            (
                error(
                    Unwritable::TooBig,
                    Some(Change::RemoveStation {
                        key: "Commute".to_owned(),
                        station: "Nassau Av".to_owned(),
                    }),
                ),
                "Couldn't remove Nassau Av from Commute: /home/me/.config/subway/config.toml \
                 would grow more than 16 times bigger written back, since a table in it with a \
                 long name holds many tables, so the file is left as it was. Remove it from \
                 [favorites.Commute] by hand instead.",
            ),
        ] {
            assert_eq!(error.to_string(), expected);
        }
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
    /// [`FavoriteProblems::invalid_walks`] gives, as TOML and escaped, for the note, and
    /// is written back as it was, so the file reads the same. A favorite without a
    /// walking time has no `walk` written.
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
            .map(|name| invalid_walk(&config, name))
            .collect();
        let expected: Vec<Option<String>> = entries
            .iter()
            .map(|&(name, walk)| ("defghij".contains(name)).then(|| walk.to_owned()))
            .chain([None])
            .collect();
        assert_eq!(invalid, expected);
        assert_eq!(invalid_walk(&config, "gone"), None);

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
        assert_eq!(invalid_walk(&read, "h").as_deref(), Some("\"\\u001b[2J\""));
    }

    /// CFG-2, CFG-5: a `direction` that [`direction::parse`] reads, in any case and
    /// with spaces around it, is the favorite's direction, or both for `both`, and
    /// isn't a problem, even though anything but `N` and `S` is kept as written. One
    /// it doesn't read, misspelled, empty or of the wrong type, means both, is what
    /// [`FavoriteProblems::invalid_directions`] gives, as TOML and escaped, for the
    /// note, with the index of its station in a list, and is written back as it was,
    /// so the file reads the same.
    #[test]
    fn unreadable_directions() {
        let entries = [
            ("a", "\"N\"", Some(Direction::North)),
            ("b", "\"up\"", Some(Direction::North)),
            ("c", "\" Uptown \"", Some(Direction::North)),
            ("d", "\"down\"", Some(Direction::South)),
            ("e", "\"both\"", None),
            ("f", "\"nroth\"", None),
            ("g", "\"northbound\"", None),
            ("h", "\"\"", None),
            ("i", "1", None),
            ("j", "[\"N\"]", None),
            ("k", "\"\\u001b[2J\"", None),
        ];
        let mut text = String::new();
        for (name, direction, _) in entries {
            writeln!(
                text,
                "[favorites.{name}]\nstation = \"L08\"\ndirection = {direction}"
            )
            .unwrap();
        }
        text.push_str(
            "[[favorites.list.stations]]\nstation = \"L08\"\ndirection = \"S\"\n\
             [[favorites.list.stations]]\nstation = \"G28\"\ndirection = true\n",
        );
        let mut config = parse_config(&text).unwrap();
        for (name, direction, expected) in entries {
            assert_eq!(
                config.favorites[name].stations[0].direction, expected,
                "{direction}"
            );
            let invalid = config.favorite_problems(name).invalid_directions;
            if "fghijk".contains(name) {
                assert_eq!(invalid, [(0, direction.to_owned())], "{direction}");
            } else {
                assert_eq!(config.favorite_problems(name), FavoriteProblems::default());
            }
        }
        assert_eq!(config.favorites["list"].stations[1].direction, None);
        assert_eq!(
            config.favorite_problems("list").invalid_directions,
            [(1, "true".to_owned())]
        );

        config.add_favorite("z".to_owned(), at("L03"));
        let written = round_trip_text(&config);
        for (name, direction, _) in entries {
            let entry =
                format!("[favorites.\"{name}\"]\nstation = \"L08\"\ndirection = {direction}\n\n");
            assert!(written.contains(&entry), "{entry}: {written}");
        }
        assert!(
            written
                .contains("[[favorites.\"list\".stations]]\nstation = \"G28\"\ndirection = true\n"),
            "{written}"
        );
        let read = parse_config(&written).unwrap();
        assert!(read.same_as(&config));
        assert_eq!(
            read.favorite_problems("k").invalid_directions,
            [(0, "\"\\u001b[2J\"".to_owned())]
        );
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
        assert_eq!(invalid_walk(&config, "work").as_deref(), Some("90"));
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

    /// A favorite of several stations, `commute`: Bedford Av for the L towards
    /// Manhattan, 6 minutes away, and Nassau Av, by name, for the G.
    fn commute() -> Favorite {
        Favorite {
            stations: vec![
                Stop {
                    station: "L08".to_owned(),
                    name: "Bedford Av".to_owned(),
                    lines: vec!["L".to_owned()],
                    direction: Some(Direction::North),
                    walk: Some(6),
                },
                Stop {
                    lines: vec!["G".to_owned()],
                    ..stop("nassau av")
                },
            ],
        }
    }

    /// CFG-2: a favorite's `stations` are its stations, in order, each read as a
    /// favorite's own table is, with its own walking time; any number of them.
    #[test]
    fn several_stations() {
        let text = "[[favorites.Commute.stations]]\nstation = \"L08\"\nname = \"Bedford Av\"\n\
                    lines = [\"l\"]\ndirection = \"up\"\nwalk = 6\n\n\
                    [[favorites.Commute.stations]]\nstation = \"nassau av\"\nlines = \"G\"\n";
        let config = parse_config(text).unwrap();
        assert_eq!(
            config.favorites,
            Favorites::from([("commute".to_owned(), commute())])
        );
        assert_eq!(config.key("commute"), "Commute");
        assert_eq!(
            config.favorite_problems("commute"),
            FavoriteProblems::default()
        );
        assert_eq!(config.stationless(), []);

        // There's no limit on how many.
        let mut text = String::new();
        for i in 0..100 {
            writeln!(text, "[[favorites.many.stations]]\nstation = \"S{i}\"").unwrap();
        }
        let config = parse_config(&text).unwrap();
        let stations: Vec<&str> = config.favorites["many"]
            .stations
            .iter()
            .map(|stop| stop.station.as_str())
            .collect();
        assert_eq!(stations.len(), 100);
        assert_eq!(stations[99], "S99");
        round_trip_text(&config);
    }

    /// CFG-5: a favorite of several stations is written as a list, one table each, in
    /// order, with each station's fields in the usual order; one of one station is
    /// written in its own table, as always. Each reads back as it was.
    #[test]
    fn several_stations_written() {
        let favorites = Favorites::from([
            ("commute".to_owned(), commute()),
            ("home".to_owned(), at("L08")),
        ]);
        let config = Config::from(favorites.clone());
        assert_eq!(
            round_trip_text(&config),
            "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\n\
             [[favorites.\"commute\".stations]]\n\
             station = \"L08\"\nname = \"Bedford Av\"\nlines = [\"L\"]\ndirection = \"N\"\nwalk = 6\n\n\
             [[favorites.\"commute\".stations]]\n\
             station = \"nassau av\"\nlines = [\"G\"]\n\n\
             [favorites.\"home\"]\nstation = \"L08\"\n"
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        save_favorites(&path, &favorites).unwrap();
        assert_eq!(load_favorites(&path).unwrap(), favorites);
    }

    /// CFG-5: what each station of a list holds besides its fields is kept with it,
    /// in its place: keys the reader doesn't know, tables among them, and values of its
    /// fields it wouldn't be written with, a `walk` that isn't valid included, which
    /// leaves that station alone without a walking time. So is what the favorite's own
    /// table holds besides the list. A list of one station stays a list.
    #[test]
    fn several_stations_keep_what_they_hold() {
        let text = "[favorites.commute]\ncolor = \"red\"\n\n[favorites.commute.extra]\nx = 1\n\n\
                    [[favorites.commute.stations]]\nstation = \"L08\"\nwalk = 90\nplatform = \"front\"\n\n\
                    [favorites.commute.stations.exit]\nside = \"east\"\n\n\
                    [[favorites.commute.stations]]\nstation = \"G28\"\ndirection = \"sideways\"\nwalk = 4\n\n\
                    [[favorites.single.stations]]\nstation = \"635\"\n";
        let mut config = parse_config(text).unwrap();
        let walks: Vec<Option<u32>> = config.favorites["commute"]
            .stations
            .iter()
            .map(|stop| stop.walk)
            .collect();
        assert_eq!(walks, [None, Some(4)]);
        assert_eq!(config.favorites["commute"].stations[1].direction, None);
        assert_eq!(
            config.favorite_problems("commute").invalid_walks,
            [(0, "90".to_owned())]
        );
        assert_eq!(config.favorites["single"], at("635"));
        config.add_favorite("work".to_owned(), at("R20"));
        let written = round_trip_text(&config);
        assert_eq!(
            written,
            "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\n\
             [favorites.\"commute\"]\ncolor = \"red\"\n\n\
             [favorites.\"commute\".extra]\nx = 1\n\n\
             [[favorites.\"commute\".stations]]\nstation = \"L08\"\nwalk = 90\nplatform = \"front\"\n\n\
             [favorites.\"commute\".stations.exit]\nside = \"east\"\n\n\
             [[favorites.\"commute\".stations]]\nstation = \"G28\"\ndirection = \"sideways\"\nwalk = 4\n\n\
             [[favorites.\"single\".stations]]\nstation = \"635\"\n\n\
             [favorites.\"work\"]\nstation = \"R20\"\n"
        );
        let values = |text: &str| {
            let mut table = text.parse::<toml::Table>().unwrap();
            table["favorites"].as_table_mut().unwrap().remove("work");
            table
        };
        assert_eq!(values(&written), values(text));
    }

    /// CFG-2, CFG-5: a favorite with both forms, a list and a station in its own table,
    /// shows the list, and the fields in its own table are ignored, with a warning, and
    /// kept as they were. Entries of the list without a station are left out, with a
    /// warning, and kept in their place: as tables of the list, or if one isn't a
    /// table, in a list written inline.
    #[test]
    fn several_stations_with_what_they_ignore() {
        let text = "[favorites.both]\nstation = \"635\"\nwalk = 3\nname = 1\n\n\
                    [[favorites.both.stations]]\nstation = \"L08\"\n\n\
                    [[favorites.both.stations]]\nstop = \"G28\"\n\n\
                    [favorites.both.stations.inner]\nx = 1\n\n\
                    [[favorites.both.stations]]\nstation = \"R20\"\n\n\
                    [favorites.inline]\nstations = [\"L08\", { station = \"G28\", lines = [\"g\"] }, 3]\n";
        let config = parse_config(text).unwrap();
        assert_eq!(
            config.favorites["both"],
            Favorite {
                stations: vec![stop("L08"), stop("R20")]
            }
        );
        assert_eq!(
            config.favorite_problems("both"),
            FavoriteProblems {
                ignored: vec!["station", "name", "walk"],
                skipped_stations: 1,
                long_stations: 0,
                invalid_walks: Vec::new(),
                invalid_directions: Vec::new(),
            }
        );
        assert_eq!(
            config.favorites["inline"],
            Favorite::from(Stop {
                lines: vec!["G".to_owned()],
                ..stop("G28")
            })
        );
        assert_eq!(config.favorite_problems("inline").skipped_stations, 2);
        let written = round_trip_text(&config);
        assert_eq!(
            written,
            "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\n\
             [favorites.\"both\"]\nstation = \"635\"\nname = 1\nwalk = 3\n\n\
             [[favorites.\"both\".stations]]\nstation = \"L08\"\n\n\
             [[favorites.\"both\".stations]]\nstop = \"G28\"\n\n\
             [favorites.\"both\".stations.inner]\nx = 1\n\n\
             [[favorites.\"both\".stations]]\nstation = \"R20\"\n\n\
             [favorites.\"inline\"]\nstations = [\"L08\", { lines = [\"g\"], station = \"G28\" }, 3]\n"
        );
        let values = |text: &str| text.parse::<toml::Table>().unwrap();
        assert_eq!(values(&written), values(text));
    }

    /// CFG-2, CFG-5: a favorite whose `stations` has no station, empty, not a list, or
    /// with no entry that has one, isn't a favorite, even with a station in its own
    /// table: it's skipped, kept as it was, and named by `stationless`, for the
    /// warning. So is one whose `station` isn't text, with the value. Entries skipped
    /// for anything else aren't named.
    #[test]
    fn stations_without_a_station() {
        let text = "[favorites.empty]\nstations = []\n\n\
                    [favorites.flat]\nstation = \"L08\"\nstations = []\n\n\
                    [favorites.Odd]\nstations = \"L08\"\n\n\
                    [favorites.stops]\nstations = [{ stop = \"L08\" }]\n\n\
                    [favorites.nostation]\nname = \"x\"\n\n\
                    [favorites.number]\nstation = 5\n\n\
                    [favorites.list]\nstation = [\"L\\u001b08\"]\n\n\
                    [favorites.ok]\nstation = \"L08\"\n\n\
                    [favorites.OK]\nstation = \"635\"\n";
        let config = parse_config(text).unwrap();
        assert_eq!(
            config.favorites,
            Favorites::from([("ok".to_owned(), at("L08"))])
        );
        assert_eq!(
            config.stationless(),
            [
                ("Odd", Stationless::EmptyList),
                ("empty", Stationless::EmptyList),
                ("flat", Stationless::EmptyList),
                ("list", Stationless::List("[\"L\\u001b08\"]".to_owned())),
                ("number", Stationless::NotText("5".to_owned())),
                ("stops", Stationless::EmptyList),
            ]
        );
        let values = |text: &str| text.parse::<toml::Table>().unwrap();
        assert_eq!(values(&round_trip_text(&config)), values(text));
        // Saving a favorite of that name replaces it.
        let mut config = config;
        config.add_favorite("empty".to_owned(), at("635"));
        config.add_favorite("number".to_owned(), at("635"));
        let keys: Vec<&str> = config.stationless().iter().map(|(key, _)| *key).collect();
        assert_eq!(keys, ["Odd", "flat", "list", "stops"]);
    }

    /// CFG-5: a file written by 0.2.0, which didn't read `stations`, has it as a key it
    /// didn't know, written inline, in a favorite with a station of its own, or in an
    /// entry it skipped for having none. Both now read as favorites of the stations in
    /// the list, the first with a warning that its own station is ignored, and are
    /// written back as lists of tables: the same values in another layout.
    #[test]
    fn stations_kept_by_an_earlier_release() {
        let older = "[favorites.\"home\"]\nstation = \"L08\"\nstations = [{ station = \"635\", walk = 3 }, \
                     { station = \"R20\" }]\n\n\
                     [favorites.\"office\"]\nstations = [{ station = \"G28\", zone = 1 }, { station = \"A32\" }]\n";
        let config = parse_config(older).unwrap();
        let listed = |first: &str| Favorite {
            stations: vec![
                Stop {
                    walk: (first == "635").then_some(3),
                    ..stop(first)
                },
                stop(if first == "635" { "R20" } else { "A32" }),
            ],
        };
        assert_eq!(
            config.favorites,
            Favorites::from([
                ("home".to_owned(), listed("635")),
                ("office".to_owned(), listed("G28")),
            ])
        );
        assert_eq!(config.favorite_problems("home").ignored, ["station"]);
        assert_eq!(
            config.favorite_problems("office"),
            FavoriteProblems::default()
        );
        let written = round_trip_text(&config);
        assert!(
            written.ends_with(
                "[favorites.\"home\"]\nstation = \"L08\"\n\n\
                 [[favorites.\"home\".stations]]\nstation = \"635\"\nwalk = 3\n\n\
                 [[favorites.\"home\".stations]]\nstation = \"R20\"\n\n\
                 [[favorites.\"office\".stations]]\nstation = \"G28\"\nzone = 1\n\n\
                 [[favorites.\"office\".stations]]\nstation = \"A32\"\n"
            ),
            "{written}"
        );
        let values = |text: &str| text.parse::<toml::Table>().unwrap();
        assert_eq!(values(&written), values(older));
    }

    /// The station `station` of a favorite, as [`Config::put_station`] compares them.
    fn same_as_station(station: &str) -> impl Fn(&Stop) -> bool + '_ {
        move |saved: &Stop| saved.station == station
    }

    /// CLI-16: putting a station in a favorite of one, in its own table, moves that one
    /// into a list, its fields kept as written with it, while the keys of the
    /// favorite's own table the reader doesn't know stay there; a station more goes
    /// after the last. Without such a favorite, it's saved as a favorite of one.
    #[test]
    fn put_station_appends() {
        let mut config = parse_config(
            "[favorites.commute]\nstation = \"L08\"\ndirection = \"uptown\"\ncolor = \"red\"\n\n\
             [favorites.commute.extra]\nx = 1\n",
        )
        .unwrap();
        let nassau = Stop {
            lines: vec!["G".to_owned()],
            walk: Some(4),
            ..stop("G28")
        };
        assert_eq!(
            config.put_station("commute".to_owned(), nassau.clone(), same_as_station("G28")),
            Put::Added { index: 1, count: 2 }
        );
        assert_eq!(
            config.put_station("commute".to_owned(), stop("635"), same_as_station("635")),
            Put::Added { index: 2, count: 3 }
        );
        assert_eq!(
            config.favorites["commute"].stations[1..],
            [nassau, stop("635")]
        );
        assert_eq!(
            round_trip_text(&config),
            "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\n\
             [favorites.\"commute\"]\ncolor = \"red\"\n\n\
             [favorites.\"commute\".extra]\nx = 1\n\n\
             [[favorites.\"commute\".stations]]\nstation = \"L08\"\ndirection = \"uptown\"\n\n\
             [[favorites.\"commute\".stations]]\nstation = \"G28\"\nlines = [\"G\"]\nwalk = 4\n\n\
             [[favorites.\"commute\".stations]]\nstation = \"635\"\n"
        );

        assert_eq!(
            config.put_station("new".to_owned(), stop("A32"), same_as_station("A32")),
            Put::New
        );
        assert_eq!(config.favorites["new"], at("A32"));
        assert!(!config.entries["new"].listed);
    }

    /// CLI-16: putting a station that's one of a favorite's already replaces it whole,
    /// in its place, without what its entry held besides, and drops any others that
    /// are the same station; entries without a station, and the rest, stay. A
    /// favorite left with one station goes back to its own table where it can.
    #[test]
    fn put_station_replaces() {
        let text = "[[favorites.commute.stations]]\nstation = \"L08\"\nwalk = 90\nplatform = 1\n\n\
                    [[favorites.commute.stations]]\nstop = \"x\"\n\n\
                    [[favorites.commute.stations]]\nstation = \"G28\"\n\n\
                    [[favorites.commute.stations]]\nstation = \"L08\"\nlines = [\"L\"]\n";
        let mut config = parse_config(text).unwrap();
        let bedford = Stop {
            walk: Some(6),
            ..stop("L08")
        };
        assert_eq!(
            config.put_station(
                "commute".to_owned(),
                bedford.clone(),
                same_as_station("L08")
            ),
            Put::Replaced { index: 0, count: 2 }
        );
        assert_eq!(
            config.favorites["commute"].stations,
            [bedford.clone(), stop("G28")]
        );
        assert_eq!(
            config.favorite_problems("commute"),
            FavoriteProblems {
                skipped_stations: 1,
                ..FavoriteProblems::default()
            }
        );
        assert!(round_trip_text(&config).ends_with(
            "[[favorites.\"commute\".stations]]\nstation = \"L08\"\nwalk = 6\n\n\
             [[favorites.\"commute\".stations]]\nstop = \"x\"\n\n\
             [[favorites.\"commute\".stations]]\nstation = \"G28\"\n"
        ));

        // A list of one station, replaced, goes to its own table, as the favorite's
        // other keys do, unless its own table has station fields the list overrides.
        for (text, listed) in [
            (
                "[[favorites.one.stations]]\nstation = \"L08\"\nzone = 1\n",
                false,
            ),
            (
                "[favorites.one]\nzone = 2\n[[favorites.one.stations]]\nstation = \"L08\"\n",
                false,
            ),
            (
                "[favorites.one]\nstation = \"635\"\n[[favorites.one.stations]]\nstation = \"L08\"\n",
                true,
            ),
        ] {
            let mut config = parse_config(text).unwrap();
            config.put_station("one".to_owned(), bedford.clone(), same_as_station("L08"));
            assert_eq!(config.entries["one"].listed, listed, "{text}");
            round_trip_text(&config);
        }
        let mut config = parse_config("[favorites.one]\nstation = \"L08\"\nzone = 1\n").unwrap();
        config.put_station("one".to_owned(), bedford.clone(), same_as_station("L08"));
        assert_eq!(
            round_trip_text(&config),
            "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\n\
             [favorites.\"one\"]\nstation = \"L08\"\nwalk = 6\nzone = 1\n"
        );
    }

    /// CLI-17: removing a station removes every entry of it from the favorite's list,
    /// with what they held, and keeps the rest, entries without a station included; a
    /// favorite left with one station goes to its own table where nothing is lost,
    /// its unknown keys with it. Nothing is removed without such a favorite or
    /// station, or if it would leave the favorite none.
    #[test]
    fn remove_station() {
        let text = "[favorites.commute]\ncolor = \"red\"\n\n\
                    [[favorites.commute.stations]]\nstation = \"L08\"\nwalk = 90\n\n\
                    [[favorites.commute.stations]]\nstation = \"G28\"\nzone = 1\n\n\
                    [[favorites.commute.stations]]\nstation = \"L08\"\nlines = [\"L\"]\n";
        let mut config = parse_config(text).unwrap();
        let original = config.clone();
        assert_eq!(config.remove_station("gone", same_as_station("L08")), 0);
        assert_eq!(config.remove_station("commute", same_as_station("635")), 0);
        assert_eq!(config, original);
        // Nor does a list of one go to its own table when nothing is removed.
        let single = parse_config("[[favorites.c.stations]]\nstation = \"L08\"\n").unwrap();
        let mut changed = single.clone();
        assert_eq!(changed.remove_station("c", same_as_station("G28")), 0);
        assert_eq!(changed, single);
        assert_eq!(config.remove_station("commute", same_as_station("L08")), 2);
        assert_eq!(config.favorites["commute"], at("G28"));
        assert_eq!(
            round_trip_text(&config),
            "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\n\
             [favorites.\"commute\"]\nstation = \"G28\"\ncolor = \"red\"\nzone = 1\n"
        );
        // Its last station isn't removed.
        assert_eq!(config.remove_station("commute", same_as_station("G28")), 0);
        assert_eq!(config.favorites["commute"], at("G28"));

        // Where the station's unknown key is the favorite's too, or the list has an
        // entry without a station, or the favorite's own table has a station the list
        // overrides, the list stays.
        for text in [
            "[favorites.c]\nzone = 2\n[[favorites.c.stations]]\nstation = \"L08\"\n\
             [[favorites.c.stations]]\nstation = \"G28\"\nzone = 1\n",
            "[[favorites.c.stations]]\nstation = \"L08\"\n[[favorites.c.stations]]\nstop = 1\n\
             [[favorites.c.stations]]\nstation = \"G28\"\n",
            "[favorites.c]\nstation = \"635\"\n[[favorites.c.stations]]\nstation = \"L08\"\n\
             [[favorites.c.stations]]\nstation = \"G28\"\n",
            "[[favorites.c.stations]]\nstation = \"L08\"\n[[favorites.c.stations]]\nstation = \"G28\"\n\
             stations = 1\n",
        ] {
            let mut config = parse_config(text).unwrap();
            assert_eq!(
                config.remove_station("c", same_as_station("L08")),
                1,
                "{text}"
            );
            assert!(config.entries["c"].listed, "{text}");
            assert_eq!(config.favorites["c"].stations[0].station, "G28", "{text}");
            let values = |text: &str| {
                let mut table = text.parse::<toml::Table>().unwrap();
                let list = table["favorites"]["c"]["stations"].as_array_mut().unwrap();
                list.retain(|entry| {
                    entry.get("station").and_then(toml::Value::as_str) != Some("L08")
                });
                table
            };
            assert_eq!(values(&round_trip_text(&config)), values(text), "{text}");
        }
    }

    /// CLI-16: a favorite saved over one that listed its stations replaces it whole,
    /// list and all, in its own table if it has one station.
    #[test]
    fn favorite_replaces_a_list() {
        let mut config = Config::from(Favorites::from([("commute".to_owned(), commute())]));
        config.add_favorite("commute".to_owned(), at("635"));
        assert_eq!(
            round_trip_text(&config),
            "# subway's config file: favorites and [settings]. Edit freely, but\n# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.\n\n\
             [favorites.\"commute\"]\nstation = \"635\"\n"
        );
    }

    /// CFG-5: `same_as` tells apart configs that differ anywhere: in a value outside
    /// `[favorites]`, an entry it doesn't read, an entry's key, a favorite's key the
    /// reader doesn't know, a field kept as written, a favorite, a float's bits, or
    /// what a favorite's list of stations holds; and a config is the same as itself,
    /// `nan` included.
    #[test]
    fn same_as() {
        /// A change to a config.
        type Edit = fn(&mut Config);
        /// The entry of the favorite `c`.
        fn entry(config: &mut Config) -> &mut FavoriteEntry {
            config.entries.get_mut("c").unwrap()
        }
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

        // And in a favorite's list of stations.
        let text = "[[favorites.c.stations]]\nstation = \"L08\"\nx = 1\n\
                    [[favorites.c.stations]]\nstop = 1\n";
        let config = parse_config(text).unwrap();
        assert!(config.same_as(&config.clone()));
        let changes: [(&str, Edit); 4] = [
            ("its form", |c| entry(c).listed = false),
            ("a station's unknown key", |c| {
                if let StationEntry::Station { unknown, .. } = &mut entry(c).stations[0] {
                    unknown.insert("x".to_owned(), toml::Value::Integer(2));
                }
            }),
            ("an entry without a station", |c| {
                entry(c).stations[1] = StationEntry::Skipped(toml::Value::Integer(1));
            }),
            ("an entry more", |c| {
                let skipped = StationEntry::Skipped(toml::Value::Integer(1));
                entry(c).stations.push(skipped);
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
