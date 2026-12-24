//! The terminal: whether output gets colors (OUT-2), how many (OUT-2a), how wide it is
//! (OUT-3), and redrawing the board in watch mode (BRD-11, [`Screen`]).
//!
//! Results go to stdout and errors and notes to stderr, and either can be redirected
//! on its own, so each stream gets its own decision: `subway | less` should print a
//! plain board but can still show errors in color.
//!
//! A terminal that says it shows 24-bit color, through the `COLORTERM` environment
//! variable, gets the badges' exact colors, and so does a Windows console that
//! understands ANSI codes, such as Windows Terminal, which doesn't set `COLORTERM`;
//! any other gets the nearest colors of the standard 256-color palette.
//!
//! The board is laid out for the terminal's width. Output that isn't going to a
//! terminal, such as a pipe into another program, is laid out for `COLUMNS` columns
//! if that environment variable is set; otherwise for the width of the terminal on
//! another standard stream, so `subway | less` still fits the screen; and otherwise
//! for 80.
//!
//! Each decision is a pure function of its inputs ([`color_mode`], [`width`]), so it's
//! tested without a terminal or changes to the environment; [`Stream::color`] and
//! [`Stream::width`] feed them the real ones. Both are cheap enough to ask again
//! before each redraw, so a resized terminal gets a board that fits.

use std::ffi::OsStr;
use std::io::{self, IsTerminal as _, Write};
use std::num::IntErrorKind;

use anstream::{AutoStream, ColorChoice};

use crate::render::{ColorMode, Style, Text};

/// One of the two output streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    /// Standard output, for results such as the board.
    Stdout,
    /// Standard error, for errors and notes.
    Stderr,
}

impl Stream {
    /// Whether the stream is a terminal, rather than a file or a pipe.
    #[must_use]
    pub fn is_terminal(self) -> bool {
        match self {
            Stream::Stdout => std::io::stdout().is_terminal(),
            Stream::Stderr => std::io::stderr().is_terminal(),
        }
    }

    /// How to write colors to the stream, judging by the real terminal and
    /// environment ([`color_mode`]): pass it to [`Text::render`](crate::render::Text::render)
    /// and to [`stdout`] or [`stderr`].
    #[must_use]
    pub fn color(self) -> ColorMode {
        let is_terminal = self.is_terminal();
        color_mode(
            is_terminal,
            std::env::var_os("NO_COLOR").as_deref(),
            std::env::var_os("COLORTERM").as_deref(),
            is_terminal && windows_ansi_console(),
        )
    }

    /// How many columns to lay output on the stream out for, judging by the real
    /// terminals and environment ([`width`]).
    ///
    /// The other streams asked are stderr, unless that's this stream, then stdin.
    #[must_use]
    pub fn width(self) -> usize {
        let (own, stderr) = match self {
            Stream::Stdout => (
                terminal_size::terminal_size_of(std::io::stdout()),
                terminal_size::terminal_size_of(std::io::stderr()),
            ),
            Stream::Stderr => (terminal_size::terminal_size_of(std::io::stderr()), None),
        };
        let stdin = terminal_size::terminal_size_of(std::io::stdin());
        width(
            columns_of(own),
            std::env::var_os("COLUMNS").as_deref(),
            [columns_of(stderr), columns_of(stdin)],
        )
    }

    /// How many rows the stream's terminal has, or `None` if it isn't a terminal: watch
    /// mode cuts a board to fit ([`Screen`]).
    #[must_use]
    pub fn height(self) -> Option<usize> {
        let size = match self {
            Stream::Stdout => terminal_size::terminal_size_of(std::io::stdout()),
            Stream::Stderr => terminal_size::terminal_size_of(std::io::stderr()),
        };
        size.map(|(_, terminal_size::Height(rows))| usize::from(rows))
            .filter(|&rows| rows > 0)
    }

    /// Whether watch mode can redraw the board in place on the stream, judging by the
    /// real terminal ([`redraws_in_place`]).
    #[must_use]
    pub fn redraws_in_place(self) -> bool {
        let is_terminal = self.is_terminal();
        redraws_in_place(
            is_terminal,
            cfg!(windows),
            is_terminal && windows_ansi_console(),
        )
    }
}

/// Whether watch mode can redraw the board in place on a stream (BRD-11), moving the
/// cursor back over the last board with ANSI codes: only on a terminal, and on Windows
/// only on a console that understands them (`windows_ansi`), such as Windows Terminal
/// or a recent conhost.
///
/// The legacy Windows console can't be switched to understanding ANSI codes, and would
/// print them as text. Colors still reach it, translated by [`stdout`], but cursor
/// movement wouldn't, so there each board is printed after the last, as for a pipe.
/// That also happens on a console that understands them if stderr is redirected, as
/// in `subway … --watch 2> log`: switching to ANSI codes is asked for stdout and stderr
/// together, and fails as a whole.
///
/// ```
/// use subway::term::redraws_in_place;
///
/// assert!(redraws_in_place(true, false, false));
/// assert!(redraws_in_place(true, true, true));
/// assert!(!redraws_in_place(true, true, false));
/// assert!(!redraws_in_place(false, false, false));
/// ```
#[must_use]
pub fn redraws_in_place(is_terminal: bool, windows: bool, windows_ansi: bool) -> bool {
    is_terminal && (!windows || windows_ansi)
}

/// Whether the program's console is a Windows console that understands ANSI codes:
/// Windows Terminal, or a recent conhost. Always false outside Windows.
///
/// Asking switches the console to understanding ANSI codes if it can, which is what
/// [`stdout`] and [`stderr`] do anyway before writing colors.
fn windows_ansi_console() -> bool {
    anstyle_query::windows::enable_ansi_colors().unwrap_or(false)
}

