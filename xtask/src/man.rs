//! `cargo xtask man <dir>`: writes the man page, `subway.1`, for release archives and
//! package managers that install man pages from files.
//!
//! It's one page for the whole tool, as most command-line tools have, rather than
//! `clap_mangen`'s default of one page per subcommand. Most of it comes from the
//! command-line definitions, the same text as `--help`:
//!
//! - NAME, SYNOPSIS and OPTIONS are `clap_mangen`'s sections for `subway` itself.
//! - DESCRIPTION is the rest of the top-level long help, with `code` spans in bold.
//! - COMMANDS has a subsection per command, `fav`'s included: its usage line, long
//!   help and examples as in `--help`, and its arguments and options from
//!   `clap_mangen`.
//! - EXAMPLES is the top-level help's examples.
//!
//! ENVIRONMENT, FILES, EXIT STATUS and SEE ALSO have no counterpart in `--help`, so
//! their text is here. Keep them in step with the book (docs/src) when behavior
//! changes.
//!
//! The page is dated from `SOURCE_DATE_EPOCH` if it's set, as reproducible builds
//! expect, and otherwise today, in UTC.

use std::io;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, ensure};
use clap::CommandFactory as _;
use clap_mangen::Man;
use jiff::Timestamp;
use roff::{Inline, Roff, bold, italic, roman};

/// The page's file name: `subway` in section 1, user commands.
const FILE_NAME: &str = "subway.1";

/// The project's home page.
const HOME_PAGE: &str = "https://github.com/ghaliomar/subway-cli";

/// The user guide, the book built from `docs/src`.
const BOOK: &str = "https://ghaliomar.com/subway-cli/";

/// The ENVIRONMENT section: each variable and what it does.
const ENVIRONMENT: &[(&str, &str)] = &[
    (
        "NO_COLOR",
        "Set to anything but an empty string to turn colors off. Colors are also off \
         when the output isn't a terminal. Without colors, dimmed times, such as those \
         of the trains --walk says you can't walk to in time, look like the others; \
         the board's header still says the walking time (\"6 min walk\"), and a \
         train that may not come still has its ? after its time.",
    ),
    (
        "COLORTERM",
        "truecolor or 24bit turns on 24-bit color. Otherwise colors are mapped to the \
         nearest of the standard 256, except in a Windows console that understands ANSI \
         codes, which gets 24-bit color.",
    ),
    (
        "COLUMNS",
        "The width to fit the output to, as a whole number, when it isn't going to a \
         terminal; a terminal's own width comes first. Without either, the width of the \
         terminal on stderr or stdin is used, or else 80 columns.",
    ),
    (
        "XDG_CONFIG_HOME",
        "On macOS and Linux, where the config file goes: \
         $XDG_CONFIG_HOME/subway/config.toml. Unset or empty means ~/.config.",
    ),
    (
        "APPDATA",
        r"On Windows, where the config file goes: %APPDATA%\subway\config.toml.",
    ),
];

/// The FILES section: each file and what it holds.
const FILES: &[(&str, &str)] = &[
    (
        "~/.config/subway/config.toml",
        "Favorites and settings, on macOS and Linux (see XDG_CONFIG_HOME). It's TOML, \
         with one [favorites.<name>] table per favorite: station (a stop ID or a station \
         name), name (for people to read), lines (a list), direction (N or S, or any \
         word -d accepts; leave it out for both) and walk (the minutes it takes to walk \
         to the platform, 0 to 60, like --walk). A favorite of several stations lists \
         them instead, as [[favorites.<name>.stations]] tables with the same keys, each \
         with its own walk; if it has both, the list wins. A line that doesn't exist, a \
         walk out of range, or a stations entry without a station gets a note on stderr \
         and is left out. An optional [settings] \
         table sets the defaults of some options, which the command line overrides: \
         window (like \
         --window), interval (like --interval) and alerts (false is like --no-alerts), \
         the last two for subway follow too; \
         and default, the favorite that subway without a station shows, which subway fav \
         default sets. A key that isn't a setting, or a setting with a bad value, gets a \
         note on stderr and is ignored: the built-in default applies, or for default, \
         there's no default favorite. subway fav add, subway fav rm \
         and subway fav default rewrite the file, keeping everything else in it but \
         comments. If the file can't be read or isn't \
         valid TOML, showing a station's trains or alerts, or following a train, goes \
         on without favorites or settings, after a note on stderr; subway fav stops.",
    ),
    (
        r"%APPDATA%\subway\config.toml",
        "Favorites and settings, on Windows, in the same format.",
    ),
];

