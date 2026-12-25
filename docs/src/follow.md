# Following a train

`subway follow` shows one train on its way: how long until it's at your station, where
it is now, and the stops around it, drawn along its line.

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow 1 av -l L -d down -->
```text
$ subway follow 1 av -l L -d down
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

Here the next downtown L is between 6 Av and 14 St-Union Sq, two minutes from 1 Av.
The `L` on the track is the train. `◉` is your stop, `●` the stops ahead with the minutes
until the train is due at each, and `○` the stops it has left. The dim line at the
bottom says when the next L after it is due at 1 Av.

## Two ways to pick the train

- **At a station**, with its line and direction: `subway follow union sq -l L -d down`
  follows the next downtown L due at 14 St-Union Sq. `--next 2` picks the one after it.
  The station can be a name, a stop ID or a [favorite](favorites.md) of one station.
- **By its trip ID**, as `subway <station> --trips` shows it: `subway follow --trip
  068150_L..S`. Put a station before it, as in `subway follow 1 av --trip 068150_L..S`,
  to mark that station as your stop.

[Picking a train](follow/picking.md) has the details, and the errors you can get.

## In this chapter

- [Picking a train](follow/picking.md): stations, `-l` and `-d`, `--next`, favorites,
  `--trip`, and what each error means.
- [Reading the view](follow/reading.md): the header, the line under it, the track, folded
  stops, `--all-stops`, and the alerts and warnings under the train.
- [Late trains and trains that may not come](follow/late-and-maybe.md): `3+`, `Maybe`,
  `?`, trips with no train assigned, and trips the MTA lists twice.
- [Reroutes](follow/reroutes.md): a train that goes somewhere else, stops at another
  platform, or won't stop at your station any more.
- [The next train](follow/next-train.md): when the train after yours is due, and the
  command that follows it.
- [Watching a train](follow/watching.md): `--watch`, renamed and missing trains, and how
  watching ends.

## Options

| Option | What it does |
|---|---|
| `<STATION>...` | The station to pick the train at: a name, a stop ID or a favorite of one station. With `--trip`, the station to mark as your stop. |
| `-l`, `--line <LINE>` | The train's line, such as `L`, or `6X` for the 6 express. Needed where more than one line stops at the station. |
| `-d`, `--direction <DIRECTION>` | The train's direction: `up` or `down` (also `n`, `north`, `uptown`, `s`, `south`, `downtown`, in any case). Needed where trains leave the station both ways. `both` picks no direction. |
| `--next <N>` | Follow the Nth train due, counting from the next (1 to 10; default 1). |
| `--trip <TRIP_ID>` | Follow the train on this trip. Doesn't go with `-l`, `-d` or `--next`. |
| `-w`, `--watch` | Keep following the train until its trip ends. See [Watching a train](follow/watching.md). |
| `--interval <SECONDS>` | Seconds between refreshes with `--watch` (10 or more; default 30, or the `interval` [setting](config.md#settings)). Ignored without `--watch`. |
| `--all-stops` | Show every stop, even those far from the train. Ignored with `--json`, which always has every stop. |
| `--alerts`, `--no-alerts` | Show or leave out the service alerts under the train. The last one given wins. The `alerts` [setting](config.md#settings) sets the default. |
| `--json` | Print the trip as JSON, one line per refresh with `--watch`. See [`subway follow --json`](json/follow.md). |

There's no `--walk` for `follow`. A favorite's walking time counts only for the
[next train](follow/next-train.md#walking-time), not for the one you follow.

`subway follow` with nothing after it prints its help and exits 2. It doesn't follow
the [default favorite](favorites.md#the-default-favorite), as `subway` alone shows it.

`follow` reads the config file as a board does, with the same notes on stderr (and in
the JSON's `warnings.notes`) about anything in it that it skips. The `alerts` setting
applies, and with `--watch`, `interval`. See [The config file](config.md).

## Exit codes

| Code | When |
|---|---|
| 0 | The train was shown. With `--watch`: the trip ended, the train was lost, or it was sent where it won't stop at your station; or you pressed Ctrl-C. |
| 1 | No station matches; the MTA's data lists no such train; the line's trains end at that station; the train picked has no trip ID `subway` can use; the trip isn't in the feeds, or doesn't stop at the station given with it; no trip feed could be loaded. |
| 2 | A usage error: a bad option or value, `-l` or `-d` missing where the station doesn't settle them, several lines given, a favorite of several stations, a trip ID that can't be one, `--trip` with `-l`, `-d` or `--next`, or `subway follow` alone. |

[Exit codes](reference/exit-codes.md) in the reference has every command's.
