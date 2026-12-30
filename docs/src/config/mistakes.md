# Mistakes in the config file

People edit the config file by hand, so `subway` reads it leniently. A mistake in one
favorite or setting doesn't lose the others, and a file it can't read at all doesn't
keep you from a station's trains. Each problem gets a note that says what's wrong, what
`subway` does instead, and how to fix it.

## Where the notes show

Notes start with `Note:` and go to stderr, so they never mix with a board or JSON on
stdout. They come once per run, even with `--watch`. With `--json`, the same notes
are also in the JSON's `warnings.notes` (see [JSON output](../json.md#warnings-and-notes)).

- **Problems with the file as a whole**, and favorites hidden by a command or stop
  ID: wherever favorites are read, which is on every board, in `subway follow`, in
  `subway alerts` with a station, and in `subway fav list`.
- **Problems in one favorite**: whenever that favorite is used, and only for what's
  used. A bad `direction` gets no note with `-d`, a bad `walk` none with `--walk`, and
  a line that doesn't exist none with `-l`. `subway fav list` notes every favorite's
  problems, with the file's path above the notes.
- **Problems with settings**: on every board and in `subway follow`, not in
  `subway alerts` or `subway fav list`.

Notes that name the file stay on one line, however wide the terminal, so you can copy
the path whole; the others are wrapped to fit.

A note shows about 60 characters of a long value or key, ending in `…`, so a value
that's a whole pasted file doesn't bury the note. A line break in a favorite's name
shows as a space.

Each note about a favorite ends with how to fix it: "Fix the favorite in the config
file (subway fav list shows where), or save it again with subway fav add." The
wording varies:

- In `subway fav list`, "in the config file above"; with `--json`, "(its path is in
  the JSON's config_file)".
