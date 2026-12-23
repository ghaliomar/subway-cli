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

/// `subway` running on a pseudo-terminal, or with its stdout a pipe, with what it
/// writes read as it comes. A process still running when this is dropped, as when a
/// test fails, is killed.
struct Watching {
    /// The process.
    child: Child,
    /// The chunks of output, as they're read from the terminal or the pipe.
    chunks: Receiver<Vec<u8>>,
    /// Everything read so far.
    output: Vec<u8>,
    /// The pseudo-terminal's controlling end, to resize it; `None` for a pipe.
    master: Option<File>,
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
        let (child, config) = Watching::spawn(args, config_text, &sequence, terminal.into());
        // The child has the only copy of the terminal's end now, so reading the other
        // end stops when it exits.
        let master = File::from(master);
        let reader = master.try_clone().unwrap();
        let mut watching = Watching::reading(child, reader, config, sequence);
        watching.master = Some(master);
        watching
    }

    /// Starts `subway` with `args` as [`Watching::start_on`] does, but with its stdout a
    /// pipe rather than a terminal.
    fn start_piped(args: &[&str], sequence: Sequence) -> Self {
        let (mut child, config) = Watching::spawn(args, None, &sequence, Stdio::piped());
        let reader = child.stdout.take().unwrap();
        Watching::reading(child, reader, config, sequence)
    }

    /// Starts `subway` with `args`, a config file holding `config_text` if it's given,
    /// the feeds and times of `sequence`, `COLUMNS=200` and colors allowed, its stdout
    /// `stdout` and its stderr piped. Gives the process and its config directory.
    fn spawn(
        args: &[&str],
        config_text: Option<&str>,
        sequence: &Sequence,
        stdout: Stdio,
    ) -> (Child, TempDir) {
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
            .stdout(stdout)
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        (child, config)
    }

    /// Watches `child`, reading its output from `reader` on a thread of its own, with
    /// its `config` directory and the temporary directories of its `sequence` kept until
    /// it's done.
    fn reading(
        child: Child,
        mut reader: impl std::io::Read + Send + 'static,
        config: TempDir,
        sequence: Sequence,
    ) -> Self {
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
            master: None,
            _config: config,
            _fixtures: sequence.temporary,
        }
    }

    /// Waits until the output so far, read as text, passes `done`, for at most a
    /// minute.
    fn wait_until(&mut self, done: impl Fn(&str) -> bool) {
        self.wait_within(Duration::from_secs(60), done);
    }

    /// Waits until the output so far, read as text, passes `done`, for at most `limit`.
    fn wait_within(&mut self, limit: Duration, done: impl Fn(&str) -> bool) {
        let deadline = Instant::now() + limit;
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
        let master = self.master.as_ref().expect("a terminal to resize");
        tcsetwinsize(master, winsize(columns, rows)).unwrap();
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
            String::from_utf8(std::mem::take(&mut self.output)).unwrap(),
            stderr,
        )
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        // The process has usually exited by now; if a test failed first, it's killed
        // rather than left running.
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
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
/// downtown 6 from the recording in `fixtures/follow/`, then on its way to its last stop,
/// Brooklyn Bridge, a minute away, then a refresh after it got there, without it; with
/// every stop, so that it's far taller than the terminal.
#[test]
fn follow_ends_with_the_trip() {
    use subway::gtfs_rt::{
        FeedEntity, FeedHeader, FeedMessage, StopTimeEvent, StopTimeUpdate, TripDescriptor,
        TripUpdate,
    };

    let near = FOLLOW_RECORDED[1] + 1740;
    let end = near + 60;
    let feed = |time: u64, entity| {
        let dir = tempfile::tempdir().unwrap();
        let feed = FeedMessage {
            header: FeedHeader {
                gtfs_realtime_version: "1.0".to_owned(),
                timestamp: Some(time),
            },
            entity,
        };
        let bytes = prost::Message::encode_to_vec(&feed);
        std::fs::write(dir.path().join("gtfs.pb"), bytes).unwrap();
        dir
    };
    let last_stop = StopTimeUpdate {
        stop_id: Some("640S".to_owned()),
        arrival: Some(StopTimeEvent {
            time: Some(end.cast_signed()),
        }),
        ..Default::default()
    };
    let trip = FeedEntity {
        id: "1".to_owned(),
        trip_update: Some(TripUpdate {
            trip: TripDescriptor {
                trip_id: Some("023950_6..S".to_owned()),
                route_id: Some("6".to_owned()),
                ..Default::default()
            },
            stop_time_update: vec![last_stop],
        }),
        ..Default::default()
    };
    let (near_the_end, after) = (feed(near, vec![trip]), feed(end, Vec::new()));
    let sequence = Sequence {
        dirs: vec![
            fixtures().join("follow/2"),
            near_the_end.path().to_owned(),
            after.path().to_owned(),
        ],
        times: vec![FOLLOW_RECORDED[1], near, end],
        temporary: vec![near_the_end, after],
    };
    let watching = Watching::start_on(
        &[
            "follow",
            "--trip",
            "023950_6..S",
            "-w",
            "--interval",
            "10",
            "--no-alerts",
            "--all-stops",
        ],
        None,
        COLUMNS,
        ROWS,
        sequence,
    );
    let (code, output, stderr) = watching.end();
    assert_eq!((code, stderr.as_str()), (Some(0), ""));
    assert!(output.starts_with("\x1b[?25l"), "{output:?}");
    assert!(output.ends_with("\r\n\x1b[?25h"), "{output:?}");
    let lines: Vec<String> = plain_lines(&output)
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect();
    let ended = lines
        .iter()
        .position(|line| line.starts_with("This train's trip is over"))
        .unwrap();
    // The last view, drawn in full though it's taller than the terminal: every stop left
    // behind, and the train at the last.
    let left = lines[ended..]
        .iter()
        .filter(|line| line.starts_with("  ○"))
        .count();
    assert!(left >= 20, "{lines:?}");
    let last = lines.last().unwrap();
    assert!(
        last.starts_with("  6   Brooklyn Bridge") && last.ends_with("last stop"),
        "{lines:?}"
    );
}