/// The width in columns of a terminal size, if there is one.
fn columns_of(size: Option<(terminal_size::Width, terminal_size::Height)>) -> Option<u16> {
    size.map(|(terminal_size::Width(columns), _)| columns)
}

/// The width to use when neither a terminal nor `COLUMNS` gives one.
pub const DEFAULT_WIDTH: usize = 80;

/// The widest output is laid out for, whatever the terminal or `COLUMNS` says: lines
/// are built padded to the width, so `COLUMNS=1000000000000` would otherwise allocate
/// gigabytes per line, or abort.
pub const MAX_WIDTH: usize = 1000;

/// How many columns to lay output out for (OUT-3), the first of:
///
/// 1. the width of the stream's own terminal, `own`, if it's a terminal;
/// 2. the `COLUMNS` environment variable, `columns`, if it's set to a positive whole
///    number;
/// 3. the width of the first of the `others` standard streams that's a terminal, so
///    `subway | less` is laid out for the screen it ends up on;
/// 4. [`DEFAULT_WIDTH`].
///
/// `own` and each of `others` are a stream's terminal width, or `None` if it isn't a
/// terminal. A terminal width of 0 is ignored. `COLUMNS` comes before the other streams
/// so tests and scripts get the width they ask for.
///
/// Whichever gives it, the width is at most [`MAX_WIDTH`]: a `COLUMNS` too big to
/// count is still a positive whole number, and gives that too.
///
/// ```
/// use std::ffi::OsStr;
/// use subway::term::width;
///
/// let columns = Some(OsStr::new("100"));
/// assert_eq!(width(Some(120), columns, [Some(132)]), 120);
/// assert_eq!(width(None, columns, [Some(132)]), 100);
/// assert_eq!(width(None, None, [None, Some(132)]), 132);
/// assert_eq!(width(None, None, [None, None]), 80);
/// assert_eq!(width(None, Some(OsStr::new("1000000000000")), []), 1000);
/// ```
#[must_use]
pub fn width(
    own: Option<u16>,
    columns: Option<&OsStr>,
    others: impl IntoIterator<Item = Option<u16>>,
) -> usize {
    let terminal = |width: Option<u16>| width.map(usize::from).filter(|&width| width > 0);
    let columns = || {
        let width = match columns?.to_str()?.parse::<usize>() {
            Ok(width) => width,
            Err(error) if *error.kind() == IntErrorKind::PosOverflow => usize::MAX,
            Err(_) => return None,
        };
        Some(width).filter(|&width| width > 0)
    };
    terminal(own)
        .or_else(columns)
        .or_else(|| others.into_iter().find_map(terminal))
        .unwrap_or(DEFAULT_WIDTH)
        .min(MAX_WIDTH)
}

/// Whether to use colors on a stream (OUT-2): only if it's a terminal and the
/// `NO_COLOR` environment variable isn't set to anything but an empty string.
///
/// `no_color` is the variable's value, if it's set. An empty value counts as unset, as
/// the [`NO_COLOR` convention](https://no-color.org/) says.
///
/// ```
/// use std::ffi::OsStr;
/// use subway::term::use_color;
///
/// assert!(use_color(true, None));
/// assert!(!use_color(false, None));
/// assert!(!use_color(true, Some(OsStr::new("1"))));
/// ```
#[must_use]
pub fn use_color(is_terminal: bool, no_color: Option<&OsStr>) -> bool {
    is_terminal && no_color.is_none_or(OsStr::is_empty)
}

/// How many colors a stream that gets colors can show (OUT-2a): 24-bit color if the
/// `COLORTERM` environment variable is `truecolor` or `24bit`, or if the stream is a
/// Windows console that understands ANSI codes; otherwise the standard 256-color
/// palette.
///
/// `colorterm` is the variable's value, if it's set. Surrounding whitespace and case
/// don't matter, since nothing standardizes the value's spelling. Terminals that show
/// 24-bit color set `COLORTERM` to say so; older macOS Terminal.app versions, which
/// don't set it, show 24-bit colors wrongly.
///
/// `windows_ansi` is whether the stream is a Windows console that understands ANSI
/// codes, such as Windows Terminal or a recent conhost. Those show 24-bit color, but
/// Windows Terminal doesn't set `COLORTERM`. It's always false on other systems; the
/// rule is the same everywhere, so it's tested everywhere.
///
/// Whether the stream gets colors at all is up to [`use_color`].
///
/// ```
/// use std::ffi::OsStr;
/// use subway::render::ColorMode;
/// use subway::term::color_depth;
///
/// assert_eq!(color_depth(Some(OsStr::new("truecolor")), false), ColorMode::TrueColor);
/// assert_eq!(color_depth(Some(OsStr::new("24bit")), false), ColorMode::TrueColor);
/// assert_eq!(color_depth(None, true), ColorMode::TrueColor);
/// assert_eq!(color_depth(None, false), ColorMode::Ansi256);
/// ```
#[must_use]
pub fn color_depth(colorterm: Option<&OsStr>, windows_ansi: bool) -> ColorMode {
    let value = colorterm.and_then(OsStr::to_str).map(str::trim);
    let says_truecolor = value.is_some_and(|value| {
        value.eq_ignore_ascii_case("truecolor") || value.eq_ignore_ascii_case("24bit")
    });
    if says_truecolor || windows_ansi {
        ColorMode::TrueColor
    } else {
        ColorMode::Ansi256
    }
}

