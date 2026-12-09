//! The terminal: whether output gets colors (OUT-2), how many (OUT-2a), and how wide
//! it is (OUT-3).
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
/// ```
/// use std::ffi::OsStr;
/// use subway::term::width;
///
/// let columns = Some(OsStr::new("100"));
/// assert_eq!(width(Some(120), columns, [Some(132)]), 120);
/// assert_eq!(width(None, columns, [Some(132)]), 100);
/// assert_eq!(width(None, None, [None, Some(132)]), 132);
/// assert_eq!(width(None, None, [None, None]), 80);
/// ```
#[must_use]
pub fn width(
    own: Option<u16>,
    columns: Option<&OsStr>,
    others: impl IntoIterator<Item = Option<u16>>,
) -> usize {
    let terminal = |width: Option<u16>| width.map(usize::from).filter(|&width| width > 0);
    let columns = || {
        columns?
            .to_str()?
            .parse::<usize>()
            .ok()
            .filter(|&width| width > 0)
    };
    terminal(own)
        .or_else(columns)
        .or_else(|| others.into_iter().find_map(terminal))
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

/// How many colors a stream that gets colors can show (OUT-2a): 24-bit color if the
/// `COLORTERM` environment variable is `truecolor` or `24bit`, or if the stream is a
/// Windows console that understands ANSI codes; otherwise the standard 256-color
/// palette.
///
/// `colorterm` is the variable's value, if it's set. As in Rich, which the Python
/// version used, surrounding whitespace and case don't matter. Terminals that show
/// 24-bit color set `COLORTERM` to say so; older macOS Terminal.app versions, which
/// don't set it, show 24-bit colors wrongly.
///
/// `windows_ansi` is whether the stream is a Windows console that understands ANSI
/// codes, such as Windows Terminal or a recent conhost. Those show 24-bit color, and
/// Rich gave it to them, but Windows Terminal doesn't set `COLORTERM`. It's always
/// false on other systems; the rule is the same everywhere, so it's tested everywhere.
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
    /// stream that OUT-2 keeps plain.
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
    /// but only if OUT-2 gives the stream colors at all.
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
