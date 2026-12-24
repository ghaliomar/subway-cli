//! Watch mode, for the commands that have it: drawing a frame every `--interval`
//! seconds, in place on a terminal, until Ctrl-C, or until the command says a frame
//! is the last (BRD-11).
//!
//! A command gives [`watch`] a function that fetches what it shows and lays it out
//! for a width, or [`watch_json`] one that gives a line of JSON; this module does the
//! rest:
//!
//! - On a terminal each frame replaces the last, with the cursor hidden
//!   ([`Screen`]); anywhere else, each follows the last after a blank line. So it does
//!   on a legacy Windows console, which can't be redrawn in place.
//! - Ctrl-C ends watching with exit code 0, leaving the last frame on the screen and
//!   the cursor visible. So do `SIGTERM` and, on Unix, `SIGHUP`. On a terminal, the
//!   signal is caught on a thread of its own, which waits for a frame being drawn to
//!   be finished, so the last one is never left half drawn; it doesn't wait for data
//!   being fetched. In JSON, it waits for a line being written, so a program reading
//!   the lines never gets half of one.
//! - Ctrl-Z on Unix shows the cursor before the program stops, and when it's continued
//!   with `fg`, the screen is cleared and the frame drawn again from the top.
//! - The interval counts from the start of each refresh, fetching included
//!   ([`pause`]).
//! - A frame can ring the terminal's bell ([`Frame::bell`]), right after it's drawn,
//!   but only when stdout is a terminal: never into a pipe or a file, and never in
//!   JSON.

use std::io::{self, Write};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::{CliError, Sink};
use crate::render::{ColorMode, Text};
use crate::term::{BELL, Screen, Stream};

/// What one refresh gives: what to show, and whether it's the last, after which
/// watching ends with success, leaving it on the screen.
pub(super) struct Frame<T> {
    /// The lines to draw, or the line of JSON to print.
    pub content: T,
    /// Whether watching ends after this frame.
    pub last: bool,
    /// Whether to ring the terminal's bell with it (`--bell`). It rings only when
    /// stdout is a terminal, and never with a line of JSON.
    pub bell: bool,
}

/// How a frame's bell is rung, if at all ([`Frame::bell`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ring {
    /// It isn't: stdout isn't a terminal, so a bell would only be a stray byte in a
    /// file or a pipe.
    Never,
    /// On the [`Screen`], which writes straight to the terminal.
    OnScreen,
    /// Straight to the process's stdout, on a terminal whose frames go through the
    /// [`Sink`], as on a legacy Windows console: with colors off, the sink strips
    /// control characters, the bell included.
    Stdout,
}

impl Ring {
    /// Rings the bell, after the frame just drawn on `screen`, as this says.
    ///
    /// # Errors
    ///
    /// Any error writing to the stream.
    fn ring<W: Write>(self, screen: &mut Screen<W>) -> io::Result<()> {
        match self {
            Ring::Never => Ok(()),
            Ring::OnScreen => screen.ring(),
            Ring::Stdout => {
                let mut stdout = io::stdout();
                stdout.write_all(BELL.as_bytes())?;
                stdout.flush()
            }
        }
    }
}

/// Draws the frames `frame` lays out for a width on `stdout`, every `interval`, until
/// one is the last, Ctrl-C ends the process, or something fails, which it returns
/// (BRD-11).
///
/// On a terminal, the frames are drawn in place, laid out for the terminal's size at
/// the time, and written straight to the process's stdout, so the control codes reach
/// the terminal even when colors are off, and so does the bell of a frame that rings
/// it. Anywhere else, they're written to `stdout`
/// one after the other, laid out for its width: so are they on a legacy Windows
/// console, which can't be redrawn ([`Stream::redraws_in_place`]), but there the width
/// is the console's at the time, and the bell still rings there. Off a terminal, it
/// never does. On a Windows console, the frames are a column narrower than it
/// ([`frame_width`]).
///
/// # Errors
///
/// [`CliError::Interrupt`] if Ctrl-C can't be caught, and whatever `frame` fails with,
/// or writing the frame does.
pub(super) fn watch(
    interval: Duration,
    stdout: &mut Sink,
    frame: impl FnMut(usize) -> Result<Frame<Vec<Text>>, CliError>,
) -> Result<(), CliError> {
    let mode = stdout.mode();
    let terminal = stdout.stream().filter(|stream| stream.is_terminal());
    let console = cfg!(windows) && terminal.is_some();
    let Some(stream) = terminal.filter(|stream| stream.redraws_in_place()) else {
        ctrlc::set_handler(|| std::process::exit(0)).map_err(CliError::Interrupt)?;
        let width = stdout.width();
        let size = move || (terminal.map_or(width, Stream::width), None);
        let ring = if terminal.is_some() {
            Ring::Stdout
        } else {
            Ring::Never
        };
        let screen = Mutex::new(Screen::new(stdout, false));
        return redraw(interval, frame, &screen, mode, size, console, ring);
    };
    let screen = Arc::new(Mutex::new(Screen::new(io::stdout(), true)));
    let on_interrupt = Arc::clone(&screen);
    ctrlc::set_handler(move || {
        // The lock is held until the process exits, so the main loop can't start a
        // frame after the last one. Nothing more can be done if the terminal can't be
        // written to.
        let mut screen = lock(&on_interrupt);
        let _ = screen.finish();
        std::process::exit(0);
    })
    .map_err(CliError::Interrupt)?;
    #[cfg(unix)]
    on_suspend(Arc::clone(&screen));
    let size = || (stream.width(), stream.height());
    let result = redraw(
        interval,
        frame,
        &screen,
        mode,
        size,
        console,
        Ring::OnScreen,
    );
    // Restore the cursor before the message about what went wrong, if anything did.
    let _ = lock(&screen).finish();
    result
}

