//! `subway fav`: saving, removing and listing favorite stations (CLI-16 to CLI-18),
//! and choosing the default one, which `subway` alone shows.
//!
//! A favorite is a short name for a station, optionally with some lines, one
//! direction and the minutes it takes to walk to the platform; see [`config`] for the
//! file they're kept in. The default favorite is kept there too, as `default` in
//! `[settings]`.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;
use std::path::Path;

use super::error::code_points;
use super::error::listed;
use super::output::{name_argument, note, note_message, shell_word, shell_words};
use super::table::{Fit, Table, badges};
use super::target::{
    PathShown, Used, favorite_notes, favorites_not_a_table_note, hidden_favorite_notes,
    resolve_station, resolve_station_on, station_by_stop_id, stationless_note,
};
use super::{CliError, Output};
use crate::alerts::is_line_break;
use crate::arrivals::{line_route, route_name};
use crate::cli::{
    FavAddArgs, FavCommand, FavDefaultArgs, FavListArgs, FavRmArgs, subcommand_names, with_options,
};
use crate::config::{
    self, Change, Config, ConfigError, Favorite, Favorites, Put, Stationless, Stop,
};
use crate::direction::Direction;
use crate::json;
use crate::render::{Span, Style, Text, is_unsafe};
use crate::stations::{self, Complex, MAX_QUERY, query_too_long};

/// Runs a `fav` subcommand.
///
/// # Errors
///
/// The subcommand's errors.
pub fn run(command: &FavCommand, output: &mut Output) -> Result<(), CliError> {
    match command {
        FavCommand::Add(args) => add(args, output),
        FavCommand::Rm(args) => remove(args, output),
        FavCommand::List(args) => list(args, output),
        FavCommand::Default(args) => default(args, output),
    }
}

/// Lists the favorites (CLI-18), sorted by name, as a table of name, station, with the
/// walking time to it if there's one, lines and direction, followed by the config
/// file's path. A favorite of several stations has a row for each, in order, with its
/// name on the first. The default favorite's name is followed by `(default)`. With no
/// favorites, says how to add one. A `favorites` that isn't a table, so none of the
/// favorites can be read, gets a note on stderr first, saying how they should look
/// (`favorites_not_a_table_note`); then it says there are none to list, rather than
/// none yet, since there may well be some, and `subway fav add` can't save one there.
/// A favorite hidden by a command or a stop ID gets a note on stderr (CFG-4), and so
/// does one naming lines that don't exist (CFG-2), one whose `direction` can't be
/// read, one whose `walk` isn't valid, one skipped for having no station, and a default
/// that isn't one of the favorites (`default_gone_note`). Where all of them are
/// skipped, it says there are none to list. Other problems in `[settings]` don't, as only `show` uses
/// the settings.
///
/// With `--json`, the favorites and the path are printed as
/// [JSON](json::FavoriteList) instead, with the notes, which still go to stderr
/// first. The JSON doesn't put the path above them, so they say it's in the JSON.
///
/// # Errors
///
/// [`CliError::Config`] if the config file can't be found or read, with `--json`
/// too, and [`CliError::Output`].
pub fn list(args: &FavListArgs, output: &mut Output) -> Result<(), CliError> {
    let path = config::config_path()?;
    let config = config::load_config(&path)?;
    let unreadable = config
        .favorites_not_a_table()
        .then(|| favorites_not_a_table_note(&path));
    let hidden = hidden_favorite_notes(&config, &path);
    let gone = default_gone_note(&config);
    let default = config.settings().default.clone();
    let path_shown = if args.json {
        PathShown::InJson
    } else {
        PathShown::Above
    };
    let warnings = config_notes(&config, path_shown);
    let favorites = config.into_favorites();
    if args.json {
        let mut notes = Vec::new();
        for note in unreadable.iter().chain(&hidden) {
            // Not wrapped, so the path can be copied whole.
            output.stderr.line(note)?;
            notes.push(note_message(note));
        }
        for warning in &warnings {
            output.stderr.wrapped(warning)?;
            notes.push(note_message(warning));
        }
        if let Some(gone) = &gone {
            output.stderr.wrapped(gone)?;
            notes.push(note_message(gone));
        }
        let list = json::FavoriteList::new(&path, &favorites, default.as_deref(), &notes);
        json::write_line(&mut output.stdout, &list)?;
        return Ok(());
    }
    if let Some(unreadable) = &unreadable {
        // Not wrapped, so the path can be copied whole. First, so the message on
        // stdout can point to it.
        output.stderr.line(unreadable)?;
        output
            .stdout
            .wrapped(&Text::from("No favorites to list; see the note above."))?;
        return Ok(());
    }
    if favorites.is_empty() && warnings.is_empty() {
        let mut hint = Text::from("No favorites yet. Add one with ");
        hint.push("subway fav add home bedford av", Style::new().bold())
            .push(".", Style::new());
        output.stdout.wrapped(&hint)?;
        if let Some(gone) = &gone {
            output.stderr.wrapped(gone)?;
        }
        return Ok(());
    }
    if favorites.is_empty() {
        // The file has some, but they're all skipped, as the notes say: those below,
        // the default's included.
        let count = hidden.len() + warnings.len() + usize::from(gone.is_some());
        let notes = if count == 1 { "note" } else { "notes" };
        output.stdout.wrapped(&Text::from(format!(
            "No favorites to list; see the {notes} below."
        )))?;
    } else {
        for line in favorites_table(&favorites, default.as_deref()).lines(output.stdout.width()) {
            output.stdout.line(&line)?;
        }
    }
    // Not wrapped with the table, so the path can be copied whole.
    let path = Text::styled(path.display().to_string(), Style::new().dimmed());
    output.stdout.line(&path)?;
    for note in &hidden {
        // Not wrapped, so the path can be copied whole.
        output.stderr.line(note)?;
    }
    for warning in &warnings {
        output.stderr.wrapped(warning)?;
    }
    if let Some(gone) = &gone {
        output.stderr.wrapped(gone)?;
    }
    Ok(())
}

/// The table of `favorites` that `subway fav list` shows, with the `default` marked.
fn favorites_table(favorites: &Favorites, default: Option<&str>) -> Table {
    let mut table = Table::new([
        ("Name", Fit::Wrap),
        ("Station", Fit::Wrap),
        ("Lines", Fit::Wrap),
        ("Direction", Fit::Keep),
    ]);
    for (name, favorite) in favorites {
        let mut name_cell = Text::from(name.as_str());
        if default == Some(name.as_str()) {
            name_cell.push(" (default)", Style::new());
        }
        // Each station on a row of its own, the favorite's name on the first.
        let mut name_cell = Some(name_cell);
        for stop in &favorite.stations {
            let mut row = vec![name_cell.take().unwrap_or_default()];
            row.extend(station_cells(stop));
            table.push(row);
        }
    }
    table
}

/// The cells of `subway fav list`'s table for a favorite's station, `stop`: the
/// station, with the walking time to it if there's one, its lines, and its direction.
fn station_cells(stop: &Stop) -> [Text; 3] {
    // The walking time belongs to the station, so it goes with it, on the next line,
    // whole, if they don't fit on one.
    let station = match stop.walk {
        Some(minutes) => format!("{}\n({minutes} min walk)", station_label(stop)),
        None => station_label(stop).to_owned(),
    };
    let lines = if stop.lines.is_empty() {
        Text::from("all")
    } else {
        badges(&stop.lines)
    };
    // A favorite written by hand may name its station rather than give a stop ID. The
    // list doesn't search for it, so a name that's ambiguous or no longer matches
    // can't get in the way; its direction gets the generic label.
    let direction = stop.direction.map_or_else(
        || "both".to_owned(),
        |direction| {
            let station = stations::complex_for_stop(&stop.station);
            direction_label(station, direction, &stop.known_lines())
        },
    );
    [Text::from(station), lines, Text::from(direction)]
}

