# Reading the board

This board has most of the parts a board can have: a heading for each direction,
rows of trains, a ⚠ on a heading, and the alerts under it all.

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway 86 st lex -->
```text
$ subway 86 st lex
86 St                                                           updated 11:23:55
↑ Uptown & The Bronx
   6   Pelham Bay Park            1   7  14  23
   5   Eastchester-Dyre Av        7  27
   4   Woodlawn                   9  16  24

↓ Downtown & Brooklyn ⚠
   6   Brooklyn Bridge-City Ha… now   7  16  22
   4   Crown Hts-Utica Av         3  13  18  26
   5   Bowling Green             18

• Planned   In Manhattan, downtown  4  local and  6  skip 116 St, 110 St, 103
            St, 96 St, 77 St, 68 St and 51 St · Nov 13 - 16, Nov 20 - 23, and…
• Planned   In Manhattan, downtown  4   5   6  skip 86 St · Nov 13 - 16, Nov 20
            - 23, and Nov 27 - 30, Fri 9:45 PM to Mon 5:00 AM
• Reduced    5  runs every 20 minutes · Nov 14 - 15, Sat and Sun, days and
            evenings
• Reduced    6  runs every 8 minutes · Nov 14 - 15, Nov 21 - 22, Nov 28 - 29,
            Dec 5 - 6, and Dec 12 - 13, Sat and Sun, days and evenings
  + 2 more alerts on these lines · subway alerts 86 st lex
```

