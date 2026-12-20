//! `subway alerts`: service alerts in full, for a station, for lines, or everywhere
//! (CLI-13).
//!
//! The board shows a few alerts, cut to two lines each. This command shows them all,
//! with when they apply and their descriptions, in one of three forms:
//!
//! - For a station or favorite, the alerts on its lines (or the lines given), grouped
//!   into those at the station, those along whole lines, and those elsewhere on the
//!   lines, such as planned work further down.
//! - For lines given with `-l` alone, those along the whole lines, then the planned
//!   work and station changes elsewhere on them.
//! - With neither, the disruptions under way across the system now.
//!
//! With `--upcoming`, it lists the alerts starting in the next days instead
//! ([`alerts::upcoming`]), under the day they next start, in order of that start: those
//! for the station, favorite or lines, without the station's groups, or with neither,
//! every one across the system.
//!
//! With `--json`, the same alerts are printed as [JSON](json::AlertList) instead, in
//! the same order, each with its group, and with what the title says: the station,
//! the lines and the direction.

use super::target::{Stop, Target, Uses, Walk, find_target, read_config};
use super::{CliError, Output, source};
use crate::alerts::{self, Alert, disruptions, line_routes, relevant};
use crate::cli::AlertsArgs;
use crate::direction::Direction;
use crate::json;
use crate::render::{alert_list, upcoming_list};
use crate::stations::Complex;
use crate::time::{Timestamp, days_later};

/// Shows the alerts `args` ask for, those in effect or with `--upcoming`, those coming
/// up, or with `--json`, prints them as [JSON](json::AlertList).
///
/// # Errors
///
/// For a station, the station errors of [`find_target`]; a config file that can't be
/// read isn't an error, but a note on stderr (CFG-3), which the JSON repeats. Then
/// [`CliError::AlertsUnavailable`] if the alerts can't be loaded (CLI-14), with
/// `--json` too, and [`CliError::Output`].
pub fn run(args: &AlertsArgs, output: &mut Output) -> Result<(), CliError> {
    let target = match args.query() {
        Some(query) => {
            let config = read_config(Uses::Favorites, &mut output.stderr);
            Some(find_target(
                &query,
                &args.filters,
                Walk::Unused,
                config,
                &mut output.stderr,
            )?)
        }
        None => None,
    };
    let alerts = source::service_alerts().map_err(CliError::AlertsUnavailable)?;
    let now = source::now();
    let lines = args.filters.lines();
    if args.upcoming {
        return run_upcoming(args, target.as_ref(), &alerts, now, &lines, output);
    }

    let list = if let Some(target) = &target {
        // Targets have one station for now.
        let target = &target.stops[0];
        let station = target.station;
        let routes = target_routes(target);
        let stop_ids: Vec<&str> = station.stop_ids().collect();
        let found = relevant(&alerts, now, &routes, &stop_ids, target.direction);
        let asked: Vec<String> = line_routes(&target.lines)
            .into_iter()
            .map(str::to_owned)
            .collect();
        List {
            title: station_title(&station.name, &asked, target.direction),
            groups: vec![
                ("At this station", Some(json::Group::Here), found.here),
                ("Line-wide", Some(json::Group::Line), found.line),
                (
                    "Elsewhere on these lines",
                    Some(json::Group::Elsewhere),
                    found.elsewhere,
                ),
            ],
            station: Some(station),
            routes: Some(routes),
            direction: target.direction,
        }
    } else if !lines.is_empty() {
        let routes = line_routes(&lines);
        let direction = args.filters.direction.as_ref().and_then(|d| d.direction);
        let found = relevant(&alerts, now, &routes, &[], direction);
        List {
            title: format!("Alerts · {}", routes.join(" ")),
            groups: vec![
                ("Line-wide", Some(json::Group::Line), found.line),
                (
                    "Planned work and station changes",
                    Some(json::Group::Elsewhere),
                    found.elsewhere,
                ),
            ],
            station: None,
            routes: Some(routes),
            direction,
        }
    } else {
        List {
            title: "Current disruptions".to_owned(),
            groups: vec![("", None, disruptions(&alerts, now))],
            station: None,
            routes: None,
            direction: None,
        }
    };

    if args.json {
        let groups: Vec<(Option<json::Group>, &[&Alert])> = list
            .groups
            .iter()
            .map(|(_, group, alerts)| (*group, alerts.as_slice()))
            .collect();
        let notes = target.as_ref().map_or(&[][..], |target| &target.notes);
        let json = json::AlertList::new(
            list.station,
            list.routes,
            list.direction,
            now,
            &groups,
            notes,
        );
        json::write_line(&mut output.stdout, &json)?;
        return Ok(());
    }
    let groups: Vec<(&str, &[&Alert])> = list
        .groups
        .iter()
        .map(|(heading, _, alerts)| (*heading, alerts.as_slice()))
        .collect();
    for line in alert_list(&list.title, &groups, now, output.stdout.width()) {
        output.stdout.line(&line)?;
    }
    Ok(())
}

