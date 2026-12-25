# How `subway fav` rewrites the file

Three commands change the config file: `subway fav add`, `subway fav rm` and
`subway fav default` (with a name or `--clear`). Each reads the whole file, makes its
change, and writes the whole file again. Nothing else ever writes it.
`subway fav add` always writes it, even to save a favorite exactly as it was, so the
file's comments are lost then too. The others don't write it when nothing changes:
`subway fav default home` when `home` is already the default, `subway fav default
--clear` with no default, or an error.

## What's lost: comments and layout

The file is written in `subway`'s own layout, so comments are lost, along with
blank lines, the order you wrote things in and how you spelled them in TOML. The
first rewrite puts a comment at the top that says so:

```toml
# subway's config file: favorites and [settings]. Edit freely, but
# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.
```

If you keep notes in the file, keep a copy elsewhere, or make changes by hand
rather than with `subway fav`.

## What's kept: everything else

Apart from the change you asked for, the file means the same after a rewrite. It
keeps:

- `[settings]`, settings `subway` doesn't know or can't use included.
- Tables and keys outside `[favorites]` and `[settings]`, such as those a later
  release reads.
- In each favorite and each of its stations, keys `subway` doesn't read, and values
  it ignores or reads differently from how it would write them: `direction =
  "Downtown"` stays `"Downtown"` rather than becoming `"S"`, `lines = ["5 6"]` stays as
  it is, and a `walk = 90` that gets a note stays `90`.
- Entries of `stations` without a station, and entries of `[favorites]` that aren't
  read as favorites (skipped ones, and those whose name another has in another case).

## The layout

1. The comment above, and a blank line.
2. Everything but `[favorites]`, wherever it was in the file: first values outside
   any table, then each table, `[settings]` among them, in alphabetical order, with
   the keys in each in alphabetical order too. So `[settings]` moves above the
   favorites.
3. The favorites, in alphabetical order of their names, each name in double quotes
   (`[favorites."home"]`). A favorite of one station gets its own table with
   `station`, `name`, `lines`, `direction` and `walk` first, leaving out those it
   doesn't have, then any other keys. A favorite that lists its stations gets a
   `[[favorites."commute".stations]]` table for each, in order, written the same way.
   A favorite of one station stays in its own table and one with a list keeps its
   list, even of one station, unless the command changes that favorite: saved again
   with `subway fav add`, or left with one station by `subway fav rm --station`, it's
   written in its own table, which means the same.

Strings are written in plain ASCII: a character outside ASCII is written as a TOML
escape, so a name `"Café"` becomes `"Caf\u00e9"`, which reads back as `Café`. Arrays
and tables that aren't favorites, such as a skipped favorite's list, may be written
in TOML's inline form, `stations = [{ name = "a" }]`, which reads as the same values.

For example, this file, edited by hand:

```toml
# my favorites
[favorites.work]   # the office
station = "union sq"
lines = ["4", "5 6"]
direction = "Downtown"
walk = 90
note = "keep me"
name = "Café"

[settings]
window = 20   # a bit less
alerts = false
theme = "dark"

[later]
zeta = 1
alpha = 2
```

after `subway fav add home L08 -l L`:

<!-- example
config-file: above
run: subway fav add home L08 -l L
shows: config-file
-->
```toml
# subway's config file: favorites and [settings]. Edit freely, but
# `subway fav add`, `fav rm` and `fav default` rewrite it without comments.

[later]
alpha = 2
zeta = 1

[settings]
alerts = false
theme = "dark"
window = 20

[favorites."home"]
station = "L08"
name = "Bedford Av"
lines = ["L"]

[favorites."work"]
station = "union sq"
name = "Caf\u00e9"
lines = ["4", "5 6"]
direction = "Downtown"
walk = 90
note = "keep me"
```