From the top: the [header](#the-header), then a section for each
[direction](#directions-and-platform-signs), with a [row](#rows-and-times) for
each line and destination. Under the trains come what any `?` means, then
[warnings](#warnings), if there are any, and the
[alerts](#alerts-under-the-board).

In a terminal, each line's badge is in its official color, urgent alerts and
warnings are yellow, and some times are dimmed. Without colors (`NO_COLOR`, or
output to a file or a pipe), the text is the same.
[Colors, width and text](../reference/terminal.md) says when `subway` uses colors and
how wide it draws.

## The header

The header has the station's name, the badges of the lines the board is limited
to, by `-l` or a favorite's saved lines, and the time the board was made, which the
minutes count from:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway union sq -l L -->
```text
$ subway union sq -l L
14 St-Union Sq   L                                              updated 11:23:55
↑ 8 Av
   L   8 Av                     2   6  10  18  23

↓ Brooklyn
   L   Canarsie-Rockaway Pkwy now   4   9  13  18  22  27
```

The `updated` clock, like every time `subway` shows, is New York time, whatever
your computer's time zone. With a [walking time](options.md#walking-time), the
header says it before the time: `6 min walk · updated 11:23:55`. A name too long
for the line wraps, beside the time.

## Directions and platform signs

↑ is the "northbound" platform and ↓ the "southbound" one, in the MTA's railroad
sense, which isn't always compass north. ↑ on the L goes west to 8 Av, ↑ on the 7
goes east to Flushing, and at most Brooklyn stations ↑ means towards Manhattan.
So each arrow is followed by what the station's own platform signs say for that
way, such as `↑ Uptown & The Bronx`. A station with several platforms, such as
14 St-Union Sq, lists each platform's words once, separated by `·`. With `-l`, only
the platforms of those lines count, which is why the board above says `↑ 8 Av`
and `↓ Brooklyn`.

↑ comes first, then ↓. [`-d up` and `-d down`](options.md#one-direction) follow the
arrows. Where a platform's signs say nothing for a way its trains are going, the
heading says `Northbound` or `Southbound`.

## Rows and times

Each row is one line and destination, with the minutes until each of its trains,
soonest first. The rows are in order of their soonest train, and the times line up
across both directions:

- `now` means the train is due within the minute, or was due less than 30 seconds
  ago and is most likely still in the station. Minutes are whole minutes, rounded
  down.
- Times of a minute or less (`now` and `1`) are dimmed: that train is probably
  leaving before you get to it. So are the trains you can't walk to in time, with
  [`--walk`](options.md#walking-time), and those marked `?`, which
  [may not come](#trains-that-may-not-come).
- `…` at the end of a row means more trains didn't fit the terminal's width.
- A destination too long for its column is cut with `…`, as in
  `Brooklyn Bridge-City Ha…`. The column takes up to 24 characters, fewer on a
  narrow terminal.

A train is listed once, at its first stop at the station, even if its route
comes back through. The board fits terminals down to 40 columns wide: headings
wrap, destinations are cut shorter, and rows show fewer times.

## Where trains are going

The destination is the last stop the MTA's data lists for the train now, even if
its trip normally goes elsewhere. These two A trains' trip IDs both say Far
Rockaway, but the first had been sent to Lefferts Blvd:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/last-stops/rerouted SUBWAY_NOW=1798032336 subway rockaway blvd -d down --trips --no-alerts -->
```text
$ subway rockaway blvd -d down --trips --no-alerts
Rockaway Blvd                                                   updated 08:25:36
↓ Lefferts - Rockaways
   A   Ozone Park-Lefferts Blvd now  043250_A..S58R
   A   Far Rockaway-Mott Av      22  044700_A..S58R
```

At night, L trains to Manhattan say `8 Av`, where they end, though the MTA's data
then lists that stop out of order, or without a time. They're on the board at 6 Av,
the stop before, even those for which it's the last stop with a time. The L's
platform there is part of the station the MTA names 14 St, which heads its board:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/last-stops/night SUBWAY_NOW=1798007009 subway 6 av -l L -d up --window 90 --trips --no-alerts -->
```text
$ subway 6 av -l L -d up --window 90 --trips --no-alerts
14 St   L                                                       updated 01:23:29
↑ 8 Av
   L   8 Av  24  006300_L..N
   L   8 Av  47  008300_L..N
   L   8 Av  62  010300_L..N
```

Trains to Jamaica Center all say `Jamaica Center-Parsons/Archer`, whichever of its
names the data uses, so they share a row.

If the data lists no stop `subway` knows for the end of the trip, the destination
comes from the trip's ID, as the MTA's schedule names it; with neither, it's `?`. A
train whose line the data names in a way `subway` can't read gets the badge `?`.

## Trains that end at the station

Trains that end their trip at the station aren't shown, since nobody can board them.
So the board at the end of a line has only the direction trains leave in:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway canarsie -->
```text
$ subway canarsie
Canarsie-Rockaway Pkwy                                          updated 11:23:55
↑ Manhattan
   L   8 Av   8  12  17  21  26
```

At 8 Av, the L's other end, `-l L` leaves only the trains to Brooklyn:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway 8 av -l L -->
```text
$ subway 8 av -l L
8 Av   L                                                        updated 11:23:55
↓ Brooklyn
   L   Canarsie-Rockaway Pkwy   2   6  11  15  20  24  29
```

Trains rerouted through a station are shown, even on lines that don't normally stop
there: `subway` looks for the station in every feed, not only those of its lines.

## Express trains

A ◆ after a line, as in `7◆`, marks an express: the 6 and 7 expresses, and the F
express in Brooklyn. Locals and expresses to the same place get rows of their own:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/ghosts SUBWAY_NOW=1797648452 subway junction blvd --no-alerts -->
```text
$ subway junction blvd --no-alerts
Junction Blvd                                                   updated 21:47:32
↑ Flushing
   7    Flushing-Main St     3   8  15  27
   7◆   Flushing-Main St     4  10  23

↓ Manhattan
   7    34 St-Hudson Yards   1   8  13  18  23  28
```

`-l 7` shows every 7, express or not; `-l 7X` only the express, under a `7◆` badge
in the header. See [Only some lines](options.md#only-some-lines).

## Wide terminals

A terminal 120 columns wide or more shows the two directions side by side:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=120 subway union sq -->
```text
$ subway union sq
14 St-Union Sq                                                                                          updated 11:23:55
↑ Uptown & Queens · 8 Av · Uptown & The Bronx                 ↓ Downtown & Brooklyn · Brooklyn
   4   Woodlawn                 now   7  15  25                  L   Canarsie-Rockaway Pkwy   now   4   9  13  18   …
   6   Pelham Bay Park          now   9  17  25                  4   Crown Hts-Utica Av       now  18  28
   N   Astoria-Ditmars Blvd     now  11  19                      6   Brooklyn Bridge-City Ha…   1  10  18  24
   L   8 Av                       2   6  10  18  23              Q   Coney Island-Stillwell …   3  11  21  29
   Q   96 St                      3   6  15  23  29              N   Coney Island-Stillwell …   6  15  28
   R   Forest Hills-71 Av         4  10  29                      R   Bay Ridge-95 St            7  20
   5   Eastchester-Dyre Av       18                              5   Bowling Green             12

⚠ Delays    Downtown  E   F   R  trains are running with delays while we conduct track maintenance in Queens.
• Reduced    5  runs every 20 minutes · Nov 14 - 15, Sat and Sun, days and evenings
• Reduced    6  runs every 8 minutes · Nov 14 - 15, Nov 21 - 22, Nov 28 - 29, Dec 5 - 6, and Dec 12 - 13, Sat and Sun,
            days and evenings
  + 6 more alerts on these lines · subway alerts union sq
```

## Trains that may not come

A time followed by `?`, as in `27?` or `now?`, is a train that hasn't left its first
stop on time, so it may not come. The MTA's data has scheduled trips that no train
runs: they sit at their first stop while trains run past, count down to `now` on the
boards down the line, and disappear.

`subway` marks a trip that's still at its first stop 5 minutes after it was due to
leave, if no train has been assigned to it yet, and any trip still there 10 minutes
after. Its time is dimmed, and the `?` takes the space after it, so the times stay
lined up. Lateness counts by the time the MTA's data is from, not by the clock, so
data that has stopped updating doesn't mark more trains as it ages. A board that
marks a train says what `?` means, once, under the trains:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/ghosts SUBWAY_NOW=1797648452 subway union sq --no-alerts -->
```text
$ subway union sq --no-alerts
14 St-Union Sq                                                  updated 21:47:32
↑ Uptown & Queens · 8 Av · Uptown & The Bronx
   6   Parkchester              now?  5
   4   Woodlawn                 now  21
   L   8 Av                       3   8  12  16  23  27
   5   Eastchester-Dyre Av        5  15  25
   6   Pelham Bay Park            5  12  18  24

↓ Downtown & Brooklyn · Brooklyn
   L   Canarsie-Rockaway Pkwy   now   5   9  14  19  24  29
   5   Bowling Green              7
   6   Brooklyn Bridge-City Ha…   8  13  21  27?
   4   New Lots Av                9  18
? train hasn't left its first stop on time, so it may not come
```

The next train after the [window](#when-no-train-is-due) can be marked too:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/ghosts SUBWAY_NOW=1797648452 subway e 149 st --window 1 --no-alerts -->
```text
$ subway e 149 st --window 1 --no-alerts
E 149 St                                                        updated 21:47:32
↑ Pelham Bay Park
  No trains in the next 1 min · next in 3 min?

↓ Manhattan
  No trains in the next 1 min · next in 3 min
? train hasn't left its first stop on time, so it may not come
```

Marked trains aren't hidden, since a few real trains a day leave that late and still
come. Nor are all such trips marked: one can't be told from a real train until it's
late, so near its first stop it may be marked only in its last minutes, or not at
all. It's mostly the 1 2 3 4 5 6 7 trains: the L and the A C E drop the trips they
won't run. The `?` shows without colors too. In the
[JSON](../json/show.md#trains), a marked train has `likely_ghost` set.

For a favorite of several stations, what `?` means is said once, under the last
board.

## When no train is due

When no train is due in the [window](options.md#how-far-ahead), a direction says so,
and if the MTA's data has a train due in the next three hours, when the next one is:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway union sq -l 5 --window 5 -->
```text
$ subway union sq -l 5 --window 5
14 St-Union Sq   5                                              updated 11:23:55
↑ Uptown & The Bronx
  No trains in the next 5 min · next in 19 min

↓ Downtown & Brooklyn
  No trains in the next 5 min · next in 13 min

• Reduced    5  runs every 20 minutes · Nov 14 - 15, Sat and Sun, days and
            evenings
  + 2 more alerts on these lines · subway alerts union sq -l 5
```

The minutes to the next train are rounded up, while the rows' are rounded down, so
the train it names is never inside the window. Past an hour, it gives the clock
time instead:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/last-stops/rerouted SUBWAY_NOW=1798032336 subway jamaica-van wyck --no-alerts -->
```text
$ subway jamaica-van wyck --no-alerts
Jamaica-Van Wyck                                                updated 08:25:36
↑ Jamaica Center
  No trains in the next 30 min · next at 9:58 AM

↓ Manhattan
  No trains in the next 30 min
```

It's the next train that `-l` and `-d` let through: with `-l FX`, the next F
express. With [`--trips`](options.md#trip-ids), its trip ID follows.

## Warnings

If the MTA's data is more than two minutes old, or a source couldn't be loaded,
the board says so in yellow under the trains, and shows what did load:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673615 subway bedford av -->
```text
$ subway bedford av
Bedford Av                                                      updated 11:26:55
↑ Manhattan
   L   8 Av                   now   8  13  20  23  28

↓ Canarsie - Rockaway Parkway
   L   Canarsie-Rockaway Pkwy   3   7  12  16  21  25
⚠ Data is 3 min old; times may be off
```

<!-- example: SUBWAY_FIXTURES=tests/fixtures/ghosts SUBWAY_NOW=1797648452 subway junction blvd -->
```text
$ subway junction blvd
Junction Blvd                                                   updated 21:47:32
↑ Flushing
   7    Flushing-Main St     3   8  15  27
   7◆   Flushing-Main St     4  10  23

↓ Manhattan
   7    34 St-Hudson Yards   1   8  13  18  23  28
⚠ Couldn't load service alerts (no connection)
```

A feed that couldn't be loaded is named by its lines and why, as in
`Couldn't load A C E (timed out)`. With `--watch`, a refresh where no feed loads
keeps the last board counting down, with
`Couldn't reach the MTA's realtime feeds; retrying every 30 s` (see
[Watch mode](../watch.md)). Without it, if no feed loads at all, there's no board:
`subway` says why on stderr and exits with code 1.
[Troubleshooting](../reference/troubleshooting.md#feeds-fail-to-load) lists the reasons
and what to do about them.

## Alerts under the board

The board ends with the service alerts that matter for what you're looking at, from
the MTA's alerts feed, as on the board at the top of this page:

- **Which alerts:** the ones that name this station, and line-wide ones, such as
  delays or reduced service, for the lines you're looking at, including any train
  rerouted through the station. Alerts for one direction respect `-d`. Planned work
  elsewhere on your lines is only counted, in the last line. [How alerts are
  chosen](../alerts/how-it-works.md) has the rules in full.
- **Order:** delays and other disruptions (⚠, yellow) come before planned work and
  notices (•, dim). At most 4 are shown, each cut to 2 lines, ending in `…` if it's
  cut.
- **When:** planned work and notices give the MTA's words for when they apply;
  an urgent alert that's under way needs none. An alert about to start is dimmed
  and says when it starts instead: `from 9:45 PM` today, or with the day, such as
  `from Sat 9:45 PM`. On Friday evening, before the weekend's work began, the
  same station showed:

<!-- example
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794621600 subway 86 st lex
tail: 4
prompt: none
-->
```text
• Planned   In Manhattan, downtown  4  local and  6  skip 116 St, 110 St, 103
            St, 96 St, 77 St, 68 St and 51 St · from 9:45 PM
• Planned   In Manhattan, downtown  4   5   6  skip 86 St · from 9:45 PM
  + 1 more alert on these lines · subway alerts 86 st lex
```

- **⚠ after a direction's heading:** a service change affects that platform right
  now, such as trains skipping the station. The realtime data doesn't always show
  these, so trains may still be listed.
- **`+ N more`:** how many alerts weren't shown, and the command that shows them
  all, with the station as you typed it, and your `-l` and `-d`:
  `subway alerts 86 st lex -d down`. It's quoted for the shell where it needs to be,
  and moves to a line of its own rather than be split.

A board whose alerts couldn't be loaded says so with the warnings. `--no-alerts`
leaves the alerts out, as `alerts = false` in the config file's settings does every
time; see [Alerts on or off](options.md#alerts-on-or-off). A favorite of several
stations shows its alerts once, under the last board.