/// The [note]s about the favorites in `config`, in the order of their names: for each,
/// what the reader left out or ignored of it, such as lines that don't exist, a
/// `direction` that can't be read and a `walk` that isn't valid (CFG-2); then for each
/// entry skipped because its `stations` has no station, or its `station` isn't text,
/// that it's skipped. Each says the config file's path is where `path` says.
fn config_notes(config: &Config, path: PathShown) -> Vec<Text> {
    let used = Used {
        lines: true,
        direction: true,
        walk: true,
    };
    let favorites = config.favorites().iter().flat_map(|(name, favorite)| {
        favorite_notes(name, favorite, &config.favorite_problems(name), path, used)
    });
    let stationless = config.stationless().into_iter().map(|(key, why)| {
        let taken = config.favorites().contains_key(&key.to_lowercase());
        stationless_note(key, &why, taken, path)
    });
    favorites.chain(stationless).collect()
}

/// The [note] that the default favorite in `config` isn't one of its favorites, if
/// it isn't, as after `default` is written by hand, or its favorite is removed by
/// hand; `subway fav rm` clears it.
///
/// ```text
/// Note: the default favorite "gone" isn't one of your favorites. Make another one the
/// default with subway fav default <name>, or clear it with subway fav default --clear.
/// ```
///
/// With no favorites at all, there's no other one to make the default yet, so the note
/// says to clear it, or to make one the default once it's added. With only skipped
/// favorites, there's no other one to make the default until one is fixed, so it says
/// to fix one, then make it the default, or to clear the default. Where the favorites
/// can't be read, since `favorites` isn't a table, the default may well be among them,
/// so there's no such note: the one about the favorites says what's wrong.
///
/// A default that's in the file, but skipped for having no station, isn't gone: its
/// own note ([`stationless_note`]) says how to fix it, and this one that `subway` alone
/// can't show it.
fn default_gone_note(config: &Config) -> Option<Text> {
    let name = config.settings().default.as_ref()?;
    if config.favorites().contains_key(name) || config.favorites_not_a_table() {
        return None;
    }
    let (plain, bold) = (Style::new(), Style::new().bold());
    if skipped_entry(config, name).is_some() {
        let mut text = note(&format!("the default favorite \"{name}\" is skipped, so "));
        text.push("subway", bold)
            .push(
                " alone can't show it. Fix it, or clear the default with ",
                plain,
            )
            .push("subway fav default --clear", bold)
            .push(".", plain);
        return Some(text);
    }
    let mut text = note(&format!(
        "the default favorite \"{name}\" isn't one of your favorites"
    ));
    if config.favorites().is_empty() {
        if config.stationless().is_empty() {
            text.push("; clear it with ", plain)
                .push("subway fav default --clear", bold)
                .push(", or make one the default with ", plain)
                .push("subway fav default <name>", bold)
                .push(" once you've added it.", plain);
        } else {
            text.push(
                ", and those in the config file are skipped. Fix one, then make it the default with ",
                plain,
            )
            .push("subway fav default <name>", bold)
            .push(", or clear the default with ", plain)
            .push("subway fav default --clear", bold)
            .push(".", plain);
        }
    } else {
        text.push(". Make another one the default with ", plain)
            .push("subway fav default <name>", bold)
            .push(", or clear it with ", plain)
            .push("subway fav default --clear", bold)
            .push(".", plain);
    }
    Some(text)
}

/// Makes the favorite `args` names the default (named in any case and with any
/// whitespace around the name, as in `subway fav rm`), or with `--clear`, clears the
/// default, and says so. The default is `default` in the config file's `[settings]`
/// table. Making the default favorite the default again, or clearing where there's no
/// default, says so, and leaves the file alone, comments and all.
///
/// The config file is [locked](config::lock) from reading it until it's written back,
/// so changes made at the same time aren't lost.
///
/// # Errors
///
/// [`CliError::NoFavorite`] if there's no such favorite, or
/// [`CliError::SkippedFavorite`] if it's skipped for having no station, after a note if the
/// favorites can't be read because `favorites` isn't a table,
/// [`CliError::HiddenFavorite`] if a command or a stop ID hides it (CFG-4),
/// [`CliError::Config`] if the config file can't be locked, read or written, or its
/// `settings` isn't a table to save the default in, and [`CliError::Output`].
pub fn default(args: &FavDefaultArgs, output: &mut Output) -> Result<(), CliError> {
    let path = config::config_path()?;
    let lock = config::lock(&path)?;
    let mut config = config::load_config(&path)?;
    let (plain, bold) = (Style::new(), Style::new().bold());
    let mut message = Text::new();
    if let Some(name) = &args.name {
        let name = name.trim();
        let key = name.to_lowercase();
        if !config.favorites().contains_key(&key) {
            return Err(no_favorite(name, &config, &path, false, output));
        }
        if subcommand_names().contains(&key) {
            return Err(CliError::HiddenFavorite {
                name: key,
                station: None,
            });
        }
        if let Some(station) = station_by_stop_id(&key) {
            return Err(CliError::HiddenFavorite {
                name: key,
                station: Some(station.name.clone()),
            });
        }
        if config.settings().default.as_ref() == Some(&key) {
            message
                .push(key, bold)
                .push(" is already the default: ", plain)
                .push("subway", bold)
                .push(" alone shows it.", plain);
        } else {
            save_default(&path, &mut config, Some(key.clone()))?;
            message
                .push("Made ", plain)
                .push(key, bold)
                .push(" the default: ", plain)
                .push("subway", bold)
                .push(" alone shows it.", plain);
        }
    } else if config.names_default() {
        save_default(&path, &mut config, None)?;
        message
            .push("Cleared the default favorite: ", plain)
            .push("subway", bold)
            .push(" alone prints the help.", plain);
    } else {
        message.push("There's no default favorite to clear.", plain);
    }
    drop(lock);
    output.stdout.wrapped(&message)?;
    Ok(())
}

/// The entry named `name`, in lowercase, that `config` skips for having no station
/// ([`Config::stationless`]), if there's one: its key as written, and why.
fn skipped_entry<'a>(config: &'a Config, name: &str) -> Option<(&'a str, Stationless)> {
    let mut entries = config.stationless().into_iter();
    entries.rfind(|(key, _)| key.to_lowercase() == name)
}

/// The error for the favorite `name`, as typed, which `config`, read
/// from the file at `path`, doesn't have. If that may be because none of its favorites
/// can be read, since its `favorites` isn't a table, the note that says so, and how a
/// favorite should look (`favorites_not_a_table_note`), goes to stderr first, as
/// wherever favorites are read: the file may well hold the favorite, written the
/// wrong way. If the file does have it, but it's skipped for having no station, the
/// note that says why ([`stationless_note`]) goes first, and the error is
/// [`CliError::SkippedFavorite`], which says to delete it from the file if it's
/// `removing` it. Otherwise it's [`CliError::NoFavorite`].
fn no_favorite(
    name: &str,
    config: &Config,
    path: &Path,
    removing: bool,
    output: &mut Output,
) -> CliError {
    if config.favorites_not_a_table() {
        // Not wrapped, so the path can be copied whole. The error follows whether or
        // not the note could be written.
        let _ = output.stderr.line(&favorites_not_a_table_note(path));
    }
    if let Some((key, why)) = skipped_entry(config, &name.to_lowercase()) {
        let note = stationless_note(key, &why, false, PathShown::Elsewhere);
        let _ = output.stderr.wrapped(&note);
        return CliError::SkippedFavorite {
            name: name.to_owned(),
            removing,
        };
    }
    CliError::NoFavorite {
        name: name.to_owned(),
    }
}

