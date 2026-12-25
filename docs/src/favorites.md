# Favorites

A favorite is a short name for a station, with the lines, direction and walking time
you want there: `subway home` instead of `subway bedford av -l L -d up --walk 6`.

```sh
subway fav add home bedford av -l L -d up --walk 6  # save a favorite
subway home                                         # its board
subway fav list                                     # your favorites, and where they're kept
subway fav default home                             # `subway` alone shows home
subway fav rm home                                  # remove it
```

A favorite can hold [several stations](favorites/several-stations.md), such as the
two you choose between on the way to work, each with its own lines, direction and
walking time. Favorites are kept in the [config file](config.md), which you can also
edit by hand. `subway fav` alone prints its help (exit 2), and
`subway help fav add` explains one of its commands.

<!-- Examples on this page and its sub-pages: run with HOME, XDG_CONFIG_HOME and
APPDATA set to empty scratch folders, COLUMNS=80 NO_COLOR=1, stdout and stderr
together. The config file's path in the output is replaced by the default one,
~/.config/subway/config.toml. "config:" lists the commands run first on an empty
config; "config file:" means the TOML shown above the example was written as the
config file first. -->

## Saving a favorite

`subway fav add <name> <station>` saves the station under the name. Add `-l` for only
some lines, `-d` for one direction, and `--walk` for the minutes it takes you to walk
to the platform. They then apply whenever you use the favorite:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add home bedford av -l L -d up --walk 6 -->
```text
$ subway fav add home bedford av -l L -d up --walk 6
Saved home → Bedford Av (L) ↑ Manhattan, 6 min walk  ~/.config/subway/config.toml
```

The message says what was saved: the station, its lines, the direction as the
station's platform signs put it, and the walking time, then the config file's path.
The path above is the default one, `~/.config/subway/config.toml`; `subway fav list`
shows yours.

- **The station** is a name or a stop ID, looked up as the [board](board/stations.md)
  looks it up, with the lines you give: `subway fav add gym bergen st -l F` saves the
  F's Bergen St, not the 2 and 3's. So a favorite shows what `subway` shows for the
  same words. If the name fits several stations, you get the same list as on the
  board (exit 2): add a line, route or borough, or use a stop ID from the list. It
  can't be another favorite. The favorite keeps the station's stop ID, which names it
  exactly, and its name, for you to read in the file.
- **`-l`** takes lines as on the board: several separated by commas or spaces, in
  any case, and `6X`, `7X` or `FX` for an express alone. A line that doesn't
  normally stop at the station is saved anyway, after a note, since trains are
  sometimes rerouted there:

  <!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add home bedford av -l G -->
  ```text
  $ subway fav add home bedford av -l G
  Note: G doesn't normally stop at Bedford Av (L). Saving anyway.
  Saved home → Bedford Av (G)  ~/.config/subway/config.toml
  ```

- **`-d`** takes `up` or `down` (or `N`, `S`, `north`, `south`, `uptown`,
  `downtown`, in any case). `-d both`, like no `-d`, saves no direction.
- **`--walk`** takes 0 to 60 minutes. On the board, the trains you can't walk to in
  time are dimmed, and the header says the walking time; see
  [Walking time](board/options.md#walking-time). `--walk 0` saves no walking time.
- **The name** is saved in lowercase, without spaces around it, and you can type it
  in any case: `Home` and `home` are the same favorite. It can't be one of
  `subway`'s commands, a stop ID, start with `-`, or have characters that don't
  show as themselves; it can be a station's name. [Naming a
  favorite](favorites/names.md) has the rules and the reasons.

### Saving again replaces the favorite

`subway fav add` with a name you already use replaces that favorite whole. Lines, a
direction or a walking time it had are dropped unless you give them again, and so
are its other stations, if it had several. After the example above, `subway fav add
home bedford av` saves `home` with all lines, both directions and no walking time,
and so does `subway fav add home bedford av --walk 0`.

To add a station to a favorite instead, or change one of its stations, use
[`--append`](favorites/several-stations.md).

## Using a favorite

A favorite works wherever you'd name a station: on the board, in `subway alerts` and
in `subway follow`.