/// How to write colors to a stream (OUT-2, OUT-2a): [`Off`](ColorMode::Off) unless
/// [`use_color`] says the stream gets colors, and then as many as [`color_depth`]
/// says.
///
/// `is_terminal` is whether the stream is a terminal; `no_color` and `colorterm` are
/// the values of the `NO_COLOR` and `COLORTERM` environment variables, if they're set;
/// `windows_ansi` is whether the stream is a Windows console that understands ANSI
/// codes.
///
/// ```
/// use std::ffi::OsStr;
/// use subway::render::ColorMode;
/// use subway::term::color_mode;
///
/// let truecolor = Some(OsStr::new("truecolor"));
/// assert_eq!(color_mode(true, None, truecolor, false), ColorMode::TrueColor);
/// assert_eq!(color_mode(true, None, None, false), ColorMode::Ansi256);
/// assert_eq!(color_mode(true, None, None, true), ColorMode::TrueColor);
/// assert_eq!(color_mode(false, None, truecolor, false), ColorMode::Off);
/// assert_eq!(color_mode(true, Some(OsStr::new("1")), truecolor, false), ColorMode::Off);
/// ```
#[must_use]
pub fn color_mode(
    is_terminal: bool,
    no_color: Option<&OsStr>,
    colorterm: Option<&OsStr>,
    windows_ansi: bool,
) -> ColorMode {
    if use_color(is_terminal, no_color) {
        color_depth(colorterm, windows_ansi)
    } else {
        ColorMode::Off
    }
}

/// Standard output, for writing text [rendered](crate::render::Text::render) in color
/// mode `mode`, normally [`Stream::Stdout.color()`](Stream::color).
///
/// Text rendered without color passes through unchanged. With color, Windows
/// consoles are switched to understanding ANSI codes; a console too old for that gets
/// the nearest colors it has instead.
///
/// ```no_run
/// use std::io::Write as _;
/// use subway::render::{Style, Text};
/// use subway::term::{self, Stream};
///
/// let mode = Stream::Stdout.color();
/// let line = Text::styled("Woodlawn", Style::new().bold());
/// writeln!(term::stdout(mode), "{}", line.render(mode))?;
/// # Ok::<(), std::io::Error>(())
/// ```
#[must_use]
pub fn stdout(mode: ColorMode) -> AutoStream<std::io::Stdout> {
    AutoStream::new(std::io::stdout(), choice(mode))
}

/// Standard error, for writing text [rendered](crate::render::Text::render) in color
/// mode `mode`, normally [`Stream::Stderr.color()`](Stream::color). See [`stdout`].
#[must_use]
pub fn stderr(mode: ColorMode) -> AutoStream<std::io::Stderr> {
    AutoStream::new(std::io::stderr(), choice(mode))
}

/// The `anstream` setting for a color decision already made: [`color_mode`] has
/// already looked at the terminal, so `anstream` shouldn't look again, but it still
/// adapts to Windows consoles.
fn choice(mode: ColorMode) -> ColorChoice {
    match mode {
        ColorMode::Off => ColorChoice::Never,
        ColorMode::Ansi256 | ColorMode::TrueColor => ColorChoice::Always,
    }
}

/// Hides the cursor, so it doesn't flicker across the board as watch mode redraws it.
pub const HIDE_CURSOR: &str = "\x1b[?25l";

/// Shows the cursor again, when watch mode ends.
pub const SHOW_CURSOR: &str = "\x1b[?25h";

/// Moves the cursor to the top left corner and clears the screen, to draw a frame
/// afresh when what's on the screen isn't known.
const CLEAR_SCREEN: &str = "\x1b[H\x1b[2J";

/// Rings the terminal's bell (BEL), for watch mode's `--bell`. What it does is the
/// terminal's choice: a sound, a flash, a notification or a mark on the window.
pub const BELL: &str = "\x07";

/// What watch mode writes, frame after frame (BRD-11): on a terminal, each board
/// replaces the last; anywhere else, each follows the last after a blank line.
///
/// On a terminal the cursor is hidden while watching, and each frame is drawn over the
/// one before: the cursor moves back up the rows that frame took, and everything below
/// it is cleared. It's done with plain ANSI codes, written to the same stream as the
/// board, and without switching to the terminal's alternate screen, so the last board
/// stays on the screen when watching ends.
///
/// A line wider than the terminal takes more than one row, and a frame taller than the
/// terminal can't be moved back over once its top has scrolled away. So rows are
/// counted at the frame's width, and a frame too tall for the terminal is cut to fit,
/// ending with a dim `…` to show that it was.
/// [`finish`](Screen::finish) then draws the last frame in full.
///
/// Every line of a frame ends with a newline, so the cursor ends up on the row below
/// it: a frame fits only in one row less than the terminal has. A frame as tall as the
/// terminal would scroll its first line, the station's name, off the top, where the
/// cursor can't move back to, and each redraw would leave a copy of it in the
/// scrollback. So a frame of `height` rows or more is cut to `height - 1`, the `…`
/// included, keeping the bottom row free for the cursor. Leaving out the last newline
/// would gain that row, but then anything that ends watching without
/// [`finish`](Screen::finish), such as `kill -9`, would leave the shell's prompt on
/// the board's last line.
///
/// A terminal that's resized may rewrap the lines already on it, as many do, so the
/// rows the last frame took are no longer known: if the size has changed since the
/// last frame, the next one clears the screen and starts at the top instead of moving
/// up, which would leave pieces of the old frame above the new one.
///
/// When the program is suspended (Ctrl-Z), [`suspend`](Screen::suspend) shows the
/// cursor for the shell, and when it continues, [`resume`](Screen::resume) draws the
/// frame again on a cleared screen.
///
/// [`ring`](Screen::ring) rings the terminal's bell after a frame. The bell takes no
/// room on the screen, and isn't part of the frame drawn again after a suspension, so
/// it rings only once.
///
/// Output that isn't a terminal, such as a file or a pipe, can't be redrawn: each frame
/// is written in full, after a blank line, and no control codes are written.
///
/// ```
/// use subway::render::{ColorMode, Text};
/// use subway::term::Screen;
///
/// let mut out = Vec::new();
/// let mut screen = Screen::new(&mut out, true);
/// let board = [Text::from("Bedford Av"), Text::from("↑ Manhattan")];
/// screen.frame(&board, ColorMode::Off, 80, Some(24))?;
/// screen.frame(&board, ColorMode::Off, 80, Some(24))?;
/// screen.finish()?;
/// assert_eq!(
///     String::from_utf8(out).unwrap(),
///     "\x1b[?25lBedford Av\n↑ Manhattan\n\x1b[2A\r\x1b[JBedford Av\n↑ Manhattan\n\x1b[?25h"
/// );
/// # Ok::<(), std::io::Error>(())
/// ```
#[derive(Debug)]
pub struct Screen<W> {
    /// Where the frames go.
    out: W,
    /// Whether each frame replaces the last, on a terminal.
    in_place: bool,
    /// Whether a frame has been written.
    started: bool,
    /// How many rows the frame on the screen takes.
    rows: usize,
    /// The frame on the screen in full, rendered, if it was cut to fit.
    cut: Option<String>,
    /// The frame on the screen as drawn, to draw it again after the program is
    /// suspended.
    shown: String,
    /// The terminal size the frame on the screen was drawn for, `(width, height)`.
    size: (usize, Option<usize>),
    /// Whether watching has ended.
    finished: bool,
}

