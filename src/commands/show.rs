//! `subway show`: the board of upcoming trains at a station (CLI-11).

use super::target::{load_favorites, resolve_target};
use super::{CliError, Output};
use crate::cli::ShowArgs;

/// Shows the board for the station or favorite in `args`.
///
/// # Errors
///
/// [`CliError::Config`] if the favorites can't be read, the station errors of
/// [`resolve_target`], and for now [`CliError::NotImplemented`].
pub fn run(args: &ShowArgs, _output: &mut Output) -> Result<(), CliError> {
    let favorites = load_favorites()?;
    let _target = resolve_target(&args.query(), &args.filters, &favorites)?;
    // TODO(M6 part 2): fetch arrivals and alerts, draw the board (with
    // `args.alerts_hint()` for its "+ N more" line), and watch mode.
    Err(CliError::NotImplemented { command: "show" })
}
