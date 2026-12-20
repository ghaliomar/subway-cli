//! Tables for command output, such as `subway search`'s and `subway fav list`'s.
//!
//! Tables have no borders, which would only take up width: a bold, dim header row,
//! then one row per item, each column as wide as its widest cell, with two spaces
//! between columns. Cells are styled text, so they can hold route badges.
//!
//! # Fitting the output's width
//!
//! A table too wide for the output is narrowed to fit by wrapping cells within their
//! columns (OUT-3). Cells wrap as the board's alert text does ([`wrap`]): between
//! words and between badges, never inside a badge, with each continuation line
//! starting at the column's left edge, in the cell's own styles.
//! The widest column gives way first, so a long row of badges wraps before a short
//! name does, and columns about as wide as each other narrow together. Columns give
//! way in three steps, each going only as far as it has to:
//!
//! 1. Cells wrap between words and badges. The [`Fit::Wrap`] columns, such as a
//!    station's name and its lines, give way first: a [`Fit::Keep`] column, such as a
//!    stop ID, a borough or a direction, wraps only while it's wider than every
//!    `Wrap` column, and then no narrower than the widest of them. So a short stop ID
//!    or borough stays whole, while a direction with several long labels wraps along
//!    with the rest rather than squeezing them.
//! 2. If that isn't enough, every column wraps between words, headers included, so
//!    `Stop ID` becomes `Stop` over `ID` before any word is cut in half.
//! 3. If even that isn't enough, words are split between characters, the widest
//!    column first, as the board splits a word too long for its line.
//!
//! A table can have an [optional](Table::optional) column, such as `subway search`'s
//! borough. It's shown only when the table fits with every header on one line and
//! every word whole. Otherwise it's left out, and the other columns are fitted as if
//! it weren't there, in the steps above, so a word is split only where it can't fit
//! even without the column. This is decided from the cells, the headers' widths and
//! the widest word in each column, rather than from a fixed width. Counting the
//! headers whole means the column comes back only once there's room for it without
//! wrapping a header such as `Stop ID`.
//!
//! A cell can say where it had better break: a `\n` in it reads as a space while the
//! cell fits on one line, and is where it breaks first when it doesn't, so a phrase
//! after it, such as a favorite's `(6 min walk)`, moves to the next line whole, as long
//! as the column is wide enough for it.
//!
//! Space a column was given but couldn't use, as when a column of badges narrows a
//! whole badge at a time, goes back to the columns that gave way, `Keep` columns
//! first. A table that still doesn't fit, on a terminal narrower than its widest
//! badges and characters, sticks out. A table that fits is drawn as it would be on
//! the widest terminal.

use crate::arrivals::{is_line, route_name};
use crate::render::{Style, Text, badge, widest_part, widest_word, wrap};

/// How a column gives way when its table is too wide for the output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fit {
    /// Wraps first: free text such as a station's name, or a row of badges, which read
    /// well enough over several lines.
    Wrap,
    /// Kept whole unless it's wider than every [`Wrap`](Fit::Wrap) column, or wrapping
    /// those isn't enough: short values such as a stop ID or a borough, which read
    /// worse broken up.
    Keep,
}

/// A table, built row by row.
#[derive(Debug, Clone)]
pub(crate) struct Table {
    /// The column headings.
    headers: Vec<&'static str>,
    /// How each column gives way when the table is too wide.
    fits: Vec<Fit>,
    /// The rows, each with one cell per column.
    rows: Vec<Vec<Text>>,
    /// The column left out when the table can't keep its headers and words whole, if
    /// any (see [`Table::optional`]).
    optional: Option<usize>,
}

/// Columns are separated by this much space.
const GAP: &str = "  ";