- For one station of a favorite of several, the note starts `At Nassau Av, favorite
  "commute"`, and gives the command that saves that station again with everything
  else it has, such as `subway fav add commute L08 -l L --walk 6 --append`. For a
  value it couldn't read, it adds what else to give (`(with --walk and the minutes
  it takes)`). Where no command would replace that station's entry alone, it only
  says to fix the file.
- For a favorite whose name `subway fav add` refuses, such as `-x` or a command's
  name, or whose name another favorite has in another case, it says to rename it in
  the file, and why.

## The file can't be read

If the file isn't valid TOML, isn't valid UTF-8, or can't be read (for lack of
permission, say), `subway` says where the problem is.

<!-- example
config-line: [favorites.home]
config-line: station = "L08
env: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435
run: subway fav list
run: subway home --no-alerts
-->
```text
$ subway fav list
~/.config/subway/config.toml isn't valid TOML at line 2, column 15: invalid basic string, expected `"`
$ subway home --no-alerts
Note: ~/.config/subway/config.toml isn't valid TOML at line 2, column 15: invalid basic string, expected `"`. Skipping favorites and settings.
No station matches home. If it's a favorite, see the note above; otherwise try a
stop ID, or `subway search <words>`.
```

Invalid UTF-8 reads `isn't valid TOML at line 3, column 12: invalid UTF-8`, at the
first bad byte; a file you can't read, `couldn't read <path>: Permission denied (os
error 13)`.

- **A board and `subway follow`** give the error in a note ending `Skipping favorites
  and settings.`, then carry on as if there were no file. A station's name works; a
  favorite's doesn't.
- **`subway alerts` with a station** does the same, ending `Skipping favorites.`, since
  it doesn't use the settings. `subway alerts` without a station and `subway search`
  don't read the file.
- **`subway fav`** stops with the error and exits 1, with `--json` too, so it never
  overwrites a file it couldn't read.
- **`subway` alone** gives the note, then says the file, which may name a default
  favorite, was skipped, and exits 2, rather than print the help. A `config.toml`
  that's a folder, which can't name a default, is the exception: `subway` alone then
  prints the help, with no note, and exits 2, as with no file.

The same goes for a config folder that can't be found at all (see
[The variables that move it](../config.md#the-variables-that-move-it)), except that
`subway` alone then prints the help.

## `favorites` isn't a table

Each favorite is a table of its own, named in its header. If `favorites` itself isn't
a table, as with `favorites = 3`, `favorites = ["home"]` or `[[favorites]]` (an easy
slip beside `[[favorites.commute.stations]]`), none of the favorites can be read:

<!-- example
config-line: [[favorites]]
config-line: name = "home"
config-line: station = "L08"
env: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435
run: subway fav list
run: subway home
-->
```text
$ subway fav list
Note: the favorites in ~/.config/subway/config.toml can't be read, since favorites isn't a table; each favorite should be a table of its own, named in its header, such as [favorites.home].
No favorites to list; see the note above.
$ subway home
Note: the favorites in ~/.config/subway/config.toml can't be read, since favorites isn't a table; each favorite should be a table of its own, named in its header, such as [favorites.home].
No station matches home. If it's a favorite, see the note above; otherwise try a
stop ID, or `subway search <words>`.
```

The note comes wherever favorites are read: a board, `subway alerts` with a station,
`subway follow`, `subway` alone with a default favorite, `subway fav list`, and
`subway fav rm` and `subway fav default` with a name, which then find no favorite of
that name (exit 1). `subway` alone says the default can't be shown (exit 1).
`subway fav add` saves nothing, saying to make `favorites` a table by hand (exit 1).
The rest of the file, `[settings]` included, still applies.

## `settings` isn't a table

If `settings` isn't a table, as with `settings = 3`, every setting takes its built-in
default, with a note on every board and in `subway follow`: `settings = 3 isn't a
table of settings, so the defaults apply; fix it in <path>.` `subway fav default
<name>` can't save the default there, and says to make `settings` a table by hand
(exit 1). Favorites still work, and `subway fav add` and `subway fav rm` still save.

## A setting with a problem

A key in `[settings]` that isn't a setting, and a setting whose value is of the wrong
type or out of range, are left out, and the built-in default applies; the other
settings still apply. The notes come in the order of their keys:

<!-- example
config-line: [settings]
config-line: window = "20"
config-line: interval = 5
config-line: alerts = "no"
config-line: default = 3
config-line: colour = true
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway union sq --no-alerts
shows: stderr
prompt: none
-->
```text
Note: the setting alerts = "no" isn't true or false, so the default, true, applies; fix it in ~/.config/subway/config.toml.
Note: the setting colour = true isn't one of subway's settings (window, interval, alerts and default), so it's ignored; fix it in ~/.config/subway/config.toml.
Note: the setting default = 3 isn't a favorite's name in quotes, so there's no default favorite; fix it in ~/.config/subway/config.toml.
Note: the setting interval = 5 isn't a whole number of seconds, 10 or more, so the default, 30, applies; fix it in ~/.config/subway/config.toml.
Note: the setting window = "20" isn't a whole number of minutes from 1 to 90, so the default, 30, applies; fix it in ~/.config/subway/config.toml.
```

A `default` that isn't a name in quotes, `default = ""` included, means there's no
default favorite. `subway` alone then gives the note and says there's no default to
show (exit 2), rather than print the help. A `default` that names a favorite that
isn't there, is skipped, or is hidden by a command or stop ID is covered in
[Problems with the default favorite](../favorites/problems.md#problems-with-the-default-favorite):
`subway` alone says why it can't show it (exit 1).

## A favorite with a problem

With these problems the favorite is kept, and only what's wrong is left out.
`subway fav` keeps what you wrote when it rewrites the file, so the note stays until
you fix it.

| Problem | What `subway` does | Note |
|---|---|---|
| `lines` names a line that doesn't exist, such as `"Q9"` | Leaves it out; with no line left, shows every line | `Favorite "home" names Q9, which isn't a subway line; it's left out.` (or `so the favorite shows every line`) |
| `direction` isn't a direction word, such as `"northbound"`, `""` or `1` | Shows both directions | `Favorite "home" has direction = "northbound", which isn't N/up/uptown or S/down/downtown, so the favorite shows both directions until it's fixed.` |
| `walk` isn't a whole number from 0 to 60, such as `90` or `"6"` | No walking time | `Favorite "home" has walk = 90, which isn't a whole number of minutes from 0 to 60, so it's ignored.` |
| A favorite with a `stations` list also has `station`, `name`, `lines`, `direction` or `walk` in its own table | Uses the list, ignores those | `Favorite "commute" lists its stations, so station and walk in its own table are ignored.` |
| An entry of `stations` has no `station` text | Leaves the entry out | `Favorite "commute" has an entry in stations without a station; it's left out.` |
| An entry of `stations` has a `station` longer than 200 characters | Leaves the entry out | `Favorite "commute" has an entry in stations longer than 200 characters; it's left out.` |

A value of the wrong type for `name`, and a `lines` entry that isn't text or a whole
number, are ignored without a note.

## Skipped favorites

