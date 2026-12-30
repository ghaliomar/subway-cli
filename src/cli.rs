//! The command line: commands and options (CLI-1 to CLI-7, CLI-11), and the routing
//! that makes `show` the default command (CLI-2), and `subway` alone show the default
//! favorite, if there is one, rather than the help (CLI-3).
//!
//! The definitions use `clap`'s derive API. Their doc comments are the `--help` text,
//! so they're written for users: the first paragraph is the short help (`-h`), and
//! the rest is added for `--help`.
//!
//! Station names are several words without quotes: `subway union sq`. The words are
//! collected as a list and joined with single spaces (CLI-4).

use std::ffi::{OsStr, OsString};

use clap::{Args, CommandFactory as _, FromArgMatches as _, Parser, Subcommand};

use crate::arrivals::{EXPRESS_ROUTES, feed_trip_id, is_line, line_names};
use crate::config::Settings;
use crate::direction::{self, Direction};
use crate::stations::{MAX_QUERY, query_too_long, routes};

/// NYC Subway arrivals and service alerts in your terminal.
///
/// Run `subway <station or favorite>` to see the next trains at a station, as in
/// `subway union sq`. Station names don't need quotes, and can be abbreviated or a
/// little misspelled.
///
/// That's the `show` command, which runs whenever the first word isn't another
/// command: `subway union sq -l L` is short for `subway show union sq -l L`. See
/// `subway help show` for its options.
///
/// Make a favorite the default with `subway fav default home`, and `subway` alone
/// shows it; its options work without a station too, as in `subway -w`.
#[derive(Debug, Parser)]
#[command(
    name = "subway",
    // Not the executable's file name, which is `subway.exe` on Windows.
    bin_name = "subway",
    version,
    subcommand_required = true,
    arg_required_else_help = true,
    // `show` is the default command (CLI-2), so say how to use it without the name. The
    // station is optional, since a default favorite can stand in for it.
    override_usage = "subway [STATION]...\n       subway <COMMAND>",
    after_help = "\
Examples:
  subway union sq                 Trains at 14 St-Union Sq
  subway bedford av -l L -d up    Only L trains, towards Manhattan
  subway alerts -l 4,5,6          Service alerts for the 4, 5 and 6
  subway follow bedford av -d up  Follow the next L towards Manhattan
  subway search 86 st             Find a station, its stop ID and accessibility
  subway fav add home bedford av  Save a favorite, then run `subway home`"
)]
pub struct Cli {
    /// What to do.
    #[command(subcommand)]
    pub command: Command,
}

/// The commands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Show upcoming trains at a station
    ///
    /// The board lists the next trains in each direction, in minutes from now, under
    /// that direction's platform signs, followed by the service alerts that affect
    /// them. The station can be a name, a stop ID from `subway search`, or a favorite,
    /// whose name comes before a station's; a stop ID always means its station. Where a
    /// name fits several stations, -l picks the one its lines stop at, as in `subway
    /// bergen st -l F`; if they stop at several, those are listed.
    /// A favorite's saved lines, direction and walking time apply unless -l, -d or
    /// --walk is given. A favorite of several stations shows a board for each, one
    /// above the other, with their alerts under the last; -l and -d apply to all of
    /// them, and --walk to none, since each has its own walking time.
    ///
    /// Without a station, it shows the default favorite, which `subway fav default`
    /// sets; without one of those either, it's an error.
    ///
    /// This is the default command: `subway union sq` means `subway show union sq`.
    #[command(after_help = "\
Examples:
  subway union sq                 Both directions, all lines
  subway 86 st lex -d down        Downtown at 86 St on the Lexington Av line
  subway bergen st -l F           The F at its Bergen St, not the 2 and 3's
  subway union sq -l 4,5,6 -w     The 4, 5 and 6, refreshing every 30 seconds
  subway bedford av --walk 6      Dim the trains due in under 6 minutes
  subway home -d up -w --bell 5   Ring the bell when a train is 5 minutes away
  subway home -d both             A favorite, in both directions
  subway -w                       The default favorite, refreshing
  subway union sq --json          The board as JSON, for scripts
  subway union sq --trips         Each train's trip ID")]
    Show(ShowArgs),

    /// Show service alerts in full for a station, lines, or everywhere
    ///
    /// Each alert comes with when it applies and the MTA's full description.
    ///
    /// For a station or favorite: the alerts that affect its lines, grouped into those
    /// at the station, those along whole lines, and those elsewhere on its lines. -l
    /// and -d narrow them to some lines and one direction; a favorite's saved lines and
    /// direction apply unless -l or -d is given. Where a name fits several stations, -l
    /// picks the one its lines stop at, as on the board. For a favorite of several
    /// stations, the alerts of all of them, each once.
    ///
    /// For lines given with -l alone: the alerts for those lines, line-wide ones first,
    /// then planned work and station changes.
    ///
    /// With neither: the disruptions under way across the system now, such as delays
    /// and suspensions. The default favorite doesn't apply here, only to `show`.
    ///
    /// With --upcoming: the alerts starting in the next 7 days instead, day by day, for
    /// planning ahead. Across the whole system by default; a station or favorite, or -l
    /// (with -d for one direction), narrows them in the same way.
    ///
    /// -d needs a station, a favorite or -l to narrow down: without one, it's a usage
    /// error, with --upcoming too. -d both narrows nothing, so it's accepted anywhere.
    #[command(after_help = "\
Examples:
  subway alerts                   Disruptions under way everywhere
  subway alerts -l L              Alerts for the L
  subway alerts 86 st lex         Alerts for 86 St on the Lexington Av line
  subway alerts home              Alerts for a favorite's lines and direction
  subway alerts --upcoming        Alerts starting in the next 7 days, everywhere
  subway alerts home --upcoming   The same for a favorite's lines and direction
  subway alerts -l L --json       Alerts for the L, as JSON")]
    Alerts(AlertsArgs),

    /// Follow one train along its trip
    ///
    /// Shows how long until the train is at your station and where it is now, stopped at
    /// a station or between two, as the MTA reports it, on the line of its stops: those
    /// it has left, as far as they're known, and those ahead, with the minutes until
    /// it's due at each, or at least that many, as in `3+`, once it's running late. A trip
    /// that has no train yet says so. The service alerts for its line and direction come
    /// under it.
    ///
    /// Pick the train at a station, a name, a stop ID or a favorite of one station,
    /// with -l and -d for its line and direction, which can be left out where the
    /// station has only one, or the favorite saves them, unless -l or -d gives others:
    /// the next one due there, or with --next, a later one. The station is marked `your
    /// stop`, and the view says when the next train like it is due there: under the track
    /// while yours is coming, and in place of where yours is once it has left, may not come
    /// or won't stop there. A favorite's walking time counts for that one only.
    ///
    /// Or pick it by its trip ID, with --trip, as `subway <station> --trips` shows it,
    /// or the `trip_id` of the board's JSON, and with a station before it, mark that one as
    /// your stop, as when the train is picked there.
    #[command(
        arg_required_else_help = true,
        override_usage = "subway follow <STATION>... [-l <LINE>] [-d <DIRECTION>] [OPTIONS]\n       \
                          subway follow [<STATION>...] --trip <TRIP_ID> [OPTIONS]",
        after_help = "\
Examples:
  subway follow union sq -l L -d down      The next ↓ L at 14 St-Union Sq
  subway follow bedford av -d up --next 2  The one after the next ↑ L at Bedford Av
  subway follow home                       The next train on the line and direction
                                           the favorite home saves
  subway follow --trip 068150_L..S         The train on that trip
  subway follow 1 av --trip 068150_L..S    The same, with 1 Av as your stop
  subway follow --trip 068150_L..S -w      Following it to the end of its trip
  subway follow home --all-stops           Every stop, however far from the train
  subway follow --trip 068150_L..S --json  The same, as JSON"
    )]
    Follow(FollowArgs),

    /// Find stations, their stop IDs and accessibility
    ///
    /// Lists up to 10 stations that match, best first, with their lines, borough and
    /// accessibility. Words can be abbreviated or a little misspelled; add a line or
    /// borough to narrow the list down. A stop ID from the list names exactly that
    /// station in any command.
    ///
    /// The Access column, from the MTA's station data, says one of: `accessible`;
    /// `↑ only` or `↓ only`, accessible for trains one way only (the arrows as on the
    /// board); `partial`; `no`; or `unknown`, when the MTA's data has a value its
    /// documentation doesn't list. Any of them can be followed by the MTA's notes, such as `↑ only
    /// (Uptown local only)`. When a station's platforms differ, it gives each word with
    /// the lines it's for, such as `accessible (N Q R W L), no (4 5 6)`.
    ///
    /// It shows how each station was built, not whether its elevators are working
    /// today, so every search says to check the MTA's elevator and escalator status
    /// before you travel.
    #[command(after_help = "\