/// Makes `name` the default favorite in `config` ([`Config::set_default`]), or clears
/// the default with `None` ([`Config::clear_default`]), and saves it to the config
/// file at `path`.
///
/// # Errors
///
/// [`ConfigError::NotRewritten`] if `settings` isn't a table to save the default in,
/// and [`config::save_config`]'s errors, all saying what wasn't saved.
fn save_default(path: &Path, config: &mut Config, name: Option<String>) -> Result<(), ConfigError> {
    let change = if let Some(name) = name {
        let change = Change::SetDefault(name.clone());
        if let Err(reason) = config.set_default(name) {
            return Err(ConfigError::NotRewritten {
                path: path.to_owned(),
                reason,
                change: Some(change),
            });
        }
        change
    } else {
        config.clear_default();
        Change::ClearDefault
    };
    config::save_config(path, config).map_err(|error| error.for_change(change))
}

/// Removes a favorite, named in any case and with any whitespace around the name
/// (CLI-17), and says so. If it was the default favorite, the default is cleared too,
/// with a note on stderr, rather than left naming a favorite that's gone. With
/// `--station`, only that station is removed from it, which keeps its others.
///
/// The config file is [locked](config::lock) from reading it until it's written back,
/// so changes made at the same time aren't lost.
///
/// # Errors
///
/// [`CliError::NoFavorite`] if there's no such favorite, or
/// [`CliError::SkippedFavorite`] if it's skipped for having no station, after a note if the
/// favorites can't be read because `favorites` isn't a table, [`CliError::Config`] if
/// the config file can't be locked, read or written, and [`CliError::Output`]; with
/// `--station`, also [`resolve_station`]'s errors for the station, but for a name that
/// fits several stations of which the favorite has one, [`CliError::NotInFavorite`]
/// if the favorite doesn't have it, and
/// [`CliError::OnlyStation`] if it's the favorite's only station.
pub fn remove(args: &FavRmArgs, output: &mut Output) -> Result<(), CliError> {
    let name = args.name.trim();
    let key = name.to_lowercase();
    if let Some(query) = args.station_query() {
        return remove_station(name, &query, args.lines().as_deref(), output);
    }
    let path = config::config_path()?;
    let lock = config::lock(&path)?;
    let mut config = config::load_config(&path)?;
    let written_as = config.key(&key).to_owned();
    if !config.remove_favorite(&key) {
        return Err(no_favorite(name, &config, &path, true, output));
    }
    let was_default = config.settings().default.as_ref() == Some(&key);
    if was_default {
        config.clear_default();
    }
    config::save_config(&path, &config)
        .map_err(|error| error.for_change(Change::Remove(written_as)))?;
    drop(lock);
    let mut removed = Text::from("Removed ");
    removed
        .push(key.as_str(), Style::new().bold())
        .push(".", Style::new());
    output.stdout.wrapped(&removed)?;
    if was_default {
        let mut cleared = note(&format!(
            "the favorite \"{key}\" was the default, so there's no default now; make \
             another one the default with "
        ));
        cleared
            .push("subway fav default <name>", Style::new().bold())
            .push(".", Style::new());
        output.stderr.wrapped(&cleared)?;
    }
    Ok(())
}

/// Removes the station `query` names from the favorite `name`, named in any case and
/// with any whitespace around the name (CLI-17), and says so, and how many stations
/// the favorite has left. A name that could mean several stations is the favorite's, by
/// the lines on its board too ([`station_to_remove`]). With `lines`, as `-l` gives them,
/// only the station's entry with those lines, in any order, goes, its lines being those
/// it shows ([`Stop::known_lines`]); without, the station's entry, unless it has several
/// with other lines, which is an error that lists them.
/// Every entry whose board shows the station counts, whether it's saved by stop ID or by
/// name ([`is_station`]), and duplicates go together; the favorite keeps the rest of what
/// its entry holds ([`Config::remove_station`]), and stays the default if it was.
///
/// The config file is [locked](config::lock) from reading it until it's written back,
/// so changes made at the same time aren't lost.
///
/// # Errors
///
/// [`CliError::NoFavorite`] if there's no such favorite, or
/// [`CliError::SkippedFavorite`] if it's skipped for having no station, after a note if the
/// favorites can't be read because `favorites` isn't a table, then [`station_to_remove`]'s
/// errors, [`CliError::NotInFavorite`] if it doesn't have the station (with those
/// lines), [`CliError::SeveralEntries`] if it has several entries of it and no `lines`
/// say which,
/// [`CliError::OnlyStation`] if it's the favorite's only station, [`CliError::Config`]
/// if the config file can't be locked, read or written, and [`CliError::Output`].
fn remove_station(
    name: &str,
    query: &str,
    lines: Option<&[String]>,
    output: &mut Output,
) -> Result<(), CliError> {
    let key = name.to_lowercase();
    let path = config::config_path()?;
    let lock = config::lock(&path)?;
    let mut config = config::load_config(&path)?;
    let Some(favorite) = config.favorites().get(&key) else {
        return Err(no_favorite(name, &config, &path, false, output));
    };
    let station = station_to_remove(query, lines, &key, favorite)?;
    // The lines an entry shows, as -l can name them: not those that don't exist.
    let picked = |saved: &Stop| {
        is_station(saved, station)
            && lines.is_none_or(|lines| same_lines(&saved.known_lines(), lines))
    };
    let matching: Vec<&Stop> = favorite
        .stations
        .iter()
        .filter(|saved| picked(saved))
        .collect();
    let Some(first) = matching.first() else {
        let what = match lines {
            None => station.name.clone(),
            Some([]) => format!("{} without lines", station.name),
            Some(lines) => entry_label(&station.name, lines),
        };
        return Err(CliError::NotInFavorite {
            name: key,
            station: what,
            stations: favorite.stations.iter().map(saved_label).collect(),
        });
    };
    // The same station with other lines is another board: say which to remove.
    let first_lines = first.known_lines();
    if matching
        .iter()
        .any(|saved| !same_lines(&saved.known_lines(), &first_lines))
    {
        let pick = matching
            .iter()
            .map(|saved| saved.known_lines())
            .find(|lines| !lines.is_empty())
            .unwrap_or_default()
            .join(",");
        // The words typed, if they mean this station with the lines of any of the entries.
        let still_means_it = |saved: &&Stop| {
            station_to_remove(query, Some(&saved.known_lines()), &key, favorite)
                .is_ok_and(|named| named.first_stop_id() == station.first_stop_id())
        };
        let typed = if matching.iter().all(still_means_it) {
            station_words(query, station)
        } else {
            station.first_stop_id().to_owned()
        };
        let example = with_options(
            "subway fav rm",
            &name_argument(&key),
            &format!(" --station {typed} -l {pick}"),
        );
        return Err(CliError::SeveralEntries {
            // As in `station_to_remove`, it could name another favorite.
            example: hidden_characters(&key).is_empty().then_some(example),
            lineless: matching.iter().any(|saved| saved.known_lines().is_empty()),
            name: key,
            station: station.name.clone(),
            // Entries that differ only in lines that don't exist show the same board.
            entries: matching.iter().fold(Vec::new(), |mut entries, saved| {
                let label = saved_label(saved);
                if !entries.contains(&label) {
                    entries.push(label);
                }
                entries
            }),
        });
    }
    // With -l, the entry as saved, its lines in their order.
    let what = if lines.is_some() {
        entry_label(&station.name, &first_lines)
    } else {
        station.name.clone()
    };
    let left = favorite.stations.len() - matching.len();
    if left == 0 {
        return Err(CliError::OnlyStation {
            name: key,
            station: what,
        });
    }
    let change = Change::RemoveStation {
        key: config.key(&key).to_owned(),
        station: what.clone(),
    };
    config.remove_station(&key, picked);
    config::save_config(&path, &config).map_err(|error| error.for_change(change))?;
    drop(lock);
    let mut removed = Text::from(format!("Removed {what} from "));
    let stations = if left == 1 { "station" } else { "stations" };
    removed
        .push(key.as_str(), Style::new().bold())
        .push(format!(", which has {left} {stations} left."), Style::new());
    output.stdout.wrapped(&removed)?;
    Ok(())
}

