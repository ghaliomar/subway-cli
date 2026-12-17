# subway-cli

NYC Subway arrivals and service alerts in your terminal. It works out of the box, with
no API keys or accounts required: `subway` reads the MTA's public realtime feeds. Name
a station and it shows the next trains in each direction, under the station's own
platform signs, followed by the service alerts that affect them. It runs on macOS,
Linux and Windows.

<p align="center">
  <img src="demo/demo.gif" width="800" alt="subway showing the next trains at 14 St-Union Sq, the six stations called 86 St, a favorite with only the 4, 5 and 6 trains, and the service alerts across the system">
</p>

```
$ subway union sq
14 St-Union Sq                                                  updated 11:23:55
↑ Uptown & Queens · 8 Av · Uptown & The Bronx
   4   Woodlawn                 now   7  15  25
   6   Pelham Bay Park          now   9  17  25
   N   Astoria-Ditmars Blvd     now  11  19
   L   8 Av                       2   6  10  18  23
   Q   96 St                      3   6  15  23  29
   R   Forest Hills-71 Av         4  10  29
   5   Eastchester-Dyre Av       18

↓ Downtown & Brooklyn · Brooklyn
   L   Canarsie-Rockaway Pkwy   now   4   9  13  18  22  27
   4   Crown Hts-Utica Av       now  18  28
   6   Brooklyn Bridge-City Ha…   1  10  18  24
   Q   Coney Island-Stillwell …   3  11  21  29
   N   Coney Island-Stillwell …   6  15  28
   R   Bay Ridge-95 St            7  20
   5   Bowling Green             12

⚠ Delays    Downtown  E   F   R  trains are running with delays while we conduct
            track maintenance in Queens.
• Reduced    5  runs every 20 minutes · Nov 14 - 15, Sat and Sun, days and
            evenings
• Reduced    6  runs every 8 minutes · Nov 14 - 15, Nov 21 - 22, Nov 28 - 29,
            Dec 5 - 6, and Dec 12 - 13, Sat and Sun, days and evenings
  + 6 more alerts on these lines · subway alerts union sq
```

In a terminal, each line's badge is in its official color.

## Install

