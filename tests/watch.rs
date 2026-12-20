//! Watch mode on a real terminal (BRD-11): `subway --watch` run on a pseudo-terminal,
//! the kind of device a terminal emulator gives the programs in it, with its output
//! read through a model terminal to see what would be left on the screen. A few
//! boards without `--watch` are run there too, for what only a terminal gets: color.
//!
//! Like the other command-line tests, the runs read the saved feeds and alerts in
//! `tests/fixtures/` with the clock frozen, so they need the `test-hooks` feature;
//! pseudo-terminals as used here exist only on Unix.

#![cfg(all(unix, feature = "test-hooks"))]

#[path = "support/terminal.rs"]
mod terminal;

use std::fs::File;
use std::io::Read as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{Winsize, tcsetwinsize};
use subway::render::display_width;
use tempfile::TempDir;
use terminal::Terminal;

/// The pseudo-terminal's size: narrow and short, so the board is cut to fit.
const COLUMNS: u16 = 40;

/// See [`COLUMNS`].
const ROWS: u16 = 8;

/// The saved feeds and alerts.
fn fixtures() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures"))
}

/// "Now" for the saved feeds, in Unix seconds: the newest feed's timestamp.
fn snapshot_now() -> u64 {
    ["gtfs.pb", "gtfs-l.pb", "gtfs-nqrw.pb"]
        .iter()
        .map(|name| {
            let bytes = std::fs::read(fixtures().join(name)).unwrap();
            subway::feeds::parse(&bytes)
                .unwrap()
                .header
                .timestamp
                .unwrap()
        })
        .max()
        .unwrap()
}

/// A directory with the saved trip feeds and one alert, a delay on the L, under way
/// since an hour before the feeds were saved. The Bedford Av board then takes 9 lines,
/// more than the terminal's rows; without the alert it would fit.
fn feeds_with_an_l_alert() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    for name in ["gtfs.pb", "gtfs-l.pb", "gtfs-nqrw.pb"] {
        std::fs::copy(fixtures().join(name), dir.path().join(name)).unwrap();
    }
    let start = snapshot_now() - 3600;
    let alerts = format!(
        r#"{{"entity": [{{"id": "L-delays", "alert": {{
            "active_period": [{{"start": {start}}}],
            "informed_entity": [{{"route_id": "L"}}],
            "header_text": {{"translation": [{{"text": "[L] trains are delayed while we fix a signal", "language": "en"}}]}},
            "transit_realtime.mercury_alert": {{"alert_type": "Delays"}}
        }}}}]}}"#
    );
    std::fs::write(dir.path().join("alerts.json"), alerts).unwrap();
    dir
}

/// `subway` running on a pseudo-terminal, with what it writes read as it comes.
struct Watching {
    /// The process.
    child: Child,
    /// The chunks of output, as they're read from the terminal.
    chunks: Receiver<Vec<u8>>,
    /// Everything read so far.
    output: Vec<u8>,
    /// The pseudo-terminal's controlling end, to resize it.
    master: File,
    /// The empty config directory the process uses.
    _config: TempDir,
    /// The temporary directories of feeds and alerts the process reads.
    _fixtures: Vec<TempDir>,
}

/// Where the feeds and alerts of each refresh come from, and the time of each.
struct Sequence {
    /// The directory of each refresh's feeds, the last staying.
    dirs: Vec<std::path::PathBuf>,
    /// The time of each refresh, in Unix seconds, the last staying.
    times: Vec<u64>,
    /// Those of the directories that are temporary, kept until the process is done.
    temporary: Vec<TempDir>,
}

impl Watching {
    /// Starts `subway` with `args`, its stdout a pseudo-terminal [`COLUMNS`] wide and
    /// [`ROWS`] high, with colors allowed and `COLUMNS=200`, which the terminal's own
    /// width beats (OUT-3). Stderr is piped, to check nothing went wrong. There's no
    /// config file.
    fn start(args: &[&str]) -> Self {
        Watching::start_with_config(args, None)
    }

    /// [`Watching::start`], with a config file holding `config`, if it's given.
    fn start_with_config(args: &[&str], config_text: Option<&str>) -> Self {
        Watching::start_sized(args, config_text, COLUMNS, ROWS)
    }