/// What a message calls a favorite's station: the name saved with it, or else its
/// station as saved, a stop ID or a name.
fn station_label(saved: &Stop) -> &str {
    if saved.name.is_empty() {
        &saved.station
    } else {
        &saved.name
    }
}

/// What a message calls a favorite's station with the lines it shows, if it has any,
/// to tell apart its entries of the same station: `14 St-Union Sq (L)`.
fn saved_label(saved: &Stop) -> String {
    entry_label(station_label(saved), &saved.known_lines())
}

/// A station's name `station` with `lines` after it, if there are any:
/// `14 St-Union Sq (4 5 6)`.
fn entry_label(station: &str, lines: &[String]) -> String {
    if lines.is_empty() {
        station.to_owned()
    } else {
        format!("{station} ({})", lines.join(" "))
    }
}

/// Saves a favorite (CLI-16), replacing any of the same name, and says so. It
/// replaces the whole entry: lines, a direction or a walking time the old favorite had
/// are dropped unless given again. `--walk 0` saves no walking time, as without it.
///
/// With `--append`, the station is put among the favorite's stations instead
/// ([`Config::put_station`]): in place of an entry of the same station with the same
/// lines, in any order, or neither with any, which it updates, replacing it whole,
/// direction and walking time included; or else after the others, as a station of
/// its own, even if it's the same station with other lines, such as Union Sq's L
/// beside its 4, 5 and 6. The
/// message says whether it was added or replaced, and which of how many stations it
/// is. A name that fits several stations, one of which is the favorite's, is that
/// one. Without a favorite of that name, it's saved as without `--append`.
///
/// A new name that also names a station in full, as `union sq` does
/// ([`stations::named_exactly`]), is saved after a note saying the favorite now takes
/// the station's place (`station_name_note`): some riders want just that, their own
/// Union Sq with their lines. One that only resembles a station's, as `work` does York
/// St, or is a word of a name, as `union`, gets none, and so does a favorite saved
/// again or given another station, whose name took the station's place already.
///
/// The name is trimmed of surrounding whitespace and lowercased. It can't be empty,
/// since `subway ''` would then show it, have a character that doesn't show as itself
/// (`hidden_characters`), be a [reserved name](config::RESERVED_NAMES), be a stop ID,
/// in any case, since a stop ID always means its station ([`station_by_stop_id`]), or
/// start with `-`, which `subway` would read as an option. The station is resolved as
/// a station only, never as another favorite, and with the lines given, as on the board
/// ([`resolve_station_on`]), so the favorite shows what `subway` shows for the same
/// words. Lines that don't normally stop there are saved anyway, after a note on stderr,
/// since trains are sometimes rerouted. The favorite keeps the station's first stop ID,
/// which names it exactly, and its name, for people reading the config file. The config
/// file is [locked](config::lock) from reading it until it's written back, so changes
/// made at the same time aren't lost.
///
/// # Errors
///
/// [`CliError::EmptyName`], [`CliError::HiddenCharacters`], [`CliError::ReservedName`],
/// [`CliError::StopIdName`], [`CliError::OptionName`], [`resolve_station_on`]'s errors,
/// [`CliError::Config`] if the config file can't be locked, read or written, and
/// [`CliError::Output`].
pub fn add(args: &FavAddArgs, output: &mut Output) -> Result<(), CliError> {
    let key = check_name(&args.name)?;
    let path = config::config_path()?;
    let lock = config::lock(&path)?;
    let mut config = config::load_config(&path)?;
    // The note about a station's name is for a name new to the favorites.
    let is_new = !config.favorites().contains_key(&key);
    let favorite = config.favorites().get(&key).filter(|_| args.append);
    let lines = args.filters.lines();
    let query = args.query();
    let station = resolve_among(&query, &lines, favorite)?;
    let passed_over = favorite.and_then(|favorite| passed_over(&query, &lines, favorite));
    let direction = args.filters.direction.as_ref().and_then(|d| d.direction);
    let walk = args.walk.filter(|&minutes| minutes > 0);

    let elsewhere: Vec<String> = lines
        .iter()
        .filter(|line| !station.routes.iter().any(|r| r == line_route(line)))
        .map(|line| line_label(line))
        .collect();
    if !elsewhere.is_empty() {
        output
            .stderr
            .wrapped(&elsewhere_note(&elsewhere, station))?;
    }

    let stop = Stop {
        station: station.first_stop_id().to_owned(),
        name: station.name.clone(),
        lines: lines.clone(),
        direction,
        walk,
    };
    let put = if args.append {
        let board = SavedBoard::new(station, lines.clone());
        config.put_station(key.clone(), stop, |saved| {
            SavedBoard::saved(saved).as_ref() == Some(&board)
        })
    } else {
        config.add_favorite(key.clone(), Favorite::from(stop));
        Put::New
    };
    let change = match put {
        Put::New => Change::Add(key.clone()),
        Put::Added { .. } | Put::Replaced { .. } => Change::AddStation(key.clone()),
    };
    config::save_config(&path, &config).map_err(|error| error.for_change(change))?;
    drop(lock);

    // Replaced, it's the same station.
    if matches!(put, Put::Added { .. })
        && let Some(other) = passed_over
    {
        output
            .stderr
            .wrapped(&passed_over_note(&key, other, &lines))?;
    }
    let named = stations::named_exactly(&key);
    if is_new && !named.is_empty() {
        output.stderr.wrapped(&station_name_note(&key, &named))?;
    }

    let mut what = vec![station.name.clone()];
    if !lines.is_empty() {
        let labels: Vec<String> = lines.iter().map(|line| line_label(line)).collect();
        what.push(format!("({})", labels.join(" ")));
    }
    if let Some(direction) = direction {
        what.push(direction_label(Some(station), direction, &lines));
    }
    let what = what.join(" ");
    let (plain, bold) = (Style::new(), Style::new().bold());
    let mut saved = Text::new();
    let (index, count) = match put {
        Put::New => {
            saved.push("Saved ", plain).push(key, bold);
            saved.push(format!(" → {what}"), plain);
            if let Some(minutes) = walk {
                saved.push(format!(", {minutes} min walk"), plain);
            }
            (0, 1)
        }
        Put::Added { index, count } => {
            saved
                .push(format!("Added {what} to "), plain)
                .push(key, bold);
            (index, count)
        }
        Put::Replaced { index, count } => {
            saved
                .push(format!("Replaced {what} in "), plain)
                .push(key, bold);
            (index, count)
        }
    };
    if put != Put::New {
        if count > 1 {
            saved.push(format!(" (station {} of {count})", index + 1), plain);
        }
        if let Some(minutes) = walk {
            saved.push(format!(", with a walk of {minutes} min"), plain);
        }
    }
    saved.push("  ", plain);
    saved.push(path.display().to_string(), Style::new().dimmed());
    // Not wrapped, so the path can be copied whole.
    output.stdout.line(&saved)?;
    Ok(())
}

