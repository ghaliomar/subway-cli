//! The terminal: whether output gets colors (OUT-2).
//!
//! Results go to stdout and errors and notes to stderr, and either can be redirected
//! on its own, so each stream gets its own decision: `subway | less` should print a
//! plain board but can still show errors in color.
//!
//! The decision is a pure function of its inputs ([`use_color`]), so it's tested
//! without a terminal or changes to the environment; [`Stream::color`] feeds it the
//! real ones.

use std::ffi::OsStr;
use std::io::IsTerminal as _;

use anstream::{AutoStream, ColorChoice};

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

    /// Whether to write colors to the stream, judging by the real terminal and
    /// environment ([`use_color`]).
    #[must_use]
    pub fn color(self) -> bool {
        use_color(self.is_terminal(), std::env::var_os("NO_COLOR").as_deref())
    }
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

/// Standard output, for writing [rendered](crate::render::Text::render) text with
/// colors if `color` is true, or without.
///
/// Text rendered without color passes through unchanged. With color, Windows
/// consoles are switched to understanding ANSI codes; a console too old for that gets
/// the nearest colors it has instead.
#[must_use]
pub fn stdout(color: bool) -> AutoStream<std::io::Stdout> {
    AutoStream::new(std::io::stdout(), choice(color))
}

/// Standard error, for writing [rendered](crate::render::Text::render) text with
/// colors if `color` is true, or without. See [`stdout`].
#[must_use]
pub fn stderr(color: bool) -> AutoStream<std::io::Stderr> {
    AutoStream::new(std::io::stderr(), choice(color))
}

/// The `anstream` setting for a color decision already made: [`use_color`] has
/// already looked at the terminal, so `anstream` shouldn't look again, but it still
/// adapts to Windows consoles.
fn choice(color: bool) -> ColorChoice {
    if color {
        ColorChoice::Always
    } else {
        ColorChoice::Never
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

    /// OUT-2: with color off, styled text reaches the stream plain; with it on, the
    /// codes are kept (outside Windows consoles, which may translate them).
    #[test]
    fn streams_follow_the_decision() {
        use std::io::Write as _;

        let text = crate::render::Text::styled("⚠", anstyle::Style::new().bold());
        let mut plain = AutoStream::new(Vec::new(), choice(false));
        write!(plain, "{}", text.render(true)).unwrap();
        assert_eq!(plain.into_inner(), "⚠".as_bytes());
        let mut colored = AutoStream::new(Vec::new(), choice(true));
        write!(colored, "{}", text.render(true)).unwrap();
        assert_eq!(colored.into_inner(), "\u{1b}[1m⚠\u{1b}[0m".as_bytes());
    }
}