    /// [`Watching::start_with_config`], on a terminal `columns` wide and `rows` high.
    fn start_sized(args: &[&str], config_text: Option<&str>, columns: u16, rows: u16) -> Self {
        let fixtures = feeds_with_an_l_alert();
        let sequence = Sequence {
            dirs: vec![fixtures.path().to_owned()],
            times: vec![snapshot_now()],
            temporary: vec![fixtures],
        };
        Watching::start_on(args, config_text, columns, rows, sequence)
    }

    /// [`Watching::start_sized`], with the feeds of each refresh in the next of the
    /// `sequence`'s directories, at the next of its times, as the test hooks read them.
    fn start_on(
        args: &[&str],
        config_text: Option<&str>,
        columns: u16,
        rows: u16,
        sequence: Sequence,
    ) -> Self {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        // Not inherited by other tests' processes, which would keep it open.
        rustix::io::fcntl_setfd(&master, rustix::io::FdFlags::CLOEXEC).unwrap();
        grantpt(&master).unwrap();
        unlockpt(&master).unwrap();
        let name = ptsname(&master, Vec::new()).unwrap();
        let terminal = File::options()
            .read(true)
            .write(true)
            .custom_flags(rustix::fs::OFlags::NOCTTY.bits().cast_signed())
            .open(name.to_str().unwrap())
            .unwrap();
        tcsetwinsize(&terminal, winsize(columns, rows)).unwrap();

        let config = tempfile::tempdir().unwrap();
        if let Some(text) = config_text {
            let dir = config.path().join("subway");
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("config.toml"), text).unwrap();
        }
        let times: Vec<String> = sequence.times.iter().map(ToString::to_string).collect();
        let child = Command::new(env!("CARGO_BIN_EXE_subway"))
            .args(args)
            .env("XDG_CONFIG_HOME", config.path())
            .env(
                "SUBWAY_FIXTURES",
                std::env::join_paths(&sequence.dirs).unwrap(),
            )
            .env("SUBWAY_NOW", times.join(","))
            .env("COLUMNS", "200")
            .env_remove("NO_COLOR")
            .env_remove("COLORTERM")
            .stdin(Stdio::null())
            .stdout(terminal)
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // The child has the only copy of the terminal's end now, so reading the other
        // end stops when it exits.
        let master = File::from(master);
        let mut reader = master.try_clone().unwrap();
        let (sender, chunks) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut buffer = [0; 4096];
            // Linux reports the terminal closing as an error, macOS as the end.
            while let Ok(read @ 1..) = reader.read(&mut buffer) {
                if sender.send(buffer[..read].to_vec()).is_err() {
                    break;
                }
            }
        });
        Watching {
            child,
            chunks,
            output: Vec::new(),
            master,
            _config: config,
            _fixtures: sequence.temporary,
        }
    }

    /// Waits until the output so far, read as text, passes `done`, for at most a
    /// minute.
    fn wait_until(&mut self, done: impl Fn(&str) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !done(&String::from_utf8_lossy(&self.output)) {
            let left = deadline.saturating_duration_since(Instant::now());
            let chunk = self.chunks.recv_timeout(left).unwrap_or_else(|_| {
                panic!(
                    "timed out, with {:?}",
                    String::from_utf8_lossy(&self.output)
                )
            });
            self.output.extend(chunk);
        }
    }

    /// Resizes the terminal to `columns` by `rows`.
    fn resize(&self, columns: u16, rows: u16) {
        tcsetwinsize(&self.master, winsize(columns, rows)).unwrap();
    }

    /// Sends the process `signal`, such as `-INT`.
    fn send(&self, signal: &str) {
        let sent = Command::new("kill")
            .args([signal, &self.child.id().to_string()])
            .status()
            .unwrap();
        assert!(sent.success());
    }

    /// Waits until the process is stopped, as `ps` sees it, for at most a minute.
    fn wait_until_stopped(&self) {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let ps = Command::new("ps")
                .args(["-o", "stat=", "-p", &self.child.id().to_string()])
                .output()
                .unwrap();
            if String::from_utf8_lossy(&ps.stdout)
                .trim_start()
                .starts_with('T')
            {
                return;
            }
            assert!(Instant::now() < deadline, "the process didn't stop");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Sends the process `signal`, and returns its exit code, all its output, and
    /// what it wrote to stderr.
    fn signal(self, signal: &str) -> (Option<i32>, String, String) {
        self.send(signal);
        self.end()
    }

    /// Waits for the process to exit, for at most a minute and a half, and returns its
    /// exit code, all its output, and what it wrote to stderr. If it hasn't exited by
    /// then, it's killed, and the test fails rather than hang.
    fn end(mut self) -> (Option<i32>, String, String) {
        let deadline = Instant::now() + Duration::from_secs(90);
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() > deadline {
                self.child.kill().unwrap();
                panic!(
                    "the process didn't exit, with {:?}",
                    String::from_utf8_lossy(&self.output)
                );
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        self.output.extend(self.chunks.iter().flatten());
        let mut stderr = String::new();
        self.child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        (
            status.code(),
            String::from_utf8(self.output).unwrap(),
            stderr,
        )
    }
}

/// A terminal size of `columns` by `rows`.
fn winsize(columns: u16, rows: u16) -> Winsize {
    Winsize {
        ws_row: rows,
        ws_col: columns,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

/// `text` without its escape sequences (`ESC [`, parameters, a final letter).
fn without_escapes(text: &str) -> String {
    let mut plain = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            chars.by_ref().find(char::is_ascii_alphabetic);
        } else {
            plain.push(c);
        }
    }
    plain
}

/// The lines of output, without escape sequences, split at line feeds and carriage
/// returns, which the terminal adds before each line feed.
fn plain_lines(output: &str) -> Vec<String> {
    without_escapes(output)
        .split(['\n', '\r'])
        .map(str::to_owned)
        .collect()
}

/// Whether `output` has the first frame in full: a frame too tall for the terminal
/// ends with a line holding just `…`.
fn first_frame_drawn(output: &str) -> bool {
    without_escapes(output).ends_with("\n…\r\n")
}

/// BRD-11, OUT-3, OUT-2: on a terminal, watch mode hides the cursor, lays the board
/// out for the terminal's own width rather than `COLUMNS`, in color, cuts it with `…`
/// to leave the bottom row free, so the header stays on the screen, and after Ctrl-C
/// draws it in full, shows the cursor again and exits 0.
#[test]
fn watch_on_a_terminal() {
    let mut watching = Watching::start(&["bedford av", "--watch", "--interval", "10"]);
    watching.wait_until(first_frame_drawn);
    let first = String::from_utf8(watching.output.clone()).unwrap();
    let (code, output, stderr) = watching.signal("-INT");
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stderr, "");

    assert!(output.starts_with("\x1b[?25l"), "{output:?}");
    assert!(output.ends_with("\x1b[?25h"), "{output:?}");
    assert!(output.contains("\x1b[1mBedford Av\x1b[0m"), "{output:?}");
    for line in plain_lines(&output) {
        assert!(display_width(&line) <= COLUMNS.into(), "{line:?}");
    }

    // The first frame: the board cut to a row less than the terminal has, the last
    // one the `…`, with the header on the top row and nothing scrolled away.
    let mut screen = Terminal::new(COLUMNS.into(), ROWS.into());
    screen.write(&first);
    let rows = usize::from(ROWS);
    let header = screen.row(0);
    assert!(
        header.starts_with("Bedford Av") && header.contains("updated"),
        "{header:?}"
    );
    assert_eq!(screen.row(rows - 2), "…");
    assert_eq!(screen.row(rows - 1), "");
    assert_eq!(screen.scrollback, [""; 0]);
    assert!(!first.contains("we fix a signal"), "{first:?}");
    // When watching ends, the board is drawn again in full over the first frame.
    let last = &output[first.len()..];
    assert!(last.starts_with("\x1b[7A\r\x1b[J"), "{last:?}");
    assert!(last.contains("we fix a signal"), "{last:?}");
}

