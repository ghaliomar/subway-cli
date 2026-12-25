# How alerts are chosen

This page explains the rules behind the alerts that boards, followed trains and
`subway alerts` show: what an alert applies to, which ones count for a station, a line
or a train, when an alert applies, what its label means, and how the MTA's text is
cleaned before it reaches your terminal. The examples use the same saved alerts as the
rest of this chapter, from Saturday, November 14, 2026, at 11:23 AM.

## What an alert applies to

The MTA attaches each alert to one or more things: a line, a stop, a direction, or
a combination, such as "the 6 at 86 St, downtown". subway goes by these, not by the
alert's words. So when the MTA attaches "Uptown F trains are running with delays"
to the whole F, with no direction, it shows for downtown trains too:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway alerts -l F -d down -->
```text
$ subway alerts -l F -d down
Alerts · F

Line-wide
⚠ Delays    Downtown  E   F   R  trains are running with delays while we conduct
            track maintenance in Queens.

⚠ Delays    Uptown  F  trains are running with delays while we conduct track
            maintenance in Brooklyn.

Planned work and station changes
• Planned   In Brooklyn, Coney Island-bound  F  runs express from Smith-9 Sts to
            Kings Hwy
            Nov 13 - 16, Fri 9:45 PM to Mon 5:00 AM
            All trains at 18 Av and Kings Hwy board from the Manhattan-bound
            platform.
            Trains stop at 7 Av, Church Av and 18 Av.
            For 4 Av-9 St, 15 St-Prospect Park and Fort Hamilton Pkwy, take the
             F  to 7 Av or Church Av and transfer to a Manhattan-bound  F  or
            Court Square-bound  G .
            For service from these stations, take the  F  or  G  to 7 Av or
            Smith-9 Sts and transfer to a Coney Island-bound  F .
            For service to Ditmas Av, Avenue I, Bay Pkwy, Avenue N and Avenue P,
            take the  F  to 18 Av or Kings Hwy and transfer to a Manhattan-bound
             F .
            For service from these stations, take the  F  to 18 Av or Church Av
            and transfer to a Coney Island-bound  F .
            What's happening?
            We're making communications improvements

• Notice    Enter 5 Av/53 St  E   F  Station at 5 Av only Madison Av entrance
            will be exit only
            Through 2026
            What's happening?
            We're replacing escalators
```

The planned express run is attached to the Coney Island-bound F only, so it stays
with `-d down` and would be left out with `-d up`.

## At the station, line-wide, elsewhere

For a station, each alert goes into the first of three groups that fits it:

1. **At the station**: it names one of the station's stops, on one of your lines
   (or on no line in particular), in your direction (or in none). A station of
   several platforms, such as 14 St-Union Sq, counts all of them.
2. **Line-wide**: it's attached to one of your lines as a whole, with no stop.
3. **Elsewhere**: it names other stops on your lines.

An alert that fits none, such as one for other lines only, is left out. Each
command uses the groups its own way:

| Where | At the station | Line-wide | Elsewhere |
|---|---|---|---|
| Under a board | shown | shown | counted in `+ N more` |
| Under a followed train | shown (stops ahead, and stops it skips) | shown | counted |
| `subway alerts <station>` | "At this station" | "Line-wide" | "Elsewhere on these lines" |
| `subway alerts -l <lines>` | (no station) | "Line-wide" | "Planned work and station changes" |
| `subway alerts` | not grouped: urgent alerts in effect, anywhere | | |
| `--upcoming` | not grouped: for a station or lines, those in any of the three groups; otherwise any alert | | |

## Which lines count

- **Under a board:** the lines you give with `-l`, or a favorite's saved lines.
  Without either, the station's lines, plus the line of every train on the board,
  so a train rerouted through the station brings its alerts along.
- **Under a followed train:** the train's line.
- **`subway alerts` for a station or favorite:** the lines you give with `-l`, or a
  favorite's saved lines, or else the station's lines. No trains are loaded, so
  rerouted ones don't add theirs.

