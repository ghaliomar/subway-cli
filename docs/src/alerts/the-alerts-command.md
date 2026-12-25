# subway alerts

`subway alerts` shows alerts in full: every one that applies, never cut, with when
it applies and the MTA's description.

```sh
subway alerts flushing main st   # for a station: at the station, line-wide, elsewhere on its lines
subway alerts bergen st -l F     # -l helps tell which station, as on the board
subway alerts home               # a favorite, with its saved lines and direction
subway alerts commute            # a favorite of several stations: the alerts for all of them
subway alerts -l 7               # for some lines
subway alerts -l 7 -d down       # for some lines, one direction
subway alerts                    # the delays and disruptions under way across the system
```

You name a station as on the board: by name, stop ID or favorite, with `-l` to
choose among stations of the same name ([Naming a station](../board/stations.md)).
There's no `--watch`: alerts change slowly, so run it again when you want a fresh
list.

The examples on this page come from alerts saved on Saturday, November 14, 2026, at
11:23 AM. [How alerts are chosen](how-it-works.md) has the rules behind them.

## For a station

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway alerts flushing main st -->
```text
$ subway alerts flushing main st
Alerts · Flushing-Main St

At this station
• Planned   In Queens, no  7  at Flushing-Main St
            Nov 14 - 15, Sat 3:45 AM to Sun 10:00 PM
             7  runs between 34 St-Hudson Yards and Mets-Willets Point, the last
            stop.
            Free T321 shuttle buses run between Mets-Willets Point and
            Flushing-Main St.
            Transfer between the  7  and at Mets-Willets Point.
            Note:  7  service operates every 8 minutes, days and evenings.
            What's happening?
            We're replacing tracks
            This service change affects one or more ADA accessible stations and
            these travel alternatives may not be fully accessible. Please
            contact 511 to plan your trip.

Line-wide
⚠ Delays     7  trains are running with delays in both directions after we moved
            a train that had its brakes activated at Court Sq.

Elsewhere on these lines
• Planned   In Queens, Flushing-bound  7  skips 52 St and 69 St All trains at
            Woodside-61 St board from the Manhattan-bound platform
            Through Spring 2027
            Use nearby 46 St-Bliss St, Woodside-61 St or 74 St-Broadway
            stations.
            Additional travel alternatives:
            For service to these stations, take the  7  to Woodside-61 St or 74
            St-Broadway and transfer to a Manhattan-bound  7 .
            For service from these stations, take the  7  to Woodside-61 St or
            46 St-Bliss St and transfer to a Flushing-bound  7 .
            Note: There will be temporary platforms on the Flushing-bound side
            at 33 St-Rawson St, 40 St-Lowery St and 46 St-Bliss St
            What's happening?
            We're making structural improvements
```

The alerts come in three groups, each left out when it's empty:

- **At this station**: those that name the station.
- **Line-wide**: those for a whole line that stops there.
- **Elsewhere on these lines**: those about other stops on its lines, such as planned
  work further down. These are the ones the board only counts.

The groups always come in this order, so an urgent line-wide delay comes after
planned work at the station, as above. Within each group, urgent alerts come first,
then those in effect before those about to start, then by kind and text.

The lines are the station's, or those you give with `-l`; `-d` narrows the alerts
to one direction. The title says what the list is for: the station's name, then the
lines you asked for in brackets, then an arrow for the direction, such as `Alerts ·
125 St (1) ↑` for `subway alerts 125 st -l 1 -d up`.

A favorite uses its saved lines and direction, unless you give `-l` or `-d`. Here
`home` was saved with `subway fav add home bedford av -l L -d up`, and the L has no
alerts there:

<!-- example
setup: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add home bedford av -l L -d up
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway alerts home
-->
```text
$ subway alerts home
Alerts · Bedford Av (L) ↑
No current alerts.
```

For a favorite of several stations, the alerts are those for all of them, each
once, in the first group it's in for any of them. The first group is then "At these
stations", and the title names each station with its lines and direction, as in
`Alerts · 86 St ↓, 14 St-Union Sq (4 5 6)`. `-l` and `-d` apply to every station, as
on the board.

## For lines