These have no station to show, so they aren't favorites. They're kept in the file,
and `subway fav list` leaves them out of its table. If none is left, it says
`No favorites to list; see the notes below.` rather than that there are none yet.

| Entry | Note |
|---|---|
| `stations` with no station in it: `stations = []`, a list of entries without `station`, or a `[favorites.home.stations]` table rather than `[[...]]` | `Favorite "home" has no station in stations, so it's skipped.` |
| `station` longer than 200 characters, or `stations` whose entries with a `station` all have one that long | `Favorite "home" has a station longer than 200 characters, so it's skipped.` |
| `station = 5`, or anything else that isn't text or a list | `Favorite "home" has station = 5, which isn't a station's name or stop ID in quotes, so it's skipped.` |
| `station = ["L08"]` | `Favorite "home" has station = ["L08"], which is a list, not one station in quotes, so it's skipped.` |
| Neither `station` nor `stations`, such as only `lines`, or a slip like `Station = "L08"` | None, unless it's the default favorite: `Favorite "home" has no station, so it's skipped.` |
| Not a table, such as `home = "L08"` under `[favorites]` | None, unless it's the default favorite: `Favorite "home" is "L08", which isn't a table with a station, so it's skipped.` |
| Its name differs only in case from a favorite's, such as `Home` beside `home` | None: the other one is the favorite |

The notes come in `subway fav list`, and when the name is used: `subway gym`,
`subway alerts gym`, `subway follow gym`, and `subway` alone for the default.
`subway fav rm` with the name says to delete it from the file. Entries without
either key get no note because a later release may read them.

## An example

A file with several mistakes:

```toml
[settings]
window = 200

[favorites.home]
station = "L08"
lines = ["L", "Q9"]
direction = "northbound"
walk = "6"

[[favorites.commute.stations]]
station = "L08"
name = "Bedford Av"
lines = ["L"]
walk = 90

[[favorites.commute.stations]]
name = "Nassau Av"

[favorites.gym]
stations = []
```

`subway fav list` notes everything about the favorites, though not the setting:

<!-- example
config-file: above
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav list
prompt: none
-->
```text
Name     Station     Lines     Direction
commute  Bedford Av   L        both
home     L08          L   Q9   both
~/.config/subway/config.toml
Note: Favorite "commute" has an entry in stations without a station; it's left
out. Fix the favorite in the config file above.
Note: At Bedford Av, favorite "commute" has walk = 90, which isn't a whole
number of minutes from 0 to 60, so it's ignored. Fix the favorite in the config
file above, or save the station again with
subway fav add commute L08 -l L --append (with --walk and the minutes it takes).
Note: Favorite "home" names Q9, which isn't a subway line; it's left out. Fix
the favorite in the config file above, or save it again with subway fav add.
Note: Favorite "home" has direction = "northbound", which isn't N/up/uptown or
S/down/downtown, so the favorite shows both directions until it's fixed. Fix the
favorite in the config file above, or save it again with subway fav add.
Note: Favorite "home" has walk = "6", which isn't a whole number of minutes from
0 to 60, so it's ignored. Fix the favorite in the config file above, or save it
again with subway fav add.
Note: Favorite "gym" has no station in stations, so it's skipped. Fix the
favorite in the config file above, or save it again with subway fav add.
```

`subway home` gives the setting's note and those about `home`, then the board, with
both directions and no walking time:

<!-- example
config-file: above
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway home
prompt: none
-->
```text
Note: the setting window = 200 isn't a whole number of minutes from 1 to 90, so the default, 30, applies; fix it in ~/.config/subway/config.toml.
Note: Favorite "home" names Q9, which isn't a subway line; it's left out. Fix
the favorite in the config file (subway fav list shows where), or save it again
with subway fav add.
Note: Favorite "home" has direction = "northbound", which isn't N/up/uptown or
S/down/downtown, so the favorite shows both directions until it's fixed. Fix the
favorite in the config file (subway fav list shows where), or save it again with
subway fav add.
Note: Favorite "home" has walk = "6", which isn't a whole number of minutes from
0 to 60, so it's ignored. Fix the favorite in the config file (subway fav list
shows where), or save it again with subway fav add.
Bedford Av   L                                                  updated 11:23:55
↑ Manhattan
   L   8 Av                   now   3  11  16  23  26

↓ Canarsie - Rockaway Parkway
   L   Canarsie-Rockaway Pkwy   1   6  10  15  19  24  28
```

`subway home -l L -d up --walk 6` gives only the setting's note, since the command
line replaces everything the notes are about.
