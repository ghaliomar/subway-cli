# Troubleshooting

Common problems, and what to do about them. If yours isn't here, or `subway` does
something these pages say it shouldn't, please [open an issue](project.md).

## `subway` alone prints the help

`subway` without a station shows your default favorite, and you haven't set one. Save
a favorite and make it the default:

```sh
subway fav add home bedford av -l L -d up
subway fav default home
```

See [Favorites](../favorites.md).

## No trains on the board

`No trains in the next 30 min` means the MTA's data lists no train in the window. When
it knows of a later one, it says when:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=80 NO_COLOR=1 subway union sq -l 5 --window 5 --no-alerts -->
```text
$ subway union sq -l 5 --window 5 --no-alerts
14 St-Union Sq   5                                              updated 11:23:55
↑ Uptown & The Bronx
  No trains in the next 5 min · next in 19 min

↓ Downtown & Brooklyn
  No trains in the next 5 min · next in 13 min
```

- Look further ahead with `--window`, up to 90 minutes.
- Check what narrows the board: `-l`, `-d`, or the lines and direction a favorite
  saved. `subway fav list` shows those, and `-l` and `-d` on the command line
  override them.
- At the end of a line, trains only leave one way, so the other direction has none:
  `subway 8 av -l L -d up` shows no trains, since the L ends there.
- Late at night and during planned work, some lines don't run, or run elsewhere. The
  alerts under the board, or `subway alerts <station>`, say so.
- If the board has a `⚠ Couldn't load …` line, the missing trains may be in that feed;
  see below.

## Feeds fail to load

When some of the MTA's feeds can't be loaded, the board shows what did, and says what
didn't under the trains:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/ghosts SUBWAY_NOW=1797648452 COLUMNS=80 NO_COLOR=1 subway bedford av -->
```text
$ subway bedford av
Bedford Av                                                      updated 21:47:32
↑ Manhattan
   L   8 Av                     1   5  10  16  20  25

↓ Canarsie - Rockaway Parkway
   L   Canarsie-Rockaway Pkwy   6  11  15  20  25
⚠ Couldn't load service alerts (no connection)
```

When none of the trip feeds load, there's no board: `subway` says
`Couldn't load the MTA's realtime feeds (no connection). Check your connection and try
again.` and exits with code 1. `subway alerts` does the same when the alerts feed
fails.