Examples:
  subway search 86 st             All six stations named 86 St
  subway search 86 st lex         The 86 St on the Lexington Av line
  subway search bedford           Stations named after Bedford
  subway search bedford --json    The same, as JSON
  subway search 86 --accessible   The 86 Sts accessible on at least one line")]
    Search(SearchArgs),

    /// Manage favorite stations
    ///
    /// A favorite is a short name for a station, optionally limited to some lines and
    /// one direction, and with the minutes it takes you to walk to the platform:
    /// `subway home` instead of `subway bedford av -l L -d up --walk 6`. It can show
    /// several stations too, each with its own lines, direction and walking time:
    /// add one with `subway fav add <name> <station> --append`. One
    /// favorite can be the default, which `subway` alone shows. A favorite's name
    /// comes before a station's, but a stop ID always means its station. Favorites are
    /// kept in a config file; `subway fav list` shows where.
    #[command(
        subcommand,
        subcommand_required = true,
        arg_required_else_help = true,
        after_help = "\
Examples:
  subway fav add home bedford av -l L -d up
  subway home
  subway fav default home
  subway
  subway fav list
  subway fav rm home"
    )]
    Fav(FavCommand),

    /// Print a shell completion script
    ///
    /// The script completes subway's commands and options. Save it where your shell
    /// looks for completions, or load it from your shell's startup file. For zsh, the
    /// directory must be in `fpath` before `compinit` runs.
    #[command(after_help = "\
Examples:
  subway completions bash > ~/.local/share/bash-completion/completions/subway
  subway completions zsh > ~/.zfunc/_subway
  subway completions fish > ~/.config/fish/completions/subway.fish
  subway completions powershell >> $PROFILE
  subway completions elvish >> ~/.config/elvish/rc.elv")]
    Completions(CompletionsArgs),
}

/// The arguments of `completions`.
#[derive(Debug, Clone, Args)]
pub struct CompletionsArgs {
    /// The shell to complete for
    #[arg(value_name = "SHELL")]
    pub shell: clap_complete::Shell,
}

/// The `-l` and `-d` filters, which `show`, `alerts` and `fav add` share.
#[derive(Debug, Clone, Args)]
pub struct Filters {
    /// Only these lines (repeat, or comma-separate: -l 4,5,6)
    ///
    /// They also tell stations of the same name apart: `bergen st -l F` is the one
    /// where the F stops. Lines are routes as riders name them, in any case: 4, L, S
    /// for the shuttles, SIR for the Staten Island Railway. -l 6 includes the 6
    /// express; -l 6X (also 7X, FX) shows only the express. Alerts don't tell a route's
    /// express from its local, so for alerts, -l 6X means the 6.
    #[arg(
        short = 'l',
        long = "line",
        value_name = "LINES",
        value_parser = check_lines
    )]
    pub lines: Vec<String>,

    /// Only one direction: N/up or S/down (or both)
    ///
    /// Accepts n, up, north or uptown (↑ on the board); s, down, south or downtown
    /// (↓); or both; in any case. These are the MTA's railroad directions, which aren't
    /// always compass directions: north is uptown in Manhattan, but west on the L,
    /// towards 8 Av. The board labels each direction with its platform signs.
    #[arg(
        short = 'd',
        long = "direction",
        value_name = "DIRECTION",
        value_parser = parse_direction
    )]
    pub direction: Option<DirectionArg>,
}

impl Filters {
    /// The lines given with `-l`, one per item, as [`parse_lines`] gives them (CLI-5).
    /// Empty if `-l` wasn't given.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        parse_lines(&self.lines)
    }
}

/// A direction given with `-d`, as typed and as parsed (CLI-6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectionArg {
    /// The value as typed, for repeating it back, as in the board's hint at the full
    /// alerts command (CLI-12).
    pub typed: String,
    /// The direction, or `None` for both.
    pub direction: Option<Direction>,
}

/// The arguments of `show`.
#[derive(Debug, Clone, Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a flag of its own on the command line"
)]
pub struct ShowArgs {
    /// Station name, stop ID, or favorite; the default favorite if left out
    #[arg(value_name = "STATION")]
    pub station: Vec<String>,

    /// Lines and direction to show.
    #[command(flatten)]
    pub filters: Filters,

    /// Keep refreshing until Ctrl-C
    #[arg(short = 'w', long = "watch")]
    pub watch: bool,

    /// Seconds between refreshes with --watch (10 or more; default 30)
    ///
    /// The config file can set another default, as `interval = 15` in its `[settings]`
    /// table; `subway fav list` shows where the file is.
    #[arg(long = "interval", value_name = "SECONDS", value_parser = parse_interval)]
    pub interval: Option<u64>,

    /// How many minutes ahead to show (1 to 90; default 30)
    ///
    /// The config file can set another default, as `window = 20` in its `[settings]`
    /// table; `subway fav list` shows where the file is.
    #[arg(long = "window", value_name = "MINUTES", value_parser = parse_window)]
    pub window: Option<u32>,

    /// Minutes to walk to the platform; sooner trains are dimmed (0 to 60)
    ///
    /// Trains due in fewer minutes than this stay on the board, in case you run for
    /// it, but their times are dimmed, which only shows where there are colors; the
    /// board's header says the walking time either way ("6 min walk"). --window still
    /// counts from now. A favorite can save a walking time (`subway
    /// fav add home bedford av --walk 6`), which this overrides; 0 dims no more than
    /// usual (`now` and 1 always are), and turns a favorite's off. With a favorite of
    /// several stations, each has its own, so --walk is an error there. With --json,
    /// the board's `walk` gives it, and each train's `catchable` says whether it's due
    /// in this many minutes or more.
    #[arg(long = "walk", value_name = "MINUTES", value_parser = parse_walk)]
    pub walk: Option<u32>,

    /// With --watch, ring the terminal bell when a train gets this close (1 to 60)
    ///
    /// Rings once per train, when the minutes the board shows for it come down to
    /// this many, counted from when you have to leave: with a walking time (--walk, or
    /// the favorite's), --walk 6 --bell 2 rings for a train 8 minutes away. A train
    /// already that close when watching starts rings at once; one you can't walk to in
    /// time doesn't ring, nor one marked `?`, which may not come, until it's no longer
    /// marked. It looks beyond --window if it must. It needs one direction, from -d,
    /// the favorite, or a station at the end of a line, which shows one; -l narrows
    /// which trains count. A favorite of several stations needs one direction at each,
    /// and counts each station's walking time. The bell is written only when the
    /// output is a terminal, never to a pipe or a file, and --json can't be used with
    /// it. What it does is the terminal's choice: a sound, a flash, a notification or a
    /// mark on the window. On a terminal, a line under the trains says where it
    /// stands: counting down to the next train that will ring it, or when it rang, and
    /// whether that train has left.
    #[arg(
        long = "bell",
        value_name = "MINUTES",
        value_parser = parse_bell,
        conflicts_with = "json"
    )]
    pub bell: Option<u32>,

    /// Show service alerts under the board (the default, unless the config file says
    /// `alerts = false`)
    ///
    /// Overrides --no-alerts, and `alerts = false` in the config file's
    /// `[settings]` table.
    #[arg(long = "alerts", overrides_with = "no_alerts")]
    pub alerts: bool,

    /// Don't show service alerts under the board
    ///
    /// The config file can make this the default, as `alerts = false` in its
    /// `[settings]` table; `subway fav list` shows where the file is.
    #[arg(long = "no-alerts", overrides_with = "alerts")]
    pub no_alerts: bool,

    /// Show each train's trip ID, the MTA's name for its trip
    ///
    /// Each train gets a row of its own, with its trip ID after its time, or on the line
    /// below where it doesn't fit, as on a narrow terminal. IDs are shown whole, as the
    /// MTA gives them, such as `063100_6..S01R`. The JSON always has them, as `trip_id`.
    #[arg(long = "trips")]
    pub trips: bool,

    /// Print the board as JSON, for scripts
    ///
    /// One object on one line, without colors or fitting to the terminal. With --watch,
    /// one line per refresh (JSON Lines), never redrawn in place. Its fields are
    /// described at <https://ghaliomar.com/subway-cli/json.html>.
    /// Errors are still text on stderr.
    #[arg(long = "json")]
    pub json: bool,
}

impl ShowArgs {
    /// The station words joined with single spaces (CLI-4), or `None` if none were
    /// given, for the default favorite.
    #[must_use]
    pub fn query(&self) -> Option<String> {
        (!self.station.is_empty()).then(|| self.station.join(" "))
    }

    /// How many minutes ahead to show (CLI-11): `--window` if given, or else the
    /// config file's `settings`, or else [`DEFAULT_WINDOW`].
    #[must_use]
    pub fn window_minutes(&self, settings: &Settings) -> u32 {
        self.window.or(settings.window).unwrap_or(DEFAULT_WINDOW)
    }

    /// How many seconds apart to refresh with `--watch` (CLI-11): `--interval` if
    /// given, or else the config file's `settings`, or else [`DEFAULT_INTERVAL`].
    #[must_use]
    pub fn interval_seconds(&self, settings: &Settings) -> u64 {
        self.interval
            .or(settings.interval)
            .unwrap_or(DEFAULT_INTERVAL)
    }

    /// Whether to show alerts under the board (CLI-11): as the last of `--alerts` and
    /// `--no-alerts` says, if either was given, or else as the config file's
    /// `settings` say, or else yes.
    #[must_use]
    pub fn show_alerts(&self, settings: &Settings) -> bool {
        show_alerts(self.alerts, self.no_alerts, settings)
    }

