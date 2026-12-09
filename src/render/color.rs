//! How a stream shows colors: not at all, or in full 24-bit color.
//!
//! [`term`](crate::term) decides the mode for each stream (OUT-2), and
//! [`Text::render`](super::Text::render) writes the text accordingly.

/// How to write colors to a stream: the decision [`Text::render`](super::Text::render)
/// and the [`term`](crate::term) streams need.
///
/// Ask [`Stream::color`](crate::term::Stream::color) for the mode of a real stream.
///
/// ```
/// use subway::render::{ColorMode, Style, Text};
///
/// let text = Text::styled("⚠", Style::new().bold());
/// assert_eq!(text.render(ColorMode::TrueColor), "\u{1b}[1m⚠\u{1b}[0m");
/// assert_eq!(text.render(ColorMode::Off), "⚠");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    /// No colors or other styling: plain text, for a file, a pipe, or `NO_COLOR`.
    Off,
    /// Styles with colors written as they are, in 24-bit color.
    TrueColor,
}