/// BRD-11, CLI-3: `subway -w` alone watches the default favorite, as
/// `subway <favorite> -w` would.
#[test]
fn watch_the_default_favorite() {
    let config = "[settings]\ndefault = \"home\"\n\n[favorites.home]\nstation = \"L08\"\n";
    let mut watching = Watching::start_with_config(&["-w", "--interval", "10"], Some(config));
    watching.wait_until(first_frame_drawn);
    let (code, output, stderr) = watching.signal("-INT");
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stderr, "");
    assert!(output.contains("\x1b[1mBedford Av\x1b[0m"), "{output:?}");
}

/// BRD-1, BRD-4, BRD-11: on a terminal, in color, the default favorite's walking
/// time is in the header, dim, before the time, which just fits beside the name at
/// 40 columns.
#[test]
fn watch_shows_the_walking_time() {
    let config =
        "[settings]\ndefault = \"home\"\n\n[favorites.home]\nstation = \"L08\"\nwalk = 6\n";
    let mut watching = Watching::start_with_config(&["-w", "--interval", "10"], Some(config));
    watching.wait_until(first_frame_drawn);
    let first = String::from_utf8(watching.output.clone()).unwrap();
    let (code, output, stderr) = watching.signal("-INT");
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stderr, "");
    assert!(
        output.contains("\x1b[1mBedford Av\x1b[0m \x1b[2m6 min walk · updated "),
        "{output:?}"
    );
    let mut screen = Terminal::new(COLUMNS.into(), ROWS.into());
    screen.write(&first);
    assert!(
        screen
            .row(0)
            .starts_with("Bedford Av 6 min walk · updated "),
        "{:?}",
        screen.row(0)
    );
}

