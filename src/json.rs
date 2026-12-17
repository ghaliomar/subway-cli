//! JSON output, for `--json`: what scripts, status bars and launchers read instead of
//! the text, whose layout changes with the terminal's width.
//!
//! The JSON is part of `subway`'s public interface, like the command line, and is
//! documented field by field in the README; the Rust library isn't. So the JSON has
//! its own types here, built from the core's, rather than `Serialize` on the core's
//! types: the library can change without changing the format.
//!
//! # The format
//!
//! Each command prints one object on one line ([`write_line`]), and in watch mode one
//! per refresh (JSON Lines). Every object starts with [`SCHEMA`], the format's
//! version. Adding a field keeps it; removing or renaming one, or changing what one
//! means, raises it.
//!
//! Field names are `snake_case`. A field that has no value is `null` rather than left
//! out, so every object of a kind has the same fields.
//!
//! # Feed text
//!
//! Some strings come from the MTA's feeds, which are untrusted, and the core checks
//! them as it reads them, for the JSON as for the board: alert text has its control
//! characters and bidi controls removed and is cut to length
//! ([`parse`](crate::alerts::parse)), and a route or trip ID that isn't a few printable
//! ASCII characters isn't used
//! ([`feed_route`](crate::arrivals::feed_route),
//! [`feed_trip_id`](crate::arrivals::feed_trip_id)).
//!
//! As a second line of defense, [`write_line`] escapes every control character and
//! bidi control left in a string: `serde_json` escapes the ASCII control characters,
//! and this also escapes DEL, the C1 controls and the bidi controls, which a terminal
//! could act on too, as `\u` escapes. So JSON printed on a terminal can't retitle it,
//! clear it or reorder its text.

use std::io::{self, Write};

use serde::Serialize;
use serde_json::ser::Formatter;

use crate::alerts::is_bidi_control;
use crate::stations::{Complex, Match};

/// The version of the JSON format, the `schema` field of every object.
pub const SCHEMA: u32 = 1;

/// Writes `value` as compact JSON on one line, ending with a newline, in a single write,
/// so a line is never left half written; then flushes `writer`, so a reader gets each
/// line as soon as it's written. Control characters and bidi controls in strings are
/// escaped (see the [module docs](self)).
///
/// ```
/// let mut out = Vec::new();
/// subway::json::write_line(&mut out, &["8 Av", "a\u{1b}[2J\u{9b}\u{202e}"]).unwrap();
/// assert_eq!(out, br#"["8 Av","a\u001b[2J\u009b\u202e"]
/// "#);
/// ```
///
/// # Errors
///
/// Any error writing to `writer`.
pub fn write_line(writer: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    let mut line = Vec::new();
    value.serialize(&mut serde_json::Serializer::with_formatter(
        &mut line,
        TerminalSafe,
    ))?;
    line.push(b'\n');
    writer.write_all(&line)?;
    writer.flush()
}

/// `serde_json`'s compact format, but with every control character and bidi control
/// in strings escaped, not just the ASCII control characters JSON requires.
struct TerminalSafe;

impl Formatter for TerminalSafe {
    /// Writes a piece of a string that `serde_json` doesn't escape itself, escaping
    /// DEL, the C1 controls and the bidi controls. They're all in the Basic
    /// Multilingual Plane, so a `\u` escape of four digits fits each.
    fn write_string_fragment<W: ?Sized + Write>(
        &mut self,
        writer: &mut W,
        fragment: &str,
    ) -> io::Result<()> {
        let mut start = 0;
        for (index, c) in fragment.char_indices() {
            if c.is_control() || is_bidi_control(c) {
                writer.write_all(&fragment.as_bytes()[start..index])?;
                write!(writer, "\\u{:04x}", u32::from(c))?;
                start = index + c.len_utf8();
            }
        }
        writer.write_all(&fragment.as_bytes()[start..])
    }
}

/// A station: what `subway search` lists, and what a board is for.
#[derive(Debug, Serialize)]
pub struct Station<'a> {
    /// The station's name, such as "14 St-Union Sq".
    name: &'a str,
    /// Its platforms' stop IDs. The first is the one the text output shows for the
    /// station; any of them names it in a command.
    stop_ids: Vec<&'a str>,
    /// The routes that stop there, as riders name them.
    lines: &'a [String],
    /// Its borough, such as "Manhattan".
    borough: &'a str,
}

impl<'a> Station<'a> {
    /// The JSON for `station`.
    #[must_use]
    pub fn new(station: &'a Complex) -> Self {
        Station {
            name: &station.name,
            stop_ids: station.stop_ids().collect(),
            lines: &station.routes,
            borough: &station.borough,
        }
    }
}

/// What `subway search --json` prints: the stations that match, best first, as the
/// table lists them (CLI-15).
#[derive(Debug, Serialize)]
pub struct Search<'a> {
    /// [`SCHEMA`].
    schema: u32,
    /// The stations.
    stations: Vec<Station<'a>>,
}

impl Search<'static> {
    /// The JSON for the search results `found`.
    #[must_use]
    pub fn new(found: &[Match]) -> Self {
        Search {
            schema: SCHEMA,
            stations: found
                .iter()
                .map(|found| Station::new(found.complex))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stations::{complex_for_stop, search};

    /// The line [`write_line`] writes for `value`, without its newline.
    fn line(value: &impl Serialize) -> String {
        let mut out = Vec::new();
        write_line(&mut out, value).unwrap();
        let text = String::from_utf8(out).unwrap();
        text.strip_suffix('\n').unwrap().to_owned()
    }

    /// Every control character and bidi control in a string is escaped, keys
    /// included, and the JSON still reads back as the same text. Other characters,
    /// such as `·` and `↑`, are left as they are.
    #[test]
    fn controls_are_escaped() {
        let hostile = "a\u{0}\u{7}\u{8}\t\n\r\u{1b}]0;x\u{7f}\u{80}\u{85}\u{9b}\u{9f}\
                       \u{202a}\u{202e}\u{2066}\u{2069}·↑ b";
        let value = serde_json::json!({ hostile: [hostile] });
        let json = line(&value);
        assert_eq!(
            json,
            r#"{"a\u0000\u0007\b\t\n\r\u001b]0;x\u007f\u0080\u0085\u009b\u009f\u202a\u202e\u2066\u2069·↑ b":["a\u0000\u0007\b\t\n\r\u001b]0;x\u007f\u0080\u0085\u009b\u009f\u202a\u202e\u2066\u2069·↑ b"]}"#
        );
        assert!(!json.chars().any(|c| c.is_control() || is_bidi_control(c)));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&json).unwrap(),
            value
        );
    }

    /// A station has its name, every platform's stop ID, first the one the text output
    /// shows, its routes and its borough.
    #[test]
    fn station() {
        let union_sq = complex_for_stop("L03").unwrap();
        assert_eq!(
            line(&Station::new(union_sq)),
            r#"{"name":"14 St-Union Sq","stop_ids":["R20","L03","635"],"lines":["N","Q","R","W","L","4","5","6"],"borough":"Manhattan"}"#
        );
    }

    /// CLI-15: search results are in the order found, under the schema version.
    #[test]
    fn search_results() {
        let json = line(&Search::new(&search("bedford av")));
        assert!(
            json.starts_with(r#"{"schema":1,"stations":[{"name":"Bedford Av","stop_ids":["L08"],"lines":["L"],"borough":"Brooklyn"},"#),
            "{json}"
        );
        assert_eq!(line(&Search::new(&[])), r#"{"schema":1,"stations":[]}"#);
    }
}
