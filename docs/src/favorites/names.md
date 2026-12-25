# Naming a favorite

`subway fav add` saves a name in lowercase, without the spaces around it, so you can
type it in any case: `Home`, `HOME` and `home` are the same favorite. Spaces inside a
name are fine (`subway fav add "my work" union sq`), as are letters of any script and
emoji.

## Names that are refused

`subway fav add` refuses these names, with a usage error (exit 2), and saves nothing:

- **An empty name.** `subway ''` would then show it.
- **A command's name:** `show`, `alerts`, `follow`, `search`, `fav`, `completions`
  or `help`, in any case. The command would run instead.
- **A stop ID,** such as `L08` or `635`, in any case. A stop ID always means its
  station, before any favorite: it's the one way to name a station that can't be
  mistaken for another, and the commands `subway` suggests rely on it.
- **A name that starts with `-`.** `subway -w` would read it as an option.
- **A name with characters that don't show as themselves,** described
  [below](#characters-that-dont-show-as-themselves).

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add show union sq; SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add L08 bedford av; SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add -- -w bedford av; SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add '' bedford av -->
```text
$ subway fav add show union sq
show is a subway command; pick another name.
$ subway fav add L08 bedford av
L08 is the stop ID of Bedford Av, and a stop ID always means its station; pick
another name.
$ subway fav add -- -w bedford av
-w starts with -, so subway would read it as an option; pick another name.
$ subway fav add '' bedford av
A favorite needs a name, such as home.
```

The name is checked before the station is looked up and before the config file is
read, so a refused name is the only error you get.

## Characters that don't show as themselves

A name can't have characters that would let two names look the same but differ, such
as `home` and `home` with a zero-width space, or make a name look like another:

- control characters, such as a tab, and line breaks;
- bidi controls, which change the direction text is shown in;
- invisible characters: those Unicode calls default ignorable, such as the zero-width
  space, the soft hyphen, the Hangul filler and a variation selector where it isn't
  part of an emoji, and a few more that show blank;
- spaces other than the plain one, such as the no-break space.

The error names each by its code point:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add $'ho\u200bme' bedford av -->
```text
A favorite's name can't have control characters, line breaks, bidi controls,
invisible characters or spaces other than the plain one, which let names that
look the same differ; this one has U+200B. Type the name again without it.
```

The zero-width joiner and non-joiner are fine, as emoji and Persian and Indic words
need them. So are an emoji's variation selector, as in ❤️, keycaps such as 1️⃣, and
the flags of England, Scotland and Wales.

A favorite with such a name, written in the config file by hand, still works. In
notes and in `subway fav list`, a line break in its name shows as a space.

## A station's name

A favorite's name can be a station's, for your own Union Sq with your lines. Names
are looked up as favorites before stations, so `subway union sq` then shows the
favorite. `subway fav add` says so in a note, with how to reach the station still,
by its stop ID, or for a name of several stations, by the stop IDs
`subway search` lists:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add 'union sq' union sq -l 4,5,6; SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav add '86 st' 86 st lex -->
```text
$ subway fav add 'union sq' union sq -l 4,5,6
Note: union sq also names a station, 14 St-Union Sq, so subway 'union sq' will
now show this favorite; the station is still there by its stop ID, as in subway
R20.
Saved union sq → 14 St-Union Sq (4 5 6)  ~/.config/subway/config.toml
$ subway fav add '86 st' 86 st lex
Note: 86 st also names several stations, so subway '86 st' will now show this
favorite; they're still there by their stop IDs, which subway search '86 st'
lists.
Saved 86 st → 86 St  ~/.config/subway/config.toml
```

The note comes when you save a new favorite whose name is a station's in full, or a
part of one between `-` or `/`, as `union sq` is of 14 St-Union Sq. Names are read as
`subway search` reads them, so `union square` counts too. A name that only resembles a
station's, as `work` resembles York St, or is one word of a name, as `union`, gets no
note. Nor does saving a favorite again, or adding a station to it with `--append`.

## Favorites hidden by a command or a stop ID

A favorite named after a command or a stop ID can still be in the config file,
written by hand or saved by an earlier release. 0.2.0 accepted a stop ID as a name,
and had no `follow` command. Such a favorite is hidden: `subway follow` runs the
command, and `subway L08` shows Bedford Av. Every board, `subway follow`,
`subway alerts` for a station and `subway fav list` say so in a note, until you
rename the favorite in the file.

A favorite whose name starts with `-`, written by hand, isn't hidden. Put it after
`--`, which ends the options, so `subway` doesn't read it as one. With this config
file:

```toml
[favorites.follow]
station = "L08"
lines = ["L"]
direction = "N"

[favorites.l08]
station = "R20"

[favorites."-w"]
station = "L08"
lines = ["L"]
```

<!-- example: config file: the TOML above | SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway union sq -l L -d up; SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway -d up -- -w -->
```text
$ subway union sq -l L -d up
Note: the favorite "follow" is hidden by the command "subway follow"; rename it in ~/.config/subway/config.toml.
Note: the favorite "l08" is hidden by the stop ID L08, which always means its station, Bedford Av, so the favorite can't be shown by that name; rename it in ~/.config/subway/config.toml.
14 St-Union Sq   L                                              updated 11:23:55
↑ 8 Av
   L   8 Av   2   6  10  18  23
$ subway -d up -- -w
Note: the favorite "follow" is hidden by the command "subway follow"; rename it in ~/.config/subway/config.toml.
Note: the favorite "l08" is hidden by the stop ID L08, which always means its station, Bedford Av, so the favorite can't be shown by that name; rename it in ~/.config/subway/config.toml.
Bedford Av   L                                                  updated 11:23:55
↑ Manhattan
   L   8 Av now   3  11  16  23  26
```

To rename a favorite, change the name in its table's header, as `[favorites.follow]`
to `[favorites.home]`. `subway fav rm` removes a hidden favorite as any other.

A hidden favorite can't be the default, since `subway` alone couldn't show it, so
`subway fav default` refuses it (exit 1):

<!-- example: config file: the TOML above | SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway fav default follow -->
```text
$ subway fav default follow
The favorite "follow" is hidden by the command `subway follow`, so it can't be
the default. Rename it in the config file (`subway fav list` shows where) first.
```

If it's the default already, as a favorite called `follow` might be after upgrading
from 0.2.0, `subway` alone says so and exits 1 until you rename it and make it the
default again; see
[Problems with the default favorite](problems.md#problems-with-the-default-favorite).

## Changes in 0.3.0

- `follow` became a command, so a favorite called `follow` is hidden.
- `subway fav add` refuses a stop ID as a name, and a favorite named like one is
  hidden.
- `subway fav add` refuses a name that starts with `-`. Before, `subway fav add --
  -w bedford av` could save one.
- `subway fav add` refuses a name with characters that don't show as themselves.
- `subway fav add` exits 2, not 1, for an empty name or a command's name, as it does
  for every refused name.
- Saving a favorite under a station's name gives the note above. Before, the station
  was hidden without a word.