| Channel | Command |
|---|---|
| Homebrew (macOS, Linux) | `brew install ghaliomar/tap/subway-cli` |
| Shell installer (macOS, Linux) | `curl --proto '=https' --tlsv1.2 -LsSf https://github.com/ghaliomar/subway-cli/releases/latest/download/subway-cli-installer.sh \| sh` |
| PowerShell installer (Windows) | `irm https://github.com/ghaliomar/subway-cli/releases/latest/download/subway-cli-installer.ps1 \| iex` |
| Prebuilt binary with cargo-binstall | `cargo binstall subway-cli` |
| crates.io, built from source | `cargo install --locked subway-cli` |
| Direct download | archives for macOS, Linux and Windows on the [releases page](https://github.com/ghaliomar/subway-cli/releases) |

Homebrew installs the man page and the bash, zsh and fish completions too; update with
`brew upgrade subway-cli`. The shell and PowerShell installers put `subway` in
`~/.local/bin` (`%USERPROFILE%\.local\bin` on Windows) and add it to your `PATH` if
needed; run the installer again to update. Every release archive includes the man page
and the completion scripts.

### From source

You need [Rust](https://rustup.rs) 1.100 or newer, and a C compiler for
[aws-lc-rs](https://aws.github.io/aws-lc-rs/requirements/index.html), the
cryptography library behind the secure connection to the MTA (on macOS, the Xcode
Command Line Tools: `xcode-select --install`). Then `cargo install --locked subway-cli`,
or, for the latest unreleased code:

```sh
cargo install --locked --git https://github.com/ghaliomar/subway-cli subway-cli
```

Either puts `subway` in `~/.cargo/bin`. Run the same command with `--force` to update
it, and `cargo uninstall subway-cli` to remove it.

## Usage

```sh
subway union sq                  # the next trains at a station; no quotes needed
subway union sq -l L             # only some lines (-l 4,5,6 or -l 4 -l 5)
subway jay st -l FX              # only the F express (6X and 7X work the same way)
subway union sq -d up            # one direction: N/up or S/down (also uptown/downtown)
subway bedford av --watch        # refresh every 30 seconds until Ctrl-C
subway times sq --window 15      # look 15 minutes ahead instead of 30
subway search bedford            # find stations and their stop IDs
subway search bedford --json     # the same, as JSON for scripts
subway 626                       # a stop ID works anywhere a name does
subway alerts                    # disruptions across the system right now
```

`subway <station>` is short for `subway show <station>`. `subway --help` lists the
commands, and `subway help <command>` explains each one.

Lines are routes as riders name them, plus `6X`, `7X` and `FX` for an express alone.
A line that doesn't exist, such as `-l AX`, is an error that lists the lines there
are. Alerts don't tell a route's express from its local, so `subway alerts -l FX` is
the F's alerts.

Station names are matched loosely: `14th street`, `union square` and `unoin sq` all
find 14 St-Union Sq. If a name matches several stations (there are six called 86 St),
you get a list. Add a line, route or borough to narrow it down (`86 st lex`,
`86 st 6`, `86 st brooklyn`), or use the stop ID from the list:

```
$ subway 86 st
86 st matches several stations:
   R44  86 St [R] — 4th Av, Brooklyn
   N10  86 St [N] — Sea Beach, Brooklyn
   A20  86 St [B C] — 8th Av - Fulton St, Manhattan
   121  86 St [1] — Broadway - 7Av, Manhattan
   626  86 St [4 5 6] — Lexington Av, Manhattan
   Q04  86 St [Q] — Second Av, Manhattan
Add a line, route or borough to narrow it down (e.g. 86 st lex), or use the stop
ID on the left.
```

### Reading the board

**Arrows:** ↑ is the "northbound" platform and ↓ the "southbound" one, in the MTA's
railroad sense, which isn't always compass north. ↑ on the L goes west to 8 Av, ↑ on
the 7 goes east to Flushing, and at most Brooklyn stations ↑ means towards Manhattan.
That's why each arrow is followed by what the station's own platform signs say, such
as `↑ Uptown & The Bronx`. `-d up` and `-d down` follow the arrows.

Each row is one line and destination, soonest first, with the minutes until each train
running across; `now` means it's due within the minute. `…` at the end of a row means
more trains didn't fit the terminal's width. Trains that end their trip at the station
aren't shown. A terminal 120 or more columns wide shows the two directions side by side.

A ◆ after a line, as in `6◆`, marks an express: the 6 and 7 expresses, and the F
express in Brooklyn. `-l 6` shows every 6, express or not; `-l 6X` only the express.

When no train is due in the window, the board says when the next one is, if the MTA's
data has one in the next three hours: `No trains in the next 30 min · next in 52 min`,
or past an hour, `· next at 5:22 PM`. It's the next train `-l` and `-d` let through, so
with `-l FX`, the next F express.

The `updated` clock, like every time `subway` shows, is New York time, whatever your
computer's time zone. If the MTA's data is more than two minutes old, or some of its
feeds couldn't be loaded, the board says so in yellow under the trains, and shows
what did load.

## Service alerts

The board ends with the alerts that matter for what you're looking at, from the MTA's
alerts feed:

```
$ subway 86 st lex
86 St                                                           updated 11:23:55
↑ Uptown & The Bronx
   6   Pelham Bay Park            1   7  14  23
   5   Eastchester-Dyre Av        7  27
   4   Woodlawn                   9  16  24

↓ Downtown & Brooklyn ⚠
   6   Brooklyn Bridge-City Ha… now   7  16  22
   4   Crown Hts-Utica Av         3  13  18  26
   5   Bowling Green             18

• Planned   In Manhattan, downtown  4  local and  6  skip 116 St, 110 St, 103
            St, 96 St, 77 St, 68 St and 51 St · Nov 13 - 16, Nov 20 - 23, and…
• Planned   In Manhattan, downtown  4   5   6  skip 86 St · Nov 13 - 16, Nov 20
            - 23, and Nov 27 - 30, Fri 9:45 PM to Mon 5:00 AM
• Reduced    5  runs every 20 minutes · Nov 14 - 15, Sat and Sun, days and
            evenings
• Reduced    6  runs every 8 minutes · Nov 14 - 15, Nov 21 - 22, Nov 28 - 29,
            Dec 5 - 6, and Dec 12 - 13, Sat and Sun, days and evenings
  + 2 more alerts on these lines · subway alerts 86 st lex
```

- **Which alerts:** the ones that name this station, plus line-wide ones (delays,
  reduced service) for the lines you're looking at, including any train rerouted
  through the station. Alerts for one direction respect `-d`. Planned work elsewhere
  on your lines is only counted, in the last line.
- **Order:** delays and other disruptions (⚠, yellow) come before planned work and
  notices (•, dim). At most 4 are shown, each cut to 2 lines.
- **Coming up:** an alert that's about to start is dimmed and says when it starts,
  such as `from 9:45 PM`.
- **⚠ after a direction's heading:** a service change affects that platform right
  now, such as trains skipping the station. The realtime feed doesn't always reflect
  these, so trains may still be listed.
- **`+ N more`:** how many alerts weren't shown, and the command that shows them all.
- `--no-alerts` leaves the alerts out.

`subway alerts` shows alerts in full, with when they apply and the MTA's description:

```sh
subway alerts 86 st lex          # for a station: at the station, line-wide, elsewhere on its lines
subway alerts home               # favorites work too, with their saved lines and direction
subway alerts -l 7               # for some lines
subway alerts                    # the delays and disruptions under way across the system
```

```
$ subway alerts
Current disruptions

⚠ Delays    Downtown  E   F   R  trains are running with delays while we conduct
            track maintenance in Queens.

⚠ Delays    Uptown  F  trains are running with delays while we conduct track
            maintenance in Brooklyn.

⚠ Delays     7  trains are running with delays in both directions after we moved
            a train that had its brakes activated at Court Sq.

⚠ No data   Downtown  1  trains are stopping at 116 St-Columbia University,
            Cathedral Pkwy-110 St, and 103 St, but real-time arrival information
            may be unavailable
            What's happening?
            Technical issue
```

## Favorites

```sh
subway fav add home bedford av             # save a station under a short name
subway fav add work union sq -l 4,5,6      # ...optionally with only some lines
subway fav add commute bedford av -d up    # ...and/or one direction
subway home                                # -l and -d on the command line override what's saved
subway commute -d both                     # e.g. both directions just this once
subway fav list
subway fav rm work
```

A favorite's name can't be one of `subway`'s commands (`show`, `alerts`, `search`,
`fav`, `completions`, `help`). `subway fav list` shows where the config file is:

| Platform | Config file |
|---|---|
| macOS and Linux | `~/.config/subway/config.toml`, or `$XDG_CONFIG_HOME/subway/config.toml` if that's set |
| Windows | `%APPDATA%\subway\config.toml` |

macOS uses `~/.config` too, not `~/Library`. The file is TOML, and editing it by hand
is fine; `station` can be a stop ID or a station name:

```toml
[favorites.home]
station = "L08"
name = "Bedford Av"
lines = ["L"]
direction = "N"                  # N/up/uptown or S/down/downtown; leave it out for both
```

`lines` takes what `-l` takes, `FX` for the F express included. A line in it that
doesn't exist, such as a typo, is left out, with a warning whenever the favorite is
used and in `subway fav list`; the favorite still works, and one left with no line
shows all of them.

`subway fav add` and `subway fav rm` rewrite the file, which drops any comments you've
added. If the file isn't valid TOML, or can't be read, `subway` says where the problem
is. Showing a station's trains or alerts then carries on without favorites, while
`subway fav` stops, so it never overwrites a file it couldn't read.

## Watch mode

`subway <station> --watch` (or `-w`) redraws the board in place every 30 seconds, or
every `--interval` seconds (10 or more), until you press Ctrl-C, which leaves the last
board on the screen. Alerts are refreshed every 2½ minutes rather than every time.
Ctrl-Z suspends it as usual, and `fg` brings the board back.

If the MTA's feeds can't be reached for a while, the board keeps counting down from
the last data that loaded, says so, and tries again on the next refresh. When the
output isn't a terminal, each new board is printed after the last one instead of
replacing it. So it is in the old Windows console window, which can't redraw in
place; Windows Terminal can. On Windows, the board leaves the console's last column
empty while watching, since a line that fills a whole row would take two.

## JSON output

`subway search --json` prints JSON instead of a table, for scripts, status bars and
launchers, which can't rely on text whose layout changes with the terminal's width:

- The output is one JSON object on one line, without colors, the same whatever the
  terminal's width.
- Errors are unchanged: text on stderr, with the same [exit codes](#exit-codes), and
  nothing on stdout. A name that matches several stations is still exit 2, so scripts
  should use stop IDs, which `subway search` gives.
- Text from the MTA's feeds is checked as it is for the board: control characters and
  bidi controls are removed from alert text, which is cut to a sensible length, and
  a route or trip ID that isn't a few printable ASCII characters isn't used. Any
  control or bidi character left in a string is escaped too (`\u001b`), so the JSON
  is safe to print on a terminal.

The JSON is part of `subway`'s public interface, as the command line is. Every object
has `schema`, the format's version, now `1`. New fields can be added without changing
it, so ignore fields you don't know. Removing or renaming a field, or changing what one
means, raises it, with a note in the [changelog](CHANGELOG.md). A field with no value
is `null`, never left out.

### Stations

A station is an object with these fields:

| Field | Meaning |
|---|---|
| `name` | Its name, such as `"14 St-Union Sq"` |
| `stop_ids` | Its platforms' stop IDs, such as `["R20", "L03", "635"]`. The first is the one the text output shows; any of them names the station in a command. |
| `lines` | The lines that normally stop there, as riders name them: `["N", "Q", "R", "W", "L", "4", "5", "6"]` |
| `borough` | Its borough: `"Manhattan"`, `"Brooklyn"`, `"Queens"`, `"Bronx"` or `"Staten Island"` |

### `subway search --json`

```
$ subway search 86 st lex --json
{"schema":1,"stations":[{"name":"86 St","stop_ids":["626"],"lines":["4","5","6"],"borough":"Manhattan"},{"name":"86 St","stop_ids":["N10"],"lines":["N"],"borough":"Brooklyn"},{"name":"86 St","stop_ids":["A20"],"lines":["C","B"],"borough":"Manhattan"}]}
```

| Field | Meaning |
|---|---|
| `schema` | `1` |
| `stations` | The [stations](#stations) that match, best first, as the table lists them: up to 10. Never empty: when nothing matches, `subway` says so on stderr and exits 1. |

## Colors and width

- Colors are used only when the output is a terminal, and never when `NO_COLOR` is set
  to anything but an empty string.
- Terminals that set `COLORTERM` to `truecolor` or `24bit` get the lines' exact
  colors, and so does Windows Terminal. Others get the nearest of the standard 256
  colors.
- The board fits the terminal's width, down to 40 columns. When the output isn't a
  terminal, it uses `COLUMNS` if that's set (`COLUMNS=100 subway union sq > board.txt`),
  otherwise the width of the terminal you're running it in, otherwise 80 columns. So
  `subway union sq | less` still fits your screen.
- On Windows, use Windows Terminal: the board's symbols (↑ ↓ ⚠ ◆) may not display in
  the old console window.

## Shell completions and the man page

`subway completions <shell>` prints a completion script for bash, zsh, fish,
PowerShell or Elvish. Save it where your shell looks for completions:

```sh
subway completions bash > ~/.local/share/bash-completion/completions/subway
subway completions zsh > ~/.zfunc/_subway      # with ~/.zfunc in fpath before compinit
subway completions fish > ~/.config/fish/completions/subway.fish
subway completions powershell >> $PROFILE
subway completions elvish >> ~/.config/elvish/rc.elv
```

Every release archive includes the man page, `subway.1`, and Homebrew installs it.
From a clone of this repository, you can build it with
`cargo xtask man target/man` and read it with `man target/man/subway.1`.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Success, including stopping `--watch` with Ctrl-C |
| 1 | No station matched, the MTA couldn't be reached, `subway fav` couldn't read or write the config file, or a favorite's name is taken by a command |
| 2 | A usage error, such as a line that doesn't exist, or a station name that matches several stations |

## Data sources and attribution

`subway` uses the MTA's open data, listed on the
[MTA's developer pages](https://www.mta.info/developers) and subject to the MTA's
[terms and conditions](https://www.mta.info/developers/terms-and-conditions):

- **Train arrivals:** the MTA's eight GTFS-realtime subway feeds, all fetched on every
  refresh so that rerouted trains show up wherever they stop.
- **Service alerts:** the MTA's subway alerts feed.
- **Stations:** the MTA's
  [Subway Stations](https://data.ny.gov/Transportation/MTA-Subway-Stations/39hk-dx4f/about_data)
  dataset, bundled with `subway`: station names, lines, boroughs and routes. The
  direction labels come from a table kept with `subway` instead, matched to the
  platform signs, since the dataset's labels are mostly generic ("Uptown", "Outbound").
- **Destinations:** the MTA's static GTFS subway schedule, from which `subway` bundles
  each trip pattern's destination and every stop's name.

Arrival times are the MTA's predictions and can be wrong or change. This project
isn't affiliated with or endorsed by the MTA.

## Contributing, security and license

- To report a bug or suggest a change, see [CONTRIBUTING.md](CONTRIBUTING.md).
- To report a security problem, see [SECURITY.md](SECURITY.md). Please don't open a
  public issue for it.
- Changes in each version are listed in [CHANGELOG.md](CHANGELOG.md).

`subway` is released under the [MIT license](LICENSE).
