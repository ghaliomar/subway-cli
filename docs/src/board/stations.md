# Naming a station

Every command that takes a station, `subway show`, `subway alerts`,
`subway follow` and `subway fav add`, reads it the same way. You can give a
station's name, one of its stop IDs, or the name of a favorite.

## Names

Names are matched loosely, so you can type them as you'd say them:

- Case and punctuation don't matter, and `&` reads as "and".
- `14th` reads as `14`, and number words up to `tenth` as numbers: `second av` is
  `2 av`.
- Words the MTA abbreviates are abbreviated as it does: `street` is `st`, `avenue`
  (or `ave`) `av`, `square` `sq`, `boulevard` `blvd`, `parkway` `pkwy`, `place`
  `pl`, `road` `rd`, `heights` `hts`, `center` `ctr`, `junction` `jct`, `terminal`
  `term` and `plaza` `plz`; `north`, `south`, `east` and `west` are `n`, `s`, `e`
  and `w`.
- The start of a word is enough, as `lex` is for Lexington Av.
- Small typos are forgiven: `unoin sq` and `bedfrod av` find 14 St-Union Sq and
  Bedford Av. Numbers have to be right, though: `62` is never taken for `86`.

So `union square`, `14th street union square` and `unoin sq` all find
14 St-Union Sq, and `bedfrod av` finds Bedford Av:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway bedfrod av -->
```text
$ subway bedfrod av
Bedford Av                                                      updated 11:23:55
↑ Manhattan
   L   8 Av                   now   3  11  16  23  26

↓ Canarsie - Rockaway Parkway
   L   Canarsie-Rockaway Pkwy   1   6  10  15  19  24  28
```

A station's name is matched along with its context: the names of its lines (such
as `lex` for Lexington Av, or `sea beach`), the routes that stop there (`6`), and
its borough (`brooklyn`). Name words count for more, so the context only tells
stations of the same name apart. That's how `86 st lex` and `86 st 6` both find the
86 St on the Lexington Av line.

## Stop IDs

Each station has a stop ID for each of its platforms, such as `626` for 86 St on
the Lexington Av line, or `L08` for Bedford Av. Any of them names the whole
station, in any case: `subway 626`, `subway a20`. Lists of stations, from
[`subway search`](#finding-stations-with-search) or from a name that fits several,
show the first platform's.

A stop ID is the one way to name a station that never needs narrowing down, so it's
what `subway fav add` saves (see [Favorites](../favorites.md)).

## What comes first

When the words could mean more than one thing, `subway` takes, in this order:

1. A stop ID. It always means its station, in any case, even if a favorite has that
   name.
2. A favorite's name, in any case. A favorite called `work` is shown rather than
   York St.
3. A station's name.

## When a name fits several stations

Many names belong to several stations: there are six called 86 St. When the words
fit several about equally well, `subway` lists them rather than guess, with their
stop IDs, routes, lines and boroughs, and exits with code 2:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway 86 st -->
```text
$ subway 86 st
86 st matches several stations:
   R44  86 St [R] — 4th Av, Brooklyn
   N10  86 St [N] — Sea Beach, Brooklyn
   A20  86 St [C B] — 8th Av - Fulton St, Manhattan
   121  86 St [1] — Broadway - 7Av, Manhattan
   626  86 St [4 5 6] — Lexington Av, Manhattan
   Q04  86 St [Q] — Second Av, Manhattan
Add a line, route or borough to narrow it down (e.g. 86 st lex), or use the stop
ID on the left.
```

Add a line's name, a route or a borough to narrow it down (`86 st lex`,
`86 st 6`), or use a stop ID from the list. A borough narrows the list, but two of
the 86 Sts are in Brooklyn:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway 86 st brooklyn -->
```text
$ subway 86 st brooklyn
86 st brooklyn matches several stations:
   R44  86 St [R] — 4th Av, Brooklyn
   N10  86 St [N] — Sea Beach, Brooklyn
Add a line, route or borough to narrow it down (e.g. 86 st lex), or use the stop
ID on the left.
```

The same holds for the 14th Streets. `14th street` alone lists the two stations on
14 St, which the MTA names 8 Av and 14 St, and not 14 St-Union Sq:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway 14th street -->
```text
$ subway 14th street
14th street matches several stations:
   L01  8 Av [L A C E] — Canarsie, 8th Av - Fulton St, Manhattan
   L02  14 St [L F M 1 2 3] — Canarsie, 6th Av - Culver, Broadway - 7Av,
Manhattan
Add a line, route or borough to narrow it down (e.g. 86 st lex), or use the stop
ID on the left.
```

## Picking a station by its lines

`-l` does more than filter the board's trains: it also says which station you mean,
on the board, in `subway alerts`, in `subway follow`, and in `subway fav add`, so
a favorite shows what `subway` shows for the same words. `subway bergen st` lists
two stations:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway bergen st -->
```text
$ subway bergen st
bergen st matches several stations:
   F20  Bergen St [F G] — 6th Av - Culver, Brooklyn
   236  Bergen St [2 3] — Eastern Pky, Brooklyn
Add a line, route or borough to narrow it down (e.g. 86 st lex), or use the stop
ID on the left.
```

