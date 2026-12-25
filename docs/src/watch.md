# Watch mode

`--watch` (or `-w`) keeps a board on the screen and refreshes it until you stop it,
so you can leave it in a corner while you get ready to go:

```text
$ subway union sq -l 4,5,6 -w    # refreshing every 30 seconds
$ subway -w                      # the default favorite, refreshing
$ subway home -d up -w --bell 5  # ring the bell when a train is 5 minutes away
```

It works wherever a board does: a station, a stop ID, a favorite, a favorite of
several stations, or the default favorite. `subway follow --watch` follows one train
until its trip ends, with rules of its own for trains that are renamed, go missing
or finish; that's in [Watching a train](follow/watching.md).
`subway alerts` and `subway search` have no watch mode.

## How often it refreshes

A watched board refreshes every 30 seconds. `--interval` changes that for one run,
in whole seconds, 10 or more, with no upper limit:

```text
$ subway union sq -w --interval 15
```

The `interval` [setting](config.md#settings) changes the default, as `interval = 15`
in the config file's `[settings]`; `--interval` overrides it. A setting under 10, or
one that isn't a whole number, is ignored with a note, and 30 applies.

`--interval` only matters with `--watch`. Without it, a valid value is accepted and
ignored, so `subway union sq --interval 15` shows one board. A value under 10 is a
usage error (exit 2) either way:

<!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=80 NO_COLOR=1 subway bedford av -w --interval 9 -->
```text
$ subway bedford av -w --interval 9
error: invalid value '9' for '--interval <SECONDS>': use a whole number of seconds, 10 or more

For more information, try '--help'.
```

The interval counts from the start of one refresh to the start of the next, fetching
included. Fetching a feed can take up to its 10 second timeout, and that doesn't push
the next refresh back; a refresh that takes longer than the interval is followed by
the next at once.

The trip feeds are fetched on every refresh. The service alerts change slowly, so
they're fetched again only every 2½ minutes. If that fails, the board keeps showing
the last alerts that loaded, and the next refresh tries again.

## On a terminal

On a terminal, each board is drawn over the last, in place, with the cursor hidden
so it doesn't flicker across the board. The board isn't drawn on the terminal's
alternate screen, so when you stop watching, the last board stays where it is, and
the cursor comes back.

Each board is laid out for the terminal's size at the time it's drawn: the
terminal's own width, whatever `COLUMNS` says. If you resize the terminal, the next
refresh is laid out for the new size, on a cleared screen, starting from the top.

A board taller than the terminal is cut to fit, ending in a `…` (dim, in color), so
the station's name stays on the top row. It takes one row less than the terminal has,
leaving the bottom row for the cursor. This is the first board of `subway union sq
-w` on a terminal 80 columns wide and 12 rows high:

<!-- example
skip: needs a pseudo-terminal
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 NO_COLOR=1 subway union sq -w
note: stdout an 80×12 terminal; the first frame, control codes removed
-->
```text
14 St-Union Sq                                                  updated 11:23:55
↑ Uptown & Queens · 8 Av · Uptown & The Bronx
   4   Woodlawn                 now   7  15  25
   6   Pelham Bay Park          now   9  17  25
   N   Astoria-Ditmars Blvd     now  11  19
   L   8 Av                       2   6  10  18  23
   Q   96 St                      3   6  15  23  29
   R   Forest Hills-71 Av         4  10  29
   5   Eastchester-Dyre Av       18

…
```

When you stop watching, a board that was cut is drawn once more, in full, so the
whole of it is left on the screen and in the terminal's scrollback.

The `updated` time in the header is when the board was drawn. It moves on with every
refresh, even when no new data came in; the board then says so (see
[When the feeds can't be reached](#when-the-feeds-cant-be-reached)).

## Stopping

Press Ctrl-C to stop. The last board stays on the screen, the cursor comes back, and
`subway` exits with code 0. If the board is being drawn when you press it, it's
finished first, so it's never left half drawn; `subway` doesn't wait for feeds being
fetched. `SIGTERM` (which `kill` and `timeout` send) and, on Unix, `SIGHUP` (sent
when the terminal is closed) stop it the same way, with exit code 0.

Ctrl-Z suspends it as usual, with the cursor shown for the shell. When you bring it
back with `fg`, the screen is cleared and the board drawn again from the top.

A watched board never stops on its own, but it can end in these other ways:

- **No feed has loaded since watching began:** the first refresh fails as a single
  board would, with `Couldn't load the MTA's realtime feeds (…)` on stderr, and exit
  code 1. Once a feed has loaded, failures don't end it (see below).
- **Ctrl-C can't be caught**, which shouldn't happen: watching doesn't start, with
  `Couldn't start watching: Ctrl-C can't be caught (…)`, and exit code 1.
- **The program reading its output stops,** as `head` does in
  `subway union sq -w | head -5`: `subway` exits without a message, with code 0.

All exit codes are in [Exit codes](reference/exit-codes.md).

## Into a file or a pipe

When the output isn't a terminal, nothing is redrawn: each board is written after
the last, with a blank line between them, and no control codes. The width is chosen
as for a single board: `COLUMNS`, or else the width of the terminal on another
stream, or else 80. Here, two refreshes 10 seconds apart:

<!-- example
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435,1794673495 COLUMNS=80 NO_COLOR=1 subway bedford av -w --interval 10
views: 2
shows: stdout
prompt: none
note: as with `> out.txt`, stopped after the second board
-->
```text
Bedford Av                                                      updated 11:23:55
↑ Manhattan
   L   8 Av                   now   3  11  16  23  26

↓ Canarsie - Rockaway Parkway
   L   Canarsie-Rockaway Pkwy   1   6  10  15  19  24  28

Bedford Av                                                      updated 11:24:55
↑ Manhattan
   L   8 Av                     2  10  15  22  25

↓ Canarsie - Rockaway Parkway
   L   Canarsie-Rockaway Pkwy now   5   9  14  18  23  27
```

For output a program can read, use `--json` instead (see [JSON Lines](#json-lines)).

## When the feeds can't be reached

If none of the MTA's trip feeds can be reached on a refresh, watching goes on. The
board is drawn from the last data that loaded, with the minutes counted from the
current time, so trains that have left drop off, and a warning says the feeds are
being retried. Once that data is more than 2 minutes old, another warning says how
old. Here the feeds load for the first board and fail from the second on; the second
board comes a minute after the first, and the third two minutes after that:

<!-- example
run: SUBWAY_FIXTURES=tests/fixtures:tests/fixtures/alerts.json SUBWAY_NOW=1794673435,1794673495,1794673615 COLUMNS=80 NO_COLOR=1 subway bedford av -d up -w --interval 10
views: 3
shows: stdout
prompt: none
note: as with `> out.txt`, stopped after the third board. The second path isn't a directory, so every feed fails from the second refresh on.
-->
```text
Bedford Av                                                      updated 11:23:55
↑ Manhattan
   L   8 Av now   3  11  16  23  26

Bedford Av                                                      updated 11:24:55
↑ Manhattan
   L   8 Av   2  10  15  22  25
⚠ Couldn't reach the MTA's realtime feeds; retrying every 10 s

Bedford Av                                                      updated 11:26:55
↑ Manhattan
   L   8 Av now   8  13  20  23  28
⚠ Data is 3 min old; times may be off
⚠ Couldn't reach the MTA's realtime feeds; retrying every 10 s
```

The age counts from the oldest feed's own timestamp, so `Data is 3 min old` also
shows when the feeds load but the MTA's data itself is behind, as it does on a single
board. When only some feeds fail, the board says which, as `⚠ Couldn't load A C E
(timed out)`, and shows the trains of the rest, as a single board does (see
[Warnings](board/reading.md#warnings) on the board).

## A favorite of several stations

A favorite of several stations shows all its boards, one above the other, on every
refresh, all from the same fetch. If they're taller than the terminal, the frame is
cut at the bottom like a long board, and drawn in full when you stop.

## Windows

Windows Terminal, and recent versions of the console window, redraw the board in
place. The old console window can't, so there each board is written after the last,
as into a file, but in color, and the bell still rings. The same happens on a
console that can redraw if stderr is redirected, as in `subway union sq -w 2> log`,
since Windows switches on cursor control for stdout and stderr together.

On a Windows console, a watched board is laid out a column narrower than the window,
leaving its last column empty: a line that fills a whole row would take two there.
More on terminals and Windows is in [Colors, width and text](reference/terminal.md).

## JSON Lines

With `--json`, watch mode prints one JSON object per refresh, each on a line of its
own ([JSON Lines](https://jsonlines.org/)), even on a terminal. Nothing is redrawn,
cut or colored, and nothing rings: `--bell` can't be used with `--json`. Each line
is the same object `subway <station> --json` prints, with the same fields (see
[subway show --json](json/show.md)). Ctrl-C waits until the current line is written
in full, so a program reading the lines never gets half of one, and exits with code
0.

When the feeds can't be reached, each line has the trains from the last data that
loaded, every feed that failed on that refresh in `warnings.failed_feeds`, and the
data's age in `warnings.stale_minutes` once it's more than 2 minutes old. The same
refreshes as above, through `jq`:

<!-- example
skip: uses jq
run: SUBWAY_FIXTURES=tests/fixtures:tests/fixtures/alerts.json SUBWAY_NOW=1794673435,1794673615 subway bedford av -d up -w --interval 10 --json --no-alerts | jq -c '{updated, minutes: [.directions[].arrivals[].minutes], stale_minutes: .warnings.stale_minutes, failed_feeds: (.warnings.failed_feeds | length)}'
note: subway stopped with SIGINT after the second line
-->
```text
$ subway bedford av -d up -w --interval 10 --json --no-alerts | jq -c '{updated, minutes: [.directions[].arrivals[].minutes], stale_minutes: .warnings.stale_minutes, failed_feeds: (.warnings.failed_feeds | length)}'
{"updated":"2026-11-14T11:23:55-05:00","minutes":[0,3,11,16,23,26],"stale_minutes":null,"failed_feeds":0}
{"updated":"2026-11-14T11:26:55-05:00","minutes":[0,8,13,20,23,28],"stale_minutes":3,"failed_feeds":8}
```

Notes about the config file go to stderr once, when watching starts, and are repeated
in `warnings.notes` on every line.

## The bell

`--bell <MINUTES>` rings the terminal's bell when a train gets that close, so you can
watch the board in another window and still know when it's time to go. It needs
`--watch` and one direction, from `-d up` or `-d down` or a favorite's saved
direction, as in `subway home -w --bell 5` for a favorite saved with `-d`. [The bell](watch/bell.md) says when
it rings, which trains count, what the line under the trains says, and what you hear.
