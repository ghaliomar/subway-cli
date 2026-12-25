# Favorites of several stations

A favorite can show several stations, one board under another, such as the two
stations you choose between on the way to work. Each station has its own lines,
direction and walking time.

## Adding a station

`subway fav add <name> <station> --append` adds a station to a favorite, after its
other stations, with the `-l`, `-d` and `--walk` given, and says which of how many
stations it is:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add commute bedford av -l L -d up --walk 6; SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add commute lorimer st -l L -d up --walk 9 --append -->
```text
$ subway fav add commute bedford av -l L -d up --walk 6
Saved commute → Bedford Av (L) ↑ Manhattan, 6 min walk  ~/.config/subway/config.toml
$ subway fav add commute lorimer st -l L -d up --walk 9 --append
Added Lorimer St (L) ↑ Manhattan to commute (station 2 of 2), with a walk of 9 min  ~/.config/subway/config.toml
```

- A favorite of one station becomes one of two.
- Without a favorite of that name, `--append` saves a new one, as `subway fav add`
  does without it.
- Without `--append`, `subway fav add` replaces the favorite whole, all its stations
  included.

## The boards

`subway commute` then shows a board for each station, in order, each with its own
heading, lines, direction and walking time, all from one fetch of the MTA's data:

<!-- example: config: subway fav add commute bedford av -l L -d up --walk 6; subway fav add commute lorimer st -l L -d up --walk 9 --append | SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway commute -->
```text
$ subway commute
Bedford Av   L                                     6 min walk · updated 11:23:55
↑ Manhattan
   L   8 Av now   3  11  16  23  26

Lorimer St   L                                     9 min walk · updated 11:23:55
↑ Manhattan
   L   8 Av   2  10  15  22  25
```

- The service alerts for all the stations come once, under the last board: at most
  four, as for one station, then `+ N more` with the command that lists them all,
  such as `subway alerts commute`. The example in the next section has some.
- `-l` and `-d` on the command line apply to every station: `subway commute -d both`
  shows both directions at each.
- `--walk` doesn't, since each station has its own walking time. It's a usage error
  (exit 2), which says how to change one station's:

  <!-- example: config: subway fav add commute bedford av -l L -d up --walk 6; subway fav add commute lorimer st -l L -d up --walk 9 --append | SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway commute --walk 3 -->
  ```text
  $ subway commute --walk 3
  --walk can't be used with commute, which has 2 stations, each with its own
  walking time. Leave it out, or change a station's with `subway fav add commute
  <station> -l <lines> -d <direction> --walk <minutes> --append`, which replaces
  that station's entry, so give its lines and direction again.
  ```

- Where a station's name doesn't fit beside both the walking time and the time
  of the update, as on a narrow terminal, the walking time moves to the line below.
  See [the board](../board.md).
- `subway alerts commute` shows the alerts for all the stations, each alert once. Its
  title names each station, with its lines and direction. See
  [Service alerts](../alerts.md).
- `subway follow commute` can't tell which station you mean, so it's an error
  (exit 2) that lists the stations and shows how to follow a train at one:

  <!-- example: config: subway fav add commute bedford av -l L -d up --walk 6; subway fav add commute lorimer st -l L -d up --walk 9 --append | SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow commute -->
  ```text
  $ subway follow commute
  commute has 2 stations; follow a train at one of them, as in `subway follow L08
  -d up`.
    Stations: Bedford Av (L) and Lorimer St (L)
  ```

- With `--watch`, every board is redrawn at each refresh; if they don't fit the
  terminal's height, the frame is cut at the bottom. `--bell` needs a direction at
  every station, from `-d` for all of them or saved for each. Each station counts
  its own walking time, and a train rings once, at whichever station it first comes
  within reach of. See [Watch mode](../watch.md).

## The same station with other lines

The same station with other lines is a board of its own. At 14 St-Union Sq, for
example, you might want the downtown 4, 5 and 6 and the L towards 8 Av:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add usq union sq -l 4,5,6 -d down; SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add usq union sq -l L -d up --append; SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway usq -->
```text
$ subway fav add usq union sq -l 4,5,6 -d down
Saved usq → 14 St-Union Sq (4 5 6) ↓ Downtown & Brooklyn  ~/.config/subway/config.toml
$ subway fav add usq union sq -l L -d up --append
Added 14 St-Union Sq (L) ↑ 8 Av to usq (station 2 of 2)  ~/.config/subway/config.toml
$ subway usq
14 St-Union Sq   4   5   6                                      updated 11:23:55
↓ Downtown & Brooklyn
   4   Crown Hts-Utica Av       now  18  28
   6   Brooklyn Bridge-City Ha…   1  10  18  24
   5   Bowling Green             12

14 St-Union Sq   L                                              updated 11:23:55
↑ 8 Av
   L   8 Av   2   6  10  18  23

• Reduced    5  runs every 20 minutes · Nov 14 - 15, Sat and Sun, days and
            evenings
• Reduced    6  runs every 8 minutes · Nov 14 - 15, Nov 21 - 22, Nov 28 - 29,
            Dec 5 - 6, and Dec 12 - 13, Sat and Sun, days and evenings
  + 3 more alerts on these lines · subway alerts usq
```

## Changing one station

