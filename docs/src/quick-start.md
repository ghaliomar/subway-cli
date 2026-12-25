# Quick start

This page takes you from nothing to a saved favorite and a followed train in five
minutes. Each step is one command, and the chapter it links to has the rest. If
`subway` isn't installed yet, see [Installing](install.md).

The examples come from saved snapshots of the MTA's feeds, taken at 11:23 one
morning, so your times and alerts will differ.

## See the trains at a station

Type `subway` and a station's name. No quotes are needed, and the name is matched
loosely.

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

The station's platform signs head each direction. Each row is a line and its
destination, with the minutes until its next trains, and the alerts that affect these
lines come last. [Reading the board](board/reading.md) explains every part of it.
If you're not sure of a station's name, `subway search bedford` lists the stations
that match, with their stop IDs. A stop ID works anywhere a name does, except in
`subway search`.

## When a name fits several stations

Some names belong to several stations: there are six called 86 St. Then `subway`
lists them, with their stop IDs, rather than guess:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=80 NO_COLOR=1 subway 86 st -->
```text
$ subway 86 st
86 st matches several stations:
   R44  86 St [R] — 4th Av, Brooklyn
   N10  86 St [N] — Sea Beach, Brooklyn
   A20  86 St [C B] — 8th Av - Fulton St, Manhattan
   121  86 St [1] — Broadway - 7Av, Manhattan
   626  86 St [4 5 6] — Lexington Av, Manhattan
   Q04  86 St [Q] — Second Av, Manhattan
Add a line, route or borough to narrow it down (e.g. 86 st lex), or use the stop
ID on the left.
```

Add a line, a route or a borough to the name, as in `subway 86 st lex`, or use a stop
ID from the list, as in `subway 626`. [Naming a station](board/stations.md) has the
rest.

## Narrow it down

`-l` keeps only some lines (`-l L`, or `-l 4,5,6` for several), and `-d` keeps one
direction: `up` or `down`.

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=80 NO_COLOR=1 subway union sq -l L -d down -->
```text
$ subway union sq -l L -d down
14 St-Union Sq   L                                              updated 11:23:55
↓ Brooklyn
   L   Canarsie-Rockaway Pkwy now   4   9  13  18  22  27
```

`up` is the MTA's northbound: uptown in Manhattan, but towards 8 Av on the L, so the
board names each direction by its platform signs. [Board options](board/options.md)
has the rest, such as `--walk` to dim the trains you can't walk to in time.

## Save a favorite

`subway fav add` saves a station under a short name, with its lines and direction.

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=80 NO_COLOR=1 subway fav add work bedford av -l L -d up -->
```text
$ subway fav add work bedford av -l L -d up
Saved work → Bedford Av (L) ↑ Manhattan  ~/.config/subway/config.toml
```

The path at the end is the config file it saved to; this one is the default on macOS
and Linux. Now the name works like a station:

<!-- example
setup: subway fav add work bedford av -l L -d up
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=80 NO_COLOR=1 subway work
-->
```text
$ subway work
Bedford Av   L                                                  updated 11:23:55
↑ Manhattan
   L   8 Av now   3  11  16  23  26
```

## Add a second station

With `--append`, a favorite holds several stations, each with its own lines and
direction: here the transfer to the uptown 4, 5 and 6 at Union Sq.

<!-- example
setup: subway fav add work bedford av -l L -d up
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=80 NO_COLOR=1 subway fav add work union sq -l 4,5,6 -d up --append
-->
```text
$ subway fav add work union sq -l 4,5,6 -d up --append
Added 14 St-Union Sq (4 5 6) ↑ Uptown & The Bronx to work (station 2 of 2)  ~/.config/subway/config.toml
```

Make it your default favorite, and `subway` alone shows it:

<!-- example
setup: subway fav add work bedford av -l L -d up
setup: subway fav add work union sq -l 4,5,6 -d up --append
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=80 NO_COLOR=1 subway fav default work
-->
```text
$ subway fav default work
Made work the default: subway alone shows it.
```