impl<W: Write> Screen<W> {
    /// A screen writing to `out`, which is a terminal if `in_place`.
    pub fn new(out: W, in_place: bool) -> Self {
        Screen {
            out,
            in_place,
            started: false,
            rows: 0,
            cut: None,
            shown: String::new(),
            size: (0, None),
            finished: false,
        }
    }

    /// Writes the next frame: `lines` rendered in color mode `mode`, laid out for a
    /// terminal `width` columns wide and, if known, `height` rows high. Does nothing
    /// once watching has [finished](Screen::finish).
    ///
    /// # Errors
    ///
    /// Any error writing to the stream.
    pub fn frame(
        &mut self,
        lines: &[Text],
        mode: ColorMode,
        width: usize,
        height: Option<usize>,
    ) -> io::Result<()> {
        if self.finished {
            return Ok(());
        }
        let mut out = String::new();
        if self.in_place {
            out.push_str(&if !self.started {
                HIDE_CURSOR.to_owned()
            } else if self.size == (width, height) {
                self.back()
            } else {
                CLEAR_SCREEN.to_owned()
            });
            self.size = (width, height);
            self.shown = self.fit(lines, mode, width, height);
            out.push_str(&self.shown);
        } else {
            if self.started {
                out.push('\n');
            }
            out.push_str(&rendered(lines.iter(), mode));
        }
        self.started = true;
        self.out.write_all(out.as_bytes())?;
        self.out.flush()
    }

    /// Rings the terminal's bell ([`BELL`]), as watch mode does with a frame for
    /// `--bell`. Does nothing once watching has [finished](Screen::finish). It's rung
    /// whatever the output is: whether it's a terminal, where a bell means something,
    /// is for the caller to know.
    ///
    /// # Errors
    ///
    /// Any error writing to the stream.
    pub fn ring(&mut self) -> io::Result<()> {
        if self.finished {
            return Ok(());
        }
        self.out.write_all(BELL.as_bytes())?;
        self.out.flush()
    }

    /// Ends watching, leaving the terminal as it was, with the last frame on it in
    /// full: if it was cut to fit, it's drawn again whole, and the cursor is shown.
    /// Does nothing after the first call, or if nothing was drawn, or if the output
    /// isn't a terminal. Either way, later frames are ignored, so a frame can't be
    /// drawn after the last one between watching ending and the process exiting.
    ///
    /// # Errors
    ///
    /// Any error writing to the stream.
    pub fn finish(&mut self) -> io::Result<()> {
        if std::mem::replace(&mut self.finished, true) || !self.started || !self.in_place {
            return Ok(());
        }
        let mut out = String::new();
        if let Some(full) = self.cut.take() {
            out.push_str(&self.back());
            out.push_str(&full);
        }
        out.push_str(SHOW_CURSOR);
        self.out.write_all(out.as_bytes())?;
        self.out.flush()
    }

    /// Shows the cursor while the program is suspended (Ctrl-Z), so the shell that
    /// takes the terminal over has one. Does nothing if nothing was drawn, if the
    /// output isn't a terminal or if watching has finished.
    ///
    /// # Errors
    ///
    /// Any error writing to the stream.
    pub fn suspend(&mut self) -> io::Result<()> {
        if !self.started || !self.in_place || self.finished {
            return Ok(());
        }
        self.out.write_all(SHOW_CURSOR.as_bytes())?;
        self.out.flush()
    }

    /// Draws the frame on the screen again when the program continues after being
    /// suspended, hiding the cursor again. The shell has written to the terminal in
    /// the meantime, so moving up over the frame's rows would land in the wrong place:
    /// the screen is cleared and the frame drawn from the top. Does nothing if nothing
    /// was drawn, if the output isn't a terminal or if watching has finished.
    ///
    /// # Errors
    ///
    /// Any error writing to the stream.
    pub fn resume(&mut self) -> io::Result<()> {
        if !self.started || !self.in_place || self.finished {
            return Ok(());
        }
        let out = format!("{HIDE_CURSOR}{CLEAR_SCREEN}{}", self.shown);
        self.out.write_all(out.as_bytes())?;
        self.out.flush()
    }