impl Table {
    /// A table with these column headings, each with how its column gives way when the
    /// table is too wide, and no rows yet.
    pub(crate) fn new(columns: impl IntoIterator<Item = (&'static str, Fit)>) -> Self {
        let (headers, fits) = columns.into_iter().unzip();
        Table {
            headers,
            fits,
            rows: Vec::new(),
            optional: None,
        }
    }

    /// Makes the column headed `header` optional: it's left out when the table can't
    /// fit its width with every header and word whole (see the [module docs](self)).
    /// The column's cells are still added with each row.
    pub(crate) fn optional(mut self, header: &str) -> Self {
        let column = self.headers.iter().position(|&title| title == header);
        debug_assert!(column.is_some(), "no column headed {header}");
        self.optional = column;
        self
    }

    /// Adds a row, with one cell per column.
    pub(crate) fn push(&mut self, cells: Vec<Text>) {
        debug_assert_eq!(cells.len(), self.headers.len(), "one cell per column");
        self.rows.push(cells);
    }

    /// The table's lines, fitted to `width` columns as far as they can be (see the
    /// [module docs](self)): the header row, then the rows in the order they were
    /// added. Lines have no trailing whitespace, except a badge's own padding.
    pub(crate) fn lines(&self, width: usize) -> Vec<Text> {
        let header_style = Style::new().bold().dimmed();
        let header: Vec<Text> = self
            .headers
            .iter()
            .map(|&title| Text::styled(title, header_style))
            .collect();
        let rows: Vec<&Vec<Text>> = std::iter::once(&header).chain(&self.rows).collect();
        let shown = self.shown(&rows, width);
        let columns: Vec<Vec<&Text>> = shown
            .iter()
            .map(|&column| rows.iter().map(|row| &row[column]).collect())
            .collect();
        let fits: Vec<Fit> = shown.iter().map(|&column| self.fits[column]).collect();
        let widths = Self::widths(&columns, &fits, width);
        rows.iter()
            .flat_map(|row| {
                let cells: Vec<Vec<Text>> = shown
                    .iter()
                    .zip(&widths)
                    .map(|(&column, &width)| cell_lines(&row[column], width))
                    .collect();
                draw_row(&cells, &widths)
            })
            .collect()
    }

    /// The columns to draw in `width` columns, given the `rows` (the header's first):
    /// all of them, but for the [optional](Table::optional) one when the table can't
    /// fit with every header and every word whole: when the headers' widths and the
    /// widest word in each column, with the gaps, add up to more than `width`.
    fn shown(&self, rows: &[&Vec<Text>], width: usize) -> Vec<usize> {
        let all = 0..self.headers.len();
        let Some(optional) = self.optional else {
            return all.collect();
        };
        let floors: usize = all
            .clone()
            .map(|column| {
                rows.iter()
                    .map(|row| widest_word(&row[column]))
                    .chain(rows.first().map(|header| header[column].width()))
                    .max()
                    .unwrap_or(0)
            })
            .sum();
        let gaps = GAP.len() * self.headers.len().saturating_sub(1);
        if floors + gaps <= width {
            all.collect()
        } else {
            all.filter(|&column| column != optional).collect()
        }
    }

    /// How wide to make each column, given its cells (the header's first) and how it
    /// gives way (`fits`), for the table to fit in `width` columns if it can: each
    /// column as wide as its widest cell, narrowed in the steps the
    /// [module docs](self) describe if that's too wide.
    fn widths(columns: &[Vec<&Text>], fits: &[Fit], width: usize) -> Vec<usize> {
        let natural: Vec<usize> = columns
            .iter()
            .map(|cells| column_width(cells, usize::MAX))
            .collect();
        let room = width.saturating_sub(GAP.len() * columns.len().saturating_sub(1));
        if natural.iter().sum::<usize>() <= room {
            return natural;
        }
        let widest = |measure: fn(&Text) -> usize| -> Vec<usize> {
            columns
                .iter()
                .map(|cells| cells.iter().map(|cell| measure(cell)).max().unwrap_or(0))
                .collect()
        };
        let words = widest(widest_word);
        let parts: Vec<usize> = widest(widest_part).iter().map(|&w| w.max(1)).collect();
        let mut widths = natural.clone();
        shrink(columns, &mut widths, words.clone(), Some(fits), room);
        shrink(columns, &mut widths, words, None, room);
        shrink(columns, &mut widths, parts, None, room);
        // Space left over goes back to the columns that gave way, `Keep` ones first.
        let mut order: Vec<usize> = (0..columns.len()).collect();
        order.sort_by_key(|&column| fits[column] == Fit::Wrap);
        for column in order {
            let spare = room.saturating_sub(widths.iter().sum());
            if spare > 0 && widths[column] < natural[column] {
                let target = (widths[column] + spare).min(natural[column]);
                widths[column] = widths[column].max(column_width(&columns[column], target));
            }
        }
        widths
    }
}

/// Narrows columns, widest first, until their `widths` add up to no more than `room`
/// or each is down to its floor in `floors`. With `fits`, a [`Fit::Keep`] column
/// narrows only while it's wider than every [`Fit::Wrap`] column.
///
/// The widest columns narrow together, to the width of the next widest or as far as
/// the excess calls for if that's less, and so on: so the widest column narrows
/// first, and columns of about the same width narrow together. A column can end up
/// narrower than it was asked to be, as when a column of badges loses a whole badge.
fn shrink(
    columns: &[Vec<&Text>],
    widths: &mut [usize],
    mut floors: Vec<usize>,
    fits: Option<&[Fit]>,
    room: usize,
) {
    let kept = |column: usize| fits.is_some_and(|fits| fits[column] == Fit::Keep);
    loop {
        let excess = widths.iter().sum::<usize>().saturating_sub(room);
        let widest_wrapping = (0..widths.len())
            .filter(|&column| !kept(column))
            .map(|column| widths[column])
            .max()
            .unwrap_or(0);
        let narrowable: Vec<usize> = (0..widths.len())
            .filter(|&column| widths[column] > floors[column])
            .filter(|&column| !kept(column) || widths[column] > widest_wrapping)
            .collect();
        let Some(widest) = narrowable.iter().map(|&column| widths[column]).max() else {
            return;
        };
        if excess == 0 {
            return;
        }
        // Every column counts here, even one that can't narrow, so a kept column
        // stops at the width of the widest wrapping one.
        let next = widths
            .iter()
            .copied()
            .filter(|&width| width < widest)
            .max()
            .unwrap_or(0);
        let tied: Vec<usize> = narrowable
            .into_iter()
            .filter(|&column| widths[column] == widest)
            .collect();
        let target = widest.saturating_sub(excess.div_ceil(tied.len())).max(next);
        for column in tied {
            let narrower = column_width(&columns[column], target.max(floors[column]));
            if narrower < widths[column] {
                widths[column] = narrower;
            } else {
                // Wrapping to a floor or wider never makes a line wider than asked, so
                // this doesn't happen; if it did, the column is as narrow as it gets,
                // and saying so keeps the loop from coming back to it.
                floors[column] = widths[column];
            }
        }
    }
}

/// How wide a column of `cells` is with each cell wider than `width` wrapped to it.
fn column_width(cells: &[&Text], width: usize) -> usize {
    cells
        .iter()
        .flat_map(|cell| cell_lines(cell, width))
        .map(|line| line.width())
        .max()
        .unwrap_or(0)
}

/// The lines of `cell` in a column `width` wide: the cell on one line if it fits, with
/// a space for each `\n` in it, or else [wrapped](wrap) to the width, breaking at each
/// `\n` first.
fn cell_lines(cell: &Text, width: usize) -> Vec<Text> {
    let line = one_line(cell);
    if line.width() <= width {
        vec![line]
    } else {
        wrap(cell, width, None)
    }
}

/// `cell` on one line: each `\n` in it, where it had better break, as a space.
fn one_line(cell: &Text) -> Text {
    let mut line = Text::new();
    for span in cell.spans() {
        if span.is_atomic() || !span.text().contains('\n') {
            line.push_span(span.clone());
        } else {
            line.push(span.text().replace('\n', " "), span.style());
        }
    }
    line
}

/// The lines of one row, whose cells are given as lines of their own, each cell padded
/// to its column's width. The row is as tall as its tallest cell; a shorter cell is
/// blank below its last line. Lines have no trailing whitespace, except a badge's own
/// padding.
fn draw_row(cells: &[Vec<Text>], widths: &[usize]) -> Vec<Text> {
    let height = cells.iter().map(Vec::len).max().unwrap_or(0).max(1);
    (0..height)
        .map(|index| {
            let mut line = Text::new();
            for (column, (cell, &width)) in cells.iter().zip(widths).enumerate() {
                if column > 0 {
                    line.push(GAP, Style::new());
                }
                let part = cell.get(index).cloned().unwrap_or_default();
                let missing = width.saturating_sub(part.width());
                line.append(part);
                line.pad_to(line.width() + missing);
            }
            line.trim_end();
            line
        })
        .collect()
}

/// Badges for `lines` ([`line_name`](crate::arrivals::line_name)), one space apart,
/// where a cell too wide for its column can wrap. A line such as `FX` gets its
/// express badge; one that isn't a subway line ([`is_line`]), from a hand-edited
/// favorite, is drawn as read, white on grey, rather than as some express.
pub(crate) fn badges(lines: &[String]) -> Text {
    let mut text = Text::new();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            text.push(" ", Style::new());
        }
        let (name, express) = if is_line(line) {
            route_name(line)
        } else {
            (line.as_str(), false)
        };
        text.push_span(badge(name, express));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{ColorMode, Span};

