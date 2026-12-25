# subway alerts --json

`subway alerts --json` prints the [service alerts](../alerts/the-alerts-command.md) that `subway alerts`
lists, in full and in the same order, as one object.

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway alerts -l E --json -->
```text
$ subway alerts -l E --json
{"schema":1,"station":null,"stations":null,"lines":["E"],"direction":null,"updated":"2026-11-14T11:23:55-05:00","days":null,"alerts":[{"kind":"Delays","urgent":true,"group":"line","routes":["E","F","R"],"header":"Downtown [E][F][R] trains are running with delays while we conduct track maintenance in Queens.","starts":null,"when":null,"description":null},{"kind":"Station Notice","urgent":false,"group":"elsewhere","routes":["E","F"],"header":"Enter 5 Av/53 St [E][F] Station at 5 Av only Madison Av entrance will be exit only","starts":null,"when":"Through 2026","description":"What's happening?\nWe're replacing escalators"}],"warnings":{"notes":[]}}
```

<details>
<summary>The same, indented with <code>jq .</code></summary>

<!-- example
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway alerts -l E --json
filter: jq .
prompt: none
-->
```json
{
  "schema": 1,
  "station": null,
  "stations": null,
  "lines": [
    "E"
  ],
  "direction": null,
  "updated": "2026-11-14T11:23:55-05:00",
  "days": null,
  "alerts": [
    {
      "kind": "Delays",
      "urgent": true,
      "group": "line",
      "routes": [
        "E",
        "F",
        "R"
      ],
      "header": "Downtown [E][F][R] trains are running with delays while we conduct track maintenance in Queens.",
      "starts": null,
      "when": null,
      "description": null
    },
    {
      "kind": "Station Notice",
      "urgent": false,
      "group": "elsewhere",
      "routes": [
        "E",
        "F"
      ],
      "header": "Enter 5 Av/53 St [E][F] Station at 5 Av only Madison Av entrance will be exit only",
      "starts": null,
      "when": "Through 2026",
      "description": "What's happening?\nWe're replacing escalators"
    }
  ],
  "warnings": {
    "notes": []
  }
}
```

</details>

## The list