/// The name `fav add` saves a favorite under, for `name` as typed: trimmed of the
/// whitespace around it and lowercased.
///
/// # Errors
///
/// [`CliError::EmptyName`] if nothing's left, [`CliError::LongName`] if it's longer
/// than [`MAX_QUERY`] characters, [`CliError::HiddenCharacters`] if it has
/// characters that don't show as themselves ([`hidden_characters`]),
/// [`CliError::ReservedName`] for a command's name, [`CliError::StopIdName`] for a
/// stop ID ([`station_by_stop_id`]), and [`CliError::OptionName`] for one that starts
/// with `-`, all checked before the config file is touched.
fn check_name(name: &str) -> Result<String, CliError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(CliError::EmptyName);
    }
    if query_too_long(name) {
        return Err(CliError::LongName);
    }
    let found = hidden_characters(name);
    if !found.is_empty() {
        return Err(CliError::HiddenCharacters { found });
    }
    let key = name.to_lowercase();
    if query_too_long(&key) {
        return Err(CliError::LongName);
    }
    if config::is_reserved(&key) {
        return Err(CliError::ReservedName {
            name: name.to_owned(),
        });
    }
    if let Some(station) = station_by_stop_id(name) {
        return Err(CliError::StopIdName {
            stop_id: name.to_uppercase(),
            station: station.name.clone(),
        });
    }
    if name.starts_with('-') {
        return Err(CliError::OptionName {
            name: name.to_owned(),
        });
    }
    Ok(key)
}

/// Why `fav add` wouldn't save a favorite under `name`, as the config file has it, if
/// it wouldn't ([`check_name`]), to follow "since" in a message that says to rename it:
/// a favorite written by hand can have such a name, and suggesting `fav add` for it
/// would only lead to an error. One with spaces around it would be saved without them,
/// as another favorite.
pub(super) fn refused_name(name: &str) -> Option<String> {
    match check_name(name) {
        Ok(saved) if saved == name.to_lowercase() => None,
        Ok(_) => Some("a name can't have spaces around it".to_owned()),
        Err(CliError::EmptyName) => Some("a favorite needs a name".to_owned()),
        Err(CliError::LongName) => Some(format!("a name can be at most {MAX_QUERY} characters")),
        Err(CliError::ReservedName { name }) => Some(format!("{name} is a subway command")),
        Err(CliError::StopIdName { stop_id, .. }) => Some(format!(
            "{stop_id} is a stop ID, which always means its station"
        )),
        Err(CliError::HiddenCharacters { found }) => {
            let codes = code_points(&found);
            Some(format!(
                "a name can't have characters that don't show as themselves ({codes})"
            ))
        }
        Err(_) => Some("a name can't start with -".to_owned()),
    }
}

/// The characters in a favorite's `name` that don't show as themselves, each once, in
/// the order they first come ([`is_hidden`]). With one, two names that look the same
/// could differ, as `home` and `home` with a zero-width space, which `subway fav list`
/// and `subway fav rm` couldn't tell apart, or a name could look like another, written
/// right to left. A favorite written by hand with such a name still works.
fn hidden_characters(name: &str) -> Vec<char> {
    let chars: Vec<char> = name.chars().collect();
    let mut found = Vec::new();
    for (index, &c) in chars.iter().enumerate() {
        let previous = index.checked_sub(1).map(|before| chars[before]);
        let next = chars.get(index + 1).copied();
        if is_hidden(c, previous, next) && !found.contains(&c) {
            found.push(c);
        }
    }
    found
}

/// Whether `c`, between `previous` and `next` in a favorite's name, doesn't show as
/// itself:
///
/// - what the terminal output takes out of text ([`is_unsafe`]), such as control
///   characters, and line breaks ([`is_line_break`]), as a name is one line;
/// - spaces other than the plain space, such as the no-break space, which look like
///   it: `my home` with one would look like `my home`;
/// - characters that show nothing, or nearly nothing in a name of letters: those Unicode
///   says to ignore where they can't be shown ([`IGNORABLE`]), such as the zero-width
///   space, the bidi controls, the Hangul fillers, which make a name that shows blank,
///   the variation selectors and the soft hyphen; and beside them, the blank braille
///   pattern (U+2800) and the interlinear annotation characters (U+FFF9 to U+FFFB). But
///   not the zero-width non-joiner and joiner (U+200C and U+200D), which join emoji and
///   shape Persian and Indic words, so names that need them can be saved;
/// - the emoji variation selector (U+FE0F) where it can't be part of an emoji: at the
///   start of the name, or after a letter or digit of any script, a combining accent,
///   a space, ASCII punctuation or another U+FE0F, as in `café` or `home.` with one,
///   unless the keycap mark (U+20E3) follows, as in 1️⃣ or #️⃣. After a symbol, as in
///   ❤️ or ‼️, it's part of the emoji, and so it is after the six symbols that Unicode
///   counts as letters, such as Ⓜ️. Punctuation beyond ASCII isn't checked, as some of
///   it, such as ‼ and 〽, takes the selector to show as an emoji;
/// - the tag characters (U+E0020 to U+E007F) but after the black flag (U+1F3F4) or
///   another tag character, where they spell the flags of England, Scotland and
///   Wales.
fn is_hidden(c: char, previous: Option<char>, next: Option<char>) -> bool {
    let after_text = || {
        previous.is_none_or(|p| {
            let letter_like_emoji = matches!(p, 'ℹ' | 'Ⓜ' | '🅰' | '🅱' | '🅾' | '🅿');
            (p.is_alphanumeric() && !letter_like_emoji)
                || p.is_whitespace()
                || p.is_ascii_punctuation()
                || matches!(p, '\u{300}'..='\u{36f}' | '\u{fe0f}')
        })
    };
    let in_flag = || previous.is_some_and(|p| matches!(p, '\u{1f3f4}' | '\u{e0020}'..='\u{e007f}'));
    match c {
        ' ' | '\u{200c}' | '\u{200d}' => false,
        '\u{fe0f}' => after_text() && next != Some('\u{20e3}'),
        '\u{e0020}'..='\u{e007f}' => !in_flag(),
        '\u{2800}' | '\u{fff9}'..='\u{fffb}' => true,
        c => {
            is_unsafe(c)
                || is_line_break(c)
                || c.is_whitespace()
                || IGNORABLE.iter().any(|range| range.contains(&c))
        }
    }
}

/// The characters that show nothing by themselves, those with Unicode's
/// `Default_Ignorable_Code_Point` property, in order: what a program that can't show
/// them should leave out rather than show as a box. It has those reserved for such
/// characters to come.
///
/// From `DerivedCoreProperties.txt` of Unicode 18.0.0, with adjacent ranges joined.
///
/// The characters that [`is_invisible`](crate::alerts::is_invisible) finds, to take them
/// out of the MTA's text, are all here, but it has its own, shorter list: it leaves the
/// variation selectors and tag characters, which emoji need, and the soft hyphen.
const IGNORABLE: [RangeInclusive<char>; 17] = [
    '\u{ad}'..='\u{ad}',
    '\u{34f}'..='\u{34f}',
    '\u{61c}'..='\u{61c}',
    '\u{115f}'..='\u{1160}',
    '\u{17b4}'..='\u{17b5}',
    '\u{180b}'..='\u{180f}',
    '\u{200b}'..='\u{200f}',
    '\u{202a}'..='\u{202e}',
    '\u{2060}'..='\u{206f}',
    '\u{3164}'..='\u{3164}',
    '\u{fe00}'..='\u{fe0f}',
    '\u{feff}'..='\u{feff}',
    '\u{ffa0}'..='\u{ffa0}',
    '\u{fff0}'..='\u{fff8}',
    '\u{1bca0}'..='\u{1bca3}',
    '\u{1d173}'..='\u{1d17a}',
    '\u{e0000}'..='\u{e0fff}',
];

