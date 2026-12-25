# Watching a train

With `--watch` (or `-w`), `subway follow` keeps following the train, past your stop,
until its trip ends:

```text
$ subway follow union sq -l L -d down --watch
```

It refreshes every 30 seconds, or every `--interval` seconds (10 or more), or as often as
the `interval` [setting](../config.md#settings) says. The service alerts under it are
refreshed less often, as on a board. When the trip is over, it leaves the last view on
the screen and exits 0. Ctrl-C stops it sooner, also with exit 0 and the last view left
on the screen, as do SIGTERM and, on Unix, SIGHUP. [Watch mode](../watch.md) has what's
common to boards and trains: terminals, redrawing, and output that isn't a terminal,
where each view is printed after the last, as in the examples below.

With `--json`, it prints one line of JSON for each refresh instead. See
[`subway follow --json`](../json/follow.md).

While the train is near your stop, the stops hold their places on the screen and the
train moves down along them, so you find it further down the same track each time you
look. See [Reading the view](reading.md#when-the-train-is-near-your-stop).

`subway follow --watch` never switches to another train by itself. Once yours has left
your stop, the view gives the command that follows [the next train](next-train.md), and
keeps it in the last view.

## How watching ends

Watching ends by itself, with exit 0, in one of these ways:

- **The trip is over**: `This train's trip is over`, with when it was due at its last
  stop. The train is drawn at its last stop, without minutes.
- **The train won't stop at your station**: `Rerouted · this train won't stop at` your
  station. See [Reroutes](reroutes.md#a-train-that-wont-stop-at-your-station).
- **The train is lost**: `Don't count on this train`, after it has been missing for 5
  minutes. See [A train that goes missing](#a-train-that-goes-missing).
- **The trip never ran**: `This trip is over · no train was assigned to it`, for a trip
  that no train ever ran.

An L is followed to 8 Av. The MTA's data drops it at 6 Av, the stop before its last, as
it does most trains near the end; once it's due at 8 Av, its trip is over:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/follow/ending/1:tests/fixtures/follow/ending/2:tests/fixtures/follow/ending/3 SUBWAY_NOW=1798003707,1798003977,1798004007 subway follow --trip 143450_L..N --watch --interval 10 --no-alerts -->
```text
$ subway follow --trip 143450_L..N --watch --interval 10 --no-alerts
 L   8 Av                                                       updated 00:28:27
At 6 Av · last stop 8 Av in 4 min

  ┊   7 stops not shown
  ○   3 Av
  │
  ○   14 St-Union Sq
  │
  L   6 Av                      train is here
  │
  ●   8 Av              4 min   last stop

 L   8 Av                                                       updated 00:32:57
⚠ Lost track of this train 4 min ago · last seen at 6 Av
It isn't in the MTA's data, but may come back.

  ┊   7 stops not shown
  ○   3 Av
  │
  ○   14 St-Union Sq
  │
  L   6 Av                      last seen here
  │
  ●   8 Av                      last stop

 L   8 Av                                                       updated 00:33:27
This train's trip is over · it was due at 8 Av, its last stop, at 12:33 AM

  ┊   8 stops not shown
  ○   14 St-Union Sq
  │
  ○   6 Av
  │
  L   8 Av                      last stop
```

A Franklin Av shuttle trip that never had a train: its schedule goes from the MTA's
data, and once it's over, the view says so, with no stop left:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/follow/unrun/1:tests/fixtures/follow/unrun/2:tests/fixtures/follow/unrun/3:tests/fixtures/follow/unrun/4 SUBWAY_NOW=1798008020,1798008171,1798008231,1798008411 subway follow --trip 010000_FS.S01R --watch --interval 10 --no-alerts -->
```text
$ subway follow --trip 010000_FS.S01R --watch --interval 10 --no-alerts
 S   Prospect Park                                              updated 01:40:20
Was due to leave at 1:40 AM · last stop, maybe in 6 min
⚠ No train is assigned to this trip yet, so it may not come

  S   Franklin Av               no train yet
  │
  ●   Park Pl           2? min
  ●   Botanic Garden    3?
  ●   Prospect Park     6?      last stop

 S   Prospect Park                                              updated 01:42:51
Was due to leave at 1:40 AM · last stop, maybe in 6+ min
⚠ No train is assigned to this trip yet, so it may not come

  S   Franklin Av               no train yet
  │
  ●   Park Pl           2? min
  ●   Botanic Garden    3?
  ●   Prospect Park     6?      last stop

 S   Prospect Park                                              updated 01:43:51
⚠ Lost track of this trip 1 min ago · it was scheduled to leave Franklin Av
It isn't in the MTA's data, but may come back.

  S   Franklin Av               no train yet
  │
  ●   Park Pl
  ●   Botanic Garden
  ●   Prospect Park             last stop

 S   Prospect Park                                              updated 01:46:51
This trip is over · no train was assigned to it

  ●   Franklin Av
  │
  ●   Park Pl
  ●   Botanic Garden
  ●   Prospect Park             last stop
```

The last view stays on the screen in each case, with the command that follows the next
train, if there is one. On a terminal, the cursor, hidden while watching, comes back.

If no trip feed has loaded since watching began, `subway follow --watch` stops with the
error a single run would give (exit 1). Once one has, it carries on through failures: the
view keeps counting down from the last data that loaded, and says so with `Couldn't
reach the MTA's realtime feeds; retrying every 30 s`.

## Renamed and continued trips

A train keeps its trip ID nearly all the way, but now and then the MTA's data renames
it, or drops it for a moment. `subway follow --watch` keeps up:

- **A trip renamed in the usual way**, keeping its start time, line and direction, as
  `105400_2..N14R` becoming `105400_2..N`, is followed under its new ID at once, even if
  its schedule's copy stays under the old one. The view says nothing of it, as nothing
  changes for you. The [JSON](../json/follow.md#successor_of) has both IDs, the old one
  in `successor_of`.
- **A new train that continues it**: if a new train on the same line, express or not
  alike, going the same way, is due at one of its stops within 2 minutes of when it was,
  that train is taken to continue it, as when the MTA gives a train a new trip mid-line.
- **A train that moves to another line's feed**, as rerouted trains can, is followed
  there.

Here a downtown 1 at 96 St leaves the MTA's data, and a new trip, `020700_1..S03R`,
starting at 96 St a minute later, takes over from it:

<!-- example
run: SUBWAY_FIXTURES=tests/fixtures/follow/4:tests/fixtures/follow/5 SUBWAY_NOW=1797668731,1797668761 subway follow --trip 008600_1..S03R --watch --interval 10 --no-alerts
views: 2
-->
```text
$ subway follow --trip 008600_1..S03R --watch --interval 10 --no-alerts
 1   South Ferry                                                updated 03:25:31
At 96 St · last stop South Ferry in 31 min

  ┊   3 stops not shown
  ○   Cathedral Pkwy (110 St)
  │
  ○   103 St
  │
  1   96 St                                 train is here
  │
  ●   86 St                         2 min
  ●   79 St                         3
  ●   72 St                         4
  ●   66 St-Lincoln Center          6
  ┊   15 stops not shown
  ●   South Ferry                  31       last stop

 1   South Ferry                                                updated 03:26:01
Leaves in <1 min from 96 St · last stop South Ferry in 32 min

  ┊   3 stops not shown
  ○   Cathedral Pkwy (110 St)
  │
  ○   103 St
  │
  1   96 St                                 waiting to leave
  │
  ●   86 St                         2 min
  ●   79 St                         3
  ●   72 St                         5
  ●   66 St-Lincoln Center          6
  ┊   15 stops not shown
  ●   South Ferry                  32       last stop
```

A train that was in the MTA's data at the same time as yours is another train, so it
never takes over: the schedule's copy of a trip, or an express just ahead of a local. The
one exception is the usual rename, which can overlap for a moment: a trip whose ID is
just the base, such as `124450_6..N`, takes over from `124450_6..N01R`.

## A train that goes missing

If the train leaves the MTA's data with one or two stops to go, its trip has ended once
its last stop is due, or up to 2 minutes before, as in the L above. One lost earlier
hasn't ended, even if all its times have passed, as those of a stuck train do: nothing
says that the train got there.

Otherwise, and when no train takes over, the train is missing. The headline says
`Lost track of this train`, in yellow, with how long ago it was last seen, and where it
was then, or with a station, when it was expected at your stop. The train stays on
the track where it was, marked `last seen here`, and the stops lose their minutes, as
nothing updates them:

<!-- example
run: SUBWAY_FIXTURES=tests/fixtures/follow/lost/1:tests/fixtures/follow/lost/2:tests/fixtures/follow/lost/3 SUBWAY_NOW=1797641456,1797641666,1797641696 subway follow --trip 114200_E..N72R --watch --interval 10 --no-alerts
views: 3
-->
```text
$ subway follow --trip 114200_E..N72R --watch --interval 10 --no-alerts
 E   Jamaica Center-Parsons/Archer                              updated 19:50:56
At Briarwood · last stop Jamaica Center-Parsons/Archer in 5 min

  ○   Forest Hills-71 Av
  ○   75 Av
  │
  ○   Kew Gardens-Union Tpke
  │
  E   Briarwood                                     train is here
  │
  ●   Jamaica-Van Wyck                      1 min
  ●   Sutphin Blvd-Archer Av-JFK Airport    4
  ●   Jamaica Center-Parsons/Archer         5       last stop

 E   Jamaica Center-Parsons/Archer                              updated 19:54:26
⚠ Lost track of this train 3 min ago
  last seen at Briarwood
It isn't in the MTA's data, but may come back.

  ○   Forest Hills-71 Av
  ○   75 Av
  │
  ○   Kew Gardens-Union Tpke
  │
  E   Briarwood                                     last seen here
  │
  ●   Jamaica-Van Wyck
  ●   Sutphin Blvd-Archer Av-JFK Airport
  ●   Jamaica Center-Parsons/Archer                 last stop

 E   Jamaica Center-Parsons/Archer                              updated 19:54:56
⚠ Lost track of this train 4 min ago
  last seen at Briarwood
It isn't in the MTA's data, but may come back.

  ○   Forest Hills-71 Av
  ○   75 Av
  │
  ○   Kew Gardens-Union Tpke
  │
  E   Briarwood                                     last seen here
  │
  ●   Jamaica-Van Wyck
  ●   Sutphin Blvd-Archer Av-JFK Airport
  ●   Jamaica Center-Parsons/Archer                 last stop
```

It stays that way for up to 5 minutes, in case the train comes back or a train takes
over. After that, the headline says `Don't count on this train · the MTA stopped
reporting it at` the time it was last seen, and watching ends, with exit 0.

The 5 minutes count by the time of the MTA's data, not the clock, so data that stops
updating doesn't end the watching sooner. How long ago the train was lost does go by the
clock.

In the JSON, `status` goes from `"running"` to `"missing"`, with `missing_since`, then
to `"lost"`, or to `"ended"` when the trip is over.
