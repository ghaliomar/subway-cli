# subway show --json

`subway show --json`, or `subway <station> --json`, prints the [board](../board.md) as
one object. With `--watch`, it prints one per refresh (see
[Watch mode: JSON Lines](../json.md#watch-mode-json-lines)).

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway bedford av -d up --window 4 --json -->
```text
$ subway bedford av -d up --window 4 --json
{"schema":1,"station":{"name":"Bedford Av","stop_ids":["L08"],"lines":["L"],"borough":"Brooklyn"},"updated":"2026-11-14T11:23:55-05:00","walk":null,"directions":[{"direction":"N","label":"Manhattan","service_change":false,"arrivals":[{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"065600_L..N","time":"2026-11-14T11:24:24-05:00","minutes":0,"catchable":true,"likely_ghost":false},{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"066200_L..N","time":"2026-11-14T11:27:40-05:00","minutes":3,"catchable":true,"likely_ghost":false}],"next":null}],"boards":[{"station":{"name":"Bedford Av","stop_ids":["L08"],"lines":["L"],"borough":"Brooklyn"},"walk":null,"directions":[{"direction":"N","label":"Manhattan","service_change":false,"arrivals":[{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"065600_L..N","time":"2026-11-14T11:24:24-05:00","minutes":0,"catchable":true,"likely_ghost":false},{"line":"L","express":false,"headsign":"8 Av","stop_id":"L08N","trip_id":"066200_L..N","time":"2026-11-14T11:27:40-05:00","minutes":3,"catchable":true,"likely_ghost":false}],"next":null}]}],"alerts":[],"warnings":{"stale_minutes":null,"failed_feeds":[],"notes":[]}}
```

<details>
<summary>The same, indented with <code>jq .</code></summary>

<!-- example
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway bedford av -d up --window 4 --json
filter: jq .
prompt: none
-->
```json
{
  "schema": 1,
  "station": {
    "name": "Bedford Av",
    "stop_ids": [
      "L08"
    ],
    "lines": [
      "L"
    ],
    "borough": "Brooklyn"
  },
  "updated": "2026-11-14T11:23:55-05:00",
  "walk": null,
  "directions": [
    {
      "direction": "N",
      "label": "Manhattan",
      "service_change": false,
      "arrivals": [
        {
          "line": "L",
          "express": false,
          "headsign": "8 Av",
          "stop_id": "L08N",
          "trip_id": "065600_L..N",
          "time": "2026-11-14T11:24:24-05:00",
          "minutes": 0,
          "catchable": true,
          "likely_ghost": false
        },
        {
          "line": "L",
          "express": false,
          "headsign": "8 Av",
          "stop_id": "L08N",
          "trip_id": "066200_L..N",
          "time": "2026-11-14T11:27:40-05:00",
          "minutes": 3,
          "catchable": true,
          "likely_ghost": false
        }
      ],
      "next": null
    }
  ],
  "boards": [
    {
      "station": {
        "name": "Bedford Av",
        "stop_ids": [
          "L08"
        ],
        "lines": [
          "L"
        ],
        "borough": "Brooklyn"
      },
      "walk": null,
      "directions": [
        {
          "direction": "N",
          "label": "Manhattan",
          "service_change": false,
          "arrivals": [
            {
              "line": "L",
              "express": false,
              "headsign": "8 Av",
              "stop_id": "L08N",
              "trip_id": "065600_L..N",
              "time": "2026-11-14T11:24:24-05:00",
              "minutes": 0,
              "catchable": true,
              "likely_ghost": false
            },
            {
              "line": "L",
              "express": false,
              "headsign": "8 Av",
              "stop_id": "L08N",
              "trip_id": "066200_L..N",
              "time": "2026-11-14T11:27:40-05:00",
              "minutes": 3,
              "catchable": true,
              "likely_ghost": false
            }
          ],
          "next": null
        }
      ]
    }
  ],
  "alerts": [],
  "warnings": {
    "stale_minutes": null,
    "failed_feeds": [],
    "notes": []
  }
}
```

</details>

## The board

| Field | Type | Meaning |
|---|---|---|
| `schema` | integer | `1` (see [the schema](../json.md#the-schema-and-what-changes-it)) |
| `station` | [station](../json.md#station) | The station, or for a favorite of several stations, the first |
| `updated` | string (time) | The time the board is for, which the minutes count from |
| `walk` | integer or null | The walking time to the station's platform, in minutes, from `1` to `60`, which the board's header says (`6 min walk`) and which trains are `catchable` by: the one given with `--walk`, or else the one saved with the favorite, the default favorite included. For a favorite of several stations, the first station's. `null` without one, or with `--walk 0` or a saved `walk = 0`, which dim nothing. |
| `directions` | array of [directions](#directions) | The directions the board shows, or for a favorite of several stations, the first board's |
| `boards` | array of [boards](#boards) | Each station's board, in order: one for a station, one for each of a favorite's stations |
| `alerts` | array of [alerts](../json.md#alert), or null | The service alerts for the station and the lines on the board, or for all of a favorite's stations, each once (see [below](#alerts)). `null` with `--no-alerts` or the setting `alerts = false`, or when the alerts couldn't be loaded, which `failed_feeds` then says. |
| `warnings` | object | What's wrong, or may be |
| `warnings.stale_minutes` | integer or null | How many whole minutes old the MTA's data is, when that's over 2 minutes and the board warns about it (`Data is 5 min old; times may be off`); otherwise `null` |
| `warnings.failed_feeds` | array of [failed feeds](../json.md#failed-feeds) | The feeds that couldn't be loaded on this refresh, the alerts included; empty when all loaded |
| `warnings.notes` | array of strings | The [notes](../json.md#warnings-and-notes) written to stderr: that the config file was skipped, that its favorites can't be read because `favorites` isn't a table, that a favorite is hidden by a command or a stop ID, names a line that doesn't exist, has a `direction` that can't be read or has a `walk` out of range, or that a setting is left out |

`station`, `walk` and `directions` are the first board's. They're kept from before a
favorite could have several stations; read `boards` to handle every case.

## Boards

Each object in `boards` is one station's board:

| Field | Type | Meaning |
|---|---|---|
| `station` | [station](../json.md#station) | The station |
| `walk` | integer or null | The walking time in effect at this station, as for the board's `walk`: `--walk`, or else the favorite's for this station. Each of a favorite's stations has its own; `null` for one without, or with `0`. |
| `directions` | array of [directions](#directions) | The directions this board shows |

## Directions

`directions` lists the directions a board shows, north before south: both, or the
one `-d` or the favorite asks for. At a terminal, the onward side, where no train
goes, is left out. When the board shows no direction but names the next train
(`No trains in the next 1 min · next in 3 min`), as for a line that only stops at the
station when rerouted, it's that train's direction, with `arrivals` empty and the
train in `next`. `directions` is empty when the board names no train at all: when
none of the lines asked for (with `-l` or by the favorite) stop at the station and none
of their trains is due there, or with `-d` towards a terminal's onward side.

| Field | Type | Meaning |
|---|---|---|
| `direction` | string | `"N"` or `"S"`: the railroad direction, as with `-d` (↑ and ↓ on the board) |
| `label` | string | What the platform signs say for that direction, as the board's heading, each platform's words once, joined by ` · `: `"Uptown & Queens · 8 Av · Uptown & The Bronx"`. Where the signs say nothing but trains still go that way, `"Northbound"` or `"Southbound"`. |
| `service_change` | boolean | `true` when an alert at the station changes service that way now, such as trains skipping it, which the board marks with ⚠ after the heading; otherwise `false`. A direction listed only for its `next` train has no heading on the board, so no ⚠, but still says so here. |
| `arrivals` | array of [trains](#trains) | The trains due within the window (`--window`), soonest first, as the board lists them; may be empty |
| `next` | [train](#trains) or null | When `arrivals` is empty, the first train after the window, if the MTA's data has one in the next three hours: the one the board names in `next in 52 min`. Otherwise `null`. |

Here the window is 1 minute and the N, which doesn't normally stop at 23 St, is due
in 2 minutes and some seconds. The board rounds up and says `next in 3 min`; the
JSON's `minutes` rounds down and says `2`:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway R19 -l N --window 1 --no-alerts --json -->
```text
$ subway R19 -l N --window 1 --no-alerts --json
{"schema":1,"station":{"name":"23 St","stop_ids":["R19"],"lines":["R","W"],"borough":"Manhattan"},"updated":"2026-11-14T11:23:55-05:00","walk":null,"directions":[{"direction":"N","label":"Uptown & Queens","service_change":false,"arrivals":[],"next":{"line":"N","express":false,"headsign":"Astoria-Ditmars Blvd","stop_id":"R19N","trip_id":"062900_N..N34R","time":"2026-11-14T11:26:19-05:00","minutes":2,"catchable":true,"likely_ghost":false}}],"boards":[{"station":{"name":"23 St","stop_ids":["R19"],"lines":["R","W"],"borough":"Manhattan"},"walk":null,"directions":[{"direction":"N","label":"Uptown & Queens","service_change":false,"arrivals":[],"next":{"line":"N","express":false,"headsign":"Astoria-Ditmars Blvd","stop_id":"R19N","trip_id":"062900_N..N34R","time":"2026-11-14T11:26:19-05:00","minutes":2,"catchable":true,"likely_ghost":false}}]}],"alerts":null,"warnings":{"stale_minutes":null,"failed_feeds":[],"notes":[]}}
```

## Trains

A train, in `arrivals` or `next`:

| Field | Type | Meaning |
|---|---|---|
| `line` | string or null | The line, as riders name it (`"6"`, `"S"`, `"SIR"`), or `null` if the MTA's route ID isn't 1 to 4 ASCII letters and digits (`?` on the board) |
| `express` | boolean | Whether it runs as its line's express (◆ on the board), such as the 6 express |
| `headsign` | string or null | Where it's going, such as `"8 Av"`, or `null` if neither the MTA's schedule nor the train's last stop says (`?` on the board) |
| `stop_id` | string | The platform and direction it arrives at, such as `"L08N"` |
| `trip_id` | string or null | The MTA's ID for its trip, which normally stays the same from one refresh to the next, such as `"063100_6..S01R"`, as `--trips` shows it and [`subway follow --trip`](../follow/picking.md#by-trip-id) takes it. `null` if the data has none, or one that isn't 1 to 64 printable ASCII characters (`!` to `~`), which `subway` doesn't trust. |
| `time` | string (time) | When it's predicted to arrive |
| `minutes` | integer | Whole minutes until then, rounded down as on the board's rows: `0` is the board's `now`. The board's `next in 52 min` rounds up instead, so for `next` it can say a minute more. |
| `catchable` | boolean | Whether you can walk to it in time: `true` when `minutes` is at least the board's walking time, `false` for the trains the board dims for it. For `next` too, which the board doesn't mark, as its `next in 52 min` is dimmed anyway; there `minutes`, and so `catchable`, is rounded down. Always `true` without a walking time, or with `--walk 0`, even for a train due `now`. |
| `likely_ghost` | boolean | `true` when the train hasn't left its first stop on time, so it may not come, which the board marks with `?` (`9?`, `next in 52 min?`): it's still at its first stop 5 minutes after it was due to leave with no train assigned to it, or 10 minutes after in any case, counting by the time of the MTA's data. Otherwise `false`. For `next` too. It says nothing about `catchable`: a likely ghost can be either. See [Trains that may not come](../board/reading.md#trains-that-may-not-come) for more. |

Use `catchable` rather than colors: without colors (`NO_COLOR`, a file, a pipe) the
text board doesn't dim anything, and the JSON never has colors.

## Alerts

`alerts` has every alert for the station and the lines on the board, or for all of a
favorite's stations, each once: all of them, where the board shows four at most. They
come at the station first (`group` `"here"`), then along whole lines (`"line"`), then
elsewhere on the lines (`"elsewhere"`), urgent ones first in each group. As on the
board, they include alerts that haven't started yet but start soon (see
[`starts`](../json.md#alert)).

## A favorite of several stations

For a favorite of several stations, `boards` has one board for each, each with its
own `walk` and `directions`; the top-level `station`, `walk` and `directions` are the
first's. This favorite was saved with `subway fav add commute 86 st lex -d down
--walk 4` and `subway fav add commute union sq -l 4,5,6 --append`. The two trains due
at 86 St in under 4 minutes aren't `catchable`:

<!-- example
setup: subway fav add commute 86 st lex -d down --walk 4
setup: subway fav add commute union sq -l 4,5,6 --append
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway commute --window 5 --no-alerts --json
-->
```text
$ subway commute --window 5 --no-alerts --json
{"schema":1,"station":{"name":"86 St","stop_ids":["626"],"lines":["4","5","6"],"borough":"Manhattan"},"updated":"2026-11-14T11:23:55-05:00","walk":4,"directions":[{"direction":"S","label":"Downtown & Brooklyn","service_change":false,"arrivals":[{"line":"6","express":false,"headsign":"Brooklyn Bridge-City Hall","stop_id":"626S","trip_id":"064850_6..S01X035","time":"2026-11-14T11:24:50-05:00","minutes":0,"catchable":false,"likely_ghost":false},{"line":"4","express":false,"headsign":"Crown Hts-Utica Av","stop_id":"626S","trip_id":"065550_4..S06R","time":"2026-11-14T11:27:24-05:00","minutes":3,"catchable":false,"likely_ghost":false}],"next":null}],"boards":[{"station":{"name":"86 St","stop_ids":["626"],"lines":["4","5","6"],"borough":"Manhattan"},"walk":4,"directions":[{"direction":"S","label":"Downtown & Brooklyn","service_change":false,"arrivals":[{"line":"6","express":false,"headsign":"Brooklyn Bridge-City Hall","stop_id":"626S","trip_id":"064850_6..S01X035","time":"2026-11-14T11:24:50-05:00","minutes":0,"catchable":false,"likely_ghost":false},{"line":"4","express":false,"headsign":"Crown Hts-Utica Av","stop_id":"626S","trip_id":"065550_4..S06R","time":"2026-11-14T11:27:24-05:00","minutes":3,"catchable":false,"likely_ghost":false}],"next":null}]},{"station":{"name":"14 St-Union Sq","stop_ids":["R20","L03","635"],"lines":["N","Q","R","W","L","4","5","6"],"borough":"Manhattan"},"walk":null,"directions":[{"direction":"N","label":"Uptown & The Bronx","service_change":false,"arrivals":[{"line":"4","express":false,"headsign":"Woodlawn","stop_id":"635N","trip_id":"066000_4..N06R","time":"2026-11-14T11:24:04-05:00","minutes":0,"catchable":true,"likely_ghost":false},{"line":"6","express":false,"headsign":"Pelham Bay Park","stop_id":"635N","trip_id":"067750_6..N01R","time":"2026-11-14T11:24:12-05:00","minutes":0,"catchable":true,"likely_ghost":false}],"next":null},{"direction":"S","label":"Downtown & Brooklyn","service_change":false,"arrivals":[{"line":"4","express":false,"headsign":"Crown Hts-Utica Av","stop_id":"635S","trip_id":"063950_4..S06R","time":"2026-11-14T11:24:15-05:00","minutes":0,"catchable":true,"likely_ghost":false},{"line":"6","express":false,"headsign":"Brooklyn Bridge-City Hall","stop_id":"635S","trip_id":"063250_6..S01X035","time":"2026-11-14T11:25:06-05:00","minutes":1,"catchable":true,"likely_ghost":false}],"next":null}]}],"alerts":null,"warnings":{"stale_minutes":null,"failed_feeds":[],"notes":[]}}
```

## When no feed loads

If no trip feed loads, there's no board: `subway` says why on stderr and exits 1,
with nothing on stdout. In watch mode, once a board has been printed, a refresh where
none loads still prints one, with the trains from the last data that did, counted
from the new `updated`. Every feed is then in `failed_feeds`, and `stale_minutes`
says how old the data is once that's over 2 minutes. See
[Failed feeds](../json.md#failed-feeds) for an example with old data and alerts that
failed.
