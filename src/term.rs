//! The terminal: whether output gets colors (OUT-2), and how wide it is (OUT-3).
//!
//! Results go to stdout and errors and notes to stderr, and either can be redirected
//! on its own, so each stream gets its own decision: `subway | less` should print a
//! plain board but can still show errors in color.
//!
//! The board is laid out for the terminal's width. Output that isn't going to a
//! terminal, such as a pipe into another program, is laid out for `COLUMNS` columns
//! if that environment variable is set, and otherwise for 80.
//!
//! Each decision is a pure function of its inputs ([`use_color`], [`width`]), so it's
//! tested without a terminal or changes to the environment; [`Stream::color`] and
//! [`Stream::width`] feed them the real ones. Both are cheap enough to ask again
//! before each redraw, so a resized terminal gets a board that fits.

use std::ffi::OsStr;
use std::io::IsTerminal as _;

use anstream::{AutoStream, ColorChoice};

use crate::render::ColorMode;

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
    /// environment ([`use_color`]): pass it to [`Text::render`](crate::render::Text::render)
    /// and to [`stdout`] or [`stderr`].
    #[must_use]
    pub fn color(self) -> ColorMode {
        if use_color(self.is_terminal(), std::env::var_os("NO_COLOR").as_deref()) {
            ColorMode::TrueColor
        } else {
            ColorMode::Off
        }
    }

    /// How many columns to lay output on the stream out for, judging by the real
    /// terminal and environment ([`width`]).
    #[must_use]
    pub fn width(self) -> usize {
        width(
            self.terminal_width(),
            std::env::var_os("COLUMNS").as_deref(),
        )
    }

    /// The terminal's width in columns, if the stream is a terminal that says.
    fn terminal_width(self) -> Option<u16> {
        let size = match self {
            Stream::Stdout => terminal_size::terminal_size_of(std::io::stdout()),
            Stream::Stderr => terminal_size::terminal_size_of(std::io::stderr()),
        };
        size.map(|(terminal_size::Width(columns), _)| columns)
    }
}

/// The width to use when neither the terminal nor `COLUMNS` gives one.
pub const DEFAULT_WIDTH: usize = 80;

/// How many columns to lay output out for (OUT-3): the terminal's width, else the
/// `COLUMNS` environment variable, else [`DEFAULT_WIDTH`].
///
/// `terminal_width` is the stream's terminal width, if it's a terminal; `columns` is
/// `COLUMNS`, if it's set. A width of 0, or a `COLUMNS` that isn't a whole number,
/// is ignored.
///
/// ```
/// use std::ffi::OsStr;
/// use subway::term::width;
///
/// assert_eq!(width(Some(120), Some(OsStr::new("100"))), 120);
/// assert_eq!(width(None, Some(OsStr::new("100"))), 100);
/// assert_eq!(width(None, None), 80);
/// ```
#[must_use]
pub fn width(terminal_width: Option<u16>, columns: Option<&OsStr>) -> usize {
    let columns = || columns?.to_str()?.parse::<usize>().ok();
    terminal_width
        .map(usize::from)
        .filter(|&width| width > 0)
        .or_else(|| columns().filter(|&width| width > 0))
        .unwrap_or(DEFAULT_WIDTH)
}

/// Whether to use colors on a stream (OUT-2): only if it's a terminal and the
/// `NO_COLOR` environment variable isn't set to anything but an empty string.
///
/// `no_color` is the variable's value, if it's set. An empty value counts as unset, as
/// the [`NO_COLOR` convention](https://no-color.org/) says and as the Python version
/// did.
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

/// The `anstream` setting for a color decision already made: [`use_color`] has
/// already looked at the terminal, so `anstream` shouldn't look again, but it still
/// adapts to Windows consoles.
fn choice(mode: ColorMode) -> ColorChoice {
    match mode {
        ColorMode::Off => ColorChoice::Never,
        ColorMode::Ansi256 | ColorMode::TrueColor => ColorChoice::Always,
    }
}

#[cfg(test)]
mod tests {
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

    /// OUT-3: the terminal's width wins, then `COLUMNS`, then 80.
    #[test]
    fn width_decision() {
        let set = |value| Some(OsStr::new(value));
        assert_eq!(width(Some(132), None), 132);
        assert_eq!(width(Some(132), set("60")), 132);
        assert_eq!(width(None, set("60")), 60);
        assert_eq!(width(None, set("200")), 200);
        assert_eq!(width(None, None), DEFAULT_WIDTH);
        assert_eq!(DEFAULT_WIDTH, 80);
    }

    /// OUT-3: widths that make no sense are ignored.
    #[test]
    fn width_ignores_nonsense() {
        let set = |value| Some(OsStr::new(value));
        assert_eq!(width(Some(0), set("60")), 60);
        assert_eq!(width(Some(0), None), 80);
        for columns in ["", "0", "-5", "wide", "60.5", " 60", "60 ", "+"] {
            assert_eq!(width(None, set(columns)), 80, "{columns:?}");
        }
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