/// BRD-1, BRD-4: on a terminal, in color, a favorite's saved walking time and the
/// default favorite's are in the header, dim, before the time, at 40, 80 and 120
/// columns: beside the name where it fits, which at 40 columns it just does. The board
/// is the same either way. Colors are the nearest of the 256, as `COLORTERM` isn't
/// set; the escape character is shown as `␛`, and the terminal's carriage returns are
/// left out.
#[test]
fn walking_time_in_color() {
    let config =
        "[settings]\ndefault = \"home\"\n\n[favorites.home]\nstation = \"L08\"\nwalk = 6\n";
    for columns in [40, 80, 120] {
        let mut boards = Vec::new();
        for (name, args, command) in [
            ("home", &["home"][..], "subway home"),
            ("default", &[], "subway"),
        ] {
            let (code, output, stderr) =
                Watching::start_sized(args, Some(config), columns, 24).end();
            assert_eq!(code, Some(0), "{stderr}");
            assert_eq!(stderr, "");
            let board = output.replace('\r', "").replace('\x1b', "␛");
            assert!(
                board
                    .lines()
                    .next()
                    .unwrap()
                    .ends_with("␛[2m6 min walk · updated 11:23:55␛[0m"),
                "{board}"
            );
            insta::with_settings!({
                description => format!("{command} with walk = 6 saved, on a {columns}-column terminal"),
                omit_expression => true,
            }, {
                insta::assert_snapshot!(format!("terminal_{name}_walk_6_{columns}"), board);
            });
            boards.push(board);
        }
        assert_eq!(boards[0], boards[1], "{columns}");
    }
}

/// BRD-11: with `--json`, watch mode prints one JSON object per refresh, each on a
/// line of its own, even on a terminal: no colors, no control codes, nothing redrawn
/// in place or fitted to the width, until Ctrl-C, which exits 0.
#[test]
fn json_on_a_terminal() {
    let mut watching = Watching::start(&["bedford av", "--json", "--watch", "--interval", "10"]);
    watching.wait_until(|output| output.matches("\r\n").count() >= 2);
    let (code, output, stderr) = watching.signal("-INT");
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stderr, "");
    assert!(!output.contains('\x1b'), "{output:?}");
    let lines: Vec<&str> = output.split_terminator("\r\n").collect();
    assert_eq!(lines.len(), 2, "{output:?}");
    assert_eq!(lines[0], lines[1]);
    assert!(display_width(lines[0]) > usize::from(COLUMNS), "{output:?}");
    let json: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(json["station"]["name"], "Bedford Av");
}

/// BRD-11: being asked to stop, or the terminal closing, ends watching as Ctrl-C
/// does: the board drawn in full, the cursor shown, exit code 0.
#[test]
fn termination_signals_restore_the_terminal() {
    for signal in ["-TERM", "-HUP"] {
        let mut watching = Watching::start(&["bedford av", "--watch", "--interval", "10"]);
        watching.wait_until(first_frame_drawn);
        let (code, output, stderr) = watching.signal(signal);
        assert_eq!(code, Some(0), "{signal}: {stderr}");
        assert_eq!(stderr, "", "{signal}");
        let end = "we fix a signal\r\n\x1b[?25h";
        assert!(output.ends_with(end), "{signal}: {output:?}");
    }
}