/// The EXIT STATUS section: each code and what it means.
const EXIT_STATUS: &[(&str, &str)] = &[
    ("0", "Success, including stopping --watch with Ctrl-C."),
    (
        "1",
        "No station matched, the MTA's feeds couldn't be reached, subway fav couldn't \
         read or write the config file, subway \
         fav rm --station was given a station the favorite doesn't have or its last one, \
         the default favorite isn't there or is hidden by a command or a stop ID, subway \
         follow found \
         no train to follow at the station, or the trip given with --trip isn't in the \
         MTA's feeds.",
    ),
    (
        "2",
        "A usage error, such as an unknown option or a bad value, options without a \
         station when there's no default favorite, a favorite's name that's empty, a \
         command's name or a stop ID, starts with - or has a character that doesn't show \
         as itself, --walk with a favorite of several \
         stations, --bell without one direction at each station, -d in subway alerts \
         without a station, a favorite or -l, subway fav rm --station with a station the favorite has more than \
         once and no -l to pick one, subway follow at a station without -l or -d where \
         it has several lines or trains both ways or with a favorite of several \
         stations, a --trip that isn't a trip ID, or a station name that matches \
         several stations. \
         subway with no arguments and no default favorite prints the help and exits 2 \
         too.",
    ),
];

/// Writes the man page into `out_dir`, creating it if needed, and returns its path.
pub fn run(out_dir: &Path) -> anyhow::Result<PathBuf> {
    std::fs::create_dir_all(out_dir)
        .with_context(|| format!("couldn't create {}", out_dir.display()))?;
    let path = out_dir.join(FILE_NAME);
    std::fs::write(&path, render()?)
        .with_context(|| format!("couldn't write {}", path.display()))?;
    println!("Wrote {}", path.display());
    Ok(path)
}

/// The man page, as roff source.
fn render() -> anyhow::Result<String> {
    let mut cli = subway::cli::Cli::command();
    // Building fills in what the help adds, such as -h, and each subcommand's full
    // name ("subway fav add") for its synopsis.
    cli.build();
    let man = Man::new(cli.clone())
        .title("SUBWAY")
        .date(date()?)
        .manual("User Commands");

    let mut page = preamble();
    page += &rendered(|w| man.render_title(w))?;
    page += &rendered(|w| man.render_name_section(w))?;
    page += &rendered(|w| man.render_synopsis_section(w))?;

    let mut roff = Roff::new();
    roff.control("SH", ["DESCRIPTION"]);
    // The first paragraph is the short description, already in NAME.
    let description = help_text(cli.get_long_about());
    let description = description.split_once("\n\n").map_or("", |(_, rest)| rest);
    paragraphs(&mut roff, description);
    page += &body(&roff);

    page += &rendered(|w| man.render_options_section(w))?;

    page += &body(Roff::new().control("SH", ["COMMANDS"]));
    for command in subcommands(&cli) {
        page += &command_section(command)?;
    }

    let mut roff = Roff::new();
    if let Some(after_help) = cli.get_after_help() {
        roff.control("SH", ["EXAMPLES"]);
        examples(&mut roff, &after_help.to_string(), false)?;
    }
    definitions(&mut roff, "ENVIRONMENT", ENVIRONMENT, bold);
    definitions(&mut roff, "FILES", FILES, italic);
    definitions(&mut roff, "EXIT STATUS", EXIT_STATUS, roman);
    roff.control("SH", ["SEE ALSO"]);
    roff.text([roman(format!(
        "The user guide, with every command, option, setting and JSON field: {BOOK}"
    ))]);
    roff.control("PP", []);
    roff.text([roman(format!(
        "The project's home page, with the source and the issue tracker: {HOME_PAGE}"
    ))]);
    roff.control("PP", []);
    roff.text([roman(
        "Train times and service alerts come from the MTA's realtime feeds, and station \
         data from the MTA's open data (https://www.mta.info/developers). subway isn't \
         affiliated with or endorsed by the MTA.",
    )]);
    page += &body(&roff);
    Ok(page)
}

/// A subsection for `command`, followed by one for each of its own subcommands.
fn command_section(command: &clap::Command) -> anyhow::Result<String> {
    let name = command.get_bin_name().unwrap_or(command.get_name());

    let mut roff = Roff::new();
    roff.control("SS", [name]);
    // The usage line from --help, which shows option values and repeated arguments
    // the way the options below do. A command with several forms has a line for each,
    // which --help pads to follow "Usage: ", so each is trimmed and gets a line break
    // of its own here.
    let usage = command.clone().render_usage().to_string();
    let usage = usage.strip_prefix("Usage: ").unwrap_or(&usage);
    for (index, form) in usage.lines().map(str::trim).enumerate() {
        if index > 0 {
            roff.control("br", []);
        }
        match form.strip_prefix(name) {
            Some(rest) => roff.text([bold(name), roman(rest)]),
            None => roff.text([roman(form)]),
        };
    }
    roff.control("PP", []);
    paragraphs(
        &mut roff,
        &help_text(command.get_long_about().or(command.get_about())),
    );
    let mut section = body(&roff);

    let man = Man::new(command.clone());
    section += without_heading(&rendered(|w| man.render_options_section(w))?)?;
    if let Some(after_help) = command.get_after_help() {
        let mut roff = Roff::new();
        roff.control("PP", []);
        examples(&mut roff, &after_help.to_string(), true)?;
        section += &body(&roff);
    }

    for subcommand in subcommands(command) {
        section += &command_section(subcommand)?;
    }
    Ok(section)
}

