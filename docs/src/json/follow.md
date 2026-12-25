# subway follow --json

`subway follow --json` prints [one train's trip](../follow.md) as one object: where the
train is, the stops behind and ahead of it, and what became of it. With `--watch`, it
prints one per refresh and ends by itself when the trip does (see
[Watch mode: JSON Lines](../json.md#watch-mode-json-lines)).

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow union sq -l L -d up --json -->
```text
$ subway follow union sq -l L -d up --json
{"schema":1,"updated":"2026-11-14T11:23:55-05:00","station":{"name":"14 St-Union Sq","stop_ids":["R20","L03","635"],"lines":["N","Q","R","W","L","4","5","6"],"borough":"Manhattan"},"trip":{"trip_id":"065150_L..N","line":"L","express":false,"direction":"N","headsign":"8 Av","rerouted_from":null,"position":"on_the_way","passed":[{"stop_id":"L08N","name":"Bedford Av","left_at":null},{"stop_id":"L06N","name":"1 Av","left_at":null}],"stops":[{"stop_id":"L05N","name":"3 Av","time":"2026-11-14T11:24:33-05:00","minutes":0,"picked":false},{"stop_id":"L03N","name":"14 St-Union Sq","time":"2026-11-14T11:26:33-05:00","minutes":2,"picked":true},{"stop_id":"L02N","name":"6 Av","time":"2026-11-14T11:28:03-05:00","minutes":4,"picked":false},{"stop_id":"L01N","name":"8 Av","time":"2026-11-14T11:30:33-05:00","minutes":6,"picked":false}],"assigned":true,"likely_ghost":false},"status":"running","missing_since":null,"successor_of":null,"next_at_station":{"trip_id":"065600_L..N","time":"2026-11-14T11:30:54-05:00","minutes":6,"likely_ghost":false,"assigned":true},"alerts":[],"warnings":{"stale_minutes":null,"failed_feeds":[],"notes":[]}}
```

<details>
<summary>The same, indented with <code>jq .</code></summary>

<!-- example
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow union sq -l L -d up --json
filter: jq .
prompt: none
-->
```json
{
  "schema": 1,
  "updated": "2026-11-14T11:23:55-05:00",
  "station": {
    "name": "14 St-Union Sq",
    "stop_ids": [
      "R20",
      "L03",
      "635"
    ],
    "lines": [
      "N",
      "Q",
      "R",
      "W",
      "L",
      "4",
      "5",
      "6"
    ],
    "borough": "Manhattan"
  },
  "trip": {
    "trip_id": "065150_L..N",
    "line": "L",
    "express": false,
    "direction": "N",
    "headsign": "8 Av",
    "rerouted_from": null,
    "position": "on_the_way",
    "passed": [
      {
        "stop_id": "L08N",
        "name": "Bedford Av",
        "left_at": null
      },
      {
        "stop_id": "L06N",
        "name": "1 Av",
        "left_at": null
      }
    ],
    "stops": [
      {
        "stop_id": "L05N",
        "name": "3 Av",
        "time": "2026-11-14T11:24:33-05:00",
        "minutes": 0,
        "picked": false
      },
      {
        "stop_id": "L03N",
        "name": "14 St-Union Sq",
        "time": "2026-11-14T11:26:33-05:00",
        "minutes": 2,
        "picked": true
      },
      {
        "stop_id": "L02N",
        "name": "6 Av",
        "time": "2026-11-14T11:28:03-05:00",
        "minutes": 4,
        "picked": false
      },
      {
        "stop_id": "L01N",
        "name": "8 Av",
        "time": "2026-11-14T11:30:33-05:00",
        "minutes": 6,
        "picked": false
      }
    ],
    "assigned": true,
    "likely_ghost": false
  },
  "status": "running",
  "missing_since": null,
  "successor_of": null,
  "next_at_station": {
    "trip_id": "065600_L..N",
    "time": "2026-11-14T11:30:54-05:00",
    "minutes": 6,
    "likely_ghost": false,
    "assigned": true
  },
  "alerts": [],
  "warnings": {
    "stale_minutes": null,
    "failed_feeds": [],
    "notes": []
  }
}
```

</details>

## The trip

| Field | Type | Meaning |
|---|---|---|
| `schema` | integer | `1` (see [the schema](../json.md#the-schema-and-what-changes-it)) |
| `updated` | string (time) | The time the trip is for, which the minutes count from |
| `station` | [station](../json.md#station) or null | The station the train was picked at, or given before `--trip`, as in `subway follow union sq --trip 065600_L..N`; `null` for a trip given with `--trip` alone |
| `trip` | object | The trip: [its fields below](#trip) |
| `status` | string | What became of the trip, as of `updated`: [its values below](#status) |
| `missing_since` | string (time) or null | When the trip was last in the MTA's data, unless `status` is `"running"` or `"rerouted"`; then `null` |
| `successor_of` | object or null | With `--watch`, when the trip followed was found under another ID than before: [its fields below](#successor_of). Otherwise `null`. |
| `next_at_station` | object or null | The next train due at `station` on the same line, going the same way, as the text says when it is: [its fields below](#next_at_station). `null` with `--trip` alone, which has no station, when the MTA's data lists none, or when the line's feed couldn't be loaded. |
| `alerts` | array of [alerts](../json.md#alert), or null | The service alerts for the train's line and direction (see [below](#alerts)). `null` with `--no-alerts` or the setting `alerts = false`, or when the alerts couldn't be loaded, which `failed_feeds` then says. |
| `warnings` | object | What's wrong, or may be |
| `warnings.stale_minutes` | integer or null | How many whole minutes old the MTA's data is in the feed the train is in, when that's over 2 minutes and the text warns about it; otherwise `null` |
| `warnings.failed_feeds` | array of [failed feeds](../json.md#failed-feeds) | Every feed that couldn't be loaded on this refresh, the alerts included, not just the one the train is in, as in the text; empty when all loaded |
| `warnings.notes` | array of strings | The [notes](../json.md#warnings-and-notes) written to stderr, as for [`subway show --json`](show.md): about the config file, its settings, a favorite hidden by a command or a stop ID, or the favorite followed |

## `trip`

| Field | Type | Meaning |
|---|---|---|
| `trip.trip_id` | string | The MTA's ID for the trip, as `--trip` takes it. Never `null`: a train without a usable trip ID can't be followed. |
| `trip.line` | string or null | The line, as riders name it, or `null` if the MTA's route ID isn't 1 to 4 ASCII letters and digits (`?` in the text) |
| `trip.express` | boolean | Whether it runs as its line's express |
| `trip.direction` | string or null | `"N"` or `"S"`, the railroad direction, as with `-d`; `null` if its stops don't say |
| `trip.headsign` | string or null | Where it's going, or `null` if nothing says (`?` in the text). For a train the MTA has sent somewhere else, where it goes now. |
| `trip.rerouted_from` | string or null | Where the trip normally goes, such as `"Far Rockaway-Mott Av"`, if the MTA has sent its train somewhere else, as the text warns (`⚠ Goes to … this time, not …`); otherwise `null` |
| `trip.position` | string or null | Where the train is, as the MTA reports it: `"at_stop"`, stopped at the first of `stops`; `"on_the_way"` to it; or `"not_started"`, if that's the trip's first stop and the train has yet to leave it. `null` when the MTA's data doesn't say, so nothing is claimed either way. A trip that no train is assigned to is only ever `"not_started"`, or `null` if its schedule had left the first stop when the trip was found: any position the data gives for it is the schedule's, not a train's. For a trip that isn't `"running"`, as last reported. |
| `trip.passed` | array of objects | The stops the train has left, as far as they're known, in the order it left them; may be empty. The MTA's data drops a stop once the train leaves it, so they're the ones `--watch` saw go, and those worked out, when the train was first found, from the trains behind it on the same line. Empty while no train is assigned to the trip. |
| `trip.passed[].stop_id` | string | The stop's ID with its direction, such as `"L08N"` |
| `trip.passed[].name` | string | The stop's name |
| `trip.passed[].left_at` | string (time) or null | When it left, by the MTA's data, to within a refresh, if `--watch` saw it go; `null` if not: if it was worked out from the trains behind, if the train hadn't been seen for more than 90 seconds (as after a laptop sleeps, when the feeds can't be reached, or with a longer `--interval`), or if more than two stops went at once |
| `trip.stops` | array of objects | The stops still ahead of it, the one it's at included, in the order it reaches them, as the MTA's data lists them. Always every stop: the text's `--all-stops` makes no difference here. One without a predicted time isn't there, as 8 Av on the L at night: `headsign` still says it. While no train is assigned to the trip, `--watch` keeps the stops the data drops from the top once their time has passed, with the times they had, as no train has made them. |
| `trip.stops[].stop_id` | string | The stop's ID with its direction, such as `"L08N"` |
| `trip.stops[].name` | string | The stop's name. Points on the track that the MTA's data lists beside the stations, where trains don't stop for riders, are left out. |
| `trip.stops[].time` | string (time) | When the train is predicted there, as the MTA's data has it, but for the last stop of a Staten Island Railway train that the data puts a whole run away, such as 42 minutes, however close it is: that's worked out from the stop before |
| `trip.stops[].minutes` | integer | Whole minutes until then, rounded down and never below `0`. They're from the MTA's times as they are: `0` for every stop whose time has passed, and sometimes fewer than at a stop before it. For a train that's late for the first thing it does next, the text counts the stops after that from now instead, so it can show more (`3+`), and it leaves out minutes that can't be right. |
| `trip.stops[].picked` | boolean | `true` for a stop at `station`, the text's `your stop`; otherwise `false`, and always `false` with `--trip` alone. The train being there is `position`'s to say. |
| `trip.assigned` | boolean or null | Whether a train is assigned to the trip, as the MTA's data says: `false` gets the text's warning that none is yet. `null` when nothing in the trip's feed says which trips have one. |
| `trip.likely_ghost` | boolean | `true` when the train hasn't left its first stop on time, so it may not come, as for a board's [`likely_ghost`](show.md#trains); otherwise `false` |

## `status`

| Value | Meaning |
|---|---|
| `"running"` | The trip is in the MTA's data. |
| `"rerouted"` | The trip is in the MTA's data, but sent where it won't stop at `station` any more. |
| `"missing"` | Not in the data for now, so `trip` is as last seen. |
| `"ended"` | Gone, and last seen with one or two stops to go, with its last stop due no more than 2 minutes after that, or since, within 5 minutes. |
| `"lost"` | Gone over 5 minutes without a train found to continue it. |

Only `--watch` finds a trip anything but `"running"`. It ends after `"ended"`,
`"lost"` or `"rerouted"`, with exit code 0.
[How watching ends](../follow/watching.md#how-watching-ends) says more about each.

## `successor_of`

The MTA sometimes renames a trip mid-run, or gives the train a new trip. With
`--watch`, `subway` follows the train under its new ID, and from then on
`successor_of` says what it was:

| Field | Type | Meaning |
|---|---|---|
| `successor_of.trip_id` | string | The ID the trip had before |
| `successor_of.matched_by` | string | How it was found: `"base_id"`, the same trip renamed, such as `023950_6..S01R` becoming `023950_6..S`; or `"continuity"`, a train continuing it, at its next stop when it was due there |

## `next_at_station`

The next train due at `station` after this one, on the same line and going the same
way, as the text names it (`Next L at your stop in 7 min`, and the command to follow
it), so that a script can follow it instead:

| Field | Type | Meaning |
|---|---|---|
| `next_at_station.trip_id` | string | Its trip ID, as `--trip` takes it |
| `next_at_station.time` | string (time) | When it's due at the station, as the MTA's data has it |
| `next_at_station.minutes` | integer | Whole minutes until then, rounded down and never below `0`, as for `trip.stops`. The text counts a train that's late from now, so it can say more. |
| `next_at_station.likely_ghost` | boolean | As for a board's [`likely_ghost`](show.md#trains) |
| `next_at_station.assigned` | boolean or null | As for `trip.assigned`: `false` is what the text's `?` says too, for a trip that no train is assigned to yet |

It's worked out again at each refresh with `--watch`, which never follows it by
itself.

## Alerts

`alerts` has the service alerts for the train's line and direction, all of them where
the text shows four at most. `group` is:

- `"here"` for an alert at a stop ahead of the train, or a service change under way
  at a stop it passes by;
- `"line"` for one along the whole line;
- `"elsewhere"` for any other, such as one about stops behind it.

They come in that order, urgent ones first in each group.

## More examples

A train picked by its trip ID at a station: `station` is set, its stop there is
`picked`, and `next_at_station` names the train after it.

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway follow union sq --trip 065600_L..N --json -->
```text
$ subway follow union sq --trip 065600_L..N --json
{"schema":1,"updated":"2026-11-14T11:23:55-05:00","station":{"name":"14 St-Union Sq","stop_ids":["R20","L03","635"],"lines":["N","Q","R","W","L","4","5","6"],"borough":"Manhattan"},"trip":{"trip_id":"065600_L..N","line":"L","express":false,"direction":"N","headsign":"8 Av","rerouted_from":null,"position":"on_the_way","passed":[{"stop_id":"L11N","name":"Graham Av","left_at":null},{"stop_id":"L10N","name":"Lorimer St","left_at":null}],"stops":[{"stop_id":"L08N","name":"Bedford Av","time":"2026-11-14T11:24:24-05:00","minutes":0,"picked":false},{"stop_id":"L06N","name":"1 Av","time":"2026-11-14T11:27:54-05:00","minutes":3,"picked":false},{"stop_id":"L05N","name":"3 Av","time":"2026-11-14T11:28:54-05:00","minutes":4,"picked":false},{"stop_id":"L03N","name":"14 St-Union Sq","time":"2026-11-14T11:30:54-05:00","minutes":6,"picked":true},{"stop_id":"L02N","name":"6 Av","time":"2026-11-14T11:32:24-05:00","minutes":8,"picked":false},{"stop_id":"L01N","name":"8 Av","time":"2026-11-14T11:34:54-05:00","minutes":10,"picked":false}],"assigned":true,"likely_ghost":false},"status":"running","missing_since":null,"successor_of":null,"next_at_station":{"trip_id":"066200_L..N","time":"2026-11-14T11:34:10-05:00","minutes":10,"likely_ghost":false,"assigned":true},"alerts":[],"warnings":{"stale_minutes":null,"failed_feeds":[],"notes":[]}}
```

An A the MTA has sent to Lefferts Blvd instead of Far Rockaway, with no train assigned
to it yet, still at its first stop:

<!-- example: SUBWAY_FIXTURES=tests/fixtures/follow/elsewhere/2 SUBWAY_NOW=1798027869 subway follow w 4 st -l A -d down --no-alerts --json -->
```text
$ subway follow w 4 st -l A -d down --no-alerts --json
{"schema":1,"updated":"2026-12-23T07:11:09-05:00","station":{"name":"W 4 St-Wash Sq","stop_ids":["A32","D20"],"lines":["A","C","E","B","D","F","M"],"borough":"Manhattan"},"trip":{"trip_id":"043250_A..S58R","line":"A","express":false,"direction":"S","headsign":"Ozone Park-Lefferts Blvd","rerouted_from":"Far Rockaway-Mott Av","position":"not_started","passed":[],"stops":[{"stop_id":"A02S","name":"Inwood-207 St","time":"2026-12-23T07:12:30-05:00","minutes":1,"picked":false},{"stop_id":"A03S","name":"Dyckman St","time":"2026-12-23T07:14:30-05:00","minutes":3,"picked":false},{"stop_id":"A05S","name":"190 St","time":"2026-12-23T07:17:00-05:00","minutes":5,"picked":false},{"stop_id":"A06S","name":"181 St","time":"2026-12-23T07:19:00-05:00","minutes":7,"picked":false},{"stop_id":"A07S","name":"175 St","time":"2026-12-23T07:20:00-05:00","minutes":8,"picked":false},{"stop_id":"A09S","name":"168 St","time":"2026-12-23T07:22:00-05:00","minutes":10,"picked":false},{"stop_id":"A12S","name":"145 St","time":"2026-12-23T07:25:30-05:00","minutes":14,"picked":false},{"stop_id":"A15S","name":"125 St","time":"2026-12-23T07:29:00-05:00","minutes":17,"picked":false},{"stop_id":"A24S","name":"59 St-Columbus Circle","time":"2026-12-23T07:37:00-05:00","minutes":25,"picked":false},{"stop_id":"A27S","name":"42 St-Port Authority Bus Terminal","time":"2026-12-23T07:39:45-05:00","minutes":28,"picked":false},{"stop_id":"A28S","name":"34 St-Penn Station","time":"2026-12-23T07:41:00-05:00","minutes":29,"picked":false},{"stop_id":"A31S","name":"14 St","time":"2026-12-23T07:44:00-05:00","minutes":32,"picked":false},{"stop_id":"A32S","name":"W 4 St-Wash Sq","time":"2026-12-23T07:46:00-05:00","minutes":34,"picked":true},{"stop_id":"A34S","name":"Canal St","time":"2026-12-23T07:48:30-05:00","minutes":37,"picked":false},{"stop_id":"A36S","name":"Chambers St","time":"2026-12-23T07:50:30-05:00","minutes":39,"picked":false},{"stop_id":"A38S","name":"Fulton St","time":"2026-12-23T07:52:00-05:00","minutes":40,"picked":false},{"stop_id":"A40S","name":"High St","time":"2026-12-23T07:55:00-05:00","minutes":43,"picked":false},{"stop_id":"A41S","name":"Jay St-MetroTech","time":"2026-12-23T07:57:30-05:00","minutes":46,"picked":false},{"stop_id":"A42S","name":"Hoyt-Schermerhorn Sts","time":"2026-12-23T07:59:00-05:00","minutes":47,"picked":false},{"stop_id":"A46S","name":"Nostrand Av","time":"2026-12-23T08:03:30-05:00","minutes":52,"picked":false},{"stop_id":"A48S","name":"Utica Av","time":"2026-12-23T08:06:00-05:00","minutes":54,"picked":false},{"stop_id":"A51S","name":"Broadway Junction","time":"2026-12-23T08:09:30-05:00","minutes":58,"picked":false},{"stop_id":"A55S","name":"Euclid Av","time":"2026-12-23T08:14:30-05:00","minutes":63,"picked":false},{"stop_id":"A57S","name":"Grant Av","time":"2026-12-23T08:16:30-05:00","minutes":65,"picked":false},{"stop_id":"A59S","name":"80 St","time":"2026-12-23T08:18:00-05:00","minutes":66,"picked":false},{"stop_id":"A60S","name":"88 St","time":"2026-12-23T08:20:00-05:00","minutes":68,"picked":false},{"stop_id":"A61S","name":"Rockaway Blvd","time":"2026-12-23T08:21:30-05:00","minutes":70,"picked":false},{"stop_id":"A63S","name":"104 St","time":"2026-12-23T08:23:15-05:00","minutes":72,"picked":false},{"stop_id":"A64S","name":"111 St","time":"2026-12-23T08:24:45-05:00","minutes":73,"picked":false},{"stop_id":"A65S","name":"Ozone Park-Lefferts Blvd","time":"2026-12-23T08:26:15-05:00","minutes":75,"picked":false}],"assigned":false,"likely_ghost":false},"status":"running","missing_since":null,"successor_of":null,"next_at_station":null,"alerts":null,"warnings":{"stale_minutes":null,"failed_feeds":[],"notes":[]}}
```

With `--watch`, a 6 renamed between two refreshes: the second line has the new ID and
`successor_of`. The watching goes on until it's stopped; `head` stops it here, after
two lines, with exit code 0.

<!-- example
run: SUBWAY_FIXTURES=tests/fixtures/follow/1:tests/fixtures/follow/2 SUBWAY_NOW=1797672514,1797672544 subway follow 86 st lex -l 6 -d down --watch --interval 10 --no-alerts --json
views: 2
prompt: $ subway follow 86 st lex -l 6 -d down --watch --interval 10 --no-alerts --json | head -n 2
-->
```text
$ subway follow 86 st lex -l 6 -d down --watch --interval 10 --no-alerts --json | head -n 2
{"schema":1,"updated":"2026-12-19T04:28:34-05:00","station":{"name":"86 St","stop_ids":["626"],"lines":["4","5","6"],"borough":"Manhattan"},"trip":{"trip_id":"023950_6..S01R","line":"6","express":false,"direction":"S","headsign":"Brooklyn Bridge-City Hall","rerouted_from":null,"position":"on_the_way","passed":[{"stop_id":"608S","name":"Parkchester","left_at":null},{"stop_id":"609S","name":"St Lawrence Av","left_at":null},{"stop_id":"610S","name":"Morrison Av-Soundview","left_at":null},{"stop_id":"611S","name":"Elder Av","left_at":null},{"stop_id":"612S","name":"Whitlock Av","left_at":null},{"stop_id":"613S","name":"Hunts Point Av","left_at":null},{"stop_id":"614S","name":"Longwood Av","left_at":null},{"stop_id":"615S","name":"E 149 St","left_at":null},{"stop_id":"616S","name":"E 143 St-St Mary's St","left_at":null},{"stop_id":"617S","name":"Cypress Av","left_at":null},{"stop_id":"618S","name":"Brook Av","left_at":null},{"stop_id":"619S","name":"3 Av-138 St","left_at":null}],"stops":[{"stop_id":"621S","name":"125 St","time":"2026-12-19T04:30:15-05:00","minutes":1,"picked":false},{"stop_id":"622S","name":"116 St","time":"2026-12-19T04:31:45-05:00","minutes":3,"picked":false},{"stop_id":"623S","name":"110 St","time":"2026-12-19T04:33:15-05:00","minutes":4,"picked":false},{"stop_id":"624S","name":"103 St","time":"2026-12-19T04:34:15-05:00","minutes":5,"picked":false},{"stop_id":"625S","name":"96 St","time":"2026-12-19T04:35:45-05:00","minutes":7,"picked":false},{"stop_id":"626S","name":"86 St","time":"2026-12-19T04:37:45-05:00","minutes":9,"picked":true},{"stop_id":"627S","name":"77 St","time":"2026-12-19T04:39:15-05:00","minutes":10,"picked":false},{"stop_id":"628S","name":"68 St-Hunter College","time":"2026-12-19T04:41:15-05:00","minutes":12,"picked":false},{"stop_id":"629S","name":"59 St","time":"2026-12-19T04:42:45-05:00","minutes":14,"picked":false},{"stop_id":"630S","name":"51 St","time":"2026-12-19T04:44:15-05:00","minutes":15,"picked":false},{"stop_id":"631S","name":"Grand Central-42 St","time":"2026-12-19T04:46:15-05:00","minutes":17,"picked":false},{"stop_id":"632S","name":"33 St","time":"2026-12-19T04:48:15-05:00","minutes":19,"picked":false},{"stop_id":"633S","name":"28 St","time":"2026-12-19T04:49:15-05:00","minutes":20,"picked":false},{"stop_id":"634S","name":"23 St-Baruch College","time":"2026-12-19T04:50:15-05:00","minutes":21,"picked":false},{"stop_id":"635S","name":"14 St-Union Sq","time":"2026-12-19T04:51:45-05:00","minutes":23,"picked":false},{"stop_id":"636S","name":"Astor Pl","time":"2026-12-19T04:53:15-05:00","minutes":24,"picked":false},{"stop_id":"637S","name":"Bleecker St","time":"2026-12-19T04:54:45-05:00","minutes":26,"picked":false},{"stop_id":"638S","name":"Spring St","time":"2026-12-19T04:55:45-05:00","minutes":27,"picked":false},{"stop_id":"639S","name":"Canal St","time":"2026-12-19T04:57:15-05:00","minutes":28,"picked":false},{"stop_id":"640S","name":"Brooklyn Bridge-City Hall","time":"2026-12-19T04:59:15-05:00","minutes":30,"picked":false}],"assigned":true,"likely_ghost":false},"status":"running","missing_since":null,"successor_of":null,"next_at_station":{"trip_id":"025950_6..S01R","time":"2026-12-19T04:56:00-05:00","minutes":27,"likely_ghost":false,"assigned":true},"alerts":null,"warnings":{"stale_minutes":null,"failed_feeds":[],"notes":[]}}
{"schema":1,"updated":"2026-12-19T04:29:04-05:00","station":{"name":"86 St","stop_ids":["626"],"lines":["4","5","6"],"borough":"Manhattan"},"trip":{"trip_id":"023950_6..S","line":"6","express":false,"direction":"S","headsign":"Brooklyn Bridge-City Hall","rerouted_from":null,"position":"on_the_way","passed":[{"stop_id":"608S","name":"Parkchester","left_at":null},{"stop_id":"609S","name":"St Lawrence Av","left_at":null},{"stop_id":"610S","name":"Morrison Av-Soundview","left_at":null},{"stop_id":"611S","name":"Elder Av","left_at":null},{"stop_id":"612S","name":"Whitlock Av","left_at":null},{"stop_id":"613S","name":"Hunts Point Av","left_at":null},{"stop_id":"614S","name":"Longwood Av","left_at":null},{"stop_id":"615S","name":"E 149 St","left_at":null},{"stop_id":"616S","name":"E 143 St-St Mary's St","left_at":null},{"stop_id":"617S","name":"Cypress Av","left_at":null},{"stop_id":"618S","name":"Brook Av","left_at":null},{"stop_id":"619S","name":"3 Av-138 St","left_at":null}],"stops":[{"stop_id":"621S","name":"125 St","time":"2026-12-19T04:29:40-05:00","minutes":0,"picked":false},{"stop_id":"622S","name":"116 St","time":"2026-12-19T04:31:10-05:00","minutes":2,"picked":false},{"stop_id":"623S","name":"110 St","time":"2026-12-19T04:32:40-05:00","minutes":3,"picked":false},{"stop_id":"624S","name":"103 St","time":"2026-12-19T04:33:40-05:00","minutes":4,"picked":false},{"stop_id":"625S","name":"96 St","time":"2026-12-19T04:35:10-05:00","minutes":6,"picked":false},{"stop_id":"626S","name":"86 St","time":"2026-12-19T04:37:10-05:00","minutes":8,"picked":true},{"stop_id":"627S","name":"77 St","time":"2026-12-19T04:38:40-05:00","minutes":9,"picked":false},{"stop_id":"628S","name":"68 St-Hunter College","time":"2026-12-19T04:40:40-05:00","minutes":11,"picked":false},{"stop_id":"629S","name":"59 St","time":"2026-12-19T04:42:10-05:00","minutes":13,"picked":false},{"stop_id":"630S","name":"51 St","time":"2026-12-19T04:43:40-05:00","minutes":14,"picked":false},{"stop_id":"631S","name":"Grand Central-42 St","time":"2026-12-19T04:45:40-05:00","minutes":16,"picked":false},{"stop_id":"632S","name":"33 St","time":"2026-12-19T04:47:40-05:00","minutes":18,"picked":false},{"stop_id":"633S","name":"28 St","time":"2026-12-19T04:48:40-05:00","minutes":19,"picked":false},{"stop_id":"634S","name":"23 St-Baruch College","time":"2026-12-19T04:49:40-05:00","minutes":20,"picked":false},{"stop_id":"635S","name":"14 St-Union Sq","time":"2026-12-19T04:51:10-05:00","minutes":22,"picked":false},{"stop_id":"636S","name":"Astor Pl","time":"2026-12-19T04:52:40-05:00","minutes":23,"picked":false},{"stop_id":"637S","name":"Bleecker St","time":"2026-12-19T04:54:10-05:00","minutes":25,"picked":false},{"stop_id":"638S","name":"Spring St","time":"2026-12-19T04:55:10-05:00","minutes":26,"picked":false},{"stop_id":"639S","name":"Canal St","time":"2026-12-19T04:56:40-05:00","minutes":27,"picked":false},{"stop_id":"640S","name":"Brooklyn Bridge-City Hall","time":"2026-12-19T04:58:40-05:00","minutes":29,"picked":false}],"assigned":true,"likely_ghost":false},"status":"running","missing_since":null,"successor_of":{"trip_id":"023950_6..S01R","matched_by":"base_id"},"next_at_station":{"trip_id":"025950_6..S01R","time":"2026-12-19T04:56:06-05:00","minutes":27,"likely_ghost":false,"assigned":true},"alerts":null,"warnings":{"stale_minutes":null,"failed_feeds":[],"notes":[]}}
```

With `--watch`, an F to Kings Hwy that the MTA cuts short at 2 Av between the first two
refreshes. `rerouted_from` says so at once, and `left_at` gives the time the train was
seen to leave 47-50 Sts-Rockefeller Ctr. Once it has been cut short for over
2 minutes, it no longer counts as due at Jay St-MetroTech: `status` is `"rerouted"`,
and watching ends.

<!-- example: SUBWAY_FIXTURES=tests/fixtures/follow/rerouted/1:tests/fixtures/follow/rerouted/2:tests/fixtures/follow/rerouted/3:tests/fixtures/follow/rerouted/4 SUBWAY_NOW=1798029906,1798029940,1798030057,1798030085 subway follow jay st -l F -d down --watch --interval 10 --no-alerts --json -->
```text
$ subway follow jay st -l F -d down --watch --interval 10 --no-alerts --json
{"schema":1,"updated":"2026-12-23T07:45:06-05:00","station":{"name":"Jay St-MetroTech","stop_ids":["R29","A41"],"lines":["R","A","C","F"],"borough":"Brooklyn"},"trip":{"trip_id":"042100_F..S55R","line":"F","express":false,"direction":"S","headsign":"Kings Hwy","rerouted_from":null,"position":"on_the_way","passed":[{"stop_id":"F12S","name":"5 Av/53 St","left_at":null}],"stops":[{"stop_id":"D15S","name":"47-50 Sts-Rockefeller Ctr","time":"2026-12-23T07:46:04-05:00","minutes":0,"picked":false},{"stop_id":"D16S","name":"42 St-Bryant Pk","time":"2026-12-23T07:47:34-05:00","minutes":2,"picked":false},{"stop_id":"D17S","name":"34 St-Herald Sq","time":"2026-12-23T07:49:04-05:00","minutes":3,"picked":false},{"stop_id":"D18S","name":"23 St","time":"2026-12-23T07:51:04-05:00","minutes":5,"picked":false},{"stop_id":"D19S","name":"14 St","time":"2026-12-23T07:52:34-05:00","minutes":7,"picked":false},{"stop_id":"D20S","name":"W 4 St-Wash Sq","time":"2026-12-23T07:54:34-05:00","minutes":9,"picked":false},{"stop_id":"D21S","name":"Broadway-Lafayette St","time":"2026-12-23T07:57:04-05:00","minutes":11,"picked":false},{"stop_id":"F14S","name":"2 Av","time":"2026-12-23T07:58:34-05:00","minutes":13,"picked":false},{"stop_id":"F15S","name":"Delancey St-Essex St","time":"2026-12-23T08:00:04-05:00","minutes":14,"picked":false},{"stop_id":"F16S","name":"East Broadway","time":"2026-12-23T08:01:34-05:00","minutes":16,"picked":false},{"stop_id":"F18S","name":"York St","time":"2026-12-23T08:04:04-05:00","minutes":18,"picked":false},{"stop_id":"A41S","name":"Jay St-MetroTech","time":"2026-12-23T08:06:19-05:00","minutes":21,"picked":true},{"stop_id":"F20S","name":"Bergen St","time":"2026-12-23T08:09:34-05:00","minutes":24,"picked":false},{"stop_id":"F21S","name":"Carroll St","time":"2026-12-23T08:11:04-05:00","minutes":25,"picked":false},{"stop_id":"F22S","name":"Smith-9 Sts","time":"2026-12-23T08:13:04-05:00","minutes":27,"picked":false},{"stop_id":"F23S","name":"4 Av-9 St","time":"2026-12-23T08:15:04-05:00","minutes":29,"picked":false},{"stop_id":"F24S","name":"7 Av","time":"2026-12-23T08:17:04-05:00","minutes":31,"picked":false},{"stop_id":"F25S","name":"15 St-Prospect Park","time":"2026-12-23T08:19:04-05:00","minutes":33,"picked":false},{"stop_id":"F26S","name":"Fort Hamilton Pkwy","time":"2026-12-23T08:21:34-05:00","minutes":36,"picked":false},{"stop_id":"F27S","name":"Church Av","time":"2026-12-23T08:23:34-05:00","minutes":38,"picked":false},{"stop_id":"F29S","name":"Ditmas Av","time":"2026-12-23T08:25:34-05:00","minutes":40,"picked":false},{"stop_id":"F30S","name":"18 Av","time":"2026-12-23T08:28:04-05:00","minutes":42,"picked":false},{"stop_id":"F31S","name":"Avenue I","time":"2026-12-23T08:29:34-05:00","minutes":44,"picked":false},{"stop_id":"F32S","name":"Bay Pkwy","time":"2026-12-23T08:31:04-05:00","minutes":45,"picked":false},{"stop_id":"F33S","name":"Avenue N","time":"2026-12-23T08:32:34-05:00","minutes":47,"picked":false},{"stop_id":"F34S","name":"Avenue P","time":"2026-12-23T08:34:04-05:00","minutes":48,"picked":false},{"stop_id":"F35S","name":"Kings Hwy","time":"2026-12-23T08:35:34-05:00","minutes":50,"picked":false}],"assigned":true,"likely_ghost":false},"status":"running","missing_since":null,"successor_of":null,"next_at_station":null,"alerts":null,"warnings":{"stale_minutes":null,"failed_feeds":[],"notes":[]}}
{"schema":1,"updated":"2026-12-23T07:45:40-05:00","station":{"name":"Jay St-MetroTech","stop_ids":["R29","A41"],"lines":["R","A","C","F"],"borough":"Brooklyn"},"trip":{"trip_id":"042100_F..S55R","line":"F","express":false,"direction":"S","headsign":"2 Av","rerouted_from":"Kings Hwy","position":"at_stop","passed":[{"stop_id":"F12S","name":"5 Av/53 St","left_at":null},{"stop_id":"D15S","name":"47-50 Sts-Rockefeller Ctr","left_at":"2026-12-23T07:45:40-05:00"}],"stops":[{"stop_id":"D16S","name":"42 St-Bryant Pk","time":"2026-12-23T07:46:40-05:00","minutes":1,"picked":false},{"stop_id":"D17S","name":"34 St-Herald Sq","time":"2026-12-23T07:47:06-05:00","minutes":1,"picked":false},{"stop_id":"D18S","name":"23 St","time":"2026-12-23T07:49:06-05:00","minutes":3,"picked":false},{"stop_id":"D19S","name":"14 St","time":"2026-12-23T07:50:36-05:00","minutes":4,"picked":false},{"stop_id":"D20S","name":"W 4 St-Wash Sq","time":"2026-12-23T07:52:36-05:00","minutes":6,"picked":false},{"stop_id":"D21S","name":"Broadway-Lafayette St","time":"2026-12-23T07:55:06-05:00","minutes":9,"picked":false},{"stop_id":"F14S","name":"2 Av","time":"2026-12-23T07:56:36-05:00","minutes":10,"picked":false}],"assigned":true,"likely_ghost":false},"status":"running","missing_since":null,"successor_of":null,"next_at_station":null,"alerts":null,"warnings":{"stale_minutes":null,"failed_feeds":[],"notes":[]}}
{"schema":1,"updated":"2026-12-23T07:47:37-05:00","station":{"name":"Jay St-MetroTech","stop_ids":["R29","A41"],"lines":["R","A","C","F"],"borough":"Brooklyn"},"trip":{"trip_id":"042100_F..S55R","line":"F","express":false,"direction":"S","headsign":"2 Av","rerouted_from":"Kings Hwy","position":"at_stop","passed":[{"stop_id":"F12S","name":"5 Av/53 St","left_at":null},{"stop_id":"D15S","name":"47-50 Sts-Rockefeller Ctr","left_at":"2026-12-23T07:45:40-05:00"},{"stop_id":"D16S","name":"42 St-Bryant Pk","left_at":null}],"stops":[{"stop_id":"D17S","name":"34 St-Herald Sq","time":"2026-12-23T07:48:36-05:00","minutes":0,"picked":false},{"stop_id":"D18S","name":"23 St","time":"2026-12-23T07:48:39-05:00","minutes":1,"picked":false},{"stop_id":"D19S","name":"14 St","time":"2026-12-23T07:50:09-05:00","minutes":2,"picked":false},{"stop_id":"D20S","name":"W 4 St-Wash Sq","time":"2026-12-23T07:52:09-05:00","minutes":4,"picked":false},{"stop_id":"D21S","name":"Broadway-Lafayette St","time":"2026-12-23T07:54:39-05:00","minutes":7,"picked":false},{"stop_id":"F14S","name":"2 Av","time":"2026-12-23T07:56:09-05:00","minutes":8,"picked":false}],"assigned":true,"likely_ghost":false},"status":"running","missing_since":null,"successor_of":null,"next_at_station":null,"alerts":null,"warnings":{"stale_minutes":null,"failed_feeds":[],"notes":[]}}
{"schema":1,"updated":"2026-12-23T07:48:05-05:00","station":{"name":"Jay St-MetroTech","stop_ids":["R29","A41"],"lines":["R","A","C","F"],"borough":"Brooklyn"},"trip":{"trip_id":"042100_F..S55R","line":"F","express":false,"direction":"S","headsign":"2 Av","rerouted_from":"Kings Hwy","position":"at_stop","passed":[{"stop_id":"F12S","name":"5 Av/53 St","left_at":null},{"stop_id":"D15S","name":"47-50 Sts-Rockefeller Ctr","left_at":"2026-12-23T07:45:40-05:00"},{"stop_id":"D16S","name":"42 St-Bryant Pk","left_at":null}],"stops":[{"stop_id":"D17S","name":"34 St-Herald Sq","time":"2026-12-23T07:49:06-05:00","minutes":1,"picked":false},{"stop_id":"D18S","name":"23 St","time":"2026-12-23T07:49:07-05:00","minutes":1,"picked":false},{"stop_id":"D19S","name":"14 St","time":"2026-12-23T07:50:34-05:00","minutes":2,"picked":false},{"stop_id":"D20S","name":"W 4 St-Wash Sq","time":"2026-12-23T07:52:34-05:00","minutes":4,"picked":false},{"stop_id":"D21S","name":"Broadway-Lafayette St","time":"2026-12-23T07:55:04-05:00","minutes":6,"picked":false},{"stop_id":"F14S","name":"2 Av","time":"2026-12-23T07:56:34-05:00","minutes":8,"picked":false}],"assigned":true,"likely_ghost":false},"status":"rerouted","missing_since":null,"successor_of":null,"next_at_station":null,"alerts":null,"warnings":{"stale_minutes":null,"failed_feeds":[],"notes":[]}}
```

[JSON output](../json.md#watch-mode-json-lines) has a trip that goes missing and then
ends.