    /// `lines` rendered for a terminal `width` columns wide and, if known, `height`
    /// rows high: cut to fit in `height - 1` rows, ending with a dim `…`, if they'd take
    /// more, leaving the bottom row for the cursor. Keeps how many rows they take, and
    /// if they were cut, the whole frame.
    fn fit(
        &mut self,
        lines: &[Text],
        mode: ColorMode,
        width: usize,
        height: Option<usize>,
    ) -> String {
        let rows: Vec<usize> = lines.iter().map(|line| rows(line, width)).collect();
        let total: usize = rows.iter().sum();
        // The cursor takes the row after the frame.
        let Some(height) = height.filter(|&height| total >= height) else {
            self.rows = total;
            self.cut = None;
            return rendered(lines.iter(), mode);
        };
        // Whole lines, with a row left for the `…` and one for the cursor. A terminal
        // of one or two rows gets just the `…`.
        let mut room = height.saturating_sub(2);
        let shown = rows
            .iter()
            .take_while(|&&r| {
                let fits = r <= room;
                room = room.saturating_sub(r);
                fits
            })
            .count();
        self.rows = rows[..shown].iter().sum::<usize>() + 1;
        self.cut = Some(rendered(lines.iter(), mode));
        let ellipsis = Text::styled("…", Style::new().dimmed());
        rendered(lines[..shown].iter().chain([&ellipsis]), mode)
    }

    /// The codes that move the cursor back to the start of the frame on the screen and
    /// clear everything from there down.
    fn back(&self) -> String {
        // `ESC [ 0 A` moves up a row in many terminals, so it's left out for no rows.
        let up = if self.rows > 0 {
            format!("\x1b[{}A", self.rows)
        } else {
            String::new()
        };
        format!("{up}\r\x1b[J")
    }
}

/// How many rows `line` takes on a terminal `width` columns wide: one, plus one for
/// each time it wraps.
fn rows(line: &Text, width: usize) -> usize {
    line.width().div_ceil(width.max(1)).max(1)
}

/// `lines` rendered in color mode `mode`, each ending in a newline.
fn rendered<'a>(lines: impl Iterator<Item = &'a Text>, mode: ColorMode) -> String {
    lines.map(|line| line.render(mode) + "\n").collect()
}

/// A model terminal for the tests, to check what [`Screen`] leaves on the screen.
#[cfg(test)]
#[path = "../tests/support/terminal.rs"]
mod terminal;

#[cfg(test)]
mod tests {
    use super::terminal::Terminal;
    use super::*;

    /// OUT-2: color only on a terminal, and never with `NO_COLOR` set to something.
    #[test]
    fn color_decision() {
        let set = |value| Some(OsStr::new(value));
        assert!(use_color(true, None));
        assert!(use_color(true, set("")));
        assert!(!use_color(true, set("1")));
        assert!(!use_color(true, set("0")));
        assert!(!use_color(true, set("false")));
        assert!(!use_color(false, None));
        assert!(!use_color(false, set("")));
        assert!(!use_color(false, set("1")));
    }

    /// OUT-2a: outside Windows consoles, 24-bit color only when `COLORTERM` says the
    /// terminal shows it, as Rich read it; otherwise the 256-color palette.
    #[test]
    fn color_depth_decision() {
        let set = |value| Some(OsStr::new(value));
        for value in ["truecolor", "24bit", "TrueColor", "24BIT", " truecolor\n"] {
            assert_eq!(
                color_depth(set(value), false),
                ColorMode::TrueColor,
                "{value:?}"
            );
        }
        for value in [
            "",
            "1",
            "yes",
            "256",
            "8bit",
            "true color",
            "truecolour",
            "rxvt-xpm",
        ] {
            assert_eq!(
                color_depth(set(value), false),
                ColorMode::Ansi256,
                "{value:?}"
            );
        }
        assert_eq!(color_depth(None, false), ColorMode::Ansi256);
    }

    /// OUT-2a: a Windows console that understands ANSI codes gets 24-bit color without
    /// `COLORTERM`, whatever `COLORTERM` says.
    #[test]
    fn color_depth_on_windows_consoles() {
        let set = |value| Some(OsStr::new(value));
        for colorterm in [None, set(""), set("256"), set("truecolor"), set("24bit")] {
            assert_eq!(
                color_depth(colorterm, true),
                ColorMode::TrueColor,
                "{colorterm:?}"
            );
        }
    }

    /// OUT-2, OUT-2a: `COLORTERM` sets the depth, but never turns colors on for a
    /// stream that gets none: one that isn't a terminal, or has `NO_COLOR` set.
    #[test]
    fn color_mode_decision() {
        let set = |value| Some(OsStr::new(value));
        let truecolor = set("truecolor");
        assert_eq!(
            color_mode(true, None, truecolor, false),
            ColorMode::TrueColor
        );
        assert_eq!(
            color_mode(true, set(""), set("24bit"), false),
            ColorMode::TrueColor
        );
        assert_eq!(color_mode(true, None, None, false), ColorMode::Ansi256);
        assert_eq!(color_mode(true, None, set(""), false), ColorMode::Ansi256);
        assert_eq!(color_mode(false, None, truecolor, false), ColorMode::Off);
        assert_eq!(color_mode(false, None, None, false), ColorMode::Off);
        assert_eq!(color_mode(true, set("1"), truecolor, false), ColorMode::Off);
        assert_eq!(color_mode(true, set("1"), None, false), ColorMode::Off);
    }

    /// OUT-2, OUT-2a: a Windows console that understands ANSI codes gets 24-bit color,
    /// but only if the stream gets colors at all: `NO_COLOR` still turns them off.
    #[test]
    fn color_mode_on_windows_consoles() {
        let set = |value| Some(OsStr::new(value));
        assert_eq!(color_mode(true, None, None, true), ColorMode::TrueColor);
        assert_eq!(color_mode(true, set(""), None, true), ColorMode::TrueColor);
        assert_eq!(color_mode(true, set("1"), None, true), ColorMode::Off);
        assert_eq!(color_mode(false, None, None, true), ColorMode::Off);
    }

