<div class="landing"></div>

<div class="landing-hero">

# subway-cli

NYC Subway arrivals and service alerts in your terminal.

</div>

<div class="landing-actions">

[Install](install.md)
[Quick start](quick-start.md)
[GitHub](https://github.com/ghaliomar/subway-cli)

</div>

Name a station and `subway` shows the next trains in each direction, under the
station's own platform signs, followed by the service alerts that affect them. It
reads the MTA's public realtime feeds, so it works out of the box, with no API keys or
accounts. It runs on macOS, Linux and Windows.

<div class="landing-demo">

![subway in a terminal: the next trains at 14 St-Union Sq, the stations called 86 St, a favorite of the stations someone rides, and the service alerts across the system](demo.gif)

</div>

## A station's board

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=80 NO_COLOR=1 subway union sq -->
```text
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

The times are minutes until each train arrives. In a terminal, each line's badge is in
its official color.

## Install

| System | Command |
|---|---|
| macOS, Linux | `brew install ghaliomar/tap/subway-cli` |
| macOS, Linux | `curl --proto '=https' --tlsv1.2 -LsSf https://github.com/ghaliomar/subway-cli/releases/latest/download/subway-cli-installer.sh \| sh` |
| Windows (PowerShell) | `irm https://github.com/ghaliomar/subway-cli/releases/latest/download/subway-cli-installer.ps1 \| iex` |
| Anywhere with Rust | `cargo install --locked subway-cli` |

[Installing](install.md) has the other ways (cargo-binstall, archives, the latest
code), how to verify a download, and shell completions and the man page.

## What it does

- **[Boards](board.md):** the next trains at any station, by name or stop ID, matched
  loosely, for some lines or one direction, with the trains you can't walk to in time
  dimmed. `subway search` finds stations and their accessibility.
- **[Following a train](follow.md):** one train's trip along its line, where it is
  now, the stops it has left, and when the next one comes.
- **[Favorites](favorites.md):** the stations you ride saved under a short name, with
  your lines, direction and walking time, one station or several. A default favorite
  shows with `subway` alone.
- **[Service alerts](alerts.md):** delays and service changes in full, for a station,
  some lines or the whole system, now or in the coming days.
- **[Watch mode](watch.md):** a board redrawn every 30 seconds, with the terminal's
  bell when a train gets close, or a train followed to the end of its trip.
- **[JSON output](json.md):** boards, trains, alerts, searches and favorites as JSON
  for scripts, in a versioned format.

## Where to go next

- [Quick start](quick-start.md): five minutes from a first board to a favorite and a
  followed train.
- [The config file](config.md) and its settings, for the default look-ahead window,
  refresh interval and alerts.
- [Reference](reference.md): exit codes, colors and width, environment variables,
  troubleshooting, and the data sources.
- [Changes in each version](https://github.com/ghaliomar/subway-cli/blob/main/CHANGELOG.md)
  and [how to contribute](https://github.com/ghaliomar/subway-cli/blob/main/CONTRIBUTING.md).

Arrival times are the MTA's predictions and can be wrong or change. This project isn't
affiliated with or endorsed by the MTA. `subway` is released under the
[MIT license](https://github.com/ghaliomar/subway-cli/blob/main/LICENSE).
