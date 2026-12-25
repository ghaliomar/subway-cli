# Picking a train

There are two ways to tell `subway follow` which train you mean: at a station, with its
line and direction, or by its trip ID.

## At a station

Name the station, then the line with `-l` and the direction with `-d`. `subway follow`
follows the next train due there on that line, going that way:

```text
$ subway follow union sq -l L -d down
```

The station can be anything a [board](../board/stations.md) takes: a name, with no quotes
needed, a stop ID, or a [favorite](#favorites) of one station.

### What the station settles

You can leave out `-l` where only one line stops at the station, and `-d` where trains
leave it only one way, as at a terminal. Only the L stops at Bedford Av:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow bedford av -d up --no-alerts -->
```text
$ subway follow bedford av -d up --no-alerts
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

At 8 Av, where the L starts, trains leave only one way, so `-d` can go too. A train
still at its first stop is `waiting to leave`, and the line under the header says when
it leaves:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow 8 av -l L --no-alerts -->
```text
$ subway follow 8 av -l L --no-alerts
 L   Canarsie-Rockaway Pkwy                                     updated 11:23:55
Leaves in 2 min from 8 Av

  L   8 Av                               your stop · waiting to leave
  ●   6 Av                       3 min
  ●   14 St-Union Sq             4
  ●   3 Av                       5
  ┊   19 stops not shown
  ●   Canarsie-Rockaway Pkwy    39       last stop

Next L at your stop in 6 min
```

Anywhere else, leaving out `-l` or `-d` is a usage error (exit 2). It lists the
station's lines and directions, with a command that would pick a train there:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow union sq -->
```text
$ subway follow union sq
14 St-Union Sq has several lines, both ways; pick the train to follow with -l
and -d, as in `subway follow union sq -l N -d up`.
  Lines: N Q R W L 4 5 6
  Directions: up (↑ Uptown & Queens · 8 Av · Uptown & The Bronx), down (↓
Downtown & Brooklyn · Brooklyn)
```

`-l` has to name one line: `-l 4,5` is the same usage error, asking for one. `-d both`
doesn't pick a direction either, so where trains leave both ways it's the error too.
`-d` takes `up` or `down`, and also `n`, `north`, `uptown`, `s`, `south` and
`downtown`, in any case. These are the MTA's railroad directions, the board's `↑` and `↓`:
see [Directions and platform signs](../board/reading.md#directions-and-platform-signs)
for which way each line's "up" goes.

### Which train is next

The next train is the first one due at the station that hasn't left it yet, among those
due in the next three hours. A train that has just left isn't the next one, even though
a board can still list it for a few seconds as due `now`. Here the board's first C is
already gone, so `subway follow` picks the one due in 14 minutes:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/ghosts SUBWAY_NOW=1797648452 subway times sq -l C -d up --trips --no-alerts -->
```text
$ subway times sq -l C -d up --trips --no-alerts
Times Sq-42 St   C                                              updated 21:47:32
↑ Uptown - Queens
   C   145 St now  126350_C..N04X006
   C   145 St  14  127450_C..N
   C   145 St  20  128650_C..N
```

<!-- example: SUBWAY_FIXTURES=tests/fixtures/ghosts SUBWAY_NOW=1797648452 subway follow times sq -l C -d up --no-alerts -->
```text
$ subway follow times sq -l C -d up --no-alerts
 C   145 St                                                     updated 21:47:32
14 min to 42 St-Port Authority Bus Terminal
left High St, next Fulton St

  ┊   3 stops not shown
  ○   High St
  C   on its way
  ●   Fulton St                            1
  │
  ●   Chambers St                          2
  ┊   4 stops not shown
  ◉   42 St-Port Authority Bus Terminal   14 min   your stop
  ●   59 St-Columbus Circle               17
  ●   72 St                               19
  ●   81 St-Museum of Natural History     21
  ┊   7 stops not shown
  ●   145 St                              39       last stop

Next C at your stop in 20 min
```

The trains are in the order of the times `subway follow` shows for them, which can differ
from a board's. A train that's [late](late-and-maybe.md), or a trip with no train that
should have left its first stop by now, counts from now, so it can come after a train
that a board lists below it.

The MTA's data sometimes lists a trip twice: the train running it, and a copy of its
schedule that no train runs, still at its first stop. Such a trip counts once, and
`subway follow` follows the train: the copy that has left its first stop, or else the
one predicted later.

### A later train: `--next`

`--next 2` follows the train after the next, `--next 3` the one after that, up to
`--next 10`, counted the same way. If the MTA's data doesn't list that many, the error
(exit 1) says how many it does:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/follow/night/1 SUBWAY_NOW=1798008209 subway follow 6 av -l L -d up --next 2 --no-alerts -->
```text
$ subway follow 6 av -l L -d up --next 2 --no-alerts
The MTA's data lists only 1 train on the L going ↑ 8 Av due at 6 Av in the next
3 hours, so there's no train 2 to follow. The MTA may list one later.
```

A number outside 1 to 10 is a usage error (exit 2).

### Same-named stations

The line also tells stations of the same name apart,
[as on a board](../board/stations.md#picking-a-station-by-its-lines):
`subway follow bergen st -l F` is the F's Bergen St, not the 2 and 3's. If the line stops
at none of the stations the name could mean, the error (exit 2) lists them and says
where the line does stop:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow 116 st -l A -d down -->
```text
$ subway follow 116 st -l A -d down
116 st matches several stations, and the A doesn't normally stop at any of them:
   A16  116 St [C B] — 8th Av - Fulton St, Manhattan
   622  116 St [6] — Lexington Av, Manhattan
   226  116 St [2 3] — Lenox - White Plains Rd, Manhattan
The A stops at Rockaway Park-Beach 116 St (H15).
Use the stop ID on the left, or add the line's name after the station's (e.g.
116 st fulton st).
```

Where the name means one station and the line doesn't normally stop there, the error
says which lines do. The train can still be followed, with a direction, if it stops there
after all, at night or rerouted:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow 25 st -l A -->
```text
$ subway follow 25 st -l A
The A doesn't normally stop at 25 St; the R does, as in `subway follow 25 st -d
up`. If the A stops there now, at night or rerouted, pick the train to follow
with -d, as in `subway follow 25 st -l A -d up`.
  Lines: R
  Directions: up (↑ Manhattan), down (↓ Bay Ridge - 95 St)
```

### When there's no such train

If the MTA's data lists no train on that line, going that way, due at the station in the
next three hours, it's an error (exit 1). It says that the data lists none, not that none
is due: the data can list a trip later that's due in the same three hours.

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow bergen st -l F -d down -->
```text
$ subway follow bergen st -l F -d down
The MTA's data lists no F train going ↓ Church Av - Coney Island due at Bergen
St in the next 3 hours. The MTA may list one later.
```

If some of the MTA's feeds couldn't be loaded, the error names them instead of the
last sentence, since the train may be in one of them.

Where the line's trains end, going that way, there's no train to catch, and the error
(exit 1) says so. If the data has a train on its way there, it suggests a command that
follows it from the stop before:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow 8 av -l L -d up -->
```text
$ subway follow 8 av -l L -d up
L trains going ↑ end at 8 Av, so there's none to catch there. To follow one on
its way there, pick it at an earlier stop, as in `subway follow L02 -l L -d up`
for 6 Av.
```

In the rare case that the next train has no trip ID the program can use, it says so
(exit 1) and suggests another with `--next`.

## Favorites

A [favorite](../favorites.md) of one station picks the train on the line and in the
direction it saves, as its board shows them. After `subway fav add usq union sq -l L
-d down`, `subway follow usq` is the same as `subway follow union sq -l L -d down`:

<!-- example
setup: subway fav add usq union sq -l L -d down
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow usq --no-alerts
-->
```text
$ subway follow usq --no-alerts
 L   Canarsie-Rockaway Pkwy                                     updated 11:23:55
<1 min to 14 St-Union Sq · left 6 Av

  ○   8 Av
  │
  ○   6 Av
  L   on its way
  ◉   14 St-Union Sq            <1 min   your stop
  ●   3 Av                       1
  ●   1 Av                       2
  ●   Bedford Av                 6
  ┊   17 stops not shown
  ●   Canarsie-Rockaway Pkwy    35       last stop

Next L at your stop in 4 min
```

- `-l` and `-d` give another line or direction at the same station: `subway follow usq
  -l 6 -d up`. A favorite saved without lines, at a station of several, needs `-l`.
- The favorite's walking time counts only for the [next train](next-train.md#walking-time).
  The train you follow is the next one due, however long your walk is.
- A favorite's name wins over a station's, as on a board, and a stop ID wins over both.
- A favorite whose `walk` isn't valid gets the same note on stderr as on its board, and
  its walk doesn't count.
- A favorite of several stations is a usage error (exit 2) that lists them, with a
  command that follows a train at the first:

<!-- example
setup: subway fav add commute bedford av -l L -d up
setup: subway fav add commute --append court sq -l G
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow commute
-->
```text
$ subway follow commute
commute has 2 stations; follow a train at one of them, as in `subway follow L08
-d up`.
  Stations: Bedford Av (L) and Court Sq (G)
```

`subway follow` alone never follows the default favorite: it prints its help (exit 2).

`follow` is a command, so a favorite called `follow`, which versions before 0.3.0
accepted, is hidden by it; the
[note about hidden favorites](../favorites/names.md#favorites-hidden-by-a-command-or-a-stop-id)
names it.

## By trip ID

`--trip` follows the train on one trip, by the MTA's trip ID. Copy it exactly as
`subway <station> --trips` shows it on a board, or from the `trip_id` of the board's
[JSON](../json/show.md#trains). Every feed is searched, so any train on any board can be
followed.

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow --trip 068150_L..S -->
```text
$ subway follow --trip 068150_L..S
 L   Canarsie-Rockaway Pkwy                                     updated 11:23:55
Next stop 14 St-Union Sq in <1 min · last stop Canarsie-Rockaway Pkwy in 35 min

  ○   8 Av
  │
  ○   6 Av
  L   on its way
  ●   14 St-Union Sq            <1 min
  │
  ●   3 Av                       1
  ●   1 Av                       2
  ●   Bedford Av                 6
  ●   Lorimer St                 7
  ┊   16 stops not shown
  ●   Canarsie-Rockaway Pkwy    35       last stop
```

No station is named, so no stop is yours, and the line under the header is about the
train's next stop and its last. There's no [next train](next-train.md) to tell you about
either.

- A trip ID that isn't 1 to 64 printable ASCII characters, without spaces, is a usage
  error (exit 2).
- One that isn't in the MTA's feeds is an error (exit 1), as when the trip has ended or
  hasn't started yet:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow --trip 999999_6..S -->
```text
$ subway follow --trip 999999_6..S
Trip 999999_6..S isn't in the MTA's realtime feeds. It may have ended, or not be
running yet. `subway <station> --trips` shows the trips due at a station.
```

- `-l`, `-d` and `--next` don't go with `--trip` (exit 2), as the trip says which train it
  is.

### With a station: `<station> --trip`

With a station before `--trip`, that station is your stop, as if you had picked the train
there:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow 1 av --trip 068150_L..S -->
```text
$ subway follow 1 av --trip 068150_L..S
 L   Canarsie-Rockaway Pkwy                                     updated 11:23:55
2 min to 1 Av · left 6 Av, next 14 St-Union Sq

  ○   8 Av
  │
  ○   6 Av
  L   on its way
  ●   14 St-Union Sq            <1
  │
  ●   3 Av                       1
  │
  ◉   1 Av                       2 min   your stop
  ●   Bedford Av                 6
  ●   Lorimer St                 7
  ●   Graham Av                  8
  ┊   15 stops not shown
  ●   Canarsie-Rockaway Pkwy    35       last stop

Next L at your stop in 7 min
```

The line under the header counts down to your stop, your stop is always on the track,
the next train there is given, and [watching](watching.md) ends if the train won't stop
there any more. This is the command `subway follow` itself suggests for
[the next train](next-train.md#the-command-to-follow-it).

The station is named as when you pick a train there, so a favorite works, and its walking
time counts for the next train. A favorite of several stations is the usage error
(exit 2) it is without `--trip`. A trip that doesn't stop at the station, as far as the
MTA's data has it when it's found, is an error (exit 1):

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow times sq --trip 068150_L..S -->
```text
$ subway follow times sq --trip 068150_L..S
Trip 068150_L..S doesn't stop at Times Sq-42 St in the MTA's realtime feeds, so
it can't be followed with that station as yours. `subway follow --trip` with the
trip ID alone follows it.
```

## Errors at a glance

| Message starts | Exit | What to do |
|---|---|---|
| `… has several lines, both ways; pick the train to follow with -l and -d` | 2 | Add `-l` and `-d`, as the suggested command does. |
| `… pick one line with -l` | 2 | Give `-l` one line. |
| `… matches several stations` | 2 | Use a stop ID from the list, or add a line or more of the name. |
| `The A doesn't normally stop at …` | 2 or 1 | Use a line that stops there, or add `-d` if it stops there now. |
| `No station matches …` | 1 | Check the name, or find it with `subway search`. |
| `The MTA's data lists no … train …` | 1 | Try again later, or another line or direction. |
| `The MTA's data lists only 2 trains …, so there's no train 3 to follow` | 1 | Use a smaller `--next`. |
| `… trains going ↑ end at …` | 1 | Follow one from an earlier stop, as suggested. |
| `… has 2 stations; follow a train at one of them` | 2 | Name one station, as suggested. |
| `error: invalid value … for '--trip <TRIP_ID>'` | 2 | Copy the trip ID exactly. |
| `Trip … isn't in the MTA's realtime feeds` | 1 | The trip may have ended or not started; look at `subway <station> --trips`. |
| `Trip … doesn't stop at …` | 1 | Drop the station, or name one the trip stops at. |
| `Couldn't load the MTA's realtime feeds` | 1 | Check your connection and try again. |
