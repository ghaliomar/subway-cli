# Commands and options

This page lists every command and option `subway` has, each linked to the chapter
that explains it. `subway --help` and `subway help <command>` print the same options,
with a longer description of each.

## The `subway` command

| Form | What it does |
|---|---|
| `subway <station>...` | Short for `subway show <station>...`. Whenever the first word isn't a command's name or `-h`, `--help`, `-V` or `--version`, `show` is put in front of it: `subway -l L bedford av` is `subway show -l L bedford av`. The same goes for a first word that isn't valid UTF-8, which `show` then refuses as a usage error (exit code 2), as every command refuses an argument that isn't UTF-8. |
| `subway` | Shows your [default favorite](../favorites.md#the-default-favorite), if the config file names one. With no default, it prints the help and exits with code 2. |
| `subway -h`, `subway --help` | The help: a summary with `-h`, the long form with `--help`. Every command and subcommand takes them too. |
| `subway -V`, `subway --version` | Prints the version, as `subway 0.3.0`. Only at the top level: `subway show -V` is a usage error. |
| `subway help [<command>...]` | The long help of a command, as in `subway help show` or `subway help fav add`. |

A station's words don't need quotes: `subway union sq` and `subway 'union sq'` are the
same. `--` ends the options, so the words after it are read as a station or a
favorite's name even if they start with `-`, as in `subway -- -x`.

There are no aliases or hidden options.

## Commands

### `subway show`

`subway show [OPTIONS] [STATION]...` shows the next trains at a station. See
[The board](../board.md).

| Option | Values | What it does |
|---|---|---|
| `[STATION]...` | name, stop ID or favorite | The station. Left out, the default favorite. A stop ID comes first, then a favorite's name, then a station's name. |
| `-l`, `--line <LINES>` | [lines](#lines) | Only these lines. Also picks among stations of the same name, as in `subway bergen st -l F`. Overrides a favorite's lines. |
| `-d`, `--direction <DIRECTION>` | [direction](#directions) | Only one direction. Overrides a favorite's; `-d both` shows both. |
| `-w`, `--watch` | | Keeps refreshing until Ctrl-C. See [Watch mode](../watch.md). |
| `--interval <SECONDS>` | 10 or more; default 30 | Seconds between refreshes. Only with `--watch`; ignored without it. |
| `--window <MINUTES>` | 1 to 90; default 30 | How many minutes ahead to show. |
| `--walk <MINUTES>` | 0 to 60 | Minutes to walk to the platform; sooner trains are dimmed. Overrides a favorite's; `0` turns it off. An error with a favorite of several stations. |
| `--bell <MINUTES>` | 1 to 60 | Rings the terminal bell when a train gets this close. Needs `--watch` and one direction; can't be used with `--json`. See [The bell](../watch/bell.md). |
| `--alerts` | | Shows service alerts under the board (the default). |
| `--no-alerts` | | Leaves the alerts out. |
| `--trips` | | Gives each train its own row with its trip ID. Ignored with `--json`, which always has the trip IDs. |
| `--json` | | Prints the board as [JSON](../json/show.md); one line per refresh with `--watch`. |

### `subway alerts`

`subway alerts [OPTIONS] [STATION]...` shows service alerts in full. See
[subway alerts](../alerts/the-alerts-command.md).

| Option | Values | What it does |
|---|---|---|
| `[STATION]...` | name, stop ID or favorite | The station's alerts. The default favorite doesn't apply here: without a station or `-l`, you get the disruptions across the whole system. |
| `-l`, `--line <LINES>` | [lines](#lines) | Only these lines. Alerts don't tell an express from its local, so `-l 6X` means the 6. |
| `-d`, `--direction <DIRECTION>` | [direction](#directions) | Only one direction. `up` or `down` needs a station, a favorite or `-l`; `both` is accepted anywhere. |
| `--upcoming` | | Lists the alerts starting in the coming days instead, each at its next start. |
| `--days <DAYS>` | 1 to 30; default 7 | How far ahead `--upcoming` looks. Only with `--upcoming`; a usage error without it. |
| `--json` | | Prints the alerts as [JSON](../json/alerts.md). |

### `subway follow`

`subway follow <STATION>... [-l <LINE>] [-d <DIRECTION>] [OPTIONS]` picks a train at a
station and follows it along its trip; `subway follow [<STATION>...] --trip <TRIP_ID>
[OPTIONS]` follows a trip by its ID. See [Following a train](../follow.md).

| Option | Values | What it does |
|---|---|---|
| `[STATION]...` | name, stop ID or favorite of one station | Where to pick the train. With `--trip`, the stop to mark as yours. Needed unless `--trip` is given; the default favorite never applies. |
| `-l`, `--line <LINE>` | one [line](#lines) | The train's line. Needed where several lines stop. Can't be used with `--trip`. |
| `-d`, `--direction <DIRECTION>` | [direction](#directions) | The train's direction. Needed where trains go both ways. Can't be used with `--trip`. |
| `--next <N>` | 1 to 10; default 1 | Which train to follow, counting from the next one due, among those due in the next 3 hours. Can't be used with `--trip`. |
| `--trip <TRIP_ID>` | 1 to 64 printable ASCII characters, no spaces | Follows this trip, as `subway <station> --trips` shows its ID. |
| `-w`, `--watch` | | Keeps following until the trip ends or won't stop at your station, or Ctrl-C. |
| `--interval <SECONDS>` | 10 or more; default 30 | Seconds between refreshes. Only with `--watch`; ignored without it. |
| `--all-stops` | | Shows every stop, even those far from the train. Ignored with `--json`, which always has every stop. |
| `--alerts`, `--no-alerts` | | As for `show`. |
| `--json` | | Prints the trip as [JSON](../json/follow.md); one line per refresh with `--watch`. |

`subway follow` alone prints its help and exits with code 2.

### `subway search`

`subway search [OPTIONS] <WORDS>...` finds stations, their stop IDs and their
accessibility, at most 10, best first. See
[Finding stations with search](../board/stations.md#finding-stations-with-search).

| Option | What it does |
|---|---|
| `<WORDS>...` | What to search for. Needed. |
| `--accessible` | Only stations accessible on at least one line. |
| `--json` | Prints the stations as [JSON](../json/search.md). |

It always writes a note to stderr that it can't see elevator outages. With no match, it
says so and exits with code 1.

### `subway fav`

Manages favorites. See [Favorites](../favorites.md). `subway fav` alone prints its
help and exits with code 2.

| Command | Options | What it does |
|---|---|---|
| `subway fav add <NAME> <STATION>...` | `-l <LINES>`, `-d <DIRECTION>`, `--walk <MINUTES>` (0 to 60; `0` saves none), `--append` | Saves a favorite, replacing one of the same name whole. With `--append`, adds the station to it instead. The station is a name or a stop ID, not another favorite. `-d both` saves no direction. |
| `subway fav rm <NAME>` | `--station <STATION>...`, `-l <LINES>` | Removes the favorite, or with `--station`, one of its stations. `-l` picks among entries for the same station with other lines, and needs `--station`; `-l ''` picks the entry without lines. |
| `subway fav list` | `--json` | Lists the favorites, marks the default, and gives the config file's path. With `--json`, as [JSON](../json/fav-list.md). |
| `subway fav default [NAME]` | `--clear` | Makes a favorite the default, which `subway` alone shows. `--clear` clears it. Give a name or `--clear`, not both. |

### `subway completions`

`subway completions <SHELL>` prints a completion script for `bash`, `elvish`, `fish`,
`powershell` or `zsh`. Where to save it is in [Installing](../install.md), with the man
page. Any other shell is a usage error that lists them:

<!-- example: subway completions tcsh -->
```text
$ subway completions tcsh
error: invalid value 'tcsh' for '<SHELL>'
  [possible values: bash, elvish, fish, powershell, zsh]

  tip: a similar value exists: 'zsh'

For more information, try '--help'.
```

## Values

These rules hold wherever an option takes the value. A value outside them is a usage
error, exit code 2, that says what's accepted.

### Lines

`-l` takes the lines as riders name them, in any case: `1` to `7`, `A` to `G`, `J`,
`L`, `M`, `N`, `Q`, `R`, `S` (the shuttles), `W`, `Z` and `SIR` (the Staten Island
Railway). `6X`, `7X` and `FX` mean only the express. `-l 6` includes the 6 express.

- Repeat the option, or put several lines in one value, separated by commas or
  spaces: `-l 4,5,6`, `-l '4 5 6'` and `-l 4 -l 5 -l 6` are the same.
- A line named twice counts once. `-l ''` names no lines, which means all of them.
- The names the MTA's feeds use work too: `GS`, `FS` and `H` are the `S`; `SI` and
  `SS` are the `SIR`.
- A line that doesn't exist is an error that lists the lines there are:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=80 NO_COLOR=1 subway union sq -l AX -->
```text
$ subway union sq -l AX
error: invalid value 'AX' for '--line <LINES>': AX isn't a line; use 1 2 3 4 5 6 7 A B C D E F G J L M N Q R S W Z SIR, or 6X 7X FX for an express only

For more information, try '--help'.
```

A favorite's `lines` in the config file follow the same rules; see
[The config file](../config.md).

### Directions

`-d` takes, in any case:

| Words | Means | On the board |
|---|---|---|
| `n`, `up`, `north`, `uptown` | The MTA's northbound | ↑ |
| `s`, `down`, `south`, `downtown` | The MTA's southbound | ↓ |
| `both` | No one direction | |

These are the MTA's railroad directions, which aren't always the compass's: north is
uptown in Manhattan, but west on the L, towards 8 Av. The board labels each direction
with its platform signs. A favorite's `direction` in the config file takes the same
words.

### Numbers

| Option | Accepted | Default |
|---|---|---|
| `--window` | 1 to 90 minutes | 30, or `window` in the config file |
| `--interval` | 10 seconds or more | 30, or `interval` in the config file |
| `--walk` | 0 to 60 minutes | none, or the favorite's |
| `--bell` | 1 to 60 minutes | none |
| `--next` | 1 to 10 | 1 |
| `--days` | 1 to 30 days | 7 |

All are whole numbers. A value that isn't one, or is out of range, gets the range:

<!-- example
run: subway alerts --upcoming --days 40
run: subway follow union sq -l L -d up --next 11
-->
```text
$ subway alerts --upcoming --days 40
error: invalid value '40' for '--days <DAYS>': use a whole number of days from 1 to 30

For more information, try '--help'.
$ subway follow union sq -l L -d up --next 11
error: invalid value '11' for '--next <N>': use a whole number from 1 to 10

For more information, try '--help'.
```

### Trip IDs

`--trip` takes a trip ID as `subway <station> --trips` shows it: 1 to 64 printable
ASCII characters, without spaces, such as `068150_L..S`.

### Station words

A station's words, or `subway search`'s, can be at most 200 characters, counting the
spaces between them. Longer values are a usage error (exit code 2) that doesn't repeat
them.

## Options that go together

clap, the command-line parser, refuses these as usage errors (exit code 2):

- `show --bell` with `--json`.
- `alerts --days` without `--upcoming`.
- `follow --trip` with `-l`, `-d` or `--next`.
- `fav rm -l` without `--station`.
- `fav default` with both a name and `--clear`, or neither.

`subway` itself refuses these, also with exit code 2 and a message that says what to do:

- `--bell` without `--watch`, or where a station shows trains both ways.
- `--walk` with a favorite of several stations.
- `subway alerts -d up` or `-d down` without a station, a favorite or `-l`.
- `subway follow` with a favorite of several stations, or at a station where it
  needs `-l` or `-d` to pick one train.

`--alerts` and `--no-alerts` don't conflict: the last one given wins, and either beats
the config file's `alerts` setting.

Some options are accepted where they do nothing:

- `--interval` without `--watch`.
- `--trips` and `--all-stops` with `--json`, whose output always has the trip IDs and
  every stop.

## Commands `subway` suggests

Errors, notes and the line under the board's alerts often suggest a command to run
next. It's written to be pasted as it is into a POSIX shell, such as bash or zsh, or
into fish:

- A word that a shell would read specially is quoted, each word on its own, as
  `'&'` in `subway alerts w 4 st '&' wash sq`.
- A favorite's name that isn't a plain word is quoted, as in `subway alerts 'a;b'`.
- A quote or a backslash goes in double quotes, since fish reads a backslash in
  single quotes as an escape: `'bob'"'"'s'`.
- A name that starts with `-` comes after `--`, with the options ahead of it:
  `subway alerts -l L -- -x`.
- The command isn't split over two lines. On a narrow terminal it moves to a line of
  its own, and only one too long for a whole line wraps.

Here a favorite called `a;b`, which `subway fav add` accepts, gets its name quoted:

<!-- example
setup: subway fav add 'a;b' union sq -l 4,5,6 -d up
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=80 NO_COLOR=1 subway 'a;b'
-->
```text
$ subway 'a;b'
14 St-Union Sq   4   5   6                                      updated 11:23:55
↑ Uptown & The Bronx
   4   Woodlawn            now   7  15  25
   6   Pelham Bay Park     now   9  17  25
   5   Eastchester-Dyre Av  18

• Reduced    5  runs every 20 minutes · Nov 14 - 15, Sat and Sun, days and
            evenings
• Reduced    6  runs every 8 minutes · Nov 14 - 15, Nov 21 - 22, Nov 28 - 29,
            Dec 5 - 6, and Dec 12 - 13, Sat and Sun, days and evenings
  + 1 more alert on these lines · subway alerts 'a;b'
```

In PowerShell, a quoted name may need its quotes adjusted.