/// The header times of the snapshots in `fixtures/follow/1` to `3`, in Unix seconds:
/// 04:28:34, 04:29:04 and 04:30:34 on December 19, 2026 (see `tests/follow.rs`).
const FOLLOW_RECORDED: [u64; 3] = [1_797_672_514, 1_797_672_544, 1_797_672_634];

/// Whether each frame in `output`, from watch mode on a terminal, rang the bell, in
/// order: the frames split where each but the first moves back over the last, after
/// the bell of the one before, if it rang.
fn frames_ringing(output: &str) -> Vec<bool> {
    output
        .split("\r\x1b[J")
        .map(|frame| frame.contains('\x07'))
        .collect()
}

/// BRD-11, #40: with `--bell`, on a terminal, the bell rings once per train, with the
/// frame in which it first comes within reach, counted from the walking time: here
/// uptown Ls at Bedford Av in the saved feeds, with 2 minutes' walk and `--bell 3`,
/// the clock moving on between refreshes, then back, then on. The first frame rings
/// for the train 3 min 45 s away (the one in 29 seconds is below the walking time,
/// which the unit tests show can't ring); six minutes on, for the next, 5 min 43 s
/// away; a minute back, it's 6 minutes away, and back again at 5 it doesn't ring a
/// second time; eleven minutes on, the train after it rings. Five frames, 10 seconds
/// apart, take 40 seconds, so the wait is longer than usual.
#[test]
fn bell_rings_once_per_train() {
    let now = snapshot_now();
    let sequence = Sequence {
        dirs: vec![fixtures().to_owned()],
        times: vec![now, now + 360, now + 300, now + 360, now + 660],
        temporary: Vec::new(),
    };
    let args = [
        "bedford av",
        "-d",
        "up",
        "--walk",
        "2",
        "--bell",
        "3",
        "-w",
        "--interval",
        "10",
        "--no-alerts",
    ];
    let mut watching = Watching::start_on(&args, None, 80, 24, sequence);
    watching.wait_within(Duration::from_secs(150), |output| {
        output.matches("\r\x1b[J").count() >= 4 && output.ends_with('\x07')
    });
    let (code, output, stderr) = watching.signal("-INT");
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stderr, "");
    let ringing = frames_ringing(&output);
    assert_eq!(ringing[..5], [true, true, false, false, true], "{output:?}");
    assert_eq!(output.matches('\x07').count(), 3, "{output:?}");
    // The bell takes no room: the board is as it would be without it.
    let mut screen = Terminal::new(80, 24);
    screen.write(&output);
    assert!(
        screen.row(0).starts_with("Bedford Av"),
        "{:?}",
        screen.row(0)
    );
}