    /// The plain text of each line.
    fn plain(lines: &[Text]) -> Vec<String> {
        lines.iter().map(Text::plain).collect()
    }

    /// A row of `subway search`'s table: stop ID, name, lines and borough.
    type Station = (
        &'static str,
        &'static str,
        &'static [&'static str],
        &'static str,
    );

    /// Two of `subway search times sq`'s results: the station with the most lines, and
    /// one with a long name.
    const TIMES_SQ: [Station; 2] = [
        (
            "R16",
            "Times Sq-42 St",
            &["N", "Q", "R", "W", "A", "C", "E", "1", "2", "3", "7", "S"],
            "Manhattan",
        ),
        ("214", "West Farms Sq-E Tremont Av", &["2", "5"], "Bronx"),
    ];

    /// A table like `subway search`'s, of `stations`.
    fn search_table(stations: &[Station]) -> Table {
        let mut table = Table::new([
            ("Stop ID", Fit::Keep),
            ("Station", Fit::Wrap),
            ("Lines", Fit::Wrap),
            ("Borough", Fit::Keep),
        ]);
        for &(stop_id, name, routes, borough) in stations {
            let routes: Vec<String> = routes.iter().map(|&route| route.to_owned()).collect();
            table.push(vec![
                stop_id.into(),
                name.into(),
                badges(&routes),
                Text::styled(borough, Style::new().dimmed()),
            ]);
        }
        table
    }

    /// The text without whitespace, sorted: what's left to read whichever way it's
    /// laid out.
    fn ink(text: &str) -> Vec<char> {
        let mut ink: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
        ink.sort_unstable();
        ink
    }

    /// Each column is as wide as its widest cell, with two spaces between columns.
    #[test]
    fn layout() {
        let mut table = Table::new([
            ("Stop ID", Fit::Keep),
            ("Station", Fit::Wrap),
            ("Lines", Fit::Wrap),
        ]);
        table.push(vec![
            "R44".into(),
            "86 St".into(),
            badges(&["R".to_owned()]),
        ]);
        let routes = ["4", "5", "6"].map(str::to_owned);
        table.push(vec![
            "626".into(),
            "86 St-Lexington".into(),
            badges(&routes),
        ]);
        assert_eq!(
            plain(&table.lines(80)),
            [
                "Stop ID  Station          Lines",
                "R44      86 St             R ",
                "626      86 St-Lexington   4   5   6 ",
            ]
        );
    }

    /// A `\n` in a cell is a space while the cell fits on one line, and where it
    /// breaks first otherwise, so what follows it moves to the next line whole; in a
    /// column too narrow for that, it wraps as any text does.
    #[test]
    fn preferred_breaks() {
        let mut table = Table::new([("Name", Fit::Wrap), ("Station", Fit::Wrap)]);
        table.push(vec!["home".into(), "Bedford Av\n(12 min walk)".into()]);
        table.push(vec!["work".into(), "Union Sq".into()]);
        assert_eq!(
            plain(&table.lines(80)),
            [
                "Name  Station",
                "home  Bedford Av (12 min walk)",
                "work  Union Sq",
            ]
        );
        assert_eq!(
            plain(&table.lines(25)),
            [
                "Name  Station",
                "home  Bedford Av",
                "      (12 min walk)",
                "work  Union Sq",
            ]
        );
        assert_eq!(
            plain(&table.lines(16)),
            [
                "Name  Station",
                "home  Bedford Av",
                "      (12 min",
                "      walk)",
                "work  Union Sq",
            ]
        );
    }

    /// The header is bold and dim; padding is plain.
    #[test]
    fn header_style() {
        let table = Table::new([("Name", Fit::Wrap), ("Lines", Fit::Wrap)]);
        let header = &table.lines(80)[0];
        assert_eq!(
            header.render(ColorMode::TrueColor),
            "\x1b[1m\x1b[2mName\x1b[0m  \x1b[1m\x1b[2mLines\x1b[0m"
        );
    }

    /// Trailing space is trimmed, so an empty last cell leaves nothing behind.
    #[test]
    fn trailing_space() {
        let mut table = Table::new([("A", Fit::Wrap), ("B", Fit::Wrap)]);
        table.push(vec!["long cell".into(), Text::new()]);
        assert_eq!(plain(&table.lines(80)), ["A          B", "long cell"]);
    }

    /// OUT-3: a table that fits is drawn as on the widest terminal, down to the width
    /// it takes exactly.
    #[test]
    fn fitting_tables_are_unchanged() {
        let table = search_table(&TIMES_SQ);
        let wide = table.lines(1000);
        let width = wide.iter().map(Text::width).max().unwrap();
        assert_eq!(width, 95);
        assert_eq!(table.lines(width), wide);
        assert_ne!(table.lines(width - 1), wide);
    }

    /// OUT-3: too wide, a row of badges wraps first, between badges, its continuation
    /// lines starting under the column; the other columns stay as they are.
    #[test]
    fn badges_wrap_first() {
        let lines = plain(&search_table(&TIMES_SQ).lines(80));
        assert_eq!(
            lines,
            [
                "Stop ID  Station                     Lines                            Borough",
                "R16      Times Sq-42 St               N   Q   R   W   A   C   E   1   Manhattan",
                "                                      2   3   7   S ",
                "214      West Farms Sq-E Tremont Av   2   5                           Bronx",
            ]
        );
    }

    /// OUT-3: narrower, the name wraps between words too, and the stop ID and borough
    /// stay whole as long as wrapping the name and lines is enough.
    #[test]
    fn names_wrap_next() {
        let lines = plain(&search_table(&TIMES_SQ).lines(40));
        assert_eq!(
            lines,
            [
                "Stop ID  Station      Lines    Borough",
                "R16      Times Sq-42   N   Q   Manhattan",
                "         St            R   W ",
                "                       A   C ",
                "                       E   1 ",
                "                       2   3 ",
                "                       7   S ",
                "214      West Farms    2   5   Bronx",
                "         Sq-E",
                "         Tremont Av",
            ]
        );
    }

    /// OUT-3: when wrapping the name and lines between words isn't enough, the stop
    /// ID's header wraps at its space before any word is split; then the widest
    /// column's words are split.
    #[test]
    fn words_are_split_last() {
        let table = search_table(&[
            ("A44", "Clinton-Washington Avs", &["C"], "Brooklyn"),
            TIMES_SQ[0],
        ]);
        assert_eq!(
            plain(&table.lines(40)),
            [
                "Stop  Station           Lines  Borough",
                "ID",
                "A44   Clinton-Washingt   C     Brooklyn",
                "      on Avs",
                "R16   Times Sq-42 St     N     Manhattan",
                "                         Q ",
                "                         R ",
                "                         W ",
                "                         A ",
                "                         C ",
                "                         E ",
                "                         1 ",
                "                         2 ",
                "                         3 ",
                "                         7 ",
                "                         S ",
            ]
        );
    }

    /// A table like `subway search`'s, of `stations`, with an Access column after the
    /// borough: the borough optional if `optional`, and left out altogether if
    /// `borough` is false.
    fn search_table_with_access(stations: &[Station], borough: bool, optional: bool) -> Table {
        let mut columns = vec![
            ("Stop ID", Fit::Keep),
            ("Station", Fit::Wrap),
            ("Lines", Fit::Wrap),
            ("Borough", Fit::Keep),
            ("Access", Fit::Wrap),
        ];
        if !borough {
            columns.remove(3);
        }
        let mut table = Table::new(columns);
        for &(stop_id, name, routes, place) in stations {
            let routes: Vec<String> = routes.iter().map(|&route| route.to_owned()).collect();
            let mut row = vec![stop_id.into(), name.into(), badges(&routes)];
            if borough {
                row.push(Text::styled(place, Style::new().dimmed()));
            }
            // A long word, so the Access column, which wraps, is the widest to give way.
            row.push("accessible (N Q R W L), inaccessible (1 2 3)".into());
            table.push(row);
        }
        if optional {
            table = table.optional("Borough");
        }
        table
    }

    /// OUT-3: an optional column, here the borough, is shown exactly where the table
    /// fits with every header and word whole, which the cells decide: from 48 columns,
    /// the headers' widths or widest words (`Stop ID`, `Tremont`, `Lines`,
    /// `Manhattan`, `inaccessible`) and the gaps. Narrower, the table is drawn as if
    /// it never had the column, each other column giving way as its own [`Fit`] says,
    /// so no word is split down to 34 columns, where the rest still fits whole, and
    /// only where they must below that. Wider, it's drawn as if the column weren't
    /// optional.
    #[test]
    fn optional_columns_go_before_words_split() {
        let full = search_table_with_access(&TIMES_SQ, true, false);
        let optional = search_table_with_access(&TIMES_SQ, true, true);
        let without = search_table_with_access(&TIMES_SQ, false, false);
        // Every word of the table, whole, and the header's.
        let words: Vec<String> = plain(&full.lines(1000))
            .join(" ")
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let shown_from = 7 + 7 + 5 + 9 + 12 + 4 * GAP.len();
        // Stop ID's "Stop", Tremont, Lines and inaccessible, and the gaps.
        let whole_from = 4 + 7 + 5 + 12 + 3 * GAP.len();
        assert_eq!((shown_from, whole_from), (48, 34));
        for width in 0..=120 {
            let lines = plain(&optional.lines(width));
            if width >= shown_from {
                assert_eq!(lines, plain(&full.lines(width)), "{width}");
                continue;
            }
            assert_eq!(lines, plain(&without.lines(width)), "{width}");
            if width >= whole_from {
                for word in lines.join(" ").split_whitespace() {
                    assert!(words.iter().any(|w| w == word), "{word} at {width}");
                }
            }
        }
        assert_eq!(
            plain(&optional.lines(47)),
            [
                "Stop ID  Station      Lines        Access",
                "R16      Times Sq-42   N   Q   R   accessible",
                "         St            W   A   C   (N Q R W L),",
                "                       E   1   2   inaccessible",
                "                       3   7   S   (1 2 3)",
                "214      West Farms    2   5       accessible",
                "         Sq-E                      (N Q R W L),",
                "         Tremont Av                inaccessible",
                "                                   (1 2 3)",
            ]
        );
    }

    /// OUT-3: a kept column wider than all the others, such as a direction with many
    /// labels, wraps along with them rather than leaving them no room; the short
    /// cells in it stay whole.
    #[test]
    fn wide_kept_columns_wrap_too() {
        let mut table = Table::new([
            ("Name", Fit::Wrap),
            ("Station", Fit::Wrap),
            ("Lines", Fit::Wrap),
            ("Direction", Fit::Keep),
        ]);
        let routes: Vec<String> = TIMES_SQ[0]
            .2
            .iter()
            .map(|&route| route.to_owned())
            .collect();
        table.push(vec![
            "times square everything".into(),
            "Times Sq-42 St".into(),
            badges(&routes),
            "↑ Uptown & Queens · Uptown - Queens · Uptown & The Bronx · Queens".into(),
        ]);
        table.push(vec![
            "home".into(),
            "Bedford Av".into(),
            "all".into(),
            "↑ Manhattan".into(),
        ]);
        assert_eq!(
            plain(&table.lines(80)),
            [
                "Name          Station         Lines                Direction",
                "times square  Times Sq-42 St   N   Q   R   W   A   ↑ Uptown & Queens · Uptown -",
                "everything                     C   E   1   2   3   Queens · Uptown & The Bronx ·",
                "                               7   S               Queens",
                "home          Bedford Av      all                  ↑ Manhattan",
            ]
        );
    }

    /// OUT-3: at any width, nothing is lost and no badge is split; lines fit whenever
    /// the widest badges and characters can; and the stop ID and borough stay whole
    /// whenever wrapping the name and lines between words is enough.
    #[test]
    fn any_width() {
        let table = search_table(&TIMES_SQ);
        let cells: String = std::iter::once(String::from("Stop ID Station Lines Borough"))
            .chain(TIMES_SQ.iter().map(|(stop_id, name, routes, borough)| {
                format!("{stop_id} {name} {} {borough}", routes.concat())
            }))
            .collect();
        let all_badges = |lines: &[Text]| -> Vec<Span> {
            lines
                .iter()
                .flat_map(Text::spans)
                .filter(|span| span.is_atomic())
                .cloned()
                .collect()
        };
        let wide = table.lines(1000);
        // Stop ID, the widest word in Station, Lines and Manhattan, and the gaps.
        let whole_from = 7 + 7 + 5 + 9 + 3 * GAP.len();
        // The widest badge or character in each column, and the gaps.
        let fits_from = 1 + 1 + 3 + 1 + 3 * GAP.len();
        for width in 0..=100 {
            let lines = table.lines(width);
            let text = plain(&lines).join("\n");
            assert_eq!(ink(&text), ink(&cells), "{width}");
            assert_eq!(all_badges(&lines), all_badges(&wide), "{width}");
            if width >= fits_from {
                assert!(lines.iter().all(|line| line.width() <= width), "{text}");
            }
            if width >= whole_from {
                for word in ["Stop ID", "R16", "214", "Manhattan", "Bronx"] {
                    assert!(text.contains(word), "{word} at {width}:\n{text}");
                }
            }
        }
    }

    /// OUT-3: wrapped cells keep their styles on every line: badges their colors, a dim
    /// cell its dimness, the header its bold and dim.
    #[test]
    fn wrapped_cells_keep_their_styles() {
        let dim = Style::new().dimmed();
        let header = Style::new().bold().dimmed();
        let mut table = Table::new([("Lines", Fit::Wrap), ("Borough", Fit::Keep)]);
        let routes = ["4", "5", "6"].map(str::to_owned);
        table.push(vec![badges(&routes), Text::styled("Staten Island", dim)]);
        let lines = table.lines(16);
        assert_eq!(
            plain(&lines),
            ["Lines    Borough", " 4   5   Staten", " 6       Island"]
        );
        assert_eq!(
            lines[0].spans(),
            [
                Span::new("Lines", header),
                Span::new("    ", Style::new()),
                Span::new("Borough", header),
            ]
        );
        assert_eq!(
            lines[1].spans(),
            [
                badge("4", false),
                Span::new(" ", Style::new()),
                badge("5", false),
                Span::new("  ", Style::new()),
                Span::new("Staten", dim),
            ]
        );
        assert_eq!(
            lines[2].spans(),
            [
                badge("6", false),
                Span::new("      ", Style::new()),
                Span::new("Island", dim),
            ]
        );
    }
}
