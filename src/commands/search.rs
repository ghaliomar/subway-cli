//! `subway search`: stations matching some words, with their stop IDs (CLI-15), and
//! how accessible each is.

use super::output::{YELLOW, note_message};
use super::table::{Fit, Table, badges};
use super::{CliError, Output};
use crate::cli::SearchArgs;
use crate::json;
use crate::render::{Span, Style, Text};
use crate::stations::{self, Access, Complex};

/// Where the MTA says which elevators and escalators are out of service.
const ELEVATOR_STATUS_URL: &str = "https://www.mta.info/elevator-escalator-status";

/// Lists the stations that match `args`' words, best first, as a table of stop ID,
/// name, lines, borough and accessibility (CLI-15), or with `--json`, as
/// [JSON](json::Search). With `--accessible`, only the stations riders who need
/// step-free access can use on at least one line ([`Complex::is_accessible`]).
///
/// On a terminal too narrow for the table with every header and word whole, the
/// borough is left out before any word is split; the JSON always has it.
///
/// The stop ID is the station's first platform's, which names the whole station in
/// any command.
///
/// Every run first writes a note to stderr, whatever it finds: accessibility says how
/// a station was built, and elevators may be out of service. With `--json`, the JSON
/// has it too. There's no way to turn it off: a rider who counts on an elevator needs
/// to hear that it may not be working.
///
/// # Errors
///
/// [`CliError::NoSearchResults`] if nothing matches, with `--json` too, and
/// [`CliError::Output`] if the results can't be written.
pub fn run(args: &SearchArgs, output: &mut Output) -> Result<(), CliError> {
    let note = accessibility_note();
    output.stderr.wrapped(&note)?;
    let results = if args.accessible {
        stations::search_where(&args.query(), Complex::is_accessible)
    } else {
        stations::search(&args.query())
    };
    if results.is_empty() {
        return Err(CliError::NoSearchResults {
            accessible: args.accessible,
        });
    }
    if args.json {
        let notes = [note_message(&note)];
        json::write_line(&mut output.stdout, &json::Search::new(&results, &notes))?;
        return Ok(());
    }
    let mut table = Table::new([
        ("Stop ID", Fit::Keep),
        ("Station", Fit::Wrap),
        ("Lines", Fit::Wrap),
        ("Borough", Fit::Keep),
        ("Access", Fit::Wrap),
    ])
    // The lines and names tell most stations of the same name apart, and the stop IDs
    // the rest, so the borough goes first when the table is too narrow (OUT-3).
    .optional("Borough");
    for found in results {
        let station = found.complex;
        table.push(vec![
            Text::from(station.first_stop_id()),
            Text::from(station.name.as_str()),
            badges(&station.routes),
            Text::styled(station.borough.as_str(), Style::new().dimmed()),
            accessibility(station),
        ]);
    }
    for line in table.lines(output.stdout.width()) {
        output.stdout.line(&line)?;
    }
    Ok(())
}

/// The note that every run of `subway search` writes to stderr: accessibility says
/// how a station was built, and `subway` doesn't know which elevators are out of
/// service. It's yellow throughout, as the board's warnings are, rather than only its
/// "Note:", since a rider who counts on an elevator mustn't miss it. The link is kept
/// whole however narrow the terminal, so it can be copied.
fn accessibility_note() -> Text {
    let yellow = Style::new().fg_color(Some(YELLOW));
    let mut text = Text::styled(
        "Note: accessibility shows how each station was built. subway can't see elevator \
         or escalator outages yet, so an elevator may be out of service. Check ",
        yellow,
    );
    text.push_span(Span::atomic(ELEVATOR_STATUS_URL, yellow));
    text.push(" before you travel.", yellow);
    text
}

/// What the table says for `access`.
fn access_word(access: Option<Access>) -> &'static str {
    match access {
        Some(Access::Accessible) => "accessible",
        Some(Access::NorthOnly) => "↑ only",
        Some(Access::SouthOnly) => "↓ only",
        Some(Access::Partial) => "partial",
        Some(Access::No) => "no",
        None => "unknown",
    }
}

