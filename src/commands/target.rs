//! Finding what a command is about: a favorite, or a station (CLI-8).
//!
//! `subway home` and `subway union sq` are typed the same way, so the words are first
//! looked up as a favorite's name, then as a station. A stop ID comes first of all: it
//! always means its station ([`station_by_stop_id`]), even if a favorite has that
//! name, since it's the one way of naming a station that can't be mistaken for
//! another, which suggested commands rely on. A station name can fit several stations
//! (there are six 86 Sts); then the lines given with `-l` choose among them, if they
//! stop at some ([`resolve_station_on`]), or for a favorite's, its own lines, and if that
//! leaves several, the user is asked to choose, rather than shown the wrong one (CLI-10).
//!
//! The favorites come from the config file, which `show` also reads its settings from
//! ([`read_config`]). A config file that can't be read doesn't stop `show` or
//! `alerts`: they say so and go on without favorites or settings (CFG-3).

use std::borrow::Cow;
use std::cell::LazyCell;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use crate::arrivals::{Filter, line_route};
use crate::cli::{
    DEFAULT_INTERVAL, DEFAULT_WINDOW, Filters, MAX_WALK, MAX_WINDOW, MIN_INTERVAL, subcommand_names,
};
use crate::config::{
    self, Config, ConfigError, Favorite, FavoriteProblems, Favorites, Setting, SettingProblem,
    Settings, Stationless,
};
use crate::direction::Direction;
use crate::render::{Span, Style, Text};
use crate::stations::{self, Complex, Resolution};

use super::error::UnclearFavorite;
use super::fav::{SavedBoard, refused_name};
use super::output::{note, note_message, shell_word};
use super::{CliError, Sink};

/// What `show` and `alerts` work from: the station typed, or a favorite's stations,
/// each with the lines and direction to show there, and the walking time to it.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// The stations, in the order they're shown. Never empty.
    pub stops: Vec<Stop>,
    /// The notes written to stderr while finding the target ([`find_target`]), as
    /// plain text without their "Note:", for output that repeats them, such as JSON.
    pub notes: Vec<String>,
}

/// One of a [`Target`]'s stations, with the lines and direction to show there, and
/// the walking time to it.
#[derive(Debug, Clone, PartialEq)]
pub struct Stop {
    /// The station.
    pub station: &'static Complex,
    /// Only these routes, uppercased; empty for all.
    pub lines: Vec<String>,
    /// Only this direction; `None` for both.
    pub direction: Option<Direction>,
    /// How many minutes it takes to reach the platform, so trains due sooner are
    /// dimmed ([`Board::walk`](crate::render::Board::walk)): `--walk`'s, or else the
    /// favorite's. `None` for no walking time, or for a command that doesn't show
    /// trains ([`Walk::Unused`]).
    pub walk: Option<u32>,
}

impl Stop {
    /// The arrivals filter for the station's lines and direction.
    #[must_use]
    pub fn filter(&self) -> Filter {
        Filter {
            lines: self.lines.clone(),
            direction: self.direction,
        }
    }
}

/// The config file as `show` and `alerts` use it ([`read_config`]): its favorites and
/// settings, or none of either if it couldn't be read, and the notes written about it
/// so far.
#[derive(Debug, Default)]
pub struct UserConfig {
    /// The favorites; none if the file couldn't be read.
    favorites: Favorites,
    /// What the reader left out or ignored of each favorite that has anything, by
    /// name ([`Config::favorite_problems`]), for the notes when it's used.
    favorite_problems: BTreeMap<String, FavoriteProblems>,
    /// The entries skipped because their `stations` has no station, or their `station`
    /// isn't text ([`Config::stationless`]), by name, in lowercase, with their keys as
    /// written and why, for the note when one's name is used.
    stationless: BTreeMap<String, (String, Stationless)>,
    /// The settings; none if the file couldn't be read.
    settings: Settings,
    /// What's left out of the settings, for [`UserConfig::settings`] to note.
    problems: Vec<SettingProblem>,
    /// Where the file is, for the notes that ask to fix it.
    path: PathBuf,
    /// Whether the file couldn't be found, read or parsed, so favorites were skipped.
    skipped: bool,
    /// Whether the file's `favorites` isn't a table, so none of its favorites can be
    /// read ([`Config::favorites_not_a_table`]), though the settings can.
    favorites_unreadable: bool,
    /// The notes written to stderr about the file, without their "Note:".
    notes: Vec<String>,
}

impl UserConfig {
    /// The settings (CLI-11), after a note on stderr for each problem in the
    /// `[settings]` table (`setting_note`): for `show`, whose options' defaults they
    /// are. The notes are kept with the others, and written only the first time.
    pub fn settings(&mut self, stderr: &mut Sink) -> Settings {
        for problem in std::mem::take(&mut self.problems) {
            let note = setting_note(&problem, &self.path);
            // Not wrapped, so the path can be copied whole. Nothing more can be done
            // if stderr is broken, and the board can still be shown.
            let _ = stderr.line(&note);
            self.notes.push(note_message(&note));
        }
        self.settings.clone()
    }

    /// Whether `query`, in any case, is the name of one of the favorites, which
    /// [`find_target`] would take it for: not if it's a stop ID, which always means
    /// its station.
    #[must_use]
    pub fn is_favorite(&self, query: &str) -> bool {
        station_by_stop_id(query).is_none() && self.favorites.contains_key(&query.to_lowercase())
    }

    /// The notes written to stderr about the file so far, without their "Note:", for
    /// output that repeats them, such as JSON.
    #[must_use]
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// The favorite to show when no station is given (CLI-3): the default from the
    /// `[settings]` table, if it's one of the favorites, and isn't hidden by a command
    /// or a stop ID, since it's shown as if its name had been typed.
    /// Call [`UserConfig::settings`] first, so a `default` that's left out has its
    /// note before the error.
    ///
    /// # Errors
    ///
    /// [`CliError::NoDefault`] if there's no default, or the config file was skipped;
    /// [`CliError::DefaultSkipped`] if it names one skipped for having no station, after
    /// a note on `stderr` that says so (`stationless_note`);
    /// [`CliError::DefaultGone`] if no favorite has its name, which may be because
    /// the favorites can't be read, as [`read_config`] has already written a note
    /// about; and
    /// [`CliError::DefaultHidden`] if a command or a stop ID hides the favorite, which
    /// [`read_config`] has already written a note about.
    pub fn default_favorite(&self, stderr: &mut Sink) -> Result<String, CliError> {
        let Some(name) = &self.settings.default else {
            return Err(CliError::NoDefault {
                favorites_skipped: self.skipped,
            });
        };
        if !self.favorites.contains_key(name) {
            if let Some((written, why)) = self.stationless.get(name) {
                // The error follows whether or not the note could be written.
                let _ =
                    stderr.wrapped(&stationless_note(written, why, false, PathShown::Elsewhere));
                return Err(CliError::DefaultSkipped { name: name.clone() });
            }
            return Err(CliError::DefaultGone {
                name: name.clone(),
                any_favorites: !self.favorites.is_empty(),
                any_skipped: !self.stationless.is_empty(),
                favorites_unreadable: self.favorites_unreadable,
            });
        }
        if subcommand_names().contains(name) {
            return Err(CliError::DefaultHidden {
                name: name.clone(),
                station: None,
            });
        }
        if let Some(station) = station_by_stop_id(name) {
            return Err(CliError::DefaultHidden {
                name: name.clone(),
                station: Some(station.name.clone()),
            });
        }
        Ok(name.clone())
    }
}

/// Whether `subway` alone runs `show`, for the default favorite, rather than printing
/// the help (CLI-3): when the config file names a default, valid or not
/// ([`Config::names_default`]), or when it's there but can't be read or parsed, so it
/// may name one. `show` then shows the default, or says why it can't. With no config
/// file, as on a first run, or no default in it, or nowhere to look for it, `subway`
/// alone prints the help.
#[must_use]
pub fn names_default() -> bool {
    names_default_in(config::config_path().and_then(|path| config::load_config(&path)))
}

/// [`names_default`], with the config file as read, or why it couldn't be found or
/// read.
///
/// Nowhere to look for the file means no default, and so does a path where no file
/// can be: one whose directory is a file, or that's a directory itself. A file that's
/// there but can't be read, for lack of permission say, or isn't valid TOML, may name
/// a default, so `show` gets to say what's wrong with it.
fn names_default_in(loaded: Result<Config, ConfigError>) -> bool {
    match loaded {
        Ok(config) => config.names_default(),
        Err(ConfigError::NoLocation { .. }) => false,
        Err(ConfigError::Read { source, .. }) => !matches!(
            source.kind(),
            io::ErrorKind::NotADirectory | io::ErrorKind::IsADirectory
        ),
        Err(_) => true,
    }
}

/// What a command uses the config file for, which the note about a file that can't be
/// read names ([`read_config`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Uses {
    /// Only the favorites, as `alerts` does.
    Favorites,
    /// The favorites and the settings, as `show` and `follow` do.
    FavoritesAndSettings,
}

/// Reads the user's config file for `show` and `alerts` (CFG-1, CFG-2), which use it
/// as `uses` says. No file means no favorites and no settings.
///
/// If the file can't be found, read or parsed, a note on `stderr` says why and that
/// what the command uses it for is skipped, and it's as if there were no file
/// (CFG-3): a broken config file shouldn't keep anyone from a station's trains.
/// `subway fav` stops instead, since it would overwrite a file it couldn't read.
/// Otherwise, a `favorites` that isn't a table gets a note, since none of the
/// favorites can be read (`favorites_not_a_table_note`), and each favorite hidden
/// by a command or a stop ID gets one (`hidden_favorite_notes`). This runs once, even
/// in watch mode, so the notes come once.
pub fn read_config(uses: Uses, stderr: &mut Sink) -> UserConfig {
    let loaded = config::config_path()
        .and_then(|path| config::load_config(&path).map(|config| (config, path)));
    user_config(loaded, uses, stderr)
}

/// [`read_config`], with the config file as read, and its path, or why it couldn't
/// be.
fn user_config(
    loaded: Result<(Config, PathBuf), ConfigError>,
    uses: Uses,
    stderr: &mut Sink,
) -> UserConfig {
    match loaded {
        Ok((config, path)) => {
            let mut notes = Vec::new();
            let favorites_unreadable = config.favorites_not_a_table();
            let unreadable = favorites_unreadable.then(|| favorites_not_a_table_note(&path));
            for note in unreadable
                .into_iter()
                .chain(hidden_favorite_notes(&config, &path))
            {
                // Not wrapped, so the path can be copied whole. Nothing more can be
                // done if stderr is broken, and the board can still be shown.
                let _ = stderr.line(&note);
                notes.push(note_message(&note));
            }
            let favorite_problems = config
                .favorites()
                .keys()
                .map(|name| (name.clone(), config.favorite_problems(name)))
                .filter(|(_, problems)| !problems.is_empty())
                .collect();
            let stationless = config
                .stationless()
                .into_iter()
                .map(|(key, why)| (key.to_lowercase(), (key.to_owned(), why)))
                .collect();
            UserConfig {
                settings: config.settings().clone(),
                problems: config.problems().to_vec(),
                favorite_problems,
                stationless,
                favorites: config.into_favorites(),
                favorites_unreadable,
                path,
                notes,
                ..UserConfig::default()
            }
        }
        Err(error) => {
            let note = skipping(&error, uses);
            // Not wrapped, so the path can be copied whole. Nothing more can be done
            // if stderr is broken, and the board can still be shown.
            let _ = stderr.line(&note);
            UserConfig {
                skipped: true,
                notes: vec![note_message(&note)],
                ..UserConfig::default()
            }
        }
    }
}

/// Whether a command uses a walking time, as `--walk` gives it, for [`find_target`]
/// and [`resolve_target`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Walk {
    /// It doesn't, as `alerts` doesn't, since it shows no trains: the target has no
    /// walking time.
    Unused,
    /// It does, as `show` does: the walking time given with `--walk`, if any, which
    /// wins over a favorite's.
    Used(Option<u32>),
}

