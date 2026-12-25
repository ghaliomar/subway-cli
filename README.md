# subway-cli

NYC Subway arrivals and service alerts in your terminal. It works out of the box, with
no API keys or accounts required: `subway` reads the MTA's public realtime feeds. Name
a station and it shows the next trains in each direction, under the station's own
platform signs, followed by the service alerts that affect them. It runs on macOS,
Linux and Windows.

<p align="center">
  <img src="https://raw.githubusercontent.com/ghaliomar/subway-cli/main/demo/demo.gif" width="800" alt="subway showing the next trains at 14 St-Union Sq, the six stations called 86 St, a favorite with only the 4, 5 and 6 trains, and the service alerts across the system">
</p>

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway union sq -->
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

**Documentation:** the [subway-cli book](https://ghaliomar.com/subway-cli/) covers
every command, option, setting and JSON field. This page is the short version.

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
each of them, with updating, uninstalling, shell completions and the man page.

## Quick start

```sh
subway union sq                      # the next trains at a station; no quotes needed
subway search bedford                # find stations, their stop IDs and accessibility
subway follow union sq -l L -d down  # where the next downtown L is, and its stops
subway --help                        # the commands; `subway help <command>` explains each
```

The [quick start](https://ghaliomar.com/subway-cli/quick-start.html) takes you from
here to a favorite and a followed train in five minutes.

## A short tour

### Boards

`subway <station>` shows a station's board, as above. Names are matched loosely
(`unoin sq` finds 14 St-Union Sq), a stop ID works anywhere a name does, and a name
that matches several stations, such as `86 st`, gets a list to choose from. `-l 4,5,6`
shows only some lines, `-d up` one direction, and `--window 15` looks 15 minutes ahead
instead of 30. More in [Station boards](https://ghaliomar.com/subway-cli/board.html).

### Following a train

`subway follow` shows one train on its way: how long until it's at your station, where
it is now, and the stops around it, drawn along its line. More in
[Following a train](https://ghaliomar.com/subway-cli/follow.html).

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow 1 av -l L -d down -->
```
$ subway follow 1 av -l L -d down
 L   Canarsie-Rockaway Pkwy                                     updated 11:23:55
2 min to 1 Av · left 6 Av, next 14 St-Union Sq

  ○   8 Av
  │
  ○   6 Av
  L   on its way
  ●   14 St-Union Sq            <1
  │
  ●   3 Av                       1
  │
  ◉   1 Av                       2 min   your stop
  ●   Bedford Av                 6
  ●   Lorimer St                 7
  ●   Graham Av                  8
  ┊   15 stops not shown
  ●   Canarsie-Rockaway Pkwy    35       last stop

Next L at your stop in 7 min
```

### Favorites

A favorite saves a station, with the lines, direction and walking time you want, under
a short name. The default favorite is what `subway` shows on its own.

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add home bedford av -l L --walk 6 && subway fav default home && subway (empty scratch config; its path shown as the default) -->
```
$ subway fav add home bedford av -l L --walk 6
Saved home → Bedford Av (L), 6 min walk  ~/.config/subway/config.toml
$ subway fav default home
Made home the default: subway alone shows it.
$ subway
Bedford Av   L                                     6 min walk · updated 11:23:55
↑ Manhattan
   L   8 Av                   now   3  11  16  23  26

↓ Canarsie - Rockaway Parkway
   L   Canarsie-Rockaway Pkwy   1   6  10  15  19  24  28
```

In a terminal, the trains you can't walk to in time are dimmed. More in
[Favorites](https://ghaliomar.com/subway-cli/favorites.html) and
[The config file](https://ghaliomar.com/subway-cli/config.html).

### Service alerts

Every board ends with the alerts that affect it. `subway alerts` lists them in full:
across the system, for a station and its lines (`subway alerts union sq`), or for some
lines (`subway alerts -l L`). With `--upcoming`, it lists what starts in the next 7
days instead, such as planned weekend work. More in
[Service alerts](https://ghaliomar.com/subway-cli/alerts.html).

### Watch mode

`--watch` (or `-w`) redraws a board every 30 seconds until you press Ctrl-C, and
`--bell` rings the terminal's bell when a train gets close:
`subway bedford av -d up -w --bell 5` rings when one is 5 minutes away.
`subway follow --watch` keeps following its train until the trip ends. More in
[Watch mode](https://ghaliomar.com/subway-cli/watch.html).

### JSON for scripts

`--json` prints JSON instead of text, for scripts, status bars and launchers; with
`--watch`, one line per refresh. The format has a `schema` version and is part of the
public interface.

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway bedford av -d down --json | jq -c '.directions[0].arrivals[0] | {line, headsign, minutes}' -->
```
$ subway bedford av -d down --json | jq -c '.directions[0].arrivals[0] | {line, headsign, minutes}'
{"line":"L","headsign":"Canarsie-Rockaway Pkwy","minutes":1}
```

Every field is in [JSON output](https://ghaliomar.com/subway-cli/json.html); exit
codes, colors, environment variables and troubleshooting are in the
[Reference](https://ghaliomar.com/subway-cli/reference.html).

## Data sources and attribution

`subway` uses the MTA's open data, listed on the
[MTA's developer pages](https://www.mta.info/developers) and subject to the MTA's
[terms and conditions](https://www.mta.info/developers/terms-and-conditions):

- **Train arrivals:** the MTA's eight GTFS-realtime subway feeds, all fetched on every
  refresh so that rerouted trains show up wherever they stop.
- **Service alerts:** the MTA's subway alerts feed.
- **Stations:** the MTA's
  [Subway Stations](https://data.ny.gov/Transportation/MTA-Subway-Stations/39hk-dx4f/about_data)
  dataset, bundled with `subway`: station names, lines, boroughs, routes and
  accessibility. The direction labels come from a table kept with `subway` instead,
  matched to the platform signs, since the dataset's labels are mostly generic
  ("Uptown", "Outbound").
- **Destinations:** the MTA's static GTFS subway schedule, from which `subway` bundles
  each trip pattern's destination and every stop's name. A train sent elsewhere, or on
  a pattern the schedule doesn't have, shows the last stop its live data lists.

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
- Changes in each version are listed in
  [CHANGELOG.md](https://github.com/ghaliomar/subway-cli/blob/main/CHANGELOG.md).

`subway` is released under the
[MIT license](https://github.com/ghaliomar/subway-cli/blob/main/LICENSE).