/// Prints the lines of JSON `line` gives on `stdout` every `interval`, one per refresh
/// (JSON Lines), until one is the last, Ctrl-C ends the process, or something fails,
/// which it returns (BRD-11).
///
/// Nothing is redrawn, even on a terminal: each line follows the last, and no bell is
/// rung ([`Frame::bell`] is ignored). Ctrl-C waits for a line being written to be
/// finished, so a program reading the lines never gets half of one.
///
/// # Errors
///
/// [`CliError::Interrupt`] if Ctrl-C can't be caught, and whatever `line` fails with,
/// or writing the line does.
pub(super) fn watch_json(
    interval: Duration,
    stdout: &mut Sink,
    mut line: impl FnMut() -> Result<Frame<Vec<u8>>, CliError>,
) -> Result<(), CliError> {
    let writing = Arc::new(Mutex::new(()));
    let on_interrupt = Arc::clone(&writing);
    ctrlc::set_handler(move || {
        // Held until the process exits, so no line is started after it.
        let _writing = lock(&on_interrupt);
        std::process::exit(0);
    })
    .map_err(CliError::Interrupt)?;
    loop {
        let started = Instant::now();
        let Frame { content, last, .. } = line()?;
        {
            let _writing = lock(&writing);
            stdout.write_all(&content)?;
            stdout.flush()?;
        }
        if last {
            return Ok(());
        }
        std::thread::sleep(pause(interval, started.elapsed()));
    }
}

/// Keeps the terminal usable when watching is suspended with Ctrl-Z (`SIGTSTP`), and
/// the frame whole when it continues (`SIGCONT`), on a thread of its own: the cursor
/// is shown before the program stops, and when it continues, the screen is cleared and
/// the frame drawn again ([`Screen::suspend`], [`Screen::resume`]).
///
/// The screen stays locked while the program is stopped, so no frame is drawn
/// half-way through. If the signals can't be caught, which shouldn't happen, Ctrl-Z
/// still stops the program, as it would without this, with the cursor hidden.
#[cfg(unix)]
fn on_suspend(screen: Arc<Mutex<Screen<io::Stdout>>>) {
    use signal_hook::consts::{SIGCONT, SIGTSTP};
    use signal_hook::iterator::Signals;
    use signal_hook::low_level::emulate_default_handler;

    let Ok(mut signals) = Signals::new([SIGTSTP, SIGCONT]) else {
        return;
    };
    std::thread::spawn(move || {
        for signal in signals.forever() {
            let mut screen = lock(&screen);
            // Nothing more can be done if the terminal can't be written to.
            if signal == SIGTSTP {
                let _ = screen.suspend();
                // Stop, as Ctrl-Z would have without the handler.
                let _ = emulate_default_handler(SIGTSTP);
            } else {
                let _ = screen.resume();
            }
        }
    });
}

/// Draws the frames `frame` lays out on `screen` every `interval`, in color mode
/// `mode`, at the `(width, height)` that `size` gives each time, until one is the
/// last, or something fails, which it returns. On a Windows `console`, the frames are
/// a column narrower ([`frame_width`]). A frame that rings the bell rings it after
/// it's drawn, as `ring` says.
///
/// The screen is locked while each frame is drawn, and its bell rung, so the Ctrl-C
/// handler can wait for it to be finished. The interval counts from the start of
/// each refresh, fetching included ([`pause`]).
fn redraw<W: Write>(
    interval: Duration,
    mut frame: impl FnMut(usize) -> Result<Frame<Vec<Text>>, CliError>,
    screen: &Mutex<Screen<W>>,
    mode: ColorMode,
    size: impl Fn() -> (usize, Option<usize>),
    console: bool,
    ring: Ring,
) -> Result<(), CliError> {
    loop {
        let started = Instant::now();
        let (width, height) = size();
        let Frame {
            content,
            last,
            bell,
        } = frame(frame_width(width, console))?;
        {
            let mut screen = lock(screen);
            screen.frame(&content, mode, width, height)?;
            if bell {
                ring.ring(&mut screen)?;
            }
        }
        if last {
            return Ok(());
        }
        std::thread::sleep(pause(interval, started.elapsed()));
    }
}