    /// The command for the full list of the alerts the board shows (CLI-12), for its
    /// "+ N more" line: `subway alerts` with `station`, the station as typed or the
    /// default favorite's name, as a command line should give it (a favorite's name
    /// with a space quoted for the shell, say), then `-l` with the lines given, if any,
    /// joined by commas, then `-d` with the direction as typed, if given; or the station
    /// last, if it needs `--` before it ([`with_options`]).
    ///
    /// ```
    /// use clap::Parser as _;
    /// use subway::cli::{Cli, Command};
    ///
    /// let cli = Cli::parse_from(["subway", "show", "union", "sq", "-l", "4", "-l", "q", "-d", "Up"]);
    /// let Command::Show(args) = cli.command else { unreachable!() };
    /// assert_eq!(args.alerts_hint("union sq"), "subway alerts union sq -l 4,Q -d Up");
    /// ```
    #[must_use]
    pub fn alerts_hint(&self, station: &str) -> String {
        let mut options = String::new();
        let lines = self.filters.lines();
        if !lines.is_empty() {
            options.push_str(" -l ");
            options.push_str(&lines.join(","));
        }
        if let Some(direction) = &self.filters.direction {
            options.push_str(" -d ");
            options.push_str(&direction.typed);
        }
        with_options("subway alerts", station, &options)
    }
}

/// `command` with its `arguments` and then its `options`, which are empty or start with
/// a space, as a message suggests it. If the arguments start with `-- `, since one of
/// them would be read as an option otherwise, the options go before them, as nothing
/// after `--` is one.
///
/// ```
/// use subway::cli::with_options;
///
/// assert_eq!(
///     with_options("subway follow", "home", " -d up"),
///     "subway follow home -d up"
/// );
/// assert_eq!(
///     with_options("subway follow", "-- -x", " -d up"),
///     "subway follow -d up -- -x"
/// );
/// ```
#[must_use]
pub fn with_options(command: &str, arguments: &str, options: &str) -> String {
    if arguments.starts_with("-- ") {
        format!("{command}{options} {arguments}")
    } else {
        format!("{command} {arguments}{options}")
    }
}

/// Whether to show alerts, given whether `--alerts` and `--no-alerts` apply, of which
/// at most one does, the last given: as it says, or with neither, as the config file's
/// `settings` say, or else yes.
fn show_alerts(alerts: bool, no_alerts: bool, settings: &Settings) -> bool {
    if alerts {
        true
    } else if no_alerts {
        false
    } else {
        settings.alerts.unwrap_or(true)
    }
}

/// The arguments of `alerts`.
#[derive(Debug, Clone, Args)]
pub struct AlertsArgs {
    /// Station name, stop ID, or favorite (optional)
    #[arg(value_name = "STATION")]
    pub station: Vec<String>,

    /// Lines and direction to show alerts for.
    #[command(flatten)]
    pub filters: Filters,

    /// List the alerts starting in the coming days instead
    ///
    /// Lists every alert with a period starting in the next 7 days (or --days) that
    /// isn't under way yet, under the day it next starts, in New York time, in order of
    /// that start. An alert that recurs is listed once, at its next start, with the
    /// MTA's words for when it applies.
    #[arg(long = "upcoming")]
    pub upcoming: bool,

    /// How many days ahead --upcoming looks (1 to 30)
    #[arg(
        long = "days",
        value_name = "DAYS",
        default_value_t = DEFAULT_DAYS,
        value_parser = parse_days,
        requires = "upcoming"
    )]
    pub days: u32,

    /// Print the alerts as JSON, for scripts
    ///
    /// One object on one line, without colors or fitting to the terminal. Its fields
    /// are described at <https://ghaliomar.com/subway-cli/json.html>.
    /// Errors are still text on stderr.
    #[arg(long = "json")]
    pub json: bool,
}

impl AlertsArgs {
    /// The station words joined with single spaces (CLI-4), or `None` if none were
    /// given.
    #[must_use]
    pub fn query(&self) -> Option<String> {
        (!self.station.is_empty()).then(|| self.station.join(" "))
    }
}

/// The arguments of `follow`: a station, with the train's line and direction, or a
/// trip ID, with a station or not.
#[derive(Debug, Clone, Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a flag of its own on the command line"
)]
pub struct FollowArgs {
    /// Station name, stop ID, or favorite of one station, to pick the train at, or with
    /// --trip, to mark as your stop
    #[arg(value_name = "STATION", required_unless_present = "trip")]
    pub station: Vec<String>,

    /// The train's line, such as L, or 6X for the 6 express
    ///
    /// Needed where more than one line stops at the station. It also tells stations of
    /// the same name apart: `bergen st -l F` is the one where the F stops. Lines are
    /// named as for `subway <station> -l`.
    #[arg(
        short = 'l',
        long = "line",
        value_name = "LINE",
        value_parser = check_lines,
        conflicts_with = "trip"
    )]
    pub lines: Vec<String>,

    /// The train's direction: N/up or S/down
    ///
    /// Needed where trains leave the station both ways. Takes the words
    /// `subway <station> -d` takes; both picks no direction.
    #[arg(
        short = 'd',
        long = "direction",
        value_name = "DIRECTION",
        value_parser = parse_direction,
        conflicts_with = "trip"
    )]
    pub direction: Option<DirectionArg>,

    /// Which train to follow, counting from the next one due (1 to 10; default 1)
    ///
    /// --next 2 is the one after the next, among the trains on that line and in that
    /// direction due at the station in the next three hours that haven't left it yet.
    #[arg(
        long = "next",
        value_name = "N",
        default_value_t = 1,
        hide_default_value = true,
        value_parser = parse_next,
        conflicts_with = "trip"
    )]
    pub next: u32,

    /// Follow the train on this trip, rather than pick it at the station
    ///
    /// The MTA's ID for the trip, exactly as `subway <station> --trips` shows it, or
    /// as the `trip_id` of the board's JSON. With a station, as in `subway follow 635 --trip
    /// 068150_L..S`, that station is your stop, as when the train is picked there, if the trip
    /// stops there; -l, -d and --next don't go with it, as the trip says which train it is.
    #[arg(long = "trip", value_name = "TRIP_ID", value_parser = parse_trip_id)]
    pub trip: Option<String>,

    /// Keep following until the trip ends or skips your stop, or Ctrl-C
    ///
    /// Follows it past your station until the trip ends, or until the train is sent
    /// where it won't stop at your station, then leaves the last view on the screen. It
    /// refreshes every --interval seconds, or else as often as the config file's
    /// `interval` setting says, or else every 30. A trip the MTA renames, as it sometimes
    /// does, is followed under its new ID, as is a new train found to continue it, or the
    /// trip in another line's feed. One that goes missing is shown where it was last seen
    /// for up to 5 minutes, with when it was expected at your station, in case it comes
    /// back or a train takes over, then watching ends. It never switches to another train:
    /// once yours has left your station, the view gives the command that follows the next.
    #[arg(short = 'w', long = "watch")]
    pub watch: bool,

    /// Seconds between refreshes with --watch (10 or more; default 30)
    ///
    /// The config file can set another default, as `interval = 15` in its `[settings]`
    /// table, as for a board's --watch.
    #[arg(long = "interval", value_name = "SECONDS", value_parser = parse_interval)]
    pub interval: Option<u64>,

    /// Show every stop, even those far from the train
    ///
    /// Without this, stops far from both the train and the station it was picked at are
    /// left out. With it, every stop ahead of the train is shown, and every stop it's
    /// known to have left. The JSON always has them all.
    #[arg(long = "all-stops")]
    pub all_stops: bool,

    /// Show service alerts under the train (the default, unless the config file says
    /// `alerts = false`)
    ///
    /// Overrides --no-alerts, and `alerts = false` in the config file's
    /// `[settings]` table.
    #[arg(long = "alerts", overrides_with = "no_alerts")]
    pub alerts: bool,

    /// Don't show service alerts under the train
    ///
    /// The config file can make this the default, as `alerts = false` in its
    /// `[settings]` table, as for a board.
    #[arg(long = "no-alerts", overrides_with = "alerts")]
    pub no_alerts: bool,

    /// Print the trip as JSON, for scripts
    ///
    /// One object on one line, without colors or fitting to the terminal. With
    /// --watch, one line per refresh (JSON Lines). Its fields are described at
    /// <https://ghaliomar.com/subway-cli/json.html>. Errors are still text on
    /// stderr.
    #[arg(long = "json")]
    pub json: bool,
}

impl FollowArgs {
    /// The station words joined with single spaces (CLI-4), or `None` for a trip ID alone.
    #[must_use]
    pub fn query(&self) -> Option<String> {
        (!self.station.is_empty()).then(|| self.station.join(" "))
    }

    /// How many seconds apart to refresh with `--watch` (CLI-11): `--interval` if
    /// given, or else the config file's `settings`, or else [`DEFAULT_INTERVAL`], as
    /// for a board.
    #[must_use]
    pub fn interval_seconds(&self, settings: &Settings) -> u64 {
        self.interval
            .or(settings.interval)
            .unwrap_or(DEFAULT_INTERVAL)
    }

    /// Whether to show alerts under the train (CLI-11): as `--alerts` or `--no-alerts`
    /// says, or else as the config file's `settings` say, or else yes, as for a board.
    #[must_use]
    pub fn show_alerts(&self, settings: &Settings) -> bool {
        show_alerts(self.alerts, self.no_alerts, settings)
    }
}

/// The arguments of `search`.
#[derive(Debug, Clone, Args)]
pub struct SearchArgs {
    /// Words to search for
    #[arg(required = true, value_name = "WORDS")]
    pub words: Vec<String>,