/// What tells a command which station the words typed, or saved with a favorite, name,
/// when they could mean several, for [`find_target`] and [`resolve_target`]. A stop ID
/// names its own station either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StationBy {
    /// The words alone ([`resolve_station`]).
    Words,
    /// The words, and the lines given with `-l`, or for a favorite's, the lines saved with
    /// them, so the station is one they stop at, if there is one ([`resolve_station_on`]).
    WordsAndLines,
}

/// What `query` and the `-l` and `-d` options ask for in `show`, `alerts` and
/// `follow`, and the walking time if the command uses one (`walk`), looked up among
/// the favorites in the user's `config` first, unless it's a stop ID, which always
/// means its station (CLI-8, CFG-2). `by` says whether the lines help to tell which
/// station the words name.
///
/// If `query` is a favorite whose lines are used (no `-l` lines) and some aren't
/// subway lines, a note on `stderr` says so (CFG-2), and so does one if its direction
/// is used (no `-d`) but the file's `direction` can't be read, and one if its walking
/// time would be used (the command uses one, and `--walk` isn't given) but the file's
/// `walk` isn't valid. The target keeps them, after the notes about the config file
/// ([`Target::notes`]). This runs once, even in watch mode, so the notes come once.
///
/// When favorites were skipped, or can't be read because `favorites` isn't a table,
/// and no station matches, the error says `query` may have been meant as a favorite,
/// pointing to the note about the file, rather than only suggesting a stop ID or a
/// search.
///
/// # Errors
///
/// [`resolve_target`]'s.
pub fn find_target(
    query: &str,
    filters: &Filters,
    walk: Walk,
    config: UserConfig,
    by: StationBy,
    stderr: &mut Sink,
) -> Result<Target, CliError> {
    let UserConfig {
        favorites,
        favorite_problems,
        stationless,
        skipped,
        favorites_unreadable,
        mut notes,
        ..
    } = config;
    let key = query.to_lowercase();
    // A stop ID always means its station: no favorite of that name, or entry meant as
    // one, has a say.
    let by_stop_id = station_by_stop_id(query).is_some();
    // An entry someone meant as a favorite, but that has no station to show, isn't
    // one: say why before looking for a station of that name.
    if !by_stop_id
        && !favorites.contains_key(&key)
        && let Some((written, why)) = stationless.get(&key)
    {
        let warning = stationless_note(written, why, false, PathShown::Elsewhere);
        // Nothing more can be done if stderr is broken, and the board can still be
        // shown.
        let _ = stderr.wrapped(&warning);
        notes.push(note_message(&warning));
    }
    let mut result = resolve_target(query, filters, walk, &favorites, by);
    if let Some(favorite) = favorites.get(&key).filter(|_| !by_stop_id)
        && result.is_ok()
    {
        // The favorite's lines apply only without -l, and so do the warnings about
        // them; its directions only without -d; its walking times only without
        // --walk, for a command that uses them.
        let used = Used {
            lines: filters.lines().is_empty(),
            direction: filters.direction.is_none(),
            walk: walk == Walk::Used(None),
        };
        let problems = favorite_problems.get(&key).cloned().unwrap_or_default();
        for warning in favorite_notes(&key, favorite, &problems, PathShown::Elsewhere, used) {
            // Nothing more can be done if stderr is broken, and the board can still
            // be shown.
            let _ = stderr.wrapped(&warning);
            notes.push(note_message(&warning));
        }
    }
    match &mut result {
        Ok(target) => target.notes = notes,
        Err(CliError::NoStation {
            favorites_skipped, ..
        }) => *favorites_skipped = skipped || favorites_unreadable,
        // Saving it again would drop what the file has that can't be read.
        Err(CliError::AmbiguousStation {
            favorite: Some(unclear),
            ..
        }) if favorite_problems
            .get(&key)
            .is_some_and(|problems| !problems.is_empty()) =>
        {
            unclear.save_again = None;
        }
        Err(_) => {}
    }
    result
}

/// What of a favorite a command uses, for the notes about it ([`favorite_notes`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Used {
    /// Its stations' lines: unless `-l` gives some.
    pub lines: bool,
    /// Its stations' directions: unless `-d` gives one, `both` included.
    pub direction: bool,
    /// Its stations' walking times: for a command that shows trains, unless `--walk`
    /// gives one.
    pub walk: bool,
}

/// The [note]s about the favorite `name`, `favorite`, with the `problems` the reader
/// found in it, saying the config file's path is where `path` says, for what of it
/// is `used` (CFG-2): that the station in its own table is ignored for its list
/// ([`ignored_note`]), that entries of its list without a station are left out
/// ([`skipped_stations_note`]), then for each station, in order, that it names lines
/// that don't exist ([`unknown_lines_note`]), that its `direction` can't be read
/// ([`invalid_direction_note`]) and that its `walk` isn't valid
/// ([`invalid_walk_note`]).
pub(crate) fn favorite_notes(
    name: &str,
    favorite: &Favorite,
    problems: &FavoriteProblems,
    path: PathShown,
    used: Used,
) -> Vec<Text> {
    // Saving the favorite again would leave it one station and no other entry: one of
    // several, or with an entry that's left out, is fixed in the file, or one station
    // at a time.
    let several = favorite.stations.len() > 1 || problems.skipped_stations > 0;
    let whole = if several {
        Fix::File
    } else {
        Fix::favorite(name)
    };
    let mut notes: Vec<Text> = ignored_note(name, &problems.ignored, path, &whole)
        .into_iter()
        .chain(skipped_stations_note(
            name,
            problems.skipped_stations,
            path,
            &whole,
        ))
        .collect();
    let directions = by_station(&problems.invalid_directions);
    let walks = by_station(&problems.invalid_walks);
    // Looked up for the first note that needs them, if any does: a station's name is
    // compared with every station's.
    let replaceable = LazyCell::new(|| replaceable_stations(favorite));
    for (index, stop) in favorite.stations.iter().enumerate() {
        let unknown = !stop.unknown_lines().is_empty();
        let direction = directions.get(&index);
        let walk = walks.get(&index);
        let needs_note = (used.lines && unknown)
            || (used.direction && direction.is_some())
            || (used.walk && walk.is_some());
        if !needs_note {
            continue;
        }
        let at = several.then(|| station_label(stop));
        // The same for each of the station's notes: a command that left out one's
        // problem would drop what the file has for it.
        let mut fix = Fix::favorite(name);
        if several && fix == Fix::Favorite {
            fix = fix_station(
                name,
                stop,
                replaceable[index],
                direction.is_some(),
                walk.is_some(),
            );
        }
        if used.lines {
            notes.extend(unknown_lines_note(name, stop, at, path, &fix));
        }
        if let Some(value) = direction.filter(|_| used.direction) {
            notes.push(invalid_direction_note(name, value, at, path, &fix));
        }
        if let Some(value) = walk.filter(|_| used.walk) {
            notes.push(invalid_walk_note(name, value, at, path, &fix));
        }
    }
    notes
}

/// The `problems` of a favorite's stations, each with its station's index, by index.
fn by_station(problems: &[(usize, String)]) -> BTreeMap<usize, &str> {
    problems
        .iter()
        .map(|(index, value)| (*index, value.as_str()))
        .collect()
}

/// What a note calls a favorite's station: the name saved with it, or else its
/// station as saved, a stop ID or a name.
fn station_label(stop: &config::Stop) -> &str {
    if stop.name.is_empty() {
        &stop.station
    } else {
        &stop.name
    }
}

/// How many characters of a value a note shows: enough to know it by.
const VALUE_SHOWN: usize = 60;

/// `value`, or a key, of the config file, as a note shows it: whole, or if it's longer
/// than [`VALUE_SHOWN`] characters, its start and `…`, so that a huge one, such as a whole
/// file pasted in, doesn't bury what the note says about it. One in quotes keeps the
/// closing one, so it's clear where it ends: `"northbound and th…"`.
fn shown_value(value: &str) -> Cow<'_, str> {
    if value.chars().nth(VALUE_SHOWN).is_none() {
        return Cow::Borrowed(value);
    }
    let end = if value.starts_with('"') && value.ends_with('"') {
        "…\""
    } else {
        "…"
    };
    let start = value.chars().take(VALUE_SHOWN - end.chars().count());
    Cow::Owned(start.chain(end.chars()).collect())
}

/// How a note about the favorite `name` starts: `Favorite "name"`, or for one of its
/// several stations, `at`, `At Nassau Av, favorite "name"`.
fn favorite_subject(name: &str, at: Option<&str>) -> String {
    match at {
        Some(station) => format!("At {station}, favorite \"{name}\""),
        None => format!("Favorite \"{name}\""),
    }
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

/// The [note] that the station `stop` of the favorite `name` names lines that aren't
/// subway lines, if it does (CFG-2), what's shown instead (its other lines,
/// [`config::Stop::known_lines`], or every line if it has none) and how to `fix` it, in
/// the config file whose path is where `path` says. For a favorite of several
/// stations, it says which station, `at`.
///
/// ```text
/// Note: Favorite "home" names ZZ, which isn't a subway line; it's left out. Fix the
/// favorite in the config file (subway fav list shows where), or save it again with
/// subway fav add.
/// ```
fn unknown_lines_note(
    name: &str,
    stop: &config::Stop,
    at: Option<&str>,
    path: PathShown,
    fix: &Fix,
) -> Option<Text> {
    let unknown = stop.unknown_lines();
    let unknown: Vec<Cow<'_, str>> = unknown.iter().map(|line| shown_value(line)).collect();
    let (last, rest) = unknown.split_last()?;
    let names = if rest.is_empty() {
        last.to_string()
    } else {
        format!("{} and {last}", rest.join(", "))
    };
    let what = if rest.is_empty() {
        "which isn't a subway line"
    } else {
        "which aren't subway lines"
    };
    let instead = match (stop.known_lines().is_empty(), rest.is_empty()) {
        (true, _) if at.is_some() => ", so the favorite shows every line there",
        (true, _) => ", so the favorite shows every line",
        (false, true) => "; it's left out",
        (false, false) => "; they're left out",
    };
    let subject = favorite_subject(name, at);
    let mut text = note(&format!("{subject} names {names}, {what}{instead}."));
    push_fix_favorite(&mut text, path, fix);
    Some(text)
}

/// The [note] that the favorite `name` has a `direction`, `value` as TOML, that isn't
/// one subway reads ([`direction::parse`](crate::direction::parse)), such as a typo,
/// so it shows both directions, and how to `fix` it, in the config file whose path is
/// where `path` says. For a favorite of several stations, it says which station, `at`.
///
/// ```text
/// Note: Favorite "home" has direction = "nroth", which isn't N/up/uptown or
/// S/down/downtown, so the favorite shows both directions until it's fixed. Fix the
/// favorite in the config file (subway fav list shows where), or save it again with
/// subway fav add.
/// ```
fn invalid_direction_note(
    name: &str,
    value: &str,
    at: Option<&str>,
    path: PathShown,
    fix: &Fix,
) -> Text {
    let subject = favorite_subject(name, at);
    let value = shown_value(value);
    let there = if at.is_some() { " there" } else { "" };
    let mut text = note(&format!(
        "{subject} has direction = {value}, which isn't N/up/uptown or S/down/downtown, so \
         the favorite shows both directions{there} until it's fixed."
    ));
    push_fix_favorite(&mut text, path, fix);
    text
}

/// The [note] that the favorite `name` has a `walk`, `value` as TOML, that isn't a
/// whole number of minutes from 0 to [`MAX_WALK`], so it's ignored, and how to `fix` it,
/// in the config file whose path is where `path` says. For a favorite of several
/// stations, it says which station, `at`.
///
/// ```text
/// Note: Favorite "home" has walk = 90, which isn't a whole number of minutes from 0
/// to 60, so it's ignored. Fix the favorite in the config file (subway fav list shows
/// where), or save it again with subway fav add.
/// ```
fn invalid_walk_note(
    name: &str,
    value: &str,
    at: Option<&str>,
    path: PathShown,
    fix: &Fix,
) -> Text {
    let subject = favorite_subject(name, at);
    let value = shown_value(value);
    let mut text = note(&format!(
        "{subject} has walk = {value}, which isn't a whole number of minutes from 0 to \
         {MAX_WALK}, so it's ignored."
    ));
    push_fix_favorite(&mut text, path, fix);
    text
}

/// How to fix what the notes say of the station `stop` of the favorite `name`, one of
/// several: by saving that station again ([`Fix::Station`]), whose stop ID is
/// `replaceable` ([`replaceable_stations`]), with what the file has for it that can't be
/// read, its `direction` or its `walk`, given besides. Where no command would replace that
/// station's entry alone, the config file is the only place to fix it.
fn fix_station(
    name: &str,
    stop: &config::Stop,
    replaceable: Option<&str>,
    direction: bool,
    walk: bool,
) -> Fix {
    let Some(stop_id) = replaceable else {
        return Fix::File;
    };
    Fix::Station {
        command: save_again(name, stop_id, stop),
        adding: match (direction, walk) {
            (false, false) => "",
            (true, false) => " (with -d up or -d down for one direction)",
            (false, true) => " (with --walk and the minutes it takes)",
            (true, true) => {
                " (with -d up or -d down for one direction, and --walk and the minutes it takes)"
            }
        },
    }
}

/// For each of the stations of `favorite`, in order, its stop ID if `subway fav add
/// --append` with it and its lines would replace its entry alone ([`SavedBoard`]). It adds an
/// entry beside one whose saved name fits no station, or several, and puts the station
/// in place of every entry it has with the same lines. Each station is looked up once.
fn replaceable_stations(favorite: &Favorite) -> Vec<Option<&'static str>> {
    let boards: Vec<Option<SavedBoard>> = favorite.stations.iter().map(SavedBoard::saved).collect();
    let mut entries = BTreeMap::new();
    for board in boards.iter().flatten() {
        *entries.entry(board).or_insert(0) += 1;
    }
    boards
        .iter()
        .map(|board| board.as_ref().filter(|board| entries[board] == 1))
        .map(|board| board.map(SavedBoard::stop_id))
        .collect()
}

