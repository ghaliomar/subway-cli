# Service alerts

The MTA publishes service alerts for the subway: delays, planned work, skipped
stops, reduced service, station notices. subway reads them from the MTA's public
alerts feed, which needs no key, and shows them in four places:

- under every board, the few that matter for the station and lines you're looking
  at ([Alerts under the board](#alerts-under-the-board));
- under a train you follow ([Alerts under a followed train](#alerts-under-a-followed-train));
- in full with `subway alerts`, for a station, a favorite, some lines, or the whole
  system ([subway alerts](#subway-alerts));
- for the days ahead with `subway alerts --upcoming`
  ([Alerts coming up](#alerts-coming-up)).

The examples on this page come from alerts saved on Saturday, November 14, 2026,
at 11:23 AM. [How alerts are chosen](alerts/how-it-works.md) explains the rules
behind them: which alerts count for a station or a line, when an alert applies, and
how the MTA's text is cleaned.

## Alerts under the board

A board ends with the alerts that matter for what it shows:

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

### Which alerts

The board shows two kinds of alert:

- those that name the station, such as the downtown 4, 5 and 6 skipping 86 St;
- line-wide ones, such as delays or reduced service on a whole line, for the lines
  on the board, including any train rerouted through the station.

`-l` limits them to the lines you name, and `-d` to one direction: an alert for the
other direction only is left out. A favorite's saved lines and direction work the
same way.

Alerts about other stops on your lines, such as planned work further down the line,
aren't shown, only counted in the last line. That holds for urgent ones too: a delay
at another station is counted, not shown.

### How many, and in what order

- At most 4 alerts, each cut to 2 lines. A cut alert ends with `…`.
- Delays and other disruptions (`⚠`, yellow) come first, then planned work and
  notices (`•`, dim). Among each, the alerts at the station come before line-wide
  ones, those in effect before those about to start, then they go by kind and text.

### What each line says

Each alert starts with a mark and a short label for its kind:

- `⚠` in yellow, for something going wrong: `Delays`, `Suspended`, `Skipped`,
  `Schedule`, `No data` (real-time arrivals may be missing), and any kind subway
  doesn't know;
- `•`, dim, for planned work and information: `Planned`, `Reduced`, `Boarding`,
  `Notice`, `Extra`.

The full list of kinds and labels is in
[How alerts are chosen](alerts/how-it-works.md#kinds-and-labels).

Then comes the MTA's summary, with lines drawn as badges, as on the board. It's
dim unless the alert is urgent and in effect now, so what's changing your trip
right now stands out. After a `·` comes when it applies, if that isn't simply now:

- an alert about to start is dimmed and says when: `from 12:01 PM` if it starts
  today, or with the day, such as `from Sat 9:45 PM`, if it doesn't;
- planned work and notices give the MTA's own words for when they apply, such as
  `Nov 14 - 15, Sat and Sun, days and evenings`;
- an urgent alert in effect says nothing more: it's happening now.

Times are New York time. An alert shows "about to start" only when the MTA asks for
it to be shown ahead, often an hour before; [When an alert
applies](alerts/how-it-works.md#when-an-alert-applies) has the details.

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fresh pond rd -->
```text
$ subway fresh pond rd
Fresh Pond Rd                                                   updated 11:23:55
↑ Manhattan
  No trains in the next 30 min

↓ Metropolitan Av
  No trains in the next 30 min

• Boarding  In Queens, all  M  trains at Fresh Pond Rd, Forest Av and Seneca Av
            board from the Metropolitan Av-bound platform · from 12:01 PM
  + 3 more alerts on these lines · subway alerts fresh pond rd
```

The saved data has no M trains, so this board has none. The alert starts at 12:01
PM, 37 minutes after the board was drawn.

### The mark after a direction's heading

A `⚠` after a direction's heading means an alert at this station changes service in
that direction right now, such as trains skipping the station. The real-time data
doesn't always reflect these changes, so trains may still be listed, as they are
downtown at 86 St above. At 125 St, the data agrees with the alert, and no downtown
1 is listed:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway 125 st -l 1 -->
```text
$ subway 125 st -l 1
125 St   1                                                      updated 11:23:55
↑ Uptown & The Bronx
   1   Van Cortlandt Park-242 …   8  16  22

↓ Downtown ⚠
  No trains in the next 30 min

• Planned   Downtown  1  skips 125 St · All times, until 1st Quarter 2027
• Reduced    1  runs every 8 minutes · Nov 14 - 15 and Nov 21 - 22, Sat and Sun,
            days and evenings
  + 2 more alerts on these lines · subway alerts 125 st -l 1
```

Notices, boarding changes and extra service never add a `⚠`. Neither does an alert
that hasn't started yet. The mark is for the direction, not for one line: at a
station of several lines, an alert about another line that stops there can put it
over trains of yours ([an example](alerts/how-it-works.md#the-mark-on-a-heading)).

With `-d up`, the alerts for downtown trains only go, from the list and from the
count:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway 125 st -l 1 -d up -->
```text
$ subway 125 st -l 1 -d up
125 St   1                                                      updated 11:23:55
↑ Uptown & The Bronx
   1   Van Cortlandt Park-242 …   8  16  22

• Reduced    1  runs every 8 minutes · Nov 14 - 15 and Nov 21 - 22, Sat and Sun,
            days and evenings
```

### More alerts

The last line, `+ 2 more alerts on these lines · subway alerts 125 st -l 1`, says
how many alerts the board didn't show: those past the first 4, and those elsewhere
on your lines. The command after it lists them all, with the station, `-l` and `-d`
you gave, or the favorite's name. It's written so you can paste it into your shell
as it is: a favorite's name that isn't a plain word is quoted (`subway alerts
'a;b'`), and a station's words are quoted where they need it (`subway alerts w 4 st
'&' wash sq`). [Reference](reference.md) has the quoting rules. On a narrow
terminal, the command moves to a line of its own rather than split in two, so it
still pastes as one.

There's no `+ N more` line when every alert is shown, and no alerts at all when
none apply.

### A favorite of several stations

A favorite of several stations shows a board for each, and the alerts for all of
them once, under the last board: at most 4 again, each alert once even if it
concerns several of the stations, and `+ N more` with the favorite's name, as in `subway alerts commute`. Each
board still puts `⚠` on its own directions. See
[Favorites](favorites.md) for favorites of several stations.

## Alerts under a followed train

`subway follow` lists the alerts for the train's line and direction under it, the
same way as a board, at most 4 with `+ N more`:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow 125 st -l 6 -d down -->
```text
$ subway follow 125 st -l 6 -d down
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

The alerts shown are those that name a stop still ahead of the train, line-wide
ones for its line, and service changes under way that make it pass stops ahead, as
when it runs express: the realtime data just leaves skipped stops out of the
train's list, so the alert is all there is to tell you. Here the downtown 6 is still
listed at 86 St, but the MTA says it skips it this weekend. Alerts about stops the
train has already passed, or that are elsewhere on its line, are only counted. The
command in `+ N more` is `subway alerts -l 6 -d down`: the line and direction, not
the station. [Following a train](follow.md) has the rest of this view.

## Turning alerts off

`--no-alerts` leaves the alerts out of a board or a followed train:

```sh
subway 86 st lex --no-alerts
subway follow 125 st -l 6 -d down --no-alerts
```

The alerts aren't fetched, the `⚠` marks on headings go with them, and nothing is
said about alerts that couldn't load. To leave them out every time, put `alerts =
false` in the [config file](config.md)'s `[settings]`; `--alerts` then brings them
back for one run. Of `--alerts` and `--no-alerts`, the last one you type wins, and
either beats the setting. The setting applies to boards, the default favorite and
`subway follow`, with or without `--watch`. It doesn't apply to `subway alerts`,
which you run to see them.

In the JSON, `alerts` is then `null`.

## subway alerts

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

It names a station as the board does: by name, stop ID or favorite, with `-l` to
choose among stations of the same name ([Naming stations](board.md)). There's no
`--watch`: alerts change slowly, so run it again when you want a fresh list.

### For a station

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
then those in effect before those about to start, then they go by kind and text.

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

### For lines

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

### Across the system

With neither a station nor `-l`, `subway alerts` lists what's going wrong right now
across the whole system: the urgent alerts in effect, in one list, without groups.
Planned work and notices aren't in it; see them with a station or `-l`, or with
[`--upcoming`](#alerts-coming-up) for what's coming.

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
needs one of them. Without, it's a usage error (exit 2), with `--upcoming` and
`--json` too, rather than the whole system's list with `-d` ignored:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway alerts -d up -->
```text
$ subway alerts -d up
-d needs a station, a favorite or lines to narrow down to one direction, as in
`subway alerts -l L -d up`.
```

The default favorite doesn't count here either, so with one set, `subway alerts -d
up` is still this error. `-d both` narrows nothing, so it's accepted anywhere. With a favorite, it undoes
the favorite's saved direction.

### Reading an alert in full

Each alert starts as under the board: the mark, the label, and the MTA's summary
with lines as badges. Then, each on lines of its own, under the label:

- **when it applies**, in dim italics: the MTA's own words for planned work and
  notices, such as `Nov 14 - 15, Sat 3:45 AM to Sun 10:00 PM`, or `from 12:01 PM`
  for an alert about to start. An urgent alert in effect has none.
- **the description**, dim, a paragraph per line: travel alternatives, shuttle
  buses, "What's happening?". Many alerts, delays especially, have none.

Nothing is cut: lines wrap to the width of your terminal. A blank line separates
alerts. An empty list says `No current alerts.`

## Alerts coming up

`subway alerts --upcoming` lists what's coming over the next days instead of what's
in effect now, such as planned weekend work, for planning a trip ahead:

```sh
subway alerts --upcoming              # across the system, starting in the next 7 days
subway alerts home --upcoming         # for a station or favorite
subway alerts -l 2 --upcoming         # for some lines (-d narrows to one direction)
subway alerts --upcoming --days 3     # 3 days ahead instead of 7 (1 to 30)
```

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway alerts -l 2 --upcoming -->
```text
$ subway alerts -l 2 --upcoming
Alerts starting in the next 7 days · 2

Sun Nov 15
• Planned   In the Bronx, Manhattan-bound  2  skips Jackson Av All trains at 3
            Av/149 St board from the uptown platform
            from 4:45 AM · Nov 15, Sunday, 4:45 AM to 10:00 AM
            For service to this station, take the  2  to 3 Av/149 St and
            transfer to an uptown  2 .
            For service from this station, take the  2  to Intervale Av and
            transfer to a Manhattan-bound  2 .
            Travel tip:
            Bx4 bus service is available on Westchester Av at Jackson Av after
            5:50 AM; transfer to the  2  at 3 Av/149 St.
            What's happening?
            Track maintenance

• Reduced    2  runs approximately every 15 minutes
            from 7:45 AM · Nov 15, Sunday, 7:45 AM to 10:00 AM
             2  operates on a modified schedule because trains are running on a
            single track at 3 Av-149 St.
            What's happening?
            Track maintenance
```

- **Which alerts:** every alert with a period starting within the next 7 days that
  isn't under way already. An alert in effect now is in `subway alerts` instead,
  even if it happens again later. Urgent kinds count too, if the MTA plans them,
  such as `Delays` from fallen leaves on the Staten Island Railway.
- **For what:** without a station or `-l`, the whole system, which makes a long list
  (about 150 lines in the saved alerts); pipe it to `less`. A station or favorite,
  or `-l` with `-d` for one direction, narrows it as for `subway alerts`, but a
  station's alerts aren't grouped.
- **Order:** under the day each alert next starts, in New York time, then by when
  it starts that day; alerts starting at the same time go urgent first, then by kind
  and text.
- **When:** each alert says when it next starts, `from 4:45 AM`, followed by the
  MTA's own words for when it applies, which cover the rest of its periods. An
  alert that recurs, such as every weekend, is listed once, at its next start.

The work that has the downtown 4, 5 and 6 skip 86 St on three weekends has started
already, so it isn't in the list for 86 St, though it happens again next weekend:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway alerts 86 st lex --upcoming -->
```text
$ subway alerts 86 st lex --upcoming
Alerts starting in the next 7 days · 86 St

Sun Nov 15
• Planned   No  5  between E 180 St, Bronx and Bowling Green, Manhattan
            from 7:45 AM · Nov 15, Sunday, 7:45 AM to 10:00 AM
             5  service runs between Eastchester-Dyre Av and E 180 St.
            For service between E 180 St and 149 St-Hostos, take the  2 .
            For service between 149 St-Hostos and Bowling Green, take the  4 .
            Transfer between trains at E 180 St |  2   5  and/or 149 St-Hostos |
             2   4 .
            Note: Bronx-bound  5  service from Bowling Green begins at
            approximately 11 AM.
            What's happening?
            Track maintenance
```

### How far ahead

`--days N` looks from 1 to 30 days ahead instead of 7, to the same time of day in
New York, so a day is 23 or 25 hours long across a change of clocks. `--days 1`
says "the next 24 hours":

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway alerts -l 7 --upcoming --days 1 -->
```text
$ subway alerts -l 7 --upcoming --days 1
Alerts starting in the next 24 hours · 7
No alerts starting in the next 24 hours.
```

`--days` only goes with `--upcoming`: on its own it's a usage error (exit 2), as is
a number outside 1 to 30.

## When alerts can't be loaded

The alerts come from their own feed, fetched alongside the trains, so it can fail
on its own.

A board, or a followed train, still shows its trains and says which part failed,
with the reason, in yellow at the end:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/ghosts SUBWAY_NOW=1797648452 subway union sq -->
```text
$ subway union sq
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
⚠ Couldn't load service alerts (no connection)
```

There are no alerts and no `⚠` marks on headings then, and the exit code is still 0.
In the JSON, `alerts` is `null` and `warnings.failed_feeds` has an entry for the
feed `alerts`. (The `?` marks are explained in [Reading the board](board.md).)

`subway alerts` has nothing to show without them, so it's an error, with exit code
1, also with `--json`. The message goes to stderr:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/ghosts SUBWAY_NOW=1797648452 subway alerts -->
```text
$ subway alerts
Couldn't load service alerts (no connection). Try again in a moment.
```

The reason is one of those for the trip feeds: `timed out` (after 10 seconds), `no
connection`, `HTTP 503` and other status codes, `bad data` (also for a response over
8 MiB), `secure connection failed`, a missing CA certificates package, or `request
failed`. [Reference](reference.md) has more on each. A station that matches nothing
is reported before the alerts are fetched, with its own message and exit code.

With `--watch`, a board or a followed train fetches the alerts only every 2½ minutes,
not on every refresh, since they change slowly. If a later fetch fails, the board
keeps the last alerts that loaded, says nothing about it, and tries again at the next
refresh. Only when no fetch has worked since watching began does it say `Couldn't
load service alerts`. Whether each alert is in effect or about to start is worked
out again on every refresh, so an alert comes and goes on time even between fetches.
See [Watch mode](watch.md).

## Alerts as JSON

`subway alerts --json` prints the alerts its text would show, in the same order,
each with its group, as one line of JSON, without colors or wrapping. The JSON of a
board and of `subway follow` has the alerts too: every one, in full, not just the
first 4 cut to 2 lines. On a board, each direction's `service_change` is the `⚠` on
its heading.
[JSON output](json.md) describes every field.

```sh
subway alerts -l L --json
subway alerts --upcoming --days 3 --json
```

## Exit codes

`subway alerts` exits with 0 when it shows its list, even an empty one; 1 when the
station matches nothing, a favorite can't be used, or the alerts can't be loaded;
and 2 for a usage error, such as `-d` without a station, favorite or `-l`, `--days`
without `--upcoming`, or a station name that could mean several stations. The full
table is in [Reference](reference.md).