    /// List only stations accessible on at least one line
    ///
    /// For riders who need step-free access: stations with a platform that's
    /// accessible, even in one direction only or partly, as the table's Access column
    /// says.
    #[arg(long = "accessible")]
    pub accessible: bool,

    /// Print the stations as JSON, for scripts
    ///
    /// One object on one line, without colors or fitting to the terminal. Its fields
    /// are described at <https://ghaliomar.com/subway-cli/json.html>.
    /// Errors are still text on stderr.
    #[arg(long = "json")]
    pub json: bool,
}

impl SearchArgs {
    /// The words joined with single spaces (CLI-4).
    #[must_use]
    pub fn query(&self) -> String {
        self.words.join(" ")
    }
}

/// The `fav` subcommands.
#[derive(Debug, Clone, Subcommand)]
pub enum FavCommand {
    /// Save a station under a short name
    ///
    /// Optionally with only some lines (-l), one direction (-d) and the minutes it
    /// takes you to walk to the platform (--walk), which then apply whenever the
    /// favorite is used. The station can be a name or a stop ID, but not another
    /// favorite; where a name fits several stations, -l picks the one its lines stop
    /// at, as on the board. Saving under a name that's taken replaces that favorite
    /// whole: lines, a direction or a walking time it had are dropped unless given
    /// again.
    ///
    /// With --append, the station is added to the favorite instead, which then shows
    /// it after its other stations, each with its own lines, direction and walking
    /// time; if it has the station with the same lines, that entry is replaced.
    ///
    /// Names are saved in lowercase, and can't be one of subway's commands: show,
    /// alerts, follow, search, fav, completions or help. Nor can they be a stop ID, such
    /// as L08, which always means its station, start with -, or have characters that
    /// don't show as themselves: control characters, line breaks, bidi controls,
    /// invisible characters such as a zero-width space, or spaces other than the plain
    /// one. A station's name is fine, after a note: `subway <name>` then shows the
    /// favorite, and the station is still there by its stop ID.
    #[command(after_help = "\
Examples:
  subway fav add home bedford av -d up
  subway fav add work union sq -l 4,5,6
  subway fav add home bedford av --walk 6
  subway fav add commute bedford av -l L --walk 6
  subway fav add commute nassau av -l G --append")]
    Add(FavAddArgs),

    /// Remove a favorite, or one of its stations
    ///
    /// The name can be typed in any case. With --station, only that station is removed
    /// from the favorite, which keeps its others. The words that saved the station find
    /// it, with or without the lines it was saved with, and so does its stop ID; if they
    /// could mean several of the favorite's stations, those are listed, to pick one.
    #[command(after_help = "\
Examples:
  subway fav rm work
  subway fav rm commute --station nassau av
  subway fav rm usq --station union sq -l L")]
    Rm(FavRmArgs),

    /// List favorites
    ///
    /// Shows each favorite's station, lines, direction and walking time, if any, sorted
    /// by name, and then where the config file is. A favorite of several stations has
    /// a row for each. The default favorite is marked.
    #[command(after_help = "\
Examples:
  subway fav list
  subway fav list --json")]
    List(FavListArgs),

    /// Make a favorite the default, which `subway` alone shows
    ///
    /// With a default, `subway` without a station shows that favorite, and show's
    /// options work on their own: `subway -w`, `subway -d up`. Without one, `subway`
    /// alone prints the help. The name can be typed in any case. The default is kept in
    /// the config file's `[settings]` table, as `default = "home"`; removing the
    /// favorite with `subway fav rm` clears it.
    #[command(after_help = "\
Examples:
  subway fav default home
  subway fav default --clear")]
    Default(FavDefaultArgs),
}

/// The arguments of `fav add`.
#[derive(Debug, Clone, Args)]
pub struct FavAddArgs {
    /// Name to call it by, e.g. home
    #[arg(value_name = "NAME")]
    pub name: String,

    /// Station name or stop ID
    #[arg(required = true, value_name = "STATION")]
    pub station: Vec<String>,

    /// Lines and direction to save with the favorite.
    #[command(flatten)]
    pub filters: Filters,

    /// Minutes to walk to the platform, saved to dim sooner trains (0 to 60)
    ///
    /// Saved with the favorite as `walk = 6`: whenever it's shown, trains due in fewer
    /// minutes are dimmed, as with show's --walk, which overrides it. 0 saves none.
    /// With --append, it's this station's walking time; each station has its own.
    #[arg(long = "walk", value_name = "MINUTES", value_parser = parse_walk)]
    pub walk: Option<u32>,

    /// Add the station to the favorite, rather than replace the favorite
    ///
    /// The favorite then shows this station after its others, with the lines,
    /// direction and walking time given here, even if it has the station already with
    /// other lines. If it has the station with the same lines (or neither has any),
    /// that entry is updated instead: replaced whole, in its place, so its direction
    /// and walking time are dropped unless given again, as in `subway fav add commute
    /// bedford av -l L -d up --walk 8 --append`. A name that fits several stations,
    /// one of which is the favorite's, means that one. Without a favorite of that
    /// name, it's saved as without --append.
    #[arg(long = "append")]
    pub append: bool,
}

impl FavAddArgs {
    /// The station words joined with single spaces (CLI-4).
    #[must_use]
    pub fn query(&self) -> String {
        self.station.join(" ")
    }
}

/// The arguments of `fav list`.
#[derive(Debug, Clone, Args)]
pub struct FavListArgs {
    /// Print the favorites as JSON, for scripts
    ///
    /// One object on one line, without colors or fitting to the terminal. Its fields
    /// are described at <https://ghaliomar.com/subway-cli/json.html>.
    /// Errors are still text on stderr.
    #[arg(long = "json")]
    pub json: bool,
}

/// The arguments of `fav rm`.
#[derive(Debug, Clone, Args)]
pub struct FavRmArgs {
    /// Favorite to remove
    #[arg(value_name = "NAME")]
    pub name: String,

    /// Remove only this station from the favorite (a name or a stop ID)
    ///
    /// The favorite keeps its other stations. Its last station can't be removed this
    /// way: remove the favorite instead. If the favorite has the station more than
    /// once, with other lines, pick the one to remove with -l.
    #[arg(long = "station", value_name = "STATION", num_args = 1..)]
    pub station: Vec<String>,

    /// With --station, remove the station's entry with exactly these lines
    ///
    /// For a favorite that has the station more than once, with other lines, such as
    /// Union Sq's 4, 5 and 6 and its L: the lines in any order, as its board shows
    /// them, leaving out saved lines that don't exist; -l '' for an entry without
    /// lines.
    #[arg(
        short = 'l',
        long = "line",
        value_name = "LINES",
        value_parser = check_lines,
        requires = "station"
    )]
    pub lines: Vec<String>,
}

impl FavRmArgs {
    /// The `--station` words joined with single spaces (CLI-4), or `None` if it wasn't
    /// given.
    #[must_use]
    pub fn station_query(&self) -> Option<String> {
        (!self.station.is_empty()).then(|| self.station.join(" "))
    }

    /// The lines given with `-l`, as [`parse_lines`] gives them, or `None` if `-l`
    /// wasn't given; `-l ''` gives none, for an entry without lines.
    #[must_use]
    pub fn lines(&self) -> Option<Vec<String>> {
        (!self.lines.is_empty()).then(|| parse_lines(&self.lines))
    }
}

/// The arguments of `fav default`: a name, or `--clear`.
#[derive(Debug, Clone, Args)]
pub struct FavDefaultArgs {
    /// Favorite to make the default
    #[arg(
        value_name = "NAME",
        required_unless_present = "clear",
        conflicts_with = "clear"
    )]
    pub name: Option<String>,

    /// Clear the default, so `subway` alone prints the help again
    #[arg(long = "clear")]
    pub clear: bool,
}

/// The hint for a direction that isn't one of the words `-d` accepts (CLI-6).
pub const DIRECTION_HINT: &str = "use N/up, S/down or both";

/// Parses a `-d` value (CLI-6), for `clap`. An unknown word is a usage error, which
/// `clap` reports with [`DIRECTION_HINT`].
///
/// ```
/// use subway::cli::parse_direction;
/// use subway::direction::Direction;
///
/// assert_eq!(parse_direction("Up").unwrap().direction, Some(Direction::North));
/// assert_eq!(parse_direction("Up").unwrap().typed, "Up");
/// assert_eq!(parse_direction("both").unwrap().direction, None);
/// assert_eq!(parse_direction("sideways").unwrap_err(), "use N/up, S/down or both");
/// ```
///
/// # Errors
///
/// [`DIRECTION_HINT`] for a word that isn't a direction.
pub fn parse_direction(value: &str) -> Result<DirectionArg, String> {
    let direction = direction::parse(value).map_err(|_| DIRECTION_HINT.to_owned())?;
    Ok(DirectionArg {
        typed: value.to_owned(),
        direction,
    })
}

/// Splits `-l` values into lines (CLI-5), as [`line_names`] does: each value can hold
/// several, separated by commas or whitespace, and each is named as riders name it, so
/// `gs` is the S and `fx` is `FX`, the F express. Empty items and repeats are dropped.
///
/// ```
/// use subway::cli::parse_lines;
///
/// let values = ["4,5".to_owned(), "q w".to_owned(), "l".to_owned()];
/// assert_eq!(parse_lines(&values), ["4", "5", "Q", "W", "L"]);
/// assert_eq!(parse_lines(&["fx,gs,s".to_owned()]), ["FX", "S"]);
/// ```
#[must_use]
pub fn parse_lines(values: &[String]) -> Vec<String> {
    line_names(values.iter().map(String::as_str))
}

