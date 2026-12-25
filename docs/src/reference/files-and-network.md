# Files and network

What `subway` reads and writes on your computer, and what it fetches over the network.

## Files

`subway` keeps no cache, log, history or state. The only file it reads or writes is
your config file, with two helpers next to it:

| File | Read | Written |
|---|---|---|
| `config.toml` in the config directory | By `subway <station>`, `subway follow`, `subway alerts <station>`, every `subway fav` command, and `subway` alone (to find the default favorite) | By `subway fav add`, `fav rm` and `fav default`, when they change something |
| `config.toml.lock`, next to it | | Created by the commands that write the file, and left in place |
| `.config.toml.<number>.<number>.tmp`, next to it | | The new file, while it's being written; removed if writing fails |

The config directory is `~/.config/subway` on macOS and Linux (or
`$XDG_CONFIG_HOME/subway`), and `%APPDATA%\subway` on Windows; see
[Environment variables](environment.md#the-config-file). `subway fav list` shows the
path. `subway search` and `subway alerts` without a station don't read the file.

Where the `subway` program itself goes depends on how you installed it, such as
`~/.cargo/bin` for `cargo install`; see [Installing](../install.md).

The stations, their stop IDs, lines, accessibility, platform signs, and the names of
every stop and trip destination are built into `subway`: nothing is read for them at
run time. See [Data sources and attribution](data.md).

`subway` writes results to stdout, and errors, notes and warnings to stderr, so
`subway union sq > board.txt` puts only the board in the file. Warnings that are part
of the board, such as a feed that couldn't be loaded, are printed with it, on stdout.

### The config file

The file's format is in [The config file](../config.md). How `subway` reads and writes
it:

- It's read whole, and must be UTF-8 and valid TOML. If it isn't, or can't be read,
  `subway <station>`, `subway follow` and `subway alerts` write a note and go on
  without favorites or settings; `subway fav` stops with an error and exit code 1.
  Text that isn't UTF-8 is reported as `isn't valid TOML at line L, column C:
  invalid UTF-8`.
- A missing file is no favorites and no settings, not an error.
- To change it, `subway fav add`, `fav rm` and `fav default` write the whole file
  again: a two-line comment at the top, then `[settings]` and anything else in the
  file, then the favorites, sorted. Everything in it is kept but your comments and
  layout.
- The new file is written next to the old one and then put in its place, so the file
  is never left half written. If the config file is a symbolic link, the file it
  points to is replaced and the link stays. The file keeps its permissions; a new one
  gets the usual ones for a new file.
- A read-only file isn't replaced: `couldn't write <path>: the file is read-only`,
  exit code 1.
- While one `subway` writes the file, it holds a lock on `config.toml.lock`, and
  another waits for it, so two commands at once don't lose either's change. Where the
  system can't lock files, it goes ahead without. Reading doesn't lock.
- `subway` won't rewrite a file whose tables are nested too deeply to read back the
  same, or that would come out much bigger than it was (more than 16 times, plus 64
  KiB). It says why, leaves the file as it was, and suggests adding the favorite by
  hand.
- The directory is created if it isn't there.

## Network

`subway` needs no account and no API key. It fetches only from the MTA, and only these
addresses:

| What | Address | Largest accepted |
|---|---|---|
| Trip feed for the 1 2 3 4 5 6 7 S | `https://api-endpoint.mta.info/Dataservice/mtagtfsfeeds/nyct%2Fgtfs` | 4 MiB |
| Trip feed for the A C E | `…/nyct%2Fgtfs-ace` | 4 MiB |
| Trip feed for the B D F M | `…/nyct%2Fgtfs-bdfm` | 4 MiB |
| Trip feed for the G | `…/nyct%2Fgtfs-g` | 4 MiB |
| Trip feed for the J Z | `…/nyct%2Fgtfs-jz` | 4 MiB |
| Trip feed for the N Q R W | `…/nyct%2Fgtfs-nqrw` | 4 MiB |
| Trip feed for the L | `…/nyct%2Fgtfs-l` | 4 MiB |
| Trip feed for the SIR | `…/nyct%2Fgtfs-si` | 4 MiB |
| Service alerts | `https://api-endpoint.mta.info/Dataservice/mtagtfsfeeds/camsys%2Fsubway-alerts.json` | 8 MiB |

The trip feeds are GTFS-realtime; the alerts are the MTA's JSON version of its alerts
feed.

### When it fetches

| Command | Fetches |
|---|---|
| `subway <station>`, `subway follow` | All eight trip feeds at once, so a train sent along another line still shows wherever it stops, and the alerts feed, unless alerts are off (`--no-alerts`, or `alerts = false` in the config file) |
| `subway alerts` | Only the alerts feed |
| `subway search`, `subway fav`, `subway completions`, `subway help` | Nothing |

With `--watch`, the trip feeds are fetched again every `--interval` seconds (30 by
default), counted from the start of each refresh. The alerts are fetched again only
every 150 seconds, and if that fails, the last copy that loaded is kept. If no trip
feed loads on a refresh, the board keeps counting down from the last data, and says
it's retrying; once that data is more than 2 minutes old, it says how old. See
[Watch mode](../watch.md).

### Limits

- Each request has 10 seconds, from connecting to the last byte. The feeds are
  fetched in parallel and fail independently: the board shows what did load.
- A response bigger than its limit above is refused (`bad data`), and so is a trip
  feed without a timestamp. The real feeds are far smaller: the largest trip feed was
  91 KB, and the alerts feed about 790 KB, when the limits were set.
- Redirects aren't followed: a redirect is a failure, `HTTP 301` or the like.
- Requests say they're from `subway-cli/` and the version, as in `subway-cli/0.3.0`.
- A proxy is used if the environment names one; see
  [Environment variables](environment.md#proxies).

### HTTPS and certificates

Every request is HTTPS; `subway` never falls back to plain HTTP. The connection uses
rustls, and the MTA's certificate is checked by the operating system's own verifier,
against its trust store:

| System | Trust store |
|---|---|
| macOS | The system's keychains |
| Windows | The Windows certificate store |
| Linux and other Unix | The system's CA certificates package, or the files `SSL_CERT_FILE` and `SSL_CERT_DIR` name |

`subway` bundles no certificates of its own. So a certificate your company has added
to the system's trust store, for a proxy that inspects HTTPS, is trusted too. On a
Linux system with no CA certificates at all, as in some minimal containers, feeds fail
with a reason that says to install them.

### Why a feed fails

When a feed can't be loaded, the board says which and why, as in
`⚠ Couldn't load A C E (timed out)`, and the [JSON](../json.md#failed-feeds) gives the
reason in `warnings.failed_feeds`. The reasons:

| Reason | What happened |
|---|---|
| `timed out` | No full answer within 10 seconds. |
| `no connection` | The MTA, or the proxy, couldn't be reached: no network, a name that didn't resolve, a connection refused or dropped. |
| `HTTP <code>` | The server answered with an error, such as `HTTP 503`, or a redirect. |
| `no CA certificates on this system; install its CA certificates package, such as ca-certificates` | Linux and other Unix: there are no CA certificates to check the MTA's against. |
| `secure connection failed` | The HTTPS connection couldn't be set up, as when the certificate isn't trusted. |
| `bad data` | The answer wasn't a feed, was too big, or was cut off. |
| `request failed` | Anything else. |

When no trip feed loads at all, there's no board (in `--watch`, only if none has
loaded since it began): `subway` says
`Couldn't load the MTA's realtime feeds (…)` and exits with code 1. See
[Troubleshooting](troubleshooting.md#feeds-fail-to-load).
