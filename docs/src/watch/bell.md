# The bell

`--bell 5` rings the terminal's bell when a train gets to 5 minutes away, so you can
watch the board in another window and still know when it's time to go. It takes 1 to
60 minutes, and needs two things: `--watch` (`-w`), which keeps the board up, and one
direction, from `-d up` or `-d down` or a favorite's saved direction:

```sh
subway bedford av -d up -w --bell 5   # an L toward Manhattan 5 minutes away
subway home -w --bell 5               # a favorite saved with -d
```

Without either, it's a usage error (see [Which trains count](#which-trains-count) and
[Mistakes it refuses](#mistakes-it-refuses)). The rest of watching, from the interval
to Ctrl-C, is in [Watch mode](../watch.md).

## When it rings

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

By the third refresh the train was 2 minutes away, without ever showing 3, and it
rang then: a train within reach rings, whatever it showed before.

## With a walking time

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
rings once, at whichever station it first comes within reach of. A walking time is
given with [`--walk`](../board/options.md#walking-time) or saved with a
[favorite](../favorites.md).

## Which trains count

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
  (see [Trains that may not come](../board/reading.md#trains-that-may-not-come)). If
  it loses the mark, as when it finally leaves, it rings then, if it's still within
  reach.
- **A train the MTA's data gives no trip ID.** It can't be told apart from one refresh
  to the next, so the bell couldn't ring for it only once. Nearly all trains have
  one.
- **A train you can't walk to in time**, as above.

## The status line

On a terminal, a line under the trains, above any warnings and alerts, says where the
bell stands, so you can tell it's working with the sound off. It's dim while the bell
counts down or is set, and bold once it has rung:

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

## Refreshing often enough

A train stays within reach for about a minute more than the bell's minutes, since the
board rounds minutes down. Refreshes further apart than that can miss it: with
`--bell 1`, a train can come within reach and leave it between two refreshes 3
minutes apart. On a terminal, `subway` says so on stderr when watching starts, if the
interval (from `--interval` or the `interval` setting; see [How often it
refreshes](../watch.md#how-often-it-refreshes)) is longer:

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

## What you hear

The bell is the terminal's bell character, written only when the output is a
terminal: never into a pipe or a file, and never with `--json`. It takes no room on
the screen.

What it does is the terminal's choice: a sound, a flash, a notification or a mark on
the window. iTerm2 can post a notification; Windows Terminal can play a sound or flash
the window or its taskbar button; tmux marks the window the bell rang in, and by
default passes the bell on to the terminal it runs in. Some terminals do nothing
unless their settings say otherwise: if you hear nothing, look for the bell in your
terminal's settings. The status line shows whether it rang either way.

## Mistakes it refuses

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