What to do depends on the reason in parentheses ([all of them](files-and-network.md#why-a-feed-fails)):

- `no connection`: check your network. If you're behind a proxy, set `HTTPS_PROXY`
  (see [Environment variables](environment.md#proxies)); if a proxy is set but
  unreachable, that's the cause.
- `timed out`: the network or the MTA is slow. Try again; each feed gets 10 seconds.
- `HTTP 5xx`: the MTA's servers are having trouble. Try again in a moment.
- `bad data`: what came back wasn't a feed, or was too big. Try again in a moment.
- A certificate problem: see the next section.

With `--watch`, a refresh that fails keeps the last data on screen, counting down,
with `Couldn't reach the MTA's realtime feeds; retrying every 30 s`. Once that data is
more than 2 minutes old, the board says so: `Data is 5 min old; times may be off`.

## Certificate errors

`no CA certificates on this system; install its CA certificates package, such as
ca-certificates` happens on Linux and other Unix systems with no CA certificates
installed, as in some minimal containers. Install the package (`ca-certificates` on
Debian, Ubuntu, Fedora and Alpine), or point `SSL_CERT_FILE` at a PEM file of
certificates.

`secure connection failed` means the HTTPS connection to the MTA couldn't be set up.
Usually that's one of:

- A proxy or security product that inspects HTTPS, with its own certificate. Add that
  certificate to your system's trust store (on Linux, or with `SSL_CERT_FILE`), and
  `subway` trusts it too: it uses the system's store, not a list of its own.
- A Wi-Fi network that wants you to sign in first, as in a hotel or a café. Sign in
  in a browser, then try again.
- A computer clock that's far off, which makes valid certificates look expired.

See [HTTPS and certificates](files-and-network.md#https-and-certificates).

## The times look wrong

- Every time `subway` shows is New York time, whatever your computer's time zone.
- `Data is N min old; times may be off` means the MTA's data hasn't been updated
  for over 2 minutes, so trains may have moved since. It clears when fresh data
  loads.
- Arrival times are the MTA's predictions, and can change. A time with a `?` is a
  train that hasn't left its first stop on time, so it may not come. See
  [Trains that may not come](../board/reading.md#trains-that-may-not-come).

## The wrong station

Station names are matched loosely, so a few words can find a station you didn't mean.

- A name several stations share gives a list, with each one's lines, line name and
  borough. Add a line, a route or a borough (`86 st lex`, `86 st 6`,
  `86 st sea beach`), or use the stop ID on the left.
- `-l` picks among stations of the same name: `subway bergen st -l F` is the F's
  Bergen St, not the 2 and 3's.
- A favorite's name comes before a station's, so a favorite called `work` shows that
  favorite, not York St. A stop ID comes before both.
- In scripts, use stop IDs. `subway search <words>` lists them.

See [Naming a station](../board/stations.md) for how names are matched.

## A favorite is skipped or ignored

When something in a favorite doesn't make sense, `subway` writes a note to stderr
saying what, and what it does instead:

```toml
[favorites.gym]
station = ["G22"]
lines = ["G"]
```

<!-- example
config-file: above
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=80 NO_COLOR=1 subway gym
-->
```text
$ subway gym
Note: Favorite "gym" has station = ["G22"], which is a list, not one station in
quotes, so it's skipped. Fix the favorite in the config file (subway fav list
shows where), or save it again with subway fav add.
No station matches gym. Try a stop ID, or `subway search <words>`.
```

- `subway fav list` writes a note for every favorite with a problem, and gives the
  file's path. Fix the favorite there, or save it again with `subway fav add`.
- A favorite with no `station` at all is skipped without a note, unless it's the
  default.
- A favorite named like a command (`show`, `alerts`, `follow`, `search`, `fav`,
  `completions`, `help`) or a stop ID is hidden: `subway <name>` runs the command or
  shows the station. A note says so; rename it in the file.
- If the file isn't valid TOML, every favorite and setting is skipped, after a note
  that gives the line and column. `subway fav` refuses to change the file until it's
  fixed, so it never overwrites what you wrote.

See [When a favorite has a problem](../favorites/problems.md) and
[Mistakes in the config file](../config/mistakes.md).

## No colors, or the wrong colors

- Colors show only on a terminal. Piped or written to a file, the output has none,
  and nothing can force them.
- `NO_COLOR` set to anything but an empty string turns them off. Check with
  `echo "$NO_COLOR"`.
- Colors that look off: your terminal may not show 24-bit color but say it does in
  `COLORTERM`, or show it without saying so. Unset or set `COLORTERM` to match.
- On Windows, use Windows Terminal: the old console may not display ↑ ↓ ⚠ ◆.

See [Colors, width and text](terminal.md).

## A narrow terminal

The board fits down to 40 columns by cutting destinations and showing fewer times; a
`…` at the end of a row means there are more. Widen the window, use a smaller font, or
narrow the board with `-l` and `-d`. For output to a file or a pipe, set `COLUMNS`.
See [Width](terminal.md#width).

## The bell doesn't ring

`--bell` needs `--watch` and one direction, and rings only on a terminal. What a bell
does is up to your terminal, which may play a sound, flash, show a notification or do
nothing; check its settings. See [What you hear](../watch/bell.md#what-you-hear).

## A suggested command doesn't work when pasted

The commands `subway` suggests are quoted for POSIX shells, such as bash and zsh, and
fish. In PowerShell, a quoted name may need its quotes adjusted. See
[Commands `subway` suggests](commands.md#commands-subway-suggests).
