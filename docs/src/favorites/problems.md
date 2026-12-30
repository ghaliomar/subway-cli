# When a favorite has a problem

A favorite edited by hand, or saved by an earlier release, can have something
`subway` can't use, such as a line that doesn't exist or a typo in its direction.
`subway` reads favorites leniently: it uses what it can, and says what it left out in
a note on stderr, each time you use the favorite and in `subway fav list`. Each note
says how to fix the favorite. [Mistakes in the config file](../config/mistakes.md)
lists every value `subway` checks and what it does with one it can't use.

## What the notes look like

With this config file:

```toml
[favorites.home]
station = "L08"
lines = ["L", "ZZ"]
direction = "nroth"

[[favorites.commute.stations]]
station = "L08"
name = "Bedford Av"
lines = ["L"]
direction = "N"
walk = 6

[[favorites.commute.stations]]
station = "L10"
name = "Lorimer St"
lines = ["L"]
direction = "N"
walk = 90
```

`subway fav list` lists the favorites as it can read them, then a note for each
problem:

<!-- example
config-file: above
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav list
-->
```text
$ subway fav list
Name     Station                  Lines     Direction
commute  Bedford Av (6 min walk)   L        ↑ Manhattan
         Lorimer St                L        ↑ Manhattan
home     L08                       L   ZZ   both
~/.config/subway/config.toml
Note: At Lorimer St, favorite "commute" has walk = 90, which isn't a whole
number of minutes from 0 to 60, so it's ignored. Fix the favorite in the config
file above, or save the station again with
subway fav add commute L10 -l L -d up --append (with --walk and the minutes it
takes).
Note: Favorite "home" names ZZ, which isn't a subway line; it's left out. Fix
the favorite in the config file above, or save it again with subway fav add.
Note: Favorite "home" has direction = "nroth", which isn't N/up/uptown or
S/down/downtown, so the favorite shows both directions until it's fixed. Fix the
favorite in the config file above, or save it again with subway fav add.
```

A board, `subway alerts` and `subway follow` give the notes about the favorite you
named, before what they show. A note about a direction is left out when you give
`-d`, which takes its place, and one about a walking time when you give `--walk`:

<!-- example
config-file: above
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway home -d up
-->
```text
$ subway home -d up
Note: Favorite "home" names ZZ, which isn't a subway line; it's left out. Fix
the favorite in the config file (subway fav list shows where), or save it again
with subway fav add.
Bedford Av   L                                                  updated 11:23:55
↑ Manhattan
   L   8 Av now   3  11  16  23  26
```

With `--json`, the notes are in the JSON's `warnings.notes` too; see [subway fav list
--json](../json/fav-list.md#notes) and, for a board, [subway show
--json](../json/show.md).

## What the suggested fixes do

Each note ends with how to fix the favorite: in the config file, and where it can, by
saving it again.

- **"Fix the favorite in the config file (`subway fav list` shows where)".** In
  `subway fav list` itself, the path is printed above the notes, so the note says
  "above"; with `--json`, it says the path is in the JSON's `config_file`.
- **"or save it again with `subway fav add`"**, for a favorite of one station.
  Saving it again replaces it whole, so give the station, lines, direction and
  walking time you want, as in `subway fav add home bedford av -l L -d up`.
- **"or save the station again with `subway fav add commute L10 -l L -d up
  --append`"**, for one station of a favorite of several. The command replaces that
  station's entry alone, in its place, and leaves the favorite's other stations as
  they are. It already has what `subway` could read of the entry: its stop ID,
  lines, direction and walking time. What's in parentheses after it says what to add
  for the value it couldn't read, such as `--walk` and the minutes it takes.
- **"Fix the favorite in the config file."** alone, where no command would replace
  that one entry: when the favorite has the same station with the same lines twice,
  or the entry names its station by a name that fits no station, or several.
- **"Fix the favorite and rename it in the config file, since …"**, where `subway fav
  add` couldn't save it under its name: the name is one it refuses, such as `-x`
  (see [Naming a favorite](names.md)), or another favorite has the same name in
  another case.

A note shows only the first 60 characters or so of a value, with `…` where it's cut.

## Favorites that are skipped

A favorite `subway` can't show at all is skipped: one with `stations = []`, or none of
whose `stations` has a `station`, or whose `station` (or every entry in its `stations`)
is longer than 200 characters, or whose `station` isn't text in quotes, such as
`station = 5` or `station = ["L08"]`. Its name then matches no station, and the note
says why. A table with neither `station` nor `stations` is skipped without a note,
unless it's the default favorite. `subway fav rm` and `subway fav default` don't take
a skipped favorite (exit 1): fix it, or delete it from the file. With this config
file:

```toml
[favorites.commute]
stations = []

