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

use super::target::find_target;
use super::{CliError, Output, source};
use crate::alerts::{Alert, disruptions, line_routes, relevant};
use crate::cli::AlertsArgs;
use crate::direction::Direction;
use crate::render::alert_list;

/// Shows the alerts `args` ask for.
///
/// # Errors
///
/// For a station, the station errors of [`find_target`]; a config file that can't be
/// read isn't an error, but a note on stderr (CFG-3). Then
/// [`CliError::AlertsUnavailable`] if the alerts can't be loaded (CLI-14), and
/// [`CliError::Output`].
pub fn run(args: &AlertsArgs, output: &mut Output) -> Result<(), CliError> {
    let target = match args.query() {
        Some(query) => Some(find_target(&query, &args.filters, &mut output.stderr)?),
        None => None,
    };
    let alerts = source::service_alerts().map_err(CliError::AlertsUnavailable)?;
    let now = source::now();

    let title;
    let groups: Vec<(&str, Vec<&Alert>)>;
    if let Some(target) = target {
        let station = target.station;
        let lines = if target.lines.is_empty() {
            &station.routes
        } else {
            &target.lines
        };
        let routes = line_routes(lines);
        let stop_ids: Vec<&str> = station.stop_ids().collect();
        let found = relevant(&alerts, now, &routes, &stop_ids, target.direction);
        let asked: Vec<String> = line_routes(&target.lines)
            .into_iter()
            .map(str::to_owned)
            .collect();
        title = station_title(&station.name, &asked, target.direction);
        groups = vec![
            ("At this station", found.here),
            ("Line-wide", found.line),
            ("Elsewhere on these lines", found.elsewhere),
        ];
    } else if !args.filters.lines().is_empty() {
        let lines = args.filters.lines();
        let routes = line_routes(&lines);
        let direction = args.filters.direction.as_ref().and_then(|d| d.direction);
        let found = relevant(&alerts, now, &routes, &[], direction);
        title = format!("Alerts · {}", routes.join(" "));
        groups = vec![
            ("Line-wide", found.line),
            ("Planned work and station changes", found.elsewhere),
        ];
    } else {
        title = "Current disruptions".to_owned();
        groups = vec![("", disruptions(&alerts, now))];
    }

    let groups: Vec<(&str, &[&Alert])> = groups
        .iter()
        .map(|(heading, alerts)| (*heading, alerts.as_slice()))
        .collect();
    for line in alert_list(&title, &groups, now, output.stdout.width()) {
        output.stdout.line(&line)?;
    }
    Ok(())
}

/// The title for a station's alerts (CLI-13): `Alerts · <name>`, then the lines asked
/// for in brackets, if any, then the arrow of the one direction asked for, if any.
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
    let mut title = format!("Alerts · {name}");
    if !lines.is_empty() {
        title.push_str(" (");
        title.push_str(&lines.join(" "));
        title.push(')');
    }
    match direction {
        Some(Direction::North) => title.push_str(" ↑"),
        Some(Direction::South) => title.push_str(" ↓"),
        None => {}
    }
    title
}
