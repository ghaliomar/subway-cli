//! `subway alerts`: service alerts in full, for a station, for lines, or everywhere
//! (CLI-13).

use super::target::{load_favorites, resolve_target};
use super::{CliError, Output};
use crate::cli::AlertsArgs;

/// Shows the alerts `args` ask for.
///
/// # Errors
///
/// For a station: [`CliError::Config`] if the favorites can't be read, and the
/// station errors of [`resolve_target`]. For now, [`CliError::NotImplemented`] after
/// that.
pub fn run(args: &AlertsArgs, _output: &mut Output) -> Result<(), CliError> {
    if let Some(query) = args.query() {
        let favorites = load_favorites()?;
        let _target = resolve_target(&query, &args.filters, &favorites)?;
    }
    // TODO(M6 part 2): fetch the alerts (CLI-14 if that fails) and show one of the
    // three forms of CLI-13.
    Err(CliError::NotImplemented { command: "alerts" })
}
