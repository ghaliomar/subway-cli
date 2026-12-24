//! Where commands write: results to stdout, errors and notes to stderr (OUT-1).
//!
//! Each stream is a [`Sink`] that knows its own [color mode](ColorMode) and width,
//! decided separately for stdout and stderr by [`term`] (OUT-2, OUT-3), so `subway
//! search bedford | less` gets a plain table and can still show errors in color.
//! Commands write [`Text`] lines, which the sink renders in its mode.
//!
//! Tests give a sink a `Vec<u8>` instead of a real stream.

use std::io::{self, Write};

use crate::alerts::is_line_break;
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
/// note says. It's one line, before wrapping: a line break in `message`, as in the name of
/// a favorite written by hand, is shown as a space, so that no name can pass for another
/// note.
pub(super) fn note(message: &str) -> Text {
    let mut note = Text::styled("Note:", Style::new().fg_color(Some(YELLOW)));
    let message = message.replace(is_line_break, " ");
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
/// meant to be copied, such as one with a favorite's name, so a name with a space, a
/// `;` or a `$` is copied as the one word it is.
///
/// A word that starts with a letter, a digit or `-`, and has only letters, digits and
/// `-_.,+@%/:=`, which no shell treats specially there, is as it is. Any other is
/// quoted the same way for POSIX shells, such as bash and zsh, and for fish: in single
/// quotes, but for each single quote, written `"'"`, and each backslash, written
/// `"\\"`, both in double quotes. Inside single quotes fish reads `\'` and `\\` as escapes where POSIX shells
/// don't, so a backslash there could end the quotes in fish and run the rest; outside
/// them, in double quotes, both kinds read `"\\"` as one backslash and `"'"` as a
/// quote. A leading `=` is quoted too, as zsh expands `=ls`. A leading `-` isn't, as
/// quoting can't keep a program from reading `-w` as an option: [`name_argument`] and
/// [`word_arguments`] put `--` before it.
pub(super) fn shell_word(word: &str) -> String {
    let plain = word
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric() || first == '-')
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.,+@%/:=".contains(c));
    if plain {
        return word.to_owned();
    }
    let mut quoted = String::new();
    let mut run = String::new();
    let flush = |run: &mut String, quoted: &mut String| {
        if !run.is_empty() {
            quoted.push('\'');
            quoted.push_str(run);
            quoted.push('\'');
            run.clear();
        }
    };
    for c in word.chars() {
        match c {
            '\'' => {
                flush(&mut run, &mut quoted);
                quoted.push_str("\"'\"");
            }
            '\\' => {
                flush(&mut run, &mut quoted);
                quoted.push_str("\"\\\\\"");
            }
            c => run.push(c),
        }
    }
    flush(&mut run, &mut quoted);
    if quoted.is_empty() {
        quoted.push_str("''");
    }
    quoted
}

