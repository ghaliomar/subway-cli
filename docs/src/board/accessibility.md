# Accessibility

`subway search` says which stations riders who need step-free access can use, in
its Access column, from the MTA's station data:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway search union sq -->
```text
$ subway search union sq
Note: accessibility shows how each station was built. subway can't see elevator
or escalator outages yet, so an elevator may be out of service. Check
https://www.mta.info/elevator-escalator-status before you travel.
Stop ID  Station         Lines                        Borough    Access
R20      14 St-Union Sq   N   Q   R   W   L   4   5   Manhattan  accessible
                          6                                      (N Q R W L),
                                                                 no
                                                                 (4 5 6)
R32      Union St         R                           Brooklyn   no
R16      Times Sq-42 St   N   Q   R   W   A   C   E   Manhattan  accessible
                          1   2   3   7   S 
```

The board itself doesn't say; search for the station to find out, or read its
`accessibility` in [`subway search --json`](../json/search.md#the-results).

## What the Access column says

The MTA's data says it platform by platform, and direction by direction:

- `accessible`: accessible in both directions.
- `↑ only` or `↓ only`: accessible for trains going one way only, the board's ↑ or
  ↓ (see [Directions and platform signs](reading.md#directions-and-platform-signs)).
  At 50 St on the C and E, `↓ only` means the downtown platform.
- `partial`: partly accessible, in a way the MTA's data doesn't spell out.
- `no`: not accessible.
- `unknown`: the MTA's data has a value its documentation doesn't list. It's `null`
  in the [JSON](../json/search.md#the-results).

In the station data bundled with this release, every platform is `accessible`,
`↑ only`, `↓ only` or `no`; `partial` and `unknown` are there for when the MTA's
data says so.

The MTA's notes follow in parentheses when it has any. They say which trains a
platform accessible one way only is for, which can be narrower than the arrow.
`↑ only (Uptown local only)` at 86 St on the Lexington Av line means the uptown
local platform, not the express one:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway search 86 st -->
```text
$ subway search 86 st
Note: accessibility shows how each station was built. subway can't see elevator
or escalator outages yet, so an elevator may be out of service. Check
https://www.mta.info/elevator-escalator-status before you travel.
Stop ID  Station  Lines        Borough    Access
R44      86 St     R           Brooklyn   accessible
N10      86 St     N           Brooklyn   no
A20      86 St     C   B       Manhattan  no
121      86 St     1           Manhattan  no
626      86 St     4   5   6   Manhattan  ↑ only (Uptown local only)
Q04      86 St     Q           Manhattan  accessible
```

## Stations whose platforms differ

When a station's platforms differ, the column gives each word with the lines it's
for, and any notes after a colon, as at 14 St-Union Sq above, or at Court Sq:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway search court sq -->
```text
$ subway search court sq
Note: accessibility shows how each station was built. subway can't see elevator
or escalator outages yet, so an elevator may be out of service. Check
https://www.mta.info/elevator-escalator-status before you travel.
Stop ID  Station          Lines                Borough    Access
F09      Court Sq          E   F   G   7       Queens     ↓ only
                                                          (E F:
                                                          Manhattan-bound only),
                                                          accessible
                                                          (G 7)
R16      Times Sq-42 St    N   Q   R   W   A   Manhattan  accessible
                           C   E   1   2   3 
                           7   S 
R28      Borough Hall      R   2   3   4   5   Brooklyn   no
                                                          (R),
                                                          accessible
                                                          (2 3 4 5)
R17      34 St-Herald Sq   N   Q   R   W   B   Manhattan  accessible
                           D   F   M 
A32      W 4 St-Wash Sq    A   C   E   B   D   Manhattan  accessible
                           F   M 
```

When that's too wide for the column, it breaks between them and before each
parenthesis first, so each line reads on its own.

## Narrow terminals

On a terminal too narrow for the table with every header and word whole, such as
with a large font, the Borough column is left out first, so words like `accessible`
stay whole and a screen reader reads them as words. Only a word too long even then
is split, as `Clinton-Washington` is at 40 columns; the results for `times sq`,
`court sq` and `union sq` fit there with every word whole. The lines and names, or
else the stop IDs, still tell stations of the same name apart, and the JSON always
has the borough.

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=40 subway search fulton -->
```text
$ subway search fulton
Note: accessibility shows how each
station was built. subway can't see
elevator or escalator outages yet, so an
elevator may be out of service. Check
https://www.mta.info/elevator-escalator-status
before you travel.
Stop  Station          Lines  Access
ID
M22   Fulton St         J     accessible
                        Z 
                        A 
                        C 
                        2 
                        3 
                        4 
                        5 
G36   Fulton St         G     no
A44   Clinton-Washing   C     no
      ton Avs
A28   34 St-Penn        A     accessible
      Station           C 
                        E 
S01   Franklin Av       S     accessible
                        C 
A47   Kingston-Throop   C     no
      Avs
R16   Times Sq-42 St    N     accessible
                        Q 
                        R 
                        W 
                        A 
                        C 
                        E 
                        1 
                        2 
                        3 
                        7 
                        S 
```

## Only accessible stations

`--accessible` lists only the stations accessible on at least one line, even if only
one way or partly. `subway search 86 st --accessible` leaves out the 86 Sts with no
step-free access:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway search 86 st --accessible -->
```text
$ subway search 86 st --accessible
Note: accessibility shows how each station was built. subway can't see elevator
or escalator outages yet, so an elevator may be out of service. Check
https://www.mta.info/elevator-escalator-status before you travel.
Stop ID  Station  Lines        Borough    Access
R44      86 St     R           Brooklyn   accessible
626      86 St     4   5   6   Manhattan  ↑ only (Uptown local only)
Q04      86 St     Q           Manhattan  accessible
```

It leaves the other stations out before it takes the best 10, so where no station of
that name has step-free access, it lists the next-best matches that do, which can be
other stations entirely. Neither Bergen St is accessible, so
`subway search bergen st --accessible` lists Chambers St, St George, Bay Ridge-95 St
and others. When none matches, it says `No matching accessible stations.` and exits
with code 1.

## What the data doesn't say

The Access column says how each station was built, not whether an elevator is
working today. `subway` can't see the MTA's elevator and escalator outages yet,
since the MTA's feed of them needs an API key, which `subway` does without. So every
search starts with a note saying so, on stderr, in yellow, whatever it finds, and
its JSON repeats the note in `warnings.notes`. Nothing turns the note off. Check the
MTA's [elevator and escalator status](https://www.mta.info/elevator-escalator-status)
before you travel.