    /// OUT-3: the stream's own terminal wins, then `COLUMNS`, then another stream's
    /// terminal, then 80.
    #[test]
    fn width_decision() {
        let set = |value| Some(OsStr::new(value));
        assert_eq!(width(Some(132), None, []), 132);
        assert_eq!(width(Some(132), set("60"), []), 132);
        assert_eq!(width(Some(132), set("60"), [Some(100), Some(90)]), 132);
        assert_eq!(width(None, set("60"), []), 60);
        assert_eq!(width(None, set("200"), []), 200);
        assert_eq!(width(None, set("60"), [Some(100), Some(90)]), 60);
        assert_eq!(width(None, None, []), DEFAULT_WIDTH);
        assert_eq!(width(None, None, [None, None]), DEFAULT_WIDTH);
        assert_eq!(DEFAULT_WIDTH, 80);
    }

    /// OUT-3: piped output takes the width of a terminal on another stream, the first
    /// one in the order given (stderr, then stdin).
    #[test]
    fn width_from_another_stream() {
        assert_eq!(width(None, None, [Some(100), Some(90)]), 100);
        assert_eq!(width(None, None, [None, Some(90)]), 90);
        assert_eq!(width(None, None, [Some(100), None]), 100);
        assert_eq!(width(None, None, [Some(90)]), 90);
        // A COLUMNS that isn't a positive whole number doesn't hide them.
        assert_eq!(width(None, Some(OsStr::new("0")), [None, Some(90)]), 90);
    }

    /// OUT-3: however wide the terminal or `COLUMNS` says it is, output is laid out
    /// for at most 1000 columns, so building a line never allocates without bound.
    #[test]
    fn width_is_clamped() {
        let set = |value| Some(OsStr::new(value));
        assert_eq!(MAX_WIDTH, 1000);
        assert_eq!(width(Some(u16::MAX), None, []), MAX_WIDTH);
        assert_eq!(width(None, set("1000000000000"), []), MAX_WIDTH);
        let too_big_to_count = "9".repeat(40);
        assert_eq!(width(None, set(&too_big_to_count), []), MAX_WIDTH);
        assert_eq!(width(None, set("1000"), []), 1000);
        assert_eq!(width(None, set("1001"), [Some(90)]), MAX_WIDTH);
        assert_eq!(width(None, None, [Some(1200)]), MAX_WIDTH);
        assert_eq!(width(None, set("1"), []), 1);
        assert_eq!(width(Some(1), None, []), 1);
    }

    /// OUT-3: widths that make no sense are ignored.
    #[test]
    fn width_ignores_nonsense() {
        let set = |value| Some(OsStr::new(value));
        assert_eq!(width(Some(0), set("60"), []), 60);
        assert_eq!(width(Some(0), None, []), 80);
        assert_eq!(width(Some(0), None, [Some(0), Some(90)]), 90);
        assert_eq!(width(None, None, [Some(0), Some(0)]), 80);
        for columns in ["", "0", "-5", "wide", "60.5", " 60", "60 ", "+"] {
            assert_eq!(width(None, set(columns), []), 80, "{columns:?}");
        }
    }

    /// BRD-11: boards are redrawn in place only on a terminal, and on Windows only on
    /// a console that understands ANSI codes; the legacy console gets them one after
    /// the other.
    #[test]
    fn in_place_decision() {
        for windows_ansi in [false, true] {
            assert!(redraws_in_place(true, false, windows_ansi));
            assert!(!redraws_in_place(false, false, windows_ansi));
            assert!(!redraws_in_place(false, true, windows_ansi));
        }
        assert!(redraws_in_place(true, true, true));
        assert!(!redraws_in_place(true, true, false));
    }

    /// The board of [`Screen`]'s tests, `count` lines.
    fn board(count: usize) -> Vec<Text> {
        (1..=count)
            .map(|n| Text::from(format!("line {n}")))
            .collect()
    }

    /// What `frames` wrote to a screen, one after the other, each as `(lines, width,
    /// height)`, then ending; in place or not.
    fn written(in_place: bool, frames: &[(&[Text], usize, Option<usize>)]) -> String {
        let mut out = Vec::new();
        let mut screen = Screen::new(&mut out, in_place);
        for &(lines, width, height) in frames {
            screen.frame(lines, ColorMode::Off, width, height).unwrap();
        }
        screen.finish().unwrap();
        String::from_utf8(out).unwrap()
    }

    /// BRD-11: on a terminal, the cursor is hidden for the first frame, each later frame
    /// moves back up as many rows as the one before took and clears below, and the
    /// cursor is shown at the end.
    #[test]
    fn frames_in_place() {
        let (three, one) = (board(3), board(1));
        assert_eq!(
            written(
                true,
                &[
                    (&three, 80, Some(24)),
                    (&one, 80, Some(24)),
                    (&three, 80, Some(24))
                ]
            ),
            "\x1b[?25lline 1\nline 2\nline 3\n\
             \x1b[3A\r\x1b[Jline 1\n\
             \x1b[1A\r\x1b[Jline 1\nline 2\nline 3\n\
             \x1b[?25h"
        );
    }

    /// BRD-11: a line wider than the terminal takes a row for each time it wraps, and
    /// an empty line takes one.
    #[test]
    fn rows_of_wide_lines() {
        let lines = [
            Text::from("x".repeat(25)),
            Text::new(),
            Text::from("x".repeat(10)),
        ];
        let out = written(true, &[(&lines, 10, None), (&lines, 10, None)]);
        assert!(out.contains("\x1b[5A\r\x1b[J"), "{out:?}");
        assert_eq!(rows(&Text::from("x".repeat(10)), 10), 1);
        assert_eq!(rows(&Text::from("x".repeat(11)), 10), 2);
        assert_eq!(rows(&Text::new(), 10), 1);
    }

