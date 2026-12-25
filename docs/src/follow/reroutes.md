# Reroutes

The MTA sends trains elsewhere: to another last stop, down other tracks, or past your
station. `subway follow` keeps following the train, and tells you what changed for
you.

## A train that goes somewhere else

A train that ends somewhere other than where its trip normally does gets a warning in
yellow under the headline. It may have been rerouted, or may just end sooner. This A
was sent to Lefferts Blvd:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/follow/elsewhere/2 SUBWAY_NOW=1798027869 subway follow w 4 st -l A -d down --no-alerts -->
```text
$ subway follow w 4 st -l A -d down --no-alerts
 A   Ozone Park-Lefferts Blvd                                   updated 07:11:09
Maybe 34 min to W 4 St-Wash Sq · scheduled to leave Inwood-207 St in 1 min
⚠ No train is assigned to this trip yet, so it may not come
⚠ Goes to Ozone Park-Lefferts Blvd this time, not Far Rockaway-Mott Av

  A   Inwood-207 St                                no train yet
  │
  ●   Dyckman St                           3?
  ┊   10 stops not shown
  ◉   W 4 St-Wash Sq                      34? min  your stop
  ●   Canal St                            37?
  ●   Chambers St                         39?
  ●   Fulton St                           40?
  ┊   13 stops not shown
  ●   Ozone Park-Lefferts Blvd            75?      last stop
```

The first name is the last stop the MTA's data lists for the train now, the same as in
the header. The second is where trains with its trip ID go, or if the ID doesn't tell,
as on the 7, where the train was going when `subway follow` found it. The warning goes
away if the train gets its old last stop back. It's still followed either way, and as
long as it stops at your station, nothing else changes.