/// The station that the board of the favorite's station `saved` shows
/// ([`resolve_station_on`]): the one it's saved as a stop ID of, or as a name that means
/// it with its lines, as in a favorite edited by hand. `None` if its name fits no
/// station, or several. Looking a name up compares it with every station's.
fn saved_station(saved: &Stop) -> Option<&'static Complex> {
    #[cfg(test)]
    LOOKED_UP.with(|count| count.set(count.get() + 1));
    resolve_station_on(&saved.station, &saved.known_lines()).ok()
}

#[cfg(test)]
thread_local! {
    /// How many stations of favorites [`saved_station`] has looked up on this thread, for
    /// the tests that a favorite of many doesn't look them up needlessly.
    pub(super) static LOOKED_UP: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Whether the favorite's station `saved` is `station` ([`saved_station`]).
fn is_station(saved: &Stop, station: &Complex) -> bool {
    saved_station(saved).is_some_and(|known| known.first_stop_id() == station.first_stop_id())
}

/// Which board a favorite's entry is, for `fav add --append`: its station, with its
/// lines, in any order. It updates the entry with the same board as the station it saves,
/// or adds the station if there's none: the same station with other lines is a board of
/// its own, as at a station where lines stop on different platforms.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct SavedBoard {
    /// The station's first stop ID.
    stop_id: &'static str,
    /// The lines the board shows, or none for all of them.
    lines: BTreeSet<String>,
}

impl SavedBoard {
    /// The board of `station` with `lines`.
    fn new(station: &'static Complex, lines: Vec<String>) -> Self {
        SavedBoard {
            stop_id: station.first_stop_id(),
            lines: lines.into_iter().collect(),
        }
    }

    /// The board of the favorite's entry `saved`, if its station is one
    /// ([`saved_station`]), with the lines it shows ([`Stop::known_lines`]): those in a
    /// hand-edited file that don't exist, which `-l` can't name, don't count.
    pub(super) fn saved(saved: &Stop) -> Option<Self> {
        saved_station(saved).map(|station| SavedBoard::new(station, saved.known_lines()))
    }

    /// The station's first stop ID.
    pub(super) fn stop_id(&self) -> &'static str {
        self.stop_id
    }
}

/// Whether two lists of lines are the same lines, in any order: both empty included.
fn same_lines(a: &[String], b: &[String]) -> bool {
    a.iter().collect::<BTreeSet<&String>>() == b.iter().collect::<BTreeSet<&String>>()
}

/// The station `query` names with `lines`, as on the board (STN-8), or if it names
/// several, the one of them that's a station of `favorite`, if exactly one is: `86 st` is
/// the favorite's 86 St.
///
/// # Errors
///
/// [`resolve_station_on`]'s errors, but for a name that fits several stations of which
/// `favorite` has exactly one.
fn resolve_among(
    query: &str,
    lines: &[String],
    favorite: Option<&Favorite>,
) -> Result<&'static Complex, CliError> {
    let named = resolve_station_on(query, lines);
    if let Err(CliError::AmbiguousStation { stations, .. }) = &named
        && let Some(favorite) = favorite
    {
        let is_saved = |station: &&&'static Complex| {
            let mut saved = favorite.stations.iter();
            saved.any(|saved| is_station(saved, station))
        };
        let mut saved = stations.iter().filter(is_saved);
        if let (Some(station), None) = (saved.next(), saved.next()) {
            return Ok(station);
        }
    }
    named
}

/// The station of the favorite `name`, `favorite`, that `query` names for `fav rm
/// --station`, with the `lines` given with `-l`, if any, which are also all the lines of
/// the entry to remove. If it has none that the words could mean ([`stations_meant`]),
/// it's the station they mean with those lines, as on the board.
///
/// # Errors
///
/// [`CliError::SeveralNamed`] if the words could mean several of the favorite's stations,
/// or else [`resolve_station_on`]'s. A station that the favorite doesn't have, or not
/// with those lines, isn't an error here.
fn station_to_remove(
    query: &str,
    lines: Option<&[String]>,
    name: &str,
    favorite: &Favorite,
) -> Result<&'static Complex, CliError> {
    let meant = stations_meant(query, lines, favorite)?;
    match meant[..] {
        [] => resolve_station_on(query, lines.unwrap_or_default()),
        [(station, _)] => Ok(station),
        [(first, ref shown), ..] => {
            // With -l, if every station's lines pick it, or else by stop ID, as where two
            // have the same lines.
            let by_lines = meant.iter().all(|(station, shown)| {
                let picked = stations_meant(query, Some(shown), favorite);
                picked.is_ok_and(|picked| matches!(picked[..], [(only, _)] if only == *station))
            });
            let station = if by_lines {
                station_words(query, first)
            } else {
                first.first_stop_id().to_owned()
            };
            let with_lines = match (&shown[..], lines) {
                ([], None) if !by_lines => String::new(),
                ([], _) => " -l ''".to_owned(),
                (shown, _) => format!(" -l {}", shown.join(",")),
            };
            let example = with_options(
                "subway fav rm",
                &name_argument(name),
                &format!(" --station {station}{with_lines}"),
            );
            Err(CliError::SeveralNamed {
                query: query.to_owned(),
                name: name.to_owned(),
                stations: meant
                    .iter()
                    .map(|(station, shown)| {
                        let label = entry_label(&station.name, shown);
                        format!("{} {label}", station.first_stop_id())
                    })
                    .collect(),
                by_lines,
                // The message drops characters that don't show, so the command would name
                // another favorite.
                example: hidden_characters(name).is_empty().then_some(example),
            })
        }
    }
}

