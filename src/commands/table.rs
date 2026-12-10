//! Tables for command output, such as `subway search`'s and `subway fav list`'s.
//!
//! The layout is the Python version's, which drew its tables with Rich and no
//! borders: a bold, dim header row, then one row per item, each column as wide as its
//! widest cell, with two spaces between columns. Cells are styled text, so they can
//! hold route badges.

use crate::render::{Style, Text, badge};

/// A table, built row by row.
#[derive(Debug, Clone)]
pub(crate) struct Table {
    /// The column headings.
    headers: Vec<&'static str>,
    /// The rows, each with one cell per column.
    rows: Vec<Vec<Text>>,
}

/// Columns are separated by this much space.
const GAP: &str = "  ";

impl Table {
    /// A table with these column headings and no rows yet.
    pub(crate) fn new(headers: impl IntoIterator<Item = &'static str>) -> Self {
        Table {
            headers: headers.into_iter().collect(),
            rows: Vec::new(),
        }
    }

    /// Adds a row, with one cell per column.
    pub(crate) fn push(&mut self, cells: Vec<Text>) {
        debug_assert_eq!(cells.len(), self.headers.len(), "one cell per column");
        self.rows.push(cells);
    }

    /// The table's lines: the header row, then the rows in the order they were added.
    /// Lines have no trailing whitespace, except a badge's own padding.
    pub(crate) fn lines(&self) -> Vec<Text> {
        let header_style = Style::new().bold().dimmed();
        let header: Vec<Text> = self
            .headers
            .iter()
            .map(|&title| Text::styled(title, header_style))
            .collect();
        let widths: Vec<usize> = (0..self.headers.len())
            .map(|column| {
                std::iter::once(&header)
                    .chain(&self.rows)
                    .map(|row| row[column].width())
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        std::iter::once(&header)
            .chain(&self.rows)
            .flat_map(|row| {
                let cells: Vec<Vec<Text>> = row.iter().map(|cell| vec![cell.clone()]).collect();
                draw_row(&cells, &widths)
            })
            .collect()
    }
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

/// Badges for `routes`, one space apart, as in the Python version's tables.
pub(crate) fn badges(routes: &[String]) -> Text {
    let mut text = Text::new();
    for (index, route) in routes.iter().enumerate() {
        if index > 0 {
            text.push(" ", Style::new());
        }
        text.push_span(badge(route, false));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::ColorMode;

    /// Each column is as wide as its widest cell, with two spaces between columns.
    #[test]
    fn layout() {
        let mut table = Table::new(["Stop ID", "Station", "Lines"]);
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
        let lines: Vec<String> = table.lines().iter().map(Text::plain).collect();
        assert_eq!(
            lines,
            [
                "Stop ID  Station          Lines",
                "R44      86 St             R ",
                "626      86 St-Lexington   4   5   6 ",
            ]
        );
    }

    /// The header is bold and dim; padding is plain.
    #[test]
    fn header_style() {
        let table = Table::new(["Name", "Lines"]);
        let header = &table.lines()[0];
        assert_eq!(
            header.render(ColorMode::TrueColor),
            "\x1b[1m\x1b[2mName\x1b[0m  \x1b[1m\x1b[2mLines\x1b[0m"
        );
    }

    /// Trailing space is trimmed, so an empty last cell leaves nothing behind.
    #[test]
    fn trailing_space() {
        let mut table = Table::new(["A", "B"]);
        table.push(vec!["long cell".into(), Text::new()]);
        let lines: Vec<String> = table.lines().iter().map(Text::plain).collect();
        assert_eq!(lines, ["A          B", "long cell"]);
    }
}