In the [JSON](../json/follow.md#trip), `trip.headsign` is where it goes now and
`trip.rerouted_from` where it normally goes.

## A train that stops at another platform

If the train still stops at your station, but on other tracks, it's followed as before,
with a warning if that's another platform than its line's. This C was sent down the F's
tracks:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/follow/other-tracks/2 SUBWAY_NOW=1798023935 subway follow w 4 st -l C -d down --no-alerts -->
```text
$ subway follow w 4 st -l C -d down --no-alerts
 C   Euclid Av                                                  updated 06:05:35
<1 min to W 4 St-Wash Sq · at 14 St
⚠ At W 4 St-Wash Sq it stops on the B D F M platform, not the A C E one

  │
  C   14 St                             train is here
  │
  ◉   W 4 St-Wash Sq           <1 min   your stop
  ●   Broadway-Lafayette St     3
  ●   2 Av                      4
  ●   Delancey St-Essex St      6
  ┊   16 stops not shown
  ●   Euclid Av                37       last stop
```

Platforms are named by the lines that stop there in the daytime. So the warning is also
given for a train that uses another platform at night as a matter of course, as the N and
the Q do at Canal St.

## A train that won't stop at your station

When the MTA's data no longer has the train stop at your station, the headline says `No
longer due at` your station, with where the train is. A stop can drop out of the data
by mistake and come back, so `subway follow` waits: once your stop has been gone from the
train's list for 2 minutes, by the MTA's data, and the train can't have made it before it
went, the headline says `Rerouted · this train won't stop at` your station.
[`--watch`](watching.md) then ends, and exits 0.

This F, followed to Jay St-MetroTech, is cut short at 2 Av between the first and second
refreshes. Two minutes later, by the MTA's data, it's rerouted:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/follow/rerouted/1:tests/fixtures/follow/rerouted/2:tests/fixtures/follow/rerouted/3:tests/fixtures/follow/rerouted/4 SUBWAY_NOW=1798029906,1798029940,1798030057,1798030085 subway follow jay st -l F -d down --watch --interval 10 --no-alerts -->
```text
$ subway follow jay st -l F -d down --watch --interval 10 --no-alerts
 F   Kings Hwy                                                  updated 07:45:06
21 min to Jay St-MetroTech · left 5 Av/53 St, next 47-50 Sts-Rockefeller Ctr

  ○   5 Av/53 St
  F   on its way
  ●   47-50 Sts-Rockefeller Ctr   <1
  │
  ●   42 St-Bryant Pk              2
  ┊   9 stops not shown
  ◉   Jay St-MetroTech            21 min   your stop
  ●   Bergen St                   24
  ●   Carroll St                  25
  ●   Smith-9 Sts                 27
  ┊   11 stops not shown
  ●   Kings Hwy                   50       last stop

 F   2 Av                                                       updated 07:45:40
No longer due at Jay St-MetroTech · at 42 St-Bryant Pk
⚠ Goes to 2 Av this time, not Kings Hwy

  ○   5 Av/53 St
  │
  ○   47-50 Sts-Rockefeller Ctr
  │
  F   42 St-Bryant Pk                      train is here
  │
  ●   34 St-Herald Sq              1 min
  ●   23 St                        3
  ●   14 St                        4
  ●   W 4 St-Wash Sq               6
  ●   Broadway-Lafayette St        9
  ●   2 Av                        10       last stop

 F   2 Av                                                       updated 07:47:37
No longer due at Jay St-MetroTech · at 34 St-Herald Sq
⚠ Goes to 2 Av this time, not Kings Hwy

  ○   5 Av/53 St
  ○   47-50 Sts-Rockefeller Ctr
  │
  ○   42 St-Bryant Pk
  │
  F   34 St-Herald Sq                      train is here
  │
  ●   23 St                        1 min
  ●   14 St                        2
  ●   W 4 St-Wash Sq               4
  ●   Broadway-Lafayette St        7
  ●   2 Av                         8       last stop

 F   2 Av                                                       updated 07:48:05
⚠ Rerouted · this train won't stop at Jay St-MetroTech

  ○   5 Av/53 St
  ○   47-50 Sts-Rockefeller Ctr
  │
  ○   42 St-Bryant Pk
  │
  F   34 St-Herald Sq                      train is here
  │
  ●   23 St                        1 min
  ●   14 St                        2
  ●   W 4 St-Wash Sq               4
  ●   Broadway-Lafayette St        6
  ●   2 Av                         8       last stop
```

The train is still in the MTA's data, so it stays on its track, with its minutes. The
`Goes to` warning is dropped once the train won't stop at your station, since the
headline then says so.

Where the data still has the train stop at your station but gives no time for it, the
headline says `No time yet for` your station instead, and the train is followed as
before.

Once the train is no longer due at your station, the [next train](next-train.md) is the
answer for you: where the data has one, the headline says when it's due, as in `Rerouted ·
won't stop at Jay St-MetroTech · next F there in 2 min`, and the command that follows it
is under the track.

In the [JSON](../json/follow.md#status), `status` is `"rerouted"` once the train won't
stop at your station.

## The night L's last stop

At night, the MTA's data has no time for the L's last stop in Manhattan, 8 Av. It's on
the track all the same, as `last stop`, without minutes:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/follow/night/1 SUBWAY_NOW=1798008209 subway follow --trip 006300_L..N --no-alerts -->
```text
$ subway follow --trip 006300_L..N --no-alerts
 L   8 Av                                                       updated 01:43:29
At 3 Av · last stop 8 Av

  │
  L   3 Av                      train is here
  │
  ●   14 St-Union Sq    9 min
  ●   6 Av             11
  ●   8 Av                      last stop
```

The JSON lists only the stops with a time, so its last stop there is 6 Av.

## A trip listed only in part

Now and then the MTA's data lists only the first few stops of a trip. The track then
ends at the last stop listed, without `last stop` beside it, and the header still says
where the train is going:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/last-stops/not-started SUBWAY_NOW=1798036995 subway follow --trip 060250_D..S07R --no-alerts -->
```text
$ subway follow --trip 060250_D..S07R --no-alerts
 D   Coney Island-Stillwell Av                                  updated 09:43:15
Maybe leaves in 19 min from Norwood-205 St · last stop Coney Island-Stillwell Av
⚠ No train is assigned to this trip yet, so it may not come

  D   Norwood-205 St               no train yet
  │
  ●   Bedford Park Blvd   21? min
```