/// The page's date, YYYY-MM-DD: from `SOURCE_DATE_EPOCH` (Unix seconds) if it's set,
/// otherwise today, in UTC.
fn date() -> anyhow::Result<String> {
    let now = match std::env::var("SOURCE_DATE_EPOCH") {
        Ok(seconds) => {
            let seconds = seconds
                .trim()
                .parse()
                .context("SOURCE_DATE_EPOCH isn't a whole number of seconds")?;
            Timestamp::from_second(seconds).context("SOURCE_DATE_EPOCH is out of range")?
        }
        Err(_) => Timestamp::now(),
    };
    Ok(now.strftime("%Y-%m-%d").to_string())
}

/// `command`'s subcommands, leaving out `clap`'s `help`, which only prints what this
/// page already says.
fn subcommands(command: &clap::Command) -> impl Iterator<Item = &clap::Command> {
    command
        .get_subcommands()
        .filter(|subcommand| subcommand.get_name() != "help" && !subcommand.is_hide_set())
}

/// Help text as plain text, or nothing if there is none.
fn help_text(text: Option<&clap::builder::StyledStr>) -> String {
    text.map_or_default(ToString::to_string)
}

/// Adds `text`'s paragraphs, which are separated by blank lines, with `code` spans in
/// bold. The first paragraph starts where the text is, so a caller that needs a
/// paragraph break before it adds one.
fn paragraphs(roff: &mut Roff, text: &str) {
    let paragraphs = text.split("\n\n").filter(|p| !p.trim().is_empty());
    for (i, paragraph) in paragraphs.enumerate() {
        let words = paragraph.split_whitespace().collect::<Vec<_>>().join(" ");
        let inlines: Vec<Inline> = words
            .split('`')
            .enumerate()
            .map(|(i, part)| if i % 2 == 1 { bold(part) } else { roman(part) })
            .collect();
        if i > 0 {
            roff.control("PP", []);
        }
        roff.text(inlines);
    }
}

/// Adds an `after_help` block of examples: its "Examples:" line if `label` is set,
/// then its example commands, indented and line for line, as in `--help`.
fn examples(roff: &mut Roff, after_help: &str, label: bool) -> anyhow::Result<()> {
    let mut lines = after_help.lines();
    let first = lines.next().unwrap_or_default();
    ensure!(
        first == "Examples:",
        "expected examples in the after-help, found {first:?}"
    );
    if label {
        roff.text([roman(first)]);
    }
    roff.control("RS", ["4"]);
    roff.control("nf", []);
    for line in lines {
        roff.text([roman(line.trim_start())]);
    }
    roff.control("fi", []);
    roff.control("RE", []);
    Ok(())
}

/// Adds a section titled `title` that lists `entries` as terms, in `style`, each with
/// its description.
fn definitions(
    roff: &mut Roff,
    title: &str,
    entries: &[(&'static str, &'static str)],
    style: fn(&'static str) -> Inline,
) {
    roff.control("SH", [title]);
    for &(term, description) in entries {
        roff.control("TP", []);
        roff.text([style(term)]);
        roff.text([roman(description)]);
    }
}

/// What `roff` writes before any content: definitions that every rendered piece
/// starts with, which the page needs only once.
fn preamble() -> String {
    Roff::new().render()
}

/// `roff` rendered, without the [`preamble`].
fn body(roff: &Roff) -> String {
    let text = roff.render();
    text.strip_prefix(&preamble()).unwrap_or(&text).to_owned()
}

/// A section rendered by `clap_mangen`, without the [`preamble`].
fn rendered(write: impl FnOnce(&mut Vec<u8>) -> io::Result<()>) -> anyhow::Result<String> {
    let mut buffer = Vec::new();
    write(&mut buffer)?;
    let text = String::from_utf8(buffer)?;
    let preamble = preamble();
    let text = text
        .strip_prefix(&preamble)
        .context("clap_mangen's output didn't start with roff's preamble")?;
    Ok(text.to_owned())
}

/// A `clap_mangen` section without its `.SH` heading line, to go under a subsection
/// heading of the page's own.
fn without_heading(section: &str) -> anyhow::Result<&str> {
    let (heading, rest) = section.split_once('\n').unwrap_or((section, ""));
    ensure!(
        heading.starts_with(".SH "),
        "expected a section heading, found {heading:?}"
    );
    Ok(rest)
}