/// Checks a `-l` value (CLI-5), for `clap`: every line in it must be a subway line
/// ([`is_line`]). One that isn't is a usage error, which `clap` reports with
/// [`unknown_lines_message`]. The value is kept as given; [`parse_lines`] splits it.
///
/// ```
/// use subway::cli::check_lines;
///
/// assert_eq!(check_lines("4, fx").unwrap(), "4, fx");
/// assert!(check_lines("4,ax").unwrap_err().starts_with("AX isn't a line;"));
/// ```
///
/// # Errors
///
/// [`unknown_lines_message`], for the lines that aren't subway lines.
pub fn check_lines(value: &str) -> Result<String, String> {
    let unknown: Vec<String> = line_names([value])
        .into_iter()
        .filter(|line| !is_line(line))
        .collect();
    if unknown.is_empty() {
        Ok(value.to_owned())
    } else {
        Err(unknown_lines_message(&unknown))
    }
}

/// Says that `lines` aren't subway lines, and which are (CLI-5), as `clap` ends its
/// "invalid value" error: "AX isn't a line; use 1 2 3 … SIR, or 6X 7X FX for an
/// express only".
///
/// ```
/// use subway::cli::unknown_lines_message;
///
/// let message = unknown_lines_message(&["AX".to_owned(), "QQ".to_owned()]);
/// assert!(message.starts_with("AX, QQ aren't lines; use 1 2 3 4 5 6 7 A "));
/// assert!(message.ends_with(" W Z SIR, or 6X 7X FX for an express only"));
/// ```
#[must_use]
pub fn unknown_lines_message(lines: &[String]) -> String {
    let expresses: Vec<String> = EXPRESS_ROUTES.iter().map(|r| format!("{r}X")).collect();
    let what = match lines {
        [line] => format!("{line} isn't a line"),
        _ => format!("{} aren't lines", lines.join(", ")),
    };
    format!(
        "{what}; use {}, or {} for an express only",
        routes().join(" "),
        expresses.join(" ")
    )
}

/// How many seconds apart `--watch` refreshes, without `--interval` or a setting: about
/// as often as the MTA updates its feeds.
pub const DEFAULT_INTERVAL: u64 = 30;

/// The shortest `--interval`, in seconds: refreshing more often wouldn't show
/// anything new, because the MTA updates its feeds about every 30 seconds.
pub const MIN_INTERVAL: u64 = 10;

/// How many minutes ahead the board looks, without `--window` or a setting.
pub const DEFAULT_WINDOW: u32 = 30;

/// The longest `--window`, in minutes. The MTA's feeds rarely predict further ahead
/// than this.
pub const MAX_WINDOW: u32 = 90;

/// The longest walking time `--walk` takes, in minutes: an hour, as far ahead as a
/// board usually looks.
pub const MAX_WALK: u32 = 60;

/// The most minutes ahead `--bell` can ring, counted from when the rider has to leave:
/// an hour, as for [`MAX_WALK`].
pub const MAX_BELL: u32 = 60;

/// How many days ahead `subway alerts --upcoming` looks by default: a week, enough to
/// plan the coming weekend whatever the day.
const DEFAULT_DAYS: u32 = 7;

/// The most days ahead `--days` can look. The MTA posts planned work about two weeks
/// ahead, so a month covers everything it has published.
const MAX_DAYS: u32 = 30;

/// Parses a `--days` value: a whole number of days from 1 to [`MAX_DAYS`].
fn parse_days(value: &str) -> Result<u32, String> {
    match value.parse::<u32>() {
        Ok(days) if (1..=MAX_DAYS).contains(&days) => Ok(days),
        _ => Err(format!("use a whole number of days from 1 to {MAX_DAYS}")),
    }
}

/// Parses an `--interval` value: a whole number of seconds, at least
/// [`MIN_INTERVAL`].
fn parse_interval(value: &str) -> Result<u64, String> {
    match value.parse::<u64>() {
        Ok(seconds) if seconds >= MIN_INTERVAL => Ok(seconds),
        _ => Err(format!(
            "use a whole number of seconds, {MIN_INTERVAL} or more"
        )),
    }
}

/// Parses a `--window` value: a whole number of minutes from 1 to [`MAX_WINDOW`].
fn parse_window(value: &str) -> Result<u32, String> {
    match value.parse::<u32>() {
        Ok(minutes) if (1..=MAX_WINDOW).contains(&minutes) => Ok(minutes),
        _ => Err(format!(
            "use a whole number of minutes from 1 to {MAX_WINDOW}"
        )),
    }
}

/// The latest train `subway follow --next` can pick, counting from the next one.
pub const MAX_NEXT: u32 = 10;

/// Parses a `--next` value: a whole number from 1 to [`MAX_NEXT`].
fn parse_next(value: &str) -> Result<u32, String> {
    match value.parse::<u32>() {
        Ok(next) if (1..=MAX_NEXT).contains(&next) => Ok(next),
        _ => Err(format!("use a whole number from 1 to {MAX_NEXT}")),
    }
}

/// Parses a `--trip` value: a trip ID as a feed may give one
/// ([`feed_trip_id`]), 1 to 64 printable ASCII characters. Anything else names no
/// trip, so it's a usage error rather than a trip that isn't found.
///
/// ```
/// use subway::cli::parse_trip_id;
///
/// assert_eq!(parse_trip_id("066150_L..S").unwrap(), "066150_L..S");
/// assert!(parse_trip_id("066150 L..S").is_err());
/// assert!(parse_trip_id("").is_err());
/// ```
///
/// # Errors
///
/// A hint at what it takes, for `clap`'s usage error.
pub fn parse_trip_id(value: &str) -> Result<String, String> {
    feed_trip_id(value).map(str::to_owned).ok_or_else(|| {
        "use a trip ID as `subway <station> --trips` shows it: 1 to 64 printable ASCII \
         characters, without spaces"
            .to_owned()
    })
}

/// Parses a `--walk` value: a whole number of minutes from 0 to [`MAX_WALK`].
///
/// ```
/// use subway::cli::parse_walk;
///
/// assert_eq!(parse_walk("6"), Ok(6));
/// assert_eq!(parse_walk("0"), Ok(0));
/// assert_eq!(parse_walk("61").unwrap_err(), "use a whole number of minutes from 0 to 60");
/// ```
///
/// # Errors
///
/// A hint at what it takes, for `clap`'s usage error, for anything else.
pub fn parse_walk(value: &str) -> Result<u32, String> {
    match value.parse::<u32>() {
        Ok(minutes) if minutes <= MAX_WALK => Ok(minutes),
        _ => Err(format!(
            "use a whole number of minutes from 0 to {MAX_WALK}"
        )),
    }
}

/// Parses a `--bell` value: a whole number of minutes from 1 to [`MAX_BELL`]. Not 0:
/// the board's minutes are rounded down, so a train shows each number for a minute,
/// and a bell for one number only could fall between two refreshes.
///
/// ```
/// use subway::cli::parse_bell;
///
/// assert_eq!(parse_bell("5"), Ok(5));
/// assert_eq!(parse_bell("0").unwrap_err(), "use a whole number of minutes from 1 to 60");
/// assert!(parse_bell("61").is_err());
/// ```
///
/// # Errors
///
/// A hint at what it takes, for `clap`'s usage error, for anything else.
pub fn parse_bell(value: &str) -> Result<u32, String> {
    match value.parse::<u32>() {
        Ok(minutes) if (1..=MAX_BELL).contains(&minutes) => Ok(minutes),
        _ => Err(format!(
            "use a whole number of minutes from 1 to {MAX_BELL}"
        )),
    }
}

/// Flags that belong to `subway` itself rather than to `show` (CLI-2).
const TOP_LEVEL_FLAGS: [&str; 4] = ["-h", "--help", "-V", "--version"];

/// The names of the subcommands, including `clap`'s `help` (CLI-2).
#[must_use]
pub fn subcommand_names() -> Vec<String> {
    let mut command = Cli::command();
    command.build();
    command
        .get_subcommands()
        .map(|subcommand| subcommand.get_name().to_owned())
        .collect()
}

/// Makes `show` the default command (CLI-2): if the first argument after the
/// program name isn't a subcommand or one of `subway`'s own flags, `show` is inserted
/// before it. So `subway union sq` means `subway show union sq`, and `subway -l L
/// bedford av` means `subway show -l L bedford av`.
///
/// `clap` has no default subcommand, so this rewrites the arguments before parsing.
/// No arguments at all are left alone, for [`parse`] to decide between the help and
/// the default favorite (CLI-3).
///
/// ```
/// use subway::cli::route_default;
///
/// let routed = route_default(["subway", "union", "sq"].map(Into::into));
/// assert_eq!(routed, ["subway", "show", "union", "sq"]);
/// let routed = route_default(["subway", "search", "union"].map(Into::into));
/// assert_eq!(routed, ["subway", "search", "union"]);
/// ```
#[must_use]
pub fn route_default(args: impl IntoIterator<Item = OsString>) -> Vec<OsString> {
    let mut args: Vec<OsString> = args.into_iter().collect();
    if let Some(first) = args.get(1)
        && !is_top_level(first)
    {
        args.insert(1, OsString::from("show"));
    }
    args
}