<!-- example
setup: subway fav add work bedford av -l L -d up
setup: subway fav add work union sq -l 4,5,6 -d up --append
setup: subway fav default work
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=80 NO_COLOR=1 subway
-->
```text
$ subway
Bedford Av   L                                                  updated 11:23:55
↑ Manhattan
   L   8 Av now   3  11  16  23  26

14 St-Union Sq   4   5   6                                      updated 11:23:55
↑ Uptown & The Bronx
   4   Woodlawn            now   7  15  25
   6   Pelham Bay Park     now   9  17  25
   5   Eastchester-Dyre Av  18

• Reduced    5  runs every 20 minutes · Nov 14 - 15, Sat and Sun, days and
            evenings
• Reduced    6  runs every 8 minutes · Nov 14 - 15, Nov 21 - 22, Nov 28 - 29,
            Dec 5 - 6, and Dec 12 - 13, Sat and Sun, days and evenings
  + 1 more alert on these lines · subway alerts work
```

[Favorites](favorites.md) covers walking times, removing stations and favorites,
`subway fav list`, and the names you can use.

## Follow a train

`subway follow` picks the next train at a station and shows where it is along its
line, the stops it has just left, and when it reaches each stop ahead.

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=80 NO_COLOR=1 subway follow bedford av -d up -->
```text
$ subway follow bedford av -d up
 L   8 Av                                                       updated 11:23:55
<1 min to Bedford Av · left Lorimer St

  ○   Graham Av
  │
  ○   Lorimer St
  L   on its way
  ◉   Bedford Av       <1 min   your stop
  ●   1 Av              3
  ●   3 Av              4
  ●   14 St-Union Sq    6
  ●   6 Av              8
  ●   8 Av             10       last stop

Next L at your stop in 3 min
```

Bedford Av has only the L, so `-d up` is enough to pick the train; at a station with
several lines, add `-l` too. [Reading the view](follow/reading.md) explains what you
see, and [Picking a train](follow/picking.md) how to pick a later train or one trip.

## Check the alerts

`subway alerts` alone lists the disruptions under way across the system. Give it a
station, a favorite or `-l` for the alerts on those lines, in full.

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=80 NO_COLOR=1 subway alerts -->
```text
$ subway alerts
Current disruptions

⚠ Delays    Downtown  E   F   R  trains are running with delays while we conduct
            track maintenance in Queens.

⚠ Delays    Uptown  F  trains are running with delays while we conduct track
            maintenance in Brooklyn.

⚠ Delays     7  trains are running with delays in both directions after we moved
            a train that had its brakes activated at Court Sq.

⚠ No data   Downtown  1  trains are stopping at 116 St-Columbia University,
            Cathedral Pkwy-110 St, and 103 St, but real-time arrival information
            may be unavailable
            What's happening?
            Technical issue
```

`subway alerts --upcoming` shows the alerts starting in the next 7 days instead.
[Service alerts](alerts.md) has the rest.

## Keep it on screen

Add `-w` (`--watch`) to any board to redraw it in place every 30 seconds until you
press Ctrl-C:

```sh
subway -w
```

That shows your default favorite from above and keeps it up to date. To hear when a
train is close, add [`--bell`](watch/bell.md) and a number of minutes:
`subway -w --bell 5` rings the terminal's bell when a train is 5 minutes away. The bell
needs one direction at each station, as this favorite has; on a board of both
directions, add `-d up` or `-d down`.

`subway follow -w` keeps following its train the same way. It stops by itself when
the trip ends, or when the train is lost or rerouted so it won't stop at your station.
[Watch mode](watch.md) has the details.

## Where to next

- `subway --help` lists the commands, and `subway help <command>` explains each one.
- Scripts can read every board, train and alert as JSON with `--json`: see
  [JSON output](json.md).
- [The config file](config.md) holds your favorites and a few settings, such as how
  many minutes ahead the board looks.