    /// BRD-11: a frame too tall for the terminal is cut to one row less than it has,
    /// ending with `…`, so it can be moved back over and the cursor keeps the bottom
    /// row; when watching ends, it's drawn again in full.
    #[test]
    fn frames_cut_to_fit() {
        let five = board(5);
        assert_eq!(
            written(true, &[(&five, 80, Some(4)), (&five, 80, Some(4))]),
            "\x1b[?25lline 1\nline 2\n…\n\
             \x1b[3A\r\x1b[Jline 1\nline 2\n…\n\
             \x1b[3A\r\x1b[Jline 1\nline 2\nline 3\nline 4\nline 5\n\
             \x1b[?25h"
        );
        assert_eq!(
            written(true, &[(&five, 80, Some(3))]),
            "\x1b[?25lline 1\n…\n\
             \x1b[2A\r\x1b[Jline 1\nline 2\nline 3\nline 4\nline 5\n\
             \x1b[?25h"
        );
        // A frame exactly as tall as the terminal doesn't fit: the cursor needs a row.
        assert_eq!(
            written(true, &[(&five, 80, Some(5))]),
            "\x1b[?25lline 1\nline 2\nline 3\n…\n\
             \x1b[4A\r\x1b[Jline 1\nline 2\nline 3\nline 4\nline 5\n\
             \x1b[?25h"
        );
        // A frame with a row to spare isn't cut, or drawn again.
        assert_eq!(
            written(true, &[(&five, 80, Some(6))]),
            "\x1b[?25lline 1\nline 2\nline 3\nline 4\nline 5\n\x1b[?25h"
        );
        // Lines that wrap count as the rows they take.
        let x = "x".repeat(15);
        let wide = [Text::from(x.as_str()), Text::from("y"), Text::from("z")];
        assert_eq!(
            written(true, &[(&wide, 10, Some(4))]),
            format!("\x1b[?25l{x}\n…\n\x1b[3A\r\x1b[J{x}\ny\nz\n\x1b[?25h")
        );
    }

    /// BRD-11: on a terminal 8 rows high, a frame of 7 lines, 8 lines or 11 keeps its
    /// first line on the screen, redraw after redraw, and nothing ever scrolls into
    /// the scrollback.
    #[test]
    fn first_line_stays_on_screen() {
        let height = 8;
        for count in [height - 1, height, height + 3] {
            let lines = board(count);
            let mut terminal = Terminal::new(80, height);
            let mut screen = Screen::new(Vec::new(), true);
            for _ in 0..3 {
                screen
                    .frame(&lines, ColorMode::TrueColor, 80, Some(height))
                    .unwrap();
                terminal.write(&String::from_utf8(std::mem::take(&mut screen.out)).unwrap());
                assert_eq!(terminal.row(0), "line 1", "{count} lines");
                assert_eq!(terminal.scrollback, [""; 0], "{count} lines");
            }
            let last = if count < height {
                format!("line {count}")
            } else {
                "…".to_owned()
            };
            assert_eq!(terminal.row(height - 2), last, "{count} lines");
            assert_eq!(terminal.row(height - 1), "", "{count} lines");
        }
    }

    /// BRD-11: when the output isn't a terminal, frames follow each other after a
    /// blank line, with no control codes, and ending writes nothing.
    #[test]
    fn plain_frames() {
        let (two, one) = (board(2), board(1));
        assert_eq!(
            written(
                false,
                &[(&two, 80, Some(1)), (&one, 80, None), (&one, 80, None)]
            ),
            "line 1\nline 2\n\nline 1\n\nline 1\n"
        );
    }

    /// BRD-11: ending twice, or before any frame, restores nothing more.
    #[test]
    fn finishing() {
        assert_eq!(written(true, &[]), "");
        let mut out = Vec::new();
        let mut screen = Screen::new(&mut out, true);
        screen.frame(&board(1), ColorMode::Off, 80, None).unwrap();
        screen.finish().unwrap();
        screen.finish().unwrap();
        assert_eq!(out, b"\x1b[?25lline 1\n\x1b[?25h");
    }

    /// BRD-11: after the terminal is resized, the next frame clears the screen and
    /// starts at the top, rather than moving up the rows the last frame took at the
    /// old size; the one after that moves up again.
    #[test]
    fn frames_after_a_resize() {
        let (two, three) = (board(2), board(3));
        assert_eq!(
            written(
                true,
                &[
                    (&two, 80, Some(24)),
                    (&three, 60, Some(24)),
                    (&two, 60, Some(24)),
                    (&two, 60, Some(30)),
                    (&two, 60, None),
                    (&two, 60, None),
                ]
            ),
            "\x1b[?25lline 1\nline 2\n\
             \x1b[H\x1b[2Jline 1\nline 2\nline 3\n\
             \x1b[3A\r\x1b[Jline 1\nline 2\n\
             \x1b[H\x1b[2Jline 1\nline 2\n\
             \x1b[H\x1b[2Jline 1\nline 2\n\
             \x1b[2A\r\x1b[Jline 1\nline 2\n\
             \x1b[?25h"
        );
    }

