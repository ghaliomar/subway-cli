//! `subway alerts`: service alerts in full, for a station, for lines, or everywhere
//! (CLI-13).
//!
//! The board shows a few alerts, cut to two lines each. This command shows them all,
//! with when they apply and their descriptions, in one of three forms:
//!
//! - For a station or favorite, the alerts on its lines (or the lines given), grouped
//!   into those at the station, those along whole lines, and those elsewhere on the
//!   lines, such as planned work further down. For a favorite of several stations,
//!   those of all of them, each once, in the first group it's in for any of them
//!   ([`Relevant::merge`]).
//! - For lines given with `-l` alone, those along the whole lines, then the planned
//!   work and station changes elsewhere on them.
//! - With neither, the disruptions under way across the system now. `-d` for one
//!   direction has nothing to narrow there, so it's a usage error
//!   ([`CliError::DirectionWithoutTarget`]), with `--upcoming` too.
//!
//! With `--upcoming`, it lists the alerts starting in the next days instead
//! ([`alerts::upcoming`]), under the day they next start, in order of that start: those
//! for the station, favorite or lines, without the station's groups, or with neither,
//! every one across the system.
//!
//! With `--json`, the same alerts are printed as [JSON](json::AlertList) instead, in
//! the same order, each with its group, and with what the title says: the station,
//! the lines and the direction.

use super::target::{StationBy, Stop, Target, Uses, Walk, find_target, read_config};
use super::{CliError, Output, source};
use crate::alerts::{self, Alert, Relevant, disruptions, line_routes, relevant};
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
/// [`CliError::DirectionWithoutTarget`] for `-d` with one direction but no station,
/// favorite or `-l` to narrow down, before anything is loaded. For a station, the
/// station errors of [`find_target`]; a config file that can't be read isn't an error,
/// but a note on stderr (CFG-3), which the JSON repeats. Then
/// [`CliError::AlertsUnavailable`] if the alerts can't be loaded (CLI-14), with
/// `--json` too, and [`CliError::Output`].
pub fn run(args: &AlertsArgs, output: &mut Output) -> Result<(), CliError> {
    // The default favorite doesn't stand in for a station here, so without a station,
    // a favorite or lines, the list is the whole system's, which `-d` can't narrow.
    // `-d both` narrows nothing anywhere, so it's accepted.
    if let Some(direction) = args.filters.direction.as_ref().and_then(|d| d.direction)
        && args.query().is_none()
        && args.filters.lines().is_empty()
    {
        return Err(CliError::DirectionWithoutTarget {
            direction,
            upcoming: args.upcoming,
        });
    }
    let target = match args.query() {
        Some(query) => {
            let config = read_config(Uses::Favorites, &mut output.stderr);
            Some(find_target(
                &query,
                &args.filters,
                Walk::Unused,
                config,
                StationBy::WordsAndLines,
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
        station_list(target, &alerts, now)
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
            stations: Vec::new(),
            routes: Some(routes),
            direction,
        }
    } else {
        List {
            title: "Current disruptions".to_owned(),
            groups: vec![("", None, disruptions(&alerts, now))],
            stations: Vec::new(),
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
            &list.stations,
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

/// The list of the alerts in effect at `now` for a station or favorite, `target`,
/// from `alerts` (CLI-13): those at its stations, along their whole lines, and
/// elsewhere on their lines, for each station's lines and direction, each alert once
/// ([`Relevant::merge`]).
fn station_list<'a>(target: &'a Target, alerts: &'a [Alert], now: Timestamp) -> List<'a> {
    let found = Relevant::merge(
        &target
            .stops
            .iter()
            .map(|stop| {
                let stop_ids: Vec<&str> = stop.station.stop_ids().collect();
                relevant(alerts, now, &stop_routes(stop), &stop_ids, stop.direction)
            })
            .collect::<Vec<_>>(),
        now,
    );
    let here = if target.stops.len() == 1 {
        "At this station"
    } else {
        "At these stations"
    };
    List {
        title: format!("Alerts · {}", target_scope(target)),
        groups: vec![
            (here, Some(json::Group::Here), found.here),
            ("Line-wide", Some(json::Group::Line), found.line),
            (
                "Elsewhere on these lines",
                Some(json::Group::Elsewhere),
                found.elsewhere,
            ),
        ],
        stations: target.stops.iter().map(|stop| stop.station).collect(),
        routes: Some(target_routes(target)),
        direction: target_direction(target),
    }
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
    let (title, stations, routes, direction, found) = if let Some(target) = target {
        let found = alerts::merge_upcoming(target.stops.iter().map(|stop| {
            let stop_ids: Vec<&str> = stop.station.stop_ids().collect();
            let routes = stop_routes(stop);
            alerts::upcoming(all, now, until, Some(&routes), &stop_ids, stop.direction)
        }));
        (
            format!("{heading} · {}", target_scope(target)),
            target.stops.iter().map(|stop| stop.station).collect(),
            Some(target_routes(target)),
            target_direction(target),
            found,
        )
    } else if !lines.is_empty() {
        let routes = line_routes(lines);
        let direction = args.filters.direction.as_ref().and_then(|d| d.direction);
        let found = alerts::upcoming(all, now, until, Some(&routes), &[], direction);
        let title = format!("{heading} · {}", routes.join(" "));
        (title, Vec::new(), Some(routes), direction, found)
    } else {
        let found = alerts::upcoming(all, now, until, None, &[], None);
        (heading, Vec::new(), None, None, found)
    };

    if args.json {
        let notes = target.map_or(&[][..], |target| &target.notes);
        let json =
            json::AlertList::upcoming(&stations, routes, direction, now, args.days, &found, notes);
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
fn stop_routes(stop: &Stop) -> Vec<&str> {
    line_routes(if stop.lines.is_empty() {
        &stop.station.routes
    } else {
        &stop.lines
    })
}

/// The routes a station's or favorite's alerts are for: those of each of its stations
/// ([`stop_routes`]), each once, in order.
fn target_routes(target: &Target) -> Vec<&str> {
    let mut routes: Vec<&str> = Vec::new();
    for route in target.stops.iter().flat_map(stop_routes) {
        if !routes.contains(&route) {
            routes.push(route);
        }
    }
    routes
}

/// The one direction a station's or favorite's alerts are for: its stations', if
/// they all have the same one, or else `None`, for both.
fn target_direction(target: &Target) -> Option<Direction> {
    let (first, rest) = target.stops.split_first()?;
    rest.iter()
        .all(|stop| stop.direction == first.direction)
        .then_some(first.direction)
        .flatten()
}

/// What a station's or favorite's alerts are for, as titles say it (CLI-13): each
/// station's scope ([`station_scope`]), joined by commas, as in `86 St ↓, 14 St-Union
/// Sq (4 5 6)`.
fn target_scope(target: &Target) -> String {
    let scopes: Vec<String> = target
        .stops
        .iter()
        .map(|stop| {
            let asked: Vec<String> = line_routes(&stop.lines)
                .into_iter()
                .map(str::to_owned)
                .collect();
            station_scope(&stop.station.name, &asked, stop.direction)
        })
        .collect();
    scopes.join(", ")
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
    /// The stations the alerts are for, in order: one for a station, a favorite's, or
    /// none for lines or the whole system.
    stations: Vec<&'static Complex>,
    /// The routes the alerts are for, or `None` for every route.
    routes: Option<Vec<&'a str>>,
    /// The one direction the alerts are for, or `None` for both.
    direction: Option<Direction>,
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
