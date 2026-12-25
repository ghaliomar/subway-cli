# Board options

Every option of `subway show`, which is also what `subway <station>` takes. Options
can come before or after the station's words.

## Only some lines

`-l` (`--line`) limits the board to some lines. Give several in one value,
separated by commas or spaces (`-l 4,5,6`, `-l '4 5'`), or repeat it
(`-l 4 -l 5`). Case doesn't matter, and a line named twice counts once.

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway union sq -l 4,5 -d down --no-alerts -->
```text
$ subway union sq -l 4,5 -d down --no-alerts
14 St-Union Sq   4   5                                          updated 11:23:55
↓ Downtown & Brooklyn
   4   Crown Hts-Utica Av now  18  28
   5   Bowling Green       12
```

Lines are routes as riders name them: `1 2 3 4 5 6 7 A B C D E F G J L M N Q R S W
Z SIR`, with `S` for each of the shuttles and `SIR` for the Staten Island Railway.
`-l` also takes the names the MTA's feeds use: `GS`, `FS` and `H` for the S, and
`SI` and `SS` for the SIR.

`6X`, `7X` and `FX` are the 6, 7 and F expresses alone. `-l 6` shows every 6,
express or not; `-l 6X` only the express, and the header shows its badge, `6◆`:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/ghosts SUBWAY_NOW=1797648452 subway junction blvd -l 7X --no-alerts -->
```text
$ subway junction blvd -l 7X --no-alerts
Junction Blvd   7◆                                              updated 21:47:32
↑ Flushing
   7◆   Flushing-Main St   4  10  23

↓ Manhattan
  No trains in the next 30 min
```

A line that doesn't exist is an error (exit code 2) that lists the lines there are:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway union sq -l AX -->
```text
$ subway union sq -l AX
error: invalid value 'AX' for '--line <LINES>': AX isn't a line; use 1 2 3 4 5 6 7 A B C D E F G J L M N Q R S W Z SIR, or 6X 7X FX for an express only

For more information, try '--help'.
```