If the favorite has the station already with the same lines, in any order (or neither
has any lines), `--append` replaces that entry instead, in its place. It replaces it
whole, so a direction and a walking time it had are dropped unless you give them
again. That's how to change one station's walking time:

<!-- example: config: subway fav add commute bedford av -l L -d up --walk 6; subway fav add commute lorimer st -l L -d up --walk 9 --append | SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add commute bedford av -l L -d up --walk 8 --append; SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav list -->
```text
$ subway fav add commute bedford av -l L -d up --walk 8 --append
Replaced Bedford Av (L) ↑ Manhattan in commute (station 1 of 2), with a walk of 8 min  ~/.config/subway/config.toml
$ subway fav list
Name     Station                  Lines  Direction
commute  Bedford Av (8 min walk)   L     ↑ Manhattan
         Lorimer St (9 min walk)   L     ↑ Manhattan
~/.config/subway/config.toml
```

The message says whether it added or replaced the station.

A name that fits several stations, one of which is the favorite's, means that one.
With `gym` saved at the Lexington Av line's 86 St, `86 st` is that station:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add gym 86 st lex -d up; SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add gym 86 st -d up --walk 4 --append -->
```text
$ subway fav add gym 86 st lex -d up
Saved gym → 86 St ↑ Uptown & The Bronx  ~/.config/subway/config.toml
$ subway fav add gym 86 st -d up --walk 4 --append
Replaced 86 St ↑ Uptown & The Bronx in gym, with a walk of 4 min  ~/.config/subway/config.toml
```

## Removing one station

`subway fav rm <name> --station <station>` removes one station from a favorite, which
keeps the others. If the favorite has the station more than once, with other lines,
it lists them and asks which (exit 2). Pick one with `-l`, giving its lines in any
order, as its board shows them, or `-l ''` for the one without lines. The favorite's
last station can't be removed this way (exit 1); remove the favorite with
`subway fav rm <name>` instead:

<!-- example: config: subway fav add usq union sq -l 4,5,6 -d down; subway fav add usq union sq -l L -d up --append | SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav rm usq --station union sq; SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav rm usq --station union sq -l L; SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav rm usq --station union sq -->
```text
$ subway fav rm usq --station union sq
usq has 14 St-Union Sq more than once, with other lines: 14 St-Union Sq (4 5 6)
and 14 St-Union Sq (L). Pick one with -l, as in `subway fav rm usq --station
union sq -l 4,5,6`.
$ subway fav rm usq --station union sq -l L
Removed 14 St-Union Sq (L) from usq, which has 1 station left.
$ subway fav rm usq --station union sq
14 St-Union Sq is the only station of usq; remove the favorite with `subway fav
rm usq` instead.
```

`-l` goes only with `--station`. The favorite stays the default if it was.

A station the favorite doesn't have is an error (exit 1) that lists the stations it
has:

<!-- example: config: subway fav add commute bedford av -l L -d up --walk 6; subway fav add commute lorimer st -l L -d up --walk 9 --append | SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav rm commute --station union sq -->
```text
$ subway fav rm commute --station union sq
commute doesn't have 14 St-Union Sq; its stations are Bedford Av (L) and Lorimer
St (L).
```

The words you saved a station with find it, with or without the lines you gave, and
so does its stop ID: Atlantic Av-Barclays Ctr, saved with `atlantic av -l Q`, is found
by `atlantic av`, `atlantic av -l Q` or `R31`. If the words could mean several of the
favorite's stations, as when it has the L's Atlantic Av too, it lists those and asks
which (exit 2):

<!-- example: config: subway fav add work union sq -l 4,5,6; subway fav add work atlantic av -l Q --append | SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add work atlantic av -l L --append; SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav rm work --station atlantic av; SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav rm work --station atlantic av -l Q -->
```text
$ subway fav add work atlantic av -l L --append
Added Atlantic Av (L) to work (station 3 of 3)  ~/.config/subway/config.toml
$ subway fav rm work --station atlantic av
atlantic av could mean several stations of work: R31 Atlantic Av-Barclays Ctr
(Q) and L24 Atlantic Av (L). Pick one with -l or by its stop ID, as in `subway
fav rm work --station atlantic av -l Q`.
$ subway fav rm work --station atlantic av -l Q
Removed Atlantic Av-Barclays Ctr (Q) from work, which has 2 stations left.
```

## A station saved by 0.2.0 at another station

0.2.0 went by a station's words alone, without its lines, so `subway fav add work
atlantic av -l Q` saved the L's Atlantic Av, where the Q doesn't stop. Since 0.3.0
those words with `-l Q` mean Atlantic Av-Barclays Ctr. `--append` with them adds
that station and leaves the old one alone, with a note giving the command that
removes it. With this favorite, as 0.2.0 saved it:

```toml
[favorites.work]
station = "L24"
name = "Atlantic Av"
lines = ["Q"]
```

<!-- example: config file: the TOML above | SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add work atlantic av -l Q --append -->
```text
$ subway fav add work atlantic av -l Q --append
Note: work still has Atlantic Av with the Q, which doesn't normally stop there.
Remove it with subway fav rm work --station L24 -l Q.
Added Atlantic Av-Barclays Ctr (Q) to work (station 2 of 2)  ~/.config/subway/config.toml
```

To move such a favorite to the station you meant, save it again without `--append`:
`subway fav add work atlantic av -l Q`.
