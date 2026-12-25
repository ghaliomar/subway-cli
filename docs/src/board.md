# The board

Name a station, and `subway` shows its board: the next trains in each direction,
under the station's own platform signs, with the minutes until each, then the
service alerts that affect them.

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway union sq -->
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

Station names need no quotes: `subway` joins the words you type with single spaces.
`subway union sq` is short for `subway show union sq`. `show` is the command
`subway` runs whenever the first word isn't one of its commands (`alerts`, `follow`,
`search`, `fav`, `completions`, `help`), so both forms take the same options, before
or after the station. `subway help show` describes them all.

This chapter covers:

- [Naming a station](board/stations.md): names, stop IDs, what to do when a name
  fits several stations, how `-l` picks among them, and `subway search`.
- [Reading the board](board/reading.md): the header, the directions and their
  platform signs, rows and times, trains that may not come, warnings, and the alerts
  under the board.
- [Board options](board/options.md): every option of `subway show`.
- [Accessibility](board/accessibility.md): what `subway search` says about
  step-free access, and what it can't know.

## Without a station

Leave the station out and `subway` shows your default favorite, as if you'd typed
its name; [The default favorite](favorites.md#the-default-favorite) says how to set one.
Until you do, `subway` alone prints the help, and options without a station are an
error that tells you how to set one. Both exit with code 2:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway --window 10 -->
```text
$ subway --window 10
No station given, and there's no default favorite to show. Name a station, as in
`subway union sq -w`, or make a favorite the default with `subway fav default
<name>`.
```

## Options at a glance

| Option | What it does | More |
|---|---|---|
| `-l`, `--line <LINES>` | Only these lines; also picks among same-named stations | [Only some lines](board/options.md#only-some-lines) |
| `-d`, `--direction <DIRECTION>` | Only one direction: `up` or `down` (and other words), or `both` | [One direction](board/options.md#one-direction) |
| `--walk <MINUTES>` | Dim the trains you can't walk to in time (0 to 60) | [Walking time](board/options.md#walking-time) |
| `--window <MINUTES>` | How far ahead to look (1 to 90; default 30) | [How far ahead](board/options.md#how-far-ahead) |
| `--trips` | Each train on its own row, with its trip ID | [Trip IDs](board/options.md#trip-ids) |
| `--alerts`, `--no-alerts` | Show or leave out the alerts under the board | [Alerts on or off](board/options.md#alerts-on-or-off) |
| `--json` | The board as JSON, for scripts | [JSON](board/options.md#json) |
| `-w`, `--watch`, `--interval <SECONDS>`, `--bell <MINUTES>` | Keep the board up and refresh it; ring the bell when a train gets close | [Watching and the bell](board/options.md#watching-and-the-bell) |
| `-h`, `--help` | The help: `-h` short, `--help` long | |

`subway show` has no `--next`: that's for [following a train](follow.md).
