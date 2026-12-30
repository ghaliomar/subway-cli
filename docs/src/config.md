# The config file

One file holds your [favorites](favorites.md) and your settings. `subway fav add`,
`subway fav rm` and `subway fav default` write it for you, and you can also edit it
by hand: it's [TOML](https://toml.io), and `subway` reads it leniently, so a mistake
gets a note rather than an error.

This page covers where the file is and everything that can go in it. Two more pages
cover the rest:

- [Mistakes in the config file](config/mistakes.md): every note `subway` gives about
  the file, and what it does instead.
- [How `subway fav` rewrites the file](config/rewrites.md): what's kept, what's lost,
  how the file is kept safe, and moving between versions of `subway`.

## Where it is

| Platform | Config file |
|---|---|
| macOS and Linux | `~/.config/subway/config.toml`, or `$XDG_CONFIG_HOME/subway/config.toml` if `XDG_CONFIG_HOME` is set |
| Windows | `%APPDATA%\subway\config.toml` (`APPDATA` is usually `C:\Users\<you>\AppData\Roaming`) |

macOS uses `~/.config` too, not `~/Library/Application Support`. `subway` has kept
the file there since its first release, so existing files keep working.

`subway fav list` prints the path under its table of favorites, and
`subway fav list --json` always gives it, in `config_file`, whether or not the file
exists yet. There's no file until you first save a favorite, and until then you have
no favorites and the built-in settings. The `subway` folder is created when it's
needed, and holds the file and its lock file, `config.toml.lock` (see
[How `subway fav` rewrites the file](config/rewrites.md#how-the-file-is-kept-safe)).

### The variables that move it

On macOS and Linux:

- `XDG_CONFIG_HOME`, if it's set and not empty, is the folder the `subway` folder goes
  in. An empty `XDG_CONFIG_HOME` counts as unset. A relative one, such as
  `XDG_CONFIG_HOME=cfg`, is taken relative to the current directory, so the file
  `subway` uses changes with the directory you're in: give an absolute path.
- Otherwise the file is in `.config` in your home folder. That's `HOME`, or if
  `HOME` is unset or empty, the home folder the system's user database gives for
  your user.

On Windows, only `APPDATA` counts, and an empty one counts as unset.
`XDG_CONFIG_HOME` and `HOME` aren't read there, and `APPDATA` isn't read on macOS or
Linux.

If none of them gives a folder (on Windows without `APPDATA`, or on macOS or Linux
with no home folder anywhere), there's nowhere to look for the file:

- `subway fav` stops with `can't find a config directory: set XDG_CONFIG_HOME or
  HOME` (on Windows, `set APPDATA`), and exits 1.
- A board, `subway alerts` for a station and `subway follow` give the same words in a
  note on stderr, then carry on without favorites or settings.
- `subway` alone prints the help, as with no config file.

## A complete example

Every key the file can have. You need only the ones you use: a file can hold just
`[settings]`, just favorites, or neither.

<!-- checked: copied to the config file, subway fav list, subway and subway commute give no notes -->
```toml
# subway's config file. Lines that start with # are comments, for you;
# subway fav add, fav rm and fav default drop them when they rewrite the file.

[settings]
window = 20          # minutes ahead the board looks, like --window: 1 to 90 (default 30)
interval = 15        # seconds between refreshes with --watch, like --interval: 10 or more (default 30)
alerts = false       # false is --no-alerts; true, the default, shows alerts
default = "home"     # the favorite `subway` alone shows

# A favorite of one station: `subway home`.
[favorites.home]
station = "L08"      # required: a stop ID, or a station's name
name = "Bedford Av"  # for people reading the file; subway doesn't look it up
lines = ["L"]        # only these lines; leave it out for every line
direction = "N"      # N, up, uptown or north; S, down, downtown or south; leave it out for both
walk = 6             # minutes it takes you to reach the platform, like --walk: 0 to 60

# A favorite of several stations: `subway commute` shows a board for each, in this order.
[[favorites.commute.stations]]
station = "L08"
name = "Bedford Av"
lines = ["L"]
direction = "N"
walk = 6

[[favorites.commute.stations]]
station = "G28"
name = "Nassau Av"
lines = ["G"]
```

The file has two tables, `[favorites]` and `[settings]`. Anything else in it, such
as a table a later release reads, is left alone: `subway` doesn't read it, and
`subway fav` keeps it when it rewrites the file.

## Favorites

Each favorite is a table of its own inside `favorites`, named in its header:
`[favorites.home]` is the favorite `home`, which `subway home` shows. It holds one
station, in its own table, or several, in a list.

### A favorite of one station

```toml
[favorites.home]
station = "L08"
name = "Bedford Av"
lines = ["L"]
direction = "N"
walk = 6
```

| Key | Type | Required | What it does |
|---|---|---|---|
| `station` | text | yes | The station: a stop ID, or a station's name. See [`station`](#station). |
| `name` | text | no | The station's name, for people reading the file. `subway fav list` shows it in place of a stop ID; nothing looks it up. |
| `lines` | a list of text, or one text | no | Show only these lines. Without it, every line. See [`lines`](#lines). |
| `direction` | text | no | Show only one direction. Without it, both. See [`direction`](#direction). |
| `walk` | whole number, 0 to 60 | no | Minutes it takes you to reach the platform: trains due sooner are dimmed, as with `--walk`. Without it, none. See [`walk`](#walk). |

Any other key is ignored, and kept when `subway fav` rewrites the file.

### A favorite of several stations

A favorite can show several stations, such as two you choose between on the way to
work. List them in an array of tables called `stations`, one `[[...]]` table per
station, in the order you want the boards. Each takes the same five keys as a
favorite of one station, and there can be as many as you like:

```toml
[[favorites.commute.stations]]
station = "L08"
name = "Bedford Av"
lines = ["L"]
direction = "N"
walk = 6

[[favorites.commute.stations]]
station = "G28"
name = "Nassau Av"
lines = ["G"]
```

Each station has its own lines, direction and walking time. A favorite with a list
uses only the list: a `station`, `name`, `lines`, `direction` or `walk` beside it in
`[favorites.commute]` itself is ignored, with a note. An entry of the list without a
`station`, or with one longer than 200 characters, is left out, with a note, and a
favorite whose list has no usable station at all, such as `stations = []`, is skipped.
[Mistakes in the config file](config/mistakes.md) lists these notes.

A list of one station is fine too. It stays a list unless `subway fav` changes that
favorite: if you save it again with `subway fav add`, or `subway fav rm --station`
leaves it with one station, it's written as a favorite of one station, which means
the same. How these favorites behave on the board, with `-l`, `-d`, `--walk` and
alerts, is in [Favorites of several stations](favorites/several-stations.md#the-boards).

### Names

The key in the table's header is the favorite's name.

- A name of only ASCII letters, digits, `_` and `-` can be written bare:
  `[favorites.home]`. Any other name needs double quotes: `[favorites."my place"]`,
  `[favorites."café"]`, `[favorites."a.b"]`. Without them, a dot makes tables inside
  tables: `[favorites.my.place]` is an entry `my` with no station, which is skipped
  without a note. `subway fav add` quotes every name it writes.
- Names are read in lowercase, so `[favorites.Home]` is `home`, and
  `subway home`, `subway Home` and `subway HOME` all show it. If two names differ
  only in case, the one that sorts last among those with a station is the favorite
  (usually the all-lowercase one, since capitals sort first), and the others are kept
  in the file but skipped, without a note.
- A name with spaces works as typed, without quotes on the command line:
  `subway my place`.
- A favorite named like a command (`show`, `alerts`, `follow`,
  `search`, `fav`, `completions`, `help`) or a stop ID (`L08`) can't be shown by its
  name, since the command or station always wins. Wherever favorites are read, a note
  says so and asks you to rename it.
- Names that `subway fav add` refuses, such as one that starts with `-` or has
  characters that don't show as themselves, still work if you write them by hand.
  Notes about such a favorite say to rename it, since you can't save it again under
  that name. [Naming a favorite](favorites/names.md#names-that-are-refused)
  lists which names `subway fav add` refuses and why. A line break in a name shows as
  a space in notes and in `subway fav list`.

### `station`

A stop ID or a station's name, in quotes. Either case works: `"L08"` and `"l08"` are
both Bedford Av.

- **A stop ID** always means its station. `subway fav add` saves the station's first
  stop ID. `subway search <words>` lists stations with their stop IDs.
- **A name**, such as `"bedford av"` or `"86 st"`, is looked up each time the
  favorite is used, as if you'd typed it on the command line, so loose matching
  applies (see [Naming a station](board/stations.md#names)). Where several stations
  have the name, the favorite's own `lines` choose among them, as `-l` does for a
  name you type: `station = "86 st"` with `lines = ["4"]` is 86 St on Lexington Av.
  If that still leaves several, `subway` lists them, with the command that saves the
  favorite again by stop ID.

`-l` on the command line never changes a favorite's station, only the trains shown
there.

If `station` isn't text in quotes, such as `station = 5` or `station = ["L08"]`, or is
longer than 200 characters, the favorite is skipped, with a note.

### `lines`

A list of lines, such as `lines = ["4", "5", "6"]`. Each entry is read as a `-l`
value is:

- Commas or spaces inside one entry separate several lines: `["4 5"]` and
  `["4,5,6"]` work. A single text in place of the list works the same way:
  `lines = "4,5,6"`.
- Any case: `["l"]` is the L.
- Numbers can go without quotes: `lines = [7]` is the 7.
- A line named twice counts once: `["F", "f"]` is the F.
- Entries that aren't text or whole numbers are ignored.

The lines are those `-l` takes:

| Write | For |
|---|---|
| `1` `2` `3` `4` `5` `6` `7` `A` `B` `C` `D` `E` `F` `G` `J` `L` `M` `N` `Q` `R` `S` `W` `Z` `SIR` | that line, every train |
| `6X` `7X` `FX` | the 6, 7 or F express only |
| `GS` `FS` `H` | the S (the MTA's names for the three shuttles) |
| `SI` `SS` | the SIR (the Staten Island Railway) |

A line that doesn't exist, such as a typo (`"Q9"`), is left out, with a note
whenever the favorite's lines are used and in `subway fav list`; the favorite still
works with its other lines. If none is left, the favorite shows every line.
`subway fav list --json` lists such lines apart, in `unknown_lines`.

### `direction`

One of these words, in any case, with or without spaces around it:

| Write | Direction |
|---|---|
| `N`, `up`, `north`, `uptown` | north: uptown in Manhattan, and the MTA's "northbound" everywhere else, such as towards Manhattan on the L at Bedford Av |
| `S`, `down`, `south`, `downtown` | south |
| `both`, or leave it out | both directions |

These are the words `-d` takes. `subway fav add` writes `"N"` or `"S"`, or nothing for
both; whatever you write by hand is kept as you wrote it.

Anything else, such as `"northbound"`, `""` or `1`, is ignored, so the favorite shows
both directions, with a note whenever its direction is used (without `-d`) and in
`subway fav list`.

### `walk`

How many minutes it takes you to get to the station's platform, as a whole number
from 0 to 60. The board dims the trains due sooner, which you can't catch, and says
`6 min walk` in its header (see [Walking time](board/options.md#walking-time));
`subway follow` and `--bell` count it too. `--walk` on the command line overrides it,
and `--walk 0` turns it off for one run.

`walk = 0` means no walking time on the board, as does leaving it out. `subway fav
add` with `--walk 0`, or without `--walk`, writes no `walk`.

A `walk` that isn't a whole number from 0 to 60, such as `90`, `-1`, `6.5` or `"6"`,
is ignored, with a note whenever the favorite's walking time is used (on a board or
in `subway follow`, without `--walk`) and in `subway fav list`.

## Settings

The `[settings]` table changes the defaults of some options. Each setting is
optional.

```toml
[settings]
window = 20
interval = 15
alerts = false
default = "home"
```

| Setting | Type and range | Default | Like | Used by |
|---|---|---|---|---|
| `window` | whole number, 1 to 90 | 30 | `--window` | `subway <station>` and `subway show`: how many minutes ahead the board looks |
| `interval` | whole number, 10 or more | 30 | `--interval` | `--watch`, on a board and in `subway follow`: seconds between refreshes |
| `alerts` | `true` or `false` | `true` | `--alerts`, `--no-alerts` | a board and `subway follow`: `false` leaves the alerts out, as `--no-alerts` does |
| `default` | a favorite's name, in quotes | none | | `subway` alone, and `subway` with only options, shows this favorite (see [The default favorite](favorites.md#the-default-favorite)) |

An option on the command line always wins over its setting: with `alerts = false`,
`subway union sq --alerts` shows the alerts, and `--window 45` looks 45 minutes ahead
whatever `window` says. A favorite's `lines`, `direction` and `walk` work the same
way: `-l`, `-d` and `--walk` win over them. So the order is the command line, then
the favorite, then `[settings]`, then the built-in default.

`default` is read in lowercase, like favorites' names, so `default = "Home"` is
`home`. `subway fav default <name>` sets it, `subway fav default --clear` removes
it, and removing that favorite with `subway fav rm` removes it too.

The settings don't apply to `subway alerts` or `subway search`, and `subway alerts`
never notes a problem with them. `subway show --help` and `subway follow --help` name
the setting beside each option it changes.

A setting with the wrong type or out of range, such as `window = "20"` or
`window = 200`, and a key that isn't a setting, get a note, and the built-in default
applies; see [Mistakes in the config file](config/mistakes.md#a-setting-with-a-problem).

## Example files

### One favorite

What `subway fav add home bedford av -l L -d up --walk 6` writes when there's no file
yet:

<!-- example
run: subway fav add home bedford av -l L -d up --walk 6
shows: config-file
-->
```toml
# subway's config file: favorites and [settings]. Edit freely, but
# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.

[favorites."home"]
station = "L08"
name = "Bedford Av"
lines = ["L"]
direction = "N"
walk = 6
```

### Settings only

No favorites, a shorter board, slower refreshes and no alerts:

```toml
[settings]
window = 20
interval = 60
alerts = false
```

### A commute and a default

What these four commands write, starting with no file:

```sh
subway fav add home bedford av -l L -d up --walk 6
subway fav add commute bedford av -l L --walk 6
subway fav add commute nassau av -l G --append
subway fav default home
```

<!-- example
run: subway fav add home bedford av -l L -d up --walk 6
run: subway fav add commute bedford av -l L --walk 6
run: subway fav add commute nassau av -l G --append
run: subway fav default home
shows: config-file
-->
```toml
# subway's config file: favorites and [settings]. Edit freely, but
# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.

[settings]
default = "home"

[[favorites."commute".stations]]
station = "L08"
name = "Bedford Av"
lines = ["L"]
walk = 6

[[favorites."commute".stations]]
station = "G28"
name = "Nassau Av"
lines = ["G"]

[favorites."home"]
station = "L08"
name = "Bedford Av"
lines = ["L"]
direction = "N"
walk = 6
```

`subway fav list` then shows:

<!-- example
config-file: above
run: subway fav list
prompt: none
-->
```text
Name            Station                  Lines  Direction
commute         Bedford Av (6 min walk)   L     both
                Nassau Av                 G     both
home (default)  Bedford Av (6 min walk)   L     ↑ Manhattan
~/.config/subway/config.toml
```

### Written by hand

Stations by name, lines in lowercase and direction words, all read as `subway fav
add` would save them:

```toml
[favorites.gym]
station = "court sq"
lines = ["g", "7"]
direction = "uptown"

[favorites."grand central"]
station = "grand central"
lines = "4 5 6"
direction = "down"
walk = 4
```

`subway gym` shows the G and 7 at Court Sq, uptown, and `subway grand central`
shows the favorite rather than the station: favorites come before station names.