/// Shows the alerts starting after `now` and within `args.days` days, but not under way
/// at `now` (`--upcoming`), for `target`, or else the `lines` given, or else the whole
/// system, or prints them as [JSON](json::AlertList::upcoming) with `--json`.
fn run_upcoming(
    args: &AlertsArgs,
    target: Option<&Target>,
    all: &[Alert],
    now: Timestamp,
    lines: &[String],
    output: &mut Output,
) -> Result<(), CliError> {
    let until = days_later(now, args.days);
    let horizon = if args.days == 1 {
        "the next 24 hours".to_owned()
    } else {
        format!("the next {} days", args.days)
    };
    let heading = format!("Alerts starting in {horizon}");
    let (title, station, routes, direction, found) = if let Some(target) = target {
        // Targets have one station for now.
        let target = &target.stops[0];
        let station = target.station;
        let routes = target_routes(target);
        let stop_ids: Vec<&str> = station.stop_ids().collect();
        let found = alerts::upcoming(all, now, until, Some(&routes), &stop_ids, target.direction);
        let asked: Vec<String> = line_routes(&target.lines)
            .into_iter()
            .map(str::to_owned)
            .collect();
        let scope = station_scope(&station.name, &asked, target.direction);
        (
            format!("{heading} · {scope}"),
            Some(station),
            Some(routes),
            target.direction,
            found,
        )
    } else if !lines.is_empty() {
        let routes = line_routes(lines);
        let direction = args.filters.direction.as_ref().and_then(|d| d.direction);
        let found = alerts::upcoming(all, now, until, Some(&routes), &[], direction);
        let title = format!("{heading} · {}", routes.join(" "));
        (title, None, Some(routes), direction, found)
    } else {
        let found = alerts::upcoming(all, now, until, None, &[], None);
        (heading, None, None, None, found)
    };

    if args.json {
        let notes = target.map_or(&[][..], |target| &target.notes);
        let json =
            json::AlertList::upcoming(station, routes, direction, now, args.days, &found, notes);
        json::write_line(&mut output.stdout, &json)?;
        return Ok(());
    }
    let empty = format!("No alerts starting in {horizon}.");
    for line in upcoming_list(&title, &found, now, &empty, output.stdout.width()) {
        output.stdout.line(&line)?;
    }
    Ok(())
}

/// The routes a station's alerts are for: those of the lines asked for or saved with
/// the favorite, or else the station's ([`line_routes`]).
fn target_routes(target: &Stop) -> Vec<&str> {
    line_routes(if target.lines.is_empty() {
        &target.station.routes
    } else {
        &target.lines
    })
}

/// One of the three forms of the list: what [`alert_list`] draws, and what the JSON
/// says it's for.
struct List<'a> {
    /// The title over the list.
    title: String,
    /// The groups of alerts, in order: each one's heading in the text (empty for none),
    /// its name in the JSON (`None` for the system-wide disruptions, which aren't
    /// grouped) and its alerts, in display order.
    groups: Vec<(&'static str, Option<json::Group>, Vec<&'a Alert>)>,
    /// The station the alerts are for, if they're for one.
    station: Option<&'static Complex>,
    /// The routes the alerts are for, or `None` for every route.
    routes: Option<Vec<&'a str>>,
    /// The one direction the alerts are for, or `None` for both.
    direction: Option<Direction>,
}

/// The title for a station's alerts (CLI-13): `Alerts · `, then what they're for
/// ([`station_scope`]).
///
/// ```
/// use subway::commands::alerts::station_title;
/// use subway::direction::Direction;
///
/// assert_eq!(station_title("86 St", &[], None), "Alerts · 86 St");
/// let lines = ["4".to_owned(), "6".to_owned()];
/// assert_eq!(
///     station_title("86 St", &lines, Some(Direction::South)),
///     "Alerts · 86 St (4 6) ↓"
/// );
/// ```
#[must_use]
pub fn station_title(name: &str, lines: &[String], direction: Option<Direction>) -> String {
    format!("Alerts · {}", station_scope(name, lines, direction))
}

/// What a station's alerts are for, as titles say it (CLI-13): the station's name, then
/// the lines asked for in brackets, if any, then the arrow of the one direction asked
/// for, if any.
///
/// ```
/// use subway::commands::alerts::station_scope;
/// use subway::direction::Direction;
///
/// assert_eq!(station_scope("86 St", &[], None), "86 St");
/// let lines = ["4".to_owned(), "6".to_owned()];
/// assert_eq!(
///     station_scope("86 St", &lines, Some(Direction::North)),
///     "86 St (4 6) ↑"
/// );
/// ```
#[must_use]
pub fn station_scope(name: &str, lines: &[String], direction: Option<Direction>) -> String {
    let mut scope = name.to_owned();
    if !lines.is_empty() {
        scope.push_str(" (");
        scope.push_str(&lines.join(" "));
        scope.push(')');
    }
    match direction {
        Some(Direction::North) => scope.push_str(" ↑"),
        Some(Direction::South) => scope.push_str(" ↓"),
        None => {}
    }
    scope
}