/// `words`, typed as a station's name, as a command line should give them: each word
/// as [`shell_word`] gives it, joined by spaces. `subway` joins the words it's given
/// with single spaces, so `w 4 st '&' wash sq` means what `w 4 st & wash sq` was
/// meant to, while words that need no quotes, as in `union sq`, stay as typed.
pub(super) fn shell_words(words: &str) -> String {
    words
        .split_whitespace()
        .map(shell_word)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The favorite's `name` as an argument of a suggested command
/// ([`with_options`](crate::cli::with_options)): as [`shell_word`] gives it, after `--`
/// if it starts with `-`, as one written by hand can, which would be read as an option.
pub(super) fn name_argument(name: &str) -> String {
    after_dashes(shell_word(name), name.starts_with('-'))
}

/// `words`, typed as a station's name, as the arguments of a suggested command
/// ([`with_options`](crate::cli::with_options)): as [`shell_words`] gives them, after
/// `--` if one of them starts with `-`, which would be read as an option.
pub(super) fn word_arguments(words: &str) -> String {
    let dashed = words.split_whitespace().any(|word| word.starts_with('-'));
    after_dashes(shell_words(words), dashed)
}

/// `arguments`, after `--` if one of them is `dashed`, starting with `-`.
fn after_dashes(arguments: String, dashed: bool) -> String {
    if dashed {
        format!("-- {arguments}")
    } else {
        arguments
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

    /// A note is one line, whatever is in the names it shows: any line break is shown as a
    /// space.
    #[test]
    fn notes_have_no_line_breaks() {
        for line_break in ["\n", "\r", "\u{b}", "\u{85}", "\u{2028}", "\u{2029}"] {
            let text = note(&format!("Favorite \"a{line_break}Note: b\"."));
            assert_eq!(
                text.plain(),
                "Note: Favorite \"a Note: b\".",
                "{line_break:?}"
            );
        }
    }

    /// Words a command could need quoted, for the shells: a backslash, alone, at the
    /// end, before a quote and doubled, quotes, `$`, a backtick, `;`, `&`, spaces, a
    /// leading `=`, `-` or `~`, braces, globs and letters beyond ASCII.
    const AWKWARD: &[&str] = &[
        "home",
        "my home",
        "a;b",
        "$HOME",
        "`id`",
        "$(id)",
        "bob's",
        "'",
        "''",
        "\\",
        "x\\",
        "a\\\\b",
        "\\';echo INJECTED;#",
        "\\'\\'",
        "\"quoted\"",
        "a&b",
        "=ls",
        "-w",
        "~",
        "{a,b}",
        "*",
        "café",
        "",
        "  two  spaces ",
    ];

    /// A word for a command is quoted for the shell where it isn't a plain word, so it
    /// can be pasted as it is, the same way for POSIX shells and fish: no backslash
    /// inside single quotes.
    #[test]
    fn words_for_shells() {
        assert_eq!(shell_word("home"), "home");
        assert_eq!(shell_word("work-2"), "work-2");
        assert_eq!(shell_word("86"), "86");
        assert_eq!(shell_word("my home"), "'my home'");
        assert_eq!(shell_word("a;b"), "'a;b'");
        assert_eq!(shell_word("$home"), "'$home'");
        assert_eq!(shell_word("bob's"), "'bob'\"'\"'s'");
        assert_eq!(shell_word("café"), "'café'");
        assert_eq!(shell_word(""), "''");
        assert_eq!(shell_word("'"), "\"'\"");
        assert_eq!(shell_word("x\\"), "'x'\"\\\\\"");
        assert_eq!(
            shell_word("\\';echo INJECTED;#"),
            "\"\\\\\"\"'\"';echo INJECTED;#'"
        );
        assert_eq!(shell_word("=ls"), "'=ls'");
        assert_eq!(shell_word("-w"), "-w");
        assert_eq!(shell_word("-my gym"), "'-my gym'");
        assert_eq!(name_argument("-w"), "-- -w");
        assert_eq!(name_argument("-my gym"), "-- '-my gym'");
        assert_eq!(name_argument("work-2"), "work-2");
        assert_eq!(name_argument("my -w"), "'my -w'");
        assert_eq!(word_arguments("union -sq"), "-- union -sq");
        assert_eq!(
            word_arguments("bedford-nostrand avs"),
            "bedford-nostrand avs"
        );
        assert_eq!(shell_word("a=b"), "a=b");
        assert_eq!(shell_words("w 4 st & wash sq"), "w 4 st '&' wash sq");
        assert_eq!(shell_words("union  sq"), "union sq");
        for word in AWKWARD {
            let quoted = shell_word(word);
            // Single-quoted runs never hold a backslash or a quote.
            let mut inside = false;
            let mut double = false;
            for c in quoted.chars() {
                match c {
                    '\'' if !double => inside = !inside,
                    '"' if !inside => double = !double,
                    '\\' => assert!(double, "{word:?}: {quoted}"),
                    _ => {}
                }
            }
        }
    }

    /// The shells installed here read each [`shell_word`] as the word it was made
    /// from: `printf` prints it back, alone. Fish reads backslashes in single quotes
    /// as escapes, so a word with one must not be single-quoted for it; a shell that
    /// isn't installed is skipped.
    #[cfg(unix)]
    #[test]
    fn shells_read_shell_words_back() {
        use std::process::Command;

        let shells: [(&str, &[&str]); 4] = [
            ("sh", &[]),
            ("bash", &["--norc", "--noprofile"]),
            ("zsh", &["-f"]),
            ("fish", &["--no-config"]),
        ];
        for (shell, options) in shells {
            let installed = Command::new(shell)
                .args(options)
                .args(["-c", "true"])
                .output()
                .is_ok_and(|output| output.status.success());
            if !installed {
                eprintln!("{shell} isn't installed: skipped");
                continue;
            }
            for word in AWKWARD {
                let script = format!("printf '[%s]\\n' {}", shell_word(word));
                let output = Command::new(shell)
                    .args(options)
                    .args(["-c", &script])
                    .env("HOME", "/nonexistent")
                    .output()
                    .unwrap();
                assert_eq!(
                    String::from_utf8_lossy(&output.stdout),
                    format!("[{word}]\n"),
                    "{shell}: {script} (stderr: {})",
                    String::from_utf8_lossy(&output.stderr)
                );
            }
            // Words joined for a station, each read as one word.
            let script = format!("printf '[%s]' {}", shell_words("w 4 st & $wash 'sq"));
            let output = Command::new(shell)
                .args(options)
                .args(["-c", &script])
                .output()
                .unwrap();
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                "[w][4][st][&][$wash]['sq]",
                "{shell}"
            );
        }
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
