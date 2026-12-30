# subway fav list --json

`subway fav list --json` prints your [favorites](../favorites.md) as one object, with
where the config file is.

These favorites were saved with `subway fav add home bedford av -d up --walk 6`,
`subway fav add work union sq -l 4,5,6`, `subway fav add commute 86 st lex -d down
--walk 4`, `subway fav add commute union sq -l 4,5,6 --append` and
`subway fav default home`:

<!-- example
setup: subway fav add home bedford av -d up --walk 6
setup: subway fav add work union sq -l 4,5,6
setup: subway fav add commute 86 st lex -d down --walk 4
setup: subway fav add commute union sq -l 4,5,6 --append
setup: subway fav default home
run: subway fav list --json
path: /home/me/.config/subway/config.toml
-->
```text
$ subway fav list --json
{"schema":1,"config_file":"/home/me/.config/subway/config.toml","favorites":[{"name":"commute","station":{"name":"86 St","stop_id":"626","walk":4},"lines":[],"unknown_lines":[],"direction":"S","default":false,"stations":[{"station":{"name":"86 St","stop_id":"626","walk":4},"lines":[],"unknown_lines":[],"direction":"S"},{"station":{"name":"14 St-Union Sq","stop_id":"R20","walk":null},"lines":["4","5","6"],"unknown_lines":[],"direction":null}]},{"name":"home","station":{"name":"Bedford Av","stop_id":"L08","walk":6},"lines":[],"unknown_lines":[],"direction":"N","default":true,"stations":[{"station":{"name":"Bedford Av","stop_id":"L08","walk":6},"lines":[],"unknown_lines":[],"direction":"N"}]},{"name":"work","station":{"name":"14 St-Union Sq","stop_id":"R20","walk":null},"lines":["4","5","6"],"unknown_lines":[],"direction":null,"default":false,"stations":[{"station":{"name":"14 St-Union Sq","stop_id":"R20","walk":null},"lines":["4","5","6"],"unknown_lines":[],"direction":null}]}],"warnings":{"notes":[]}}
```

<details>
<summary>The same, indented with <code>jq .</code></summary>

<!-- example
setup: subway fav add home bedford av -d up --walk 6
setup: subway fav add work union sq -l 4,5,6
setup: subway fav add commute 86 st lex -d down --walk 4
setup: subway fav add commute union sq -l 4,5,6 --append
setup: subway fav default home
run: subway fav list --json
path: /home/me/.config/subway/config.toml
filter: jq .
prompt: none
-->
```json
{
  "schema": 1,
  "config_file": "/home/me/.config/subway/config.toml",
  "favorites": [
    {
      "name": "commute",
      "station": {
        "name": "86 St",
        "stop_id": "626",
        "walk": 4
      },
      "lines": [],
      "unknown_lines": [],
      "direction": "S",
      "default": false,
      "stations": [
        {
          "station": {
            "name": "86 St",
            "stop_id": "626",
            "walk": 4
          },
          "lines": [],
          "unknown_lines": [],
          "direction": "S"
        },
        {
          "station": {
            "name": "14 St-Union Sq",
            "stop_id": "R20",
            "walk": null
          },
          "lines": [
            "4",
            "5",
            "6"
          ],
          "unknown_lines": [],
          "direction": null
        }
      ]
    },
    {
      "name": "home",
      "station": {
        "name": "Bedford Av",
        "stop_id": "L08",
        "walk": 6
      },
      "lines": [],
      "unknown_lines": [],
      "direction": "N",
      "default": true,
      "stations": [
        {
          "station": {
            "name": "Bedford Av",
            "stop_id": "L08",
            "walk": 6
          },
          "lines": [],
          "unknown_lines": [],
          "direction": "N"
        }
      ]
    },
    {
      "name": "work",
      "station": {
        "name": "14 St-Union Sq",
        "stop_id": "R20",
        "walk": null
      },
      "lines": [
        "4",
        "5",
        "6"
      ],
      "unknown_lines": [],
      "direction": null,
      "default": false,
      "stations": [
        {
          "station": {
            "name": "14 St-Union Sq",
            "stop_id": "R20",
            "walk": null
          },
          "lines": [
            "4",
            "5",
            "6"
          ],
          "unknown_lines": [],
          "direction": null
        }
      ]
    }
  ],
  "warnings": {
    "notes": []
  }
}
```

</details>