/// BRD-11, #40: a train the MTA renames after it rang the bell doesn't ring it again:
/// the downtown 6 at 103 St in `fixtures/follow/`, 5 minutes away as `023950_6..S01R`,
/// then 4 and 2 minutes away as `023950_6..S`, its base ID.
#[test]
fn bell_survives_a_renamed_trip() {
    let sequence = Sequence {
        dirs: (1..=3)
            .map(|n| fixtures().join(format!("follow/{n}")))
            .collect(),
        times: FOLLOW_RECORDED.to_vec(),
        temporary: Vec::new(),
    };
    let args = [
        "103 st lex",
        "-d",
        "down",
        "--bell",
        "5",
        "-w",
        "--interval",
        "10",
        "--no-alerts",
        "--trips",
    ];
    let mut watching = Watching::start_on(&args, None, 80, 24, sequence);
    watching.wait_until(|output| output.contains("updated 04:30:34"));
    let (code, output, stderr) = watching.signal("-INT");
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stderr, "");
    assert!(output.contains("023950_6..S01R"), "{output:?}");
    assert!(output.contains("023950_6..S\x1b"), "{output:?}");
    assert_eq!(
        frames_ringing(&output)[..3],
        [true, false, false],
        "{output:?}"
    );
    assert_eq!(output.matches('\x07').count(), 1, "{output:?}");
}

/// BRD-11, #40: when stdout is a pipe, `--bell` writes no bell, though the same
/// refreshes ring it on a terminal ([`bell_rings_once_per_train`]); each board follows
/// the last.
#[test]
fn no_bell_into_a_pipe() {
    let now = snapshot_now();
    let sequence = Sequence {
        dirs: vec![fixtures().to_owned()],
        times: vec![now, now + 360],
        temporary: Vec::new(),
    };
    let args = [
        "bedford av",
        "-d",
        "up",
        "--walk",
        "2",
        "--bell",
        "3",
        "-w",
        "--interval",
        "10",
        "--no-alerts",
    ];
    let mut watching = Watching::start_piped(&args, sequence);
    // Both boards, each of which would ring on a terminal.
    watching.wait_until(|output| output.matches("updated ").count() >= 2);
    let (code, output, stderr) = watching.signal("-INT");
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stderr, "");
    assert!(!output.contains('\x07'), "{output:?}");
    assert!(!output.contains('\x1b'), "{output:?}");
    assert!(
        !output.contains("Bell"),
        "the bell's line is for a terminal: {output:?}"
    );
    assert!(output.starts_with("Bedford Av"), "{output:?}");
}