/// The command that saves the station `stop` of the favorite `name`, whose stop ID is
/// `stop_id`, again, as its board shows it. `subway fav add --append` replaces the entry with the same
/// lines, whole, so it gives those, without which it would add another entry, and the
/// direction and walking time, which would be dropped: `subway fav add commute L08 -l
/// L -d up --walk 6 --append` ([`save_as`]).
fn save_again(name: &str, stop_id: &str, stop: &config::Stop) -> String {
    save_as(name, stop_id, stop) + " --append"
}

/// The command that saves the favorite `name` as the station `stop` alone, whose stop ID is
/// `stop_id`, with its lines, direction and walking time: `subway fav add home L08 -l L
/// -d up --walk 6`. The name is quoted for the shell where it isn't a plain word
/// ([`shell_word`]).
fn save_as(name: &str, stop_id: &str, stop: &config::Stop) -> String {
    let mut command = format!("subway fav add {} {stop_id}", shell_word(name));
    let lines = stop.known_lines();
    if !lines.is_empty() {
        command.push_str(" -l ");
        command.push_str(&lines.join(","));
    }
    match stop.direction {
        Some(Direction::North) => command.push_str(" -d up"),
        Some(Direction::South) => command.push_str(" -d down"),
        None => {}
    }
    if let Some(walk) = stop.walk.filter(|&walk| walk > 0) {
        command.push_str(" --walk ");
        command.push_str(&walk.to_string());
    }
    command
}

/// The [note] that the favorite `name` has `keys` of a station in its own table, if
/// it has any, which are ignored since it lists its stations, and how to fix it, in
/// the config file whose path is where `path` says.
///
/// ```text
/// Note: Favorite "commute" lists its stations, so station and walk in its own table
/// are ignored. Fix the favorite in the config file (subway fav list shows where), or
/// save it again with subway fav add.
/// ```
fn ignored_note(name: &str, keys: &[&str], path: PathShown, fix: &Fix) -> Option<Text> {
    let (last, rest) = keys.split_last()?;
    let keys = if rest.is_empty() {
        (*last).to_owned()
    } else {
        format!("{} and {last}", rest.join(", "))
    };
    let mut text = note(&format!(
        "Favorite \"{name}\" lists its stations, so {keys} in its own table {} ignored.",
        if rest.is_empty() { "is" } else { "are" }
    ));
    push_fix_favorite(&mut text, path, fix);
    Some(text)
}

/// The [note] that `count` entries of the favorite `name`'s `stations` have no
/// station, if any do, so they're left out, and how to fix it, in the config file
/// whose path is where `path` says.
///
/// ```text
/// Note: Favorite "commute" has an entry in stations without a station; it's left
/// out. Fix the favorite in the config file (subway fav list shows where), or save it
/// again with subway fav add.
/// ```
fn skipped_stations_note(name: &str, count: usize, path: PathShown, fix: &Fix) -> Option<Text> {
    let message = match count {
        0 => return None,
        1 => format!(
            "Favorite \"{name}\" has an entry in stations without a station; it's left out."
        ),
        _ => format!(
            "Favorite \"{name}\" has {count} entries in stations without a station; \
             they're left out."
        ),
    };
    let mut text = note(&message);
    push_fix_favorite(&mut text, path, fix);
    Some(text)
}

/// The [note] that the entry `key` of `[favorites]`, as written, isn't a favorite, for
/// having no station, and `why`, such as that its `stations` has none or its `station`
/// isn't text; and how to fix it, in the config file whose path is where `path` says. If
/// its name is `taken`, in another case, by a favorite that isn't skipped, `subway fav
/// add` would replace that one, so the note says to rename the entry.
///
/// ```text
/// Note: Favorite "commute" has no station in stations, so it's skipped. Fix the
/// favorite in the config file (subway fav list shows where), or save it again with
/// subway fav add.
/// Note: Favorite "home" has station = 5, which isn't a station's name or stop ID in
/// quotes, so it's skipped. Fix the favorite in the config file (subway fav list shows
/// where), or save it again with subway fav add.
/// ```
pub(crate) fn stationless_note(key: &str, why: &Stationless, taken: bool, path: PathShown) -> Text {
    let problem = match why {
        Stationless::EmptyList => "has no station in stations".to_owned(),
        Stationless::Missing => "has no station".to_owned(),
        Stationless::NotATable(value) => {
            format!(
                "is {}, which isn't a table with a station",
                shown_value(value)
            )
        }
        Stationless::List(value) => {
            format!(
                "has station = {}, which is a list, not one station in quotes",
                shown_value(value)
            )
        }
        Stationless::NotText(value) => {
            format!(
                "has station = {}, which isn't a station's name or stop ID in quotes",
                shown_value(value)
            )
        }
    };
    let mut fix = Fix::favorite(key);
    if taken && fix == Fix::Favorite {
        fix = Fix::Rename(format!(
            "there's another favorite named {}",
            key.to_lowercase()
        ));
    }
    let mut text = note(&format!("Favorite \"{key}\" {problem}, so it's skipped."));
    push_fix_favorite(&mut text, path, &fix);
    text
}

/// What a note about a favorite says to do besides fixing the config file.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Fix {
    /// Save it again with `subway fav add`: for a favorite of one station.
    Favorite,
    /// Save the station again, for one of the several stations of a favorite: saving
    /// the favorite again would leave it that station alone.
    Station {
        /// The whole command ([`save_again`]), which works as it is.
        command: String,
        /// What to give besides, after the command, such as a direction for one that
        /// can't be read; empty for nothing.
        adding: &'static str,
    },
    /// Rename it too, and why: for a favorite whose name `subway fav add` refuses
    /// ([`refused_name`]), or whose name is another's ([`stationless_note`]), so it
    /// can't be saved again under that name.
    Rename(String),
    /// Nothing: for a favorite of several stations, which `subway fav add` can't fix
    /// whole without making it one station, or one of its stations that it can't
    /// replace.
    File,
}

impl Fix {
    /// How to fix the favorite `name` as a whole, for one of one station: by saving it
    /// again, or if `subway fav add` refuses its name, by renaming it.
    fn favorite(name: &str) -> Self {
        refused_name(name).map_or(Fix::Favorite, Fix::Rename)
    }
}

/// Ends a [note] about a favorite with how to fix it, in the config file whose path is
/// where `path` says: " Fix the favorite in the config file (subway fav list shows
/// where), or save it again with subway fav add.", or as `fix` says, with the commands
/// in bold. The command that saves a station again isn't split over two lines where it
/// fits on one, so it can be copied whole.
fn push_fix_favorite(text: &mut Text, path: PathShown, fix: &Fix) {
    let (plain, bold) = (Style::new(), Style::new().bold());
    let rename = if matches!(fix, Fix::Rename(_)) {
        " and rename it"
    } else {
        ""
    };
    text.push(
        format!(" Fix the favorite{rename} in the config file"),
        plain,
    );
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
    match fix {
        Fix::Favorite => {
            text.push(", or save it again with ", plain)
                .push("subway fav add", bold)
                .push(".", plain);
        }
        Fix::Station { command, adding } => {
            text.push(", or save the station again with ", plain)
                .push_span(Span::atomic(command.as_str(), bold))
                .push(format!("{adding}."), plain);
        }
        Fix::Rename(why) => {
            text.push(format!(", since {why}."), plain);
        }
        Fix::File => {
            text.push(".", plain);
        }
    }
}

/// The [note]s that favorites in `config` are hidden by commands (CFG-4) or stop IDs,
/// one for each favorite whose name is a command's or a stop ID, in the order of their
/// names, naming it as the file spells it (`Help` for `help`), and saying to rename it
/// in the config file at `path`.
///
/// Commands always win: `subway search` runs the command, whatever favorite has that
/// name. `subway fav add` refuses such names ([`config::is_reserved`]), but a
/// favorite written by hand, or saved before a later release added the command, is
/// still in the file. The command names come from the command-line definitions
/// ([`subcommand_names`]), so a new command is covered as soon as it exists.
///
/// So do stop IDs, which always mean their station ([`station_by_stop_id`]): a
/// favorite named `L08`, written by hand or saved before `subway fav add` refused
/// such names, can't be shown by its name, since `subway L08` shows Bedford Av.
///
/// ```text
/// Note: the favorite "search" is hidden by the command "subway search"; rename it in
/// /home/me/.config/subway/config.toml.
/// Note: the favorite "L08" is hidden by the stop ID L08, which always means its
/// station, Bedford Av, so the favorite can't be shown by that name; rename it in
/// /home/me/.config/subway/config.toml.
/// ```
pub(crate) fn hidden_favorite_notes(config: &Config, path: &Path) -> Vec<Text> {
    let commands = subcommand_names();
    config
        .favorites()
        .keys()
        .filter_map(|name| {
            let key = config.key(name);
            let path = path.display();
            if commands.contains(name) {
                Some(note(&format!(
                    "the favorite \"{key}\" is hidden by the command \"subway {name}\"; \
                     rename it in {path}."
                )))
            } else {
                let station = station_by_stop_id(name)?;
                Some(note(&format!(
                    "the favorite \"{key}\" is hidden by the stop ID {}, which always means \
                     its station, {}, so the favorite can't be shown by that name; rename it \
                     in {path}.",
                    name.trim().to_uppercase(),
                    station.name
                )))
            }
        })
        .collect()
}

/// The [note] that the favorites in the config file at `path` can't be read, because
/// its `favorites` isn't a table ([`Config::favorites_not_a_table`]), such as
/// `favorites = 3` or `[[favorites]]`, and how each should be written instead, with its
/// name in the table's header rather than in a `name` key, as in `[[favorites]]`. There
/// may well be favorites in it, so it's said wherever favorites are read, rather than
/// that there are none.
///
/// ```text
/// Note: the favorites in /home/me/.config/subway/config.toml can't be read, since
/// favorites isn't a table; each favorite should be a table of its own, named in its
/// header, such as [favorites.home].
/// ```
pub(crate) fn favorites_not_a_table_note(path: &Path) -> Text {
    note(&format!(
        "the favorites in {} can't be read, since favorites isn't a table; each favorite \
         should be a table of its own, named in its header, such as [favorites.home].",
        path.display()
    ))
}