/// The accessibility cell for `station`, platform by platform, with the MTA's notes,
/// which say which trains a platform accessible one way only is for:
///
/// - When its platforms all have the same [word](access_word) and notes, that word,
///   followed by the notes in parentheses if there are any: `accessible`, or
///   `↑ only (Uptown local only)` at 86 St on the Lexington Av line, whose uptown
///   express platform isn't accessible.
/// - Otherwise each word with the lines it's for, and its notes after a colon, in the
///   order of the platforms: `accessible (N Q R W L), no (4 5 6)`, or `↓ only (E F:
///   Manhattan-bound only), accessible (G 7)`.
///
/// When the cell is too wide for its column, it breaks between groups, before each `(`
/// and before notes that follow lines first (a `\n` in a cell, see [`Table`]), so a
/// line never ends in the middle of a group's lines while there's room for them, and a
/// screen reader reading line by line hears each word with its own lines.
fn accessibility(station: &Complex) -> Text {
    let mut groups: Vec<(Option<Access>, &str, Vec<&str>)> = Vec::new();
    for platform in &station.platforms {
        let (access, notes) = (
            platform.accessibility.access,
            platform.accessibility.notes.as_str(),
        );
        let index = if let Some(index) = groups
            .iter()
            .position(|(a, n, _)| (*a, *n) == (access, notes))
        {
            index
        } else {
            groups.push((access, notes, Vec::new()));
            groups.len() - 1
        };
        let lines = &mut groups[index].2;
        for route in &platform.routes {
            if !lines.contains(&route.as_str()) {
                lines.push(route);
            }
        }
    }
    if let [(access, notes, _)] = groups[..] {
        return Text::from(if notes.is_empty() {
            access_word(access).to_owned()
        } else {
            format!("{}\n({notes})", access_word(access))
        });
    }
    let cell: Vec<String> = groups
        .iter()
        .map(|(access, notes, lines)| {
            let lines = lines.join(" ");
            if notes.is_empty() {
                format!("{}\n({lines})", access_word(*access))
            } else {
                format!("{}\n({lines}:\n{notes})", access_word(*access))
            }
        })
        .collect();
    Text::from(cell.join(",\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stations::complex_for_stop;

    /// The accessibility cell of the station with `stop_id`, as plain text.
    fn cell(stop_id: &str) -> String {
        accessibility(complex_for_stop(stop_id).unwrap()).plain()
    }

    /// A station whose platforms agree gets one word, with the MTA's notes; one whose
    /// platforms differ gets each word with its lines and notes.
    #[test]
    fn accessibility_cells() {
        assert_eq!(cell("R03"), "accessible");
        assert_eq!(cell("R01"), "no");
        assert_eq!(cell("L20"), "↑ only\n(Manhattan-bound only)");
        assert_eq!(cell("A25"), "↓ only\n(Downtown only)");
        assert_eq!(cell("626"), "↑ only\n(Uptown local only)");
        assert_eq!(cell("635"), "accessible\n(N Q R W L),\nno\n(4 5 6)");
        assert_eq!(
            cell("F09"),
            "↓ only\n(E F:\nManhattan-bound only),\naccessible\n(G 7)"
        );
        assert_eq!(access_word(Some(Access::Partial)), "partial");
        assert_eq!(access_word(None), "unknown");
    }

    /// A cell that fits its column is on one line; one that doesn't breaks between
    /// groups, before each `(` and before notes after lines first, and only then
    /// between words.
    #[test]
    fn accessibility_cells_wrap_at_groups() {
        let lines = |stop_id: &str, width: usize| -> Vec<String> {
            let mut table = Table::new([("Access", Fit::Wrap)]);
            table.push(vec![accessibility(complex_for_stop(stop_id).unwrap())]);
            table.lines(width).iter().map(Text::plain).collect()
        };
        assert_eq!(
            lines("635", 80),
            ["Access", "accessible (N Q R W L), no (4 5 6)"]
        );
        assert_eq!(
            lines("635", 20),
            ["Access", "accessible", "(N Q R W L),", "no", "(4 5 6)"]
        );
        assert_eq!(
            lines("F09", 30),
            [
                "Access",
                "↓ only",
                "(E F:",
                "Manhattan-bound only),",
                "accessible",
                "(G 7)"
            ]
        );
        assert_eq!(
            lines("F09", 20),
            [
                "Access",
                "↓ only",
                "(E F:",
                "Manhattan-bound",
                "only),",
                "accessible",
                "(G 7)"
            ]
        );
        assert_eq!(
            lines("626", 20),
            ["Access", "↑ only", "(Uptown local only)"]
        );
    }

    /// Platforms with the same word but different notes are listed apart; those with
    /// the same word and notes together.
    #[test]
    fn accessibility_cells_by_notes() {
        let csv = "Complex ID,GTFS Stop ID,Line,Stop Name,Borough,Daytime Routes,\
                   North Direction Label,South Direction Label,ADA,ADA Northbound,\
                   ADA Southbound,ADA Notes\n\
                   1,X01,L,A St,M,A,Up,Down,2,0,1,Downtown only\n\
                   1,X02,L,A St,M,B,Up,Down,2,0,1,Brooklyn-bound only\n\
                   1,X03,L,A St,M,C,Up,Down,2,0,1,Downtown only\n";
        let complexes = crate::stations::load_complexes(csv, &crate::stations::LabelTable::new());
        assert_eq!(
            accessibility(&complexes[0]).plain(),
            "↓ only\n(A C:\nDowntown only),\n↓ only\n(B:\nBrooklyn-bound only)"
        );
    }

    /// The note's words, yellow throughout, the link included, and plain without
    /// colors.
    #[test]
    fn note_text() {
        let note = accessibility_note();
        let yellow = Style::new().fg_color(Some(YELLOW));
        assert!(
            note.spans().iter().all(|span| span.style() == yellow),
            "{note:?}"
        );
        assert!(
            note.spans()
                .iter()
                .any(|span| span.text() == ELEVATOR_STATUS_URL),
            "{note:?}"
        );
        let plain = "Note: accessibility shows how each station was built. subway can't see \
                     elevator or escalator outages yet, so an elevator may be out of service. \
                     Check https://www.mta.info/elevator-escalator-status before you travel.";
        assert_eq!(note.plain(), plain);
        assert_eq!(note.render(crate::render::ColorMode::Off), plain);
        let colored = note.render(crate::render::ColorMode::TrueColor);
        assert!(
            colored.starts_with("\x1b[33mNote: accessibility"),
            "{colored:?}"
        );
        assert!(
            colored.contains("\x1b[33mhttps://www.mta.info/elevator-escalator-status"),
            "{colored:?}"
        );
    }
}
