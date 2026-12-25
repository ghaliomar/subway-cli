# subway-cli

NYC Subway arrivals and service alerts in your terminal. Name a station and `subway`
shows the next trains in each direction, under the station's own platform signs,
followed by the service alerts that affect them. It reads the MTA's public realtime
feeds, so it works as soon as it's installed, with no API key or account. It runs on
macOS, Linux and Windows.

<p align="center">
  <img src="https://raw.githubusercontent.com/ghaliomar/subway-cli/main/demo/demo.gif" width="800" alt="subway showing the next trains at 14 St-Union Sq, the six stations called 86 St and the 6 picking one, subway follow tracking a 6 up to 86 St with the next one after it, a favorite of two stations with a walking time, and the service alerts for the F">
</p>

This page is the short version. The [subway-cli book](https://ghaliomar.com/subway-cli/)
covers every command, option, setting and JSON field.

## Install

| Channel | Command |
|---|---|
| Homebrew (macOS, Linux) | `brew install ghaliomar/tap/subway-cli` |
| Shell installer (macOS, Linux) | `curl --proto '=https' --tlsv1.2 -LsSf https://github.com/ghaliomar/subway-cli/releases/latest/download/subway-cli-installer.sh \| sh` |
| PowerShell installer (Windows) | `irm https://github.com/ghaliomar/subway-cli/releases/latest/download/subway-cli-installer.ps1 \| iex` |
| crates.io, built from source | `cargo install --locked subway-cli` |

You can also use cargo-binstall, download an archive from the
[releases page](https://github.com/ghaliomar/subway-cli/releases), or build the latest
code from source. [Installing](https://ghaliomar.com/subway-cli/install.html) covers
each of these, and also how to verify a download, update, uninstall, and set up shell
completions and the man page.

## Quick start

```sh
subway union sq                      # the next trains at a station; no quotes needed
subway search bedford                # find stations, their stop IDs and accessibility
subway follow union sq -l L -d down  # where the next downtown L is, and its stops
subway --help                        # the commands; `subway help <command>` explains each
```

In a terminal, each line's badge shows in its official color. The
[quick start](https://ghaliomar.com/subway-cli/quick-start.html) gets you from here to
a saved favorite and a followed train in five minutes.

## A short tour

**[The board](https://ghaliomar.com/subway-cli/board.html).** `subway <station>` shows
a station's board. Names are matched loosely (`unoin sq` finds 14 St-Union Sq), and a
stop ID works anywhere a name does, except in `subway search`. A name that fits several
stations, such as `86 st`, gets a list to choose from. `-l 4,5,6` shows only some
lines, `-d up` one direction, and `--window 15` looks 15 minutes ahead instead of 30:

```sh
subway union sq -l 4,5,6 -d up --window 15
```

**[Favorites](https://ghaliomar.com/subway-cli/favorites.html).** A favorite saves a
station, or several, with the lines, direction and walking time you want, under a short
name. `subway` on its own shows the default favorite, and it dims the trains you can't
walk to in time:

```sh
subway fav add home bedford av -l L --walk 6   # save Bedford Av's L as "home"
subway fav default home                        # now subway alone shows it
```

**[Following a train](https://ghaliomar.com/subway-cli/follow.html).** `subway follow`
shows one train on its way: how long until it's at your station, where it is now, and
the stops around it, drawn along its line:

```sh
subway follow 1 av -l L -d down
```

**[Service alerts](https://ghaliomar.com/subway-cli/alerts.html).** Every board ends
with the alerts that affect it. `subway alerts` lists them in full: across the system,
for a station and its lines, or for some lines. With `--upcoming`, it lists what starts
in the next 7 days instead, such as planned weekend work:

```sh
subway alerts union sq
```

**[Watch mode](https://ghaliomar.com/subway-cli/watch.html).** `--watch` (or `-w`)
redraws a board every 30 seconds until you press Ctrl-C, and `--bell` rings the
terminal's bell when a train gets close. `subway follow --watch` keeps following its
train until the trip ends, or the train is lost or rerouted away from your station:

```sh
subway bedford av -d up -w --bell 5   # rings when a train is 5 minutes away
```

**[JSON for scripts](https://ghaliomar.com/subway-cli/json.html).** `--json` prints
JSON instead of text, for scripts, status bars and launchers. With `--watch`, it prints
one line per refresh. The format has a `schema` version and is part of the public
interface:

```sh
subway bedford av -d down --json | jq '.directions[0].arrivals[0].minutes'
```

Exit codes, colors, environment variables and troubleshooting are in the
[Reference](https://ghaliomar.com/subway-cli/reference.html).

## Data sources and attribution

`subway` uses the MTA's open data, listed on the
[MTA's developer pages](https://www.mta.info/developers) and subject to the MTA's
[terms and conditions](https://www.mta.info/developers/terms-and-conditions). It
fetches the eight GTFS-realtime subway feeds and the subway alerts feed live. The
[Subway Stations](https://data.ny.gov/Transportation/MTA-Subway-Stations/39hk-dx4f/about_data)
dataset and the static GTFS subway schedule are bundled with `subway`.
[Data sources and attribution](https://ghaliomar.com/subway-cli/reference/data.html)
says what comes from each.

Arrival times are the MTA's predictions and can be wrong or change. This project
isn't affiliated with or endorsed by the MTA.

## Contributing, security and license

- To report a bug or suggest a change, see
  [CONTRIBUTING.md](https://github.com/ghaliomar/subway-cli/blob/main/CONTRIBUTING.md).
  [ARCHITECTURE.md](https://github.com/ghaliomar/subway-cli/blob/main/ARCHITECTURE.md)
  explains how the code is put together.
- To report a security problem, see
  [SECURITY.md](https://github.com/ghaliomar/subway-cli/blob/main/SECURITY.md). Please
  don't open a public issue for it.
- [CHANGELOG.md](https://github.com/ghaliomar/subway-cli/blob/main/CHANGELOG.md)
  lists the changes in each version.

`subway` is released under the
[MIT license](https://github.com/ghaliomar/subway-cli/blob/main/LICENSE).
