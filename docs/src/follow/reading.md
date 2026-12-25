# Reading the view

Here is the next downtown 6 at 14 St-Union Sq, one stop away:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow union sq -l 6 -d down -->
```text
$ subway follow union sq -l 6 -d down
 6   Brooklyn Bridge-City Hall                                  updated 11:23:55
1 min to 14 St-Union Sq · at 23 St-Baruch College

  ○   Grand Central-42 St
  │
  ○   33 St
  │
  ○   28 St
  │
  6   23 St-Baruch College                 train is here
  │
  ◉   14 St-Union Sq               1 min   your stop
  ●   Astor Pl                     2
  ●   Bleecker St                  4
  ●   Spring St                    5
  ●   Canal St                     6
  ●   Brooklyn Bridge-City Hall    8       last stop

Next 6 at your stop in 10 min

• Reduced    6  runs every 8 minutes · Nov 14 - 15, Nov 21 - 22, Nov 28 - 29,
            Dec 5 - 6, and Dec 12 - 13, Sat and Sun, days and evenings
  + 2 more alerts on these lines · subway alerts -l 6 -d down
```

From the top:

1. **The header**: the line's badge, in its official color in a terminal, and where the
   train is going, its last stop as the MTA's data has it now. On the right, `updated`
   and the time the view is for, New York time. Where both don't fit, only the time is
   kept.