[favorites.gym]
station = "86 st"
direction = "N"
```

<!-- example
config-file: above
env: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435
run: subway fav list
run: subway fav rm commute
-->
```text
$ subway fav list
Name  Station  Lines  Direction
gym   86 st    all    ↑ Northbound
~/.config/subway/config.toml
Note: Favorite "commute" has no station in stations, so it's skipped. Fix the
favorite in the config file above, or save it again with subway fav add.
$ subway fav rm commute
Note: Favorite "commute" has no station in stations, so it's skipped. Fix the
favorite in the config file (subway fav list shows where), or save it again with
subway fav add.
The favorite "commute" can't be removed while it's skipped (see the note above);
delete it from the config file.
```

If every favorite in the file is skipped, `subway fav list` says there are none to
list and points to the notes, rather than say there are none yet.

A favorite whose `station` is a name rather than a stop ID, as `gym`'s above, is
looked up each time, with its own `lines`, as `-l` would look it up. If that still
fits several stations, the list says how to save it again by stop ID (exit 2):

<!-- example
config-file: above
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway gym
-->
```text
$ subway gym
86 st (favorite `gym`) matches several stations:
   R44  86 St [R] — 4th Av, Brooklyn
   N10  86 St [N] — Sea Beach, Brooklyn
   A20  86 St [C B] — 8th Av - Fulton St, Manhattan
   121  86 St [1] — Broadway - 7Av, Manhattan
   626  86 St [4 5 6] — Lexington Av, Manhattan
   Q04  86 St [Q] — Second Av, Manhattan
Save the favorite again with the stop ID of the one you mean, on the left, as in
subway fav add gym R44 -d up.
```

## Problems with the default favorite

The default favorite is kept as `default` in `[settings]`. If it names a favorite
that isn't in the file, as after removing one by hand, `subway` alone says so and how
to fix it (exit 1), and `subway fav list` gives a note:

```toml
[settings]
default = "gone"

[favorites.home]
station = "L08"
```

<!-- example
config-file: above
env: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435
run: subway
run: subway fav list
-->
```text
$ subway
The default favorite "gone" isn't one of your favorites. Make another one the
default with `subway fav default <name>`, or clear it with `subway fav default
--clear`.
$ subway fav list
Name  Station  Lines  Direction
home  L08      all    both
~/.config/subway/config.toml
Note: the default favorite "gone" isn't one of your favorites. Make another one
the default with subway fav default <name>, or clear it with subway fav default
--clear.
```

With no favorites at all, both commands say to save one first, then make it the
default. With only skipped ones, both say to fix one first, or to clear the default:

```toml
[settings]
default = "gone"

[favorites.home]
stations = []
```

<!-- example
config-file: above
env: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435
run: subway
run: subway fav list
-->
```text
$ subway
The default favorite "gone" isn't one of your favorites, and those in the config
file are skipped (`subway fav list` says why). Fix one, then make it the default
with `subway fav default <name>`, or clear the default with `subway fav default
--clear`.
$ subway fav list
No favorites to list; see the notes below.
~/.config/subway/config.toml
Note: Favorite "home" has no station in stations, so it's skipped. Fix the
favorite in the config file above, or save it again with subway fav add.
Note: the default favorite "gone" isn't one of your favorites, and those in the
config file are skipped. Fix one, then make it the default with subway fav
default <name>, or clear the default with subway fav default --clear.
```

If the default favorite is there but skipped, `subway` alone gives the note about it,
then says it can't show it (exit 1):

```toml
[settings]
default = "commute"

[favorites.commute]
stations = []
```

<!-- example
config-file: above
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway
-->
```text
$ subway
Note: Favorite "commute" has no station in stations, so it's skipped. Fix the
favorite in the config file (subway fav list shows where), or save it again with
subway fav add.
The default favorite "commute" can't be shown until it's fixed (see the note
above). Name a station, as in `subway union sq -w`, or fix the favorite.
```

If a command or a stop ID hides the default favorite, `subway` alone says so (exit
1), until you rename the favorite and make it the default again:

```toml
[settings]
default = "follow"

[favorites.follow]
station = "L08"
```

<!-- example
config-file: above
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway
-->
```text
$ subway
Note: the favorite "follow" is hidden by the command "subway follow"; rename it in ~/.config/subway/config.toml.
The default favorite "follow" is hidden by the command `subway follow`. Rename
it as the note above says, then make it the default again with `subway fav
default <name>`.
```

A `default` that isn't a name in quotes, such as `default = 3`, means there's no
default favorite: `subway` alone gives a note about the setting, then says there's no
default (exit 2), rather than print the help.

## When the file can't be used

If the config file isn't valid TOML, can't be read, or its `favorites` isn't a table,
no favorite in it can be used, and `subway fav add` changes nothing;
[Mistakes in the config file](../config/mistakes.md#the-file-cant-be-read) shows
what each command does then.
