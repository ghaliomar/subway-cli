# JSON output

`--json` makes five commands print JSON instead of a board, a trip, a list or a table:

| Command | Prints | Fields |
|---|---|---|
| `subway show` (`subway <station>`) | the board | [`subway show --json`](json/show.md) |
| `subway alerts` | the service alerts | [`subway alerts --json`](json/alerts.md) |
| `subway follow` | one train's trip | [`subway follow --json`](json/follow.md) |
| `subway search` | the stations that match | [`subway search --json`](json/search.md) |
| `subway fav list` | your favorites | [`subway fav list --json`](json/fav-list.md) |

It's for scripts, status bars and launchers, which can't rely on text whose layout
changes with the terminal's width. `fav add`, `fav rm`, `fav default`, `completions`
and `help` have no JSON.

This page covers what holds for all five: how the output is laid out, what the
`schema` promises, how values are written, watch mode, warnings, errors, and the
objects they share. The command pages list every field.

## One object per line

Each command prints one JSON object on one line, ending with a newline. It has no
colors and is the same whatever the terminal's width. The line is written in one go
and flushed at once, so a program reading it never gets half a line.

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway bedford av -d up --window 4 --json -->
```text
$ subway bedford av -d up --window 4 --json
{"schema":1,"station":{"name":"Bedford Av","stop_ids":["L08"],"lines":["L"],"borough":"Brooklyn"},"updated":"2026-11-14T11:23:55-05:00","walk":null,"directions":[{"direction":"N","label":"Manhattan","service_change":false,"arrivals":[{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"065600_L..N","time":"2026-11-14T11:24:24-05:00","minutes":0,"catchable":true,"likely_ghost":false},{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"066200_L..N","time":"2026-11-14T11:27:40-05:00","minutes":3,"catchable":true,"likely_ghost":false}],"next":null}],"boards":[{"station":{"name":"Bedford Av","stop_ids":["L08"],"lines":["L"],"borough":"Brooklyn"},"walk":null,"directions":[{"direction":"N","label":"Manhattan","service_change":false,"arrivals":[{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"065600_L..N","time":"2026-11-14T11:24:24-05:00","minutes":0,"catchable":true,"likely_ghost":false},{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"066200_L..N","time":"2026-11-14T11:27:40-05:00","minutes":3,"catchable":true,"likely_ghost":false}],"next":null}]}],"alerts":[],"warnings":{"stale_minutes":null,"failed_feeds":[],"notes":[]}}
```

