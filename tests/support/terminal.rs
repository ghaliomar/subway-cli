//! Just enough of a terminal to check what watch mode draws on it, shared by the unit
//! tests of `term::Screen` and the pseudo-terminal tests in `tests/watch.rs`.
//!
//! It knows printable characters, each one column wide, `\r`, `\n` (as a carriage
//! return and a line feed, as a terminal's output processing does), `ESC [ n A`,
//! which stops at the top row, `ESC [ J`, `ESC [ H` and `ESC [ 2 J`, and ignores
//! other escape sequences, colors among them. Writing past the last column wraps, and
//! a line feed on the bottom row scrolls the top row off into the scrollback, where
//! the cursor can't go.

/// A terminal's screen and scrollback.
pub struct Terminal {
    /// The visible rows, top first.
    rows: Vec<Vec<char>>,
    /// The rows scrolled off the top, oldest first.
    pub scrollback: Vec<String>,
    /// The columns in a row.
    width: usize,
    /// The cursor's row.
    row: usize,
    /// The cursor's column.
    column: usize,
}

impl Terminal {
    /// An empty terminal `width` columns wide and `height` rows high.
    pub fn new(width: usize, height: usize) -> Self {
        Terminal {
            rows: vec![Vec::new(); height],
            scrollback: Vec::new(),
            width,
            row: 0,
            column: 0,
        }
    }

    /// The visible row `index`, without trailing spaces.
    pub fn row(&self, index: usize) -> String {
        let row: String = self.rows[index].iter().collect();
        row.trim_end().to_owned()
    }

    /// Moves to the start of the next row, scrolling if the cursor is on the bottom
    /// one.
    fn line_feed(&mut self) {
        self.column = 0;
        if self.row + 1 == self.rows.len() {
            let top = self.rows.remove(0);
            self.scrollback.push(top.into_iter().collect());
            self.rows.push(Vec::new());
        } else {
            self.row += 1;
        }
    }

    /// Writes `text` to the terminal.
    pub fn write(&mut self, text: &str) {
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            match c {
                '\n' => self.line_feed(),
                '\r' => self.column = 0,
                // The bell takes no room on the screen.
                '\x07' => {}
                '\x1b' => {
                    // `ESC [`, the parameters, then a final letter.
                    chars.next();
                    let mut parameters = String::new();
                    let mut last = ' ';
                    for c in chars.by_ref() {
                        if c.is_ascii_alphabetic() {
                            last = c;
                            break;
                        }
                        parameters.push(c);
                    }
                    let n = parameters.parse::<usize>().unwrap_or(1);
                    match (last, parameters.as_str()) {
                        ('A', _) => self.row = self.row.saturating_sub(n),
                        ('H', _) => (self.row, self.column) = (0, 0),
                        ('J', "2") => self.rows.iter_mut().for_each(Vec::clear),
                        ('J', "") => {
                            self.rows[self.row].truncate(self.column);
                            self.rows[self.row + 1..].iter_mut().for_each(Vec::clear);
                        }
                        _ => {}
                    }
                }
                c => {
                    if self.column == self.width {
                        self.line_feed();
                    }
                    let row = &mut self.rows[self.row];
                    if row.len() <= self.column {
                        row.resize(self.column + 1, ' ');
                    }
                    row[self.column] = c;
                    self.column += 1;
                }
            }
        }
    }
}