/// CLI-11, OUT-5, #40: `--bell` without `--watch`, with `--json`, with a value out of
/// range, or where a station shows trains both ways, is a usage error, exit 2, before
/// anything is drawn on the terminal or rung: so with a station given without `-d`, a
/// favorite without a direction, and a favorite of several stations one of which has
/// none. `-d` on the command line applies to all of them, which settles it.
#[test]
fn bell_usage_errors() {
    let config = "[favorites.home]\nstation = \"L08\"\n\n\
                  [[favorites.commute.stations]]\nstation = \"L08\"\ndirection = \"N\"\n\n\
                  [[favorites.commute.stations]]\nstation = \"L03\"\nlines = [\"L\"]\n";
    let both_ways = "--bell rings for one direction, and Bedford Av shows trains both ways. \
                     Pick one with -d up or -d down.\n";
    for (args, expected) in [
        (
            &["bedford av", "-d", "up", "--bell", "5"][..],
            "--bell works only with --watch (-w)",
        ),
        (
            &["bedford av", "-d", "up", "-w", "--json", "--bell", "5"],
            "the argument '--json' cannot be used with '--bell <MINUTES>'",
        ),
        (
            &["bedford av", "-d", "up", "-w", "--bell", "0"],
            "use a whole number of minutes from 1 to 60",
        ),
        (
            &["bedford av", "-d", "up", "-w", "--bell", "61"],
            "use a whole number of minutes from 1 to 60",
        ),
        (&["bedford av", "-w", "--bell", "5"], both_ways),
        (
            &["bedford av", "-d", "both", "-w", "--bell", "5"],
            both_ways,
        ),
        (
            &["home", "-w", "--bell", "5"],
            "--bell rings for one direction, and home shows trains both ways at Bedford \
             Av. Pick one with -d up or -d down, or save one with the favorite:\n  subway \
             fav add home L08 -d up\n",
        ),
        (
            &["L01", "-w", "--bell", "5"],
            "and 8 Av shows trains both ways.",
        ),
        (
            &["commute", "-w", "--bell", "5"],
            "--bell rings for one direction at each station, and commute shows trains both \
             ways at 14 St-Union Sq. Pick one for all of them with -d up or -d down,",
        ),
    ] {
        let (code, output, stderr) = Watching::start_with_config(args, Some(config)).end();
        assert_eq!(code, Some(2), "{args:?}: {stderr}");
        assert_eq!(output, "", "{args:?}");
        assert!(stderr.contains(expected), "{args:?}: {stderr}");
    }

    // -d settles every station, and Canarsie, at the end of the L, shows one direction.
    for args in [
        &["commute", "-d", "up", "-w", "--bell", "5"][..],
        &["L29", "-w", "--bell", "5"],
    ] {
        let mut watching = Watching::start_with_config(args, Some(config));
        watching.wait_until(|output| output.contains("updated "));
        let (code, _, stderr) = watching.signal("-INT");
        assert_eq!(code, Some(0), "{args:?}: {stderr}");
        assert_eq!(stderr, "", "{args:?}");
    }
}

/// #40: refreshing too seldom for `--bell` gets a note on a terminal, where the bell
/// rings, and none when stdout is a pipe, where it never does.
#[test]
fn slow_bell_note_on_a_terminal_only() {
    let args = [
        "bedford av",
        "-d",
        "up",
        "-w",
        "--bell",
        "1",
        "--interval",
        "600",
    ];
    let sequence = || Sequence {
        dirs: vec![fixtures().to_owned()],
        times: vec![snapshot_now()],
        temporary: Vec::new(),
    };
    for piped in [false, true] {
        let mut watching = if piped {
            Watching::start_piped(&args, sequence())
        } else {
            Watching::start_on(&args, None, 80, 24, sequence())
        };
        watching.wait_until(|output| output.contains("updated "));
        let (code, _, stderr) = watching.signal("-INT");
        assert_eq!(code, Some(0), "{stderr}");
        if piped {
            assert_eq!(stderr, "");
        } else {
            assert!(
                stderr.starts_with("Note: Refreshing every 600 s, a train can come within"),
                "{stderr}"
            );
        }
    }
}