`-l` also tells same-named stations apart: `subway bergen st -l F` is the F's Bergen
St. [Picking a station by its lines](stations.md#picking-a-station-by-its-lines) says
how it decides. Alerts don't tell a route's express from its local, so for the
alerts under the board, `-l FX` means the F.

`-l` overrides a favorite's saved lines. An empty value, `-l ''`, names no lines,
which is the same as leaving `-l` out.

## One direction

`-d` (`--direction`) shows one direction only. It takes, in any case:

| Words | Direction |
|---|---|
| `n`, `up`, `north`, `uptown` | ↑, railroad north |
| `s`, `down`, `south`, `downtown` | ↓, railroad south |
| `both` | both directions |

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway 86 st lex -d down --no-alerts -->
```text
$ subway 86 st lex -d down --no-alerts
86 St                                                           updated 11:23:55
↓ Downtown & Brooklyn
   6   Brooklyn Bridge-City Ha… now   7  16  22
   4   Crown Hts-Utica Av         3  13  18  26
   5   Bowling Green             18
```

The words follow the board's arrows, which are the MTA's railroad directions, not
the compass: `-d up` on the L is towards 8 Av, in the west. See
[Directions and platform signs](reading.md#directions-and-platform-signs).
Alerts for the other direction are left out from under the board too.

`-d` overrides a favorite's saved direction; `-d both` shows both directions of a
favorite saved with one. Any other word is an error (exit code 2):

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway union sq -d sideways -->
```text
$ subway union sq -d sideways
error: invalid value 'sideways' for '--direction <DIRECTION>': use N/up, S/down or both

For more information, try '--help'.
```

## Walking time

`--walk 6` says it takes you 6 minutes to reach the platform. The trains due sooner,
which you can't walk to in time, stay on the board, in case you run for it, but their
times are dimmed, as times of a minute or less always are. A time is dimmed when the
minutes it shows are below your walking time: `5` with `--walk 6`, but not `6`. The
window still counts from now, so `--window 30 --walk 6` shows the same trains as
`--window 30`.

The board's header says the walking time, dim, before the time, so you know why some
times are dimmed:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway bedford av --walk 6 -->
```text
$ subway bedford av --walk 6
Bedford Av                                         6 min walk · updated 11:23:55
↑ Manhattan
   L   8 Av                   now   3  11  16  23  26

↓ Canarsie - Rockaway Parkway
   L   Canarsie-Rockaway Pkwy   1   6  10  15  19  24  28
```

Where the station's name doesn't fit beside both, as on a narrow terminal, the name
keeps its line and the walking time moves to the line below, under the time:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=50 subway atlantic av -l Q --walk 6 --no-alerts -->
```text
$ subway atlantic av -l Q --walk 6 --no-alerts
Atlantic Av-Barclays Ctr   Q      updated 11:23:55
                                        6 min walk
↑ Manhattan
   Q   96 St                      1   8  16  26

↓ Brighton Beach & Coney Island
   Q   Coney Island-Stillwell …   2   9  17  25
```

It takes 0 to 60 minutes; anything else is an error (exit code 2):

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway bedford av --walk 61 -->
```text
$ subway bedford av --walk 61
error: invalid value '61' for '--walk <MINUTES>': use a whole number of minutes from 0 to 60

For more information, try '--help'.
```

A [favorite](../favorites.md) can save a walking time, which `--walk` overrides;
`--walk 0` turns it off for one run, and dims no more than usual. A favorite of
several stations has a walking time for each, shown on that station's board, and
none on the board of a station without one, so `--walk` is an error there (exit
code 2).

Dimming needs colors. Without them (`NO_COLOR`, or output to a file or a pipe), the
dimmed times look like the others, though the header still says the walking time.
Scripts should read the [JSON](../json/show.md#the-board) instead: `walk` gives the
walking time,
and each train's `catchable` says whether it's due in that many minutes or more.

## How far ahead

`--window` says how many minutes ahead to look, from 1 to 90. It's 30 unless you
give it, or the config file sets another default with `window` in its
[settings](../config.md#settings):

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway bedford av --window 10 -->
```text
$ subway bedford av --window 10
Bedford Av                                                      updated 11:23:55
↑ Manhattan
   L   8 Av                   now   3

↓ Canarsie - Rockaway Parkway
   L   Canarsie-Rockaway Pkwy   1   6
```

Anything outside 1 to 90 is an error (exit code 2):

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway bedford av --window 0 -->
```text
$ subway bedford av --window 0
error: invalid value '0' for '--window <MINUTES>': use a whole number of minutes from 1 to 90

For more information, try '--help'.
```

When no train is due in the window, the board says when the next one is, if it's
within three hours (see [When no train is due](reading.md#when-no-train-is-due)).

## Trip IDs

`--trips` gives each train's trip ID, the MTA's name for its trip, such as
`063100_6..S01R`. Each train then has a row of its own, soonest first, with its ID
after its time, dim:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway bedford av -d down --window 10 --trips -->
```text
$ subway bedford av -d down --window 10 --trips
Bedford Av                                                      updated 11:23:55
↓ Canarsie - Rockaway Parkway
   L   Canarsie-Rockaway Pkwy   1  067700_L..S
   L   Canarsie-Rockaway Pkwy   6  068150_L..S
```

IDs are always shown whole: where they don't fit beside the times with the
destinations uncut, as on a narrow terminal, each goes on the line below its row,
under the destination:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=40 subway bedford av -d down --window 10 --trips -->
```text
$ subway bedford av -d down --window 10 --trips
Bedford Av              updated 11:23:55
↓ Canarsie - Rockaway Parkway
   L   Canarsie-Rockaway Pkwy   1
       067700_L..S
   L   Canarsie-Rockaway Pkwy   6
       068150_L..S
```

When no train is due in the window, the line that says when the next one is ends
with its trip ID:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/last-stops/rerouted SUBWAY_NOW=1798032336 subway w 4 st -l E -d up --trips --no-alerts -->
```text
$ subway w 4 st -l E -d up --trips --no-alerts
W 4 St-Wash Sq   E                                              updated 08:25:36
↑ Uptown - Queens
  No trains in the next 30 min · next in 53 min · trip 055300_E..N55R
```

A train whose ID in the MTA's data isn't usable has none.

A trip ID names exactly one train, so you can follow it with
`subway follow --trip 068150_L..S` (see [By trip ID](../follow/picking.md#by-trip-id)). The
[JSON](../json/show.md#trains) always has trip IDs, as `trip_id`, so `--trips` changes
nothing
there.

## Alerts on or off

`--no-alerts` leaves the alerts out from under the board; the board above under
[One direction](#one-direction) has none. `subway` then doesn't fetch them either.
`alerts = false` in the config file's [settings](../config.md#settings) does the same every
time, and `--alerts` turns them back on for one run. If you give both options, the
last one counts. In the JSON, `alerts` is then `null`.

## JSON

`--json` prints the board as JSON, one object on one line, for scripts. It has every
train with its trip ID, `catchable` and `likely_ghost`, every alert in full rather
than the board's first four, and the notes and warnings. With `--watch`, it prints
one line per refresh (JSON Lines). Errors are still text, on stderr, with the same
exit codes. [`subway show --json`](../json/show.md) describes every field.

## Watching and the bell

- `-w` (`--watch`) keeps the board up and redraws it every 30 seconds until you
  press Ctrl-C.
- `--interval <SECONDS>` sets how often, 10 seconds or more; the config file's
  `interval` setting changes the default. Without `--watch` it does nothing.
- `--bell <MINUTES>`, from 1 to 60, rings the terminal's bell when a train gets
  that close. It needs `--watch` and one direction, and can't be used with
  `--json`:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway bedford av -d up --bell 5 -->
```text
$ subway bedford av -d up --bell 5
--bell works only with --watch (-w), which keeps the board up to ring when a
train gets close.
```

[The bell](../watch/bell.md) has the details.

## Where settings come from

For each setting, the first of these that has one wins:

1. The command line: `-l`, `-d`, `--walk`, `--window`, `--interval`, `--alerts` or
   `--no-alerts`.
2. The favorite you named, for its lines, direction and walking time.
3. The config file's `[settings]`, for `window`, `interval` and `alerts`.
4. The built-in default: every line, both directions, no walking time, a 30-minute
   window, a 30-second interval, alerts on.

[The config file](../config.md) describes the settings.