What a command saves is written whole, from the command alone: `subway fav add`
replaces the favorite, and `--append` replaces the station's entry, with only what's
given, so keys you added to it by hand go too. That's also how to clear a note about
a favorite's `walk` or `direction` without editing the file (see
[What the suggested fixes do](../favorites/problems.md#what-the-suggested-fixes-do)).

## How the file is kept safe

- **Locking.** The three commands take a lock on `config.toml.lock`, next to the
  config file, from reading the file until it's written, so two run at once can't
  lose each other's change: the second waits for the first. The lock file is created,
  with the folder, the first time one of them runs, even one that changes nothing,
  and it's left in place and stays empty. Where the system can't lock
  files, the change goes ahead without the lock. If the lock file can't be created,
  the command stops with `couldn't lock <path>: …` (exit 1). Reading the file takes no
  lock.
- **All at once.** The new file is written to a temporary file in the same folder,
  `.config.toml.<process>.<n>.tmp`, flushed to disk, then renamed over the old one.
  If anything fails partway, such as a full disk, the old file is still there whole,
  and the temporary file is removed.
- **Checked first.** The new text is read back before it replaces the file, and
  must say the same as what was read, with the change.
- **Symbolic links.** If `config.toml` is a link, as in many dotfile setups, the file
  it points to is replaced, so the link stays a link. The lock file is next to the
  link.
- **Permissions.** The new file keeps the old one's permissions, so a file you made
  private (`chmod 600`) stays private. A new file gets the usual permissions for a
  new file (on macOS and Linux, `0666` less your umask).
- **Read-only files.** A read-only file isn't replaced: the command stops with
  `couldn't write <path>: the file is read-only` (exit 1). `subway` still reads it,
  so a read-only file is a way to keep `subway fav` from changing it.
- **The folder** is created if it isn't there. If it or the file can't be written,
  the command stops with `couldn't write <path>: …` (exit 1).

## When it won't rewrite the file

In a few cases the file couldn't be written back in this layout and still say the
same, so `subway fav` leaves it as it was, says why and how to make the change by
hand, and exits 1:

- `favorites` isn't a table (see
  [Mistakes in the config file](mistakes.md#favorites-isnt-a-table)): `subway fav add`
  has nowhere to save.
- `settings` isn't a table: `subway fav default` has nowhere to save.
- Written in this layout, the file would be more than 16 times as long as it is now,
  plus 64 KiB. That happens only with a table with a long name holding many tables,
  written compactly by hand, since this layout repeats a table's whole name in the
  header of each table inside it.
- Its tables are nested so deeply that, in this layout, they'd be nested too deeply
  to read back.

<!-- example
skip: its config file, one line of 3,000 characters, is too long to give here
note: a config file of one key 3,000 characters long holding 300 empty inline tables
run: subway fav add home L08
-->
```text
Couldn't save home: ~/.config/subway/config.toml would grow more than 16 times bigger written back, since a table in it with a long name holds many tables, so the file is left as it was. Add [favorites.home] to it by hand instead.
```

## Older and newer versions

The config file's format is part of `subway`'s public interface (see
[Versioning and the public interface](../reference/versioning.md)): changes to it
are listed in the CHANGELOG, and files written by every earlier release still read.

### From 0.2.0 or 0.1.0

0.3.0 reads files written by 0.2.0 and 0.1.0 as they are, and writes back a file of
favorites of one station the same way they did, but for the comment at the top. A few
things read differently:

- **Favorites called `follow`.** `follow` is a command now, so a favorite with that
  name, which 0.2.0 accepted, is hidden: a note says to rename it in the file. If it
  was the default favorite, `subway` alone says so (exit 1) until you rename it and
  make it the default again.
- **Favorites named like a stop ID**, such as `g28`, which `subway fav add` used to
  accept, are hidden the same way, since a stop ID always means its station, and
  can't be the default.
- **Station lists kept by 0.2.0.** 0.2.0 didn't read `stations`, but kept it when it
  rewrote the file, in TOML's inline form. 0.3.0 reads those lists.
- **A usable `station` with an unusable `stations`**, such as a
  `[favorites.home.stations]` table rather than an array of tables, was shown from its
  `station` by 0.2.0. Now `stations` wins, so the favorite is skipped, with a note,
  until you fix it.
- **Notes that used to be silent.** A `direction` that can't be read, a `station`
  that isn't text, and a `favorites` that isn't a table used to be ignored without a
  word. Now each gets a note.
- **Stations written by name.** A favorite whose `station` is a name rather than a
  stop ID now goes by its own `lines` where several stations have the name, as `-l`
  does on the command line.
- **Stations `-l` chose.** 0.2.0 saved `subway fav add usq atlantic av -l Q` as the
  L's Atlantic Av (`L24`), after a note that the Q doesn't normally stop there; 0.3.0
  saves Atlantic Av-Barclays Ctr, where the Q stops. `--append` with those words then
  adds Atlantic Av-Barclays Ctr beside what 0.2.0 saved rather than replace it, with a
  note: `usq still has Atlantic Av with the Q, which doesn't normally stop there.
  Remove it with subway fav rm usq --station L24 -l Q.`
- **From 0.1.0**, which didn't check `-l`, a favorite naming a line that doesn't
  exist still works, with the line left out and a note.
- **From the Python version** that came before 0.1.0, which used the same file: its
  favorites read as they are. A name or station with an emoji, which it wrote as two
  `\u` escapes (`"\ud83d\ude87"`), isn't valid TOML, so `subway` says where the
  problem is and skips the file until you write the emoji itself, or TOML's 8-digit
  escape (`"\U0001f687"`), in its place.

### Back to 0.2.0

A file written by 0.3.0 still works with 0.2.0, except for what 0.2.0 doesn't have:

- 0.2.0 doesn't read `stations`, so a favorite of several stations isn't there for
  it: `subway commute` finds no station of that name, and if it's the default,
  `subway` alone says the default isn't one of your favorites. Favorites of one
  station, `walk` and `[settings]` work as before.
- 0.2.0's `subway fav add`, `rm` and `default` keep the list when they rewrite the
  file, written inline as `stations = [{ ... }, { ... }]`, and 0.3.0 reads it again.

<!-- checked: v0.2.0 built from its tag: fav list, subway, subway commute and fav add on a file written by 0.3.0; then 0.3.0's fav list -->

Changes to the format are listed in the
[CHANGELOG](https://github.com/ghaliomar/subway-cli/blob/main/CHANGELOG.md).
