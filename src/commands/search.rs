//! `subway search`: stations matching some words, with their stop IDs (CLI-15).

use super::table::{Fit, Table, badges};
use super::{CliError, Output};
use crate::cli::SearchArgs;
use crate::json;
use crate::render::{Style, Text};
use crate::stations;

/// Lists the stations that match `args`' words, best first, as a table of stop ID,
/// name, lines and borough (CLI-15), or with `--json`, as [JSON](json::Search).
///
/// The stop ID is the station's first platform's, which names the whole station in
/// any command.
///
/// # Errors
///
/// [`CliError::NoSearchResults`] if nothing matches, with `--json` too, and
/// [`CliError::Output`] if the results can't be written.
pub fn run(args: &SearchArgs, output: &mut Output) -> Result<(), CliError> {
    let results = stations::search(&args.query());
    if results.is_empty() {
        return Err(CliError::NoSearchResults);
    }
    if args.json {
        json::write_line(&mut output.stdout, &json::Search::new(&results))?;
        return Ok(());
    }
    let mut table = Table::new([
        ("Stop ID", Fit::Keep),
        ("Station", Fit::Wrap),
        ("Lines", Fit::Wrap),
        ("Borough", Fit::Keep),
    ]);
    for found in results {
        let station = found.complex;
        table.push(vec![
            Text::from(station.first_stop_id()),
            Text::from(station.name.as_str()),
            badges(&station.routes),
            Text::styled(station.borough.as_str(), Style::new().dimmed()),
        ]);
    }
    for line in table.lines(output.stdout.width()) {
        output.stdout.line(&line)?;
    }
    Ok(())
}