    /// BRD-11: while the program is suspended, the cursor is shown; when it continues,
    /// the screen is cleared and the frame on it drawn again, as cut to fit, with the
    /// cursor hidden. The next frame moves up over it as usual.
    #[test]
    fn suspending() {
        let five = board(5);
        let mut screen = Screen::new(Vec::new(), true);
        screen.frame(&five, ColorMode::Off, 80, Some(4)).unwrap();
        screen.out.clear();
        screen.suspend().unwrap();
        assert_eq!(screen.out, b"\x1b[?25h");
        screen.out.clear();
        screen.resume().unwrap();
        let resumed = String::from_utf8(std::mem::take(&mut screen.out)).unwrap();
        assert_eq!(resumed, "\x1b[?25l\x1b[H\x1b[2Jline 1\nline 2\n…\n");
        screen.frame(&five, ColorMode::Off, 80, Some(4)).unwrap();
        assert!(screen.out.starts_with(b"\x1b[3A\r\x1b[J"));
        // On a model terminal, the frame is back at the top, whatever the shell wrote.
        let mut terminal = Terminal::new(80, 4);
        terminal.write("line 1\nline 2\n…\n^Z\n[1]+ Stopped\n$ fg\nsubway\n");
        terminal.write(&resumed);
        assert_eq!(terminal.row(0), "line 1");
        assert_eq!(terminal.row(2), "…");
        assert_eq!(terminal.row(3), "");
    }

    /// BRD-11: before the first frame, on output that isn't a terminal, or once
    /// watching has ended, suspending and continuing write nothing.
    #[test]
    fn suspending_without_a_frame_on_a_terminal() {
        let mut screen = Screen::new(Vec::new(), true);
        screen.suspend().unwrap();
        screen.resume().unwrap();
        assert_eq!(screen.out, b"");
        let mut plain = Screen::new(Vec::new(), false);
        plain.frame(&board(1), ColorMode::Off, 80, None).unwrap();
        plain.out.clear();
        plain.suspend().unwrap();
        plain.resume().unwrap();
        assert_eq!(plain.out, b"");
        screen.frame(&board(1), ColorMode::Off, 80, None).unwrap();
        screen.finish().unwrap();
        screen.out.clear();
        screen.suspend().unwrap();
        screen.resume().unwrap();
        assert_eq!(screen.out, b"");
    }

    /// BRD-11: once watching has ended, a frame drawn late, such as by the main loop
    /// racing the Ctrl-C handler, writes nothing, on a terminal or not.
    #[test]
    fn no_frames_after_finishing() {
        for in_place in [true, false] {
            let mut screen = Screen::new(Vec::new(), in_place);
            screen.frame(&board(2), ColorMode::Off, 80, None).unwrap();
            screen.finish().unwrap();
            let before = screen.out.clone();
            screen.frame(&board(3), ColorMode::Off, 80, None).unwrap();
            screen.finish().unwrap();
            assert_eq!(screen.out, before, "in place: {in_place}");
        }
        // Even if watching ended before the first frame.
        let mut screen = Screen::new(Vec::new(), true);
        screen.finish().unwrap();
        screen.frame(&board(1), ColorMode::Off, 80, None).unwrap();
        assert_eq!(screen.out, b"");
    }

    /// The bell rings after the frame, taking no row: the next frame moves up as many
    /// rows as without it, and the frame drawn again after a suspension doesn't ring
    /// it again. Once watching has ended, it doesn't ring.
    #[test]
    fn bell_after_a_frame() {
        let mut screen = Screen::new(Vec::new(), true);
        screen.frame(&board(2), ColorMode::Off, 80, None).unwrap();
        screen.ring().unwrap();
        screen.frame(&board(2), ColorMode::Off, 80, None).unwrap();
        screen.resume().unwrap();
        assert_eq!(
            String::from_utf8(screen.out.clone()).unwrap(),
            "\x1b[?25lline 1\nline 2\n\x07\x1b[2A\r\x1b[Jline 1\nline 2\n\
             \x1b[?25l\x1b[H\x1b[2Jline 1\nline 2\n"
        );
        screen.finish().unwrap();
        let before = screen.out.clone();
        screen.ring().unwrap();
        assert_eq!(screen.out, before);

        let mut plain = Screen::new(Vec::new(), false);
        plain.frame(&board(1), ColorMode::Off, 80, None).unwrap();
        plain.ring().unwrap();
        assert_eq!(plain.out, b"line 1\n\x07");
    }

    /// BRD-11, OUT-2: frames keep their colors in a color mode, and the dim `…` of a
    /// cut frame follows it.
    #[test]
    fn frames_in_color() {
        let mut out = Vec::new();
        let mut screen = Screen::new(&mut out, true);
        let lines = [
            Text::styled("now", Style::new().dimmed()),
            Text::from("x"),
            Text::from("y"),
        ];
        screen
            .frame(&lines, ColorMode::TrueColor, 80, Some(3))
            .unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "\x1b[?25l\x1b[2mnow\x1b[0m\n\x1b[2m…\x1b[0m\n"
        );
    }

    /// The real stream gives some usable width, whatever it's connected to.
    #[test]
    fn stream_width() {
        assert!(Stream::Stdout.width() > 0);
        assert!(Stream::Stderr.width() > 0);
    }

    /// OUT-2: with color off, styled text reaches the stream plain; with it on, the
    /// codes are kept (outside Windows consoles, which may translate them).
    #[test]
    fn streams_follow_the_decision() {
        use std::io::Write as _;

        let text = crate::render::Text::styled("⚠", anstyle::Style::new().bold());
        let mut plain = AutoStream::new(Vec::new(), choice(ColorMode::Off));
        write!(plain, "{}", text.render(ColorMode::TrueColor)).unwrap();
        assert_eq!(plain.into_inner(), "⚠".as_bytes());
        let mut colored = AutoStream::new(Vec::new(), choice(ColorMode::TrueColor));
        write!(colored, "{}", text.render(ColorMode::TrueColor)).unwrap();
        assert_eq!(colored.into_inner(), "\u{1b}[1m⚠\u{1b}[0m".as_bytes());
    }
}
