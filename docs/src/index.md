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
reads the MTA's public realtime feeds, so it works as soon as it's installed, with no
API key or account. It runs on macOS, Linux and Windows.

<div class="landing-demo">

![subway showing the next trains at 14 St-Union Sq, the six stations called 86 St and the 6 picking one, subway follow tracking a 6 up to 86 St with the next one after it, a favorite of two stations with a walking time, and the service alerts for the F](demo.gif)

</div>

## Install

**Homebrew** (macOS, Linux)

```sh
brew install ghaliomar/tap/subway-cli
```

**Shell installer** (macOS, Linux)

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/ghaliomar/subway-cli/releases/latest/download/subway-cli-installer.sh | sh
```

**PowerShell installer** (Windows)

```powershell
irm https://github.com/ghaliomar/subway-cli/releases/latest/download/subway-cli-installer.ps1 | iex
```

**crates.io**, built from source (anywhere with Rust)

```sh
cargo install --locked subway-cli
```

[Installing](install.md) has the other ways to install it (cargo-binstall, archives,
the latest code), how to verify a download, and how to set up shell completions and the
man page.

## What it does

- **[The board](board.md):** the next trains at any station, by its name, matched
  loosely, or its stop ID, narrowed to some lines or one direction if you like. Trains
  you can't walk to in time are dimmed.
  [`subway search`](board/stations.md#finding-stations-with-search) finds stations and
  their accessibility.
- **[Favorites](favorites.md):** the stations you ride, saved under a short name with
  your lines, direction and walking time. A favorite can hold one station or several,
  and the default one shows with `subway` alone.
- **[Following a train](follow.md):** one train's trip along its line: where it is
  now, the stops it has left, and when the next one comes.
- **[Service alerts](alerts.md):** delays and service changes in full, for a station,
  some lines or the whole system, now or in the coming days.
- **[Watch mode](watch.md):** a board redrawn every 30 seconds, which can ring the
  terminal's bell when a train gets close, or a train followed to the end of its trip.
- **[JSON output](json.md):** boards, trains, alerts, searches and favorites as JSON
  for scripts, in a versioned format.

## Where to go next

- [Quick start](quick-start.md): five minutes from a first board to a favorite and a
  followed train.
- [The config file](config.md) and its settings, for the default look-ahead window,
  refresh interval and alerts.
- [Troubleshooting](reference/troubleshooting.md), when something goes wrong.
- [Reference](reference.md): exit codes, colors and width, environment variables,
  and the data sources.
- [Changes in each version](https://github.com/ghaliomar/subway-cli/blob/main/CHANGELOG.md)
  and [how to contribute](https://github.com/ghaliomar/subway-cli/blob/main/CONTRIBUTING.md).

Arrival times are the MTA's predictions and can be wrong or change. This project isn't
affiliated with or endorsed by the MTA. `subway` is released under the
[MIT license](https://github.com/ghaliomar/subway-cli/blob/main/LICENSE).
