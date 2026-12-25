# subway search --json

`subway search --json` prints the stations that match, with their stop IDs and
accessibility, as one object. Scripts can use it to turn a name into a stop ID, which
always names one station.

<!-- example
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway search 86 st lex --json
shows: stdout
-->
```text
$ subway search 86 st lex --json
{"schema":1,"stations":[{"name":"86 St","stop_ids":["626"],"lines":["4","5","6"],"borough":"Manhattan","accessibility":{"access":"north_only","platforms":[{"stop_id":"626","lines":["4","5","6"],"access":"north_only","northbound":true,"southbound":false,"notes":"Uptown local only"}]}},{"name":"86 St","stop_ids":["N10"],"lines":["N"],"borough":"Brooklyn","accessibility":{"access":"no","platforms":[{"stop_id":"N10","lines":["N"],"access":"no","northbound":false,"southbound":false,"notes":null}]}},{"name":"86 St","stop_ids":["A20"],"lines":["C","B"],"borough":"Manhattan","accessibility":{"access":"no","platforms":[{"stop_id":"A20","lines":["C","B"],"access":"no","northbound":false,"southbound":false,"notes":null}]}}],"warnings":{"notes":["accessibility shows how each station was built. subway can't see elevator or escalator outages yet, so an elevator may be out of service. Check https://www.mta.info/elevator-escalator-status before you travel."]}}
```

<details>
<summary>The same, indented with <code>jq .</code></summary>

<!-- example
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway search 86 st lex --json
filter: jq .
prompt: none
shows: stdout
-->
```json
{
  "schema": 1,
  "stations": [
    {
      "name": "86 St",
      "stop_ids": [
        "626"
      ],
      "lines": [
        "4",
        "5",
        "6"
      ],
      "borough": "Manhattan",
      "accessibility": {
        "access": "north_only",
        "platforms": [
          {
            "stop_id": "626",
            "lines": [
              "4",
              "5",
              "6"
            ],
            "access": "north_only",
            "northbound": true,
            "southbound": false,
            "notes": "Uptown local only"
          }
        ]
      }
    },
    {
      "name": "86 St",
      "stop_ids": [
        "N10"
      ],
      "lines": [
        "N"
      ],
      "borough": "Brooklyn",
      "accessibility": {
        "access": "no",
        "platforms": [
          {
            "stop_id": "N10",
            "lines": [
              "N"
            ],
            "access": "no",
            "northbound": false,
            "southbound": false,
            "notes": null
          }
        ]
      }
    },
    {
      "name": "86 St",
      "stop_ids": [
        "A20"
      ],
      "lines": [
        "C",
        "B"
      ],
      "borough": "Manhattan",
      "accessibility": {
        "access": "no",
        "platforms": [
          {
            "stop_id": "A20",
            "lines": [
              "C",
              "B"
            ],
            "access": "no",
            "northbound": false,
            "southbound": false,
            "notes": null
          }
        ]
      }
    }
  ],
  "warnings": {
    "notes": [
      "accessibility shows how each station was built. subway can't see elevator or escalator outages yet, so an elevator may be out of service. Check https://www.mta.info/elevator-escalator-status before you travel."
    ]
  }
}
```

</details>

The note about elevator outages also goes to stderr, as without `--json`.

## The results

| Field | Type | Meaning |
|---|---|---|
| `schema` | integer | `1` (see [the schema](../json.md#the-schema-and-what-changes-it)) |
| `stations` | array of objects | The stations that match, best first, as the table lists them: up to 10, and with `--accessible`, only those with at least one platform that's accessible, one way or partly (`access` other than `"no"` or `null`). Never empty: when nothing matches, `subway` says so on stderr and exits 1, with nothing on stdout. |
| `stations[].name`, `.stop_ids`, `.lines`, `.borough` | | The [station](../json.md#station)'s fields |
| `stations[].accessibility` | object | How accessible the station is, from the MTA's station data |
| `stations[].accessibility.access` | string or null | The whole station's accessibility, as the table's Access column says it: `"accessible"`, `"north_only"` (the table's `↑ only`), `"south_only"` (`↓ only`), `"partial"` or `"no"`. `"partial"` too when its platforms differ, which the table spells out line by line. `null` if the MTA's data doesn't say for some platform (the table's `unknown`). |
| `stations[].accessibility.platforms` | array of objects | Each platform, in the order of `stop_ids` |
| `stations[].accessibility.platforms[].stop_id` | string | The platform's stop ID |
| `stations[].accessibility.platforms[].lines` | array of strings | The lines that normally stop there, such as `["4", "5", "6"]` |
| `stations[].accessibility.platforms[].access` | string or null | The platform's accessibility, with the same values as for the station: `"partial"` here means partly accessible in a way the MTA's data doesn't spell out. `null` if the MTA's data doesn't say. |
| `stations[].accessibility.platforms[].northbound` | boolean or null | Whether it's accessible for trains going railroad north (the board's ↑), as the MTA's data says; `null` if it doesn't |
| `stations[].accessibility.platforms[].southbound` | boolean or null | The same for trains going railroad south (↓) |
| `stations[].accessibility.platforms[].notes` | string or null | The MTA's note on which way a platform accessible one way only is accessible, such as `"Uptown local only"`, or `null` if there's none |
| `warnings` | object | What's wrong, or may be |
| `warnings.notes` | array of strings | The [notes](../json.md#warnings-and-notes) written to stderr: always the one that accessibility shows how each station was built, not which elevators are out of service |

`access` goes by the MTA's overall value for the platform; `northbound` and
`southbound` only say which way a platform accessible one way only is.

Accessibility is how each station was built: `subway` can't see elevator or escalator
outages, so an elevator may be out of service. Check the
[MTA's elevator and escalator status](https://www.mta.info/elevator-escalator-status)
before you travel. [The board chapter](../board.md) says more about accessibility.