Alerts don't tell a line's express from its local, so an express line's alerts are
its line's: `-l FX` means the F here, `-l 6X` the 6, `-l 7X` the 7. Lines are
named as `-l` names them everywhere ([Only some
lines](../board/options.md#only-some-lines)).

## Directions

`-d`, or a favorite's saved direction, keeps the alerts attached to that direction
and those attached to no direction; it leaves out the alerts attached only to the
other direction. These are the MTA's railroad directions, which the board shows as
`↑` and `↓` with each platform's signs. For a favorite of several stations, each
station keeps its own direction.

## The mark on a heading

A board puts `⚠` after a direction's heading when an alert at the station:

- changes service: anything but a station notice, a boarding change or extra
  service;
- is in effect now, not just about to start;
- is attached to that direction, or to no direction, which marks every direction
  shown.

The mark is for the direction, not for one line. Myrtle-Wyckoff Avs is a station
of the L and the M. The M's planned suspension names the station, so it marks both
directions, even though only L trains are listed (the saved data has no M trains):

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway myrtle-wyckoff avs -->
```text
$ subway myrtle-wyckoff avs
Myrtle-Wyckoff Avs                                              updated 11:23:55
↑ Manhattan ⚠
   L   8 Av                   now   4  11  14  19  24  28

↓ Metropolitan Av · Canarsie - Rockaway Parkway ⚠
   L   Canarsie-Rockaway Pkwy   2   8  13  17  22  26

• Boarding  In Brooklyn, transfer across the platform at Myrtle-Wyckoff Avs to
            continue your  M  trip · Nov 14 - 16 and Nov 21 - 23, Sat 12:01 AM…
• Planned   No  M  between Myrtle Av (Broadway) and Delancey St-Essex St All
            trains at Myrtle Av (Broadway) board from the Manhattan-bound…
  + 2 more alerts on these lines · subway alerts myrtle-wyckoff avs
```

With `-l L`, only the L's alerts count, so the marks and the alerts are gone:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway myrtle-wyckoff avs -l L -->
```text
$ subway myrtle-wyckoff avs -l L
Myrtle-Wyckoff Avs   L                                          updated 11:23:55
↑ Manhattan
   L   8 Av                   now   4  11  14  19  24  28

↓ Canarsie - Rockaway Parkway
   L   Canarsie-Rockaway Pkwy   2   8  13  17  22  26
```

The board's JSON has the same marks, as each direction's `service_change`.

## Alerts for a followed train

A followed train's alerts are those for its line, in its direction:

- **shown**: those that name a stop still ahead of it, and line-wide ones;
- **also shown**: a service change in effect for its line and direction that names
  stops the train doesn't make, such as "Coney Island-bound F runs express from
  Smith-9 Sts to Kings Hwy". The real-time data leaves skipped stops out of the
  train's list, so the alert is all there is to tell you. It's shown if a stop it
  names lies ahead of the train; if subway can't tell where some of its stops are,
  it's shown unless another is known to be behind;
- **counted**: those about stops the train has passed, or that lie behind it on its
  line, and others elsewhere on the line.

subway tells whether a stop is behind the train from the stops it has seen it pass,
and from the order of the stop IDs along each line.

## When an alert applies

Each alert has periods when it applies, each with a start and an end. A period
without an end goes on until the MTA removes the alert; one without a start has
always been on; an alert without periods always applies. An alert is **in effect**
during any of its periods, ends included.

The MTA can also ask for an alert to be shown a while before a period starts, often
an hour, so planned work is announced ahead. Within that time, the alert is **about
to start**. Without such a request, an alert shows only once it's in effect.

- **Under a board or a train, and in `subway alerts` for a station, favorite or
  lines:** the alerts in effect and those about to start, which say when they start
  (`from 12:01 PM`).
- **`subway alerts` across the system:** the urgent alerts in effect only.
- **`--upcoming`:** the alerts with a period starting after now and within `--days`
  (7 by default) that aren't in effect now, whether or not the MTA asked to show
  them ahead. Each is listed once, at its next start.

What an alert says about when it applies, such as `Nov 13 - 16, Fri 9:45 PM to Mon
5:00 AM`, is the MTA's own text, shown as written. subway decides from the periods,
not from these words.

## Kinds and labels

The MTA gives each alert a kind. subway shows a label for it, at most 9 characters,
and sorts it as urgent (`⚠`, yellow, first in every list) or not (`•`, dim):

| MTA kind | Label | Urgent | Can mark a heading |
|---|---|---|---|
| Delays, Expect Delays | `Delays` | yes | yes |
| Information Outage | `No data` | yes | yes |
| Suspended, Part Suspended | `Suspended` | yes | yes |
| Stops Skipped | `Skipped` | yes | yes |
| Special Schedule | `Schedule` | yes | yes |
| any kind starting with "Planned" (Planned - Stops Skipped, Planned - Reroute, …) | `Planned` | no | yes |
| Reduced Service | `Reduced` | no | yes |
| Station Notice | `Notice` | no | no |
| Boarding Change | `Boarding` | no | no |
| Extra Service | `Extra` | no | no |
| any other kind | the kind, cut to whole words that fit in 9 characters (Station Reopening: `Station`) | yes | yes |
| none given | `Alert` | yes | yes |

The JSON gives the MTA's kind as it is, in `kind`, and the class in `urgent`.

## The MTA's text

The alerts feed is text from the internet that ends up on your terminal, so subway
cleans it first:

- **Language:** the English text, or if there's none, the first translation.
- **Control characters** are removed, so an alert can't send your terminal escape
  sequences that retitle it, write to the clipboard or clear the screen; what's left
  of such a sequence shows as harmless text. Line breaks still separate paragraphs,
  and tabs become spaces.
- **Bidi controls** (U+202A to U+202E, U+2066 to U+2069), which can make text show
  in another order than it reads, are removed.
- **Invisible characters** are removed: the bidi marks (U+200E, U+200F, U+061C),
  the zero-width characters (U+200B to U+200D, U+2060, U+FEFF), the invisible math
  operators (U+2061 to U+2064) and the Mongolian vowel separator (U+180E). They show
  nothing, but they let two alerts that look the same differ, and can confuse a
  terminal or a screen reader. An emoji joined from others with the zero-width
  joiner, such as a family, shows as the emoji it's made of. The soft hyphen and
  the tag characters that spell the flags of England, Scotland and Wales are kept.
  What you type, such as a favorite's name, isn't cleaned this way.
- **Picture placeholders**, such as `[shuttle bus icon]` and
  `[accessibility icon]`, are removed: so is anything else in brackets that ends
  with the word "icon". That's why `subway alerts -l 7` says "Transfer between the  7
  and at Mets-Willets Point": the MTA's text has a shuttle bus picture there.
- **Lines** written `[6]` show as badges, and `[6X]` as the express badge `6◆`;
  anything else in brackets stays as written. The JSON keeps `[6]`.
- **Spaces:** runs of spaces and line breaks become one space in the summary and in
  when it applies, so a summary the MTA wrote on two lines reads as one ("skips
  Jackson Av All trains at 3 Av/149 St board from the uptown platform"). The
  description keeps a paragraph per line, without blank lines.
- **Length:** a summary is cut at 1,500 characters, a description at 15,000, when
  it applies at 1,000 and a kind at 250, ending in `…`. Each is about ten times the
  longest seen in real alerts, so only a feed gone wrong reaches them. Only the first
  2,000 things an alert is attached to are read.
- **Lines that aren't lines:** a part of an alert attached to a line ID that isn't 1
  to 4 letters and digits is dropped whole, rather than kept for every line.

A feed that isn't JSON in the alerts feed's shape, or has a time that isn't a
number, is rejected whole as `bad data`: a garbled end time read as "no end" would
keep an alert on the board forever. Missing fields take defaults, and empty alerts
are skipped.