`config_file` is the full path of your config file; here it's that of a user whose
home folder is `/home/me` on Linux. [The config file](../config.md) says where it is
on each system.

## The list

| Field | Type | Meaning |
|---|---|---|
| `schema` | integer | `1` (see [the schema](../json.md#the-schema-and-what-changes-it)) |
| `config_file` | string | Where the config file is, as `subway fav list` shows it under the table, even before the file exists. In a path that isn't valid Unicode, what isn't is replaced by `�`. |
| `favorites` | array of objects | The favorites, sorted by name; empty when there are none yet, when all of them are skipped, or when none can be read because `favorites` isn't a table, which the notes say |
| `favorites[].name` | string | Its name, in lowercase, as in `subway home` |
| `favorites[].station` | object | Its station as the config file saves it, or for a favorite of several stations, the first: [its fields below](#a-favorites-station) |
| `favorites[].lines` | array of strings | The lines it shows, as `-l` takes them, such as `["4", "5", "6"]`, or `["FX"]` for the F express. Empty for every line: when it's saved without lines, or none of those saved exists. For a favorite of several stations, the first station's. |
| `favorites[].unknown_lines` | array of strings | The lines saved with it that don't exist, such as a typo in a file edited by hand, which it leaves out, with a note; otherwise empty. For a favorite of several stations, the first station's. |
| `favorites[].direction` | string or null | `"N"` or `"S"`: the one direction it shows. `null` for both, as when the file's `direction` can't be read, which a note warns about. For a favorite of several stations, the first station's. |
| `favorites[].default` | boolean | `true` for the default favorite, which `subway` alone shows; `false` for the others, and for all of them when there's no default, or it names no favorite |
| `favorites[].stations` | array of objects | Its stations, in order: one for a favorite of one station. Each has `station`, `lines`, `unknown_lines` and `direction`, as above, with its own walking time, lines and direction. |
| `warnings` | object | What's wrong, or may be |
| `warnings.notes` | array of strings | The [notes](../json.md#warnings-and-notes) written to stderr, in the order [below](#notes) |

A favorite's own `station`, `lines`, `unknown_lines` and `direction` are its first
station's. They're kept from before a favorite could have several stations; read
`stations` to handle every case.

## A favorite's station

`station` isn't a [station object](../json.md#station) like the other commands' JSON
has, since `subway fav list` doesn't look stations up: a name that's ambiguous or no
longer matches can't get in its way. `subway <favorite> --json` gives the full
station, with its board.

| Field | Type | Meaning |
|---|---|---|
| `station.name` | string | The station's name, as saved with the favorite. For a favorite edited by hand without one, the name of the station its stop ID names, or when the file gives the station by name rather than by stop ID, that name as written, such as `"bedford av"`. |
| `station.stop_id` | string or null | The stop ID the favorite is saved with, in capitals, such as `"L08"`, which names the station in any command. `null` when the file gives the station by name, which is only looked up when the favorite is used. |
| `station.walk` | integer or null | How many minutes it takes to walk to the station's platform, as saved with `--walk`, from `0` to `60`. `null` when it's saved without one, or the file's `walk` isn't valid, which a note warns about. It's here rather than on the favorite, since it belongs to the station. |

## Notes

If the favorites can't be read because `favorites` isn't a table, `warnings.notes` has
only the note saying so. Otherwise it has, in this order:

1. one note for each favorite hidden by a command or a stop ID;
2. then, for each favorite: one if it has a station in its own table that its list of
   stations overrides, one if its list has entries without a station, one if its list
   has entries whose `station` is longer than 200 characters, and for each of its
   stations, one if it names lines that don't exist, one if its `direction` can't be
   read and one if its `walk` isn't valid;
3. then one for each favorite skipped because its list has no station, its `station`
   is longer than 200 characters, its `station` isn't text, or it's the default and has
   neither;
4. then one if the default names no favorite, or one that's skipped.

## Errors

If the config file isn't valid TOML or can't be read, `subway fav list` says so on
stderr and exits 1, with `--json` too, and prints nothing on stdout. A config file
that doesn't exist yet isn't an error: `favorites` is empty.

## Text as written

Favorites' names, stations and lines come as written in the config file. Like all
strings in the JSON, they have their control, bidi and invisible characters
[escaped](../json.md#text-from-the-mtas-feeds), but they aren't cleaned as the MTA's
text is, so a script that prints the decoded values as they are prints whatever the
file holds.