/// The width to lay out a frame for in watch mode, on a terminal `width` columns wide:
/// a column less on a Windows `console`, so no line fills a whole row.
///
/// Windows consoles move the cursor to the next row as soon as a character is written
/// in the last column, unless `DISABLE_NEWLINE_AUTO_RETURN` is set in their mode,
/// which nothing here sets: switching on ANSI codes sets only
/// `ENABLE_VIRTUAL_TERMINAL_PROCESSING`, and setting it here would take `unsafe` code.
/// The newline after a line as wide as the console then adds a blank row, so the
/// frame takes more rows than counted, and redrawing it in place drifts down the
/// screen; printed one after another, the frames get blank lines. Elsewhere the
/// cursor waits at the end of a full row, and the newline only moves it down.
fn frame_width(width: usize, console: bool) -> usize {
    if console {
        width.saturating_sub(1).max(1)
    } else {
        width
    }
}

/// How long to wait before the next refresh, `interval` after the start of one that
/// took `took` (BRD-11): fetching the feeds can take up to their 10 second timeout, so
/// waiting the whole interval after it would space frames further apart than
/// `--interval`, and make "retrying every 30 s" untrue. A refresh that took longer than
/// the interval is followed by the next at once.
fn pause(interval: Duration, took: Duration) -> Duration {
    interval.saturating_sub(took)
}

/// Locks `screen`, or in JSON watch mode, the right to write a line, even if a thread
/// panicked while holding it: writing is all it's locked for, the next frame redraws
/// everything anyway, and Ctrl-C never cuts a line of JSON short.
fn lock<T>(screen: &Mutex<T>) -> MutexGuard<'_, T> {
    screen.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// BRD-11, BRD-12: in watch mode, frames on a Windows console are a column
    /// narrower than it, so no line fills a row; elsewhere, they're as wide.
    #[test]
    fn watched_frame_width() {
        assert_eq!(frame_width(80, false), 80);
        assert_eq!(frame_width(80, true), 79);
        assert_eq!(frame_width(1, true), 1);
        assert_eq!(frame_width(1, false), 1);
    }

    /// BRD-11: frames come every interval, however long fetching took, unless it
    /// took longer than that.
    #[test]
    fn refreshes_count_from_their_start() {
        let secs = Duration::from_secs;
        assert_eq!(pause(secs(30), Duration::ZERO), secs(30));
        assert_eq!(pause(secs(30), secs(4)), secs(26));
        assert_eq!(
            pause(secs(10), Duration::from_millis(9_500)),
            Duration::from_millis(500)
        );
        assert_eq!(pause(secs(10), secs(10)), Duration::ZERO);
        assert_eq!(pause(secs(10), secs(25)), Duration::ZERO);
    }

    /// BRD-11: a frame that's the last ends watching with success, drawn; frames
    /// before it are drawn one after the other, off a terminal, each after a blank
    /// line; an error from a frame ends it with that error.
    #[test]
    fn last_frame_ends_watching() {
        let mut out = Vec::new();
        let screen = Mutex::new(Screen::new(&mut out, false));
        let mut count = 0;
        let result = redraw(
            Duration::ZERO,
            |width| {
                count += 1;
                Ok(Frame {
                    content: vec![Text::from(format!("frame {count} at {width}"))],
                    last: count == 3,
                    bell: false,
                })
            },
            &screen,
            ColorMode::Off,
            || (40, None),
            false,
            Ring::OnScreen,
        );
        assert!(result.is_ok());
        drop(screen);
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "frame 1 at 40\n\nframe 2 at 40\n\nframe 3 at 40\n"
        );

        let mut out = Vec::new();
        let screen = Mutex::new(Screen::new(&mut out, false));
        let result = redraw(
            Duration::ZERO,
            |_| Err(CliError::NoTripId),
            &screen,
            ColorMode::Off,
            || (40, None),
            false,
            Ring::OnScreen,
        );
        assert!(matches!(result, Err(CliError::NoTripId)));
    }

    /// The bell of a frame that rings it comes right after the frame, and only from
    /// those frames; where it's never rung, as off a terminal, no frame rings it.
    #[test]
    fn frames_ring_the_bell() {
        for (ring, expected) in [
            (Ring::OnScreen, "frame 1\n\x07\nframe 2\n\nframe 3\n\x07"),
            (Ring::Never, "frame 1\n\nframe 2\n\nframe 3\n"),
        ] {
            let mut out = Vec::new();
            let screen = Mutex::new(Screen::new(&mut out, false));
            let mut count = 0;
            let result = redraw(
                Duration::ZERO,
                |_| {
                    count += 1;
                    Ok(Frame {
                        content: vec![Text::from(format!("frame {count}"))],
                        last: count == 3,
                        bell: count != 2,
                    })
                },
                &screen,
                ColorMode::Off,
                || (40, None),
                false,
                ring,
            );
            assert!(result.is_ok());
            drop(screen);
            assert_eq!(String::from_utf8(out).unwrap(), expected, "{ring:?}");
        }
    }
}