/// The stations of `favorite` that `query` could mean, each with the lines of its first
/// entry, for [`station_to_remove`]; with `lines`, as `-l` gives them, only entries with
/// exactly those lines.
///
/// With `lines`, they're those that the words mean with them, as on the board, if the
/// favorite has any. Otherwise, they're those that the words mean by themselves, or with
/// the lines of their own entry: `atlantic av` is the L's Atlantic Av, but also what a
/// rider who saved Atlantic Av-Barclays Ctr with `-l Q` typed then.
///
/// # Errors
///
/// [`CliError::NoStation`] if the words mean no station at all.
fn stations_meant(
    query: &str,
    lines: Option<&[String]>,
    favorite: &Favorite,
) -> Result<Vec<(&'static Complex, Vec<String>)>, CliError> {
    let named = |lines: &[String]| match resolve_station_on(query, lines) {
        Ok(station) => Ok(vec![station]),
        Err(CliError::AmbiguousStation { stations, .. }) => Ok(stations),
        Err(error) => Err(error),
    };
    let mut entries: Vec<(&'static Complex, Vec<String>)> = Vec::new();
    for saved in &favorite.stations {
        let shown = saved.known_lines();
        if lines.is_none_or(|lines| same_lines(&shown, lines))
            && let Some(station) = saved_station(saved)
        {
            entries.push((station, shown));
        }
    }
    let on_the_board = named(lines.unwrap_or_default())?;
    let alone = named(&[])?;
    let shows_it = |(station, _): &(&'static Complex, _)| on_the_board.contains(station);
    let mut meant = Vec::new();
    if lines.is_some() && entries.iter().any(shows_it) {
        entries.retain(shows_it);
        meant = entries;
    } else {
        for (station, shown) in entries {
            if alone.contains(&station) || named(&shown)?.contains(&station) {
                meant.push((station, shown));
            }
        }
    }
    let mut seen = Vec::new();
    meant.retain(|(station, _)| {
        let first = !seen.contains(station);
        seen.push(*station);
        first
    });
    Ok(meant)
}

/// The words `query` as a suggested `fav rm --station` can give them: quoted for the shell
/// where they need it, or `station`'s stop ID if one starts with `-`, which would be read
/// as an option, as it isn't as typed, `--station=union -sq`.
fn station_words(query: &str, station: &Complex) -> String {
    if query.split_whitespace().any(|word| word.starts_with('-')) {
        station.first_stop_id().to_owned()
    } else {
        shell_words(query)
    }
}

/// A line as the board's badge names it, in plain text: `F◆` for `FX`, the F express.
fn line_label(line: &str) -> String {
    match route_name(line) {
        (route, true) => format!("{route}◆"),
        (route, false) => route.to_owned(),
    }
}

/// The [note] that the favorite `name` also names `stations` in full
/// ([`stations::named_exactly`]), so `subway <name>` now shows the favorite rather than
/// them, and how to get to them still: by stop ID, as in `subway R20`, or for several,
/// by the stop IDs `subway search` lists. The commands are bold, with the name quoted
/// for the shell where it isn't a plain word ([`shell_word`]).
///
/// ```text
/// Note: union sq also names a station, 14 St-Union Sq, so subway 'union sq' will now
/// show this favorite; the station is still there by its stop ID, as in subway R20.
/// ```
fn station_name_note(name: &str, stations: &[&Complex]) -> Text {
    let (plain, bold) = (Style::new(), Style::new().bold());
    let shown = format!("subway {}", shell_word(name));
    let mut text = if let [station] = stations {
        let mut text = note(&format!(
            "{name} also names a station, {}, so ",
            station.name
        ));
        text.push(shown, bold)
            .push(
                " will now show this favorite; the station is still there by its stop ID, as \
                 in ",
                plain,
            )
            .push(format!("subway {}", station.first_stop_id()), bold);
        text
    } else {
        let mut text = note(&format!("{name} also names several stations, so "));
        text.push(shown, bold)
            .push(
                " will now show this favorite; they're still there by their stop IDs, which ",
                plain,
            )
            .push(format!("subway search {}", shell_word(name)), bold)
            .push(" lists", plain);
        text
    };
    text.push(".", plain);
    text
}

/// The station that `query` means by itself, if `favorite` has it with `lines`. If those
/// chose another instead, they don't normally stop at it: 0.2.0, which went by the words
/// alone, saved `atlantic av -l Q` so, at the L's Atlantic Av.
fn passed_over(query: &str, lines: &[String], favorite: &Favorite) -> Option<&'static Complex> {
    let alone = resolve_station(query).ok()?;
    let mut saved = favorite.stations.iter();
    saved
        .any(|saved| is_station(saved, alone) && same_lines(&saved.known_lines(), lines))
        .then_some(alone)
}

/// The [note] that the favorite `name`, to which `fav add --append` has added the station
/// that `lines` chose, still has `other` with them ([`passed_over`]), and how to remove it.
///
/// ```text
/// Note: z still has Atlantic Av with the Q, which doesn't normally stop there. Remove it
/// with subway fav rm z --station L24 -l Q.
/// ```
fn passed_over_note(name: &str, other: &Complex, lines: &[String]) -> Text {
    let bold = Style::new().bold();
    let plain = Style::new();
    let labels: Vec<String> = lines.iter().map(|line| line_label(line)).collect();
    let verb = if lines.len() == 1 { "doesn't" } else { "don't" };
    let command = with_options(
        "subway fav rm",
        &name_argument(name),
        &format!(
            " --station {} -l {}",
            other.first_stop_id(),
            lines.join(",")
        ),
    );
    let mut text = note(&format!(
        "{name} still has {} with the {}, which {verb} normally stop there. Remove it \
         with ",
        other.name,
        listed(&labels)
    ));
    text.push_span(Span::atomic(command, bold)).push(".", plain);
    text
}

/// The [note] that `lines` don't normally stop at `station` (CLI-16).
fn elsewhere_note(lines: &[String], station: &Complex) -> Text {
    note(&format!(
        "{} doesn't normally stop at {} ({}). Saving anyway.",
        lines.join(", "),
        station.name,
        station.routes.join(" ")
    ))
}

/// A direction as the board heads it: the arrow, then the platform signs' text for
/// that direction (STN-9), such as `↓ Downtown & Brooklyn · Brooklyn`.
///
/// Only platforms that serve one of `lines` count, unless `lines` is empty. Each sign
/// text is shown once. If there's none, or `station` isn't known (a favorite whose
/// saved station is a name rather than a stop ID), the direction is called
/// `Northbound` or `Southbound`, as on the board.
fn direction_label(station: Option<&Complex>, direction: Direction, lines: &[String]) -> String {
    let platforms = station.map_or(&[][..], |station| &station.platforms);
    let mut labels: Vec<&str> = Vec::new();
    for platform in platforms {
        let serves = lines.is_empty()
            || platform
                .routes
                .iter()
                .any(|r| lines.iter().any(|line| line_route(line) == r));
        let label = platform.label(direction);
        if serves && !label.is_empty() && !labels.contains(&label) {
            labels.push(label);
        }
    }
    let (arrow, fallback) = match direction {
        Direction::North => ("↑", "Northbound"),
        Direction::South => ("↓", "Southbound"),
    };
    if labels.is_empty() {
        format!("{arrow} {fallback}")
    } else {
        format!("{arrow} {}", labels.join(" · "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::ColorMode;
    use crate::stations::complex_for_stop;

    /// Lines as `-l` gives them.
    fn lines(routes: &[&str]) -> Vec<String> {
        routes.iter().map(|&route| route.to_owned()).collect()
    }

    /// CLI-16: a name's control characters, line breaks, bidi controls, invisible
    /// characters, spaces other than the plain one and look-alikes that show nothing
    /// are found, each once, in order; letters of any script, accents, emoji, the
    /// joiners in emoji and Persian words, and plain spaces aren't.
    #[test]
    fn hidden_characters_in_names() {
        use crate::alerts::{is_bidi_control, is_invisible};

        assert_eq!(hidden_characters("home\u{200b}"), ['\u{200b}']);
        assert_eq!(
            hidden_characters("\u{202e}a\u{1b}b\u{202e}\u{2028}\u{feff}"),
            ['\u{202e}', '\u{1b}', '\u{2028}', '\u{feff}']
        );
        assert_eq!(hidden_characters("a\tb\nc"), ['\t', '\n']);
        for name in [
            "home",
            "my home",
            "a;b",
            "café",
            "東京",
            "القطار",
            "e\u{301}",
            "🚇",
            "family 👨\u{200d}👩\u{200d}👧",
            "می\u{200c}خوام",
            "❤\u{fe0f}",
            "i ❤\u{fe0f} ny",
            // The flag of Scotland: a black flag, then tag characters.
            "🏴\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}",
        ] {
            assert_eq!(hidden_characters(name), [], "{name}");
        }
        for c in ('\0'..='\u{10ffff}').filter(|&c| {
            c.is_control()
                || is_bidi_control(c)
                || (is_invisible(c) && !matches!(c, '\u{200c}' | '\u{200d}'))
        }) {
            assert_eq!(hidden_characters(&format!("a{c}b")), [c], "{c:?}");
        }
        // Spaces that look like the plain one.
        for c in [
            '\u{a0}', '\u{1680}', '\u{2000}', '\u{2007}', '\u{200a}', '\u{202f}', '\u{205f}',
            '\u{3000}',
        ] {
            assert_eq!(hidden_characters(&format!("my{c}home")), [c], "{c:?}");
        }
        // Look-alikes that show nothing in a name of letters.
        for c in [
            '\u{34f}',
            '\u{115f}',
            '\u{1160}',
            '\u{3164}',
            '\u{ffa0}',
            '\u{180b}',
            '\u{180d}',
            '\u{fe00}',
            '\u{fe0e}',
            '\u{ad}',
            '\u{fe0f}',
            '\u{e0020}',
            '\u{e0067}',
            '\u{e007f}',
        ] {
            assert_eq!(hidden_characters(&format!("home{c}")), [c], "{c:?}");
            assert_eq!(hidden_characters(&format!("{c}home")), [c], "{c:?}");
        }
        for c in IGNORABLE
            .into_iter()
            .flatten()
            .filter(|&c| !matches!(c, '\u{200c}' | '\u{200d}'))
        {
            assert_eq!(hidden_characters(&format!("home{c}")), [c], "{c:?}");
        }
        for c in ['\u{2800}', '\u{fff9}', '\u{fffa}', '\u{fffb}'] {
            assert_eq!(hidden_characters(&format!("home{c}")), [c], "{c:?}");
        }
        assert_eq!(hidden_characters("my \u{fe0f}home"), ['\u{fe0f}']);
        assert_eq!(hidden_characters("\u{3164}"), ['\u{3164}']);
        // The emoji selector after a letter of any script, punctuation or another
        // selector, and tag characters away from a black flag, show nothing either.
        for name in [
            "café\u{fe0f}",
            "cafe\u{301}\u{fe0f}",
            "home.\u{fe0f}",
            "дом\u{fe0f}",
            "東京\u{fe0f}",
            "❤\u{fe0f}\u{fe0f}",
        ] {
            assert_eq!(hidden_characters(name), ['\u{fe0f}'], "{name}");
        }
        for name in ["café\u{e0067}", "❤\u{e0067}", "🏳\u{e0067}\u{e007f}"] {
            assert_eq!(hidden_characters(name), ['\u{e0067}'], "{name}");
        }
        // Keycaps, emoji and the flag of Wales keep theirs.
        for name in [
            "1\u{fe0f}\u{20e3}",
            "#\u{fe0f}\u{20e3}",
            "home 1\u{fe0f}\u{20e3}",
            "‼\u{fe0f}",
            "home Ⓜ\u{fe0f}",
            "ℹ\u{fe0f}",
            "🅰\u{fe0f}🅱\u{fe0f}🅾\u{fe0f}🅿\u{fe0f}",
            "🏴\u{e0067}\u{e0062}\u{e0077}\u{e006c}\u{e0073}\u{e007f}",
        ] {
            assert_eq!(hidden_characters(name), [], "{name}");
        }
    }

    /// The table of characters that show nothing is in order, without overlaps, and has
    /// as many as `DerivedCoreProperties.txt` counts. Those taken out of the MTA's text,
    /// and out of what's shown on a terminal but control characters, are among them.
    #[test]
    fn ignorable_characters() {
        assert!(
            IGNORABLE
                .windows(2)
                .all(|pair| pair[0].end() < pair[1].start())
        );
        assert_eq!(IGNORABLE.into_iter().flatten().count(), 4174);
        // Beyond the BMP, where the ranges start and end.
        let beyond: Vec<(u32, u32)> = IGNORABLE
            .iter()
            .map(|range| (u32::from(*range.start()), u32::from(*range.end())))
            .filter(|&(start, _)| start > 0xffff)
            .collect();
        assert_eq!(
            beyond,
            [
                (0x1_bca0, 0x1_bca3),
                (0x1_d173, 0x1_d17a),
                (0xe_0000, 0xe_0fff)
            ]
        );
        for c in ('\0'..='\u{10ffff}')
            .filter(|&c| !c.is_control() && (is_unsafe(c) || crate::alerts::is_invisible(c)))
        {
            assert!(IGNORABLE.iter().any(|range| range.contains(&c)), "{c:?}");
        }
    }

    /// CLI-16: the note about a name that also names stations says the favorite now
    /// takes their place, and how to reach them: by stop ID for one, by the stop IDs
    /// `subway search` lists for several. The commands are bold, the name quoted for
    /// the shell where it isn't a plain word.
    #[test]
    fn station_name_notes() {
        let union_sq = complex_for_stop("635").unwrap();
        let note = station_name_note("union sq", &[union_sq]);
        assert_eq!(
            note.plain(),
            "Note: union sq also names a station, 14 St-Union Sq, so subway 'union sq' will \
             now show this favorite; the station is still there by its stop ID, as in subway \
             R20."
        );
        let bold: Vec<&str> = note
            .spans()
            .iter()
            .filter(|span| span.style().get_effects().contains(anstyle::Effects::BOLD))
            .map(crate::render::Span::text)
            .collect();
        assert_eq!(bold, ["subway 'union sq'", "subway R20"]);
        let several = stations::named_exactly("86 st");
        assert_eq!(
            station_name_note("86 st", &several).plain(),
            "Note: 86 st also names several stations, so subway '86 st' will now show this \
             favorite; they're still there by their stop IDs, which subway search '86 st' \
             lists."
        );
        let york = complex_for_stop("F18").unwrap();
        assert_eq!(
            station_name_note("york", &[york]).plain(),
            "Note: york also names a station, York St, so subway york will now show this \
             favorite; the station is still there by its stop ID, as in subway F18."
        );
    }

    /// CLI-16, OUT-2: the note about lines that don't stop at the station starts with
    /// a yellow "Note:", where the stream has colors.
    #[test]
    fn elsewhere_note_in_color() {
        let union_sq = complex_for_stop("635").unwrap();
        let note = elsewhere_note(&["7".to_owned(), "G".to_owned()], union_sq);
        let text =
            " 7, G doesn't normally stop at 14 St-Union Sq (N Q R W L 4 5 6). Saving anyway.";
        for mode in [ColorMode::TrueColor, ColorMode::Ansi256] {
            assert_eq!(note.render(mode), format!("\x1b[33mNote:\x1b[0m{text}"));
        }
        assert_eq!(note.render(ColorMode::Off), format!("Note:{text}"));
    }

    /// CLI-16, BRD-3: the label is every sign text for the direction, once each.
    #[test]
    fn labels_of_all_platforms() {
        let union_sq = complex_for_stop("635");
        assert_eq!(
            direction_label(union_sq, Direction::North, &[]),
            "↑ Uptown & Queens · 8 Av · Uptown & The Bronx"
        );
        assert_eq!(
            direction_label(union_sq, Direction::South, &[]),
            "↓ Downtown & Brooklyn · Brooklyn"
        );
    }

    /// CLI-16, BRD-3: with lines, only platforms that serve one of them count.
    #[test]
    fn labels_of_the_lines() {
        let union_sq = complex_for_stop("635");
        assert_eq!(
            direction_label(union_sq, Direction::South, &lines(&["L"])),
            "↓ Brooklyn"
        );
        assert_eq!(
            direction_label(union_sq, Direction::North, &lines(&["L", "6"])),
            "↑ 8 Av · Uptown & The Bronx"
        );
    }

    /// CLI-16, BRD-3: without any sign text, the direction is named.
    #[test]
    fn fallback_labels() {
        let union_sq = complex_for_stop("635");
        assert_eq!(
            direction_label(union_sq, Direction::South, &lines(&["7"])),
            "↓ Southbound"
        );
        assert_eq!(direction_label(None, Direction::North, &[]), "↑ Northbound");
        // South Ferry's 1 platform has no sign for the onward direction.
        assert_eq!(
            direction_label(complex_for_stop("142"), Direction::South, &lines(&["1"])),
            "↓ Southbound"
        );
    }
}