| Field | Type | Meaning |
|---|---|---|
| `schema` | integer | `1` (see [the schema](../json.md#the-schema-and-what-changes-it)) |
| `station` | [station](../json.md#station) or null | For a station or favorite, the station, or for a favorite of several stations, the first; otherwise `null` |
| `stations` | array of [stations](../json.md#station), or null | For a station or favorite, its stations, in order: one for a station, each of a favorite's. `null` otherwise. |
| `lines` | array of strings, or null | The lines the alerts are for, as alerts name them (`"F"` for both `F` and `FX`): those given with `-l` or saved with the favorite, or else all of the station's; for a favorite of several stations, those of all of them. `null` for the whole system. |
| `direction` | string or null | `"N"` or `"S"`: the one direction the alerts are for, given with `-d` or saved with the favorite, if every station has it. `null` for both, for stations of a favorite with different directions, and for the whole system. |
| `updated` | string (time) | The time the list is for: it has the alerts in effect then, and those that start soon after. With `--upcoming`, those that start after it and within `days` days, but aren't in effect then. |
| `days` | integer or null | With `--upcoming`, how many days ahead the list looks, from `1` to `30` (`--days`, `7` by default); `null` without it |
| `alerts` | array of [alerts](../json.md#alert) | The alerts, all of them in full, in the order `subway alerts` lists them (see [below](#which-alerts-in-what-order)). Empty when there are none (`No current alerts.`). |
| `warnings` | object | What's wrong, or may be |
| `warnings.notes` | array of strings | The [notes](../json.md#warnings-and-notes) written to stderr: that the config file was skipped, that its favorites can't be read because `favorites` isn't a table, or that a favorite is hidden by a command or a stop ID, names a line that doesn't exist or has a `direction` that can't be read |

There's no `stale_minutes` or `failed_feeds`: `subway alerts` reads only the alerts
feed, and if it can't be loaded, `subway alerts` says why on stderr and exits 1, with
`--json` too.

`subway alerts` reads the config file only when it's given a station or a favorite,
so only then can it have notes about it.

## What the list is for

Which of `station`, `stations` and `lines` are set says what the list is for:

| You ran | `station`, `stations` | `lines` | `group` of each alert |
|---|---|---|---|
| `subway alerts <station or favorite>` | set | set | `"here"`, `"line"` or `"elsewhere"` |
| `subway alerts -l <lines>` | `null` | set | `"line"` or `"elsewhere"` |
| `subway alerts` | `null` | `null` | `null` |
| any of them with `--upcoming` | as above | as above | `null` |

## Which alerts, in what order

- **For a station or favorite:** the alerts at the station (`group` `"here"`), then
  along whole lines (`"line"`), then elsewhere on its lines (`"elsewhere"`).
- **For lines alone:** the alerts along the whole lines (`"line"`), then planned work
  and station changes elsewhere on them (`"elsewhere"`).
- **For the whole system:** the delays and other disruptions in effect across the
  system now, with `group` `null`.

Urgent ones come first in each group.

For a station:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway alerts 5 av 53 --json -->
```text
$ subway alerts 5 av 53 --json
{"schema":1,"station":{"name":"5 Av/53 St","stop_ids":["F12"],"lines":["E","F"],"borough":"Manhattan"},"stations":[{"name":"5 Av/53 St","stop_ids":["F12"],"lines":["E","F"],"borough":"Manhattan"}],"lines":["E","F"],"direction":null,"updated":"2026-11-14T11:23:55-05:00","days":null,"alerts":[{"kind":"Station Notice","urgent":false,"group":"here","routes":["E","F"],"header":"Enter 5 Av/53 St [E][F] Station at 5 Av only Madison Av entrance will be exit only","starts":null,"when":"Through 2026","description":"What's happening?\nWe're replacing escalators"},{"kind":"Delays","urgent":true,"group":"line","routes":["E","F","R"],"header":"Downtown [E][F][R] trains are running with delays while we conduct track maintenance in Queens.","starts":null,"when":null,"description":null},{"kind":"Delays","urgent":true,"group":"line","routes":["F"],"header":"Uptown [F] trains are running with delays while we conduct track maintenance in Brooklyn.","starts":null,"when":null,"description":null},{"kind":"Planned - Stops Skipped","urgent":false,"group":"elsewhere","routes":["F"],"header":"In Brooklyn, Coney Island-bound [F] runs express from Smith-9 Sts to Kings Hwy","starts":null,"when":"Nov 13 - 16, Fri 9:45 PM to Mon 5:00 AM","description":"All trains at 18 Av and Kings Hwy board from the Manhattan-bound platform.\nTrains stop at 7 Av, Church Av and 18 Av.\nFor 4 Av-9 St, 15 St-Prospect Park and Fort Hamilton Pkwy, take the [F] to 7 Av or Church Av and transfer to a Manhattan-bound [F] or Court Square-bound [G].\nFor service from these stations, take the [F] or [G] to 7 Av or Smith-9 Sts and transfer to a Coney Island-bound [F].\nFor service to Ditmas Av, Avenue I, Bay Pkwy, Avenue N and Avenue P, take the [F] to 18 Av or Kings Hwy and transfer to a Manhattan-bound [F].\nFor service from these stations, take the [F] to 18 Av or Church Av and transfer to a Coney Island-bound [F].\nWhat's happening?\nWe're making communications improvements"}],"warnings":{"notes":[]}}
```

For the whole system:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway alerts --json -->
```text
$ subway alerts --json
{"schema":1,"station":null,"stations":null,"lines":null,"direction":null,"updated":"2026-11-14T11:23:55-05:00","days":null,"alerts":[{"kind":"Delays","urgent":true,"group":null,"routes":["E","F","R"],"header":"Downtown [E][F][R] trains are running with delays while we conduct track maintenance in Queens.","starts":null,"when":null,"description":null},{"kind":"Delays","urgent":true,"group":null,"routes":["F"],"header":"Uptown [F] trains are running with delays while we conduct track maintenance in Brooklyn.","starts":null,"when":null,"description":null},{"kind":"Delays","urgent":true,"group":null,"routes":["7"],"header":"[7] trains are running with delays in both directions after we moved a train that had its brakes activated at Court Sq.","starts":null,"when":null,"description":null},{"kind":"Information Outage","urgent":true,"group":null,"routes":["1"],"header":"Downtown [1] trains are stopping at 116 St-Columbia University, Cathedral Pkwy-110 St, and 103 St, but real-time arrival information may be unavailable","starts":null,"when":"Nov 14 - 16, Sat 12:01 AM to Mon 5:00 AM","description":"What's happening?\nTechnical issue"}],"warnings":{"notes":[]}}
```

## Alerts coming up

With `--upcoming`, the object is the same, but for the alerts coming up: `days` says
how many days ahead the list looks, and `alerts` has the alerts the text lists, in the
same order, by when they next start, each with `starts` set to that and `group`
`null`:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway alerts -l 2 -d up --upcoming --json -->
```text
$ subway alerts -l 2 -d up --upcoming --json
{"schema":1,"station":null,"stations":null,"lines":["2"],"direction":"N","updated":"2026-11-14T11:23:55-05:00","days":7,"alerts":[{"kind":"Reduced Service","urgent":false,"group":null,"routes":["2"],"header":"[2] runs approximately every 15 minutes","starts":"2026-11-15T07:45:00-05:00","when":"Nov 15, Sunday, 7:45 AM to 10:00 AM","description":"[2] operates on a modified schedule because trains are running on a single track at 3 Av-149 St.\nWhat's happening?\nTrack maintenance"}],"warnings":{"notes":[]}}
```

`lines` and `direction` are `null` for the alerts coming up across the whole system
(`subway alerts --upcoming --json`), as for the disruptions.