Pipe it to a JSON tool to read it or pick out what you need. With
[jq](https://jqlang.org/), `subway bedford av --json | jq .` lays it out over several
lines, and this prints how many minutes away the next train down the L, to Canarsie,
is:

<!-- example
skip: uses jq
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway bedford av -d down --json | jq '.directions[0].arrivals[0].minutes'
-->
```text
$ subway bedford av -d down --json | jq '.directions[0].arrivals[0].minutes'
1
```

With a walking time, from `--walk` or a favorite, a train you can't reach in time has
`catchable` `false`, so `jq 'first(.directions[0].arrivals[] | select(.catchable)) |
.minutes'` gives the first one you can catch: `6`, with `--walk 4` here.

Parse the output as JSON rather than matching its text.

## The schema and what changes it

The JSON is part of `subway`'s public interface, as the command line is. Every object
starts with `schema`, the format's version, now `1`.

- New fields can be added without changing `schema`. Ignore fields you don't know.
- Removing or renaming a field, or changing what one means, raises `schema`, with a
  note in the
  [changelog](https://github.com/ghaliomar/subway-cli/blob/main/CHANGELOG.md).

So a script that checks `schema` is `1` and ignores unknown fields keeps working
until the changelog says otherwise.

Field names are `snake_case`.

## Values

### `null`, never left out

A field with no value is `null`; it's never left out, so every object of a kind has
the same fields. Some fields tell `null` from an empty list. The board's `alerts`,
for example, is `[]` when there are no alerts and `null` when alerts are off or
couldn't be loaded. With `jq`, `(.alerts // [])[]` reads either as no alerts.

### Times

Times are [RFC 3339](https://www.rfc-editor.org/rfc/rfc3339) strings, to the second,
in New York time with New York's offset at that time, such as
`2026-11-14T11:24:24-05:00`: `-05:00` in winter and `-04:00` in summer. A fraction of a
second is dropped, not rounded. In the hour that repeats when the clocks go back, the
offset tells the two apart: `2026-11-01T01:30:00-04:00` comes an hour before
`2026-11-01T01:30:00-05:00`.

Each object has an `updated` time: the time the output is for, which its minutes
count from.

### Minutes

`minutes` fields are whole minutes from `updated` to a time, rounded down and never
below `0`: `0` is the board's `now`, and a time already past is `0` too. Use the
time field beside it when you need seconds. The text sometimes rounds the other way
or counts from elsewhere, so it can say a minute more; each command page says where.

### Directions, lines and stop IDs

- **Directions** are `"N"` or `"S"`, the MTA's railroad direction, as `-d` takes it:
  north is up (↑ on the board), south is down (↓). Which way a train really goes is
  in the platform signs' words, in a board's `label`.
- **Lines** are routes as riders name them: `"6"`, `"L"`, `"S"` for the shuttles,
  `"SIR"` for the Staten Island Railway. A train's express is a separate `express`
  field, so the 6 express is `"6"` with `express` `true`. A favorite's `lines` are as
  `-l` takes them, so they can say `"FX"`.
- **Stop IDs** name a station's platforms, such as `"L08"`. Where a field is for one
  direction, the stop ID ends with its letter, such as `"L08N"`. Any of a station's
  stop IDs names it in a command.

### Text from the MTA's feeds

The MTA's feeds aren't trusted, and their text is checked as it is for the board:

- Alert text has its control characters, bidi controls and invisible characters
  (zero-width spaces, bidi marks and the like) removed, and picture placeholders such
  as `[shuttle bus icon]` taken out. Lines stay written as `[6]`.
- Alert text is cut to a length far beyond any real alert's, ending in `…` when cut:
  `kind` to 250 characters, `header` to 1,500, `when` to 1,000 and `description` to
  15,000. Only a feed gone wrong reaches them.
- A route ID that isn't 1 to 4 ASCII letters and digits isn't used: a train with
  one has `line` `null` (the board's `?`), and an alert drops the part that names it.
- A trip ID that isn't 1 to 64 printable ASCII characters (`!` to `~`, so no spaces)
  isn't used, and the train's `trip_id` is `null`. It isn't cut short either, since a
  shortened ID no longer names its trip.

As a second line of defense, every control character, bidi control and invisible
character left in any string is written as a `\u` escape: `\u001b` (escape), `\u009b`,
`\u202e`, `\u200b`. So the JSON is safe to print on a terminal: it can't retitle or
clear it, or reorder its text, and two strings that look the same but differ show the
difference.

Your favorites' names, stations and lines come from your config file. They're escaped
the same way, but not cleaned: a script that prints the decoded values prints
whatever the file holds.

## Watch mode: JSON Lines

With `--watch` (`-w`), `subway show` and `subway follow` print one object per
refresh, each on a line of its own ([JSON Lines](https://jsonlines.org/)). Nothing is
redrawn in place, even on a terminal, and there's no bell: `--bell` with `--json` is a
usage error (exit 2).

- A board refreshes every `--interval` seconds (30 by default, or the `interval`
  [setting](config.md#settings)) until you stop it.
- Ctrl-C, or SIGTERM or SIGHUP, ends watching with exit code 0, after the line being
  written: a reader never gets half a line.
- `subway follow --watch --json` also ends by itself, with exit code 0, after the line
  whose `status` is `"ended"`, `"lost"` or `"rerouted"`.
- A note goes to stderr once, but each line's `warnings.notes` has it.

Here a train is followed by its trip ID through three refreshes: running, missing
from the feed, then ended at its last stop:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/follow/ending/1:tests/fixtures/follow/ending/2:tests/fixtures/follow/ending/3 SUBWAY_NOW=1798003707,1798003977,1798004007 subway follow --trip 143450_L..N --watch --interval 10 --no-alerts --json -->
```text
$ subway follow --trip 143450_L..N --watch --interval 10 --no-alerts --json
{"schema":1,"updated":"2026-12-23T00:28:27-05:00","station":null,"trip":{"trip_id":"143450_L..N","line":"L","express":false,"direction":"N","headsign":"8 Av","rerouted_from":null,"position":"at_stop","passed":[{"stop_id":"L14N","name":"Morgan Av","left_at":null},{"stop_id":"L13N","name":"Montrose Av","left_at":null},{"stop_id":"L12N","name":"Grand St","left_at":null},{"stop_id":"L11N","name":"Graham Av","left_at":null},{"stop_id":"L10N","name":"Lorimer St","left_at":null},{"stop_id":"L08N","name":"Bedford Av","left_at":null},{"stop_id":"L06N","name":"1 Av","left_at":null},{"stop_id":"L05N","name":"3 Av","left_at":null},{"stop_id":"L03N","name":"14 St-Union Sq","left_at":null}],"stops":[{"stop_id":"L02N","name":"6 Av","time":"2026-12-23T00:30:31-05:00","minutes":2,"picked":false},{"stop_id":"L01N","name":"8 Av","time":"2026-12-23T00:33:01-05:00","minutes":4,"picked":false}],"assigned":true,"likely_ghost":false},"status":"running","missing_since":null,"successor_of":null,"next_at_station":null,"alerts":null,"warnings":{"stale_minutes":null,"failed_feeds":[],"notes":[]}}
{"schema":1,"updated":"2026-12-23T00:32:57-05:00","station":null,"trip":{"trip_id":"143450_L..N","line":"L","express":false,"direction":"N","headsign":"8 Av","rerouted_from":null,"position":"at_stop","passed":[{"stop_id":"L14N","name":"Morgan Av","left_at":null},{"stop_id":"L13N","name":"Montrose Av","left_at":null},{"stop_id":"L12N","name":"Grand St","left_at":null},{"stop_id":"L11N","name":"Graham Av","left_at":null},{"stop_id":"L10N","name":"Lorimer St","left_at":null},{"stop_id":"L08N","name":"Bedford Av","left_at":null},{"stop_id":"L06N","name":"1 Av","left_at":null},{"stop_id":"L05N","name":"3 Av","left_at":null},{"stop_id":"L03N","name":"14 St-Union Sq","left_at":null}],"stops":[{"stop_id":"L02N","name":"6 Av","time":"2026-12-23T00:30:31-05:00","minutes":0,"picked":false},{"stop_id":"L01N","name":"8 Av","time":"2026-12-23T00:33:01-05:00","minutes":0,"picked":false}],"assigned":true,"likely_ghost":false},"status":"missing","missing_since":"2026-12-23T00:28:27-05:00","successor_of":null,"next_at_station":null,"alerts":null,"warnings":{"stale_minutes":null,"failed_feeds":[],"notes":[]}}
{"schema":1,"updated":"2026-12-23T00:33:27-05:00","station":null,"trip":{"trip_id":"143450_L..N","line":"L","express":false,"direction":"N","headsign":"8 Av","rerouted_from":null,"position":"at_stop","passed":[{"stop_id":"L14N","name":"Morgan Av","left_at":null},{"stop_id":"L13N","name":"Montrose Av","left_at":null},{"stop_id":"L12N","name":"Grand St","left_at":null},{"stop_id":"L11N","name":"Graham Av","left_at":null},{"stop_id":"L10N","name":"Lorimer St","left_at":null},{"stop_id":"L08N","name":"Bedford Av","left_at":null},{"stop_id":"L06N","name":"1 Av","left_at":null},{"stop_id":"L05N","name":"3 Av","left_at":null},{"stop_id":"L03N","name":"14 St-Union Sq","left_at":null}],"stops":[{"stop_id":"L02N","name":"6 Av","time":"2026-12-23T00:30:31-05:00","minutes":0,"picked":false},{"stop_id":"L01N","name":"8 Av","time":"2026-12-23T00:33:01-05:00","minutes":0,"picked":false}],"assigned":true,"likely_ghost":false},"status":"ended","missing_since":"2026-12-23T00:28:27-05:00","successor_of":null,"next_at_station":null,"alerts":null,"warnings":{"stale_minutes":null,"failed_feeds":[],"notes":[]}}
```

See [Watch mode](watch.md) for how refreshing works.

## Warnings and notes

Each object ends with `warnings`, what's wrong with the output, or may be:

| Field | In | Meaning |
|---|---|---|
| `warnings.stale_minutes` | `show`, `follow` | How many whole minutes old the MTA's data is, when the text warns about it (over 2 minutes); otherwise `null` |
| `warnings.failed_feeds` | `show`, `follow` | The [feeds that couldn't be loaded](#failed-feeds) on this refresh; empty when all loaded |
| `warnings.notes` | all five | The notes written to stderr, as strings |

`subway alerts`, `subway search` and `subway fav list` have only `notes`: when what
they read can't be loaded, they fail instead.

A note is the text that follows `Note:` on stderr, without the `Note:` and on one
line however stderr wrapped it. Notes say, for example, that the config file was
skipped, that a favorite names a line that doesn't exist or is hidden by a command,
or that a [setting](config.md#settings) is left out. They're still written to stderr, so a
script can ignore stderr and read them here. Their wording is for people and may
change.

With this config file:

```toml
[favorites.home]
station = "L08"
lines = ["L", "ZZ"]
direction = "N"
```

<!-- example
config-file: above
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway home --window 4 --json
-->
```text
$ subway home --window 4 --json
Note: Favorite "home" names ZZ, which isn't a subway line; it's left out. Fix
the favorite in the config file (subway fav list shows where), or save it again
with subway fav add.
{"schema":1,"station":{"name":"Bedford Av","stop_ids":["L08"],"lines":["L"],"borough":"Brooklyn"},"updated":"2026-11-14T11:23:55-05:00","walk":null,"directions":[{"direction":"N","label":"Manhattan","service_change":false,"arrivals":[{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"065600_L..N","time":"2026-11-14T11:24:24-05:00","minutes":0,"catchable":true,"likely_ghost":false},{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"066200_L..N","time":"2026-11-14T11:27:40-05:00","minutes":3,"catchable":true,"likely_ghost":false}],"next":null}],"boards":[{"station":{"name":"Bedford Av","stop_ids":["L08"],"lines":["L"],"borough":"Brooklyn"},"walk":null,"directions":[{"direction":"N","label":"Manhattan","service_change":false,"arrivals":[{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"065600_L..N","time":"2026-11-14T11:24:24-05:00","minutes":0,"catchable":true,"likely_ghost":false},{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"066200_L..N","time":"2026-11-14T11:27:40-05:00","minutes":3,"catchable":true,"likely_ghost":false}],"next":null}]}],"alerts":[],"warnings":{"stale_minutes":null,"failed_feeds":[],"notes":["Favorite \"home\" names ZZ, which isn't a subway line; it's left out. Fix the favorite in the config file (subway fav list shows where), or save it again with subway fav add."]}}
```

The first three lines are the note on stderr; the JSON on stdout has it in
`warnings.notes`.

## Failed feeds

`subway show` and `subway follow` load the MTA's eight trip feeds and its service
alerts. One that fails doesn't stop them; it's listed in `warnings.failed_feeds` as an
object:

| Field | Type | Meaning |
|---|---|---|
| `feed` | string | Which feed: one of the names below |
| `lines` | array of strings | The lines a trip feed carries, as below; empty for `alerts` |
| `reason` | string | Why, in a few words, as the board says it |

The feeds' names, and the lines each one carries:

| `feed` | `lines` |
|---|---|
| `"gtfs"` | `["1", "2", "3", "4", "5", "6", "7", "S"]` |
| `"gtfs-ace"` | `["A", "C", "E"]` |
| `"gtfs-bdfm"` | `["B", "D", "F", "M"]` |
| `"gtfs-g"` | `["G"]` |
| `"gtfs-jz"` | `["J", "Z"]` |
| `"gtfs-nqrw"` | `["N", "Q", "R", "W"]` |
| `"gtfs-l"` | `["L"]` |
| `"gtfs-si"` | `["SIR"]` |
| `"alerts"` | `[]` |

`reason` is text for people, such as `"timed out"`, `"HTTP 503"`, `"no connection"`,
`"secure connection failed"` or `"bad data"`. The list isn't fixed and the words may
change in any release, so show it but don't match on it. To know whether a line's
trains are missing, check whether its feed is listed.

`subway follow --json` lists every feed that failed, not just the train's, the only one
its text names.

This board's data is 5 minutes old, and the alerts couldn't be loaded, so `alerts` is
`null`:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/ghosts SUBWAY_NOW=1797648752 subway bedford av -d up --window 5 --json -->
```text
$ subway bedford av -d up --window 5 --json
{"schema":1,"station":{"name":"Bedford Av","stop_ids":["L08"],"lines":["L"],"borough":"Brooklyn"},"updated":"2026-12-18T21:52:32-05:00","walk":null,"directions":[{"direction":"N","label":"Manhattan","service_change":false,"arrivals":[{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"128700_L..N","time":"2026-12-18T21:53:12-05:00","minutes":0,"catchable":true,"likely_ghost":false}],"next":null}],"boards":[{"station":{"name":"Bedford Av","stop_ids":["L08"],"lines":["L"],"borough":"Brooklyn"},"walk":null,"directions":[{"direction":"N","label":"Manhattan","service_change":false,"arrivals":[{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"128700_L..N","time":"2026-12-18T21:53:12-05:00","minutes":0,"catchable":true,"likely_ghost":false}],"next":null}]}],"alerts":null,"warnings":{"stale_minutes":5,"failed_feeds":[{"feed":"alerts","lines":[],"reason":"no connection"}],"notes":[]}}
```

If no trip feed loads, there's no board or trip: `subway` says why on stderr and exits
1. In watch mode, once a line has been printed, a refresh where none loads still
prints one, from the last data that did load, counted from the new `updated`. Every
feed is then in `failed_feeds`, and `stale_minutes` says how old the data is once
that's over 2 minutes.

## Errors and exit codes

`--json` doesn't change errors: the same message goes to stderr, with the same exit
code, and nothing goes to stdout. So a script can trust stdout whenever the exit code
is 0.

| Exit code | With `--json` |
|---|---|
| 0 | The JSON was printed. Also when watching ends with Ctrl-C, SIGTERM or SIGHUP, when `subway follow --watch` ends by itself, and when the reader closes the pipe early, as `head` does |
| 1 | Nothing printed. No station matches, `subway search` finds nothing, the trip can't be found, no trip feed loads, the alerts can't be loaded (`subway alerts`), or the config file can't be read (`subway fav list`); and the other failures in the [exit code table](reference/exit-codes.md) |
| 2 | Nothing printed. A usage error, such as an option out of range, `--bell` with `--json`, or a name that matches several stations |

A name that matches several stations is exit 2 even with `--json`, as without. Give
scripts stop IDs, which [`subway search`](json/search.md) lists: they always name one
station.

A config file that isn't valid TOML is not an error for `show`, `alerts` and `follow`:
they skip it, with a note, and the note is in the JSON.

## Options the JSON ignores

- `--trips` (`show`): the JSON always has each train's `trip_id`.
- `--all-stops` (`follow`): the JSON always has every stop.
- `--interval` without `--watch`, as without `--json`.

## Shared objects

### Station

A station, in `subway show`, `subway alerts`, `subway follow` and (with more fields)
`subway search`:

| Field | Type | Meaning |
|---|---|---|
| `name` | string | Its name, such as `"14 St-Union Sq"` |
| `stop_ids` | array of strings | Its platforms' stop IDs, such as `["R20", "L03", "635"]`. The first is the one the text output shows; any of them names the station in a command. |
| `lines` | array of strings | The lines that normally stop there, as riders name them, such as `["N", "Q", "R", "W", "L", "4", "5", "6"]` |
| `borough` | string | Its borough: `"Manhattan"`, `"Brooklyn"`, `"Queens"`, `"Bronx"` or `"Staten Island"` |

`subway fav list` has a different, smaller station object, since it doesn't look
stations up; see [its page](json/fav-list.md).

### Alert

A service alert, in the `alerts` of `subway show`, `subway alerts` and `subway
follow`:

| Field | Type | Meaning |
|---|---|---|
| `kind` | string | The MTA's kind of alert, such as `"Delays"` or `"Planned - Stops Skipped"` |
| `urgent` | boolean | Whether it's about something going wrong, such as delays or a suspension (⚠ on the board), rather than planned work or a notice (•). It may not have started yet: see `starts`. |
| `group` | string or null | How it relates to what it's listed for: `"here"`, `"line"` or `"elsewhere"`, as each command page explains. `null` in the lists that aren't grouped: the disruptions across the system that `subway alerts` lists without a station or lines, and the alerts coming up (`--upcoming`). |
| `routes` | array of strings | The lines it names, such as `["E", "F", "R"]` |
| `header` | string | Its one-line summary, with lines written as `[6]` |
| `starts` | string or null | When it starts, if it hasn't started yet but starts soon, as the text's dimmed `from 12:01 PM`. `null` whenever it's in effect, even if another of its periods starts soon, for which the text still says `from …`. In the alerts coming up (`--upcoming`), when it next starts, never `null`. |
| `when` | string or null | The MTA's own words for when it applies, such as `"Nov 14 - 15, Sat and Sun, days and evenings"`, or `null` if it gives none. The text shows them only for alerts that aren't urgent and don't start soon; the JSON has them whenever the MTA gives them. |
| `description` | string or null | Its details, as `subway alerts` shows them under it, with lines written as `[6]` and paragraphs separated by `\n`, or `null` if it has none |

The text shows at most four alerts under a board or a train; the JSON has all of them.