/// The [note] that `problem` in the `[settings]` table of the config file at `path`
/// means it's left out, and what applies instead (CLI-11). Keys and values are as
/// [`SettingProblem`] keeps them, escaped.
///
/// ```text
/// Note: the setting window = 200 isn't a whole number of minutes from 1 to 90, so the
/// default, 30, applies; fix it in /home/me/.config/subway/config.toml.
/// ```
fn setting_note(problem: &SettingProblem, path: &Path) -> Text {
    let path = path.display();
    let message = match problem {
        SettingProblem::NotATable { value } => format!(
            "settings = {} isn't a table of settings, so the defaults apply; fix it in \
             {path}.",
            shown_value(value)
        ),
        SettingProblem::Unknown { key, value } => {
            let keys: Vec<&str> = Setting::ALL.iter().map(|setting| setting.key()).collect();
            let (last, rest) = keys.split_last().expect("there are settings");
            format!(
                "the setting {} = {} isn't one of subway's settings ({} and {last}), so \
                 it's ignored; fix it in {path}.",
                shown_value(key),
                shown_value(value),
                rest.join(", ")
            )
        }
        SettingProblem::Invalid { setting, value } => {
            let (expected, instead) = match setting {
                Setting::Window => (
                    format!("a whole number of minutes from 1 to {MAX_WINDOW}"),
                    format!("the default, {DEFAULT_WINDOW}, applies"),
                ),
                Setting::Interval => (
                    format!("a whole number of seconds, {MIN_INTERVAL} or more"),
                    format!("the default, {DEFAULT_INTERVAL}, applies"),
                ),
                Setting::Alerts => (
                    "true or false".to_owned(),
                    "the default, true, applies".to_owned(),
                ),
                Setting::Default => (
                    "a favorite's name in quotes".to_owned(),
                    "there's no default favorite".to_owned(),
                ),
            };
            format!(
                "the setting {} = {} isn't {expected}, so {instead}; fix it in {path}.",
                setting.key(),
                shown_value(value)
            )
        }
    };
    note(&message)
}

/// The [note] that what a command `uses` the config file for is skipped because of
/// `error` (CFG-3), in the words `subway fav` stops with, which say what's wrong and
/// with which file.
fn skipping(error: &ConfigError, uses: Uses) -> Text {
    let what = match uses {
        Uses::Favorites => "favorites",
        Uses::FavoritesAndSettings => "favorites and settings",
    };
    note(&format!("{error}. Skipping {what}."))
}

/// The station whose stop ID `query` is, ignoring case and spaces around it, if it's
/// one, as [`stations::resolve`] takes it: a typed stop ID always means its station,
/// before any favorite of that name is looked up (CLI-8). Stop IDs are the one way of
/// naming a station that can't be mistaken for another, so suggested commands name
/// stations by them, as `subway follow L08 -d up`, which a favorite called `l08`
/// would otherwise take over.
#[must_use]
pub fn station_by_stop_id(query: &str) -> Option<&'static Complex> {
    stations::complex_for_stop(query.trim())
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
            lines: Vec::new(),
            favorite: None,
        }),
    }
}

/// The station `query` names, by stop ID or by name, for someone who asks for `lines`:
/// of the stations a name could mean, one that any of them stops at
/// ([`stations::resolve_preferring`]). If they stop at none of those, or there are no
/// `lines`, it's [`resolve_station`]'s, as a train can be rerouted through a station.
///
/// # Errors
///
/// [`resolve_station`]'s, listing only the stations the lines stop at, if there are
/// any.
pub fn resolve_station_on(query: &str, lines: &[String]) -> Result<&'static Complex, CliError> {
    match stations::resolve_preferring(query, |station| any_stops_at(lines, station)) {
        Resolution::Found(station) => Ok(station),
        Resolution::NotFound => resolve_station(query),
        Resolution::Ambiguous(stations) => Err(CliError::AmbiguousStation {
            query: query.to_owned(),
            stations,
            lines: lines.to_vec(),
            favorite: None,
        }),
    }
}

/// Whether any of `lines` normally stops at `station`.
#[must_use]
pub fn any_stops_at(lines: &[String], station: &Complex) -> bool {
    lines.iter().any(|line| station.has_route(line_route(line)))
}