`subway bergen st -l F` is the F's Bergen St, not the 2 and 3's.

`subway atlantic av` is the L's Atlantic Av, whose name it is exactly. With
`-l Q`, it's Atlantic Av-Barclays Ctr, where the Q stops:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway atlantic av -l Q --no-alerts -->
```text
$ subway atlantic av -l Q --no-alerts
Atlantic Av-Barclays Ctr   Q                                    updated 11:23:55
↑ Manhattan
   Q   96 St                      1   8  16  26

↓ Brighton Beach & Coney Island
   Q   Coney Island-Stillwell …   2   9  17  25
```

Here's how `-l` decides:

- It starts from the stations the words alone would find or list. Those where one
  of the lines normally stops are kept; with several lines, any of them counts.
- If none of those has one of the lines, it also looks at stations whose name, or a
  part of one after a `-`, `/` or `(`, begins with the words. That's how `53 st -l 6`
  finds Lexington Av/53 St, and `atlantic av -l Q` Atlantic Av-Barclays Ctr. A
  compass letter before a part can be left out: `tremont av -l 6` is Westchester
  Sq-E Tremont Av. Words found only further on in a name don't count: `116 st -l A`
  isn't Rockaway Park-Beach 116 St.
- If that leaves one station, it's the one. If it leaves several, only those are
  listed:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway 86 st -l 1,4 -->
```text
$ subway 86 st -l 1,4
86 st matches several stations on the 1 and 4:
   121  86 St [1] — Broadway - 7Av, Manhattan
   626  86 St [4 5 6] — Lexington Av, Manhattan
Use the stop ID on the left, or add the line's name after the station's (e.g. 86
st 7av).
```

- If the lines stop at none of the stations, it's as without `-l`, since a train
  can be rerouted there, or stop there only at night. If that finds several, the
  list says the lines don't normally stop at any of them, and names a station
  where they do stop whose name has the same words. A longer name it suggests, such
  as `116 st fulton st` here, always names one of the stations listed.

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway 116 st -l A -->
```text
$ subway 116 st -l A
116 st matches several stations, and the A doesn't normally stop at any of them:
   A16  116 St [C B] — 8th Av - Fulton St, Manhattan
   622  116 St [6] — Lexington Av, Manhattan
   226  116 St [2 3] — Lenox - White Plains Rd, Manhattan
The A stops at Rockaway Park-Beach 116 St (H15).
Use the stop ID on the left, or add the line's name after the station's (e.g.
116 st fulton st).
```

- If the words alone find one station, and the lines don't stop there, that
  station's board shows only those lines' trains, under no platform signs, since
  none of its platforms serves them. Rerouted trains would still show:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway union sq -l A -->
```text
$ subway union sq -l A
14 St-Union Sq   A                                              updated 11:23:55
No trains in the next 30 min

  + 4 more alerts on these lines · subway alerts union sq -l A
```

A stop ID still means its own station, whatever `-l` says, and so does a favorite.

## Finding stations with search

`subway search` finds stations from a few words, and gives their stop IDs:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway search bedford -->
```text
$ subway search bedford
Note: accessibility shows how each station was built. subway can't see elevator
or escalator outages yet, so an elevator may be out of service. Check
https://www.mta.info/elevator-escalator-status before you travel.
Stop ID  Station                           Lines    Borough   Access
L08      Bedford Av                         L       Brooklyn  accessible
D03      Bedford Park Blvd                  B   D   Bronx     accessible
G33      Bedford-Nostrand Avs               G       Brooklyn  no
405      Bedford Park Blvd-Lehman College   4       Bronx     no
```

It lists up to 10 stations, best first, read as names are read on the board (see
[Names](#names)), so a line's name, a route or a borough brings the station you
mean to the top: `subway search 86 st lex` lists the 86 St on the Lexington Av line
first. Matches too weak are left out, but stations that share little more than a
word like `st` with what you typed can still fill the rest of the 10:
`subway search bergen st` lists the two Bergen Sts, then Bushwick Av-Aberdeen St,
Chambers St and others. When nothing matches, it says `No matching stations.` and
exits with code 1.

The columns are:

- **Stop ID**: the station's first stop ID, which names it anywhere a name does,
  except in `subway search` itself.
- **Station**: its name.
- **Lines**: the routes that normally stop there, in the MTA's data order.
- **Borough**: left out first on a narrow terminal, so other words can stay whole.
  The [JSON](../json/search.md#the-results) always has it.
- **Access**: whether riders who need step-free access can use the station. See
  [Accessibility](accessibility.md) for what each word means, for the note every
  search starts with, and for `--accessible`.

The note goes to stderr, in yellow, so `subway search bedford > stations.txt`
writes only the table. `--json` prints the results as one line of JSON for scripts;
[`subway search --json`](../json/search.md) describes its fields.