<!-- example
setup: subway fav add home bedford av -l L -d up --walk 6
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway home
-->
```text
$ subway home
Bedford Av   L                                     6 min walk · updated 11:23:55
↑ Manhattan
   L   8 Av now   3  11  16  23  26
```

On the board, the favorite's lines, direction and walking time apply. `-l`, `-d` and
`--walk` on the command line override them for one run: `subway home -d both` shows
both directions, `subway home --walk 0` no walking time, and `subway home --walk 3`
a walk of 3 minutes.

A favorite always means its saved station, whatever `-l` says. `-l` changes only the
trains shown there:

<!-- example
setup: subway fav add work union sq -l 4,5,6
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway work -l L
-->
```text
$ subway work -l L
14 St-Union Sq   L                                              updated 11:23:55
↑ 8 Av
   L   8 Av                     2   6  10  18  23

↓ Brooklyn
   L   Canarsie-Rockaway Pkwy now   4   9  13  18  22  27
```

The same holds in `subway alerts` and `subway follow`: the favorite keeps its
station; `-l` only filters.

- **`subway alerts home`** shows the alerts for the favorite's station, with its
  lines and direction. See [subway alerts](alerts/the-alerts-command.md).
- **`subway follow home`** follows the next train at the favorite's station, by its
  line and direction. `-l` and `-d` override them, and you need them if the favorite
  doesn't settle on one line and one direction. With a walking time saved, the next
  train it tells you about is the next one you can walk to.
  `subway follow home --trip <id>` follows that trip with the favorite's station as
  your stop. A favorite of several stations can't be followed either way, since
  `subway follow` can't tell which station you mean (exit 2). See
  [Picking a train](follow/picking.md#favorites).
- **`--watch`** keeps a favorite's board up, as for a station. See
  [Watch mode](watch.md).

Names are looked up as favorites before stations, so a favorite called `work` is
shown rather than York St. A stop ID always means its station, which is why a
favorite can't be named like one. [What comes
first](board/stations.md#what-comes-first) has the whole lookup.

## Listing your favorites

`subway fav list` shows each favorite's station, lines and direction, sorted by name,
and then where the config file is:

<!-- example
setup: subway fav add home bedford av -l L -d up --walk 6
setup: subway fav add work union sq -l 4,5,6
setup: subway fav add commute bedford av -l L -d up --walk 6
setup: subway fav add commute lorimer st -l L -d up --walk 9 --append
setup: subway fav default home
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav list
-->
```text
$ subway fav list
Name            Station                  Lines        Direction
commute         Bedford Av (6 min walk)   L           ↑ Manhattan
                Lorimer St (9 min walk)   L           ↑ Manhattan
home (default)  Bedford Av (6 min walk)   L           ↑ Manhattan
work            14 St-Union Sq            4   5   6   both
~/.config/subway/config.toml
```

- **Station** has the walking time after it, in parentheses, or on the next line where
  it doesn't fit: a walking time belongs to its station.
- **Lines** says `all` for a favorite saved without `-l`, and **Direction** says `both`
  for one saved without `-d`.
- A favorite of several stations has a row for each, in order.
- The [default favorite](#the-default-favorite) has `(default)` after its name.
- The last line is the config file's path, whether or not the file exists yet.

With no favorites, it says how to add one, and gives no path; `subway fav list --json`
always gives it, in `config_file`:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav list -->
```text
$ subway fav list
No favorites yet. Add one with subway fav add home bedford av.
```

Notes about favorites with a problem, such as a line that doesn't exist, go to stderr
after the table; see [When a favorite has a problem](favorites/problems.md). If the
config file isn't valid TOML, or can't be read, `subway fav list` says what's wrong
and exits 1.

`subway fav list --json` prints the same as JSON, for scripts; [subway fav list
--json](json/fav-list.md) describes its fields.

## Removing a favorite

`subway fav rm <name>` removes a favorite, named in any case. A name that isn't one
of your favorites is an error (exit 1):

<!-- example
env: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435
setup: subway fav add home bedford av -l L -d up --walk 6
setup: subway fav add work union sq -l 4,5,6
run: subway fav rm work
run: subway fav rm work
-->
```text
$ subway fav rm work
Removed work.
$ subway fav rm work
No favorite named work.
```

Removing the default favorite clears the default too, with a note:

<!-- example
setup: subway fav add home bedford av -l L -d up --walk 6
setup: subway fav default home
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav rm home
-->
```text
$ subway fav rm home
Removed home.
Note: the favorite "home" was the default, so there's no default now; make
another one the default with subway fav default <name>.
```

To remove one station from a favorite of several, use
[`--station`](favorites/several-stations.md#removing-one-station).

## The default favorite

Most runs are for the same station, so one favorite can be the default, the one
`subway` alone shows:

<!-- example
env: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435
setup: subway fav add home bedford av -l L -d up --walk 6
run: subway fav default home
run: subway -d both
-->
```text
$ subway fav default home
Made home the default: subway alone shows it.
$ subway -d both
Bedford Av   L                                     6 min walk · updated 11:23:55
↑ Manhattan
   L   8 Av                   now   3  11  16  23  26

↓ Canarsie - Rockaway Parkway
   L   Canarsie-Rockaway Pkwy   1   6  10  15  19  24  28
```

Without a station, options apply to the default favorite: `subway -d up` is
`subway home -d up`, and so on with `-w`, `-l`, `--walk`, `--window`, `--json` and
`--no-alerts`. A favorite of several stations can be the default too, with
`--watch` as well.

- You can name the favorite in any case. Making the default favorite the default
  again says so and leaves the file as it was.
- A name that isn't one of your favorites is an error (exit 1), as with
  `subway fav rm`. So is a favorite that a command or a stop ID hides, which
  `subway` alone couldn't show; see [Naming a favorite](favorites/names.md#favorites-hidden-by-a-command-or-a-stop-id).
- The default is kept in the config file's `[settings]` table, as
  `default = "home"`. See [Settings](config.md#settings).

`subway fav default --clear` clears the default; `subway fav default` takes a name or
`--clear`, not both. With no default to clear, it says so and leaves the file as it
was:

<!-- example
env: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435
setup: subway fav add home bedford av -l L -d up --walk 6
setup: subway fav default home
run: subway fav default --clear
run: subway fav default --clear
-->
```text
$ subway fav default --clear
Cleared the default favorite: subway alone prints the help.
$ subway fav default --clear
There's no default favorite to clear.
```

Without a default, `subway` alone prints the help and exits 2, and options alone are
a usage error (exit 2) that says how to set one:

<!-- example
setup: subway fav add home bedford av -l L -d up --walk 6
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway -w
-->
```text
$ subway -w
No station given, and there's no default favorite to show. Name a station, as in
`subway union sq -w`, or make a favorite the default with `subway fav default
<name>`.
```

The default stands in for a station only on the board. `subway alerts` without a
station is always the whole system, and `subway alerts -d up` stays an error, even
with a default. `subway follow` alone prints its help.

If the default names a favorite that isn't there, as after editing the file by hand,
or one that's skipped or hidden, `subway` alone says so and exits 1;
[When a favorite has a problem](favorites/problems.md#problems-with-the-default-favorite)
shows each case.

## Where favorites are kept

Favorites are kept in the config file, which `subway fav list` names:

| Platform | Config file |
|---|---|
| macOS and Linux | `~/.config/subway/config.toml`, or `$XDG_CONFIG_HOME/subway/config.toml` if that's set |
| Windows | `%APPDATA%\subway\config.toml` |

macOS uses `~/.config` too, not `~/Library`. The file is TOML, and editing it by hand
is fine. [The config file](config.md)
describes every key of a favorite and what happens to values `subway` can't use.

`subway fav add`, `subway fav rm` and `subway fav default` rewrite the whole file.
They keep everything in it but comments, in their own layout; [How `subway fav`
rewrites the file](config/rewrites.md) says how. If the file isn't valid TOML, or
can't be read, they stop with an error (exit 1) and change nothing, so they never
overwrite a file they couldn't read. Boards, alerts and `subway follow` then carry on
without favorites, after a note.