/// Whether `arg` is a subcommand or one of `subway`'s own flags.
fn is_top_level(arg: &OsStr) -> bool {
    let Some(arg) = arg.to_str() else {
        return false;
    };
    TOP_LEVEL_FLAGS.contains(&arg) || subcommand_names().iter().any(|name| name == arg)
}

/// Parses the program's arguments, `show` being the default command
/// ([`route_default`]). Help is wrapped to `help_width` columns.
///
/// No arguments at all mean `show`, for the default favorite, if `has_default` says
/// there may be one, and otherwise the help (CLI-3), so a first run looks as it always
/// has. `clap` can't decide that itself: it would need the config file. So
/// `has_default` is called only then, and the config file isn't read for anything
/// else. Options without a station always go to `show`, which shows the default
/// favorite or says there's none.
///
/// # Errors
///
/// `clap`'s error for a usage error, and also for `--help` and `--version`, whose
/// [kind](clap::Error::kind) says so; its message is the help or version text.
///
/// # Panics
///
/// If the error for a station's words that are too long can't find the subcommand that
/// was used. It looks for it only once `find_subcommand` has, so this can't happen.
pub fn parse(
    args: impl IntoIterator<Item = OsString>,
    help_width: usize,
    has_default: impl FnOnce() -> bool,
) -> Result<Cli, clap::Error> {
    let mut command = Cli::command().term_width(help_width);
    let mut args = route_default(args);
    if args.len() == 1 && has_default() {
        args.push(OsString::from("show"));
    }
    let matches = command.try_get_matches_from_mut(args)?;
    let cli = Cli::from_arg_matches(&matches).map_err(|error| error.format(&mut command))?;
    // The limit is on the words together. A value parser sees only one at a time
    // and would repeat the whole value in its error.
    let query = match &cli.command {
        Command::Show(args) => args.query(),
        Command::Alerts(args) => args.query(),
        Command::Follow(args) => args.query(),
        Command::Search(args) => Some(args.query()),
        Command::Fav(FavCommand::Add(args)) => Some(args.query()),
        Command::Fav(FavCommand::Rm(args)) => args.station_query(),
        Command::Fav(_) | Command::Completions(_) => None,
    };
    if query.as_deref().is_some_and(query_too_long) {
        let mut active = &mut command;
        let mut current = &matches;
        while let Some((name, sub_matches)) = current.subcommand() {
            if active.find_subcommand(name).is_some() {
                active = active
                    .find_subcommand_mut(name)
                    .expect("subcommand existence was just checked");
                current = sub_matches;
            } else {
                break;
            }
        }
        return Err(active.error(
            clap::error::ErrorKind::ValueValidation,
            format!(
                "use at most {MAX_QUERY} characters for a station, counting the spaces between \
                 words"
            ),
        ));
    }
    Ok(cli)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::RESERVED_NAMES;

    /// Parses `args` (without the program name) at 80 columns, with no default
    /// favorite.
    fn parse_args(args: &[&str]) -> Result<Cli, clap::Error> {
        parse_with_default(args, false)
    }

    /// Parses `args` (without the program name) at 80 columns, where the config file
    /// names a default favorite if `has_default`. Whether it does is asked only for no
    /// arguments at all.
    fn parse_with_default(args: &[&str], has_default: bool) -> Result<Cli, clap::Error> {
        let asked = std::cell::Cell::new(false);
        let parsed = {
            let args = std::iter::once("subway").chain(args.iter().copied());
            parse(args.map(OsString::from), 80, || {
                asked.set(true);
                has_default
            })
        };
        assert_eq!(asked.get(), args.is_empty(), "{args:?}");
        parsed
    }

    /// The `show` arguments for `args`, which must parse to `show`.
    fn show(args: &[&str]) -> ShowArgs {
        match parse_args(args).unwrap().command {
            Command::Show(show) => show,
            other => panic!("not show: {other:?}"),
        }
    }

    /// `clap`'s own checks of the definitions.
    #[test]
    fn definitions_are_consistent() {
        Cli::command().debug_assert();
    }

    /// CLI-2, CFG-4: the subcommands are exactly the names a favorite can't have,
    /// since `subway <name>` would run the command.
    #[test]
    fn subcommands_are_reserved_names() {
        let mut names = subcommand_names();
        names.sort();
        let mut reserved = RESERVED_NAMES.map(str::to_owned).to_vec();
        reserved.sort();
        assert_eq!(names, reserved);
    }

    /// CLI-2: anything but a subcommand or a top-level flag goes to `show`.
    #[test]
    fn default_command() {
        let routed = |args: &[&str]| -> Vec<String> {
            let args = std::iter::once("subway").chain(args.iter().copied());
            route_default(args.map(OsString::from))
                .into_iter()
                .map(|arg| arg.into_string().unwrap())
                .collect()
        };
        assert_eq!(routed(&["union", "sq"]), ["subway", "show", "union", "sq"]);
        assert_eq!(
            routed(&["-l", "L", "bedford", "av"]),
            ["subway", "show", "-l", "L", "bedford", "av"]
        );
        assert_eq!(routed(&["home"]), ["subway", "show", "home"]);
        assert_eq!(routed(&["Search", "x"]), ["subway", "show", "Search", "x"]);
        for first in [
            "show",
            "alerts",
            "follow",
            "search",
            "fav",
            "completions",
            "help",
        ] {
            assert_eq!(routed(&[first, "x"]), ["subway", first, "x"]);
        }
        for flag in TOP_LEVEL_FLAGS {
            assert_eq!(routed(&[flag]), ["subway", flag]);
        }
        assert_eq!(routed(&[]), ["subway"]);
    }

    /// CLI-2, CLI-4: `subway union sq` shows the station "union sq", and options can
    /// come before or after the station.
    #[test]
    fn show_by_default() {
        assert_eq!(show(&["union", "sq"]).query().as_deref(), Some("union sq"));
        assert_eq!(show(&["union sq"]).query().as_deref(), Some("union sq"));
        let args = show(&["-l", "L", "bedford", "av", "-d", "up"]);
        assert_eq!(args.query().as_deref(), Some("bedford av"));
        assert_eq!(args.filters.lines(), ["L"]);
        assert_eq!(
            args.filters.direction.unwrap().direction,
            Some(Direction::North)
        );
    }

    /// CLI-4: even a query longer than the system lets a process receive gives a
    /// short usage error, without the query itself, and prints the subcommand's usage.
    #[test]
    fn long_station_query_isnt_repeated() {
        let query = "x".repeat(50_000);
        let Err(error) = parse_args(&[&query, "-l", "F"]) else {
            panic!("accepted a 50,000-character query");
        };
        assert_eq!(error.exit_code(), 2);
        assert!(error.to_string().len() < 300);

        let long = "x".repeat(MAX_QUERY + 1);
        let Err(search_err) = parse_args(&["search", &long]) else {
            panic!("accepted a long search query");
        };
        assert_eq!(search_err.exit_code(), 2);
        assert!(search_err.to_string().contains("Usage: subway search"));

        let Err(fav_add_err) = parse_args(&["fav", "add", "home", &long]) else {
            panic!("accepted a long fav add station");
        };
        assert_eq!(fav_add_err.exit_code(), 2);
        assert!(fav_add_err.to_string().contains("Usage: subway fav add"));
    }

    /// CLI-5: `-l` can be repeated, and takes commas or spaces.
    #[test]
    fn lines() {
        assert_eq!(show(&["x", "-l", "4,5,6"]).filters.lines(), ["4", "5", "6"]);
        assert_eq!(
            show(&["x", "-l", "4", "-l", "5"]).filters.lines(),
            ["4", "5"]
        );
        assert_eq!(
            show(&["x", "--line", "n q", "-l", "r,,w,"]).filters.lines(),
            ["N", "Q", "R", "W"]
        );
        assert_eq!(show(&["x"]).filters.lines(), Vec::<String>::new());
        assert_eq!(parse_lines(&[" 6 ,\tsir ".to_owned()]), ["6", "SIR"]);
    }

    /// CLI-5: feed route IDs are the routes riders know, but an express stays one, and
    /// a line named twice is kept once.
    #[test]
    fn lines_by_feed_id() {
        assert_eq!(show(&["x", "-l", "fx"]).filters.lines(), ["FX"]);
        assert_eq!(show(&["x", "-l", "6X,7x"]).filters.lines(), ["6X", "7X"]);
        assert_eq!(
            show(&["x", "-l", "gs,fs,h,si"]).filters.lines(),
            ["S", "SIR"]
        );
        assert_eq!(
            show(&["x", "-l", "f,fx", "-l", "F,FX"]).filters.lines(),
            ["F", "FX"]
        );
    }

    /// CLI-5: a line that isn't a subway line is a usage error naming it and the lines
    /// there are, whatever command takes `-l` and wherever it is in the value: an
    /// express of a route without one, a made-up route, a typo, a non-ASCII letter.
    #[test]
    fn unknown_lines_are_usage_errors() {
        for (args, named) in [
            (&["x", "-l", "4,ax"][..], "AX isn't a line;"),
            (&["x", "-l", "1x"], "1X isn't a line;"),
            (&["x", "-l", "SX"], "SX isn't a line;"),
            (&["x", "-l", "T"], "T isn't a line;"),
            (&["x", "-l", "ß"], "ß isn't a line;"),
            (&["x", "-l", "L", "-l", "x foo"], "X, FOO aren't lines;"),
            (&["alerts", "-l", "qq"], "QQ isn't a line;"),
            (
                &["fav", "add", "home", "x", "-l", "6,7,zz"],
                "ZZ isn't a line;",
            ),
        ] {
            let error = parse_args(args).unwrap_err();
            assert_eq!(error.kind(), clap::error::ErrorKind::ValueValidation);
            assert_eq!(error.exit_code(), 2, "{args:?}");
            let message = error.to_string();
            assert!(message.contains(named), "{message}");
            assert!(
                message.contains(
                    "; use 1 2 3 4 5 6 7 A B C D E F G J L M N Q R S W Z SIR, \
                     or 6X 7X FX for an express only"
                ),
                "{message}"
            );
        }
        // Empty items, as before, are no lines rather than unknown ones.
        assert_eq!(
            show(&["x", "-l", ",, "]).filters.lines(),
            Vec::<String>::new()
        );
    }

    /// CLI-6: `-d` takes the direction words in any case; anything else is a usage
    /// error with a hint.
    #[test]
    fn directions() {
        let direction = |word| show(&["x", "-d", word]).filters.direction.unwrap();
        assert_eq!(direction("UPTOWN").direction, Some(Direction::North));
        assert_eq!(direction("s").direction, Some(Direction::South));
        assert_eq!(direction("Both").direction, None);
        assert_eq!(direction("Both").typed, "Both");
        assert!(show(&["x"]).filters.direction.is_none());

        let error = parse_args(&["x", "-d", "sideways"]).unwrap_err();
        assert_eq!(error.kind(), clap::error::ErrorKind::ValueValidation);
        assert_eq!(error.exit_code(), 2);
        assert!(error.to_string().contains(DIRECTION_HINT), "{error}");
    }

    /// CLI-11: the defaults and limits of `show`'s other options.
    #[test]
    fn show_options() {
        let none = Settings::default();
        let args = show(&["x"]);
        assert!(!args.watch);
        assert_eq!(args.interval, None);
        assert_eq!(args.window, None);
        assert_eq!(args.interval_seconds(&none), 30);
        assert_eq!(args.window_minutes(&none), 30);
        assert!(args.show_alerts(&none));
        assert!(!args.json);
        assert!(!args.trips);
        assert_eq!(args.walk, None);
        assert_eq!(args.bell, None);
        assert!(show(&["x", "--json", "-w"]).json);
        assert!(show(&["--trips", "x"]).trips);
        assert!(show(&["--json", "x"]).json);

        let args = show(&["x", "-w", "--interval", "10", "--window", "90"]);
        assert!(args.watch);
        assert_eq!(args.interval_seconds(&none), 10);
        assert_eq!(args.window_minutes(&none), 90);
        assert_eq!(show(&["x", "--window", "1"]).window_minutes(&none), 1);
        assert_eq!(show(&["x", "--walk", "6"]).walk, Some(6));
        assert_eq!(show(&["x", "--walk", "0"]).walk, Some(0));
        assert_eq!(show(&["--walk", "60", "x"]).walk, Some(60));
        assert_eq!(show(&["x", "-w", "--bell", "5"]).bell, Some(5));
        assert_eq!(show(&["--bell", "1", "--watch", "x"]).bell, Some(1));
        assert_eq!(show(&["x", "-w", "--bell", "60"]).bell, Some(60));

        assert!(!show(&["x", "--no-alerts"]).show_alerts(&none));
        assert!(show(&["x", "--no-alerts", "--alerts"]).show_alerts(&none));
        assert!(!show(&["x", "--alerts", "--no-alerts"]).show_alerts(&none));

        for bad in [
            &["x", "--interval", "9"][..],
            &["x", "--interval", "ten"],
            &["x", "--window", "0"],
            &["x", "--window", "91"],
            &["x", "--window", "-5"],
            &["x", "--walk", "61"],
            &["x", "--walk", "-1"],
            &["x", "--walk", "6.5"],
            &["x", "--walk", "six"],
            &["x", "--walk", ""],
            &["x", "-w", "--bell", "0"],
            &["x", "-w", "--bell", "61"],
            &["x", "-w", "--bell", "five"],
            &["x", "-w", "--bell", "-1"],
            &["x", "-w", "--json", "--bell", "5"],
        ] {
            let error = parse_args(bad).unwrap_err();
            assert_eq!(error.exit_code(), 2, "{bad:?}");
        }
        // --bell never rings in JSON. Without --watch, `show` says it needs it.
        assert_eq!(show(&["x", "--bell", "5"]).bell, Some(5));
        let error = parse_args(&["x", "-w", "--json", "--bell", "5"]).unwrap_err();
        assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict);
        let error = parse_args(&["x", "--walk", "90"]).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("use a whole number of minutes from 0 to 60"),
            "{error}"
        );
    }

    /// CLI-11: an option given on the command line wins over the config
    /// file's setting, which wins over the built-in default, in every combination.
    #[test]
    fn settings_precedence() {
        let settings = |window, interval, alerts| Settings {
            window,
            interval,
            alerts,
            default: None,
        };
        for (flags, setting, expected) in [
            (&[][..], None, 30),
            (&[], Some(5), 5),
            (&["--window", "10"], None, 10),
            (&["--window", "10"], Some(5), 10),
        ] {
            let args = show(&[&["x"], flags].concat());
            assert_eq!(
                args.window_minutes(&settings(setting, None, None)),
                expected,
                "{flags:?} {setting:?}"
            );
        }
        for (flags, setting, expected) in [
            (&[][..], None, 30),
            (&[], Some(15), 15),
            (&["--interval", "20"], None, 20),
            (&["--interval", "20"], Some(15), 20),
        ] {
            let args = show(&[&["x", "-w"], flags].concat());
            assert_eq!(
                args.interval_seconds(&settings(None, setting, None)),
                expected,
                "{flags:?} {setting:?}"
            );
        }
        for (flags, by_setting) in [
            // What each setting, none, true or false, gives with these flags.
            (&[][..], [true, true, false]),
            (&["--alerts"], [true, true, true]),
            (&["--no-alerts"], [false, false, false]),
            (&["--no-alerts", "--alerts"], [true, true, true]),
            (&["--alerts", "--no-alerts"], [false, false, false]),
        ] {
            let args = show(&[&["x"], flags].concat());
            for (setting, expected) in [None, Some(true), Some(false)].into_iter().zip(by_setting) {
                assert_eq!(
                    args.show_alerts(&settings(None, None, setting)),
                    expected,
                    "{flags:?} {setting:?}"
                );
            }
        }
        // Each setting applies on its own.
        let all = settings(Some(5), Some(15), Some(false));
        let args = show(&["x", "--window", "10"]);
        assert_eq!(args.window_minutes(&all), 10);
        assert_eq!(args.interval_seconds(&all), 15);
        assert!(!args.show_alerts(&all));
    }

    /// CLI-11: `follow --watch` refreshes as `--interval` says, or else the config
    /// file's `interval` setting, or else every 30 seconds, as a board does.
    #[test]
    fn follow_interval() {
        let follow =
            |args: &[&str]| match parse_args(&[&["follow"], args].concat()).unwrap().command {
                Command::Follow(follow) => follow,
                other => panic!("not follow: {other:?}"),
            };
        let settings = |interval| Settings {
            interval,
            ..Settings::default()
        };
        let args = follow(&["--trip", "x_6..S", "-w"]);
        assert_eq!(args.interval_seconds(&settings(None)), 30);
        assert_eq!(args.interval_seconds(&settings(Some(15))), 15);
        let args = follow(&["--trip", "x_6..S", "-w", "--interval", "20"]);
        assert_eq!(args.interval_seconds(&settings(Some(15))), 20);
        assert!(parse_args(&["follow", "--trip", "x", "--interval", "9"]).is_err());
    }

    /// CLI-11: `follow` shows alerts as a board does: as the last of `--alerts` and
    /// `--no-alerts` says, or else the config file, or else yes.
    #[test]
    fn follow_alerts() {
        let shown = |flags: &[&str], alerts| {
            let args = [&["follow", "--trip", "x_6..S"], flags].concat();
            let Command::Follow(follow) = parse_args(&args).unwrap().command else {
                panic!("not follow");
            };
            follow.show_alerts(&Settings {
                alerts,
                ..Settings::default()
            })
        };
        assert!(shown(&[], None));
        assert!(!shown(&[], Some(false)));
        assert!(!shown(&["--no-alerts"], Some(true)));
        assert!(shown(&["--alerts"], Some(false)));
        assert!(shown(&["--no-alerts", "--alerts"], None));
        assert!(!shown(&["--alerts", "--no-alerts"], None));
    }

    /// CLI-11: `--help` says that each default can come from the config file.
    #[test]
    fn help_names_the_settings() {
        let help = Cli::command()
            .find_subcommand_mut("show")
            .unwrap()
            .render_long_help()
            .to_string();
        for setting in ["`window = 20`", "`interval = 15`", "`alerts = false`"] {
            assert!(help.contains(setting), "{setting}: {help}");
        }
    }

    /// CLI-12: the hint repeats the station and the options as typed, with `-l`
    /// values parsed.
    #[test]
    fn alerts_hint() {
        assert_eq!(
            show(&["union", "sq"]).alerts_hint("union sq"),
            "subway alerts union sq"
        );
        assert_eq!(
            show(&["86 st", "lex", "-l", "4 5", "-d", "DOWN"]).alerts_hint("86 st lex"),
            "subway alerts 86 st lex -l 4,5 -d DOWN"
        );
        assert_eq!(
            show(&["home", "-l", ","]).alerts_hint("home"),
            "subway alerts home"
        );
        // Without a station, the default favorite's name stands in for it.
        assert_eq!(
            show(&["-l", "L", "-d", "up"]).alerts_hint("home"),
            "subway alerts home -l L -d up"
        );
    }

    /// CLI-13: `alerts` takes an optional station, and `--json` anywhere.
    #[test]
    fn alerts_arguments() {
        let Command::Alerts(args) = parse_args(&["alerts"]).unwrap().command else {
            panic!("not alerts");
        };
        assert_eq!(args.query(), None);
        assert!(!args.json);
        let Command::Alerts(args) = parse_args(&["alerts", "86", "st", "-l", "6"])
            .unwrap()
            .command
        else {
            panic!("not alerts");
        };
        assert_eq!(args.query().as_deref(), Some("86 st"));
        assert_eq!(args.filters.lines(), ["6"]);
        let Command::Alerts(args) = parse_args(&["alerts", "--json", "86", "st"])
            .unwrap()
            .command
        else {
            panic!("not alerts");
        };
        assert_eq!(args.query().as_deref(), Some("86 st"));
        assert!(args.json);
        assert!(!args.upcoming);
    }

    /// `alerts --upcoming` looks 7 days ahead unless `--days` says otherwise, from 1 to
    /// 30; `--days` without `--upcoming` is a usage error, since it would do nothing.
    #[test]
    fn upcoming_arguments() {
        let alerts = |args: &[&str]| match parse_args(args).unwrap().command {
            Command::Alerts(args) => args,
            _ => panic!("not alerts"),
        };
        let args = alerts(&["alerts", "--upcoming"]);
        assert!(args.upcoming);
        assert_eq!(args.days, 7);
        let args = alerts(&["alerts", "home", "--days", "30", "--upcoming", "-l", "L"]);
        assert!(args.upcoming);
        assert_eq!(args.days, 30);
        assert_eq!(args.query().as_deref(), Some("home"));
        assert_eq!(alerts(&["alerts", "--upcoming", "--days=1"]).days, 1);
        for days in ["0", "31", "-1", "1.5", "seven", ""] {
            let days = format!("--days={days}");
            let error = parse_args(&["alerts", "--upcoming", &days]).unwrap_err();
            assert_eq!(
                error.kind(),
                clap::error::ErrorKind::ValueValidation,
                "{days}"
            );
            assert!(error.to_string().contains("from 1 to 30"), "{days}");
        }
        let error = parse_args(&["alerts", "--days", "3"]).unwrap_err();
        assert_eq!(
            error.kind(),
            clap::error::ErrorKind::MissingRequiredArgument
        );
        assert!(error.to_string().contains("--upcoming"));
        assert!(parse_args(&["show", "x", "--upcoming"]).is_err());
    }

    /// CLI-15, CLI-16, CLI-17, CLI-18: the other commands' arguments.
    #[test]
    fn other_commands() {
        let Command::Search(args) = parse_args(&["search", "86", "st"]).unwrap().command else {
            panic!("not search");
        };
        assert_eq!(args.query(), "86 st");
        assert!(!args.json);
        let Command::Search(args) = parse_args(&["search", "--json", "86", "st"])
            .unwrap()
            .command
        else {
            panic!("not search");
        };
        assert_eq!(args.query(), "86 st");
        assert!(args.json);

        let cli = parse_args(&["fav", "add", "Home", "bedford", "av", "-d", "up"]).unwrap();
        let Command::Fav(FavCommand::Add(args)) = cli.command else {
            panic!("not fav add");
        };
        assert_eq!(args.name, "Home");
        assert_eq!(args.query(), "bedford av");
        assert_eq!(args.walk, None);
        let cli = parse_args(&["fav", "add", "home", "bedford", "av", "--walk", "6"]).unwrap();
        let Command::Fav(FavCommand::Add(args)) = cli.command else {
            panic!("not fav add");
        };
        assert_eq!((args.query().as_str(), args.walk), ("bedford av", Some(6)));
        for bad in ["61", "six", "-1"] {
            let error = parse_args(&["fav", "add", "home", "bedford", "--walk", bad]).unwrap_err();
            assert_eq!(error.exit_code(), 2, "{bad}");
        }

        let cli = parse_args(&["fav", "rm", "home"]).unwrap();
        assert!(matches!(cli.command, Command::Fav(FavCommand::Rm(args)) if args.name == "home"));
        let cli = parse_args(&["fav", "list"]).unwrap();
        assert!(matches!(cli.command, Command::Fav(FavCommand::List(args)) if !args.json));
        let cli = parse_args(&["fav", "list", "--json"]).unwrap();
        assert!(matches!(cli.command, Command::Fav(FavCommand::List(args)) if args.json));

        let cli = parse_args(&["fav", "default", "Home"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Fav(FavCommand::Default(args)) if args.name.as_deref() == Some("Home") && !args.clear
        ));
        let cli = parse_args(&["fav", "default", "--clear"]).unwrap();
        assert!(matches!(
            cli.command,
            Command::Fav(FavCommand::Default(args)) if args.name.is_none() && args.clear
        ));
        let error = parse_args(&["fav", "default", "home", "--clear"]).unwrap_err();
        assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict);
        assert_eq!(error.exit_code(), 2);
    }

    /// CLI-7: `completions` takes one of the shells `clap_complete` supports.
    #[test]
    fn completions() {
        use clap_complete::Shell;

        for (name, shell) in [
            ("bash", Shell::Bash),
            ("zsh", Shell::Zsh),
            ("fish", Shell::Fish),
            ("powershell", Shell::PowerShell),
            ("elvish", Shell::Elvish),
        ] {
            let cli = parse_args(&["completions", name]).unwrap();
            assert!(
                matches!(cli.command, Command::Completions(ref args) if args.shell == shell),
                "{name}"
            );
        }
        let error = parse_args(&["completions", "tcsh"]).unwrap_err();
        assert_eq!(error.kind(), clap::error::ErrorKind::InvalidValue);
    }

    /// CLI-3: no arguments asks for help, as a usage error, without a default
    /// favorite; so does `fav` alone, with one or not.
    #[test]
    fn help_without_arguments() {
        for (args, has_default) in [(&[][..], false), (&["fav"], false), (&["fav"], true)] {
            let error = parse_with_default(args, has_default).unwrap_err();
            assert_eq!(
                error.kind(),
                clap::error::ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand,
                "{args:?}"
            );
            assert_eq!(error.exit_code(), 2);
        }
    }

    /// CLI-3: with a default favorite, no arguments mean `show` without a station,
    /// which shows it; options alone, or `show` alone, mean `show` without a station
    /// either way, and `show` decides whether there's a default to show. A station is
    /// shown as usual, default or not.
    #[test]
    fn show_without_a_station() {
        let station = |args: &[&str], has_default| match parse_with_default(args, has_default)
            .unwrap()
            .command
        {
            Command::Show(show) => show.query(),
            other => panic!("not show: {other:?}"),
        };
        assert_eq!(station(&[], true), None);
        for has_default in [false, true] {
            for args in [
                &["-w"][..],
                &["-d", "up"],
                &["-l", "L"],
                &["--json"],
                &["--window", "10", "--no-alerts"],
                &["show"],
                &["show", "-l", "L"],
            ] {
                assert_eq!(station(args, has_default), None, "{args:?}");
            }
            assert_eq!(
                station(&["union", "sq", "-w"], has_default).as_deref(),
                Some("union sq")
            );
            assert_eq!(
                station(&["show", "home"], has_default).as_deref(),
                Some("home")
            );
        }
        let args = show(&["-l", "L", "-d", "up", "-w"]);
        assert_eq!(args.filters.lines(), ["L"]);
        assert!(args.watch);
        // `alerts` without a station is still the whole system, default or not.
        let alerts = parse_with_default(&["alerts"], true).unwrap();
        assert!(matches!(alerts.command, Command::Alerts(args) if args.query().is_none()));
    }

    /// CLI-7: `-V` and `--version` print the version.
    #[test]
    fn version() {
        for flag in ["-V", "--version"] {
            let error = parse_args(&[flag]).unwrap_err();
            assert_eq!(error.kind(), clap::error::ErrorKind::DisplayVersion);
            assert_eq!(
                error.to_string(),
                format!("subway {}\n", env!("CARGO_PKG_VERSION"))
            );
        }
    }

    /// CLI-4, CLI-15, CLI-16, CLI-17: commands that need words, a station or a name
    /// say so. (`show` without a station is for the default favorite.)
    #[test]
    fn missing_arguments() {
        for args in [
            &["search"][..],
            &["fav", "add", "home"],
            &["fav", "rm"],
            &["fav", "default"],
        ] {
            let error = parse_args(args).unwrap_err();
            assert_eq!(
                error.kind(),
                clap::error::ErrorKind::MissingRequiredArgument,
                "{args:?}"
            );
            assert_eq!(error.exit_code(), 2);
        }
    }
}