/// What `query` and the `-l` and `-d` options ask for (CLI-8), with the walking time
/// `walk` gives, if the command uses one.
///
/// If `query` is a stop ID, it's that station ([`station_by_stop_id`]), whatever
/// favorite has its name. Otherwise, if `query`, lowercased, is the name of one of
/// `favorites`, it's that favorite's stations. Each one's saved lines that are subway lines
/// ([`config::Stop::known_lines`]) apply unless `-l` gave some, and its saved
/// direction unless `-d` gave one; `-d both` overrides a saved direction. So does its
/// walking time, for a command that uses one, unless `--walk` gave one; `--walk 0`
/// turns it off. Otherwise `query` is [resolved as a station](resolve_station), with
/// the options as given. With [`StationBy::WordsAndLines`], the lines given also choose
/// among the stations a name could mean ([`resolve_station_on`]). For a favorite's saved
/// name, those are always its own saved lines: a favorite means one station, whatever
/// `-l` asks to see there.
///
/// # Errors
///
/// [`resolve_station`]'s, for `query` or for a favorite's saved station. For a
/// favorite, they name it, so the user knows which favorite to
/// fix. [`CliError::WalkForSeveral`] if `--walk` is given for a favorite of several
/// stations, each of which has its own walking time.
pub fn resolve_target(
    query: &str,
    filters: &Filters,
    walk: Walk,
    favorites: &Favorites,
    by: StationBy,
) -> Result<Target, CliError> {
    let resolve = |name: &str, lines: &[String]| match by {
        StationBy::Words => resolve_station(name),
        StationBy::WordsAndLines => resolve_station_on(name, lines),
    };
    let lines = filters.lines();
    let direction = filters.direction.as_ref().map(|given| given.direction);
    let key = query.to_lowercase();
    let favorite = favorites
        .get(&key)
        .filter(|_| station_by_stop_id(query).is_none());
    let Some(favorite) = favorite else {
        let stop = Stop {
            station: resolve(query, &lines)?,
            lines,
            direction: direction.flatten(),
            walk: match walk {
                Walk::Unused => None,
                Walk::Used(given) => given,
            },
        };
        return Ok(Target {
            stops: vec![stop],
            notes: Vec::new(),
        });
    };
    // Each station has its own walking time, so one for all of them means nothing.
    if matches!(walk, Walk::Used(Some(_))) && favorite.stations.len() > 1 {
        return Err(CliError::WalkForSeveral {
            name: key,
            stations: favorite.stations.len(),
        });
    }
    let stops = favorite
        .stations
        .iter()
        .map(|saved| {
            let saved_lines = saved.known_lines();
            let station = resolve(&saved.station, &saved_lines).map_err(|error| match error {
                CliError::NoStation { query, .. } => CliError::NoStation {
                    query,
                    favorite: Some(key.clone()),
                    favorites_skipped: false,
                },
                CliError::AmbiguousStation {
                    query,
                    stations,
                    lines,
                    ..
                } => {
                    let whole = favorite.stations.len() == 1 && refused_name(&key).is_none();
                    let save_again =
                        whole.then(|| save_as(&key, stations[0].first_stop_id(), saved));
                    CliError::AmbiguousStation {
                        query,
                        stations,
                        lines,
                        favorite: Some(UnclearFavorite {
                            name: key.clone(),
                            save_again,
                        }),
                    }
                }
                error => error,
            })?;
            Ok(Stop {
                station,
                lines: if lines.is_empty() {
                    saved_lines
                } else {
                    lines.clone()
                },
                direction: direction.unwrap_or(saved.direction),
                walk: match walk {
                    Walk::Unused => None,
                    Walk::Used(given) => given.or(saved.walk),
                },
            })
        })
        .collect::<Result<_, CliError>>()?;
    Ok(Target {
        stops,
        notes: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::path::PathBuf;

    use super::super::fav::LOOKED_UP;
    use super::*;
    use crate::cli::parse_direction;
    use crate::config::{Favorite, Stop};
    use crate::render::ColorMode;

    /// CFG-2: the note about a favorite's unknown lines names them all, says what's
    /// shown instead, and how to fix it, pointing to the config file's path wherever
    /// the output has it; there's none without unknown lines.
    #[test]
    fn unknown_lines_notes() {
        let with = |lines: &[&str]| Stop {
            station: "A41".to_owned(),
            name: String::new(),
            lines: lines.iter().map(|&line| line.to_owned()).collect(),
            direction: None,
            walk: None,
        };
        let note = |lines: &[&str], path| {
            unknown_lines_note("home", &with(lines), None, path, &Fix::Favorite)
                .map(|text| text.plain())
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
        let text = unknown_lines_note(
            "home",
            &with(&["ZZ"]),
            None,
            PathShown::Elsewhere,
            &Fix::Favorite,
        )
        .unwrap();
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

    /// A favorite `work` at Union Sq's L platform, for the L, going south, 4 minutes'
    /// walk from it; and `home` at Bedford Av, saved as a name rather than a stop ID, as
    /// a hand edit might.
    fn favorites() -> Favorites {
        let work = Favorite::from(Stop {
            station: "L03".to_owned(),
            name: "14 St-Union Sq".to_owned(),
            lines: vec!["L".to_owned()],
            direction: Some(Direction::South),
            walk: Some(4),
        });
        let home = Favorite::from(Stop {
            station: "bedford av".to_owned(),
            ..Stop::default()
        });
        Favorites::from([("work".to_owned(), work), ("home".to_owned(), home)])
    }

    /// CLI-4, CLI-8: station words resolve as a station, with no filters unless given.
    #[test]
    fn station_without_quotes() {
        let target = resolve_target(
            "union sq",
            &none(),
            Walk::Unused,
            &Favorites::new(),
            StationBy::Words,
        )
        .unwrap();
        assert_eq!(target.stops[0].station.name, "14 St-Union Sq");
        assert_eq!(target.stops[0].lines, Vec::<String>::new());
        assert_eq!(target.stops[0].direction, None);
    }

    /// CLI-5, CLI-6, CLI-8: a station's filters are the options given.
    #[test]
    fn direction_and_line_filters() {
        let given = filters(&["l"], Some("down"));
        let target = resolve_target(
            "union sq",
            &given,
            Walk::Unused,
            &Favorites::new(),
            StationBy::Words,
        )
        .unwrap();
        assert_eq!(target.stops[0].station.name, "14 St-Union Sq");
        assert_eq!(target.stops[0].lines, ["L"]);
        assert_eq!(target.stops[0].direction, Some(Direction::South));
        assert_eq!(
            target.stops[0].filter(),
            Filter {
                lines: vec!["L".to_owned()],
                direction: Some(Direction::South)
            }
        );
        let both = filters(&[], Some("both"));
        let target = resolve_target(
            "union sq",
            &both,
            Walk::Unused,
            &Favorites::new(),
            StationBy::Words,
        )
        .unwrap();
        assert_eq!(target.stops[0].direction, None);
    }

    /// CLI-8, CLI-11: the walking time is the one `--walk` gives, or else for a
    /// favorite, the one it saves, for a command that uses one; `alerts` doesn't.
    /// `--walk 0` turns a favorite's off.
    #[test]
    fn walking_time() {
        for (query, walk, expected) in [
            ("union sq", Walk::Used(Some(6)), Some(6)),
            ("union sq", Walk::Used(Some(0)), Some(0)),
            ("union sq", Walk::Used(None), None),
            ("union sq", Walk::Unused, None),
            ("work", Walk::Used(None), Some(4)),
            ("Work", Walk::Used(Some(2)), Some(2)),
            ("work", Walk::Used(Some(10)), Some(10)),
            ("work", Walk::Used(Some(0)), Some(0)),
            ("work", Walk::Unused, None),
            ("home", Walk::Used(None), None),
            ("home", Walk::Used(Some(3)), Some(3)),
        ] {
            let target =
                resolve_target(query, &none(), walk, &favorites(), StationBy::Words).unwrap();
            assert_eq!(target.stops[0].walk, expected, "{query} {walk:?}");
        }
    }

    /// CLI-8: a favorite's name, in any case, gives its station, lines and direction.
    #[test]
    fn favorite() {
        let target = resolve_target(
            "Work",
            &none(),
            Walk::Unused,
            &favorites(),
            StationBy::Words,
        )
        .unwrap();
        assert_eq!(target.stops[0].station.first_stop_id(), "R20");
        assert!(target.stops[0].station.has_stop("L03"));
        assert_eq!(target.stops[0].lines, ["L"]);
        assert_eq!(target.stops[0].direction, Some(Direction::South));
    }

    /// CLI-8: `-l` and `-d` override a favorite's lines and direction, and `-d both`
    /// overrides a saved direction.
    #[test]
    fn options_override_a_favorite() {
        let target = resolve_target(
            "work",
            &filters(&["4"], None),
            Walk::Unused,
            &favorites(),
            StationBy::Words,
        )
        .unwrap();
        assert_eq!(target.stops[0].lines, ["4"]);
        assert_eq!(target.stops[0].direction, Some(Direction::South));

        let target = resolve_target(
            "work",
            &filters(&[], Some("up")),
            Walk::Unused,
            &favorites(),
            StationBy::Words,
        )
        .unwrap();
        assert_eq!(target.stops[0].lines, ["L"]);
        assert_eq!(target.stops[0].direction, Some(Direction::North));

        let target = resolve_target(
            "work",
            &filters(&[], Some("both")),
            Walk::Unused,
            &favorites(),
            StationBy::Words,
        )
        .unwrap();
        assert_eq!(target.stops[0].direction, None);

        // `-l ,` names no lines, so the favorite's apply.
        let target = resolve_target(
            "work",
            &filters(&[","], None),
            Walk::Unused,
            &favorites(),
            StationBy::Words,
        )
        .unwrap();
        assert_eq!(target.stops[0].lines, ["L"]);
    }

    /// CLI-8, CFG-2: a favorite saved with a station name resolves that name.
    #[test]
    fn favorite_saved_as_a_name() {
        let target = resolve_target(
            "home",
            &none(),
            Walk::Unused,
            &favorites(),
            StationBy::Words,
        )
        .unwrap();
        assert_eq!(target.stops[0].station.name, "Bedford Av");
        assert_eq!(target.stops[0].direction, None);
    }

    /// CLI-8: a favorite's name only counts as a whole; anything else is a station
    /// name, even if it contains one.
    #[test]
    fn not_a_favorite() {
        // "work work" happens to look most like York St.
        let target = resolve_target(
            "work work",
            &none(),
            Walk::Unused,
            &favorites(),
            StationBy::Words,
        )
        .unwrap();
        assert_eq!(target.stops[0].station.name, "York St");
        assert_eq!(target.stops[0].lines, Vec::<String>::new());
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
        let gone = Favorite::from(Stop {
            station: "Z99".to_owned(),
            ..Stop::default()
        });
        let favorites = Favorites::from([("gone".to_owned(), gone)]);
        let error = resolve_target("Gone", &none(), Walk::Unused, &favorites, StationBy::Words)
            .unwrap_err();
        assert!(
            matches!(
                &error,
                CliError::NoStation { query, favorite: Some(name), .. }
                    if query == "Z99" && name == "gone"
            ),
            "{error:?}"
        );
    }

    /// A config file holding `favorites`, at `config.toml`, as [`read_config`] would
    /// load it, or why it couldn't.
    fn loaded(favorites: Result<Favorites, ConfigError>) -> Result<(Config, PathBuf), ConfigError> {
        favorites.map(|favorites| (Config::from(favorites), PathBuf::from("config.toml")))
    }

    /// Finds the target for `query`, with no `-l` or `-d`, among `favorites` as read
    /// from the config file, returning it and what was written to stderr.
    fn among(
        query: &str,
        favorites: Result<Favorites, ConfigError>,
    ) -> (Result<Target, CliError>, String) {
        let mut stderr = Vec::new();
        let mut sink = Sink::new(&mut stderr, ColorMode::Off, 80);
        let config = user_config(loaded(favorites), Uses::Favorites, &mut sink);
        let result = find_target(
            query,
            &none(),
            Walk::Unused,
            config,
            StationBy::Words,
            &mut sink,
        );
        drop(sink);
        (result, String::from_utf8(stderr).unwrap())
    }

    /// CFG-3, OUT-1: a config file that can't be found, read or parsed is skipped,
    /// after a note on stderr that says why and what's skipped, on one line however
    /// long, so the path can be copied whole. The query is then looked up as a station.
    #[test]
    fn unreadable_config() {
        /// Makes an error about the config file at a path.
        type MakeError = fn(&Path) -> ConfigError;
        let path = PathBuf::from("/home/me/.config/subway/config.toml");
        let errors: [(MakeError, &str); 3] = [
            (
                |_| ConfigError::NoLocation {
                    variables: "XDG_CONFIG_HOME or HOME",
                },
                "can't find a config directory: set XDG_CONFIG_HOME or HOME.",
            ),
            (
                |path| ConfigError::Read {
                    path: path.to_owned(),
                    source: io::Error::from(io::ErrorKind::PermissionDenied),
                },
                "couldn't read /home/me/.config/subway/config.toml: permission denied.",
            ),
            (
                |path| ConfigError::Malformed {
                    path: path.to_owned(),
                    position: Some((1, 16)),
                    message: "unclosed table, expected `]`".to_owned(),
                },
                "/home/me/.config/subway/config.toml isn't valid TOML at line 1, column 16: \
                 unclosed table, expected `]`.",
            ),
        ];
        for (error, says) in errors {
            let (target, stderr) = among("bedford av", Err(error(&path)));
            let target = target.unwrap();
            assert_eq!(target.stops[0].station.name, "Bedford Av");
            let note = format!("{says} Skipping favorites.");
            assert_eq!(stderr, format!("Note: {note}\n"));
            assert_eq!(target.notes, [note]);

            // Where the settings are used too, they're skipped too.
            let mut stderr = Vec::new();
            let mut sink = Sink::new(&mut stderr, ColorMode::Off, 80);
            let config = user_config(Err(error(&path)), Uses::FavoritesAndSettings, &mut sink);
            drop(sink);
            let note = format!("{says} Skipping favorites and settings.");
            assert_eq!(
                String::from_utf8(stderr).unwrap(),
                format!("Note: {note}\n")
            );
            assert_eq!(config.notes, [note]);
        }
    }

    /// CFG-4: each favorite named after a command, in any of the commands, gets a
    /// note naming it and the command; no other favorite does.
    #[test]
    fn hidden_favorites() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let entries: String = ["search", "home", "completions", "Help", "searches"]
            .iter()
            .map(|key| format!("[favorites.{key}]\nstation = \"L08\"\n"))
            .collect::<Vec<_>>()
            .concat();
        std::fs::write(&path, entries).unwrap();
        let config = config::load_config(&path).unwrap();
        let notes: Vec<String> = hidden_favorite_notes(&config, &path)
            .iter()
            .map(Text::plain)
            .collect();
        let note = |key: &str| {
            format!(
                "Note: the favorite \"{key}\" is hidden by the command \"subway {}\"; \
                 rename it in {}.",
                key.to_lowercase(),
                path.display()
            )
        };
        assert_eq!(notes, [note("completions"), note("Help"), note("search")]);
        let others = Config::from(favorites());
        assert_eq!(hidden_favorite_notes(&others, &path), []);
    }

    /// CFG-4: each favorite named like a stop ID, in any case and with spaces around it,
    /// gets a note naming it as written, the stop ID and its station, in the order of
    /// their names; a name that only starts like one doesn't.
    #[test]
    fn favorites_hidden_by_stop_ids() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "[favorites.L08]\nstation = \"635\"\n\n[favorites.\" 635 \"]\nstation = \"L08\"\n\n\
             [favorites.l08x]\nstation = \"L08\"\n\n[favorites.home]\nstation = \"L08\"\n",
        )
        .unwrap();
        let config = config::load_config(&path).unwrap();
        let notes: Vec<String> = hidden_favorite_notes(&config, &path)
            .iter()
            .map(Text::plain)
            .collect();
        let note = |key: &str, stop_id: &str, station: &str| {
            format!(
                "Note: the favorite \"{key}\" is hidden by the stop ID {stop_id}, which always \
                 means its station, {station}, so the favorite can't be shown by that name; \
                 rename it in {}.",
                path.display()
            )
        };
        assert_eq!(
            notes,
            [
                note(" 635 ", "635", "14 St-Union Sq"),
                note("L08", "L08", "Bedford Av")
            ]
        );
    }

    /// CLI-8: a typed stop ID, in any case and with spaces around it, is its station,
    /// with the options as given, even where a favorite has that name; a station's
    /// name is still a favorite's, if one has it. A favorite's notes, and the note about
    /// an entry without a station, aren't written for a stop ID.
    #[test]
    fn stop_ids_before_favorites() {
        let at_union_sq = |lines: &[&str]| {
            Favorite::from(Stop {
                station: "635".to_owned(),
                lines: lines.iter().map(|&line| line.to_owned()).collect(),
                ..Stop::default()
            })
        };
        let mut favorites = favorites();
        favorites.insert("l08".to_owned(), at_union_sq(&["6", "ZZ"]));
        favorites.insert("bedford av".to_owned(), at_union_sq(&["6"]));
        for query in ["L08", "l08", " l08 "] {
            let target = resolve_target(
                query,
                &none(),
                Walk::Used(None),
                &favorites,
                StationBy::Words,
            )
            .unwrap();
            assert_eq!(target.stops.len(), 1);
            assert_eq!(target.stops[0].station.name, "Bedford Av", "{query:?}");
            assert_eq!(target.stops[0].lines, Vec::<String>::new());
        }
        let target = resolve_target(
            "bedford av",
            &none(),
            Walk::Unused,
            &favorites,
            StationBy::Words,
        )
        .unwrap();
        assert_eq!(target.stops[0].station.name, "14 St-Union Sq");

        let config = UserConfig {
            favorites: favorites.clone(),
            ..UserConfig::default()
        };
        assert!(!config.is_favorite("L08"));
        assert!(!config.is_favorite(" l08"));
        assert!(config.is_favorite("Bedford Av"));

        // No note about the favorite's line that doesn't exist, nor about an entry of
        // the name without a station.
        for (favorites, stationless) in [
            (favorites, BTreeMap::new()),
            (
                Favorites::new(),
                BTreeMap::from([("l08".to_owned(), ("L08".to_owned(), Stationless::EmptyList))]),
            ),
        ] {
            let config = UserConfig {
                favorites,
                stationless,
                ..UserConfig::default()
            };
            let mut stderr = Vec::new();
            let mut sink = Sink::new(&mut stderr, ColorMode::Off, 80);
            let target = find_target(
                "L08",
                &none(),
                Walk::Unused,
                config,
                StationBy::Words,
                &mut sink,
            )
            .unwrap();
            drop(sink);
            assert_eq!(target.stops[0].station.name, "Bedford Av");
            assert_eq!(target.notes, Vec::<String>::new());
            assert_eq!(String::from_utf8(stderr).unwrap(), "");
        }
    }

    /// CFG-4: reading the config file writes the notes about hidden favorites, each on
    /// a line of its own, and keeps them for the target.
    #[test]
    fn hidden_favorites_when_read() {
        let mut favorites = favorites();
        favorites.insert("show".to_owned(), Favorite::from(Stop::default()));
        let mut stderr = Vec::new();
        let mut sink = Sink::new(&mut stderr, ColorMode::Off, 20);
        let config = user_config(loaded(Ok(favorites)), Uses::Favorites, &mut sink);
        let target = find_target(
            "work",
            &none(),
            Walk::Unused,
            config,
            StationBy::Words,
            &mut sink,
        )
        .unwrap();
        drop(sink);
        let message = "the favorite \"show\" is hidden by the command \"subway show\"; rename \
                       it in config.toml.";
        assert_eq!(
            String::from_utf8(stderr).unwrap(),
            format!("Note: {message}\n")
        );
        assert_eq!(target.notes, [message]);
    }

    /// CLI-11: each problem in the `[settings]` table gets a note naming the setting
    /// as written, saying what applies instead, and where to fix it.
    #[test]
    fn setting_notes() {
        let path = Path::new("/home/me/.config/subway/config.toml");
        let invalid = |setting, value: &str| SettingProblem::Invalid {
            setting,
            value: value.to_owned(),
        };
        for (problem, expected) in [
            (
                invalid(Setting::Window, "200"),
                "the setting window = 200 isn't a whole number of minutes from 1 to 90, so \
                 the default, 30, applies",
            ),
            (
                invalid(Setting::Interval, r#""15""#),
                r#"the setting interval = "15" isn't a whole number of seconds, 10 or more, so the default, 30, applies"#,
            ),
            (
                invalid(Setting::Alerts, "0"),
                "the setting alerts = 0 isn't true or false, so the default, true, applies",
            ),
            (
                SettingProblem::Unknown {
                    key: "windw".to_owned(),
                    value: "20".to_owned(),
                },
                "the setting windw = 20 isn't one of subway's settings (window, interval, \
                 alerts and default), so it's ignored",
            ),
            (
                invalid(Setting::Default, "3"),
                "the setting default = 3 isn't a favorite's name in quotes, so there's no \
                 default favorite",
            ),
            (
                SettingProblem::NotATable {
                    value: "20".to_owned(),
                },
                "settings = 20 isn't a table of settings, so the defaults apply",
            ),
        ] {
            assert_eq!(
                setting_note(&problem, path).plain(),
                format!("Note: {expected}; fix it in {}.", path.display())
            );
        }
    }

    /// CLI-11: the settings come with a note on stderr for each problem, on one line
    /// however long, so the path can be copied whole; the notes are kept, after any
    /// before them, and written only once.
    #[test]
    fn settings_with_notes() {
        let mut config = UserConfig {
            settings: Settings {
                interval: Some(15),
                ..Settings::default()
            },
            problems: vec![
                SettingProblem::Invalid {
                    setting: Setting::Window,
                    value: "200".to_owned(),
                },
                SettingProblem::Unknown {
                    key: "windw".to_owned(),
                    value: "20".to_owned(),
                },
            ],
            path: PathBuf::from("config.toml"),
            notes: vec!["Earlier.".to_owned()],
            ..UserConfig::default()
        };
        let mut stderr = Vec::new();
        let mut sink = Sink::new(&mut stderr, ColorMode::Off, 20);
        assert_eq!(config.settings(&mut sink).interval, Some(15));
        assert_eq!(config.settings(&mut sink).interval, Some(15));
        drop(sink);
        let window = "the setting window = 200 isn't a whole number of minutes from 1 to 90, \
                      so the default, 30, applies; fix it in config.toml.";
        let unknown = "the setting windw = 20 isn't one of subway's settings (window, interval, \
                     alerts and default), so it's ignored; fix it in config.toml.";
        assert_eq!(
            String::from_utf8(stderr).unwrap(),
            format!("Note: {window}\nNote: {unknown}\n")
        );
        assert_eq!(config.notes, ["Earlier.", window, unknown]);
        let target = find_target(
            "union sq",
            &none(),
            Walk::Unused,
            config,
            StationBy::Words,
            &mut Sink::new(Vec::new(), ColorMode::Off, 80),
        )
        .unwrap();
        assert_eq!(target.notes, ["Earlier.", window, unknown]);
    }

    /// CLI-3, CFG-4: without a station, `show` shows the default favorite, if it's one
    /// of the favorites and a command or a stop ID doesn't hide it; otherwise it says
    /// why it can't,
    /// and whether the config file was skipped.
    #[test]
    fn default_favorite() {
        let config = |default: Option<&str>, favorites: Favorites| UserConfig {
            favorites,
            settings: Settings {
                default: default.map(str::to_owned),
                ..Settings::default()
            },
            ..UserConfig::default()
        };
        let mut with_search = favorites();
        with_search.insert("search".to_owned(), Favorite::from(Stop::default()));
        let mut with_l08 = favorites();
        with_l08.insert("l08".to_owned(), Favorite::from(Stop::default()));
        let mut stderr = Sink::new(io::sink(), ColorMode::Off, 80);
        assert_eq!(
            config(Some("work"), favorites())
                .default_favorite(&mut stderr)
                .unwrap(),
            "work"
        );
        for (config, expected) in [
            (
                config(None, favorites()),
                CliError::NoDefault {
                    favorites_skipped: false,
                },
            ),
            (
                UserConfig {
                    skipped: true,
                    ..UserConfig::default()
                },
                CliError::NoDefault {
                    favorites_skipped: true,
                },
            ),
            (
                config(Some("gym"), favorites()),
                CliError::DefaultGone {
                    name: "gym".to_owned(),
                    any_favorites: true,
                    any_skipped: false,
                    favorites_unreadable: false,
                },
            ),
            (
                config(Some("gym"), Favorites::new()),
                CliError::DefaultGone {
                    name: "gym".to_owned(),
                    any_favorites: false,
                    any_skipped: false,
                    favorites_unreadable: false,
                },
            ),
            (
                UserConfig {
                    favorites_unreadable: true,
                    ..config(Some("gym"), Favorites::new())
                },
                CliError::DefaultGone {
                    name: "gym".to_owned(),
                    any_favorites: false,
                    any_skipped: false,
                    favorites_unreadable: true,
                },
            ),
            (
                config(Some("search"), favorites()),
                CliError::DefaultGone {
                    name: "search".to_owned(),
                    any_favorites: true,
                    any_skipped: false,
                    favorites_unreadable: false,
                },
            ),
            (
                config(Some("search"), with_search),
                CliError::DefaultHidden {
                    name: "search".to_owned(),
                    station: None,
                },
            ),
            (
                config(Some("l08"), with_l08),
                CliError::DefaultHidden {
                    name: "l08".to_owned(),
                    station: Some("Bedford Av".to_owned()),
                },
            ),
        ] {
            let error = config.default_favorite(&mut stderr).unwrap_err();
            assert_eq!(format!("{error:?}"), format!("{expected:?}"));
        }
    }

    /// CFG-2, CLI-9, OUT-1: a config file whose `favorites` isn't a table has its
    /// favorites read as none, after a note on stderr, on one line however long, so the
    /// path can be copied whole, saying why and how a favorite should look; the
    /// target keeps it. A query that matches no station may have been meant as a
    /// favorite, so the error points to the note. The settings still read, and a
    /// missing or empty `favorites` gets no note.
    #[test]
    fn favorites_not_a_table() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let note = format!(
            "the favorites in {} can't be read, since favorites isn't a table; each \
             favorite should be a table of its own, named in its header, such as \
             [favorites.home].",
            path.display()
        );
        let read = |text: &str, uses| {
            std::fs::write(&path, text).unwrap();
            let loaded = config::load_config(&path).map(|config| (config, path.clone()));
            let mut stderr = Vec::new();
            let mut sink = Sink::new(&mut stderr, ColorMode::Off, 80);
            let config = user_config(loaded, uses, &mut sink);
            drop(sink);
            (config, String::from_utf8(stderr).unwrap())
        };
        for text in [
            "favorites = 3\n",
            "favorites = [\"home\"]\n",
            "[[favorites]]\nname = \"home\"\nstation = \"L08\"\n",
        ] {
            let (config, stderr) = read(text, Uses::Favorites);
            assert_eq!(stderr, format!("Note: {note}\n"), "{text}");
            let mut sink = Sink::new(io::sink(), ColorMode::Off, 80);
            let target = find_target(
                "bedford av",
                &none(),
                Walk::Unused,
                config,
                StationBy::Words,
                &mut sink,
            );
            assert_eq!(target.unwrap().notes, std::slice::from_ref(&note), "{text}");

            let (config, _) = read(text, Uses::Favorites);
            let mut sink = Sink::new(io::sink(), ColorMode::Off, 80);
            let error = find_target(
                "home",
                &none(),
                Walk::Unused,
                config,
                StationBy::Words,
                &mut sink,
            );
            assert!(
                matches!(
                    &error,
                    Err(CliError::NoStation { query, favorite: None, favorites_skipped: true })
                        if query == "home"
                ),
                "{text}: {error:?}"
            );
        }
        let (mut config, stderr) = read(
            "favorites = 3\n\n[settings]\nwindow = 20\ndefault = \"home\"\n",
            Uses::FavoritesAndSettings,
        );
        assert_eq!(stderr, format!("Note: {note}\n"));
        let mut sink = Sink::new(io::sink(), ColorMode::Off, 80);
        assert_eq!(config.settings(&mut sink).window, Some(20));
        assert!(matches!(
            config.default_favorite(&mut sink),
            Err(CliError::DefaultGone {
                favorites_unreadable: true,
                ..
            })
        ));
        for text in ["", "[favorites]\n", "[settings]\nwindow = 20\n"] {
            let (config, stderr) = read(text, Uses::FavoritesAndSettings);
            assert_eq!(stderr, "", "{text}");
            assert!(config.notes.is_empty(), "{text}");
            let mut sink = Sink::new(io::sink(), ColorMode::Off, 80);
            let error = find_target(
                "home",
                &none(),
                Walk::Unused,
                config,
                StationBy::Words,
                &mut sink,
            );
            assert!(
                matches!(
                    &error,
                    Err(CliError::NoStation {
                        favorites_skipped: false,
                        ..
                    })
                ),
                "{text}: {error:?}"
            );
        }
    }

    /// CLI-3: `subway` alone runs `show` when the config file names a default, valid
    /// or not, or is there but can't be read or parsed; otherwise, with no file, no
    /// default in it, nowhere to look for it, or a path where no file can be, it
    /// prints the help.
    #[test]
    fn names_a_default() {
        let parsed = |text: &str| {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("config.toml");
            std::fs::write(&path, text).unwrap();
            config::load_config(&path)
        };
        let read_error = |kind| {
            Err(ConfigError::Read {
                path: PathBuf::from("config.toml"),
                source: io::Error::from(kind),
            })
        };
        for (loaded, expected) in [
            (parsed("[settings]\ndefault = \"home\"\n"), true),
            (parsed("[settings]\ndefault = 3\n"), true),
            (parsed(""), false),
            (parsed("[settings]\nwindow = 10\n"), false),
            (Ok(Config::default()), false),
            (Err(ConfigError::NoLocation { variables: "HOME" }), false),
            (read_error(io::ErrorKind::NotADirectory), false),
            (read_error(io::ErrorKind::IsADirectory), false),
            (read_error(io::ErrorKind::PermissionDenied), true),
            (
                Err(ConfigError::Malformed {
                    path: PathBuf::from("config.toml"),
                    position: None,
                    message: "expected `=`".to_owned(),
                }),
                true,
            ),
        ] {
            let what = format!("{loaded:?}");
            assert_eq!(names_default_in(loaded), expected, "{what}");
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
        assert_eq!(target.stops[0].lines, ["L"]);
        assert_eq!(target.notes, Vec::<String>::new());
        assert_eq!(stderr, "");
    }

    /// CFG-2: a favorite with lines that aren't subway lines is used after a note on
    /// stderr, which the target keeps, without "Note:"; with `-l`, its lines aren't
    /// used, so there's no note.
    #[test]
    fn favorite_with_unknown_lines() {
        let home = Favorite::from(Stop {
            station: "L08".to_owned(),
            lines: vec!["L".to_owned(), "ZZ".to_owned()],
            ..Stop::default()
        });
        let favorites = || Ok(Favorites::from([("home".to_owned(), home.clone())]));
        let (target, stderr) = among("home", favorites());
        let target = target.unwrap();
        assert_eq!(target.stops[0].lines, ["L"]);
        let message = "Favorite \"home\" names ZZ, which isn't a subway line; it's left out. \
                       Fix the favorite in the config file (subway fav list shows where), or \
                       save it again with subway fav add.";
        assert_eq!(target.notes, [message]);
        assert_eq!(stderr.replace('\n', " "), format!("Note: {message} "));

        let mut stderr = Vec::new();
        let mut sink = Sink::new(&mut stderr, ColorMode::Off, 80);
        let given = filters(&["4"], None);
        let config = user_config(loaded(favorites()), Uses::Favorites, &mut sink);
        let target = find_target(
            "home",
            &given,
            Walk::Unused,
            config,
            StationBy::Words,
            &mut sink,
        )
        .unwrap();
        drop(sink);
        assert_eq!(target.notes, Vec::<String>::new());
        assert_eq!(stderr, b"");
    }

    /// CFG-2: the note about a favorite's `walk` that isn't valid quotes it as TOML,
    /// says it's ignored and how to fix it, pointing to the config file's path wherever
    /// the output has it.
    #[test]
    fn invalid_walk_notes() {
        let note = |path| invalid_walk_note("home", "\"6\"", None, path, &Fix::Favorite).plain();
        let says = "Note: Favorite \"home\" has walk = \"6\", which isn't a whole number of \
                    minutes from 0 to 60, so it's ignored. Fix the favorite in the config \
                    file";
        assert_eq!(
            note(PathShown::Elsewhere),
            format!("{says} (subway fav list shows where), or save it again with subway fav add.")
        );
        assert_eq!(
            note(PathShown::Above),
            format!("{says} above, or save it again with subway fav add.")
        );
        assert_eq!(
            note(PathShown::InJson),
            format!(
                "{says} (its path is in the JSON's config_file), or save it again with \
                 subway fav add."
            )
        );
    }

    /// CFG-2, CLI-11: a favorite whose `walk` isn't valid has no walking time, and is
    /// shown after a note on stderr, which the target keeps, along with any about its
    /// lines; with `--walk`, or for a command that doesn't use a walking time, its
    /// walking time isn't used, so there's no note.
    #[test]
    fn favorite_with_invalid_walk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "[favorites.home]\nstation = \"L08\"\nlines = [\"ZZ\"]\nwalk = 90\n\
             [favorites.work]\nstation = \"635\"\nwalk = 5\n",
        )
        .unwrap();
        let find = |query: &str, walk| {
            let mut stderr = Vec::new();
            let mut sink = Sink::new(&mut stderr, ColorMode::Off, 400);
            let config = config::load_config(&path).map(|config| (config, path.clone()));
            let config = user_config(config, Uses::FavoritesAndSettings, &mut sink);
            let target =
                find_target(query, &none(), walk, config, StationBy::Words, &mut sink).unwrap();
            drop(sink);
            (target, String::from_utf8(stderr).unwrap())
        };
        let lines = "Favorite \"home\" names ZZ, which isn't a subway line, so the favorite \
                     shows every line. Fix the favorite in the config file (subway fav list \
                     shows where), or save it again with subway fav add.";
        let walk = "Favorite \"home\" has walk = 90, which isn't a whole number of minutes \
                    from 0 to 60, so it's ignored. Fix the favorite in the config file \
                    (subway fav list shows where), or save it again with subway fav add.";
        let (target, stderr) = find("home", Walk::Used(None));
        assert_eq!(target.stops[0].walk, None);
        assert_eq!(target.notes, [lines, walk]);
        assert_eq!(stderr, format!("Note: {lines}\nNote: {walk}\n"));

        for walk in [Walk::Used(Some(3)), Walk::Unused] {
            let (target, stderr) = find("home", walk);
            assert_eq!(target.notes, [lines], "{walk:?}");
            assert_eq!(stderr, format!("Note: {lines}\n"), "{walk:?}");
        }
        // Another favorite's walk is no concern.
        let (target, stderr) = find("work", Walk::Used(None));
        assert_eq!(target.stops[0].walk, Some(5));
        assert_eq!(target.notes, Vec::<String>::new());
        assert_eq!(stderr, "");
    }

    /// CFG-2: the note about a favorite's `direction` that can't be read quotes it as
    /// TOML, says the favorite shows both directions until it's fixed and how to fix
    /// it, pointing to the config file's path wherever the output has it; for one of
    /// several stations, it says which, and to save that station again.
    #[test]
    fn invalid_direction_notes() {
        let note =
            |path| invalid_direction_note("home", "\"nroth\"", None, path, &Fix::Favorite).plain();
        let says = "Note: Favorite \"home\" has direction = \"nroth\", which isn't \
                    N/up/uptown or S/down/downtown, so the favorite shows both directions \
                    until it's fixed. Fix the favorite in the config file";
        assert_eq!(
            note(PathShown::Elsewhere),
            format!("{says} (subway fav list shows where), or save it again with subway fav add.")
        );
        assert_eq!(
            note(PathShown::Above),
            format!("{says} above, or save it again with subway fav add.")
        );
        assert_eq!(
            note(PathShown::InJson),
            format!(
                "{says} (its path is in the JSON's config_file), or save it again with \
                 subway fav add."
            )
        );
        let fix = Fix::Station {
            command: "subway fav add commute G28 -l G --append".to_owned(),
            adding: " (with -d up or -d down for one direction)",
        };
        assert_eq!(
            invalid_direction_note("commute", "1", Some("Nassau Av"), PathShown::Above, &fix)
                .plain(),
            "Note: At Nassau Av, favorite \"commute\" has direction = 1, which isn't \
             N/up/uptown or S/down/downtown, so the favorite shows both directions there \
             until it's fixed. Fix the favorite in the config file above, or save the station \
             again with subway fav add commute G28 -l G --append (with -d up or -d down for one \
             direction)."
        );
    }

    /// CFG-2, CLI-16: a note about one of a favorite's several stations gives the whole
    /// command that saves it again, with its lines that exist, direction and walking
    /// time, and by its stop ID, however it's saved. Where `fav add` wouldn't replace
    /// that entry alone, as its saved name fits no station or several, or the favorite
    /// has the station twice with the same lines, it gives none. The command is bold,
    /// and isn't split where it fits on a line.
    #[test]
    fn stations_saved_again() {
        let stop = |station: &str, lines: &[&str]| Stop {
            station: station.to_owned(),
            lines: lines.iter().map(|&line| line.to_owned()).collect(),
            ..Stop::default()
        };
        let favorite = Favorite {
            stations: vec![
                Stop {
                    direction: Some(Direction::South),
                    walk: Some(6),
                    ..stop("bedford av", &["ZZ", "L"])
                },
                Stop {
                    direction: Some(Direction::North),
                    walk: Some(0),
                    ..stop("635", &["4", "6X"])
                },
                stop("L03", &["L"]),
                stop("union sq", &[]),
                stop("86 st", &["1"]),
                stop("xyzzy", &[]),
                stop("G28", &["G", "QQ"]),
                Stop {
                    direction: Some(Direction::North),
                    ..stop("nassau av", &["G"])
                },
            ],
        };
        let stop_ids = replaceable_stations(&favorite);
        let fixes: Vec<Fix> = favorite
            .stations
            .iter()
            .zip(&stop_ids)
            .map(|(stop, &stop_id)| fix_station("my way", stop, stop_id, false, false))
            .collect();
        let commands: Vec<Option<String>> = fixes
            .iter()
            .map(|fix| match fix {
                Fix::Station { command, adding } => {
                    assert_eq!(*adding, "");
                    Some(command.clone())
                }
                fix => {
                    assert_eq!(*fix, Fix::File);
                    None
                }
            })
            .collect();
        let commands: Vec<Option<&str>> = commands.iter().map(Option::as_deref).collect();
        assert_eq!(
            commands,
            [
                Some("subway fav add 'my way' L08 -l L -d down --walk 6 --append"),
                Some("subway fav add 'my way' R20 -l 4,6X -d up --append"),
                Some("subway fav add 'my way' R20 -l L --append"),
                Some("subway fav add 'my way' R20 --append"),
                None,
                None,
                None,
                None,
            ]
        );

        let command = commands[0].unwrap();
        let elsewhere = PathShown::Elsewhere;
        let note = invalid_walk_note("my way", "90", Some("L08"), elsewhere, &fixes[0]);
        let command_span = note.spans().iter().find(|span| span.text() == command);
        assert!(
            command_span
                .unwrap()
                .style()
                .get_effects()
                .contains(anstyle::Effects::BOLD)
        );
        for width in command.len() + 1..120 {
            let lines = crate::render::wrap(&note, width, None);
            assert!(
                lines.iter().any(|line| line.plain().contains(command)),
                "{width}"
            );
        }
    }

    /// CFG-2: the notes about a favorite look its stations up only to say how to fix one,
    /// and then once each, however many notes there are: by name, a station is compared
    /// with every station's, so a favorite of many would keep every command that uses it
    /// waiting. So a favorite with nothing wrong, or nothing wrong in what's used of it,
    /// looks none up, nor does one whose name `subway fav add` refuses.
    #[test]
    fn notes_look_stations_up_once() {
        let names = [
            "bedford av",
            "nassau av",
            "L08",
            "union sq",
            "xyzzy",
            "86 st",
        ];
        let favorite = |lines: &[&str]| Favorite {
            stations: names
                .iter()
                .cycle()
                .take(48)
                .map(|&station| Stop {
                    station: station.to_owned(),
                    lines: lines.iter().map(|&line| line.to_owned()).collect(),
                    ..Stop::default()
                })
                .collect(),
        };
        let every = |value: &str| (0..48).map(|index| (index, value.to_owned())).collect();
        let clean = FavoriteProblems::default();
        let wrong = FavoriteProblems {
            invalid_walks: every("90"),
            invalid_directions: every("1"),
            ..FavoriteProblems::default()
        };
        let every_part = Used {
            lines: true,
            direction: true,
            walk: true,
        };
        let no_part = Used {
            lines: false,
            direction: false,
            walk: false,
        };
        for (name, lines, problems, used, notes, looked_up) in [
            ("commute", "L", &clean, every_part, 0, 0),
            ("commute", "ZZ", &wrong, no_part, 0, 0),
            ("commute", "ZZ", &clean, every_part, 48, 48),
            ("commute", "ZZ", &wrong, every_part, 3 * 48, 48),
            ("635", "ZZ", &wrong, every_part, 3 * 48, 0),
        ] {
            LOOKED_UP.set(0);
            let found = favorite_notes(
                name,
                &favorite(&[lines]),
                problems,
                PathShown::Elsewhere,
                used,
            );
            assert_eq!(found.len(), notes, "{name} {lines}");
            assert_eq!(LOOKED_UP.get(), looked_up, "{name} {lines} {notes}");
        }
    }

    /// CFG-2, CLI-8: a favorite whose `direction` can't be read, misspelled, empty or
    /// of the wrong type, shows both directions, after a note on stderr, which the
    /// target keeps, between those about its lines and its walking time, for `show`
    /// and `alerts` alike; with `-d`, `both` included, its direction isn't used, so
    /// there's no note. A direction that reads, in any of its words, gets none.
    #[test]
    fn favorite_with_invalid_direction() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "[favorites.home]\nstation = \"L08\"\nlines = [\"ZZ\"]\ndirection = \"nroth\"\n\
             walk = 90\n\
             [favorites.empty]\nstation = \"L08\"\ndirection = \"\"\n\
             [favorites.number]\nstation = \"L08\"\ndirection = 1\n\
             [favorites.up]\nstation = \"L08\"\ndirection = \" Uptown \"\n\
             [favorites.both]\nstation = \"L08\"\ndirection = \"both\"\n",
        )
        .unwrap();
        let find = |query: &str, direction: Option<&str>, walk| {
            let mut stderr = Vec::new();
            let mut sink = Sink::new(&mut stderr, ColorMode::Off, 400);
            let config = config::load_config(&path).map(|config| (config, path.clone()));
            let config = user_config(config, Uses::FavoritesAndSettings, &mut sink);
            let given = filters(&[], direction);
            let target =
                find_target(query, &given, walk, config, StationBy::Words, &mut sink).unwrap();
            drop(sink);
            (target, String::from_utf8(stderr).unwrap())
        };
        let fix = " Fix the favorite in the config file (subway fav list shows where), or save \
                   it again with subway fav add.";
        let says = |name: &str, value: &str| {
            format!(
                "Favorite \"{name}\" has direction = {value}, which isn't N/up/uptown or \
                 S/down/downtown, so the favorite shows both directions until it's fixed.{fix}"
            )
        };
        let lines = format!(
            "Favorite \"home\" names ZZ, which isn't a subway line, so the favorite shows every \
             line.{fix}"
        );
        let walk = format!(
            "Favorite \"home\" has walk = 90, which isn't a whole number of minutes from 0 to \
             60, so it's ignored.{fix}"
        );
        let direction = says("home", "\"nroth\"");
        let (target, stderr) = find("home", None, Walk::Used(None));
        assert_eq!(target.stops[0].direction, None);
        assert_eq!(target.notes, [&*lines, &direction, &walk]);
        assert_eq!(
            stderr,
            format!("Note: {lines}\nNote: {direction}\nNote: {walk}\n")
        );
        let (target, stderr) = find("home", None, Walk::Unused);
        assert_eq!(target.notes, [&*lines, &direction]);
        assert_eq!(stderr, format!("Note: {lines}\nNote: {direction}\n"));
        for given in ["up", "both"] {
            let (target, stderr) = find("home", Some(given), Walk::Unused);
            assert_eq!(target.notes, [&*lines], "{given}");
            assert_eq!(stderr, format!("Note: {lines}\n"), "{given}");
        }

        for (name, value) in [("empty", "\"\""), ("number", "1")] {
            let note = says(name, value);
            let (target, stderr) = find(name, None, Walk::Used(None));
            assert_eq!(target.stops[0].direction, None, "{name}");
            assert_eq!(target.notes, [&*note], "{name}");
            assert_eq!(stderr, format!("Note: {note}\n"), "{name}");
        }
        for (name, expected) in [("up", Some(Direction::North)), ("both", None)] {
            let (target, stderr) = find(name, None, Walk::Used(None));
            assert_eq!(target.stops[0].direction, expected, "{name}");
            assert_eq!(target.notes, Vec::<String>::new(), "{name}");
            assert_eq!(stderr, "", "{name}");
        }
    }

    /// The target for `query` among the favorites in the config file at `path`, with
    /// `-l` lines `lines` and the walking time `walk`, and what was written to stderr,
    /// at 400 columns, so each note is on a line.
    fn find_in(
        path: &Path,
        query: &str,
        lines: &[&str],
        walk: Walk,
    ) -> (Result<Target, CliError>, String) {
        let mut stderr = Vec::new();
        let mut sink = Sink::new(&mut stderr, ColorMode::Off, 400);
        let config = config::load_config(path).map(|config| (config, path.to_owned()));
        let config = user_config(config, Uses::FavoritesAndSettings, &mut sink);
        let target = find_target(
            query,
            &filters(lines, None),
            walk,
            config,
            StationBy::Words,
            &mut sink,
        );
        drop(sink);
        (target, String::from_utf8(stderr).unwrap())
    }

    /// The `notes` as written to stderr, each after "Note:" on a line of its own.
    fn as_written(notes: &[&String]) -> String {
        notes
            .iter()
            .map(|note| format!("Note: {note}\n"))
            .collect::<Vec<_>>()
            .concat()
    }

    /// CLI-8: a favorite of several stations is a target of each, in order, with its
    /// own lines, direction and walking time, unless `-l` and `-d` give some for every
    /// station; for a command that doesn't use walking times, none.
    #[test]
    fn favorite_of_several_stations() {
        let commute = Favorite {
            stations: vec![
                Stop {
                    station: "L08".to_owned(),
                    lines: vec!["L".to_owned()],
                    direction: Some(Direction::North),
                    walk: Some(6),
                    ..Stop::default()
                },
                Stop {
                    station: "nassau av".to_owned(),
                    ..Stop::default()
                },
            ],
        };
        let favorites = Favorites::from([("commute".to_owned(), commute)]);
        let target = resolve_target(
            "commute",
            &none(),
            Walk::Used(None),
            &favorites,
            StationBy::Words,
        )
        .unwrap();
        let [bedford, nassau] = &target.stops[..] else {
            panic!("{target:?}");
        };
        assert_eq!(bedford.station.name, "Bedford Av");
        assert_eq!(bedford.lines, ["L"]);
        assert_eq!(bedford.direction, Some(Direction::North));
        assert_eq!(bedford.walk, Some(6));
        assert_eq!(nassau.station.name, "Nassau Av");
        assert_eq!(nassau.lines, Vec::<String>::new());
        assert_eq!(nassau.direction, None);
        assert_eq!(nassau.walk, None);
        let given = filters(&["g"], Some("down"));
        let target = resolve_target(
            "commute",
            &given,
            Walk::Unused,
            &favorites,
            StationBy::Words,
        )
        .unwrap();
        for stop in &target.stops {
            assert_eq!(stop.lines, ["G"]);
            assert_eq!(stop.direction, Some(Direction::South));
            assert_eq!(stop.walk, None);
        }
        // --walk, even 0, is for one station.
        for minutes in [0, 6] {
            let error = resolve_target(
                "Commute",
                &none(),
                Walk::Used(Some(minutes)),
                &favorites,
                StationBy::Words,
            )
            .unwrap_err();
            assert!(
                matches!(&error, CliError::WalkForSeveral { name, stations: 2 } if name == "commute"),
                "{error:?}"
            );
        }
    }

    /// CFG-2: a favorite that lists its stations gets a note for a station in its own
    /// table, which is ignored, and for entries of the list without a station, which
    /// are left out, whatever is used of it; then for each station, saying which, a
    /// note for lines that don't exist, unless `-l` is given, for a `direction` that
    /// can't be read, and for a `walk` that isn't valid, when its walking time would be
    /// used, all ending the same; a station after an entry without one is still named right. The target
    /// keeps the notes.
    #[test]
    fn notes_for_several_stations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "[favorites.commute]\nstation = \"635\"\nwalk = 3\n\n\
             [[favorites.commute.stations]]\nstation = \"L08\"\nname = \"Bedford Av\"\n\
             lines = [\"L\", \"ZZ\"]\ndirection = \"sideways\"\nwalk = 90\n\n\
             [[favorites.commute.stations]]\nstop = \"x\"\n\n\
             [[favorites.commute.stations]]\nstation = \"G28\"\nlines = [\"QQ\"]\nwalk = \"4\"\n\n\
             [[favorites.commute.stations]]\nstation = \"635\"\ndirection = false\n",
        )
        .unwrap();
        // Saving the favorite again would make it one station: its own notes say to
        // fix the file, its stations' to save that station again.
        let file = " Fix the favorite in the config file (subway fav list shows where).";
        let fix = |command: &str| {
            format!(
                " Fix the favorite in the config file (subway fav list shows where), or save \
                 the station again with subway fav add commute {command}."
            )
        };
        // A station's notes all end the same: the command fixes everything about it, and
        // names what the file has that it would drop.
        let bedford = "L08 -l L --append (with -d up or -d down for one direction, and \
                       --walk and the minutes it takes)";
        let nassau = "G28 --append (with --walk and the minutes it takes)";
        let union = "R20 --append (with -d up or -d down for one direction)";
        let ignored = format!(
            "Favorite \"commute\" lists its stations, so station and walk in its own table \
             are ignored.{file}"
        );
        let skipped = format!(
            "Favorite \"commute\" has an entry in stations without a station; it's left out.{file}"
        );
        let bedford_lines = format!(
            "At Bedford Av, favorite \"commute\" names ZZ, which isn't a subway line; it's \
             left out.{}",
            fix(bedford)
        );
        let bedford_direction = format!(
            "At Bedford Av, favorite \"commute\" has direction = \"sideways\", which isn't \
             N/up/uptown or S/down/downtown, so the favorite shows both directions there until \
             it's fixed.{}",
            fix(bedford)
        );
        let bedford_walk = format!(
            "At Bedford Av, favorite \"commute\" has walk = 90, which isn't a whole number of \
             minutes from 0 to 60, so it's ignored.{}",
            fix(bedford)
        );
        let g28_lines = format!(
            "At G28, favorite \"commute\" names QQ, which isn't a subway line, so the favorite \
             shows every line there.{}",
            fix(nassau)
        );
        let g28_walk = format!(
            "At G28, favorite \"commute\" has walk = \"4\", which isn't a whole number of \
             minutes from 0 to 60, so it's ignored.{}",
            fix(nassau)
        );
        let union_direction = format!(
            "At 635, favorite \"commute\" has direction = false, which isn't N/up/uptown or \
             S/down/downtown, so the favorite shows both directions there until it's fixed.{}",
            fix(union)
        );
        let every = [
            &ignored,
            &skipped,
            &bedford_lines,
            &bedford_direction,
            &bedford_walk,
            &g28_lines,
            &g28_walk,
            &union_direction,
        ];
        // Those about lines come without -l, and those about walking times where one
        // would be used.
        let but = |left_out: &[&String]| {
            let kept = every.iter().filter(|note| !left_out.contains(note));
            kept.copied().collect::<Vec<&String>>()
        };
        let about_lines = [&bedford_lines, &g28_lines];
        let about_walks = [&bedford_walk, &g28_walk];
        for (lines, walk, expected) in [
            (&[][..], Walk::Used(None), but(&[])),
            (&["L"], Walk::Used(None), but(&about_lines)),
            (&[], Walk::Unused, but(&about_walks)),
            (
                &["L"],
                Walk::Unused,
                but(&[about_lines, about_walks].concat()),
            ),
        ] {
            let (target, written) = find_in(&path, "commute", lines, walk);
            let target = target.unwrap();
            assert_eq!(target.stops.len(), 3, "{lines:?} {walk:?}");
            let notes: Vec<&String> = target.notes.iter().collect();
            assert_eq!(notes, expected, "{lines:?} {walk:?}");
            assert_eq!(written, as_written(&expected), "{lines:?} {walk:?}");
        }
    }

    /// CFG-2, CLI-9: an entry whose `stations` has no station isn't a favorite: its
    /// name, in any case, gets a note naming it as the file spells it before it's
    /// looked up as a station; another favorite's name doesn't, nor does that name
    /// when a favorite has it.
    #[test]
    fn favorite_without_stations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "[favorites.Xyzzy]\nstations = []\n\n[favorites.home]\nstation = \"L08\"\n\n\
             [favorites.Home]\nstations = []\n",
        )
        .unwrap();
        let note = "Favorite \"Xyzzy\" has no station in stations, so it's skipped. Fix the \
                    favorite in the config file (subway fav list shows where), or save it \
                    again with subway fav add.";
        let (result, stderr) = find_in(&path, "xyzzy", &[], Walk::Unused);
        assert!(
            matches!(&result, Err(CliError::NoStation { query, favorite: None, .. }) if query == "xyzzy"),
            "{result:?}"
        );
        assert_eq!(stderr, format!("Note: {note}\n"));
        let (result, stderr) = find_in(&path, "home", &[], Walk::Unused);
        assert_eq!(result.unwrap().stops[0].station.name, "Bedford Av");
        assert_eq!(stderr, "");
    }

    /// CLI-10: several stations match, best first.
    #[test]
    fn ambiguous_station() {
        let CliError::AmbiguousStation {
            query,
            stations,
            lines,
            favorite: None,
        } = resolve_station("86 st").unwrap_err()
        else {
            panic!("not ambiguous");
        };
        assert_eq!((query.as_str(), lines.len()), ("86 st", 0));
        let ids: Vec<&str> = stations.iter().map(|s| s.first_stop_id()).collect();
        assert_eq!(ids, ["R44", "N10", "A20", "121", "626", "Q04"]);
    }
}