/// BRD-11: Ctrl-Z shows the cursor and stops the process; when it continues, the
/// screen is cleared and the board drawn again from the top, with the cursor hidden.
#[test]
fn suspend_and_continue() {
    let mut watching = Watching::start(&["bedford av", "--watch", "--interval", "10"]);
    watching.wait_until(first_frame_drawn);
    let first = String::from_utf8(watching.output.clone()).unwrap();
    let frame = first.strip_prefix("\x1b[?25l").unwrap();

    watching.send("-TSTP");
    watching.wait_until(|output| output.ends_with("\x1b[?25h"));
    watching.wait_until_stopped();
    watching.send("-CONT");
    let redrawn = format!("{first}\x1b[?25h\x1b[?25l\x1b[H\x1b[2J{frame}");
    watching.wait_until(|output| output.len() >= redrawn.len());
    assert_eq!(String::from_utf8_lossy(&watching.output), redrawn);

    let (code, output, stderr) = watching.signal("-INT");
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        output.ends_with("we fix a signal\r\n\x1b[?25h"),
        "{output:?}"
    );
}

/// BRD-11: after the terminal is resized, the next board is laid out for the new size
/// and drawn on a cleared screen from the top, since the terminal may have rewrapped
/// the old one; it isn't cut once it fits.
#[test]
fn resized_terminal() {
    let mut watching = Watching::start(&["bedford av", "--watch", "--interval", "10"]);
    watching.wait_until(first_frame_drawn);
    let first = watching.output.len();
    watching.resize(60, 12);
    // The next board comes after the interval.
    watching.wait_until(|output| output.ends_with("we fix a signal\r\n"));
    let (code, output, stderr) = watching.signal("-INT");
    assert_eq!(code, Some(0), "{stderr}");
    let second = &output[first..];
    assert!(second.starts_with("\x1b[H\x1b[2J"), "{second:?}");
    let lines = plain_lines(second);
    assert!(
        lines.iter().any(|line| display_width(line) > 40),
        "{second:?}"
    );
    for line in &lines {
        assert!(display_width(line) <= 60, "{line:?}");
    }
    let mut screen = Terminal::new(60, 12);
    screen.write(second);
    assert!(screen.row(0).starts_with("Bedford Av"), "{second:?}");
    assert_eq!(screen.scrollback, [""; 0]);
    // The board wasn't cut, so Ctrl-C has nothing to draw again.
    assert!(
        second.ends_with("we fix a signal\r\n\x1b[?25h"),
        "{second:?}"
    );
}

/// BRD-11: `subway follow --watch` ends by itself when the train's trip does, exit 0,
/// leaving its last view on the screen, drawn in full, and the cursor shown: here, a
/// downtown 6 from the recording in `fixtures/follow/`, then a refresh after it
/// reached Brooklyn Bridge, without it.
#[test]
fn follow_ends_with_the_trip() {
    let start = 1_797_672_544;
    let end = start + 1800;
    let after = tempfile::tempdir().unwrap();
    let empty = subway::gtfs_rt::FeedMessage {
        header: subway::gtfs_rt::FeedHeader {
            gtfs_realtime_version: "1.0".to_owned(),
            timestamp: Some(end),
        },
        entity: Vec::new(),
    };
    std::fs::write(
        after.path().join("gtfs.pb"),
        prost::Message::encode_to_vec(&empty),
    )
    .unwrap();
    let sequence = Sequence {
        dirs: vec![fixtures().join("follow/2"), after.path().to_owned()],
        times: vec![start, end],
        temporary: vec![after],
    };
    let watching = Watching::start_on(
        &["follow", "--trip", "023950_6..S", "-w", "--interval", "10"],
        None,
        COLUMNS,
        ROWS,
        sequence,
    );
    let (code, output, stderr) = watching.end();
    assert_eq!((code, stderr.as_str()), (Some(0), ""));
    assert!(output.starts_with("\x1b[?25l"), "{output:?}");
    assert!(
        output.ends_with("Brooklyn Bridge-City Hall\r\n\x1b[?25h"),
        "{output:?}"
    );
    let lines = plain_lines(&output);
    let ended = lines
        .iter()
        .position(|line| line.starts_with("This trip has ended"))
        .unwrap();
    // The last view, drawn in full though it's taller than the terminal.
    assert!(
        lines[ended..]
            .iter()
            .filter(|line| line.contains(" AM "))
            .count()
            >= 20,
        "{lines:?}"
    );
}
