# Watch mode

`--watch` (or `-w`) keeps a board on the screen and refreshes it until you stop it,
so you can leave it in a corner while you get ready to go:

```text
$ subway union sq -l 4,5,6 -w    # refreshing every 30 seconds
$ subway -w                      # the default favorite, refreshing
$ subway home -d up -w --bell 5  # ring the bell when a train is 5 minutes away
```

It works wherever a board does: a station, a stop ID, a favorite, a favorite of
several stations, or the default favorite. `subway follow --watch` follows one train
until its trip ends, with rules of its own for trains that are renamed, go missing
or finish; that's in [Following a train](follow.md).
`subway alerts` and `subway search` have no watch mode.

## How often it refreshes

A watched board refreshes every 30 seconds. `--interval` changes that for one run,
in whole seconds, 10 or more, with no upper limit:

```text
$ subway union sq -w --interval 15
```

The `interval` [setting](config.md#settings) changes the default, as `interval = 15`
in the config file's `[settings]`; `--interval` overrides it. A setting under 10, or
one that isn't a whole number, is ignored with a note, and 30 applies.

`--interval` does something only with `--watch`. Without it, a valid value is accepted
and ignored, so `subway union sq --interval 15` shows one board. A value under 10 is a
usage error (exit 2) either way:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=80 NO_COLOR=1 subway bedford av -w --interval 9 -->
```text
$ subway bedford av -w --interval 9
error: invalid value '9' for '--interval <SECONDS>': use a whole number of seconds, 10 or more

For more information, try '--help'.
```

The interval counts from the start of one refresh to the start of the next, fetching
included. Fetching a feed can take up to its 10 second timeout, and that doesn't push
the next refresh back; a refresh that takes longer than the interval is followed by
the next at once.

The trip feeds are fetched on every refresh. The service alerts change slowly, so
they're fetched again only every 2½ minutes. If that fails, the board keeps showing
the last alerts that loaded, and the next refresh tries again.

## On a terminal

On a terminal, each board is drawn over the last, in place, with the cursor hidden
so it doesn't flicker across the board. The board isn't drawn on the terminal's
alternate screen, so when you stop watching, the last board stays where it is, and
the cursor comes back.

Each board is laid out for the terminal's size at the time it's drawn: its own width,
whatever `COLUMNS` says. If you resize the terminal, the next refresh is laid out for
the new size, on a cleared screen, starting from the top.

A board taller than the terminal is cut to fit, ending in a `…` (dim, in color), so
the station's name stays on the top row. It takes one row less than the terminal has,
leaving the bottom row for the cursor. This is the first board of `subway union sq
-w` on a terminal 80 columns wide and 12 rows high:

<!-- example
skip: needs a pseudo-terminal
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 NO_COLOR=1 subway union sq -w
note: stdout an 80×12 terminal; the first frame, control codes removed
-->
```text
14 St-Union Sq                                                  updated 11:23:55
↑ Uptown & Queens · 8 Av · Uptown & The Bronx
   4   Woodlawn                 now   7  15  25
   6   Pelham Bay Park          now   9  17  25
   N   Astoria-Ditmars Blvd     now  11  19
   L   8 Av                       2   6  10  18  23
   Q   96 St                      3   6  15  23  29
   R   Forest Hills-71 Av         4  10  29
   5   Eastchester-Dyre Av       18

…
```

When you stop watching, a board that was cut is drawn once more, in full, so the
whole of it is left on the screen and in the terminal's scrollback.

The `updated` time in the header is when the board was drawn. It moves on with every
refresh, even when no new data came in; the board then says so (see
[When the feeds can't be reached](#when-the-feeds-cant-be-reached)).

## Stopping

Press Ctrl-C to stop. The last board stays on the screen, the cursor comes back, and
`subway` exits with code 0. If the board is being drawn when you press it, it's
finished first, so it's never left half drawn; `subway` doesn't wait for feeds being
fetched. `SIGTERM`, which `kill` and `timeout` send, and on Unix `SIGHUP`, sent when
the terminal is closed, stop it the same way, with exit code 0.

Ctrl-Z suspends it as usual, with the cursor shown for the shell. When you bring it
back with `fg`, the screen is cleared and the board drawn again from the top.

A watched board never ends by itself. Other ways it ends:

- **No feed has loaded since watching began:** the first refresh fails as a single
  board would, with `Couldn't load the MTA's realtime feeds (…)` on stderr, and exit
  code 1. Once a feed has loaded, failures don't end it (see below).
- **Ctrl-C can't be caught**, which shouldn't happen: watching doesn't start, with
  `Couldn't start watching: Ctrl-C can't be caught (…)`, and exit code 1.
- **The program reading its output stops,** as `head` does in
  `subway union sq -w | head -5`: `subway` exits quietly, with code 0.

All exit codes are in [Exit codes](reference/exit-codes.md).

## Into a file or a pipe

When the output isn't a terminal, nothing is redrawn: each board is written after the
last, with a blank line between them, and no control codes. The width is what it is
for a single board: `COLUMNS`, or else the width of the terminal on another stream,
or else 80. Here, two refreshes 10 seconds apart:

<!-- example
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435,1794673495 COLUMNS=80 NO_COLOR=1 subway bedford av -w --interval 10
views: 2
shows: stdout
prompt: none
note: as with `> out.txt`, stopped after the second board
-->
```text
Bedford Av                                                      updated 11:23:55
↑ Manhattan
   L   8 Av                   now   3  11  16  23  26

↓ Canarsie - Rockaway Parkway
   L   Canarsie-Rockaway Pkwy   1   6  10  15  19  24  28

Bedford Av                                                      updated 11:24:55
↑ Manhattan
   L   8 Av                     2  10  15  22  25

↓ Canarsie - Rockaway Parkway
   L   Canarsie-Rockaway Pkwy now   5   9  14  18  23  27
```

For output a program can read, use `--json` instead (see [JSON Lines](#json-lines)).

## When the feeds can't be reached

If none of the MTA's trip feeds can be reached on a refresh, watching goes on. The
board is drawn from the last data that loaded, with the minutes counted from the
current time, so trains that have left drop off, and a warning says the feeds are
being retried. Once that data is more than 2 minutes old, another warning says how
old. Here the feeds load for the first board and fail from the second on, two refreshes
a minute and then two minutes apart:

<!-- example
run: SUBWAY_FIXTURES=tests/fixtures:tests/fixtures/alerts.json SUBWAY_NOW=1794673435,1794673495,1794673615 COLUMNS=80 NO_COLOR=1 subway bedford av -d up -w --interval 10
views: 3
shows: stdout
prompt: none
note: as with `> out.txt`, stopped after the third board. The second path isn't a directory, so every feed fails from the second refresh on.
-->
```text
Bedford Av                                                      updated 11:23:55
↑ Manhattan
   L   8 Av now   3  11  16  23  26

Bedford Av                                                      updated 11:24:55
↑ Manhattan
   L   8 Av   2  10  15  22  25
⚠ Couldn't reach the MTA's realtime feeds; retrying every 10 s

Bedford Av                                                      updated 11:26:55
↑ Manhattan
   L   8 Av now   8  13  20  23  28
⚠ Data is 3 min old; times may be off
⚠ Couldn't reach the MTA's realtime feeds; retrying every 10 s
```

The age counts from the oldest feed's own timestamp, so `Data is 3 min old` also
shows when the feeds load but the MTA's data itself is behind, as it does on a single
board. When only some feeds fail, the board says which, as `⚠ Couldn't load A C E
(timed out)`, and shows the trains of the rest, as a single board does (see
[the board](board.md)).

## A favorite of several stations

A favorite of several stations shows all its boards, one above the other, on every
refresh, all from the same fetch. If they're taller than the terminal, the frame is
cut at the bottom like a long board, and drawn in full when you stop.

## Windows

Windows Terminal, and recent versions of the console window, redraw the board in
place. The old console window can't: there each board is written after the last, as
into a file, though in color, and the bell still rings. So it is on a console that
can redraw if stderr is redirected, as in `subway union sq -w 2> log`, since Windows
switches on cursor control for stdout and stderr together.

On a Windows console, a watched board is laid out a column narrower than the window,
leaving its last column empty: a line that fills a whole row would take two there.
More on terminals and Windows is in [Colors, width and text](reference/terminal.md).

## JSON Lines

With `--json`, watch mode prints one JSON object per refresh, each on a line of its
own ([JSON Lines](https://jsonlines.org/)), even on a terminal. Nothing is redrawn,
cut or colored, and nothing rings: `--bell` can't be used with `--json`. Each line is
the same object `subway <station> --json` prints, with the same fields (see
[JSON output](json.md)). Ctrl-C waits for the line being written to be finished, so a
program reading the lines never gets half of one, and exits with code 0.

When the feeds can't be reached, each line has the trains from the last data that
loaded, every feed that failed on that refresh in `warnings.failed_feeds`, and the
data's age in `warnings.stale_minutes` once it's more than 2 minutes old. The same
refreshes as above, through `jq`:

<!-- example
skip: uses jq
run: SUBWAY_FIXTURES=tests/fixtures:tests/fixtures/alerts.json SUBWAY_NOW=1794673435,1794673615 subway bedford av -d up -w --interval 10 --json --no-alerts | jq -c '{updated, minutes: [.directions[].arrivals[].minutes], stale_minutes: .warnings.stale_minutes, failed_feeds: (.warnings.failed_feeds | length)}'
note: subway stopped with SIGINT after the second line
-->
```text
$ subway bedford av -d up -w --interval 10 --json --no-alerts | jq -c '{updated, minutes: [.directions[].arrivals[].minutes], stale_minutes: .warnings.stale_minutes, failed_feeds: (.warnings.failed_feeds | length)}'
{"updated":"2026-11-14T11:23:55-05:00","minutes":[0,3,11,16,23,26],"stale_minutes":null,"failed_feeds":0}
{"updated":"2026-11-14T11:26:55-05:00","minutes":[0,8,13,20,23,28],"stale_minutes":3,"failed_feeds":8}
```

Notes about the config file go to stderr once, when watching starts, and are repeated
in `warnings.notes` on every line.

## The bell

`--bell 5` rings the terminal's bell when a train gets to 5 minutes away, so you can
watch the board in another window and still know when it's time to go. It takes 1 to
60 minutes, and works only with `--watch`.

### When it rings

A train rings the bell when the minutes the board shows for it come down to the
bell's minutes or fewer. Each train rings it once:

- A prediction that goes from 5 to 6 and back to 5 doesn't ring again. The next train
  rings when it gets there.
- A train that's already that close when you start watching rings at once.
- The MTA sometimes renames a trip partway, dropping the end of its ID
  (`023950_6..S01R` becomes `023950_6..S`). A train that has rung is known by both, so
  it doesn't ring again under its new name. Trains that have rung are remembered for
  two hours after they were last on the board.
- When several trains come within reach on the same refresh, the bell rings once.

Here, the downtown 6 at 103 St comes within reach of `--bell 3` on the third refresh,
from recorded feeds. The countdown under the trains is the [status
line](#the-status-line):

<!-- example
skip: needs a pseudo-terminal
run: SUBWAY_FIXTURES=tests/fixtures/follow/1:tests/fixtures/follow/2:tests/fixtures/follow/3 SUBWAY_NOW=1797672514,1797672544,1797672634 NO_COLOR=1 subway 103 st lex -d down --bell 3 -w --interval 10 --no-alerts
note: stdout an 80×24 terminal; the first frame, control codes removed
-->
```text
103 St                                                          updated 04:28:34
↓ Downtown
   6   Brooklyn Bridge-City Ha…   5  23
   4   New Lots Av               12
Bell in 2 min, for the 6 to Brooklyn Bridge-City Hall
```

<!-- example
skip: needs a pseudo-terminal
run: SUBWAY_FIXTURES=tests/fixtures/follow/1:tests/fixtures/follow/2:tests/fixtures/follow/3 SUBWAY_NOW=1797672514,1797672544,1797672634 NO_COLOR=1 subway 103 st lex -d down --bell 3 -w --interval 10 --no-alerts
note: the run above; the last line of each of the three frames, control codes removed; the bell rang with the third
-->
```text
Bell in 2 min, for the 6 to Brooklyn Bridge-City Hall
Bell in 1 min, for the 6 to Brooklyn Bridge-City Hall
Bell rang just now! The 6 to Brooklyn Bridge-City Hall is due in 2 min
```

The train was 2 minutes away by the third refresh, past 3, and rang then: a train
that's within reach rings, whatever it showed before.

### With a walking time

With a walking time, from `--walk` or the favorite, the minutes count from when you
have to leave: `--walk 6 --bell 2` rings when a train is 8 minutes away. A train you
can no longer walk to in time, under 6 minutes, doesn't ring; the board dims it.
Here the L due in 3 minutes is too soon to reach, and the one in 11 will ring in 3
minutes, at 8:

<!-- example
skip: needs a pseudo-terminal
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 NO_COLOR=1 subway bedford av -d up --walk 6 --bell 2 -w --interval 10 --no-alerts
note: stdout an 80×24 terminal; the first frame, control codes removed
-->
```text
Bedford Av                                         6 min walk · updated 11:23:55
↑ Manhattan
   L   8 Av now   3  11  16  23  26
Bell in 3 min, for the L to 8 Av
```

The bell looks as far ahead as it needs, past the board's window: `--walk 30
--bell 5` rings for a train 35 minutes away, though the board shows the next 30. Here
the board shows 10 minutes, and the bell rings for a train 16 minutes away, with a
13 minute walk:

<!-- example
skip: needs a pseudo-terminal
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 NO_COLOR=1 subway bedford av -d up --window 10 --walk 13 --bell 3 -w --interval 10 --no-alerts
note: stdout an 80×24 terminal; the first frame, control codes removed; the bell rang
-->
```text
Bedford Av                                        13 min walk · updated 11:23:55
↑ Manhattan
   L   8 Av now   3
Bell rang just now! The L to 8 Av is due in 16 min
```

A favorite of several stations counts each station's own walking time, and a train
rings once, at whichever station it first comes within reach of. A walking time is given
with [`--walk`](board/options.md#walking-time) or saved with a [favorite](favorites.md).

### Which trains count

The bell needs one direction, since a bell for either platform helps no one. It comes
from `-d up` or `-d down`, or the favorite's saved direction. At the end of a line,
where the board shows one direction, that's the one it rings for. Without one, or
with `-d both`, it's a usage error (exit 2):

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=80 NO_COLOR=1 subway bedford av -w --bell 5 -->
```text
$ subway bedford av -w --bell 5
--bell rings for one direction, and Bedford Av shows trains both ways. Pick one
with -d up or -d down.
```

For a favorite, the message also gives the command that saves a direction with it,
as `subway fav add home L08 -d up`. For a favorite of several stations, every station
needs one: `-d` gives all of them the same, or each saves its own.

`-l` narrows which trains count, as it narrows the board: `subway union sq -l L -d up
-w --bell 3` rings only for the L.

Some trains never ring:

- **A train marked `?`**, which hasn't left its first stop on time and may not come
  (see [the board](board.md)). If it loses the mark, as when it finally leaves, it
  rings then, if it's still within reach.
- **A train the MTA's data gives no trip ID.** It can't be told apart from one refresh
  to the next, so the bell couldn't ring for it only once. Nearly all trains have
  one.
- **A train you can't walk to in time**, as above.

### The status line

On a terminal, a line under the trains, above any warnings and alerts, says where the
bell stands, so you can tell it's working with the sound off. It's dim while the bell counts down or is set, and
bold once it has rung:

| The line | When |
|---|---|
| `Bell in 3 min, for the L to 8 Av` | A train will ring it in 3 minutes. |
| `Bell set for 5 min, counting your 25 min walk` | No train will ring it as far ahead as the bell looks. The walk part only with a walking time. |
| `Bell rang just now! The L to 8 Av is due in 3 min` | It rang on this refresh. |
| `Bell rang 2 min ago! The L to 8 Av is due in 1 min` | It rang earlier, and that train is still coming. |
| `Bell rang 4 min ago! The L to 8 Av is due now` | The train is due within the minute. |
| `Bell rang 4 min ago! That train has left. Next bell in 1 min.` | The train has left; the next one rings in 1 minute. The last part only if a train will ring it. |

<!-- example
skip: the table above holds lines from frames on a pseudo-terminal
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673735,1794673915,1794674035,1794674155,1794674185 NO_COLOR=1 subway bedford av -d up --walk 2 --bell 1 -w --interval 10 --no-alerts
note: frames 1 to 5: "Bell in 3 min", "just now", "2 min ago", "due now", "has left"
run: SUBWAY_FIXTURES=tests/fixtures/follow/1 SUBWAY_NOW=1797672514 NO_COLOR=1 subway 103 st lex -d down --walk 25 --bell 5 -w --interval 10 --no-alerts
note: "Bell set"; on an 80×24 terminal, control codes removed
-->

When several trains rang it at once, the line names the soonest still coming, and
once they've all left, says `Those trains have left.` With a walking time saved for
only one of several stations, the set line says `counting your 6 min walk to Bedford
Av`; with different ones, `counting your walks`.

For a favorite of several stations, the line names the station too, as `Bell rang
just now! The L to 8 Av is due at Bedford Av in 3 min`, and comes once, under the last
board.

The line is left out when the output isn't a terminal, where the bell never rings.

### Refreshing often enough

A train stays within reach for about a minute more than the bell's minutes, since the
board rounds minutes down. Refreshes further apart than that can miss it: with
`--bell 1`, a train can come within reach and leave it between two refreshes 3
minutes apart. On a terminal, `subway` says so on stderr when watching starts, if the
interval (from `--interval` or the `interval` setting) is longer:

<!-- example
skip: needs a pseudo-terminal
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 NO_COLOR=1 subway bedford av -d up -w --bell 1 --interval 180 --no-alerts
note: stdout an 80×24 terminal; stderr only
-->
```text
Note: Refreshing every 180 s, a train can come within reach of --bell 1 and
leave it between two refreshes, about 2 minutes, without ringing. Use --interval
120 or less, or give --bell more minutes.
```

It still watches, at the interval you gave. Off a terminal there's no note, since the
bell doesn't ring there.

### What you hear

The bell is the terminal's bell character, written only when the output is a
terminal: never into a pipe or a file, and never with `--json`. It takes no room on
the screen.

What it does is the terminal's choice: a sound, a flash, a notification or a mark on
the window. iTerm2 can post a notification; Windows Terminal can play a sound or flash
the window or its taskbar button; tmux marks the window the bell rang in, and by
default passes the bell on to the terminal it runs in. Some terminals do nothing
unless their settings say otherwise: if you hear nothing, look for the bell in your
terminal's settings. The status line shows whether it rang either way.

### Mistakes it refuses

Each is a usage error, exit 2, before anything is drawn:

<!-- example
env: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=80 NO_COLOR=1
run: subway bedford av -d up --bell 5
run: subway bedford av -d up -w --json --bell 5
run: subway bedford av -d up -w --bell 0
-->
```text
$ subway bedford av -d up --bell 5
--bell works only with --watch (-w), which keeps the board up to ring when a
train gets close.
$ subway bedford av -d up -w --json --bell 5
error: the argument '--json' cannot be used with '--bell <MINUTES>'

Usage: subway show --direction <DIRECTION> --watch --json <STATION>...

For more information, try '--help'.
$ subway bedford av -d up -w --bell 0
error: invalid value '0' for '--bell <MINUTES>': use a whole number of minutes from 1 to 60

For more information, try '--help'.
```

So is `--bell` without a direction, [above](#which-trains-count). `subway follow`
has no `--bell`.