/// #40: a favorite's saved directions settle `--bell`, for one station and for each of
/// several, each with its walking time, and `-l` narrows which trains count: at 14
/// St-Union Sq, with 5 minutes' walk and `--bell 1`, the uptown L 6 min 59 s away rings,
/// but with `-l 4` nothing does, the 4s being due in 0 and 7 minutes. On the first
/// frame each time.
#[test]
fn bell_with_favorites_and_lines() {
    let config = "[favorites.home]\nstation = \"L08\"\ndirection = \"N\"\nwalk = 2\n\n\
                  [[favorites.commute.stations]]\nstation = \"L08\"\ndirection = \"N\"\n\
                  walk = 2\n\n\
                  [[favorites.commute.stations]]\nstation = \"L03\"\nlines = [\"L\"]\n\
                  direction = \"N\"\nwalk = 5\n";
    for (args, rings) in [
        (&["home", "-w", "--bell", "3"][..], true),
        (&["commute", "-w", "--bell", "3"], true),
        (
            &[
                "L03", "-d", "up", "-l", "L", "--walk", "5", "--bell", "1", "-w",
            ],
            true,
        ),
        (
            &[
                "L03", "-d", "up", "-l", "4", "--walk", "5", "--bell", "1", "-w",
            ],
            false,
        ),
    ] {
        let mut watching = Watching::start_with_config(args, Some(config));
        watching.wait_until(|output| output.contains("updated "));
        // Ctrl-C waits for the frame, and its bell, to be written.
        let (code, output, stderr) = watching.signal("-INT");
        assert_eq!(code, Some(0), "{args:?}: {stderr}");
        assert_eq!(stderr, "", "{args:?}");
        assert_eq!(output.contains('\x07'), rings, "{args:?}: {output:?}");
    }

    // Stacked boards have one line about the bell, under the last, naming the station
    // of the train it rang for: both the L at Bedford Av and the earlier one at Union Sq
    // rang, and the one due soonest is named.
    let args = ["commute", "-w", "--bell", "3"];
    let mut watching = Watching::start_sized(&args, Some(config), 80, 40);
    watching.wait_until(|output| output.contains("updated "));
    let (code, output, stderr) = watching.signal("-INT");
    assert_eq!(code, Some(0), "{stderr}");
    let lines = plain_lines(&output);
    let bell: Vec<&String> = lines
        .iter()
        .filter(|line| line.starts_with("Bell "))
        .collect();
    assert_eq!(
        bell,
        ["Bell rang just now! The L to 8 Av is due at Bedford Av in 3 min"],
        "{lines:?}"
    );
    let last_header = lines
        .iter()
        .rposition(|line| line.starts_with("14 St-Union Sq"))
        .unwrap();
    let at = lines
        .iter()
        .position(|line| line.starts_with("Bell "))
        .unwrap();
    assert!(at > last_header, "{lines:?}");
}

/// #40: on a terminal, the board's footer says where the bell stands, frame by frame:
/// uptown Ls at Bedford Av with 2 minutes' walk and `--bell 1`, from five minutes after
/// the saved feeds' time, when the train at 11:35:38 is 6 minutes away, 3 from ringing;
/// three minutes on, it rings; two more, it's still coming; two more, 17 seconds past
/// its time, the board still shows it, as now; half a minute more, it has left, and
/// the next, 4 minutes away, will ring in 1. Only the second frame rings.
#[test]
fn bell_status_line() {
    let now = snapshot_now();
    let sequence = Sequence {
        dirs: vec![fixtures().to_owned()],
        times: vec![now + 300, now + 480, now + 600, now + 720, now + 750],
        temporary: Vec::new(),
    };
    let args = [
        "bedford av",
        "-d",
        "up",
        "--walk",
        "2",
        "--bell",
        "1",
        "-w",
        "--interval",
        "10",
        "--no-alerts",
    ];
    let mut watching = Watching::start_on(&args, None, 80, 24, sequence);
    watching.wait_within(Duration::from_secs(120), |output| {
        output.contains("That train has left.")
    });
    let (code, output, stderr) = watching.signal("-INT");
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(stderr, "");
    let frames: Vec<String> = output.split("\r\x1b[J").map(without_escapes).collect();
    let expected = [
        "Bell in 3 min, for the L to 8 Av",
        "Bell rang just now! The L to 8 Av is due in 3 min",
        "Bell rang 2 min ago! The L to 8 Av is due in 1 min",
        "Bell rang 4 min ago! The L to 8 Av is due now",
        "Bell rang 4 min ago! That train has left. Next bell in 1 min.",
    ];
    for (frame, line) in frames.iter().zip(expected) {
        assert!(
            frame.contains(&format!("\n{line}\r\n")),
            "{line:?} in {frame:?}"
        );
    }
    assert_eq!(
        frames_ringing(&output)[..5],
        [false, true, false, false, false]
    );
}
