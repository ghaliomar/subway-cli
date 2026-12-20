//! Where commands write: results to stdout, errors and notes to stderr (OUT-1).
//!
//! Each stream is a [`Sink`] that knows its own [color mode](ColorMode) and width,
//! decided separately for stdout and stderr by [`term`] (OUT-2, OUT-3), so `subway
//! search bedford | less` gets a plain table and can still show errors in color.
//! Commands write [`Text`] lines, which the sink renders in its mode.
//!
//! Tests give a sink a `Vec<u8>` instead of a real stream.

use std::io::{self, Write};

use crate::render::{ColorMode, Style, Text, wrap};
use crate::term::{self, Stream};

/// One output stream, with how it shows colors and how wide it is.
pub struct Sink<'a> {
    /// Where the bytes go: normally [`term::stdout`] or [`term::stderr`], which also
    /// strip colors when the mode is [`Off`](ColorMode::Off).
    writer: Box<dyn Write + 'a>,
    /// How to render colors for this stream.
    mode: ColorMode,
    /// How many columns to lay text out for.
    width: usize,
    /// The process's stream that `writer` writes to, if it's one.
    stream: Option<Stream>,
}

impl<'a> Sink<'a> {
    /// A sink writing to `writer`, rendering in `mode` and wrapping messages to `width`
    /// columns.
    pub fn new(writer: impl Write + 'a, mode: ColorMode, width: usize) -> Self {
        Sink {
            writer: Box::new(writer),
            mode,
            width,
            stream: None,
        }
    }

    /// The process's stream this sink writes to, or `None` if it writes elsewhere,
    /// such as to a buffer in a test. Watch mode asks it whether it's a terminal it
    /// can redraw, and for the terminal's size before each frame, since it may have
    /// been resized.
    #[must_use]
    pub fn stream(&self) -> Option<Stream> {
        self.stream
    }

    /// How this stream shows colors: pass it to anything that renders text itself.
    #[must_use]
    pub fn mode(&self) -> ColorMode {
        self.mode
    }

    /// How many columns this stream's output is laid out for (OUT-3).
    #[must_use]
    pub fn width(&self) -> usize {
        self.width
    }

    /// Writes `text` as one line, in the sink's color mode.
    ///
    /// # Errors
    ///
    /// Any error writing to the stream.
    pub fn line(&mut self, text: &Text) -> io::Result<()> {
        writeln!(self.writer, "{}", text.render(self.mode))
    }

    /// Writes `text` wrapped to the sink's width, breaking lines between words: for
    /// messages, which can be longer than the terminal is wide.
    ///
    /// # Errors
    ///
    /// Any error writing to the stream.
    pub fn wrapped(&mut self, text: &Text) -> io::Result<()> {
        for line in wrap(text, self.width, None) {
            self.line(&line)?;
        }
        Ok(())
    }
}

/// Raw bytes, for text that is already rendered, such as a completion script or
/// `clap`'s help. ANSI codes in it are stripped if the sink's mode is
/// [`Off`](ColorMode::Off) and its writer is from [`term`].
impl Write for Sink<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.writer.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

/// The color of the "Note:" before a [note], and of warnings.
pub(super) const YELLOW: anstyle::Color = anstyle::Color::Ansi(anstyle::AnsiColor::Yellow);

/// A note for stderr: `message` after a yellow "Note:". A note is about something
/// that's wrong, or looks wrong, but doesn't stop the command, which goes on as the
/// note says.
pub(super) fn note(message: &str) -> Text {
    let mut note = Text::styled("Note:", Style::new().fg_color(Some(YELLOW)));
    note.push(format!(" {message}"), Style::new());
    note
}

/// The text of a [note], plain and without its "Note:", for output that repeats the
/// notes written to stderr, such as JSON.
pub(super) fn note_message(note: &Text) -> String {
    let text = note.plain();
    match text.strip_prefix("Note: ") {
        Some(message) => message.to_owned(),
        None => text,
    }
}

/// `word` as a shell would take it as one argument, for a command in a message that's
/// meant to be copied, such as one with a favorite's name: as it is if it's made only
/// of letters, digits and `-_.,+@%/:=`, which no shell treats specially, and otherwise
/// in single quotes, each single quote in it written `'\''`, so a name with a space,
/// a `;` or a `$` is copied as the one word it is.
pub(super) fn shell_word(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.,+@%/:=".contains(c));
    if plain {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// Both output streams.
pub struct Output<'a> {
    /// Standard output, for results (OUT-1).
    pub stdout: Sink<'a>,
    /// Standard error, for errors and notes (OUT-1).
    pub stderr: Sink<'a>,
}

impl Output<'static> {
    /// The process's real stdout and stderr, each with the color mode and width
    /// [`term`] decides for it.
    #[must_use]
    pub fn terminal() -> Self {
        let sink = |stream: Stream| {
            let mode = stream.color();
            let writer: Box<dyn Write> = match stream {
                Stream::Stdout => Box::new(term::stdout(mode)),
                Stream::Stderr => Box::new(term::stderr(mode)),
            };
            Sink {
                stream: Some(stream),
                ..Sink::new(writer, mode, stream.width())
            }
        };
        Output {
            stdout: sink(Stream::Stdout),
            stderr: sink(Stream::Stderr),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OUT-2: a sink renders text in its own color mode.
    #[test]
    fn lines_follow_the_mode() {
        let text = Text::styled("Saved", Style::new().bold());
        let mut plain = Vec::new();
        Sink::new(&mut plain, ColorMode::Off, 80)
            .line(&text)
            .unwrap();
        assert_eq!(plain, b"Saved\n");
        let mut colored = Vec::new();
        Sink::new(&mut colored, ColorMode::TrueColor, 80)
            .line(&text)
            .unwrap();
        assert_eq!(colored, b"\x1b[1mSaved\x1b[0m\n");
    }

    /// A note's message is its plain text after "Note:".
    #[test]
    fn note_messages() {
        let text = note("Skipping favorites.");
        assert_eq!(text.plain(), "Note: Skipping favorites.");
        assert_eq!(note_message(&text), "Skipping favorites.");
        assert_eq!(note_message(&Text::from("Other text")), "Other text");
    }

    /// A word for a command is quoted for the shell where it isn't a plain word, so it
    /// can be pasted as it is.
    #[test]
    fn shell_words() {
        assert_eq!(shell_word("home"), "home");
        assert_eq!(shell_word("work-2"), "work-2");
        assert_eq!(shell_word("my home"), "'my home'");
        assert_eq!(shell_word("a;b"), "'a;b'");
        assert_eq!(shell_word("$home"), "'$home'");
        assert_eq!(shell_word("bob's"), "'bob'\\''s'");
        assert_eq!(shell_word("café"), "'café'");
        assert_eq!(shell_word(""), "''");
    }

    /// OUT-3: messages wrap to the sink's width, between words.
    #[test]
    fn messages_wrap_to_the_width() {
        let mut out = Vec::new();
        let text = Text::from("No station matches xyzzy. Try a stop ID.");
        Sink::new(&mut out, ColorMode::Off, 20)
            .wrapped(&text)
            .unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "No station matches\nxyzzy. Try a stop\nID.\n"
        );
    }
}
