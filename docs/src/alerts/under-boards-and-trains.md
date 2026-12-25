# Alerts under boards and trains

A board, and a train you follow with `subway follow`, end with the few service alerts
that matter for what they show, each cut to 2 lines. [subway
alerts](the-alerts-command.md) lists them all, in full. The examples on this page
come from alerts saved on Saturday, November 14, 2026, at 11:23 AM, and [How alerts
are chosen](how-it-works.md) has the rules behind them.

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
[How alerts are chosen](how-it-works.md#kinds-and-labels).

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
applies](how-it-works.md#when-an-alert-applies) has the details.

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
over trains of yours ([an example](how-it-works.md#the-mark-on-a-heading)).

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

The last line, `+ 2 more alerts on these lines · subway alerts 125 st -l 1`, says how
many alerts the board didn't show: those past the first 4, and those elsewhere on
your lines. The command after it lists them all, in full (see [subway
alerts](the-alerts-command.md)), with the station, `-l` and `-d` you gave, or the
favorite's name. It's written so you can paste it into your shell as it is: a
favorite's name that isn't a plain word is quoted (`subway alerts 'a;b'`), and a
station's words are quoted where they need it (`subway alerts w 4 st '&' wash sq`).
[Commands `subway` suggests](../reference/commands.md#commands-subway-suggests) has
the quoting rules. On a narrow terminal, the command moves to a line of its own
rather than split in two, so it still pastes as one.

There's no `+ N more` line when every alert is shown, and no alerts at all when
none apply.

### A favorite of several stations

A favorite of several stations shows a board for each, and the alerts for all of
them once, under the last board: at most 4 again, each alert once even if it
concerns several of the stations, and `+ N more` with the favorite's name, as in
`subway alerts commute`. Each board still puts `⚠` on its own directions. See
[Favorites of several stations](../favorites/several-stations.md).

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
the station. [Reading the view](../follow/reading.md) has the rest of this view.

## Turning alerts off

`--no-alerts` leaves the alerts out of a board or a followed train:

```sh
subway 86 st lex --no-alerts
subway follow 125 st -l 6 -d down --no-alerts
```

The alerts aren't fetched, the `⚠` marks on headings go with them, and nothing is
said about alerts that couldn't load. To leave them out every time, put `alerts =
false` in the [config file](../config.md#settings)'s `[settings]`; `--alerts` then
brings them back for one run. Of `--alerts` and `--no-alerts`, the last one you type
wins, and either beats the setting. The setting applies to boards, the default
favorite and `subway follow`, with or without `--watch`. It doesn't apply to `subway
alerts`, which you run to see them.

In the JSON, `alerts` is then `null`.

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
feed `alerts`. (The `?` marks are explained in [Trains that may not
come](../board/reading.md#trains-that-may-not-come).)

With `--watch`, a board or a followed train fetches the alerts only every 2½ minutes,
not on every refresh, since they change slowly. If a later fetch fails, the board
keeps the last alerts that loaded, says nothing about it, and tries again at the next
refresh. Only when no fetch has worked since watching began does it say `Couldn't
load service alerts`. Whether each alert is in effect or about to start is worked
out again on every refresh, so an alert comes and goes on time even between fetches.
See [Watch mode](../watch.md).

## As JSON

The JSON of a board and of `subway follow` has the alerts too: every one, in full,
not just the first 4 cut to 2 lines. On a board, each direction's `service_change` is
the `⚠` on its heading. [subway show --json](../json/show.md#alerts) and [subway
follow --json](../json/follow.md#alerts) describe the fields.