2. **The headline**: how long until the train is at your stop, in bold, then where it is
   now. See [The headline](#the-headline).
3. **Warnings**, if any, in yellow with `⚠`: that the train [may not
   come](late-and-maybe.md), that it [goes somewhere else](reroutes.md) this time, or
   stops at another platform of your station.
4. **The track**, with the train on it. See [The track](#the-track).
5. **A dim line about the next train**, while yours is coming, or once yours is no longer
   the answer, the command that follows the next one. See [The next
   train](next-train.md).
6. **Service alerts** for the train's line and direction, and warnings about the data.
   See [Alerts under the train](#alerts-under-the-train).

## The track

The track is drawn down the screen, one stop to a row, in the order the train makes
them. Each mark says what the stop is to the train:

| Mark | Meaning |
|---|---|
| The line's badge (`6`, `L`, `SIR`) | The train. It's the only thing drawn in the line's color as a badge, so nothing else can be taken for it. |
| `◉` | Your stop: the station you picked the train at. It says `your stop` beside it. |
| `●` | A stop ahead, with the minutes until the train is due there. |
| `○` | A stop the train has left. These, and the track between them, are dim. |
| `┊ 9 stops not shown` | Stops left out, far from both the train and your stop. |
| `│` | The track between two stops: room for the train to be drawn between them. |
| `last stop` | Beside the trip's last stop. |

### The train

The train's badge sits on the row of the stop it's at, or on a row of its own between
two stops. The words beside it say what it's doing:

- `on its way`: between two stops, the badge on the row between them.
- `train is here`: stopped at a stop. At your stop, the row says `your stop · train is
  here`.
- `waiting to leave`: at its first stop, which it hasn't left yet.
- `position unknown`: the MTA doesn't say where the train is. The view then says nothing
  of where it is, and names the stop it's next due at.
- `no train yet`: the MTA has no train for the trip yet, only its schedule. The badge is
  dim, and it stays at the trip's first stop, or where the schedule was when `subway`
  found the trip, since no train moves it. See [Trips with no
  train](late-and-maybe.md#trips-with-no-train-assigned).
- `last seen here`: the train has gone from the MTA's data, and this is where it was
  last. See [Watching a train](watching.md#a-train-that-goes-missing).

Where the train is always comes from where the MTA reports it, not from a guess based on
its times: predicted times run ahead of a train that's held.

### Minutes

Each stop ahead has the minutes until the train is due there, rounded down. Your stop's
have `min` after them.

- `<1` is under a minute.
- `due`, at the train's next stop, means its time there has passed but the MTA doesn't
  report the train there yet.
- `3+` is at least 3 minutes, for a train that's [running late](late-and-maybe.md#late-trains).
- `8?`, dim, is for a train that [may not come](late-and-maybe.md#trains-that-may-not-come).
- A stop has no minutes where the MTA's times can't be right, as when they'd have the
  train there sooner than at a stop before it. Your stop always has a time.

### Stops the train has left

The MTA's data lists only the stops ahead of a train, so `subway` sees stops go from
one refresh to the next. When it first finds a train, it works out the stops behind it
from the trains behind it on the same line, and leaves out any they don't confirm. So
at first there may be few `○` stops, or none.

Once the train has left your stop, your stop stays on the track, dim, with when it
left: `your stop · left 4:30 AM`, or just `left` if `subway` wasn't watching at the
time, as while a laptop sleeps. (There's an example in [Watching a
train](watching.md).)

### Stops not shown

A long trip is folded to fit: `┊ 15 stops not shown` stands for stops far from both the
train and your stop, and says how many. Above the first stop shown, it counts the stops
the train has left, as far as they're known. A `│` at the very top, with nothing above
it, means only that the trip didn't start at that stop.

`--all-stops` shows every stop instead: every stop ahead of the train, and every stop
it's known to have left, with the track drawn between all of them:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow 125 st lex -l 6 -d down --all-stops --no-alerts -->
```text
$ subway follow 125 st lex -l 6 -d down --all-stops --no-alerts
 6   Brooklyn Bridge-City Hall                                  updated 11:23:55
2 min to 125 St · left 3 Av-138 St

  ○   Longwood Av
  │
  ○   E 149 St
  │
  ○   E 143 St-St Mary's St
  │
  ○   Cypress Av
  │
  ○   Brook Av
  │
  ○   3 Av-138 St
  6   on its way
  ◉   125 St                       2 min   your stop
  │
  ●   86 St                        7
  │
  ●   59 St                       11
  │
  ●   Grand Central-42 St         14
  │
  ●   33 St                       21
  │
  ●   28 St                       22
  │
  ●   23 St-Baruch College        23
  │
  ●   14 St-Union Sq              24
  │
  ●   Astor Pl                    26
  │
  ●   Bleecker St                 27
  │
  ●   Spring St                   28
  │
  ●   Canal St                    30
  │
  ●   Brooklyn Bridge-City Hall   32       last stop

Next 6 at your stop in 11 min
```

The [JSON](../json/follow.md#trip) always has every stop, so `--all-stops` makes no
difference to it.

### When the train is near your stop

From a few stops before yours to the third stop after it, the rows hold still: the
stops keep their places on the screen, and the train moves down along them. Past the
third stop after yours, your stop moves up to the top. With
[`--watch`](watching.md), you find the train further down the same track each time you
look, rather than a new drawing.

## The headline

The line under the header is the answer in a sentence: how long until the train is at
your stop, in bold, then where it is now.

| It says | When |
|---|---|
| `8 min to 14 St-Union Sq · leaves 8 Av in 2 min` | The train is waiting at its first stop; `waiting to leave 8 Av` once it should have left |
| `Leaves in 2 min from 8 Av` | Your stop is the train's first stop |
| `3+ min to 14 St-Union Sq · late leaving 8 Av` | It should have left its first stop, or the one it's at, over a minute ago; `Was due to leave at 5:05 AM` if that's your stop |
| `Maybe 8 min to 14 St-Union Sq · scheduled to leave 8 Av in 2 min` | No train is assigned to the trip yet, so it [may not come](late-and-maybe.md); `Maybe 6+ min` and `was due to leave 8 Av` once it should have left |
| `6 min to W 4 St-Wash Sq · at Delancey St-Essex St` | It's at a stop before yours |
| `21 min to Jay St-MetroTech · left 5 Av/53 St, next 47-50 Sts-Rockefeller Ctr` | It's between two stops before yours |
| `3+ min to 14 St-Union Sq · late reaching Astor Pl` | It should have been at its next stop, before yours, over a minute ago |
| `3 min to Bedford Av · left 1 Av` | Yours is its next stop |
| `Due now at Bedford Av` | Yours is its next stop and its time has passed, but the MTA doesn't report it there yet |
| `Was due at Bedford Av at 2:10 AM · left 1 Av` | The same, over a minute after that time |
| `Was due at Bedford Av at 2:10 AM · no train yet` | The trip's time at your stop has passed by its schedule, and no train is assigned to it |
| `At Jay St-MetroTech now` | The MTA reports it at your stop |
| `Left Jay St-MetroTech 3 min ago, at 8:29 PM · next Bergen St` | It has left your stop (with a station, the [next train](next-train.md) takes the place of where it is) |
| `No longer due at Jay St-MetroTech · at 42 St-Bryant Pk` | The MTA's data no longer has it stop at yours: it was [sent another way](reroutes.md), or the data is wrong for a moment |
| `No time yet for Jay St-MetroTech · at 42 St-Bryant Pk` | The MTA's data still has it stop at yours, but doesn't say when |
| `Rerouted · this train won't stop at Jay St-MetroTech` | That has lasted 2 minutes, and the train can't have made your stop before it went |

Once the train is no longer in the MTA's data, the headline says so instead, in yellow:
`Lost track of this train 3 min ago`, `Don't count on this train`, `This train's trip is
over`. [Watching a train](watching.md) has those.

Without a station, as with `--trip` alone, the headline is about the train's next stop
and its last:

| It says | When |
|---|---|
| `Next stop 14 St-Union Sq in <1 min · last stop Canarsie-Rockaway Pkwy in 35 min` | It's on its way |
| `At 96 St · last stop South Ferry in 31 min` | It's at a stop |
| `At 219 St, late leaving · last stop Wakefield-241 St in 6+ min` | It's at a stop and should have left it |
| `Leaves in <1 min from 96 St · last stop South Ferry in 32 min` | It's waiting at its first stop |
| `Was due to leave at 9:43 PM · last stop in 67+ min` | It should have left its first stop by now |
| `Last stop Tottenville in 2 min` | Only its last stop is left |

On a terminal too narrow for some of these, the headline always takes two lines, the
second for where the train is, so that the track under it doesn't move as the words
change:

<!-- example: COLUMNS=40 SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow union sq -l 6 -d down --no-alerts -->
```text
$ subway follow union sq -l 6 -d down --no-alerts
 6   Brooklyn Bridge-City Hall  11:23:55
1 min to 14 St-Union Sq
at 23 St-Baruch College

  ○   Grand Central-…
  │
  ○   33 St
  │
  ○   28 St
  │
  6   23 St-Baruch C…      train is here
  │
  ◉   14 St-Union Sq    1 min  your stop
  ●   Astor Pl          2
  ●   Bleecker St       4
  ●   Spring St         5
  ●   Canal St          6
  ●   Brooklyn Bridg…   8

Next 6 at your stop in 10 min
```

Names that don't fit are cut with `…`, and `last stop` is the first thing to go.

## Alerts under the train

The service alerts for the train's line and direction come under it, [as under a
board](../board.md): up to four, then `+ N more`, with the command that lists them all.
They are:

- alerts along the whole line,
- alerts at the stops ahead of the train,
- service changes under way at stops it passes by.

The MTA's realtime data leaves the stops a train skips out of its list without a word.
So when the F runs express, an alert such as `Coney Island-bound F runs express from
Smith-9 Sts to Kings Hwy` is what tells you. An alert that `subway` can tell is only
about stops behind the train is counted in `+ N more`, not listed. Where the stops it
has left aren't known, such an alert can still be listed.

Here the 6 is still above the stops it skips in upper Manhattan, so the alerts that say
so are listed:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow 125 st lex -l 6 -d down -->
```text
$ subway follow 125 st lex -l 6 -d down
 6   Brooklyn Bridge-City Hall                                  updated 11:23:55
2 min to 125 St · left 3 Av-138 St

  ┊   2 stops not shown
  ○   E 143 St-St Mary's St
  │
  ○   Cypress Av
  │
  ○   Brook Av
  │
  ○   3 Av-138 St
  6   on its way
  ◉   125 St                       2 min   your stop
  ●   86 St                        7
  ●   59 St                       11
  ●   Grand Central-42 St         14
  ┊   8 stops not shown
  ●   Brooklyn Bridge-City Hall   32       last stop

Next 6 at your stop in 11 min

• Planned   In Manhattan, downtown  4  local and  6  skip 116 St, 110 St, 103
            St, 96 St, 77 St, 68 St and 51 St · Nov 13 - 16, Nov 20 - 23, and…
• Planned   In Manhattan, downtown  4   5   6  skip 86 St · Nov 13 - 16, Nov 20
            - 23, and Nov 27 - 30, Fri 9:45 PM to Mon 5:00 AM
• Reduced    6  runs every 8 minutes · Nov 14 - 15, Nov 21 - 22, Nov 28 - 29,
            Dec 5 - 6, and Dec 12 - 13, Sat and Sun, days and evenings
```

Picked at 14 St-Union Sq, the train is past those stops, so the same two alerts are
only counted:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow union sq -l 6 -d down -->
```text
$ subway follow union sq -l 6 -d down
 6   Brooklyn Bridge-City Hall                                  updated 11:23:55
1 min to 14 St-Union Sq · at 23 St-Baruch College

  ○   Grand Central-42 St
  │
  ○   33 St
  │
  ○   28 St
  │
  6   23 St-Baruch College                 train is here
  │
  ◉   14 St-Union Sq               1 min   your stop
  ●   Astor Pl                     2
  ●   Bleecker St                  4
  ●   Spring St                    5
  ●   Canal St                     6
  ●   Brooklyn Bridge-City Hall    8       last stop

Next 6 at your stop in 10 min

• Reduced    6  runs every 8 minutes · Nov 14 - 15, Nov 21 - 22, Nov 28 - 29,
            Dec 5 - 6, and Dec 12 - 13, Sat and Sun, days and evenings
  + 2 more alerts on these lines · subway alerts -l 6 -d down
```

`--no-alerts`, or `alerts = false` in the [settings](../config.md#settings), leaves them
out
(and `subway` doesn't fetch them); `--alerts` brings them back. Of the two options, the
last one given wins.
[How alerts are chosen](../alerts/how-it-works.md#alerts-for-a-followed-train)
explains how alerts are chosen and shown.

## Warnings about the data

Under the track, in yellow, the view warns when the data about this train may be
wrong:

- `Couldn't load A C E (timed out)`: the feed the train is in couldn't be loaded.
- `Data is 3 min old; times may be off`: that feed is old.
- `Couldn't reach the MTA's realtime feeds; retrying every 30 s`: with `--watch`, no
  feed loaded on the last refresh, and the view counts down from the last data that
  did.
- `Couldn't load service alerts (no connection)`: the alerts couldn't be loaded.

Every feed is fetched, to find the train, but a feed that carries other lines says
nothing about this one, so its warnings are left out. The
[JSON](../json/follow.md#the-trip) names every
feed that failed, in `warnings.failed_feeds`.
