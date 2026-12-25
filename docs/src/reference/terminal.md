# Colors, width and text

How `subway` decides on colors and width, what time zone it uses, and what it removes
from text before it reaches your terminal.

## Colors

On a terminal, each line's badge is in its official color, warnings and notes are
yellow, and the times of trains you can't [walk](../board/options.md#walking-time) to
in time are dimmed.

`subway` uses colors on a stream only when:

- the stream is a terminal, and
- `NO_COLOR` isn't set, or is set to an empty string.

stdout and stderr are decided separately. In `subway union sq > board.txt`, the board
in the file has no colors, while a note written to stderr on your terminal still
does.

Without colors, nothing is lost but the colors themselves, and the dimming:

- Dimmed times look like the others. The board's header still says the walking
  time, as `6 min walk`, and in the [JSON](../json/show.md#trains) each train's
  `catchable` says whether you can make it.
- A train that may not come still has its `?`.

Nothing can turn colors on where `subway` wouldn't use them: there's no option for
it, and `CLICOLOR`, `CLICOLOR_FORCE` and `TERM` aren't read. Output to a pipe or a
file never has colors.

### How many colors

| Terminal | Colors |
|---|---|
| `COLORTERM` is `truecolor` or `24bit` (any case) | The lines' exact colors, in 24-bit color |
| A Windows console that understands ANSI codes, such as Windows Terminal or a recent conhost | The exact colors, whatever `COLORTERM` says |
| Any other | The nearest of the standard 256 colors |

Terminals that show 24-bit color usually set `COLORTERM` themselves. Setting it in a
terminal that can't show 24-bit color, such as older versions of macOS's Terminal,
gives wrong colors.

## Width

`subway` lays its output out for a width, the first of:

1. the width of the terminal the output goes to;
2. `COLUMNS`, if it's set to a whole number above 0;
3. the width of another terminal `subway` is connected to: for stdout, the one stderr
   goes to, then stdin's; for stderr, stdin's;
4. 80 columns.

Whichever gives it, the width is at most 1000 columns.

So a board written to a file or a pipe gets the width you ask for, or fits the screen
it ends up on:

```sh
COLUMNS=100 subway union sq > board.txt   # 100 columns wide
subway union sq | less                    # as wide as your terminal
```

A `COLUMNS` of `0`, or one that isn't a number, is ignored. The help text is wrapped
the same way.

The board fits widths down to 40 columns, and narrower still: destinations are cut
short and rows show fewer times. Here it's laid out for 40 columns, from a wider
terminal, so through a pipe:

<!-- example
run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 COLUMNS=40 NO_COLOR=1 subway bedford av
prompt: $ COLUMNS=40 subway bedford av | cat
-->
```text
$ COLUMNS=40 subway bedford av | cat
Bedford Av              updated 11:23:55
↑ Manhattan
   L   8 Av                   now   …

↓ Canarsie - Rockaway Parkway
   L   Canarsie-Rockaway Pkwy   1   …
```

A `…` at the end of a row means it has more trains than fit. At 120 columns or more,
the board puts the two directions side by side; on a narrow terminal, `subway search`
leaves out the Borough column first. See
[Wide terminals](../board/reading.md#wide-terminals) and
[Narrow terminals](../board/accessibility.md#narrow-terminals).

Messages on stderr are wrapped to its width too, except those that name a file, such
as a note about the config file, which stay on one line so the path can be copied
whole.

## Time

Every time `subway` shows, from the board's `updated` clock to an alert's dates, is
New York time, whatever your computer's time zone. `TZ` isn't read: the time zone
rules are built into `subway`. The [JSON](../json.md#times)'s times carry their
offset from UTC, as in `2026-11-14T11:23:55-05:00`.

## Windows

Use Windows Terminal. The board's symbols (↑ ↓ ⚠ ◆) may not display in the old console
window, and it can't redraw a [watched](../watch.md) board in place, so each refresh
is printed after the last.

## What reaches your terminal

Text that comes from the MTA's feeds could carry characters that move the cursor, retitle or clear your terminal, or make
text read in another order. `subway` takes them out first.

Alert text from the MTA:

- Control characters, escape sequences and bidi controls are removed.
- Invisible characters are removed too: the bidi marks (U+200E, U+200F, U+061C), the
  zero-width characters (U+200B to U+200D, U+2060, U+FEFF), the invisible math
  operators (U+2061 to U+2064) and the Mongolian vowel separator (U+180E). An emoji
  joined from others with the zero-width joiner, such as a family, shows as the emoji
  it's made of.
- Each part is cut, with a `…`, to a length no real alert comes near: 1,500
  characters for the header, 15,000 for the description, 1,000 for when it applies,
  and 250 for its kind.
- Of the lines, stations and trips an alert says it's about, only the first 2,000 are
  read. The most any alert named in a day of real ones was 22.

Route and trip IDs from the feeds are used only if they're a few printable ASCII
characters; a trip ID can be at most 64.

What you type keeps its zero-width joiners and non-joiners, which join emoji and shape
Persian and Indic words. But usage errors don't repeat control characters, escape
sequences or bidi controls from your arguments, and a line break in a favorite's name
or station, written by hand in the config file, shows as a space in notes and in
`subway fav list`.

In the [JSON](../json.md#text-from-the-mtas-feeds), any control, bidi or invisible
character left in a string is escaped, as `\u001b` or `\u200b`, so the JSON is safe to
print on a terminal.
