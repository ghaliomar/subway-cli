# Exit codes

`subway` exits with one of three codes. They're part of its
[public interface](versioning.md), so scripts can rely on them.

| Code | Meaning |
|---|---|
| 0 | It did what you asked. |
| 1 | It couldn't: nothing matched, the MTA couldn't be reached, or the config file couldn't be read or written. |
| 2 | The command was wrong: a usage error, or not enough to go on. |

Whatever the code, an error's message goes to stderr, and nothing goes to stdout. The
exception is `subway`, `subway follow` and `subway fav` alone: they print their help
to stdout, and exit with 2.

## 0: success

- The command did its work, even if the answer is empty: a board with no trains, or
  `No current alerts.`
- You stopped `--watch` with Ctrl-C, or it got SIGTERM or, on Unix, SIGHUP, with or
  without `--json`.
- `subway follow --watch` ended on its own: the trip ended, was lost, or was sent
  where it won't stop at your station.
- `-h`, `--help`, `subway help` or `-V` printed what they print.
- The program reading `subway`'s output stopped early, as `head` does in
  `subway search st | head -1`. `subway` stops quietly.

## 1: it couldn't

Nothing to show:

- No station matches what you typed, or a favorite's saved station.
- `subway search` found no station.
- `subway follow` found no train on the line and in the direction asked for in the
  next 3 hours (or fewer than `--next` asks for), or the line's trains end at the
  station, or the train has no trip ID to follow it by.
- The trip given with `--trip` isn't in the MTA's feeds, or doesn't stop at the
  station given with it.

The MTA couldn't be reached:

- None of the MTA's trip feeds could be loaded, so there's no board or trip to show.
  In `--watch`, that's only if none has loaded since watching began: after that, the
  last data keeps counting down, with a warning.
- `subway alerts` couldn't load the alerts feed.

Favorites and the config file:

- `subway fav` couldn't find, read, parse, lock or write the config file, or wouldn't
  rewrite it (see [Files and network](files-and-network.md#the-config-file)). Only
  `subway fav` fails for this: the other commands go on without favorites or settings,
  after a note.
- `subway fav rm` or `subway fav default` named a favorite that doesn't exist, or one
  that's skipped for having no station.
- `subway fav rm --station` named a station the favorite doesn't have, or its only one.
- `subway fav default` named a favorite that a command or a stop ID hides.
- The default favorite, which `subway` alone shows, isn't among the favorites, is
  skipped for having no station, or is hidden by a command or a stop ID.

Other:

- Writing the output failed, other than the reader stopping early (a full disk, for
  example): `Couldn't write output:` and why.
- `--watch` couldn't arrange to catch Ctrl-C, so it didn't start: `Couldn't start
  watching: Ctrl-C can't be caught` and why.

## 2: the command was wrong

Usage errors, which start with `error:` and end with `For more information, try
'--help'.`:

- An unknown command or option, or a missing argument (`subway search` alone).
- More than 200 characters for a station, counting the spaces between words. This
  goes for `subway search` and `subway fav rm --station` too.
- A value out of range or not understood: a line that doesn't exist, a direction
  word, `--window`, `--interval`, `--walk`, `--bell`, `--next` or `--days` outside
  its range, or a `--trip` that isn't a trip ID. See
  [Values](commands.md#values).
- Options that don't go together: `--bell` with `--json`, `--days` without
  `--upcoming`, `--trip` with `-l`, `-d` or `--next`, `fav rm -l` without `--station`,
  `fav default` with both a name and `--clear`, or neither. See
  [Options that go together](commands.md#options-that-go-together).
- `-V` after a command, as in `subway show -V`.
- An argument that isn't valid UTF-8.

Not enough to go on:

- `subway` alone, `subway follow` alone or `subway fav` alone, with nothing to do:
  they print their help (to stdout) and exit with 2. `subway` alone does that only
  when there's no default favorite.
- Options without a station when there's no default favorite, as in `subway -w`.
- `subway` alone when the config file can't be read, or its `default` isn't a name:
  a note says what's wrong with the file, then that there's no station to show.
- A station name that matches several stations. Use a stop ID in scripts:
  `subway search` gives them.
- `--bell` without `--watch`, or where a station shows trains both ways.
- `--walk` with a favorite of several stations.
- `subway alerts -d up` or `-d down` without a station, a favorite or `-l`.
- `subway follow` at a station with several lines, or trains both ways, without the
  `-l` or `-d` to pick one; or with a favorite of several stations.
- `subway fav add` with a name that's empty, longer than 200 characters, a command's
  name (`show`, `alerts`, `follow`, `search`, `fav`, `completions`, `help`), a stop
  ID, starts with `-`, or has a character that doesn't show as itself.
- `subway fav rm --station` with a station the favorite has more than once, with other
  lines, and no `-l` to pick one; or with words that could mean several of its
  stations.

A name that matches several stations is exit 2:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=80 NO_COLOR=1 subway 86 st -->
```text
$ subway 86 st
86 st matches several stations:
   R44  86 St [R] — 4th Av, Brooklyn
   N10  86 St [N] — Sea Beach, Brooklyn
   A20  86 St [C B] — 8th Av - Fulton St, Manhattan
   121  86 St [1] — Broadway - 7Av, Manhattan
   626  86 St [4 5 6] — Lexington Av, Manhattan
   Q04  86 St [Q] — Second Av, Manhattan
Add a line, route or borough to narrow it down (e.g. 86 st lex), or use the stop
ID on the left.
```

## What isn't an error

- A config file that can't be read, isn't valid TOML, or has a favorite or setting
  that doesn't make sense. `subway <station>`, `subway alerts` and `subway follow`
  write a note to stderr and carry on; only `subway fav` stops, with exit code 1.
- Some feeds failing while others load. The board says which couldn't be loaded, and
  the JSON lists them in `warnings.failed_feeds`; the exit code is still 0. The same
  goes for the alerts feed under a board.

## Other codes

A crash (a Rust panic) exits with 101. That's a bug: please
[report it](project.md). The only panic on purpose is a bad `SUBWAY_NOW` in a build
made for the tests, which releases never are.