With `-l` and no station, the list is for whole lines:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway alerts -l 7 -d down -->
```text
$ subway alerts -l 7 -d down
Alerts · 7

Line-wide
⚠ Delays     7  trains are running with delays in both directions after we moved
            a train that had its brakes activated at Court Sq.

Planned work and station changes
• Planned   In Queens, no  7  at Flushing-Main St
            Nov 14 - 15, Sat 3:45 AM to Sun 10:00 PM
             7  runs between 34 St-Hudson Yards and Mets-Willets Point, the last
            stop.
            Free T321 shuttle buses run between Mets-Willets Point and
            Flushing-Main St.
            Transfer between the  7  and at Mets-Willets Point.
            Note:  7  service operates every 8 minutes, days and evenings.
            What's happening?
            We're replacing tracks
            This service change affects one or more ADA accessible stations and
            these travel alternatives may not be fully accessible. Please
            contact 511 to plan your trip.
```

The groups are **Line-wide**, then **Planned work and station changes**: the alerts
that name some of the line's stops. Despite its name, that group can hold an urgent
alert too, such as missing real-time data at a few stops of the 1. With `-d down`,
the Flushing-bound 7's skipped stops are left out here; the title doesn't show the
direction, but the JSON's `direction` does.

Alerts don't tell a line's express from its local, so `-l FX`, `-l 6X` and `-l 7X`
list the alerts of the F, 6 and 7.

## Across the system

With neither a station nor `-l`, `subway alerts` lists what's going wrong right now
across the whole system: the urgent alerts in effect, in one list, without groups.
Planned work and notices aren't in it; see them with a station or `-l`, or with
[`--upcoming`](coming-up.md) for what's coming.

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway alerts -->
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

The default favorite is only for the board: `subway alerts` without a station is
always the whole system, even with a default set.

`-d` narrows the alerts for a station, a favorite or lines to one direction, so it
needs one of them. Without one, it's a usage error (exit 2), also with `--upcoming`
and `--json`, rather than the whole system's list with `-d` ignored:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway alerts -d up -->
```text
$ subway alerts -d up
-d needs a station, a favorite or lines to narrow down to one direction, as in
`subway alerts -l L -d up`.
```

The default favorite doesn't count here either, so with one set, `subway alerts -d
up` is still this error. `-d both` narrows nothing, so it's accepted anywhere. With a
favorite, it undoes the favorite's saved direction.

## Reading an alert in full

Each alert starts as it does under the board: the mark, the label, and the MTA's
summary with lines as badges. Then, each on lines of its own, under the label:

- **when it applies**, in dim italics: the MTA's own words for planned work and
  notices, such as `Nov 14 - 15, Sat 3:45 AM to Sun 10:00 PM`, or `from 12:01 PM`
  for an alert about to start. An urgent alert in effect has none.
- **the description**, dim, a paragraph per line: travel alternatives, shuttle
  buses, "What's happening?". Many alerts, delays especially, have none.

Nothing is cut: lines wrap to the width of your terminal. A blank line separates
alerts. An empty list says `No current alerts.`

## When alerts can't be loaded

The alerts come from their own feed. `subway alerts` has nothing to show without it,
so it's an error, with exit code 1, also with `--json`. The message goes to stderr:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/ghosts SUBWAY_NOW=1797648452 subway alerts -->
```text
$ subway alerts
Couldn't load service alerts (no connection). Try again in a moment.
```

The reason is one of those for the trip feeds: `timed out` (after 10 seconds), `no
connection`, `HTTP 503` and other status codes, `bad data` (also for a response over
8 MiB), `secure connection failed`, a missing CA certificates package, or `request
failed`. [Why a feed fails](../reference/files-and-network.md#why-a-feed-fails) has
more on each. A station that matches nothing is reported before the alerts are
fetched, with its own message and exit code.

## As JSON

`subway alerts --json` prints the alerts its text would show, in the same order, each
with its group, as one line of JSON, without colors or wrapping. [subway alerts
--json](../json/alerts.md) describes every field.

```sh
subway alerts -l L --json
subway alerts --upcoming --days 3 --json
```

## Exit codes

`subway alerts` exits with 0 when it shows its list, even an empty one; 1 when the
station matches nothing, a favorite can't be used, or the alerts can't be loaded;
and 2 for a usage error, such as `-d` without a station, favorite or `-l`, `--days`
without `--upcoming`, or a station name that could mean several stations. The full
table is in [Exit codes](../reference/exit-codes.md).
