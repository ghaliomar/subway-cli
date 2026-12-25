# Late trains and trains that may not come

The MTA's predictions assume a train keeps moving. `subway follow` checks them against
where the train is, and says so when a train is late, or may not come at all.

## Late trains

When a train should have left its first stop by now, or the stop it's at, or reached its
next stop, but hasn't, the MTA's times for the stops after that often stay as they were.
They would run down while the train stands still. So `subway follow` counts those stops
from now instead, with the time between them that the MTA gives. Once the train is a
minute late, their minutes get a `+`: `3+` is at least 3 minutes. The headline says what
the train is late for.

This 2 is held at 219 St:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/follow/stuck/1 SUBWAY_NOW=1797665977 subway follow nereid av --trip 149350_2..N04R --no-alerts -->
```text
$ subway follow nereid av --trip 149350_2..N04R --no-alerts
 2   Wakefield-241 St                                           updated 02:39:37
3+ min to Nereid Av · late leaving 219 St

  ┊   19 stops not shown
  ○   Gun Hill Rd
  │
  2   219 St                                train is here
  │
  ●   225 St                      due
  │
  ●   233 St                        1+
  │
  ◉   Nereid Av                     3+ min  your stop
  ●   Wakefield-241 St              6+      last stop

Next 2 at your stop in 4 min
```

`due` at 225 St means the train's time there has passed, but it isn't reported there.
The headline says `late leaving 219 St`; for a train on its way, it's `late reaching`
the next stop.

Late trains are also why [picking a train](picking.md#which-train-is-next) goes by
these times, not the MTA's: here the 2 picked by `subway follow nereid av -l 2 -d up` is
another one, due at Nereid Av in 4 minutes, as the next train line says.

The same goes for a trip without a train that should have left its first stop, though
it may never leave (see below). A trip that's further on by its schedule isn't counted
that way, as there's no telling where a train for it would be. Once its time at your
stop has passed, your stop says `was due 2:10 AM`.

The MTA's data often puts a Staten Island Railway train a whole run from its last stop,
such as 42 minutes, however close it is. Its time at its last stop is then worked out
from the stop before and what other trips take from there.

## Trains that may not come

A warning in yellow, under the headline, says when a train may not come:

- `It should have left by now, so it may not come`: the train is still at its first
  stop after it should have left, the case a board marks with
  [`?`](../board/reading.md#trains-that-may-not-come).
- `No train is assigned to this trip yet, so it may not come`: the MTA's data says no
  train has been given the trip yet, as for a trip that hasn't started.

Either can still come, so the headline says `Maybe`: `Maybe 7+ min to 14 St-Union Sq`.
It's a warning, not a verdict. The minutes on the track are dim, with a `?`, as on a
board (`7?`). This trip should have left Brooklyn Bridge seven minutes ago:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/ghosts SUBWAY_NOW=1797648452 subway follow union sq -l 6 -d up --next 2 --no-alerts -->
```text
$ subway follow union sq -l 6 -d up --next 2 --no-alerts
 6   Parkchester                                                updated 21:47:32
Maybe 7+ min to 14 St-Union Sq · next 6 there in 5 min
⚠ It should have left by now, so it may not come

  6   Brooklyn Bridge-City Hall            no train yet
  │
  ●   Canal St                     2?
  ┊   3 stops not shown
  ◉   14 St-Union Sq               7? min  your stop
  ●   23 St-Baruch College         9?
  ●   28 St                       10?
  ●   33 St                       11?
  ┊   22 stops not shown
  ●   Parkchester                 52?      last stop

To follow the next one: subway follow 635 --trip 130600_6..N
```

Since it may not come, the [next train](next-train.md) is the answer for you, so the
headline says when it's due, and the command that follows it is under the track.

A train gets the first warning by the board's rule for `?`: still at its first stop 5
minutes after it was due to leave with no train assigned, or 10 minutes after with one,
counted by the time of the MTA's data.
[Reading the board](../board/reading.md#trains-that-may-not-come) has more on it.

### Trips with no train assigned

A trip with no train is only a schedule. So nothing in the view says that a train is at a
stop or has left one: the badge is dim, beside `no train yet`, and the headline says when
the trip is `scheduled to leave`, or `was due to leave`. The MTA's data for the lettered
lines moves some such trips from stop to stop as scheduled, but the view doesn't follow
them there. The stops the data drops along the way stay on the track, yours too, as a
train often comes late and makes them.

Once a train is assigned, the view shows where that train is, which can be back at the
trip's first stop. Here an R with no train is due to leave Whitehall St at 4:55 AM; by
5:02, a train has been assigned to it, and is at Court St:

<!-- example
run: SUBWAY_FIXTURES=tests/fixtures/follow/waiting/1:tests/fixtures/follow/waiting/2:tests/fixtures/follow/waiting/3 SUBWAY_NOW=1798019725,1798020056,1798020176 subway follow jay st --trip 029500_R..S27R --watch --interval 10 --no-alerts
views: 3
-->
```text
$ subway follow jay st --trip 029500_R..S27R --watch --interval 10 --no-alerts
 R   Bay Ridge-95 St                                            updated 04:55:25
Maybe 5 min to Jay St-MetroTech · next R there, maybe in 24 min
⚠ No train is assigned to this trip yet, so it may not come

  R   Whitehall St-South Ferry            no train yet
  │
  ●   Court St                    3?
  │
  ◉   Jay St-MetroTech            5? min  your stop
  ●   DeKalb Av                   8?
  ●   Atlantic Av-Barclays Ctr   12?
  ●   Union St                   14?
  ┊   10 stops not shown
  ●   Bay Ridge-95 St            34?      last stop

To follow the next one: subway follow R29 --trip 031500_R..S27R

 R   Bay Ridge-95 St                                            updated 05:00:56
Maybe 5+ min to Jay St-MetroTech · next R there, maybe in 19 min
⚠ No train is assigned to this trip yet, so it may not come

  R   Whitehall St-South Ferry            no train yet
  │
  ●   Court St                    3?
  │
  ◉   Jay St-MetroTech            5? min  your stop
  ●   DeKalb Av                   8?
  ●   Atlantic Av-Barclays Ctr   12?
  ●   Union St                   14?
  ┊   10 stops not shown
  ●   Bay Ridge-95 St            34?      last stop

To follow the next one: subway follow R29 --trip 031500_R..S27R

 R   Bay Ridge-95 St                                            updated 05:02:56
1 min to Jay St-MetroTech · at Court St

  ○   Whitehall St-South Ferry
  │
  R   Court St                            train is here
  │
  ◉   Jay St-MetroTech            1 min   your stop
  ●   DeKalb Av                   5
  ●   Atlantic Av-Barclays Ctr    9
  ●   Union St                   11
  ┊   10 stops not shown
  ●   Bay Ridge-95 St            31       last stop

Next R at your stop, maybe in 17 min
```

If the trip is over without a train ever being assigned to it, the view says `This trip
is over · no train was assigned to it`, and shows no stop as left. There's an example in
[Watching a train](watching.md#how-watching-ends).

## Trips listed twice

The MTA's data sometimes lists a trip twice: the train running it, and a copy of its
schedule that no train runs, still at its first stop. `subway follow` follows the train:
the copy that has left its first stop, or else the one predicted later. Such a trip
counts once for `--next`, and its schedule's copy never takes over from the train while
you [watch it](watching.md).
